// SPDX-License-Identifier: MPL-2.0

//! Kenwood TK-7102, TK-8102, TK-7108 and TK-8108, radios for cars with four or eight channels and no names.
//!
//! They talk like many small ones, with one bit more in every byte, and they want to hear twice that something
//! arrived. A file of one begins with a line that is not in the radio.

use crate::bf888s;
use crate::channel::Power;
use crate::family::{Facts, Family, Named, Speech};
use crate::program::{self, Words};
use crate::table::{self, Flag, Table, Tones};

const SIZE: usize = 0x400;
/// What a file begins with.
pub(crate) const TITLE: &[u8; 16] = b"EX3402\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff";
/// Where the memory says which one it is.
const KIND: usize = 0x3c1;

const LAYOUT: Table = Table {
    start: 0x20,
    tones: Tones::Octal {
        code: 0x2800,
        turned: 0x8000,
    },
    power: (13, 5, &[Power::Low, Power::High]),
    narrow: Flag::Bit(12, 1, false),
    scan: Flag::Bit(13, 4, true),
    fresh: &[
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 7, 0x22,
    ],
    ..table::USUAL
};

const fn words(name: &'static [&'static [u8]]) -> Words {
    Words {
        names: name,
        end: b"E",
        twice: true,
        is_even: true,
        ..program::USUAL
    }
}

pub(crate) const TK7102: Facts = Facts {
    maker: "Kenwood",
    model: "TK-7102",
    numbers: 1..5,
    bands: &[(136_000_000, 174_000_000)],
    is_coarse: false,
    can_only_listen: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: 8,
    block: 8,
    layout: &LAYOUT,
    speech: Speech::Words(words(&[b"7102"])),
    also: &[],
    name: Named::Nowhere,
    ..bf888s::FACTS
};

pub(crate) const TK8102: Facts = Facts {
    model: "TK-8102",
    bands: &[(400_000_000, 500_000_000)],
    speech: Speech::Words(words(&[b"8102"])),
    ..TK7102
};

pub(crate) const TK7108: Facts = Facts {
    model: "TK-7108",
    numbers: 1..9,
    speech: Speech::Words(words(&[b"7108"])),
    ..TK7102
};

pub(crate) const TK8108: Facts = Facts {
    model: "TK-8108",
    numbers: 1..9,
    speech: Speech::Words(words(&[b"8108"])),
    ..TK8102
};

/// Which one a file without a note is of.
pub(crate) fn told(file: &[u8]) -> Option<Family> {
    if file.len() != TITLE.len() + SIZE {
        return None;
    }
    match &file[TITLE.len() + KIND..][..4] {
        b"7102" => Some(Family::Tk7102),
        b"8102" => Some(Family::Tk8102),
        b"7108" => Some(Family::Tk7108),
        b"8108" => Some(Family::Tk8108),
        _ => None,
    }
}
