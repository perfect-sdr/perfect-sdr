// SPDX-License-Identifier: MPL-2.0

//! KYD NC-630A: 16 channels without names for 70 cm. Plant-Tours sells it as MT-700.
//! And the KYD IP-620 with 200 channels, which wants another first word.

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::program::{self, Words};
use crate::table::{self, Flag, Table, Tones};

/// Where the memory says what the radio is. Older files end soon after it.
pub(crate) const NAME: usize = 0x01b8;
pub(crate) const SAYS: &[u8] = b"P32073";
pub(crate) const SHORT: usize = 0x0338;
/// What a program writes ends here.
const WRITTEN: usize = 0x0330;
const SIZE: usize = 0x03c8;

const LAYOUT: Table = Table {
    tones: Tones::Octal {
        code: 0x2800,
        turned: 0x8000,
    },
    power: (13, 5, &[Power::Low, Power::High]),
    narrow: Flag::Bit(13, 4, false),
    scan: Flag::Map(0x017e, true),
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff],
    ..table::USUAL
};

pub(crate) const NC630A: Facts = Facts {
    maker: "KYD",
    model: "NC-630A",
    numbers: 1..17,
    letters: 0,
    bands: &[(400_000_000, 520_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[WRITTEN..SIZE],
    settings: &[],
    baud: 9600,
    piece: 8,
    block: 8,
    layout: &LAYOUT,
    speech: Speech::Words(Words {
        names: &[SAYS],
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: false,
    also: &["MT-700"],
    name: Named::Nowhere,
    is_fixed: false,
};

/// Where the memory of the larger one says what it is.
const MARK: std::ops::Range<usize> = 0x0f7e..0x0f80;

/// Whether this is the memory of an IP-620.
pub(crate) fn is_ip620(memory: &[u8]) -> bool {
    memory.get(MARK) == Some(&[0x01, 0xe2])
}

/// The bits of a channel that mean nothing are set, and it is in the scan.
const LARGER: Table = Table {
    start: 0,
    power: (13, 0, &[Power::Low, Power::Middle, Power::High]),
    scan: Flag::Bit(13, 6, true),
    fresh: &[
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xf1, 0xf4, 0xff,
        0xff,
    ],
    ..LAYOUT
};

/// It is built for one of several bands.
pub(crate) const IP620: Facts = Facts {
    model: "IP-620",
    numbers: 1..201,
    bands: &[
        (136_000_000, 174_000_000),
        (200_000_000, 260_000_000),
        (300_000_000, 340_000_000),
        (350_000_000, 390_000_000),
        (400_000_000, 520_000_000),
    ],
    size: 0x2000,
    read: &[0..0x2000],
    // The names of the channels and how it is set.
    own: &[0x0c80..0x2000],
    piece: 0x40,
    block: 0x10,
    layout: &LARGER,
    speech: Speech::Words(Words {
        hello: &[b"iUHOUXUN\x02"],
        names: &[b"\x06KG67\x01\x56\xf8"],
        end: &[program::YES],
        ..program::USUAL
    }),
    has_middle: true,
    also: &[],
    ..NC630A
};
