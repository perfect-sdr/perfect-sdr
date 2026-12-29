// SPDX-License-Identifier: MPL-2.0

//! The Retevis RT21, RB26 and others with a word of their own as first word, and the Retevis RT22 with its many names.

use std::ops::Range;

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Speech};
use crate::image::ROW;
use crate::program::{self, Hears, Words, YES};
use crate::settings::{GRADES, LEVELS, SWITCH, Setting, VOICE, VOICE_LATER, bits, setting};
use crate::table::{self, Flag, Table, Tones, Two};

const TWO: &[Power] = &[Power::Low, Power::High];
const TONES: Tones = Tones::Octal {
    code: 0x2800,
    turned: 0x8000,
};

/// The three last bytes of a channel hold something else.
const LAYOUT: Table = Table {
    start: 0,
    tones: TONES,
    power: (12, 5, TWO),
    narrow: Flag::Bit(12, 4, false),
    keeps: 3,
    ..table::USUAL
};

const OLD_LAYOUT: Table = Table {
    tones: TONES,
    power: (13, 5, TWO),
    narrow: Flag::Bit(13, 4, false),
    scan: Flag::Map(0x17e, true),
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x30, 0x8f, 0xf8],
    ..table::USUAL
};

const BASE: Facts = Facts {
    maker: "Retevis",
    bands: &[(400_000_000, 480_000_000)],
    piece: 0x20,
    block: ROW,
    layout: &LAYOUT,
    also: &[],
    ..bf888s::FACTS
};

const NAME: &[&[u8]] = &[b"P32073\x02\xff"];

const fn words(hello: &'static [&'static [u8]], names: &'static [&'static [u8]]) -> Speech {
    Speech::Words(Words {
        hello,
        names,
        end: b"E",
        ..program::USUAL
    })
}

const SQUELCH: Setting = setting("Radio squelch", 0x2e, LEVELS);
const SAVE: Setting = bits("Battery saver", 0x2d, (3, 1), SWITCH);
const BEEP: Setting = bits("Key beep", 0x2d, (2, 1), SWITCH);
const VOX: Setting = setting("Sends when you speak", 0x3d, SWITCH);
const LEVEL: Setting = bits("Voice level for sending", 0x3e, (0, 4), GRADES);
const TALKS: Setting = bits("Voice of the radio", 0x2d, (0, 2), VOICE_LATER);
const ENGLISH: Setting = bits("Voice of the radio", 0x2d, (1, 1), SWITCH);
const USUAL: &[Setting] = &[SQUELCH, SAVE, VOX, LEVEL, BEEP, TALKS];
/// With the level in another part of the memory.
const LATER: &[Setting] = &[
    SQUELCH,
    SAVE,
    setting("Sends when you speak", 0x31d, SWITCH),
    bits("Voice level for sending", 0x31e, (0, 4), GRADES),
    BEEP,
    ENGLISH,
];

pub(crate) const AR63: Facts = Facts {
    model: "AR-63",
    numbers: 1..17,
    size: 0x140,
    read: &[0x000..0x140],
    own: &[],
    settings: USUAL,
    speech: words(&[b"PHOGR\xf5\x9a"], &[b"P32073\x02\xff", b"P32073\x03\xff"]),
    is_fixed: false,
    maker: "Abbree",
    layout: &Table {
        scan: Flag::Map(0x04e, true),
        ..LAYOUT
    },
    ..BASE
};

pub(crate) const RB23: Facts = Facts {
    model: "RB23",
    numbers: 1..31,
    size: 0x320,
    read: &[0x000..0x320],
    own: &[],
    settings: LATER,
    speech: words(&[b"PHOGR\x010"], NAME),
    is_fixed: true,
    layout: &Table {
        scan: Flag::Map(0x1f0, true),
        ..LAYOUT
    },
    ..BASE
};

pub(crate) const RB26: Facts = Facts {
    model: "RB26",
    size: 0x320,
    read: &[0x000..0x320],
    own: &[],
    ..RB23
};

