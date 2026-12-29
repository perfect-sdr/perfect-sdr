// SPDX-License-Identifier: MPL-2.0

//! The JC-8810, that Radtel sells as RT-470, and what came before and after it: the RT-490, the RT-900 and the GA-510. They
//! write a channel in the same way, though not in the same place.

use std::ops::Range;

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Hears, Words, YES};
use crate::settings::{GRADES, LEVELS, SWITCH, Setting, setting};
use crate::table::{self, Flag, Names, Table, Tones};

const TWO: &[Power] = &[Power::High, Power::Low];
const THREE: &[Power] = &[Power::High, Power::Low, Power::Middle];

/// Half of it is the channel, half its name.
const FRESH: [u8; 32] = {
    let mut fresh = [0; 32];
    let mut at = 16;
    while at < 32 {
        fresh[at] = 0xff;
        at += 1;
    }
    fresh
};

const LAYOUT: Table = Table {
    start: 0,
    step: 32,
    tones: Tones::Counted,
    power: (14, 0, THREE),
    narrow: Flag::Bit(15, 6, true),
    scan: Flag::Bit(15, 2, true),
    names: Names::Inside(20),
    letters: 12,
    fresh: &FRESH,
    no_tone: [0; 2],
    ..table::USUAL
};
const TWO_POWERS: Table = Table {
    power: (14, 0, TWO),
    ..LAYOUT
};
/// Older ones have the names in a place of their own.
const OLD_LAYOUT: Table = Table {
    step: 16,
    names: Names::Apart(0x0c00, 16),
    letters: 10,
    fresh: &[0],
    ..LAYOUT
};

/// They are in the same order in all of them.
const fn settings(start: usize) -> [Setting; 6] {
    [
        setting("Radio squelch", start, LEVELS),
        setting("Battery saver", start + 1, &["Off", "1", "2", "3"]),
        setting("Sends when you speak", start + 2, GRADES),
        setting("Dual watch", start + 4, SWITCH),
        setting("Key beep", start + 6, SWITCH),
        setting("Voice of the radio", start + 7, SWITCH),
    ]
}
const SETTINGS: &[Setting] = &settings(0x9000);

/// The first word, and what the radio may say it is. That changes with its program.
const fn words(hello: &'static [&'static [u8]], names: &'static [&'static [u8]]) -> Speech {
    Speech::Words(Words {
        hello,
        names,
        gives: b'R',
        thanks: false,
        end: b"E",
        steps: &[(b"F", Hears::Name(8))],
        ..program::USUAL
    })
}

const HELLO: &[&[u8]] = &[b"PROGRAMJC81U"];
const HELLO_A37: &[&[u8]] = &[b"PROGRAMJC37U"];

