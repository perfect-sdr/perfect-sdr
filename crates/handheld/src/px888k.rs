// SPDX-License-Identifier: MPL-2.0

//! The Puxing PX-888K, a handheld with 128 channels.
//!
//! It is asked with words like many others, and says what it is at once. Its channels are in rows that a table
//! describes; one bit elsewhere says whether a channel is there, and another one whether it is scanned.

use std::ops::Range;

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Hears, Words};
use crate::table::{self, Digits, Flag, Names, Table, Tones};

const SIZE: usize = 0x1000;
/// What it says that it is stands here in its memory too.
const SAID: Range<usize> = 0x0c40..0x0c50;
const NAME: &[u8] = b"PX888D";
const KIND: usize = 12;

pub(crate) const PX888K: Facts = Facts {
    maker: "Puxing",
    model: "PX-888K",
    numbers: 1..129,
    letters: 6,
    bands: &[(134_000_000, 176_000_000), (400_000_000, 480_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    // What says which one it is, and the end that nobody writes.
    own: &[SAID, 0x0fc0..SIZE],
    settings: &[],
    baud: 9600,
    piece: 0x40,
    block: 0x40,
    layout: &Table {
        start: 0,
        digits: Digits::DecimalFirst,
        tones: Tones::DecimalFirst,
        send_tone: 8,
        receive_tone: 10,
        power: (KIND, 4, &[Power::Low, Power::High]),
        narrow: Flag::Bit(KIND, 3, false),
        scan: Flag::Map(0x0c30, true),
        used: Flag::Map(0x0c20, true),
        names: Names::Apart(0x0800, 8),
        letters: 6,
        // Wide, with low power.
        fresh: &[
            0x14, 0x61, 0, 0, 0x14, 0x61, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xc8, 0, 0xff, 0xff,
        ],
        ..table::USUAL
    },
    speech: Speech::Words(Words {
        hello: &[b"XONLINE"],
        agrees: false,
        steps: &[(b"", Hears::Name(8))],
        names: &[NAME],
        thanks: false,
        end: b"E",
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

/// Whether a file of this length is of this radio.
pub(crate) fn is_px888k(file: &[u8]) -> bool {
    file.get(SAID).is_some_and(|said| said.starts_with(NAME))
}
