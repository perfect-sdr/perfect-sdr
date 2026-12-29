// SPDX-License-Identifier: MPL-2.0

//! The TYT TH-UVF8D.
//!
//! A channel has 32 bytes. One bit elsewhere says whether it is there, and another one whether the radio stops at
//! it when it scans. A file of it begins with the 32 bytes that the radio says about itself.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone, read_frequency, write_frequency};
use crate::family::{Facts, Layout, Named, Speech};
use crate::program::{self, Hears, Words};

const NUMBERS: Range<usize> = 1..129;
const ROW: usize = 32;
/// One bit for each channel, the lowest one first.
const THERE: usize = 0x2e40;
const SCANNED: usize = 0x2e50;
const RECEIVE_TONE: usize = 8;
const SEND_TONE: usize = 10;
/// A code instead of a tone, and whether it is the other way round.
const CODE: u16 = 0x8000;
const TURNED: u16 = 0x4000;
const SWITCHES: usize = 13;
const WIDE: u8 = 0x20;
const HIGH: u8 = 0x10;
const SCANS: u8 = 0x08;
/// Where it sends: at the same place, below or above. The distance follows.
const WAY: usize = 15;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const DISTANCE: usize = 16;
const NAME: Range<usize> = 24..31;
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789-";
const YES: u8 = b'A';

