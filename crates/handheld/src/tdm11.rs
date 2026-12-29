// SPDX-License-Identifier: MPL-2.0

//! TIDRADIO TD-M11, a small radio with 22 or 16 channels without names.
//!
//! It asks for a word of its own and then for a password, which is empty unless somebody set one. The low byte
//! of an address comes first, and it gives nothing but the piece and its sum.

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Hears, Words};
use crate::table::{self, Flag, Table};

const SIZE: usize = 0x450;
const FLAGS: usize = 12;
const YES: u8 = b'A';
/// The password of a radio on which none was set.
const OPEN: &[u8] = &[0xff; 6];
/// It does not say what it is, so this is kept for it.
const KEPT: &[u8] = b"TD-M11";

const LAYOUT: Table = Table {
    start: 0,
    power: (FLAGS, 3, &[Power::Low, Power::High]),
    narrow: Flag::Bit(FLAGS, 2, true),
    scan: Flag::Bit(FLAGS, 4, true),
    ..table::USUAL
};

const WORDS: Words = Words {
    hello: &[b"STD-M11-"],
    agrees: false,
    steps: &[
        (b"", Hears::Means(&[YES], KEPT)),
        (OPEN, Hears::Word(&[YES])),
    ],
    names: &[KEPT],
    thanks: false,
    end: b"E",
    yes: YES,
    bare: 16,
    ..program::USUAL
};

/// The one with 22 channels.
pub(crate) const TDM11_22: Facts = Facts {
    maker: "TIDRADIO",
    model: "TD-M11 22 FRS",
    numbers: 1..23,
    bands: &[
        (136_000_000, 174_000_000),
        (200_000_000, 260_000_000),
        (350_000_000, 390_000_000),
        (400_000_000, 520_000_000),
    ],
    is_coarse: false,
    size: SIZE,
    read: &[0..SIZE],
    // What was measured for this one radio at its maker.
    own: &[0x400..SIZE],
    settings: &[],
    piece: 16,
    block: 16,
    layout: &LAYOUT,
    speech: Speech::Words(WORDS),
    also: &[],
    name: Named::Nowhere,
    ..bf888s::FACTS
};

/// The one with 16 channels. It has another word, and an older one says the word of the first with another end.
pub(crate) const TDM11_16: Facts = Facts {
    model: "TD-M11 16 PMR",
    numbers: 1..17,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 520_000_000)],
    speech: Speech::Words(Words {
        hello: &[b"STD-M12\xff", b"STD-M11\xff"],
        ..WORDS
    }),
    also: &["TD-M11 16 PMR v0.9.5"],
    ..TDM11_22
};
