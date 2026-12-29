// SPDX-License-Identifier: MPL-2.0

//! Retevis RT1, a strong radio for one band with 16 channels, the RT26 and the RT23.
//!
//! The RT1 is opened in two words and wants a line of letters after it said what it is. Which band it has stands in that
//! name, and it does not take the memory of the other one.

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Speech};
use crate::program::{self, Hears, Words, YES};
use crate::table::{self, Flag, Names, Table};

const SIZE: usize = 0x400;
/// Channels and how the radio is set. What is behind is never written.
const WRITTEN: usize = 0x190;
const FLAGS: usize = 12;

const LAYOUT: Table = Table {
    power: (FLAGS, 0, &[Power::Low, Power::High]),
    narrow: Flag::Bit(FLAGS, 2, false),
    scan: Flag::Bit(FLAGS, 3, false),
    fresh: &[0xff],
    keeps: 3,
    ..table::USUAL
};

pub(crate) const RT1: Facts = Facts {
    maker: "Retevis",
    model: "RT1",
    bands: &[(134_000_000, 175_000_000), (400_000_000, 521_000_000)],
    is_coarse: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[WRITTEN..SIZE],
    settings: &[],
    baud: 2400,
    piece: 16,
    block: 16,
    layout: &LAYOUT,
    speech: Speech::Words(Words {
        hello: &[b"PROGRAMa"],
        steps: &[
            (b"PROGRAMb", Hears::Word(&[YES])),
            (&[2], Hears::Name(16)),
            (b"MXT8KCUMHS1X7BN/", Hears::Word(&[0xb2])),
            (&[YES], Hears::Word(&[YES])),
        ],
        names: &[b"PXT8K"],
        end: b"E",
        ..program::USUAL
    }),
    also: &[],
    ..bf888s::FACTS
};

/// Bits in the last bytes of a channel of the RT23.
const LATER: usize = 14;

const RT23_LAYOUT: Table = Table {
    power: (LATER, 4, &[Power::Low, Power::High]),
    narrow: Flag::Bit(LATER, 3, true),
    scan: Flag::Map(0x0d30, true),
    used: Flag::Map(0x0d20, true),
    names: Names::Apart(0x08d0, 8),
    letters: 7,
    ..table::USUAL
};

/// Retevis RT23, which has two receivers and 128 channels with names.
pub(crate) const RT23: Facts = Facts {
    maker: "Retevis",
    model: "RT23",
    numbers: 1..129,
    letters: 7,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 480_000_000)],
    is_coarse: false,
    size: 0x1000,
    read: &[0..0x1000],
    own: &[0x0ec0..0x1000],
    settings: &[],
    baud: 9600,
    piece: 16,
    block: 16,
    layout: &RT23_LAYOUT,
    speech: Speech::Words(Words {
        hello: &[b"PROIUAM"],
        names: &[b"P31183"],
        has_sum: true,
        thanks: false,
        end: b"E",
        is_slow: true,
        ..program::USUAL
    }),
    also: &[],
    ..bf888s::FACTS
};

const RT26_LAYOUT: Table = Table {
    narrow: Flag::Bit(FLAGS, 3, false),
    scan: Flag::Bit(FLAGS, 4, false),
    ..LAYOUT
};

/// Retevis RT26, which is opened like the RT1 and has its bits in other places.
pub(crate) const RT26: Facts = Facts {
    model: "RT26",
    bands: &[(400_000_000, 520_000_000)],
    baud: 4800,
    layout: &RT26_LAYOUT,
    speech: Speech::Words(Words {
        hello: &[b"PROGRAMa"],
        steps: &[
            (b"PROGRAMb", Hears::Word(&[YES])),
            (&[2], Hears::Name(16)),
            (b"MXT8KCUMHS1X7BN/", Hears::Word(&[0xb2])),
            (&[YES], Hears::Word(&[YES])),
        ],
        names: &[b"PDK80"],
        end: b"E",
        ..program::USUAL
    }),
    ..RT1
};
