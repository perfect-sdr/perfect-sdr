// SPDX-License-Identifier: MPL-2.0

//! The Radioddity R2, which Retevis sells as RT24 and H777S, the RB17P, and the TYT TH-UVF8F, which Rugged sells as
//! RH5R-V2.

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Hears, Words, YES};
use crate::settings::{LEVELS, SWITCH, Setting, VOICE_LATER, bits, setting};
use crate::table::{self, Digits, Flag, Names, Table, Tones};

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
            (&[YES], Hears::Maybe(&[YES])),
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

/// The newer Retevis RT24, which is only woken by a word of its own. Its 16 channels have 13 bytes each and are
/// followed by the settings. It gives 13 bytes whenever 8 are asked for, and takes 13 at a time.
pub(crate) const RT24_V2: Facts = Facts {
    maker: "Retevis",
    model: "RT24 V2",
    own: &[0xdd..0x3f0],
    settings: &[
        setting("Radio squelch", 0xd1, LEVELS),
        bits("Battery saver", 0xd0, (1, 1), SWITCH),
        bits("Key beep", 0xd0, (0, 1), SWITCH),
        bits("Voice of the radio", 0xd0, (2, 1), SWITCH),
    ],
    block: 13,
    layout: &Table {
        start: 0,
        step: 13,
        digits: Digits::Number,
        tones: Tones::Mixed {
            code: 0x8000,
            turned: 0x4000,
        },
        power: (12, 3, &[Power::Low, Power::High]),
        narrow: Flag::Bit(12, 2, true),
        scan: Flag::Bit(12, 4, true),
        fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff],
        ..table::USUAL
    },
    speech: Speech::Words(Words {
        hello: &[b"\x02T999RAM"],
        steps: &[
            (&[2], Hears::Name(8)),
            (&[YES], Hears::Word(&[YES])),
            (&[5], Hears::Word(&[0xff; 6])),
            (&[YES], Hears::Maybe(&[YES])),
        ],
        end: &[YES],
        is_slow: true,
        spare: 5,
        nods: false,
        ..program::USUAL
    }),
    also: &[],
    ..R2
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

/// What it is told first, and what is kept as its name behind its memory.
const UVF8_NAME: &[u8] = b"PGM2015";

pub(crate) const UVF8F: Facts = Facts {
    maker: "TYT",
    model: "TH-UVF8F",
    numbers: 1..129,
    letters: 7,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 480_000_000)],
    is_coarse: false,
    size: 0x2000,
    read: &[0x0000..0x2000],
    settings: &[],
    piece: 0x40,
    block: 0x40,
    layout: &Table {
        digits: Digits::DecimalFirst,
        power: (12, 2, &[Power::Low, Power::High]),
        narrow: Flag::Bit(13, 3, true),
        scan: Flag::Bit(14, 6, true),
        names: Names::Apart(0x8c0, 7),
        letters: 7,
        silent: 0,
        ..table::USUAL
    },
    speech: Speech::Words(Words {
        hello: &[UVF8_NAME],
        steps: &[(b"", Hears::Means(b"0", UVF8_NAME))],
        names: &[UVF8_NAME],
        thanks: false,
        end: b"E",
        ..program::USUAL
    }),
    has_small_letters: false,
    also: &[],
    name: Named::Last,
    ..R2
};

/// The TYT TH-UVF1 before them has the same rows in a smaller memory. Its files begin with the 16 bytes that it
/// says about itself, which are the limits of its bands.
pub(crate) const UVF1: Facts = Facts {
    model: "TH-UVF1",
    bands: &[(136_000_000, 174_000_000), (420_000_000, 470_000_000)],
    size: 0x1000,
    read: &[0x0000..0x1000],
    piece: 0x10,
    block: 0x10,
    speech: Speech::Words(Words {
        hello: &[b"PROG333"],
        steps: &[(&[2], Hears::Name(16)), (&[YES], Hears::Word(&[YES]))],
        end: b"E",
        ..program::USUAL
    }),
    name: Named::First,
    ..UVF8F
};

/// Whether a file without a note is one of a TH-UVF1: it begins with the limits of the bands of one of its kinds.
pub(crate) fn is_uvf1(file: &[u8]) -> bool {
    let kinds: [&[u8]; 2] = [
        b"\x13\x60\x17\x40\x40\x00\x48\x00\x35\x00\x39\x00\x47\x00\x52\x00",
        b"\x14\x40\x14\x80\x43\x00\x45\x00\x13\x60\x17\x40\x40\x00\x47\x00",
    ];
    file.len() == UVF1.size + 16 && kinds.iter().any(|kind| file.starts_with(kind))
}

pub(crate) const RH5R_V2: Facts = Facts {
    maker: "Rugged",
    model: "RH5R-V2",
    ..UVF8F
};
