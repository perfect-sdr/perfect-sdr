// SPDX-License-Identifier: MPL-2.0

//! The Yaesu FT-1500M for the car.
//!
//! It copies its memory like the other Yaesu radios when a key is pressed. A channel has 16 bytes, and a byte
//! elsewhere says whether it is there and whether the radio passes it when it scans.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Speech};
use crate::vx::{self, distance, is_between, khz, khz_bytes};
use crate::yaesu::{Copied, Hand, Parts};

const NUMBERS: Range<usize> = 0..130;
const SIZE: usize = 3979;
const SUM: usize = SIZE - 1;
/// A byte for each channel.
const MARKS: usize = 0x002a;
const THERE: u8 = 1;
const SHOWN: u8 = 2;
const PASSED: u8 = 4;
const ROWS: usize = 0x00ca;
const ROW: usize = 16;
const NARROW: u8 = 0x20;
/// The step in which it is tuned, in the lowest three bits.
const STEP: usize = 1;
const TWELVE: u8 = 2;
const RECEIVE: usize = 2;
const TONE: usize = 5;
const NAME: Range<usize> = 6..12;
/// How far away it sends, in steps of 100 kHz.
const DISTANCE: usize = 13;
/// Where it sends in the lowest two bits, the power above, and above that whether a tone is sent or also needed.
const WAY: usize = 15;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const POWERS: [Power; 4] = [Power::Low, Power::Middle, Power::Middle, Power::High];
const LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-/?()?_";
const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-/?()_";
const END: u8 = 0xff;

pub(crate) const FT1500: Facts = Facts {
    model: "FT-1500M",
    numbers: NUMBERS,
    bands: &[(137_000_000, 174_000_000)],
    size: SIZE,
    read: &[0..SIZE],
    baud: 9600,
    layout: &Rows,
    speech: Speech::Copied(&Copied {
        model: b"AH4N0",
        parts: Parts::Rest(&[10, 16], 8),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold MHz, LOW and D/MR",
            give: "Press MHz on the radio",
            take: "Press D/MR on the radio so that it shows WAIT",
        },
    }),
    ..vx::FT1802
};

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + number * ROW;
        start..start + ROW
    }

    fn sum_up(memory: &mut [u8]) {
        memory[SUM] = memory[..SUM].iter().fold(0, |sum, b| sum.wrapping_add(*b));
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number), MARKS + number..MARKS + number + 1]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = Some(distance(khz(&row[RECEIVE..])?)).filter(|f| *f > 0)?;
        let far = u32::from(row[DISTANCE]) * 100_000;
        let tone = Tone::at(1, row[TONE] & 0x3f);
        let (send_tone, receive_tone) = match row[WAY] >> 4 & 3 {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter().take_while(|l| **l != END);
        let letters = letters.filter_map(|l| LETTERS.get(usize::from(*l & 0x7f)));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[WAY] & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[WAY] >> 2 & 3)],
            wide: row[0] & NARROW == 0,
            scan: memory[MARKS + number] & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let Some(channel) = channel else {
            memory[MARKS + number] &= !SHOWN;
            Self::sum_up(memory);
            return;
        };
        let is_new = memory[MARKS + number] & THERE == 0;
        let is_first = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[Self::row(number)];
        if is_new {
            row.fill(0);
        }
        row[0] = row[0] & !NARROW | if channel.wide { 0 } else { NARROW };
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(channel.receive / 1000));
        if is_between(channel.receive) {
            row[STEP] = row[STEP] & !7 | TWELVE;
        }
        let send = channel.send.unwrap_or(channel.receive);
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        row[DISTANCE] = (send.abs_diff(channel.receive) / 100_000) as u8;
        row[WAY] = row[WAY] & !3 | way;
        let tones = (channel.send_tone, channel.receive_tone);
        if is_first || tones != (old.send_tone, old.receive_tone) {
            let squelch = match tones {
                (Tone::None, _) => 0,
                (_, Tone::None) => 1,
                _ => 2,
            };
            row[WAY] = row[WAY] & !0x30 | squelch << 4;
            if let Ok((1, at)) = channel.send_tone.place() {
                row[TONE] = at;
            }
        }
        if is_first || channel.power != old.power {
            let power = POWERS
                .iter()
                .rposition(|p| *p == channel.power)
                .unwrap_or(3);
            row[WAY] = row[WAY] & !0x0c | (power as u8) << 2;
        }
        if is_first || channel.name != old.name {
            row[NAME].fill(END);
            for (to, letter) in row[NAME].iter_mut().zip(channel.name.bytes()) {
                let letter = letter.to_ascii_uppercase();
                let at = ALPHABET.iter().position(|s| *s == letter);
                *to = at.map_or(36, |a| if a > 42 { 44 } else { a as u8 });
            }
        }
        let mark = memory[MARKS + number] | THERE | SHOWN;
        memory[MARKS + number] = mark & !PASSED | if channel.scan { 0 } else { PASSED };
        Self::sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let mark = memory[MARKS + number];
        mark & SHOWN == 0 || mark & THERE == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(..))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        if distance(channel.receive / 1000) != channel.receive {
            return Err(
                "The radio only has frequencies in whole kHz or in steps of 6.25 kHz".into(),
            );
        }
        if !far.is_multiple_of(100_000) || far > 25_500_000 {
            return Err("The radio sends at a distance in steps of 100 kHz, up to 25.5 MHz".into());
        }
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) | (_, Tone::None) => Ok(()),
            (send, receive) if send == receive => Ok(()),
            (Tone::None, _) => {
                Err("The radio cannot wait for a tone or a code that it does not send".into())
            }
            _ => Err("The radio has one tone for a channel, the same in both directions".into()),
        }
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_and_its_mark() {
        let mut memory = vec![0; SIZE];
        let channel = Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: false,
            scan: false,
        };
        assert!(Rows.fits(&channel).is_ok());
        Rows.write(&mut memory, 3, Some(&channel));
        let row = &memory[Rows::row(3)];
        assert_eq!(row[..6], [NARROW, TWELVE, 0x14, 0x56, 0x12, 8]);
        assert_eq!(row[NAME], [13, 11, 0, 33, 34, END]);
        assert_eq!((row[DISTANCE], row[WAY]), (6, 2 << 4 | BELOW));
        assert_eq!(memory[MARKS + 3], THERE | SHOWN | PASSED);
        assert_eq!(Rows.channel(&memory, 3), Some(channel.clone()));
        let sum = memory[..SUM]
            .iter()
            .fold(0u8, |sum, b| sum.wrapping_add(*b));
        assert_eq!(memory[SUM], sum);
        let far = Channel {
            send: Some(145_050_000),
            ..channel
        };
        assert!(Rows.fits(&far).is_err());
        Rows.write(&mut memory, 3, None);
        assert!(Rows.is_free(&memory, 3));
    }
}
