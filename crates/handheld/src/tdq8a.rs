// SPDX-License-Identifier: MPL-2.0

//! TDXone TD-Q8A and Boristone BR-3, two small radios for two bands with 128 channels.
//!
//! Both are opened with the same word and say the same about themselves, so nothing tells them apart over the cable.
//! Their channels differ only in what a new one begins with and in what stands for no tone.

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Hears, Words, YES};
use crate::table::{self, Flag, Names, Table, Tones};

const SIZE: usize = 0x2000;
/// Power, width and whether the channel is scanned.
const FLAGS: usize = 13;
/// What both say that they are begins like this.
const SAYS: &[u8] = b"P3107";
/// What the files of the first one have behind the memory.
pub(crate) const KEPT: &[u8] = b"TD-Q8A  ";

const LAYOUT: Table = Table {
    tones: Tones::Octal {
        code: 0x2800,
        turned: 0x8000,
    },
    power: (FLAGS, 5, &[Power::Low, Power::High]),
    narrow: Flag::Bit(FLAGS, 4, false),
    scan: Flag::Bit(FLAGS, 6, true),
    names: Names::Apart(0x1010, 16),
    letters: 6,
    alphabet: b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ?+-*",
    fresh: &[
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x9f, 0xff, 0xff,
        0xff,
    ],
    no_tone: [0; 2],
    ..table::USUAL
};

pub(crate) const TDQ8A: Facts = Facts {
    maker: "TDXone",
    model: "TD-Q8A",
    numbers: 1..129,
    letters: 6,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 520_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    size: SIZE,
    read: &[0..SIZE],
    own: &[
        0..0x10,
        0x0810..0x0e20,
        0x0e60..0x0f10,
        0x0f30..0x1010,
        0x1810..0x1f10,
        0x1f30..SIZE,
    ],
    settings: &[],
    baud: 9600,
    piece: 0x40,
    block: 0x10,
    layout: &LAYOUT,
    speech: Speech::Words(Words {
        hello: &[b"\x02PYNCRAM"],
        steps: &[
            (&[2], Hears::Means(SAYS, KEPT)),
            (b"", Hears::Some(3)),
            (&[YES], Hears::Word(&[YES])),
        ],
        names: &[KEPT],
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: false,
    also: &[],
    name: Named::Last,
    ..bf888s::FACTS
};

const BR3_LAYOUT: Table = Table {
    fresh: &[0xff],
    no_tone: [0xff; 2],
    ..LAYOUT
};

/// The Boristone BR-3 also takes a little more of how it is set.
pub(crate) const BR3: Facts = Facts {
    maker: "Boristone",
    model: "BR-3",
    bands: &[(136_000_000, 174_000_000), (400_000_000, 480_000_000)],
    own: &[
        0..0x10,
        0x0810..0x0e20,
        0x0e60..0x0f10,
        0x0f50..0x1010,
        0x1810..0x1f10,
        0x1f30..SIZE,
    ],
    layout: &BR3_LAYOUT,
    speech: Speech::Words(Words {
        hello: &[b"\x02PYNCRAM"],
        names: &[SAYS],
        ..program::USUAL
    }),
    name: Named::Nowhere,
    ..TDQ8A
};
