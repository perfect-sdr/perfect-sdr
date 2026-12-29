// SPDX-License-Identifier: MPL-2.0

//! The TYT TH-UV8000.
//!
//! A channel has 32 bytes with its name inside. One bit elsewhere says that it is free, and another one that the
//! radio passes it when it scans.

use std::ops::Range;

use crate::channel::{Channel, Power};
use crate::family::{Facts, Layout, Named, Speech};
use crate::ft4::YES;
use crate::program::{self, Hears, Words};
use crate::uvf8d::{tone, tone_bytes};

const NUMBERS: Range<usize> = 1..129;
const ROWS: usize = 0x0010;
const ROW: usize = 32;
/// One bit for each channel, the lowest one first.
const FREE: usize = 0x1190;
const PASSED: usize = 0x11a0;
const RECEIVE_TONE: usize = 8;
const SEND_TONE: usize = 10;
const SWITCHES: usize = 12;
const WIDE: u8 = 0x80;
const HIGH: u8 = 0x04;
/// Its letters count from the space.
const NAME: Range<usize> = 18..25;
const SILENT: [u8; 4] = [0xff; 4];
const ALPHABET: &[u8] =
    b" !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_`abcdefghijklmnopqrstuvwxyz";

pub(crate) const UV8000: Facts = Facts {
    maker: "TYT",
    model: "TH-UV8000",
    numbers: NUMBERS,
    letters: 7,
    bands: &[
        (87_500_000, 107_900_000),
        (136_000_000, 174_000_000),
        (220_000_000, 260_000_000),
        (400_000_000, 520_000_000),
    ],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x1300,
    read: &[0..0x1300],
    own: &[],
    settings: &[],
    baud: 4800,
    piece: 0x10,
    block: 0x10,
    layout: &Rows,
    speech: Speech::Words(Words {
        hello: &[b"PROGRAMa"],
        steps: &[
            (b"PROGRAMb", Hears::Word(&[YES])),
            (&[2], Hears::Name(8)),
            // It is not known for sure what it says to these two.
            (b"MTC88CUMHS3E7BN-", Hears::Some(1)),
            (&[YES], Hears::Some(1)),
        ],
        thanks: false,
        tells_place: false,
        end: b"E",
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

struct Rows;

/// In steps of 10 Hz, the lowest byte first.
fn frequency(four: &[u8]) -> Option<u32> {
    let steps = u32::from_le_bytes([four[0], four[1], four[2], four[3]]);
    steps.checked_mul(10).filter(|f| *f > 0)
}

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + (number - NUMBERS.start) * ROW;
        start..start + ROW
    }

    fn bit(list: usize, number: usize) -> (usize, u8) {
        let place = number - NUMBERS.start;
        (list + place / 8, 1 << (place % 8))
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
        vec![Self::bit(FREE, number), Self::bit(PASSED, number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = frequency(&row[..4])?;
        let (at, bit) = Self::bit(PASSED, number);
        let name = row[NAME].iter().map(|b| char::from(b.saturating_add(32)));
        let name: String = name.filter(|c| c.is_ascii_graphic() || *c == ' ').collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[4..8] == SILENT {
                true => None,
                false => frequency(&row[4..8]),
            },
            receive_tone: tone(&row[RECEIVE_TONE..]),
            send_tone: tone(&row[SEND_TONE..]),
            power: match row[SWITCHES] & HIGH {
                0 => Power::Low,
                _ => Power::High,
            },
            wide: row[SWITCHES] & WIDE != 0,
            scan: memory[at] & bit == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let Some(channel) = channel else {
            memory[Self::row(number)][..4].fill(0xff);
            Self::set(memory, FREE, number, true);
            Self::set(memory, PASSED, number, true);
            return;
        };
        Self::set(memory, FREE, number, false);
        Self::set(memory, PASSED, number, !channel.scan);
        let row = &mut memory[Self::row(number)];
        row[..4].copy_from_slice(&(channel.receive / 10).to_le_bytes());
        let send = channel
            .send
            .map_or(SILENT, |send| (send / 10).to_le_bytes());
        row[4..8].copy_from_slice(&send);
        row[RECEIVE_TONE..SEND_TONE].copy_from_slice(&tone_bytes(channel.receive_tone));
        row[SEND_TONE..SEND_TONE + 2].copy_from_slice(&tone_bytes(channel.send_tone));
        let mut switches = row[SWITCHES] & !(WIDE | HIGH);
        switches |= if channel.wide { WIDE } else { 0 };
        switches |= if channel.power == Power::Low { 0 } else { HIGH };
        row[SWITCHES] = switches;
        let name = format!("{:7}", channel.name);
        for (to, letter) in row[NAME].iter_mut().zip(name.bytes()) {
            *to = letter.saturating_sub(32);
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)][0] == 0xff
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Tone;

    #[test]
    fn a_row_and_its_bits() {
        let mut memory = vec![0xff; 0x1300];
        let channel = Channel {
            name: "Db0xy".into(),
            receive: 439_012_500,
            send: Some(431_412_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Dcs(754, true),
            power: Power::High,
            wide: true,
            scan: true,
        };
        memory[Rows::row(10)].fill(0);
        Rows.write(&mut memory, 10, Some(&channel));
        let row = &memory[Rows::row(10)];
        assert_eq!(row[..8], [0x42, 0xe1, 0x9d, 0x02, 0x82, 0x48, 0x92, 0x02]);
        assert_eq!(row[8..12], [0x54, 0xc7, 0x85, 0x08]);
        assert_eq!(row[SWITCHES], WIDE | HIGH);
        assert_eq!(row[NAME], [36, 66, 16, 88, 89, 0, 0]);
        assert_eq!((memory[FREE + 1], memory[PASSED + 1]), (0xfd, 0xfd));
        assert_eq!(Rows.channel(&memory, 10), Some(channel));
        Rows.write(&mut memory, 10, None);
        assert!(Rows.is_free(&memory, 10));
        assert_eq!(memory[FREE + 1], 0xff);
    }
}