pub(crate) const RB626: Facts = Facts {
    model: "RB626",
    numbers: 1..33,
    size: 0x340,
    read: &[0x000..0x340],
    own: &[],
    settings: &[
        SQUELCH,
        SAVE,
        setting("Sends when you speak", 0x33d, SWITCH),
        bits("Voice level for sending", 0x33e, (0, 4), GRADES),
        BEEP,
        ENGLISH,
    ],
    layout: &Table {
        scan: Flag::Map(0x200, true),
        ..LAYOUT
    },
    is_fixed: false,
    ..RB23
};

pub(crate) const RB89: Facts = Facts {
    model: "RB89",
    numbers: 1..31,
    size: 0x340,
    read: &[0x000..0x340],
    own: &[0x330..0x340],
    settings: LATER,
    speech: words(&[b"PHOGR\x010"], &[b"P32073\x01\xff"]),
    is_fixed: false,
    layout: &Table {
        scan: Flag::Map(0x1f0, true),
        ..LAYOUT
    },
    ..BASE
};

pub(crate) const RB28B: Facts = Facts {
    model: "RB28B",
    numbers: 1..23,
    size: 0x200,
    read: &[0x000..0x200],
    own: &[0x1f0..0x200],
    settings: &[
        SQUELCH,
        SAVE,
        VOX,
        LEVEL,
        bits("Key beep", 0x2d, (1, 1), SWITCH),
        bits("Voice of the radio", 0x2d, (2, 1), SWITCH),
    ],
    speech: words(&[b"PHOGR\x08\xb2"], NAME),
    is_fixed: true,

    ..BASE
};

pub(crate) const RB628B: Facts = Facts {
    model: "RB628B",
    numbers: 1..17,
    speech: words(&[b"PHOGR\t\xb2"], NAME),
    ..RB28B
};

pub(crate) const RT19: Facts = Facts {
    model: "RT19",
    numbers: 1..23,
    size: 0x180,
    read: &[0x000..0x180],
    own: &[],
    settings: USUAL,
    speech: words(&[b"PHOGRQ^"], NAME),
    is_fixed: true,

    ..BASE
};

pub(crate) const RT619: Facts = Facts {
    model: "RT619",
    numbers: 1..17,
    size: 0x120,
    read: &[0x000..0x120],
    own: &[],
    settings: USUAL,
    speech: words(&[b"PHOGRS]"], NAME),
    is_fixed: true,

    ..BASE
};

pub(crate) const RT40B: Facts = Facts {
    model: "RT40B",
    numbers: 1..23,
    size: 0x160,
    read: &[0x000..0x160],
    own: &[],
    settings: USUAL,
    layout: &Table {
        scan: Flag::Map(0x0ad, true),
        ..LAYOUT
    },
    speech: Speech::Words(Words {
        hello: &[b"PHOGRH\\"],
        names: NAME,
        end: b"E",
        echoes: true,
        ..program::USUAL
    }),
    is_fixed: true,
    ..BASE
};

pub(crate) const RT76: Facts = Facts {
    model: "RT76",
    numbers: 1..31,
    size: 0x1e0,
    read: &[0x000..0x1e0],
    own: &[],
    settings: &[
        SQUELCH,
        SAVE,
        VOX,
        LEVEL,
        BEEP,
        bits("Voice of the radio", 0x2d, (0, 2), VOICE),
    ],
    speech: words(&[b"PHOGR\x14\xd4"], NAME),
    is_fixed: true,

    ..BASE
};

pub(crate) const RT86: Facts = Facts {
    model: "RT86",
    numbers: 1..17,
    size: 0x1a0,
    read: &[0x000..0x1a0],
    own: &[],
    settings: &[SQUELCH, SAVE, VOX, LEVEL, BEEP, ENGLISH],
    speech: words(&[b"PHOGR\xcd\x91"], NAME),
    is_fixed: false,
    layout: &Table {
        scan: Flag::Map(0x04e, true),
        ..LAYOUT
    },
    ..BASE
};

