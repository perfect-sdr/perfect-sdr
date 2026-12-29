// SPDX-License-Identifier: MPL-2.0

//! Feidaxin FD-268, FD-288, FD-150, FD-160, FD-450 and FD-460: 99 channels without names.
//!
//! They are asked with the words of the Puxing PX-777. Power and width are set once for the whole radio, so a
//! channel has neither. What the radio answers when asked for its name is worth nothing, the first bytes of its
//! memory say which one it is.

use crate::family::{Facts, Named, Speech};
use crate::program::{self, Hears, Words, YES};
use crate::table::{self, Table};

const SIZE: usize = 0x0800;
/// The first bytes of the memory, for each model.
const TWO_METRES: &[[u8; 4]] = &[
    [0xff, 0xee, 0x46, 0xff],
    [0xff, 0xee, 0x4b, 0xff],
    [0xff, 0xee, 0x45, 0xff],
    [0xff, 0xee, 0x48, 0xff],
];
const SEVENTY: &[[u8; 4]] = &[
    [0xff, 0xee, 0x47, 0xff],
    [0xff, 0xee, 0x4c, 0xff],
    [0xff, 0xee, 0x44, 0xff],
    [0xff, 0xee, 0x4a, 0xff],
];
const WIDER: &[[u8; 4]] = &[[0xff, 0xf4, 0x44, 0xff]];

/// Whether this is the memory of one of them, and of which.
pub(crate) fn is_fd268a(memory: &[u8]) -> bool {
    TWO_METRES.iter().any(|mark| memory.starts_with(mark))
}

pub(crate) fn is_fd268b(memory: &[u8]) -> bool {
    SEVENTY.iter().any(|mark| memory.starts_with(mark))
}

pub(crate) fn is_fd460uh(memory: &[u8]) -> bool {
    WIDER.iter().any(|mark| memory.starts_with(mark))
}

pub(crate) const FD268A: Facts = Facts {
    maker: "Feidaxin",
    model: "FD-268A",
    numbers: 1..100,
    letters: 0,
    bands: &[(136_000_000, 174_000_000)],
    is_coarse: false,
    has_power: false,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    // What says which one it is.
    own: &[0..0x10],
    settings: &[],
    baud: 9600,
    piece: 8,
    block: 8,
    layout: &Table {
        // It may send while the channel is busy, and nothing is scrambled.
        fresh: &[
            0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xf6, 0xff,
            0xff, 0xff,
        ],
        ..table::USUAL
    },
    speech: Speech::Words(Words {
        hello: &[b"\x02PROGRA"],
        steps: &[(b"M\x02", Hears::Name(8)), (&[YES], Hears::Word(&[YES]))],
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: false,
    also: &["FD-288A", "FD-150A", "FD-160A"],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const FD268B: Facts = Facts {
    model: "FD-268B",
    bands: &[(400_000_000, 470_000_000)],
    also: &["FD-288B", "FD-450A", "FD-460A"],
    ..FD268A
};

pub(crate) const FD460UH: Facts = Facts {
    model: "FD-460UH",
    bands: &[(400_000_000, 480_000_000)],
    also: &[],
    ..FD268A
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::{Channel, Tone};

    #[test]
    fn a_channel_is_kept_as_the_radio_has_it() {
        let layout = FD268A.layout;
        let mut memory = vec![0xff; SIZE];
        assert!(layout.channel(&memory, 1).is_none());
        let channel = Channel {
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Dcs(23, true),
            ..Channel::default()
        };
        layout.write(&mut memory, 2, Some(&channel));
        assert_eq!(
            memory[0x20..0x30],
            [
                0x50, 0x12, 0x56, 0x14, 0x50, 0x12, 0x50, 0x14, 0x23, 0xc0, 0x85, 0x08, 0xf6, 0xff,
                0xff, 0xff
            ]
        );
        let read = layout.channel(&memory, 2).expect("it is there");
        assert_eq!(read.receive, 145_612_500);
        assert_eq!(read.send, Some(145_012_500));
        assert_eq!(read.send_tone, Tone::Ctcss(885));
        assert_eq!(read.receive_tone, Tone::Dcs(23, true));
        layout.write(&mut memory, 2, None);
        assert!(memory[0x20..0x30].iter().all(|b| *b == 0xff));
    }

    #[test]
    fn the_first_bytes_say_which_one_it_is() {
        assert!(is_fd268a(&[0xff, 0xee, 0x4b, 0xff, 0xff]));
        assert!(is_fd268b(&[0xff, 0xee, 0x4c, 0xff, 0xff]));
        assert!(is_fd460uh(&[0xff, 0xf4, 0x44, 0xff, 0xff]));
        assert!(!is_fd268a(&[0xff, 0xee, 0x47, 0xff, 0xff]));
        assert!(!is_fd268b(&[0xff; 8]));
    }
}
