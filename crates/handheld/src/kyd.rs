// SPDX-License-Identifier: MPL-2.0

//! KYD NC-630A: 16 channels without names for 70 cm. Plant-Tours sells it as MT-700.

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
