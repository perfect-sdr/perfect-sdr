// SPDX-License-Identifier: MPL-2.0

//! The first radios of Wouxun: the KG-UVD1P and those that followed until the KG-UV6.

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Hears, Words, YES};
use crate::settings::{GRADES, LEVELS, SWITCH, Setting, bits};
use crate::table::{self, Flag, Names, Table, Tones};

const LAYOUT: Table = Table {
    tones: Tones::Octal {
        code: 0x2800,
        turned: 0x8000,
    },
    power: (13, 5, &[Power::Low, Power::High]),
    narrow: Flag::Bit(13, 4, false),
    scan: Flag::Bit(13, 6, true),
    splits: Flag::Bit(13, 7, true),
    names: Names::Apart(0x1010, 16),
    letters: 6,
    alphabet: b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ?+-",
    ..table::USUAL
};

const fn words(hello: &'static [&'static [u8]]) -> Speech {
    Speech::Words(Words {
        hello,
        agrees: false,
        names: &[b"KG669V"],
        steps: &[(b"", Hears::Name(9)), (&[2, YES], Hears::Word(&[YES]))],
        ..program::USUAL
    })
}

/// They are in the same order in all of them.
const fn settings(start: usize) -> [Setting; 4] {
    [
        bits("Radio squelch", start + 2, (0, 4), LEVELS),
        bits("Battery saver", start + 3, (0, 1), SWITCH),
        bits("Sends when you speak", start + 7, (0, 4), GRADES),
        bits("Key beep", start + 13, (0, 1), SWITCH),
    ]
}

pub(crate) const UVD1P: Facts = Facts {
    maker: "Wouxun",
    model: "KG-UVD1P",
    numbers: 1..129,
    letters: 6,
    bands: &[(136_000_000, 175_000_000), (216_000_000, 520_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x2000,
    read: &[0x0000..0x2000],
    // The limits of its bands.
    own: &[0x0970..0x0980],
    settings: &settings(0x0e20),
    baud: 9600,
    piece: 0x40,
    block: 0x10,
    layout: &LAYOUT,
    speech: words(&[b"HiWOUXUN\x02", b"PROGUV6X\x02"]),
    has_middle: false,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const UV6: Facts = Facts {
    model: "KG-UV6",
    numbers: 1..200,
    own: &[0x0ff0..0x1000],
    settings: &settings(0x0f20),
    speech: words(&[b"HiWXUVD1\x02", b"HiKGUVD1\x02"]),
    ..UVD1P
};

pub(crate) const KG816: Facts = Facts {
    model: "KG-816",
    numbers: 1..200,
    own: &[0x0d70..0x0d80],
    settings: &[],
    speech: words(&[b"HiWOUXUN\x02"]),
    also: &["KG-818"],
    ..UVD1P
};

pub(crate) const KG805G: Facts = Facts {
    model: "KG-805G",
    bands: &[(400_000_000, 470_987_500)],
    speech: words(&[b"HiWOUXUN\x02"]),
    ..UVD1P
};
