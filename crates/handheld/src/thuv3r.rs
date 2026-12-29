// SPDX-License-Identifier: MPL-2.0

//! The TYT TH-UV3R and the later TH-UV3R-25.
//!
//! One bit says whether a channel is free and another one whether the radio passes it when it scans. The first
//! radio counts a frequency in steps, the later one keeps both frequencies of a channel.

use std::ops::Range;

use crate::channel::{Channel, Power};
use crate::family::{Facts, Layout, Named, Speech};
use crate::program::{self, Words};
use crate::uvf8d::{tone, tone_bytes};

const NUMBERS: Range<usize> = 1..129;
const ROWS: usize = 0x0010;
const LETTERS: &[u8] = b"0123456789 -*+ABCDEFGHIJKLMNOPQRSTUVWXYZ_/";
const SPACE: u8 = 10;
/// In the first radio: the highest 2 of 24 bits say where it sends, and the lowest 17 are the frequency in steps.
const ABOVE: u32 = 1;
const BELOW: u32 = 2;
const WIDE: u32 = 1 << 20;
const FINE: u32 = 1 << 17;
const STEPS: u32 = FINE - 1;
/// In the later radio.
const WIDE_25: u8 = 0x40;
const HIGH_25: u8 = 0x04;

pub(crate) const UV3R: Facts = Facts {
    maker: "TYT",
    model: "TH-UV3R",
    numbers: NUMBERS,
    letters: 6,
    bands: &[(136_000_000, 520_000_000)],
    is_coarse: false,
    has_power: false,
    can_only_listen: false,
    counts_tones: false,
    size: 0x0910,
    read: &[0..0x0910],
    own: &[],
    settings: &[],
    baud: 2400,
    piece: 0x10,
    block: 0x10,
    layout: &Rows {
        row: 16,
        free: 0x0870,
        name: 10,
        is_later: false,
    },
    speech: Speech::Words(Words {
        hello: &[b"PROGRAMa"],
        steps: &[],
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const UV3R_25: Facts = Facts {
    model: "TH-UV3R-25",
    has_power: true,
    size: 0x0b30,
    read: &[0..0x0b30],
    layout: &Rows {
        row: 20,
        free: 0x0a80,
        name: 13,
        is_later: true,
    },
    ..UV3R
};

struct Rows {
    row: usize,
    /// One bit for each channel that is free, the lowest one first. Those that are passed follow.
    free: usize,
    name: usize,
    is_later: bool,
}

impl Rows {
    fn row(&self, number: usize) -> Range<usize> {
        let start = ROWS + (number - NUMBERS.start) * self.row;
        start..start + self.row
    }

    fn bit(&self, number: usize, is_passed: bool) -> (usize, u8) {
        let place = number - NUMBERS.start;
        let list = self.free + if is_passed { 16 } else { 0 };
        (list + place / 8, 1 << (place % 8))
    }

    fn set(&self, memory: &mut [u8], number: usize, is_passed: bool, is_on: bool) {
        let (at, bit) = self.bit(number, is_passed);
        memory[at] = memory[at] & !bit | if is_on { bit } else { 0 };
    }

    /// Where the two tones begin.
    fn tones(&self) -> usize {
        if self.is_later { 8 } else { 5 }
    }
}

/// The step in which the first radio can keep a frequency.
fn step(frequency: u32) -> Option<u32> {
    [5000, 6250]
        .into_iter()
        .find(|step| frequency.is_multiple_of(*step) && frequency / step <= STEPS)
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![self.row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![self.bit(number, false), self.bit(number, true)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[self.row(number)];
        let (receive, send, wide, power) = if self.is_later {
            let ten =
                |at: usize| u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
            let power = match row[12] & HIGH_25 {
                0 => Power::Low,
                _ => Power::High,
            };
            (
                ten(0).checked_mul(10)?,
                ten(4).checked_mul(10)?,
                row[12] & WIDE_25 != 0,
                power,
            )
        } else {
            let first = u32::from_le_bytes([row[0], row[1], row[2], 0]);
            let step = if first & FINE != 0 { 6250 } else { 5000 };
            let receive = (first & STEPS) * step;
            let far = u32::from(u16::from_le_bytes([row[3], row[4]])) * 5000;
            let send = match first >> 22 {
                ABOVE => receive.checked_add(far)?,
                BELOW => receive.checked_sub(far)?,
                _ => receive,
            };
            (receive, send, first & WIDE != 0, Power::High)
        };
        let tones = self.tones();
        let (at, bit) = self.bit(number, true);
        let name = row[self.name..self.name + 6].iter();
        let name: String = name
            .filter_map(|l| LETTERS.get(usize::from(*l)))
            .map(|l| char::from(*l))
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: Some(send),
            receive_tone: tone(&row[tones..]),
            send_tone: tone(&row[tones + 2..]),
            power,
            wide,
            scan: memory[at] & bit == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let Some(channel) = channel else {
            memory[self.row(number)].fill(0xff);
            self.set(memory, number, false, true);
            return;
        };
        if self.fits(channel).is_err() {
            return;
        }
        self.set(memory, number, false, false);
        self.set(memory, number, true, !channel.scan);
        let tones = self.tones();
        let name = self.name;
        let is_later = self.is_later;
        let row = &mut memory[self.row(number)];
        let send = channel.send.unwrap_or(channel.receive);
        if is_later {
            row[..4].copy_from_slice(&(channel.receive / 10).to_le_bytes());
            row[4..8].copy_from_slice(&(send / 10).to_le_bytes());
            let mut switches = row[12] & !(WIDE_25 | HIGH_25);
            switches |= if channel.wide { WIDE_25 } else { 0 };
            switches |= if channel.power == Power::Low {
                0
            } else {
                HIGH_25
            };
            row[12] = switches;
        } else {
            let size = step(channel.receive).unwrap_or(5000);
            let old = u32::from_le_bytes([row[0], row[1], row[2], 0]);
            let way = match send {
                send if send > channel.receive => ABOVE,
                send if send < channel.receive => BELOW,
                _ => 0,
            };
            // Three bits of which nothing is known stay as they were.
            let mut first = (old & 0x2c_0000) | (way << 22) | (channel.receive / size);
            first |= if channel.wide { WIDE } else { 0 };
            first |= if size == 6250 { FINE } else { 0 };
            row[..3].copy_from_slice(&first.to_le_bytes()[..3]);
            let far = (send.abs_diff(channel.receive) / 5000) as u16;
            row[3..5].copy_from_slice(&far.to_le_bytes());
        }
        row[tones..tones + 2].copy_from_slice(&tone_bytes(channel.receive_tone));
        row[tones + 2..tones + 4].copy_from_slice(&tone_bytes(channel.send_tone));
        let letters = format!("{:6}", channel.name.to_ascii_uppercase());
        for (to, letter) in row[name..name + 6].iter_mut().zip(letters.bytes()) {
            let at = LETTERS.iter().position(|l| *l == letter);
            *to = at.map_or(SPACE, |a| a as u8);
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let (at, bit) = self.bit(number, false);
        memory[at] & bit != 0
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        if self.is_later {
            return Ok(());
        }
        let far = channel.send.map_or(0, |s| s.abs_diff(channel.receive));
        if step(channel.receive).is_none() || !far.is_multiple_of(5000) {
            return Err("The radio only has frequencies in steps of 5 or 6.25 kHz".into());
        }
        Ok(())
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Tone;

    #[test]
    fn rows_of_both() {
        let [first, later] = [UV3R, UV3R_25].map(|f| f.layout);
        let mut memory = vec![0xff; 0x0b30];
        let channel = Channel {
            name: "DB0XY".into(),
            receive: 439_012_500,
            send: Some(431_412_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Dcs(754, true),
            power: Power::High,
            wide: true,
            scan: false,
        };
        first.write(&mut memory, 10, Some(&channel));
        let row = &memory[0x10 + 9 * 16..][..16];
        // 70242 steps of 6.25 kHz, wide, below, and three bits that were there.
        assert_eq!(row[..5], [0x62, 0x12, 0xbf, 0xf0, 0x05]);
        assert_eq!(row[5..9], [0x54, 0xc7, 0x85, 0x08]);
        assert_eq!(&row[10..], [17, 15, 0, 37, 38, SPACE]);
        assert_eq!((memory[0x0871], memory[0x0881]), (0xfd, 0xff));
        assert_eq!(first.channel(&memory, 10), Some(channel.clone()));
        let odd = Channel {
            receive: 439_001_000,
            ..channel.clone()
        };
        assert!(first.fits(&odd).is_err());
        assert!(later.fits(&odd).is_ok());
        first.write(&mut memory, 10, None);
        assert!(first.is_free(&memory, 10));

        memory.fill(0xff);
        later.write(&mut memory, 10, Some(&channel));
        let row = &memory[0x10 + 9 * 20..][..20];
        assert_eq!(row[..8], [0x42, 0xe1, 0x9d, 0x02, 0x82, 0x48, 0x92, 0x02]);
        assert_eq!(row[12] & (WIDE_25 | HIGH_25), WIDE_25 | HIGH_25);
        assert_eq!((memory[0x0a81], memory[0x0a91]), (0xfd, 0xff));
        assert_eq!(later.channel(&memory, 10), Some(channel));
    }
}
