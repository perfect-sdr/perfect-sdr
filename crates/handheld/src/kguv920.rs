// SPDX-License-Identifier: MPL-2.0

//! Wouxun KG-UV920P-A, a radio for the car with 999 channels.
//!
//! It talks in the frames of the Wouxun handhelds, without mixing them. Its letters are counted from the digit 0 on.

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::table::{self, Digits, Flag, Marks, Names, Table, Tones};
use crate::wouxun::Frames;

const SIZE: usize = 0x6640;
const FLAGS: usize = 13;

const LAYOUT: Table = Table {
    start: 0x0800,
    digits: Digits::DecimalFirst,
    tones: Tones::Marked(Marks {
        code: 0x8000,
        turned: 0x4000,
        tone: 0,
        is_octal: false,
        is_turned: true,
    }),
    send_tone: 8,
    receive_tone: 10,
    // Two numbers mean high power. The second one is what the maker writes.
    power: (
        FLAGS,
        4,
        &[Power::Low, Power::Middle, Power::High, Power::High],
    ),
    narrow: Flag::Any(FLAGS, 0x03, 0x03),
    scan: Flag::Bit(FLAGS, 6, true),
    named: Flag::Bit(FLAGS, 7, true),
    names: Names::Apart(0x4700, 8),
    letters: 8,
    alphabet: b"0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~N !\"#$%&'()*+,-./",
    pad: 80,
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x08, 0x08, 0, 0],
    no_tone: [0; 2],
    ..table::USUAL
};

pub(crate) const KGUV920: Facts = Facts {
    maker: "Wouxun",
    model: "KG-UV920P-A",
    numbers: 1..1000,
    letters: 8,
    bands: &[(136_000_000, 175_000_000), (420_000_000, 520_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 19200,
    piece: 0x40,
    block: 0x40,
    layout: &LAYOUT,
    // "KG-UV920Rr" in its own letters.
    speech: Speech::Wouxun(Frames {
        start: 0x7e,
        seed: None,
        mask: 0x0f,
        name: &[27, 23, 93, 37, 38, 9, 2, 0, 34, 66],
        place: None,
    }),
    has_middle: true,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};