pub(crate) const RT470: Facts = Facts {
    maker: "Radtel",
    model: "RT-470",
    numbers: 1..257,
    letters: 12,
    bands: &[(16_000_000, 560_000_000), (740_000_000, 1_000_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0xb300,
    read: &[0x0000..0xb300],
    own: OWN,
    settings: SETTINGS,
    baud: 57600,
    piece: 0x40,
    block: 0x40,
    layout: &LAYOUT,
    speech: words(
        HELLO,
        &[
            b"\0\0\0\x26\0\x20\xd8\x04",
            b"\0\0\0\x42\0\x20\xf0\x04",
            b"\0\0\0\x4a\0\x20\xf8\x04",
            b"\0\0\0\x3a\0\x20\xe8\x04",
            b"\0\0\0\x42\0\x20\xec\x04",
            b"\0\0\0\x28\0\x20\xd4\x04",
            b"\0\0\0\x2c\0\x20\xd8\x04",
            b"\0\0\0\x36\0\x20\xdc\x04",
        ],
    ),
    has_middle: true,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

/// Nobody knows what is there, and the maker does not write it either.
const OWN: &[Range<usize>] = &[
    0x2000..0x8000,
    0x8040..0x9000,
    0x9040..0xa000,
    0xa140..0xb000,
];

pub(crate) const RT470L: Facts = Facts {
    model: "RT-470L",
    bands: &[
        (108_000_000, 179_000_000),
        (220_000_000, 260_000_000),
        (330_000_000, 520_000_000),
    ],
    speech: words(
        HELLO,
        &[
            b"\0\0\0\xfe\0\x20\xac\x04",
            b"\0\0\0\x20\0\x20\xcc\x04",
            b"\0\0\0\x20\0\x20\x07\0",
            b"\0\0\0\x28\0\x20\xd4\x04",
            b"\0\0\0\x28\0\x20\x07\0",
        ],
    ),
    also: &["HI-8811"],
    ..RT470
};

pub(crate) const RT470X: Facts = Facts {
    model: "RT-470X",
    bands: &[(18_000_000, 1_000_000_000)],
    speech: words(
        HELLO,
        &[
            b"\0\0\0\x20\0\x20\xcc\x04",
            b"\0\0\0\x2c\0\x20\xd8\x04",
            b"\0\0\0\x36\0\x20\xdc\x04",
            b"\x01\x36\x01\x80\x04\0\x05\x20",
        ],
    ),
    also: &["RT-470X_BT"],
    ..RT470
};

pub(crate) const RT630: Facts = Facts {
    model: "RT-630",
    bands: &[(18_000_000, 660_000_000), (840_000_000, 1_000_000_000)],
    size: 0xb740,
    read: &[0x0000..0xb740],
    own: &[
        0x2000..0x8000,
        0x8040..0x9000,
        0x9040..0xa000,
        0xa140..0xb000,
        0xb2c0..0xb500,
    ],
    speech: words(
        HELLO,
        &[
            b"\0\0\0\x32\0\x20\xd8\x04",
            b"\0\0\0\x36\0\x20\xdc\x04",
            b"\0\0\0\x24\0\x20\xd0\x04",
        ],
    ),
    also: &["RT-495"],
    ..RT470
};

pub(crate) const UVA37: Facts = Facts {
    maker: "Anysecu",
    model: "UV-A37",
    bands: &[
        (108_000_000, 180_000_000),
        (200_000_000, 260_000_000),
        (350_000_000, 390_000_000),
        (400_000_000, 520_000_000),
    ],
    size: 0xb440,
    read: &[0x0000..0xb440],
    layout: &TWO_POWERS,
    speech: words(
        HELLO_A37,
        &[b"\0\0\0\xe4\0\x20\x94\x04", b"\0\0\0\xe8\0\x20\x98\x04"],
    ),
    has_middle: false,
    also: &["AR-730"],
    ..RT470
};

pub(crate) const A36PLUS: Facts = Facts {
    maker: "Talkpod",
    model: "A36plus",
    numbers: 1..513,
    bands: &[
        (108_000_000, 180_000_000),
        (200_000_000, 260_000_000),
        (350_000_000, 520_000_000),
    ],
    own: &[
        0x4000..0x8000,
        0x8040..0x9000,
        0x9040..0xa000,
        0xa140..0xb000,
    ],
    speech: words(
        HELLO_A37,
        &[
            b"\0\0\0\x42\0\x20\xf0\x04",
            b"\0\0\0\x5a\0\x20\x08\x05",
            b"\0\0\0\x9e\0\x20\x0c\x05",
            b"\0\0\0\xfa\0\x20\x40\x05",
            b"\0\0\0\x9c\0\x20\x04\x05",
            b"\0\0\0\xd8\0\x20\x58\x05",
        ],
    ),
    also: &["A36plus_8w"],
    ..UVA37
};

/// The newer ones say what they are in two parts, and mix everything but their adjustment with four letters, once they are
/// asked to.
const fn mixed(hello: &'static [&'static [u8]]) -> Speech {
    Speech::Words(Words {
        hello,
        names: &[
            b"\x01\x36\x01\x80\x04\0\x05\x20\x02\0\x02\x60\x01\x03\x30\x04",
            b"\x01\0\x01\x80\x04\0\x05\x20\x02\0\x02\x60\x01\x03\x30\x04",
        ],
        gives: b'R',
        thanks: false,
        steps: &[
            (b"F", Hears::Name(16)),
            (
                b"SEND \x01\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
                Hears::Word(&[YES]),
            ),
        ],
        mix: Some((b"CO 7", 0xf000)),
        ..program::USUAL
    })
}

pub(crate) const RT900: Facts = Facts {
    model: "RT-900",
    numbers: 1..1000,
    bands: &[(18_000_000, 1_000_000_000)],
    size: 0xf280,
    read: &[0x0000..0xf280],
    own: &[
        0x7d00..0x8000,
        0x8040..0x9000,
        0x9040..0xa000,
        0xa140..0xf280,
    ],
    speech: mixed(&[b"PROGRAMBT80U"]),
    also: &["RT-900_BT"],
    ..RT470
};

pub(crate) const RT910: Facts = Facts {
    model: "RT-910",
    numbers: 1..961,
    own: &[
        0x7800..0x8000,
        0x8040..0x9000,
        0x9040..0xa000,
        0xa140..0xf280,
    ],
    also: &["RT-910_BT"],
    ..RT900
};

pub(crate) const GS10B: Facts = Facts {
    maker: "Radioddity",
    model: "GS-10B",
    numbers: 1..257,
    own: &[
        0x2000..0x8000,
        0x8040..0x9000,
        0x9040..0xa000,
        0xa140..0xf280,
    ],
    also: &[],
    ..RT900
};

pub(crate) const RT920: Facts = Facts {
    model: "RT-920",
    numbers: 1..991,
    own: &[
        0x7bc0..0x8000,
        0x8040..0x9000,
        0x9040..0xa000,
        0xa140..0xb000,
        0xb400..0xc000,
        0xc400..0xc800,
        0xc8c0..0xf280,
    ],
    speech: mixed(&[b"PROGRAMBT11U"]),
    also: &[],
    ..RT900
};

pub(crate) const BJ7800: Facts = Facts {
    maker: "Bajeton",
    model: "BJ7800",
    numbers: 1..961,
    own: &[
        0x7800..0x8000,
        0x8040..0x9000,
        0x9040..0xa000,
        0xa140..0xb000,
        0xb400..0xc000,
        0xc400..0xf280,
    ],
    ..RT920
};

pub(crate) const RT490: Facts = Facts {
    model: "RT-490",
    numbers: 1..256,
    bands: &[
        (108_000_000, 180_000_000),
        (200_000_000, 260_000_000),
        (350_000_000, 520_000_000),
    ],
    size: 0x4000,
    read: &[0x0000..0x4000],
    // The limits of the bands are at the end.
    own: &[0x2400..0x3400, 0x3c40..0x4000],
    settings: &settings(0x3a00),
    baud: 9600,
    layout: &Table {
        power: (14, 0, TWO),
        names: Names::Apart(0x1000, 16),
        letters: 12,
        sends: Flag::Bit(15, 1, true),
        repeats: true,
        ..OLD_LAYOUT
    },
    speech: words(&[b"PROGROMJJCCU"], &[]),
    has_middle: false,
    also: &["JC-8629", "FB-8629", "8800_Plus", "8RS", "AR-869", "HG-590"],
    ..RT470
};

pub(crate) const GA510: Facts = Facts {
    maker: "Radioddity",
    model: "GA-510",
    numbers: 0..128,
    letters: 10,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 520_000_000)],
    size: 0x1c00,
    read: &[0x0000..0x1c00],
    own: &[],
    settings: &settings(0x1a00),
    baud: 9600,
    block: 0x20,
    layout: &Table {
        first: 0,
        ..OLD_LAYOUT
    },
    speech: words(&[b"PROGROMBFHU"], &[]),
    also: &["TD-H6"],
    ..RT470
};

