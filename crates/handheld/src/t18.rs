// SPDX-License-Identifier: MPL-2.0

//! The Radtel T18 and the many small Retevis radios with its memory. It is that of a BF-888S, but its settings are
//! others, and each model has its own first word. The law has set the frequencies of most of them.

use std::ops::Range;

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Speech};
use crate::image::ROW;
use crate::program::{self, Hears, Words, YES};
use crate::settings::{GRADES, LEVELS, SPOKEN, SWITCH, Setting, VOICE, VOICE_LATER, bits, setting};
use crate::table::Table;

pub(crate) const T18: Facts = Facts {
    maker: "Radtel",
    model: "T18",
    has_power: false,
    size: 0x3f0,
    read: &[0x000..0x3f0],
    own: OTHERS,
    settings: SETTINGS,
    piece: 8,
    block: 8,
    layout: &Table {
        power: (0, 0, &[]),
        ..bf888s::CHANNELS
    },
    speech: Speech::Words(Words {
        hello: &[b"1ROGRAM"],
        names: &[b"SMP558\0\0"],
        end: b"b",
        ..program::USUAL
    }),
    also: &[],
    ..bf888s::FACTS
};

/// What is neither a channel nor a setting.
const OTHERS: &[Range<usize>] = &[0x000..0x010, 0x1f0..0x3c0, 0x3d0..0x3f0];

const SQUELCH: Setting = setting("Radio squelch", 0x3c1, LEVELS);
const SAVE: Setting = bits("Battery saver", 0x3c0, (1, 1), SWITCH);
const VOX: Setting = bits("Sends when you speak", 0x3c4, (0, 4), GRADES);
const BEEP: Setting = bits("Key beep", 0x3c0, (0, 1), SWITCH);
const TALKS: Setting = bits("Voice of the radio", 0x3c0, (2, 2), VOICE_LATER);
const SETTINGS: &[Setting] = &[SQUELCH, SAVE, VOX, BEEP, TALKS];
const WITHOUT_BEEP: &[Setting] = &[SQUELCH, SAVE, VOX, TALKS];
/// With a switch for sending when somebody speaks.
const SWITCHED: &[Setting] = &[
    SQUELCH,
    SAVE,
    bits("Sends when you speak", 0x3c0, (5, 1), SWITCH),
    bits("Voice level for sending", 0x3c4, (0, 4), GRADES),
    BEEP,
    TALKS,
];

const LAYOUT: Table = Table {
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xfb, 0xff, 0xff, 0xff],
    ..bf888s::CHANNELS
};

/// The first word, what the radio says it is, and the last word. These do not want to hear that a piece arrived.
const fn words(
    hello: &'static [&'static [u8]],
    names: &'static [&'static [u8]],
    end: &'static [u8],
) -> Words {
    Words {
        hello,
        names,
        thanks: false,
        end,
        ..program::USUAL
    }
}

const NAME: &[&[u8]] = &[b"SMP558\x02"];
const SILENT_NAME: &[&[u8]] = &[b"\x06\0\0\0\0\0\0\0"];
const SHORT_NAME: &[&[u8]] = &[b"S\0\0\0\0\0\0\0"];

/// One whose frequencies the law has set.
const fn fixed(
    model: &'static str,
    count: usize,
    words: Words,
    also: &'static [&'static str],
) -> Facts {
    Facts {
        maker: "Retevis",
        model,
        numbers: 1..count + 1,
        has_power: true,
        layout: &LAYOUT,
        speech: Speech::Words(words),
        also,
        is_fixed: true,
        ..T18
    }
}

/// One with any frequency.
const fn free(model: &'static str, count: usize, words: Words) -> Facts {
    Facts {
        is_fixed: false,
        ..fixed(model, count, words, &[])
    }
}

