// SPDX-License-Identifier: MPL-2.0

//! The Abbree AR-518, sold as the Iradio UV-5118 and under other names, a handheld with 128 channels without names.
//!
//! It is asked like the Retevis RB15, for 16 bytes at a time with a sum behind everything, but what its files
//! begin with lies a little further on in the radio. Frequencies are numbers of 10 Hz, the low byte first.

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Words};
use crate::table::{self, Digits, Flag, Table, Tones};

const SIZE: usize = 0x850;
const KIND: usize = 12;

pub(crate) const AR518: Facts = Facts {
    maker: "Abbree",
    model: "AR-518",
    numbers: 1..129,
    letters: 0,
    // It can listen below and to aircraft too, but a channel here is one that it may send on.
    bands: &[(136_000_000, 660_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: 16,
    block: 16,
    layout: &Table {
        start: 0x50,
        digits: Digits::Number,
        receive_tone: 4,
        send: 6,
        tones: Tones::Apart {
            code: 0x1800,
            turned: 0x2800,
        },
        no_tone: [0, 0x30],
        power: (KIND, 7, &[Power::High, Power::Low]),
        narrow: Flag::Bit(KIND, 6, true),
        scan: Flag::Bit(KIND, 0, true),
        fresh: &[
            0xff, 0xff, 0xff, 0xff, 0, 0x30, 0xff, 0xff, 0xff, 0xff, 0, 0x30, 0, 0, 0, 0,
        ],
        ..table::USUAL
    },
    speech: Speech::Words(Words {
        hello: &[b"93\x05\x10\x81"],
        steps: &[],
        thanks: false,
        end: b"93\x05\xee\x5f",
        always: 16,
        shift: 0x340,
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: true,
    also: &["UV-5118", "FT-UV78", "RT-850", "UV58"],
    name: Named::Nowhere,
    is_fixed: false,
};
