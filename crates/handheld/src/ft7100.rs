// SPDX-License-Identifier: MPL-2.0

//! The Yaesu FT-7100M for the car.
//!
//! It copies its memory when a key is pressed, 32 bytes at a time, after a line that says what it is and 16 bytes
//! more. Each of its two bands has its own 120 channels of 26 bytes with a name: here those of 70 cm follow those
//! of 2 m. Between and behind them are the limits of its scans.

use std::ops::Range;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::vx;
use crate::yaesu::{Copied, Hand, Parts};

const SIDE: usize = 120;
/// Behind the channels of a band come the limits of its scans.
const LIMITS: usize = 10;
pub(crate) const SIZE: usize = 248 * 32;
/// What the radio says first. The memory has it too.
const LINE: &[u8] = b"Vartex Standard AH003M M-Map V04";
const SAYS: usize = 0x1ec0;
const ROWS: usize = 0x0240;
const ROW: usize = 26;
/// In the first byte: that it is there, that the scan passes it, that the name is shown, and that it sends on a
/// frequency of its own.
const KIND: usize = 0;
const USED: u8 = 0x80;
const PASSED: u8 = 0x20;
const NAMED: u8 = 0x02;
const ELSEWHERE: u8 = 0x01;
const RECEIVE: usize = 2;
const SEND: usize = 6;
/// The distance in steps of 10 kHz.
const FAR: usize = 10;
const STEP: usize = 12;
const STEPS: [u32; 7] = [5000, 10_000, 12_500, 15_000, 20_000, 25_000, 50_000];
/// Where it sends, and which tone or code counts.
const WAY: usize = 13;
const BELOW: u8 = 0x20;
const ABOVE: u8 = 0x10;
const TONE: usize = 14;
const CODE: usize = 15;
/// How it is heard, and the power.
const LAST: usize = 16;
const AIR: u8 = 0x80;
const NAME: Range<usize> = 18..24;
const LETTERS: &[u8] = b"!\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^ _";
const OWN_BAND: &str =
    "The channels 1 to 120 are those of the band of 2 m, those from 121 on are those of 70 cm";
const SAME: &str = "The radio has one tone or one code for a channel, the same in both directions";

pub(crate) const FT7100: Facts = Facts {
    model: "FT-7100M",
    numbers: 1..2 * SIDE + 1,
    letters: NAME.end - NAME.start,
    bands: &[(108_000_000, 180_000_000), (320_000_000, 999_990_000)],
    is_coarse: true,
    has_power: true,
    has_middle: true,
    can_only_listen: false,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    baud: 9600,
    piece: 32,
    block: 32,
    layout: &Rows,
    speech: Speech::Copied(&Copied {
        model: LINE,
        parts: Parts::Named(16, 32),
        is_slow: true,
        hand: Hand {
            prepare: "Switch the radio on while you hold TONE and REV",
            give: "Press TONE on the radio",
            take: "Press REV on the radio so that it shows CLONE RX",
        },
    }),
    also: &["FT-7100"],
    // What it is, is kept beside the memory: nothing in the memory says it for sure.
    name: Named::Nowhere,
    ..vx::FT1802
};