pub(crate) const H777H: Facts = fixed(
    "H777H",
    16,
    words(&[b"C701RAD"], NAME, b"b"),
    &["H777H_FRS", "H777H_PMR"],
);
pub(crate) const RB17: Facts = fixed(
    "RB17",
    16,
    words(&[b"A5OGRAM"], SHORT_NAME, b""),
    &["RB617"],
);
pub(crate) const RB17V: Facts = Facts {
    bands: MURS,
    ..fixed("RB17V", 5, words(&[b"A5OGRAM"], SHORT_NAME, b""), &[])
};
pub(crate) const RB19: Facts = Facts {
    settings: SWITCHED,
    ..fixed("RB19", 22, words(&[b"9COGRAM"], NAME, b"b"), &[])
};
/// The Retevis RT18: after the usual words it also tells its password of six numbers.
const RT18_TALK: Facts = free(
    "RT18",
    16,
    Words {
        steps: &[
            (&[2], Hears::Name(8)),
            (&[YES], Hears::Word(&[YES])),
            (&[5], Hears::Some(6)),
            (&[YES], Hears::Word(&[YES])),
        ],
        ..words(&[b"JSOGRAP"], &[b"\x06"], b"b")
    },
);

pub(crate) const RT18: Facts = Facts {
    settings: &[SQUELCH, SAVE, VOX, BEEP],
    layout: &Table {
        power: (LAYOUT.power.0, LAYOUT.power.1, &[Power::High, Power::Low]),
        ..LAYOUT
    },
    ..RT18_TALK
};
pub(crate) const RB619: Facts = fixed("RB619", 16, words(&[b"9COGRAM"], NAME, b"b"), &[]);
pub(crate) const RT22S: Facts = Facts {
    settings: ENGLISH,
    ..fixed("RT22S", 22, words(&[b"9COGRAM"], NAME, b"b"), &[])
};
pub(crate) const RB19P: Facts = Facts {
    settings: SWITCHED,
    ..fixed("RB19P", 30, words(&[b"70OGRAM"], NAME, b"b"), &[])
};
pub(crate) const RB29: Facts = Facts {
    settings: WITHOUT_BEEP,
    layout: &TALL,
    ..fixed("RB29", 16, words(&[b"S19GRAM"], NAME, b"b"), &["RB629"])
};
pub(crate) const RB87: Facts = Facts {
    settings: &[SQUELCH, SAVE, VOX],
    ..fixed("RB87", 30, words(&[b"C8OGRAN"], &[b"SMP558"], b""), &[])
};
pub(crate) const RT47: Facts = fixed("RT47", 16, on_one_wire(YES), &[]);
pub(crate) const RT47V: Facts = Facts {
    bands: MURS,
    ..fixed("RT47V", 5, on_one_wire(YES), &[])
};
pub(crate) const RT647: Facts = Facts {
    has_power: false,
    layout: T18.layout,
    ..fixed("RT647", 16, on_one_wire(0xf0), &[])
};
pub(crate) const RT68: Facts = fixed(
    "RT68",
    16,
    words(&[b"83OGRAM"], SILENT_NAME, b""),
    &["RT668"],
);
pub(crate) const RB75: Facts = Facts {
    settings: WITHOUT_BEEP,
    ..free("RB75", 30, words(&[b"KVOGRAM"], &[b"SMP558\0"], b"b"))
};
pub(crate) const RB85: Facts = free("RB85", 16, words(&[b"H19GRAM"], NAME, b"b"));
pub(crate) const RT15: Facts = Facts {
    settings: &[
        SQUELCH,
        SAVE,
        VOX,
        bits("Voice of the radio", 0x3c0, (2, 2), VOICE),
    ],
    ..free(
        "RT15",
        16,
        words(
            &[b"KAOGRAM"],
            &[b"\x06\0\0\0\0\0\0\0", b"\x06\x03\xe8\x08", b"\x06MP558"],
            b"b",
        ),
    )
};
pub(crate) const RT20: Facts = Facts {
    settings: &[SQUELCH, SAVE, VOX, BEEP],
    ..free(
        "RT20",
        16,
        Words {
            thanks: true,
            ..words(&[b"8AOGRAM"], NAME, b"b")
        },
    )
};

