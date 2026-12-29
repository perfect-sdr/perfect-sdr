// SPDX-License-Identifier: MPL-2.0

//! The memory of a BF-888S: 16 channels without names, for the knob at its top.

use crate::channel::Power;
use crate::family::{Facts, Named, Speech};
use crate::image::ROW;
use crate::program::{self, Words};
use crate::settings::{GRADES, LEVELS, SPOKEN, SWITCH, Setting, VOICE_LATER, bits, setting};
use crate::table::{self, Flag, Table, Tones};

const SIDE_KEY: &[&str] = &["Off", "Monitor", "Power", "Alarm"];
const VOX: &[&str] = &["1", "2", "3", "4", "5"];

pub(crate) const FACTS: Facts = Facts {
    maker: "Baofeng",
    model: "BF-888S",
    numbers: 1..17,
    letters: 0,
    bands: &[(400_000_000, 470_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x3e0,
    read: &[0x010..0x110, 0x2b0..0x2c0, 0x3c0..0x3e0],
    // Its own name.
    own: &[0x3d0..0x3e0],
    settings: &[
        setting("Radio squelch", 0x3c1, LEVELS),
        bits("Battery saver", 0x3c0, (1, 1), SWITCH),
        setting("Sends when you speak", 0x2b3, SWITCH),
        setting("Voice level for sending", 0x2b4, VOX),
        bits("Key beep", 0x3c0, (0, 1), SWITCH),
        setting("Voice of the radio", 0x2b0, SWITCH),
        setting("Language of the voice", 0x2b1, SPOKEN),
        setting("Side key", 0x3c2, SIDE_KEY),
        setting("Channel 16 scans", 0x2b2, SWITCH),
    ],
    baud: 9600,
    piece: 8,
    block: ROW,
    layout: &CHANNELS,
    // Some want a 2 before the word.
    speech: Speech::Words(Words {
        hello: &[b"PROGRAM", b"\x02PROGRAM"],
        names: &[b"P3107"],
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: false,
    also: &["BF-888", "H777"],
    name: Named::Nowhere,
    is_fixed: false,
};

/// Radios with the same memory. Not all of them say the same name, so that any is taken.
pub(crate) const ALIKE: Facts = Facts {
    maker: "Baofeng",
    model: "BF-M4",
    speech: Speech::Words(Words {
        hello: &[b"PROGRAM", b"\x02PROGRAM"],
        ..program::USUAL
    }),
    also: &[
        "A-8S",
        "AR-5",
        "AR-6",
        "GV-8S",
        "GV-9S",
        "RA-100",
        "MT-8S",
        "GA-2S",
        "H777 Plus",
        "TW-325",
    ],
    ..FACTS
};

/// Baofeng BF-1901 and BF-1904, and Maverick RA-425.
pub(crate) const BF1904: Facts = Facts {
    model: "BF-1904",
    bands: &[(400_000_000, 520_000_000)],
    settings: COMMON,
    speech: Speech::Words(BF1900),
    also: &["BF-1901", "RA-425"],
    ..FACTS
};

pub(crate) const BF1909: Facts = Facts {
    model: "BF-1909",
    size: 0x3f0,
    read: &[0x000..0x3f0],
    own: &[0x000..0x010, 0x110..0x2b0, 0x2c0..0x3c0, 0x3d0..0x3f0],
    also: &[],
    ..BF1904
};

const BF1900: Words = Words {
    hello: &[b"PWPG970", b"\x02PWPG970"],
    ..program::USUAL
};

/// What all of these have.
const COMMON: &[Setting] = &[
    setting("Radio squelch", 0x3c1, LEVELS),
    bits("Battery saver", 0x3c0, (1, 1), SWITCH),
    setting("Sends when you speak", 0x2b3, SWITCH),
    bits("Key beep", 0x3c0, (0, 1), SWITCH),
    setting("Voice of the radio", 0x2b0, SWITCH),
    setting("Language of the voice", 0x2b1, SPOKEN),
];

pub(crate) const MP31: Facts = Facts {
    model: "MP31",
    numbers: 1..39,
    bands: &[(400_000_000, 490_000_000)],
    size: 0x400,
    read: &[0x000..0x400],
    own: &[0x280..0x2b0, 0x2c0..0x400],
    settings: &[
        setting("Radio squelch", 0x26b, LEVELS),
        setting("Battery saver", 0x26c, SWITCH),
        setting("Sends when you speak", 0x2b3, SWITCH),
        setting("Key beep", 0x270, SWITCH),
        setting("Voice of the radio", 0x2b0, SWITCH),
        setting("Language of the voice", 0x2b1, SPOKEN),
    ],
    layout: &Table {
        start: 0,
        ..CHANNELS
    },
    also: &[],
    ..ALIKE
};

/// Zartek ZA-758.
pub(crate) const ZA758: Facts = Facts {
    maker: "Zartek",
    model: "ZA-758",
    size: 0x400,
    read: &[0x000..0x400],
    own: &[0x000..0x010, 0x110..0x3c0, 0x3d0..0x400],
    settings: &[
        setting("Radio squelch", 0x3c1, LEVELS),
        bits("Battery saver", 0x3c0, (1, 1), SWITCH),
        bits("Sends when you speak", 0x3c4, (0, 4), GRADES),
        bits("Key beep", 0x3c0, (0, 1), SWITCH),
        bits("Voice of the radio", 0x3c0, (2, 2), VOICE_LATER),
    ],
    speech: Speech::Words(Words {
        hello: &[b"LROGRAM", b"\x02LROGRAM"],
        ..program::USUAL
    }),
    layout: &Table {
        fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xe3, 0xff, 0xff, 0xff],
        ..CHANNELS
    },
    also: &[],
    ..FACTS
};

pub(crate) const CHANNELS: Table = Table {
    tones: Tones::Decimal,
    power: (KIND, 3, &[Power::Low, Power::High]),
    narrow: Flag::Bit(KIND, 2, true),
    scan: Flag::Bit(KIND, 4, false),
    // The two bits that are set turn something off.
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0xff, 0xff, 0xff],
    ..table::USUAL
};
const KIND: usize = 12;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Tone;
    use crate::family::Layout;

    /// How a radio had it.
    #[test]
    fn a_channel_as_it_is_known() {
        let mut memory = vec![0xff; FACTS.size];
        let row = [
            0x00, 0x25, 0x21, 0x46, 0x00, 0x25, 0x21, 0x46, 0x93, 0x06, 0x93, 0x06, 0x1b, 0xff,
            0xff, 0xff,
        ];
        memory[0x10..0x20].copy_from_slice(&row);
        let mut channel = CHANNELS.channel(&memory, 1).unwrap();
        assert_eq!(channel.receive, 462_125_000);
        assert_eq!(channel.send, Some(462_125_000));
        assert_eq!(channel.send_tone, Tone::Ctcss(693));
        assert!(channel.wide && !channel.scan && channel.power == Power::High);
        channel.scan = true;
        CHANNELS.write(&mut memory, 1, Some(&channel));
        assert_eq!(memory[0x10 + KIND], 0x0b, "the other bits stay");
        assert_eq!(memory[0x10..0x1c], row[..12]);
        let tones = Tones::Decimal;
        for (tone, bytes) in [
            (Tone::Dcs(25, false), [0x25, 0x80]),
            (Tone::Dcs(155, true), [0x55, 0xc1]),
        ] {
            assert_eq!(tones.write(tone), Some(bytes));
            assert_eq!(tones.read(&bytes), tone);
        }
    }
}
