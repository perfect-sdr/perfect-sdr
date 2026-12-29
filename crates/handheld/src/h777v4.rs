// SPDX-License-Identifier: MPL-2.0

//! The Retevis H777 V4 and RT21H, whose rows have an odd length and are read and written one by one.

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Speech};
use crate::program::{self, Words};
use crate::settings::{GRADES, LEVELS, SWITCH, bits, setting};
use crate::table::{self, Digits, Flag, Table, Tones};

const LAYOUT: Table = Table {
    start: 0,
    step: 13,
    digits: Digits::Number,
    tones: Tones::Mixed {
        code: 0x8000,
        turned: 0x4000,
    },
    power: (12, 3, &[Power::Low, Power::High]),
    narrow: Flag::Bit(12, 2, true),
    scan: Flag::Bit(12, 4, false),
    ..table::USUAL
};

pub(crate) const H777V4: Facts = Facts {
    maker: "Retevis",
    model: "H777 V4",
    bands: &[(400_000_000, 520_000_000)],
    size: 0xea,
    read: &[0x00..0xea],
    own: &[],
    settings: &[
        setting("Radio squelch", 0xd1, LEVELS),
        bits("Battery saver", 0xd0, (1, 1), SWITCH),
        bits("Sends when you speak", 0xd0, (5, 1), SWITCH),
        bits("Voice level for sending", 0xd3, (0, 4), GRADES),
        bits("Key beep", 0xd0, (0, 1), SWITCH),
        bits("Voice of the radio", 0xd0, (3, 1), SWITCH),
    ],
    piece: 13,
    block: 13,
    layout: &LAYOUT,
    speech: Speech::Words(Words {
        hello: &[b"C777HAM", b"\x02C777HAM"],
        ..WORDS
    }),
    also: &[],
    ..bf888s::FACTS
};

const WORDS: Words = Words {
    thanks: false,
    end: b"E",
    ..program::USUAL
};

pub(crate) const RT21H: Facts = Facts {
    model: "RT21H",
    bands: &[(400_000_000, 502_000_000)],
    size: 0xd8,
    read: &[0x00..0xd8],
    settings: &[
        setting("Radio squelch", 0xc1, LEVELS),
        bits("Battery saver", 0xc0, (1, 1), SWITCH),
        bits("Sends when you speak", 0xc0, (0, 1), SWITCH),
        bits("Key beep", 0xc8, (1, 1), SWITCH),
        bits("Voice of the radio", 0xc0, (2, 1), SWITCH),
    ],
    piece: 12,
    block: 12,
    // It counts from 335.54432 MHz on.
    layout: &Table {
        step: 12,
        digits: Digits::Short(0x200_0000),
        send: 3,
        receive_tone: 6,
        send_tone: 8,
        power: (10, 3, &[Power::Low, Power::High]),
        narrow: Flag::Bit(10, 2, true),
        scan: Flag::Bit(10, 4, false),
        ..LAYOUT
    },
    speech: Speech::Words(Words {
        hello: &[b"T210GAM", b"\x02T210GAM"],
        ..WORDS
    }),
    ..H777V4
};
