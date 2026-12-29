// SPDX-License-Identifier: MPL-2.0

//! The Yaesu FT-8800 and FT-8900 for cars, which copy their memory like the FT-7800 in `yaesu.rs`.
//!
//! A channel has 16 bytes with its name in them. How far away it sends is kept in the two highest bits of the last
//! four letters. The FT-8800 has two lists of channels, one for each of its sides; here the right side follows the
//! left one.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Speech};
use crate::yaesu::{Copied, FT7800, Hand, Parts, frequency, frequency_bytes};

const ROW: usize = 16;
/// Whether it is there and the way to the frequency it sends on.
const KIND: usize = 0;
const USED: u8 = 0x80;
const BELOW: u8 = 2;
const ABOVE: u8 = 3;
const WRITTEN: u8 = 4;
const RECEIVE: usize = 1;
/// The power in two bits and which tones count in the lowest two.
const SQUELCH: usize = 4;
const SEND: usize = 5;
const TONE: usize = 8;
/// Beside the code: whether the letters behind it are a name.
const CODE: usize = 9;
const NAMED: u8 = 0x80;
const NAME: Range<usize> = 10..16;
/// The letters that carry the distance, two bits each, in steps of 50 kHz.
const CARRIED: Range<usize> = 12..16;
const STEP: u32 = 50_000;
const SPACE: u8 = 36;
/// From the highest to the lowest. Two of them are in the middle.
const POWERS: [Power; 4] = [Power::High, Power::Middle, Power::Middle, Power::Low];

const SHOWN: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ          *+,- /|      [ ] _";
const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ *+,-/|[]_";

/// Where one of them has its channels, and which bits differ.
pub(crate) struct Twin {
    /// Where the lists begin, and how many channels each has.
    lists: &'static [usize],
    each: usize,
    /// The last byte, the sum of everything before it.
    sum: usize,
    /// The bit in the first byte for a narrow channel, or the one beside the power.
    narrow: (usize, u8),
    /// The bit that says the name is shown.
    shown: (usize, u8),
    /// Whether it keeps the step, which frequencies between the others need.
    has_step: bool,
    /// The bit for a channel that the scan passes, if it is in the row.
    passed: Option<u8>,
    /// The bit for a channel that the second side may have too, and the frequencies that it reaches.
    second: Option<(u8, Range<u32>)>,
}

const FT8800_ROWS: Twin = Twin {
    lists: &[0x0948, 0x2948],
    each: 512,
    sum: 0x56c8,
    narrow: (KIND, 0x20),
    shown: (TONE, 0x80),
    has_step: true,
    passed: None,
    second: None,
};

const FT8900_ROWS: Twin = Twin {
    lists: &[0x0708],
    each: 799,
    sum: 0x39c8,
    narrow: (SQUELCH, 0x40),
    shown: (SQUELCH, 0x20),
    has_step: false,
    passed: Some(0x20),
    second: Some((0x10, 108_000_000..480_000_001)),
};

const HAND: Hand = Hand {
    prepare: "Switch the radio on while you hold the left V/M, turn the right knob to CLONE START and press SET",
    give: "Press the left V/M on the radio",
    take: "Press the left LOW on the radio so that it shows CLONE -RX-",
};

pub(crate) const FT8800: Facts = Facts {
    model: "FT-8800",
    numbers: 1..1025,
    size: 0x56c9,
    read: &[0..0x56c9],
    layout: &FT8800_ROWS,
    speech: Speech::Copied(&Copied {
        model: b"AH018",
        parts: Parts::Each(64),
        is_slow: true,
        hand: HAND,
    }),
    also: &[],
    ..FT7800
};

pub(crate) const FT8900: Facts = Facts {
    model: "FT-8900",
    numbers: 1..800,
    bands: &[
        (28_000_000, 29_700_000),
        (50_000_000, 54_000_000),
        (108_000_000, 180_000_000),
        (320_000_000, 480_000_000),
        (700_000_000, 985_000_000),
    ],
    size: 0x39c9,
    read: &[0..0x39c9],
    layout: &FT8900_ROWS,
    speech: Speech::Copied(&Copied {
        model: b"AH008",
        parts: Parts::Each(64),
        is_slow: true,
        hand: HAND,
    }),
    also: &[],
    ..FT7800
};

impl Twin {
    fn row(&self, number: usize) -> usize {
        let place = number - 1;
        self.lists[place / self.each] + place % self.each * ROW
    }

