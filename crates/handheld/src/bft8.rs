// SPDX-License-Identifier: MPL-2.0

//! The Baofeng BF-T8, the Retevis RB27 and their relatives, which count their tones in lists.

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Speech};
use crate::image::ROW;
use crate::program::{self, Hears, Words, YES};
use crate::settings::{LEVELS, SWITCH, VOICE_LATER, bits, setting};
use crate::table::{self, Flag, Names, Table, Tones};

const VOX: &[&str] = &["Off", "1", "2", "3", "4", "5"];

/// The channels come first, and each has two bytes for a tone: its kind and its place in the list.
const LAYOUT: Table = Table {
    start: 0,
    tones: Tones::Listed { all: false },
    power: (12, 0, &[Power::High, Power::Low]),
    narrow: Flag::Bit(12, 1, true),
    scan: Flag::Bit(12, 4, false),
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff],
    no_tone: [0; 2],
    ..table::USUAL
};
const NAMED: Table = Table {
    tones: Tones::Listed { all: true },
    names: Names::Apart(0xd00, 8),
    letters: 6,
    ..LAYOUT
};

const WORDS: Words = Words {
    hello: &[b"\x02PROGRAM"],
    names: &[b".BF-T6."],
    steps: &[(&[2], Hears::Name(7)), (&[YES], Hears::Word(&[YES]))],
    end: b"E",
    ..program::USUAL
};

/// Also Arcshell AR-8 and Baofeng BF-U9.
pub(crate) const BFT8: Facts = Facts {
    model: "BF-T8",
    numbers: 1..100,
    size: 0xb60,
    read: &[0x000..0xb60],
    own: &[],
    settings: &[
        setting("Radio squelch", 0x630, LEVELS),
        bits("Battery saver", 0x633, (2, 1), SWITCH),
        bits("Sends when you speak", 0x631, (0, 3), VOX),
        bits("Key beep", 0x633, (0, 1), SWITCH),
        bits("Voice of the radio", 0x634, (0, 2), VOICE_LATER),
        bits("Not on a busy channel", 0x633, (3, 1), SWITCH),
    ],
    piece: ROW,
    layout: &LAYOUT,
    speech: Speech::Words(WORDS),
    also: &["AR-8", "BF-U9"],
    ..bf888s::FACTS
};

pub(crate) const RT16: Facts = Facts {
    maker: "Retevis",
    model: "RT16",
    numbers: 1..23,
    also: &[],
    is_fixed: true,
    ..BFT8
};

pub(crate) const RB27: Facts = Facts {
    maker: "Retevis",
    model: "RB27",
    letters: 6,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 520_000_000)],
    size: 0x1040,
    read: &[0x0000..0x1040],
    own: &[0x0640..0x0d00],
    layout: &NAMED,
    also: &[],
    ..BFT8
};

pub(crate) const RB27B: Facts = Facts {
    model: "RB27B",
    numbers: 1..23,
    is_fixed: true,
    ..RB27
};

pub(crate) const RB27V: Facts = Facts {
    model: "RB27V",
    numbers: 1..6,
    ..RB27B
};

pub(crate) const RB627B: Facts = Facts {
    model: "RB627B",
    numbers: 1..17,
    ..RB27B
};

pub(crate) const FRSA1: Facts = Facts {
    maker: "BTECH",
    model: "FRS-A1",
    size: 0xdc0,
    read: &[0x000..0xdc0],
    own: &[0x640..0xd00],
    settings: &[
        setting("Radio squelch", 0x630, LEVELS),
        bits("Battery saver", 0x633, (2, 1), SWITCH),
        bits("Sends when you speak", 0x631, (0, 3), VOX),
        bits("Key beep", 0x633, (0, 1), SWITCH),
        bits("Voice of the radio", 0x634, (1, 1), SWITCH),
        bits("Not on a busy channel", 0x633, (3, 1), SWITCH),
    ],
    speech: Speech::Words(Words {
        names: &[b"BF-T8A."],
        ..WORDS
    }),
    ..RB27B
};
