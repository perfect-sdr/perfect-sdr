// SPDX-License-Identifier: MPL-2.0

//! The TIDRADIO TD-H8, TD-H3 and their relatives. They have one memory, in which only a few parts moved from one
//! generation to the next.

use std::ops::Range;

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Hears, Words, YES};
use crate::settings::{LEVELS, SWITCH, Setting, bits, setting};
use crate::table::{self, Flag, Names, Table};

const SAVER: &[&str] = &["Off", "1:1", "1:2", "1:3", "1:4", "1:8"];
const VOX: &[&str] = &["Off", "1", "2", "3", "4", "5"];

const THREE: &[Power] = &[Power::Low, Power::Middle, Power::High];

const LAYOUT: Table = Table {
    power: (14, 4, THREE),
    narrow: Flag::Bit(14, 3, true),
    used: Flag::Map(0x1a00, true),
    scan: Flag::Map(0x1a20, true),
    names: Names::Apart(0x0d40, 16),
    letters: 8,
    pad: 0,
    ..table::USUAL
};
const NEW_LAYOUT: Table = Table {
    used: Flag::Map(0x1900, true),
    scan: Flag::Map(0x1920, true),
    names: Names::Apart(0x0d40, 8),
    ..LAYOUT
};

const SETTINGS: &[Setting] = &[
    SQUELCH,
    setting("Battery saver", 0x0cac, SAVER),
    SPEAKS,
    WATCH,
    BEEP,
    TALKS,
    LOCK,
];
const SQUELCH: Setting = setting("Radio squelch", 0x0ca9, LEVELS);
const SPEAKS: Setting = bits("Sends when you speak", 0x0ca7, (0, 3), VOX);
const WATCH: Setting = bits("Dual watch", 0x0ca3, (2, 1), SWITCH);
const BEEP: Setting = bits("Key beep", 0x0ca1, (2, 1), SWITCH);
const TALKS: Setting = bits("Voice of the radio", 0x0ca1, (0, 1), SWITCH);
const LOCK: Setting = bits("Keys lock by themselves", 0x0ca1, (4, 1), SWITCH);

/// The first word, and what the radio may say it is.
const fn words(hello: &'static [&'static [u8]], names: &'static [&'static [u8]]) -> Speech {
    Speech::Words(Words {
        hello,
        names,
        has_sum: true,
        thanks: false,
        end: b"E",
        steps: &[(&[2], Hears::Name(8)), (&[YES], Hears::Word(&[YES]))],
        ..program::USUAL
    })
}

/// The usual one, the one for GMRS and the one for hams. The radio can be made any of them.
const NAMES: &[&[u8]] = &[b"P31183", b"P31184", b"P31185"];

pub(crate) const TDH8: Facts = Facts {
    maker: "TIDRADIO",
    model: "TD-H8",
    numbers: 1..200,
    letters: 8,
    bands: &[(136_000_000, 175_000_000), (400_000_000, 521_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x1f00,
    read: &[0x0000..0x1f00],
    own: &[0x1ee0..0x1f00],
    settings: SETTINGS,
    baud: 38400,
    piece: 0x20,
    block: 0x20,
    layout: &LAYOUT,
    speech: words(&[b"PVOJH\x1c\x14"], NAMES),
    has_middle: true,
    has_small_letters: true,
    also: &["TD-H8-GMRS", "TD-H8-HAM", "TD-UV68"],
    name: Named::First,
    is_fixed: false,
};

/// What is no channel and no setting that is known, in all newer ones.
const NEW_OWN: &[Range<usize>] = &[
    0x13a0..0x1800,
    0x19a0..0x1c00,
    0x1c60..0x1f20,
    0x1f40..0x2000,
];

/// The third generation of the TD-H8.
pub(crate) const TDH8_G3: Facts = Facts {
    model: "TD-H8 G3",
    bands: &[(18_000_000, 600_000_000)],
    size: 0x2000,
    read: &[0x0000..0x2000],
    own: NEW_OWN,
    layout: &NEW_LAYOUT,
    speech: words(&[b"PVOJH<\x14"], NAMES),
    also: &["TD-H8-GMRS G3", "TD-H8-HAM G3"],
    ..TDH8
};

/// The fourth generation of the TD-H8.
pub(crate) const TDH8_G4: Facts = Facts {
    model: "TD-H8 G4",
    speech: words(
        &[b"PVOJH\x1c\x14", b"PVOJH\x5c\x14"],
        &[b"TDH84GEN", b"TDH84GEH", b"TDH84GEG"],
    ),
    also: &["TD-H8 4th Gen"],
    ..TDH8_G3
};

pub(crate) const TDH9: Facts = Facts {
    model: "TD-H9",
    speech: words(&[b"PVOJH\x1c\x14", b"PVOJH\x5c\x14"], &[b"TDH9"]),
    also: &[],
    ..TDH8_G3
};

pub(crate) const TDH3: Facts = Facts {
    model: "TD-H3",
    layout: &Table {
        power: (14, 4, &[Power::Low, Power::High]),
        ..NEW_LAYOUT
    },
    speech: words(&[b"PVOJH\x5c\x14"], NAMES),
    has_middle: false,
    also: &["TD-H3-GMRS", "TD-H3-HAM"],
    ..TDH8_G3
};

/// Radtel RT-730.
pub(crate) const RT730: Facts = Facts {
    maker: "Radtel",
    model: "RT-730",
    bands: &[(10_000_000, 630_000_000)],
    size: 0x6400,
    read: &[0x0000..0x6400],
    own: &[0x13e0..0x1a00, 0x1c00..0x1f20, 0x1f40..0x6400],
    settings: &[
        SQUELCH,
        bits("Battery saver", 0x0ca1, (3, 1), SWITCH),
        SPEAKS,
        WATCH,
        BEEP,
        TALKS,
        LOCK,
    ],
    layout: &Table {
        names: Names::Apart(0x0d40, 8),
        ..LAYOUT
    },
    speech: words(&[b"PGOJH\xc3D"], &[b"P31183"]),
    also: &[],
    ..TDH8
};
