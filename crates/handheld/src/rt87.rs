// SPDX-License-Identifier: MPL-2.0

//! Retevis RT87.
//!
//! One word opens it, and it never says what it is. Its cable has one wire for both directions. The names of its
//! channels are far behind them.

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Speech};
use crate::program::{self, Hears, Words};
use crate::table::{self, Digits, Flag, Names, Table};

const SIZE: usize = 0x2000;

const LAYOUT: Table = Table {
    digits: Digits::DecimalFirst,
    power: (12, 2, &[Power::Low, Power::High]),
    narrow: Flag::Bit(13, 3, true),
    scan: Flag::Bit(14, 6, true),
    names: Names::Apart(0x1900, 10),
    letters: 10,
    ..table::USUAL
};

pub(crate) const RT87: Facts = Facts {
    maker: "Retevis",
    model: "RT87",
    numbers: 1..129,
    letters: 10,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 480_000_000)],
    is_coarse: false,
    size: SIZE,
    read: &[0..SIZE],
    // Parts that are not written, or only in smaller pieces.
    own: &[0x0a00..0x0c00, 0x0f00..0x1000],
    settings: &[],
    baud: 9600,
    piece: 0x40,
    block: 0x40,
    layout: &LAYOUT,
    speech: Speech::Words(Words {
        hello: &[b"PGM2017"],
        // A second byte follows its yes.
        steps: &[(&[], Hears::Word(&[0x30]))],
        thanks: false,
        end: b"E",
        echoes: true,
        ..program::USUAL
    }),
    has_small_letters: true,
    also: &[],
    ..bf888s::FACTS
};