pub(crate) const RT86A: Facts = Facts {
    model: "RT86A",
    numbers: 1..31,
    size: 0x360,
    read: &[0x000..0x360],
    own: &[0x350..0x360],
    settings: &[
        SQUELCH,
        SAVE,
        setting("Sends when you speak", 0x33d, SWITCH),
        bits("Voice level for sending", 0x33e, (0, 4), GRADES),
        BEEP,
        ENGLISH,
    ],
    speech: words(&[b"PHOGR6\x83"], NAME),
    is_fixed: false,
    bands: &[(400_000_000, 520_000_000)],
    has_power: false,
    layout: &Table {
        power: (0, 0, &[]),
        scan: Flag::Map(0x1f0, true),
        ..LAYOUT
    },
    ..BASE
};

pub(crate) const RT86S: Facts = Facts {
    model: "RT86S",
    settings: &[SQUELCH, SAVE, LEVEL_ALONE, BEEP, ENGLISH],
    speech: words(&[b"PHOGR\xa7\xb8"], &[b"P32073\0\xff", b"P32073\x03\xff"]),
    ..RT86A
};

const LEVEL_ALONE: Setting = bits("Sends when you speak", 0x3e, (0, 4), GRADES);

/// The settings of the older ones.
const OLD_SQUELCH: Setting = setting("Radio squelch", 0x134, LEVELS);
const OLD_SAVE: Setting = setting("Battery saver", 0x135, SWITCH);
const OLD_BEEP: Setting = setting("Key beep", 0x136, SWITCH);
const OLD_VOX: Setting = setting("Sends when you speak", 0x139, SWITCH);
const OLD_LEVEL: Setting = setting("Voice level for sending", 0x13a, SIXTEEN);
const OLD_TALKS: Setting = setting("Voice of the radio", 0x12f, VOICE_LATER);
const SIXTEEN: &[&str] = &[
    "Off", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
];
const OLD: &[Setting] = &[OLD_SQUELCH, OLD_SAVE, OLD_VOX, OLD_LEVEL, OLD_TALKS];

pub(crate) const RT21: Facts = Facts {
    model: "RT21",
    numbers: 1..17,
    size: 0x400,
    read: &[0x000..0x400],
    own: &[0x000..0x010, 0x190..0x400],
    settings: OLD,
    speech: words(&[b"PRMZUNE"], &[b"P3207s\xf8\xff"]),
    is_fixed: false,
    piece: ROW,
    layout: &OLD_LAYOUT,
    ..BASE
};

pub(crate) const RT21V: Facts = Facts {
    model: "RT21V",
    numbers: 1..6,
    bands: &[(137_000_000, 174_000_000)],
    speech: words(&[b"PRMZUNE"], &[b"P2207\x01\xf8\xff"]),
    ..RT21
};

pub(crate) const RT29: Facts = Facts {
    model: "RT29_UHF",
    piece: 0x40,
    layout: &Table {
        power: (13, 5, &[Power::Middle, Power::High, Power::Low]),
        ..OLD_LAYOUT
    },
    speech: words(&[b"PROHRAM"], &[b"P3207\x13\xf8\xff", b"P3207s\xf8\xff"]),
    has_middle: true,
    ..RT21
};

pub(crate) const RT29V: Facts = Facts {
    model: "RT29_VHF",
    bands: &[(136_000_000, 174_000_000)],
    speech: words(&[b"PROHRAM"], &[b"P2207\x01\xf8\xff"]),
    ..RT29
};

const RB17A_LOW: Table = Table {
    power: (13, 1, TWO),
    narrow: Flag::Bit(13, 0, false),
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff],
    ..OLD_LAYOUT
};
/// Its later channels are in another place.
const RB17A_LAYOUT: Two = Two(
    RB17A_LOW,
    17,
    Table {
        first: 17,
        start: 0x200,
        scan: Flag::Map(0x180, true),
        ..RB17A_LOW
    },
);

