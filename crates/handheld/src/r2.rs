// SPDX-License-Identifier: MPL-2.0

//! The Radioddity R2, which Retevis sells as RT24 and H777S, and the RB17P.

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Hears, Words, YES};
use crate::settings::{LEVELS, SWITCH, Setting, VOICE_LATER, bits, setting};
use crate::table::{self, Flag, Names, Table};

const SETTINGS: &[Setting] = &[
    setting("Radio squelch", 0x3c1, LEVELS),
    bits("Battery saver", 0x3c0, (1, 1), SWITCH),
    bits("Key beep", 0x3c0, (0, 1), SWITCH),
    bits("Voice of the radio", 0x3c0, (2, 2), VOICE_LATER),
];

pub(crate) const R2: Facts = Facts {
    maker: "Radioddity",
    model: "R2",
    numbers: 1..17,
    letters: 0,
    bands: &[(400_000_000, 470_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x3f0,
    read: &[0x0000..0x3f0],
    own: &[],
    settings: SETTINGS,
    baud: 9600,
    piece: 8,
    block: 8,
    layout: &Table {
        power: (12, 3, &[Power::Low, Power::High]),
        narrow: Flag::Bit(12, 2, true),
        scan: Flag::Bit(12, 4, true),
        fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff],
        keeps: 3,
        ..table::USUAL
    },
    speech: Speech::Words(Words {
        hello: &[b"\x02TYOGRAM"],
        steps: &[
            (&[2], Hears::Name(8)),
            (&[YES], Hears::Word(&[YES])),
            (&[5], Hears::Word(&[0xff; 6])),
            (&[YES], Hears::Word(&[YES])),
        ],
        end: &[YES],
        is_slow: true,
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: true,
    also: &["RT24", "H777S"],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const RT24V: Facts = Facts {
    maker: "Retevis",
    model: "RT24V",
    numbers: 1..7,
    bands: &[(136_000_000, 174_000_000)],
    also: &[],
    ..R2
};

pub(crate) const RB17P: Facts = Facts {
    maker: "Retevis",
    model: "RB17P",
    numbers: 1..129,
    letters: 10,
    size: 0x1800,
    // The pieces begin where those of the maker do.
    read: &[0x0010..0x0510, 0x1000..0x1800],
    settings: &[],
    piece: 0x40,
    block: 0x40,
    layout: &Table {
        start: 0x1000,
        power: (12, 1, &[Power::Low, Power::High]),
        narrow: Flag::Bit(13, 4, false),
        scan: Flag::Bit(13, 3, true),
        names: Names::Apart(0x10, 10),
        letters: 10,
        ..table::USUAL
    },
    speech: Speech::Words(Words {
        hello: &[b"\x02PGA588"],
        steps: &[(b"M\x02", Hears::Name(8)), (&[YES], Hears::Word(&[YES]))],
        thanks: false,
        ..program::USUAL
    }),
    also: &[],
    is_fixed: true,
    ..R2
};
