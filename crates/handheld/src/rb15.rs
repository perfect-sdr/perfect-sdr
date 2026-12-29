// SPDX-License-Identifier: MPL-2.0

//! The Retevis RB15 and RB615.
//!
//! They are asked for 16 bytes at a time, and everything that is said ends with a byte into which all of it is
//! added. The 99 channels have 16 bytes each, with the frequencies as numbers of 10 Hz, the high byte first.

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Words};
use crate::settings::{LEVELS, SWITCH, Setting, VOICE_LATER, bits};
use crate::table::{self, Digits, Flag, Table, Tones};

const SETTINGS: &[Setting] = &[
    bits("Radio squelch", 0x163, (4, 4), LEVELS),
    bits("Key beep", 0x162, (4, 1), SWITCH),
    bits("Voice of the radio", 0x162, (5, 2), VOICE_LATER),
];

pub(crate) const RB15: Facts = Facts {
    maker: "Retevis",
    model: "RB15",
    numbers: 1..100,
    letters: 0,
    bands: &[(400_000_000, 480_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x7a0,
    read: &[0x0000..0x7a0],
    own: &[0x0000..0x150],
    settings: SETTINGS,
    baud: 9600,
    piece: 16,
    block: 16,
    layout: &Table {
        start: 0x170,
        digits: Digits::NumberFirst,
        receive_tone: 4,
        send: 6,
        tones: Tones::Either,
        no_tone: [0xc0, 0],
        power: (12, 7, &[Power::High, Power::Low]),
        narrow: Flag::Bit(12, 5, true),
        scan: Flag::Bit(12, 2, true),
        fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x24, 0xff, 0xff, 0xff],
        ..table::USUAL
    },
    speech: Speech::Words(Words {
        hello: &[b"21\x05\x10x"],
        steps: &[],
        thanks: false,
        end: b"21\x05\xeeV",
        always: 16,
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const RB615: Facts = Facts {
    model: "RB615",
    ..RB15
};