pub(crate) const RA85: Facts = Facts {
    maker: "Retevis",
    model: "RA85",
    numbers: 1..129,
    layout: &OLD_LAYOUT,
    speech: words(&[b"PROGROMWLTU"], &[]),
    also: &["RA685"],
    ..GA510
};

pub(crate) const ARF5: Facts = Facts {
    maker: "Abbree",
    model: "AR-F5",
    bands: &[(136_000_000, 174_000_000), (200_000_000, 520_000_000)],
    also: &[],
    ..RA85
};

pub(crate) const SHX8800: Facts = Facts {
    maker: "SenhaiX",
    model: "8800",
    layout: &SHX_LAYOUT,
    speech: words(&[b"PROGROMSHXU"], &[]),
    has_middle: false,
    also: &["XTR-5", "AC-580"],
    ..GA510
};
const SHX_LAYOUT: Table = Table {
    first: 0,
    power: (14, 0, TWO),
    sends: Flag::Bit(15, 1, true),
    ..OLD_LAYOUT
};

/// A SenhaiX 8800 with longer names.
pub(crate) const GS5B: Facts = Facts {
    maker: "Radioddity",
    model: "GS-5B",
    letters: 15,
    layout: &Table {
        letters: 15,
        ..SHX_LAYOUT
    },
    also: &[],
    ..SHX8800
};
