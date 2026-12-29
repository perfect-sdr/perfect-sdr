// SPDX-License-Identifier: MPL-2.0

//! Boblov X3 Plus, a small radio for the helmet with 16 channels.
//!
//! It shares one wire for both directions, so everything that is said to it comes back first.

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Speech};
use crate::program::{self, Words};
use crate::table::{self, Flag, Table};

const SIZE: usize = 0x3f0;
const FLAGS: usize = 12;

const LAYOUT: Table = Table {
    power: (FLAGS, 3, &[Power::Low, Power::High]),
    narrow: Flag::Bit(FLAGS, 2, true),
    scan: Flag::Bit(FLAGS, 4, false),
    fresh: &[0xff],
    keeps: 3,
    ..table::USUAL
};

pub(crate) const X3PLUS: Facts = Facts {
    maker: "Boblov",
    model: "X3Plus",
    bands: &[(400_000_000, 470_000_000)],
    is_coarse: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[0x3d0..SIZE],
    settings: &[],
    piece: 8,
    block: 8,
    layout: &LAYOUT,
    speech: Speech::Words(Words {
        hello: &[b".VKOGRAM"],
        names: &[b"SMP558"],
        end: b"b",
        echoes: true,
        ..program::USUAL
    }),
    also: &[],
    ..bf888s::FACTS
};
