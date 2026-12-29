// SPDX-License-Identifier: MPL-2.0

//! Lanchonlh HG-UV98, a radio for two bands with 128 channels that also sends where it is.
//!
//! It talks like many small ones, but with one bit more in every byte, and it wants to hear twice that something
//! arrived. All of its memory is written.

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Words};
use crate::table::{self, Flag, Names, Table, Tones};

const SIZE: usize = 0x2000;
const FLAGS: usize = 12;

const LAYOUT: Table = Table {
    start: 0,
    tones: Tones::Octal {
        code: 0x2800,
        turned: 0x8000,
    },
    power: (FLAGS, 0, &[Power::Low, Power::High]),
    narrow: Flag::Bit(FLAGS, 1, true),
    scan: Flag::Bit(FLAGS + 1, 1, true),
    names: Names::Apart(0x1000, 16),
    letters: 8,
    fresh: &[0xff],
    ..table::USUAL
};

pub(crate) const HGUV98: Facts = Facts {
    maker: "Lanchonlh",
    model: "HG-UV98",
    numbers: 1..129,
    letters: 8,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 500_000_000)],
    is_coarse: false,
    can_only_listen: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: 0x40,
    block: 0x40,
    layout: &LAYOUT,
    speech: Speech::Words(Words {
        hello: &[b"NiNHSG0N"],
        names: &[b"P3107"],
        end: b"E",
        twice: true,
        is_even: true,
        ..program::USUAL
    }),
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    ..bf888s::FACTS
};
