// SPDX-License-Identifier: MPL-2.0

//! The memory of a UV-B5 and a UV-B6: 99 channels with names of five letters, for which the radio has its own alphabet.

use std::ops::Range;

use crate::bft1::{read_tone, write_tone};
use crate::channel::{Channel, Power, Tone, read_frequency, write_frequency};
use crate::family::{Facts, Layout, Named, Speech};
use crate::image::ROW;
use crate::program::{self, Words};
use crate::settings::{LEVELS, SWITCH, TURNED, bits, setting};
use crate::uvf8d;

pub(crate) const LETTERS: &[u8] = b"0123456789- ABCDEFGHIJKLMNOPQRSTUVWXYZ/_+*";
const NAMES: usize = 0x0a00;
const NAME: usize = 5;

const VOX: &[&str] = &["Off", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
const SHOWN: &[&str] = &["Frequency", "Name", "Number"];
const SPOKEN: &[&str] = &["English", "Chinese"];

pub(crate) const FACTS: Facts = Facts {
    maker: "Baofeng",
    model: "UV-B5",
    // The place before is what is typed on the keys.
    numbers: 1..100,
    letters: NAME,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 520_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: false,
    counts_tones: true,
    size: 0x1000,
    read: &[0..0x1000],
    // The limits of its bands are there.
    own: &[0x0e00..0x1000],
    settings: &[
        setting("Radio squelch", 0x0d00, LEVELS),
        bits("Battery saver", 0x0d01, (6, 1), SWITCH),
        setting("Sends when you speak", 0x0d06, VOX),
        bits("Dual watch", 0x0d01, (2, 1), SWITCH),
        bits("Key beep", 0x0d01, (4, 1), TURNED),
        bits("Voice of the radio", 0x0d02, (3, 1), SWITCH),
        bits("Language of the voice", 0x0d02, (7, 1), SPOKEN),
        bits("Light", 0x0d01, (5, 1), SWITCH),
        bits("Upper line shows", 0x0d04, (4, 2), SHOWN),
        bits("Lower line shows", 0x0d04, (6, 2), SHOWN),
    ],
    baud: 9600,
    piece: 0x10,
    block: ROW,
    layout: &OLD,
    speech: Speech::Words(Words {
        // It is woken with the first one. Some programs leave its first byte away.
        hello: &[b"\x05PROGRAM", b"PROGRAM"],
        names: &[b"HKT511"],
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

const TURNS: usize = 8;
const RECEIVE_TURNED: u8 = 1 << 4;
const SEND_TURNED: u8 = 1 << 5;
const RECEIVE_TONE: usize = 9;
const SEND_TONE: usize = 10;
const KIND: usize = 11;
// Its bits. The first two are the direction of the offset.
const DIRECTION: u8 = 3;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const STRONG: u8 = 1 << 3;
const NARROW: u8 = 1 << 5;
const SCANNED: u8 = 1 << 6;

pub(crate) struct Memory {
    /// Where the names are, and how long one is.
    names: usize,
    name: usize,
    /// Whether a tone is spelled in two bytes instead of counted in one.
    is_spelled: bool,
}

const OLD: Memory = Memory {
    names: NAMES,
    name: NAME,
    is_spelled: false,
};

/// The TYT TH-350: more channels, and tones as their digits.
pub(crate) const TH350: Facts = Facts {
    maker: "TYT",
    model: "TH-350",
    numbers: 1..129,
    bands: &[
        (130_000_000, 175_000_000),
        (220_000_000, 269_000_000),
        (400_000_000, 520_000_000),
    ],
    counts_tones: false,
    settings: &[],
    layout: &Memory {
        names: NAMES,
        name: NAME,
        is_spelled: true,
    },
    speech: Speech::Words(Words {
        hello: &[b"\x05TROGRAM"],
        names: &[b"HKT511"],
        thanks: false,
        ..program::USUAL
    }),
    ..FACTS
};

/// The one for America has longer names at another place.
pub(crate) const TH350_US: Facts = Facts {
    model: "TH-350 US",
    letters: 8,
    layout: &Memory {
        names: 0x0900,
        name: 8,
        is_spelled: true,
    },
    ..TH350
};

impl Memory {
    fn name_at(&self, number: usize) -> Range<usize> {
        let start = self.names + (number - 1) * self.name;
        start..start + self.name
    }

    /// Where the byte with the switches is: behind the tones.
    fn kind(&self) -> usize {
        if self.is_spelled { KIND + 2 } else { KIND }
    }

    fn tones(&self, row: &[u8]) -> (Tone, Tone) {
        match self.is_spelled {
            true => (uvf8d::tone(&row[9..11]), uvf8d::tone(&row[11..13])),
            false => (
                read_tone(row[RECEIVE_TONE], row[TURNS] & RECEIVE_TURNED != 0),
                read_tone(row[SEND_TONE], row[TURNS] & SEND_TURNED != 0),
            ),
        }
    }
}

impl Layout for Memory {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![number * ROW..(number + 1) * ROW, self.name_at(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[number * ROW..][..ROW];
        let receive = read_frequency(&row[..4])?;
        let offset = read_frequency(&row[4..8]).unwrap_or(0);
        let name = memory[self.name_at(number)].iter();
        let kind = row[self.kind()];
        let (receive_tone, send_tone) = self.tones(row);
        let name: String = name
            .map_while(|b| LETTERS.get(usize::from(*b)))
            .map(|b| char::from(*b))
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match kind & DIRECTION {
                BELOW => receive.checked_sub(offset),
                ABOVE => receive.checked_add(offset),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: match kind & STRONG {
                0 => Power::Low,
                _ => Power::High,
            },
            wide: kind & NARROW == 0,
            scan: kind & SCANNED != 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let row = &mut memory[number * ROW..][..ROW];
        let Some(channel) = channel else {
            row.fill(0xff);
            memory[self.name_at(number)].fill(0xff);
            return;
        };
        if old.is_none() {
            row.fill(0);
        }
        let send = channel.send.unwrap_or(channel.receive);
        row[..4].copy_from_slice(&write_frequency(channel.receive));
        row[4..8].copy_from_slice(&write_frequency(send.abs_diff(channel.receive)));
        if self.is_spelled {
            row[9..11].copy_from_slice(&uvf8d::tone_bytes(channel.receive_tone));
            row[11..13].copy_from_slice(&uvf8d::tone_bytes(channel.send_tone));
        } else {
            let (receive_tone, receive_turned) = write_tone(channel.receive_tone);
            let (send_tone, send_turned) = write_tone(channel.send_tone);
            row[RECEIVE_TONE] = receive_tone;
            row[SEND_TONE] = send_tone;
            for (bit, on) in [(RECEIVE_TURNED, receive_turned), (SEND_TURNED, send_turned)] {
                row[TURNS] = row[TURNS] & !bit | if on { bit } else { 0 };
            }
        }
        let kind = self.kind();
        for (byte, bit, on) in [
            (kind, BELOW, send < channel.receive),
            (kind, ABOVE, send > channel.receive),
            (kind, STRONG, channel.power != Power::Low),
            (kind, NARROW, !channel.wide),
            (kind, SCANNED, channel.scan),
        ] {
            row[byte] = row[byte] & !bit | if on { bit } else { 0 };
        }
        if old.is_none_or(|o| o.name != channel.name) {
            let place = &mut memory[self.name_at(number)];
            place.fill(0xff);
            let name = channel.name.to_ascii_uppercase();
            let letters = name
                .bytes()
                .filter_map(|b| LETTERS.iter().position(|l| *l == b));
            for (to, letter) in place.iter_mut().zip(letters) {
                *to = letter as u8;
            }
        }
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let row = &memory[number * ROW..][..4];
        row == [0; 4] || row == [0xff; 4]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tone;

    /// How a radio had it.
    #[test]
    fn a_channel_as_it_is_known() {
        let mut memory = vec![0xff; FACTS.size];
        let row = [
            0x00, 0x25, 0x32, 0x45, 0, 0, 0, 0, 0, 0x0a, 0x0a, 0x08, 0, 0xff, 0xff, 0xff,
        ];
        memory[0x20..0x30].copy_from_slice(&row);
        memory[0x0a05..0x0a0a].copy_from_slice(&[0x1f, 0x22, 0x1a, 0xff, 0xff]);
        let mut channel = OLD.channel(&memory, 2).unwrap();
        assert_eq!(channel.name, "TWO");
        assert_eq!(channel.receive, 453_225_000);
        assert_eq!(channel.send_tone, Tone::Ctcss(915));
        assert!(channel.wide && !channel.scan && channel.power == Power::High);
        let before = memory.clone();
        channel.name = "TW".into();
        OLD.write(&mut memory, 2, Some(&channel));
        assert_eq!(memory[0x0a05..0x0a0a], [0x1f, 0x22, 0xff, 0xff, 0xff]);
        channel.name = "TWO".into();
        OLD.write(&mut memory, 2, Some(&channel));
        assert_eq!(memory, before);
    }
}