pub(crate) const RB17A: Facts = Facts {
    model: "RB17A",
    numbers: 1..31,
    size: 0x300,
    read: &[0x000..0x300],
    own: &[0x000..0x010, 0x190..0x200, 0x2e0..0x300],
    settings: OLD,
    speech: words(&[b"PROA8US"], &[b"P3217s\xf8\xff"]),
    is_fixed: true,
    piece: 0x40,
    layout: &RB17A_LAYOUT,
    ..BASE
};

/// They count their tones in one byte.
const FEW: Table = Table {
    tones: Tones::Few,
    no_tone: [0; 2],
    ..LAYOUT
};

pub(crate) const RB28: Facts = Facts {
    model: "RB28",
    numbers: 1..23,
    size: 0x160,
    read: &[0x000..0x160],
    own: &[],
    settings: &[SQUELCH, SAVE, LEVEL_ALONE, BEEP, ENGLISH],
    speech: words(&[b"PHOGR\x0b("], &[b"P32073\x02\xff", b"P32073\0\xff"]),
    is_fixed: true,
    layout: &FEW,
    ..BASE
};

pub(crate) const RB628: Facts = Facts {
    model: "RB628",
    numbers: 1..17,
    speech: words(&[b"PHOGR(\x0b"], &[b"P32073\0\xff"]),
    ..RB28
};

pub(crate) const RB48: Facts = Facts {
    model: "RB48",
    bands: &[(400_000_000, 520_000_000)],
    size: 0x160,
    read: &[0x000..0x160],
    own: &[],
    speech: words(&[b"PHOGR[\x17"], NAME),
    is_fixed: false,
    ..RB28
};

pub(crate) const RB648: Facts = Facts {
    model: "RB648",
    numbers: 1..17,
    speech: words(&[b"PHOGRQp"], NAME),
    ..RB48
};

/// They miss letters that come too fast, and want a last word before they give anything.
const RT22_WORDS: Words = Words {
    hello: &[b"PROGRGS"],
    names: &[
        b"P32073",
        b"P3\0\0\x003",
        b"P3207!",
        b"\0\0\0\0\0\0\xf8\xff",
        b"\xff\xff\xf8\xff",
        b"P330h33",
    ],
    steps: &[
        (&[2], Hears::Name(8)),
        (&[YES], Hears::Word(&[YES])),
        (&[7], Hears::Word(&[0x4e])),
    ],
    end: b"E",
    is_slow: true,
    ..program::USUAL
};
const RT22_OWN: &[Range<usize>] = &[0x000..0x010, 0x180..0x200, 0x340..0x400];

pub(crate) const RT22: Facts = Facts {
    model: "RT22",
    bands: &[(400_000_000, 520_000_000)],
    own: RT22_OWN,
    settings: RT22_SETTINGS,
    piece: 0x40,
    layout: &Table {
        fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0],
        ..OLD_LAYOUT
    },
    speech: Speech::Words(RT22_WORDS),
    also: &[
        "RT22FRS", "RT622", "BF-T20", "LT-316", "TD-M8", "KD-C1", "ZT-X6",
    ],
    ..RT21
};

const RT22_SETTINGS: &[Setting] = &[
    OLD_SQUELCH,
    OLD_SAVE,
    OLD_VOX,
    OLD_LEVEL,
    OLD_BEEP,
    OLD_TALKS,
];

pub(crate) const W31E: Facts = Facts {
    maker: "Baofeng",
    model: "W31E",
    size: 0x200,
    read: &[0x000..0x200],
    own: &[0x000..0x010, 0x180..0x200],
    also: &[],
    ..RT22
};

pub(crate) const KDC1T: Facts = Facts {
    maker: "WLN",
    model: "KD-C1T",
    bands: &[(446_000_000, 446_200_000)],
    settings: &[OLD_SQUELCH, OLD_SAVE, OLD_VOX, OLD_LEVEL, OLD_BEEP],
    speech: Speech::Words(Words {
        hello: &[b"TUOGRGS"],
        names: &[b"\0\0\0\0\0\0\xf8", b"P32073"],
        steps: program::USUAL.steps,
        ..RT22_WORDS
    }),
    also: &[],
    ..RT22
};
