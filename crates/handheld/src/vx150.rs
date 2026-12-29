// SPDX-License-Identifier: MPL-2.0

//! The Yaesu VX-150.
//!
//! It copies its memory when a key is pressed, 32 bytes at a time. A channel has 16 bytes with its frequency in
//! digits, and its name is elsewhere. An empty channel is a row that the radio fills in one certain way.

use std::ops::Range;

use crate::channel::{Channel, TONES, Tone};
use crate::family::{Facts, Layout, Speech};
use crate::yaesu::{self, Copied, Hand, Parts};

const NUMBERS: Range<usize> = 1..200;
const SIZE: usize = 5353;
const SUM: usize = SIZE - 1;
const NAMES: usize = 0x0150;
const NAME: usize = 7;
/// Behind a name: nothing if it is shown.
const HIDDEN: u8 = 0xff;
const ROWS: usize = 0x07d8;
const ROW: usize = 16;
/// What the radio has in a row without a channel.
const EMPTY: [u8; ROW] = [0, 1, 0, 0x44, 0, 0, 0x60, 0, 0x0c, 0, 0, 0, 0xaa, 0, 2, 0];
/// In the first byte: that it is shown, that the scan passes it, where it sends and which tone or code counts.
const SHOWN: u8 = 0x80;
const PASSED: u8 = 0x40;
const BELOW: u8 = 2;
const ABOVE: u8 = 3;
/// Steps of 2.5 kHz in the highest two bits, and the band below them.
const FINE: usize = 1;
const BAND: u8 = 1;
/// Two digits of 10 kHz, and two of MHz above 100.
const NEAR: usize = 2;
const KIND: usize = 4;
const NARROW: u8 = 0x20;
/// What every channel has in the byte behind.
const USUAL: u8 = 0x10;
const FAR: usize = 6;
const TONE: usize = 8;
const CODE: usize = 9;
/// The tones that it does not have.
const NO_TONES: [u16; 11] = [
    1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995, 2065, 2291, 2541,
];
const LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ ()+-=*/";
const STEPS: &str = "The radio only has frequencies in steps of 2.5 kHz, and sends at a distance in steps of 10 kHz";
const SAME: &str = "The radio has one tone or one code for a channel, the same in both directions";

pub(crate) const VX150: Facts = Facts {
    model: "VX-150",
    numbers: NUMBERS,
    letters: NAME,
    bands: &[(136_000_000, 174_000_000)],
    has_power: false,
    size: SIZE,
    read: &[0..SIZE],
    layout: &Rows,
    speech: Speech::Copied(&Copied {
        model: b"\x0a\x01\x04\x00\x01\x24",
        parts: Parts::Each(32),
        is_slow: true,
        hand: Hand {
            prepare: "Switch the radio on while you hold PTT and the lamp key, turn the knob to CLONE and press F",
            give: "Hold PTT on the radio for a moment so that it shows SENDING",
            take: "Press MONI on the radio so that it shows SAVING",
        },
    }),
    also: &[],
    ..yaesu::VX170
};

struct Rows;

fn digits(byte: u8) -> Option<u32> {
    let (tens, ones) = (byte >> 4, byte & 0x0f);
    (tens < 10 && ones < 10).then_some(u32::from(tens * 10 + ones))
}