pub(crate) const UVF8D: Facts = Facts {
    maker: "TYT",
    model: "TH-UVF8D",
    numbers: NUMBERS,
    letters: 7,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 520_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: false,
    size: 0x4000,
    read: &[0..0x4000],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: 0x20,
    block: 0x20,
    layout: &Rows,
    speech: Speech::Words(Words {
        hello: &[b"\x02PROGRAM"],
        agrees: false,
        steps: &[
            (b"", Hears::Word(b"PG")),
            (&[2], Hears::Name(32)),
            (&[YES], Hears::Word(&[YES])),
        ],
        yes: YES,
        end: b"ENDR",
        end_written: b"ENDW",
        tells_place: false,
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: false,
    also: &[],
    name: Named::First,
    is_fixed: false,
};

struct Rows;

/// The digits of a number as they are written, read as sixteens.
fn as_written(number: u16) -> u16 {
    (0..4).fold(0, |all, place| {
        all | (number / 10u16.pow(place) % 10) << (4 * place)
    })
}

/// The other way. `None` if they are no digits.
fn as_counted(written: u16) -> Option<u16> {
    (0..4).rev().try_fold(0, |all, place| {
        let digit = written >> (4 * place) & 0x0f;
        (digit < 10).then_some(all * 10 + digit)
    })
}

pub(crate) fn tone(two: &[u8]) -> Tone {
    let word = u16::from_le_bytes([two[0], two[1]]);
    let number = as_counted(word & 0x3fff);
    match number {
        _ if two[0] == 0xff => Tone::None,
        Some(code) if word & CODE != 0 => Tone::Dcs(code, word & TURNED != 0),
        Some(tone) if word & CODE == 0 && tone > 0 => Tone::Ctcss(tone),
        _ => Tone::None,
    }
}

pub(crate) fn tone_bytes(tone: Tone) -> [u8; 2] {
    let word = match tone {
        Tone::None => 0xffff,
        Tone::Ctcss(tone) => as_written(tone),
        Tone::Dcs(code, is_turned) => as_written(code) | CODE | if is_turned { TURNED } else { 0 },
    };
    word.to_le_bytes()
}

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = (number - NUMBERS.start) * ROW;
        start..start + ROW
    }

    fn bit(list: usize, number: usize) -> (usize, u8) {
        let place = number - NUMBERS.start;
        (list + place / 8, 1 << (place % 8))
    }

    fn has(memory: &[u8], list: usize, number: usize) -> bool {
        let (at, bit) = Self::bit(list, number);
        memory[at] & bit != 0
    }

    fn set(memory: &mut [u8], list: usize, number: usize, is_on: bool) {
        let (at, bit) = Self::bit(list, number);
        memory[at] = memory[at] & !bit | if is_on { bit } else { 0 };
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![Self::bit(THERE, number), Self::bit(SCANNED, number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = read_frequency(&row[..4])?;
        let distance = read_frequency(&row[DISTANCE..DISTANCE + 4]).unwrap_or(0);
        let send = match row[WAY] & 3 {
            BELOW => receive.checked_sub(distance),
            ABOVE => receive.checked_add(distance),
            _ => Some(receive),
        };
        let name = row[NAME].iter().take_while(|b| **b != 0xff);
        let name: String = name.map(|b| char::from(*b)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: Some(send?),
            receive_tone: tone(&row[RECEIVE_TONE..]),
            send_tone: tone(&row[SEND_TONE..]),
            power: match row[SWITCHES] & HIGH {
                0 => Power::Low,
                _ => Power::High,
            },
            wide: row[SWITCHES] & WIDE != 0,
            scan: Self::has(memory, SCANNED, number),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let Some(channel) = channel else {
            memory[Self::row(number)].fill(0xff);
            Self::set(memory, THERE, number, false);
            Self::set(memory, SCANNED, number, false);
            return;
        };
        Self::set(memory, THERE, number, true);
        Self::set(memory, SCANNED, number, channel.scan);
        let row = &mut memory[Self::row(number)];
        if row.iter().all(|b| *b == 0xff) {
            row.fill(0);
        }
        let send = channel.send.unwrap_or(channel.receive);
        row[..4].copy_from_slice(&write_frequency(channel.receive));
        row[4..8].copy_from_slice(&write_frequency(send));
        row[RECEIVE_TONE..SEND_TONE].copy_from_slice(&tone_bytes(channel.receive_tone));
        row[SEND_TONE..SEND_TONE + 2].copy_from_slice(&tone_bytes(channel.send_tone));
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        row[WAY] = row[WAY] & !3 | way;
        let distance = write_frequency(send.abs_diff(channel.receive));
        row[DISTANCE..DISTANCE + 4].copy_from_slice(&distance);
        let mut switches = row[SWITCHES] & !(WIDE | HIGH | SCANS);
        switches |= if channel.wide { WIDE } else { 0 };
        switches |= if channel.power == Power::Low { 0 } else { HIGH };
        switches |= if channel.scan { SCANS } else { 0 };
        row[SWITCHES] = switches;
        let mut name = channel.name.trim_end().as_bytes().to_vec();
        name.resize(NAME.len(), 0xff);
        row[NAME].copy_from_slice(&name);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let row = &memory[Self::row(number)];
        row[..4] == [0xff; 4] || !Self::has(memory, THERE, number)
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_and_its_bits() {
        let mut memory = vec![0xff; 0x4000];
        memory[THERE..SCANNED + 16].fill(0);
        let channel = Channel {
            name: "DB0XY".into(),
            receive: 439_012_500,
            send: Some(431_412_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Dcs(754, true),
            power: Power::High,
            wide: true,
            scan: true,
        };
        Rows.write(&mut memory, 10, Some(&channel));
        let row = &memory[Rows::row(10)];
        assert_eq!(row[..8], [0x50, 0x12, 0x90, 0x43, 0x50, 0x12, 0x14, 0x43]);
        assert_eq!(row[8..12], [0x54, 0xc7, 0x85, 0x08]);
        assert_eq!((row[SWITCHES], row[WAY]), (WIDE | HIGH | SCANS, BELOW));
        assert_eq!(row[DISTANCE..DISTANCE + 4], [0, 0, 0x76, 0]);
        assert_eq!(&row[NAME], b"DB0XY\xff\xff");
        assert_eq!((memory[THERE + 1], memory[SCANNED + 1]), (2, 2));
        assert_eq!(Rows.channel(&memory, 10), Some(channel));
        Rows.write(&mut memory, 10, None);
        assert!(Rows.is_free(&memory, 10));
        assert_eq!(memory[THERE + 1], 0);
    }
}