/// These share the word and the name of the BF-888S, but not its memory.
const fn like_bf888s(model: &'static str, count: usize) -> Facts {
    Facts {
        maker: "Baofeng",
        own: &[0x000..0x010, 0x1f0..0x2b0, 0x2c0..0x3c0, 0x3d0..0x3f0],
        settings: DOUBLE,
        ..free(
            model,
            count,
            Words {
                thanks: true,
                ..words(&[b"PROGRAM"], &[b"P3107\xf7"], b"b")
            },
        )
    }
}

pub(crate) const BFV8A: Facts = Facts {
    layout: &LOW,
    ..like_bf888s("BF-V8A", 16)
};
pub(crate) const FRSB1: Facts = Facts {
    maker: "BTECH",
    is_fixed: true,
    ..like_bf888s("FRS-B1", 22)
};
pub(crate) const BFT20FRS: Facts = Facts {
    own: &[0x160..0x2b0, 0x2d0..0x3f0],
    settings: &[
        setting("Radio squelch", 0x2c1, LEVELS),
        bits("Battery saver", 0x2c0, (1, 1), SWITCH),
        setting("Sends when you speak", 0x2b3, SWITCH),
        bits("Key beep", 0x2c0, (0, 1), SWITCH),
        setting("Voice of the radio", 0x2b0, SWITCH),
        setting("Language of the voice", 0x2b1, SPOKEN),
    ],
    layout: &Table { start: 0, ..LOW },
    ..like_bf888s("BF-T20FRS", 22)
};
pub(crate) const RB18: Facts = Facts {
    has_power: false,
    size: 0x660,
    read: &[0x000..0x660],
    own: &[0x160..0x630, 0x650..0x660],
    settings: &[
        setting("Radio squelch", 0x641, LEVELS),
        bits("Battery saver", 0x640, (1, 1), SWITCH),
        setting("Sends when you speak", 0x633, SWITCH),
        bits("Key beep", 0x640, (0, 1), SWITCH),
        setting("Voice of the radio", 0x630, SWITCH),
    ],
    piece: ROW,
    block: ROW,
    layout: &Table {
        start: 0,
        power: (0, 0, &[]),
        ..LAYOUT
    },
    ..fixed(
        "RB18",
        22,
        Words {
            thanks: true,
            ..words(&[b"PROGRAL"], &[b"P3107\xf7"], b"E")
        },
        &[],
    )
};
pub(crate) const RB618: Facts = Facts {
    model: "RB618",
    numbers: 1..17,
    ..RB18
};

const MURS: &[(u32, u32)] = &[(136_000_000, 174_000_000)];
const ENGLISH: &[Setting] = &[
    SQUELCH,
    SAVE,
    VOX,
    BEEP,
    bits("Voice of the radio", 0x3c0, (2, 1), SWITCH),
];
const DOUBLE: &[Setting] = &[
    SQUELCH,
    SAVE,
    setting("Sends when you speak", 0x2b3, SWITCH),
    BEEP,
    setting("Voice of the radio", 0x2b0, SWITCH),
];
const TALL: Table = Table {
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xf7, 0xff, 0xff, 0xff],
    ..LAYOUT
};
const LOW: Table = Table {
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0b, 0xff, 0xff, 0xff],
    ..LAYOUT
};

/// Those whose cable has one wire for both directions.
const fn on_one_wire(agrees: u8) -> Words {
    Words {
        steps: match agrees {
            YES => program::USUAL.steps,
            _ => &[(&[2], Hears::Name(8)), (&[YES], Hears::Word(&[0xf0]))],
        },
        echoes: true,
        ..words(&[b"47OGRAM"], SILENT_NAME, b"b")
    }
}