fn two(number: u32) -> u8 {
    (((number / 10 % 10) << 4) | (number % 10)) as u8
}

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + (number - 1) * ROW;
        start..start + ROW
    }

    fn name(number: usize) -> Range<usize> {
        let start = NAMES + (number - 1) * (NAME + 1);
        start..start + NAME + 1
    }

    fn sum_up(memory: &mut [u8]) {
        memory[SUM] = memory[..SUM].iter().fold(0, |sum, b| sum.wrapping_add(*b));
    }

    fn tones() -> impl Iterator<Item = u16> {
        TONES.into_iter().filter(|t| !NO_TONES.contains(t))
    }

    /// Which tone or code counts, as the radio says it: `None` if it cannot have that.
    fn squelch(channel: &Channel) -> Option<u8> {
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) => Some(0),
            (Tone::Ctcss(_), Tone::None) => Some(1),
            (send @ Tone::Ctcss(_), receive) if send == receive => Some(2),
            (send @ Tone::Dcs(_, false), receive) if send == receive => Some(3),
            _ => None,
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number), Self::name(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let coarse = (100 + digits(row[NEAR + 1])?) * 1_000_000 + digits(row[NEAR])? * 10_000;
        let receive = coarse + u32::from(row[FINE] >> 6) * 2500;
        let far = digits(row[FAR + 1])? * 1_000_000 + digits(row[FAR])? * 10_000;
        let tone = Self::tones().nth(usize::from(row[TONE]));
        let tone = tone.map_or(Tone::None, Tone::Ctcss);
        let code = Tone::at(2, row[CODE]);
        let (send_tone, receive_tone) = match row[0] & 3 {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            3 => (code, code),
            _ => (Tone::None, Tone::None),
        };
        let name = &memory[Self::name(number)][..NAME];
        let letters = name.iter().take_while(|l| **l != 0xff);
        let letters = letters.filter_map(|l| LETTERS.get(usize::from(*l)));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[0] >> 2 & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            wide: row[KIND] & NARROW == 0,
            scan: row[0] & PASSED == 0,
            ..Channel::default()
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let Some(channel) = channel else {
            memory[Self::row(number)].copy_from_slice(&EMPTY);
            memory[Self::name(number)].fill(0xff);
            Self::sum_up(memory);
            return;
        };
        let is_new = self.is_free(memory, number);
        let row = &mut memory[Self::row(number)];
        if is_new {
            row.copy_from_slice(&EMPTY);
            row[..KIND + 2].fill(0);
        }
        let receive = channel.receive;
        row[NEAR + 1] = two(receive / 1_000_000 - 100);
        row[NEAR] = two(receive % 1_000_000 / 10_000);
        row[FINE] = row[FINE] & 0x3e | ((receive % 10_000 / 2500) as u8) << 6 | BAND;
        let send = channel.send.unwrap_or(receive);
        let far = send.abs_diff(receive);
        row[FAR + 1] = two(far / 1_000_000);
        row[FAR] = two(far % 1_000_000 / 10_000);
        let way = match send {
            send if send < receive => BELOW,
            send if send > receive => ABOVE,
            _ => 0,
        };
        let kind = Self::squelch(channel).unwrap_or(0);
        match channel.send_tone {
            Tone::Ctcss(tone) => {
                row[TONE] = Self::tones().position(|t| t == tone).unwrap_or(0) as u8;
            }
            Tone::Dcs(..) => row[CODE] = channel.send_tone.place().map_or(0, |p| p.1),
            Tone::None => {}
        }
        let passed = if channel.scan { 0 } else { PASSED };
        row[0] = row[0] & 0x30 | SHOWN | passed | way << 2 | kind;
        let narrow = if channel.wide { 0 } else { NARROW };
        row[KIND] = row[KIND] & !NARROW | narrow;
        row[KIND + 1] = USUAL;
        let name = channel.name.trim_end();
        let to = &mut memory[Self::name(number)];
        to.fill(0xff);
        for (to, letter) in to[..NAME].iter_mut().zip(name.bytes()) {
            let letter = letter.to_ascii_uppercase();
            let at = LETTERS.iter().position(|s| *s == letter);
            *to = at.map_or(0xff, |a| a as u8);
        }
        to[NAME] = if name.is_empty() { HIDDEN } else { 0 };
        Self::sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)] == EMPTY
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => !NO_TONES.contains(&tone),
            Tone::Dcs(_, is_turned) => !is_turned,
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        if !channel.receive.is_multiple_of(2500) || !far.is_multiple_of(10_000) {
            return Err(STEPS.into());
        }
        Self::squelch(channel).map(|_| ()).ok_or(SAME.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_as_the_radio_has_it() {
        let mut memory = vec![0; SIZE];
        for number in NUMBERS {
            Rows.write(&mut memory, number, None);
            assert!(Rows.is_free(&memory, number));
        }
        let channel = Channel {
            name: "DB0XYZ".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Ctcss(885),
            wide: false,
            scan: false,
            ..Channel::default()
        };
        assert!(Rows.fits(&channel).is_ok());
        Rows.write(&mut memory, 2, Some(&channel));
        assert_eq!(Rows.channel(&memory, 2), Some(channel));
        assert_eq!(
            memory[ROWS + ROW..ROWS + 2 * ROW],
            [
                0xca, 0x41, 0x61, 0x45, 0x20, 0x10, 0x60, 0, 8, 0, 0, 0, 0xaa, 0, 2, 0
            ]
        );
        assert_eq!(
            memory[NAMES + 8..NAMES + 16],
            [13, 11, 0, 33, 34, 35, 0xff, 0]
        );
        let sum = memory[..SUM]
            .iter()
            .fold(0u8, |sum, b| sum.wrapping_add(*b));
        assert_eq!(memory[SUM], sum);
    }
}
