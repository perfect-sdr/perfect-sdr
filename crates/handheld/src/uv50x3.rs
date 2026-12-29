// SPDX-License-Identifier: MPL-2.0

//! The BTECH UV-50X3, a radio for the car with three bands and two sides of 500 channels each.
//!
//! It is asked with words like many others, at a higher speed. The channels of the right side are here the
//! numbers from 500 on; each side has its own bits for what is there and what is scanned.

use std::ops::Range;

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Hears, Words};
use crate::table::{self, Flag, Names, Table, Two};

const SIZE: usize = 0x8000;
/// So many channels on each side.
const SIDE: usize = 500;
/// What it says that it is stands here in its memory too.
const SAID: Range<usize> = 0x6140..0x6148;
const NAME: &[u8] = b"VGC6600MD";
const KIND: usize = 12;

const LEFT: Table = Table {
    first: 0,
    start: 0,
    power: (KIND, 4, &[Power::Low, Power::Middle, Power::High]),
    narrow: Flag::Bit(KIND, 3, true),
    scan: Flag::Map(0x6040, true),
    used: Flag::Map(0x6000, true),
    named: Flag::Bit(KIND + 1, 4, true),
    names: Names::Apart(0x4000, 8),
    letters: 6,
    fresh: &[
        0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0, 0xff, 0xff,
    ],
    ..table::USUAL
};

const RIGHT: Table = Table {
    first: SIDE,
    start: 0x2000,
    scan: Flag::Map(0x60c0, true),
    used: Flag::Map(0x6080, true),
    names: Names::Apart(0x5000, 8),
    ..LEFT
};

pub(crate) const UV50X3: Facts = Facts {
    maker: "BTECH",
    model: "UV-50X3",
    numbers: 0..2 * SIDE,
    letters: 6,
    bands: &[(108_000_000, 250_000_000), (300_000_000, 520_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    // The end is never written.
    own: &[0x7000..SIZE],
    settings: &[],
    baud: 115_200,
    piece: 0x40,
    block: 0x40,
    layout: &Two(LEFT, SIDE, RIGHT),
    speech: Speech::Words(Words {
        hello: &[b"V66LINK"],
        agrees: false,
        steps: &[(b"", Hears::Name(9))],
        names: &[NAME],
        thanks: false,
        end: b"E",
        stutters: true,
        ..program::USUAL
    }),
    has_middle: true,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

/// Whether a file of this length is of this radio.
pub(crate) fn is_uv50x3(file: &[u8]) -> bool {
    file.get(SAID).is_some_and(|said| NAME.starts_with(said))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::{Channel, Tone};

    #[test]
    fn a_channel_of_the_right_side() {
        let layout = UV50X3.layout;
        let mut memory = vec![0xff; SIZE];
        memory[0x6000..0x6100].fill(0);
        let channel = Channel {
            name: "Relay".into(),
            receive: 439_012_500,
            send: Some(431_412_500),
            send_tone: Tone::Dcs(23, true),
            receive_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: false,
            scan: true,
        };
        layout.write(&mut memory, 700, Some(&channel));
        let at = 0x2000 + 200 * 16;
        assert_eq!(
            memory[at..at + 8],
            [0x50, 0x12, 0x90, 0x43, 0x50, 0x12, 0x14, 0x43]
        );
        assert_eq!(
            memory[at + 8..at + 14],
            [0x85, 0x08, 0x23, 0xc0, 0x18, 0x10]
        );
        assert_eq!(memory[0x5000 + 200 * 8..][..6], *b"Relay\xff");
        assert_eq!((memory[0x6080 + 25], memory[0x60c0 + 25]), (1, 1));
        assert_eq!(memory[0x6000..0x6080], [0; 0x80]);
        assert_eq!(layout.channel(&memory, 700), Some(channel));
        assert!(layout.is_free(&memory, 200));
        layout.write(&mut memory, 700, None);
        assert!(layout.is_free(&memory, 700));
        assert_eq!(memory[0x6080..0x60c0], [0; 0x40]);
    }
}
