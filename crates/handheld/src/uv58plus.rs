// SPDX-License-Identifier: MPL-2.0

//! The Ruyage UV58 Plus, also sold as the Iradio UV-5118 Plus, a handheld with 999 channels.
//!
//! It is asked like the Abbree AR-518, but for 128 bytes at a time, and an address counts these pieces. What is
//! read lies far further on than what is written, and writing has a letter of its own.

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Words};
use crate::table::{self, Digits, Flag, Names, Table, Tones};

const SIZE: usize = 0xa000;
const PIECE: usize = 0x80;
const KIND: usize = 16;

pub(crate) const UV58PLUS: Facts = Facts {
    maker: "Ruyage",
    model: "UV58Plus",
    numbers: 1..1000,
    letters: 10,
    // It can listen to aircraft too, but a channel here is one that it may send on.
    bands: &[(136_000_000, 560_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: PIECE,
    block: PIECE,
    layout: &Table {
        start: 0x1000,
        step: 32,
        digits: Digits::Number,
        receive_tone: 4,
        send: 6,
        tones: Tones::Apart {
            code: 0x1800,
            turned: 0x2800,
        },
        no_tone: [0, 0x30],
        power: (KIND, 6, &[Power::High, Power::Low]),
        narrow: Flag::Bit(KIND, 7, true),
        scan: Flag::Bit(KIND, 5, true),
        names: Names::Inside(22),
        letters: 10,
        pad: b' ',
        fresh: &[
            0xff, 0xff, 0xff, 0xff, 0, 0x30, 0xff, 0xff, 0xff, 0xff, 0, 0x30, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20,
        ],
        ..table::USUAL
    },
    speech: Speech::Words(Words {
        hello: &[b"58\x05\x10\x82"],
        steps: &[],
        thanks: false,
        end: b"58\x05\xee\x60",
        always: PIECE,
        counted: Some((0x7820, b'I')),
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: true,
    also: &["UV-5118plus", "RT-890"],
    name: Named::Nowhere,
    is_fixed: false,
};