    fn sum_up(&self, memory: &mut [u8]) {
        let sum = memory[..self.sum].iter();
        memory[self.sum] = sum.fold(0, |sum, b| sum.wrapping_add(*b));
    }
}

impl Layout for Twin {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = self.row(number);
        vec![row..row + ROW]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[self.row(number)..][..ROW];
        if row[KIND] & USED == 0 {
            return None;
        }
        let receive = frequency(&row[RECEIVE..])?;
        let carried = row[CARRIED].iter();
        let distance = carried.fold(0, |all, l| all << 2 | u32::from(l >> 6)) * STEP;
        let send = match row[KIND] & 7 {
            BELOW => receive.checked_sub(distance),
            ABOVE => receive.checked_add(distance),
            WRITTEN => frequency(&row[SEND..]),
            _ => Some(receive),
        };
        let tone = Tone::at(1, row[TONE] & 0x3f);
        let code = Tone::at(2, row[CODE] & 0x7f);
        let (send_tone, receive_tone) = match row[SQUELCH] & 3 {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            3 => (code, code),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter();
        let letters = letters.map(|l| char::from(SHOWN[usize::from(*l & 0x3f)]));
        let is_named = row[CODE] & NAMED != 0;
        let name: String = letters
            .take(if is_named { NAME.len() } else { 0 })
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send,
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[SQUELCH] >> 2 & 3)],
            wide: row[self.narrow.0] & self.narrow.1 == 0,
            scan: self.passed.is_none_or(|bit| row[KIND] & bit == 0),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let place = self.row(number);
        let Some(channel) = channel else {
            memory[place + KIND] &= !USED;
            self.sum_up(memory);
            return;
        };
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[place..place + ROW];
        if row[KIND] & USED == 0 {
            row.fill(0);
            row[NAME].fill(SPACE);
        }
        row[KIND] |= USED;
        let (at, bit) = self.narrow;
        row[at] = row[at] & !bit | if channel.wide { 0 } else { bit };
        let receive = frequency_bytes(channel.receive);
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&receive);
        if self.has_step && receive[0] & 0x40 != 0 {
            row[SQUELCH] = row[SQUELCH] & !0x70 | 2 << 4;
        }
        if is_new || (channel.send, channel.receive) != (old.send, old.receive) {
            let send = channel.send.unwrap_or(channel.receive);
            let far = send.abs_diff(channel.receive);
            let (way, steps, written) = match far {
                0 => (0, 0, 0),
                _ if far.is_multiple_of(STEP) && far / STEP < 256 => {
                    let way = if send > channel.receive { ABOVE } else { BELOW };
                    (way, far / STEP, 0)
                }
                _ => (WRITTEN, 0, send),
            };
            row[KIND] = row[KIND] & !7 | way;
            for (at, letter) in row[CARRIED].iter_mut().rev().enumerate() {
                *letter = *letter & 0x3f | ((steps >> (2 * at) & 3) as u8) << 6;
            }
            row[SEND..SEND + 3].copy_from_slice(&frequency_bytes(written));
        }
        if is_new || (channel.send_tone, channel.receive_tone) != (old.send_tone, old.receive_tone)
        {
            let squelch = match (channel.send_tone, channel.receive_tone) {
                (Tone::None, _) => 0,
                (Tone::Dcs(..), _) => 3,
                (_, Tone::None) => 1,
                _ => 2,
            };
            row[SQUELCH] = row[SQUELCH] & !3 | squelch;
            match channel.send_tone.place() {
                Ok((1, at)) => row[TONE] = row[TONE] & 0xc0 | at,
                Ok((2, at)) => row[CODE] = row[CODE] & 0x80 | at,
                _ => {}
            }
        }
        if is_new || channel.power != old.power {
            let power = POWERS.iter().position(|p| *p == channel.power);
            row[SQUELCH] = row[SQUELCH] & !0x0c | (power.unwrap_or(0) as u8) << 2;
        }
        if is_new || channel.name != old.name {
            let letters = channel.name.bytes().chain(std::iter::repeat(b' '));
            for (to, letter) in row[NAME].iter_mut().zip(letters) {
                let at = SHOWN.iter().position(|s| *s == letter.to_ascii_uppercase());
                *to = *to & 0xc0 | at.map_or(SPACE, |a| a as u8);
            }
            row[CODE] |= NAMED;
            let (at, bit) = self.shown;
            let is_shown = !channel.name.trim().is_empty();
            row[at] = row[at] & !bit | if is_shown { bit } else { 0 };
        }
        if let Some(bit) = self.passed {
            row[KIND] = row[KIND] & !(3 * bit) | if channel.scan { 0 } else { bit };
        }
        if let Some((bit, reached)) = &self.second {
            let is_reached = reached.contains(&channel.receive);
            row[KIND] = row[KIND] & !bit | if is_reached { *bit } else { 0 };
        }
        self.sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[self.row(number) + KIND] & USED == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn can_skip(&self) -> bool {
        self.passed.is_some()
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let all = [Some(channel.receive), channel.send];
        if all.iter().flatten().any(|f| !f.is_multiple_of(2500)) {
            return Err("The radio only has frequencies in steps of 2.5 kHz".into());
        }
        let problem = match (channel.send_tone, channel.receive_tone) {
            (Tone::Dcs(..), Tone::None) => "The radio cannot send a code without waiting for it",
            (_, Tone::None) => return Ok(()),
            (Tone::None, _) => "The radio cannot wait for a tone or a code that it does not send",
            (send, receive) if send != receive => {
                "The radio has one tone or one code for a channel, the same in both directions"
            }
            _ => return Ok(()),
        };
        Err(problem.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel() -> Channel {
        Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: false,
            scan: true,
            ..Default::default()
        }
    }

    #[test]
    fn two_sides() {
        let rows = &FT8800_ROWS;
        let mut memory = vec![0; 0x56c9];
        let mut channel = channel();
        // The first channel of the right side.
        rows.write(&mut memory, 513, Some(&channel));
        let row = &memory[0x2948..][..ROW];
        assert_eq!(
            row[..10],
            [0xa2, 0x41, 0x45, 0x61, 0x2d, 0, 0, 0, 0x88, 0x80]
        );
        // Twelve steps of 50 kHz in the highest bits of the last letters.
        assert_eq!(row[NAME], [13, 11, 0, 33, 0xc0 | 34, SPACE]);
        assert_eq!(rows.channel(&memory, 513).as_ref(), Some(&channel));
        assert!(rows.is_free(&memory, 1));
        assert!(!rows.can_skip());
        let sum = memory[..0x56c8].iter().fold(0u8, |s, b| s.wrapping_add(*b));
        assert_eq!(memory[0x56c8], sum);
        // A new name leaves the distance where it is.
        channel.name = "RELAIS".into();
        rows.write(&mut memory, 513, Some(&channel));
        assert_eq!(rows.channel(&memory, 513).as_ref(), Some(&channel));
        channel.send = Some(439_000_000);
        channel.send_tone = Tone::Dcs(23, false);
        channel.receive_tone = Tone::Dcs(23, false);
        rows.write(&mut memory, 513, Some(&channel));
        let row = &memory[0x2948..][..ROW];
        assert_eq!(row[KIND] & 7, WRITTEN);
        assert_eq!(row[SEND..TONE], [0x04, 0x39, 0x00]);
        assert_eq!(rows.channel(&memory, 513).as_ref(), Some(&channel));
        rows.write(&mut memory, 513, None);
        assert!(rows.is_free(&memory, 513));
    }

    #[test]
    fn one_list_with_more_in_a_row() {
        let rows = &FT8900_ROWS;
        let mut memory = vec![0; 0x39c9];
        let mut channel = channel();
        channel.scan = false;
        rows.write(&mut memory, 2, Some(&channel));
        let row = &memory[0x0708 + ROW..][..ROW];
        // Passed by the scan, and for the second side too.
        assert_eq!(row[KIND], USED | 0x20 | 0x10 | BELOW);
        assert_eq!(row[SQUELCH], 0x40 | 0x20 | 3 << 2 | 1);
        assert_eq!(rows.channel(&memory, 2).as_ref(), Some(&channel));
        channel.receive = 29_600_000;
        channel.send = Some(29_500_000);
        channel.name = String::new();
        rows.write(&mut memory, 2, Some(&channel));
        let row = &memory[0x0708 + ROW..][..ROW];
        assert_eq!(row[KIND], USED | 0x20 | BELOW);
        assert_eq!(row[SQUELCH] & 0x20, 0);
        assert_eq!(row[NAME], [SPACE, SPACE, SPACE, SPACE, SPACE, 0x80 | SPACE]);
        assert_eq!(rows.channel(&memory, 2).as_ref(), Some(&channel));
    }
}