/// Whether a file of this length is of this radio: its memory says so.
pub(crate) fn is_ft7100(file: &[u8]) -> bool {
    file.get(SAYS..).is_some_and(|says| says.starts_with(LINE))
}

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let place = match number - 1 {
            place if place < SIDE => place,
            place => place + LIMITS,
        };
        let start = ROWS + place * ROW;
        start..start + ROW
    }

    fn hz(bytes: &[u8]) -> u32 {
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    }

    /// Which tone or code counts, as the radio says it: `None` if it cannot have that.
    fn squelch(channel: &Channel) -> Option<u8> {
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) => Some(0),
            (Tone::Ctcss(_), Tone::None) => Some(1),
            (send @ Tone::Ctcss(_), receive) if send == receive => Some(2),
            (send @ Tone::Dcs(_, false), receive) if send == receive => Some(4),
            _ => None,
        }
    }

    /// Where it sends, and the distance in steps of 10 kHz if it keeps one.
    fn way(channel: &Channel) -> (u8, Option<u16>) {
        let receive = channel.receive;
        let send = channel.send.unwrap_or(receive);
        let far = send.abs_diff(receive);
        let steps = u16::try_from(far / 10_000).ok();
        match (send, steps) {
            (send, _) if send == receive => (0, None),
            (send, Some(steps)) if far.is_multiple_of(10_000) && far < 100_000_000 => {
                (if send < receive { BELOW } else { ABOVE }, Some(steps))
            }
            _ => (ELSEWHERE, None),
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = Self::hz(&row[RECEIVE..]);
        let far = u32::from(u16::from_le_bytes([row[FAR], row[FAR + 1]])) * 10_000;
        let tone = TONES.get(usize::from(row[TONE])).copied();
        let tone = tone.map_or(Tone::None, Tone::Ctcss);
        let code = Tone::at(2, row[CODE]);
        // With the third kind a bell rings as well.
        let (send_tone, receive_tone) = match row[WAY] & 7 {
            1 => (tone, Tone::None),
            2 | 3 => (tone, tone),
            4 => (code, code),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter().filter(|l| LETTERS.contains(l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match (row[WAY] & (BELOW | ABOVE), row[KIND] & ELSEWHERE) {
                (ABOVE, _) => receive.checked_add(far),
                (BELOW, _) => receive.checked_sub(far),
                (_, ELSEWHERE) => Some(Self::hz(&row[SEND..])),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: match row[LAST] & 3 {
                0 => Power::Low,
                3 => Power::High,
                _ => Power::Middle,
            },
            wide: true,
            scan: row[KIND] & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let is_new = self.is_free(memory, number);
        let row = &mut memory[Self::row(number)];
        let Some(channel) = channel else {
            row[KIND] &= !USED;
            return;
        };
        let receive = channel.receive;
        let send = channel.send.unwrap_or(receive);
        row[RECEIVE..SEND].copy_from_slice(&receive.to_le_bytes());
        row[SEND..FAR].copy_from_slice(&send.to_le_bytes());
        let (way, steps) = Self::way(channel);
        if let Some(steps) = steps {
            row[FAR..STEP].copy_from_slice(&steps.to_le_bytes());
        }
        let kind = Self::squelch(channel).unwrap_or(0);
        // The bell of a channel that waits for its tone stays.
        let kind = match (kind, row[WAY] & 7) {
            (2, 3) if !is_new => 3,
            _ => kind,
        };
        row[WAY] = row[WAY] & !(BELOW | ABOVE | 7) | (way & (BELOW | ABOVE)) | kind;
        match channel.send_tone {
            Tone::Ctcss(_) => row[TONE] = channel.send_tone.place().map_or(row[TONE], |p| p.1),
            Tone::Dcs(..) => row[CODE] = channel.send_tone.place().map_or(row[CODE], |p| p.1),
            Tone::None => {}
        }
        // A step that the frequency is on, the one it had if that still fits.
        let fits = |step: &u32| receive.is_multiple_of(*step);
        let had = usize::from(row[STEP] & 0x0f);
        let step = match STEPS.get(had).is_some_and(fits) {
            true => had,
            false => STEPS.iter().position(fits).unwrap_or(0),
        };
        row[STEP] = row[STEP] & 0xf0 | step as u8;
        // Airplanes are heard in their own way.
        if is_new {
            let air = (108_000_000..137_000_000).contains(&receive);
            row[LAST] = row[LAST] & !AIR | if air { AIR } else { 0 };
        }
        let power = match (channel.power, row[LAST] & 3) {
            (Power::Low, _) => 0,
            (Power::High, _) => 3,
            // It has two between low and high.
            (Power::Middle, 1) => 1,
            (Power::Middle, _) => 2,
        };
        row[LAST] = row[LAST] & !3 | power;
        let name = channel.name.trim_end();
        let passed = if channel.scan { 0 } else { PASSED };
        let named = if name.is_empty() { 0 } else { NAMED };
        let elsewhere = way & ELSEWHERE;
        row[KIND] = row[KIND] & !(PASSED | NAMED | ELSEWHERE) | USED | passed | named | elsewhere;
        row[NAME].fill(b' ');
        for (to, letter) in row[NAME].iter_mut().zip(name.bytes()) {
            let letter = letter.to_ascii_uppercase();
            *to = if LETTERS.contains(&letter) {
                letter
            } else {
                b' '
            };
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)][KIND] & USED == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        Self::squelch(channel).map(|_| ()).ok_or(SAME.into())
    }

    fn takes(&self, number: usize, channel: &Channel) -> Result<(), String> {
        match (number - 1) / SIDE * SIDE == self.behind(channel.receive) {
            true => Ok(()),
            false => Err(OWN_BAND.into()),
        }
    }

    fn behind(&self, receive: u32) -> usize {
        if receive < 250_000_000 { 0 } else { SIDE }
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_of_each_band() {
        let mut memory = vec![0; SIZE];
        let channel = Channel {
            name: "DB0XYZ".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: true,
            scan: false,
        };
        assert!(Rows.fits(&channel).is_ok());
        assert!(Rows.takes(120, &channel).is_ok());
        assert!(Rows.takes(121, &channel).is_err());
        assert!(Rows.is_free(&memory, 2));
        Rows.write(&mut memory, 2, Some(&channel));
        assert_eq!(Rows.channel(&memory, 2), Some(channel.clone()));
        let row = ROWS + ROW;
        assert_eq!(
            memory[row..row + 18],
            [
                0xa2, 0, 0xd4, 0xde, 0xad, 0x08, 0x14, 0xb7, 0xa4, 0x08, 60, 0, 2, 0x22, 8, 0, 2, 0
            ]
        );
        assert_eq!(memory[row + 18..row + ROW], *b"DB0XYZ\0\0");
        // The first one of 70 cm comes behind the limits of the scans of 2 m.
        let far = Channel {
            name: "up".into(),
            receive: 433_500_000,
            send: Some(145_500_000),
            send_tone: Tone::Dcs(23, false),
            receive_tone: Tone::Dcs(23, false),
            power: Power::Low,
            scan: true,
            ..channel.clone()
        };
        assert!(Rows.takes(121, &far).is_ok());
        Rows.write(&mut memory, 121, Some(&far));
        let row = ROWS + 130 * ROW;
        assert_eq!(memory[row], USED | NAMED | ELSEWHERE);
        assert_eq!(memory[row + WAY], 4);
        assert_eq!(memory[row + 18..row + 24], *b"UP    ");
        let read = Rows.channel(&memory, 121).unwrap();
        assert_eq!(read.name, "UP");
        assert_eq!((read.receive, read.send), (far.receive, far.send));
        assert_eq!(read.power, Power::Low);
        Rows.write(&mut memory, 121, None);
        assert!(Rows.is_free(&memory, 121));
        let turned = Channel {
            send_tone: Tone::Dcs(23, true),
            receive_tone: Tone::Dcs(23, true),
            ..channel
        };
        assert!(!Rows.knows(turned.send_tone));
    }

    #[test]
    fn the_memory_says_what_it_is() {
        let mut file = vec![0; SIZE];
        assert!(!is_ft7100(&file));
        file[SAYS..SAYS + LINE.len()].copy_from_slice(LINE);
        assert!(is_ft7100(&file));
    }
}
