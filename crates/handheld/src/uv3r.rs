// SPDX-License-Identifier: MPL-2.0

//! The Baofeng UV-3R.
//!
//! It is spoken to like the UV-B5. A channel has 16 bytes and no name, and the radio keeps every channel twice.

use std::ops::Range;

use crate::bft1::{read_tone, write_tone};
use crate::channel::{Channel, Power, read_frequency, write_frequency};
use crate::family::{Facts, Layout, Speech};
use crate::image::ROW;
use crate::program::{self, Words};
use crate::uvb5;

/// Both lists of rows. The second one is read.
const SENT: usize = 0x0010;
const HEARD: usize = 0x0810;
const RECEIVE_TONE: usize = 4;
const DISTANCE: usize = 5;
const SEND_TONE: usize = 9;
const SWITCHES: usize = 10;
const HIGH: u8 = 0x80;
const WIDE: u8 = 0x40;
const SEND_TURNED: u8 = 0x20;
const RECEIVE_TURNED: u8 = 0x08;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const SEND: usize = 12;
/// From this distance on the radio is told nothing about where it sends, only how far away.
const FAR: u32 = 60_000_000;

pub(crate) const UV3R: Facts = Facts {
    model: "UV-3R",
    letters: 0,
    bands: &[(136_000_000, 235_000_000), (400_000_000, 529_000_000)],
    size: 0x0e40,
    read: &[0..0x0e40],
    // The limits of its bands are there.
    own: &[0x0780..0x0790],
    settings: &[],
    layout: &Rows,
    speech: Speech::Words(Words {
        hello: &[b"\x05PROGRAM"],
        ..program::USUAL
    }),
    ..uvb5::FACTS
};

struct Rows;

impl Rows {
    fn rows(number: usize) -> [Range<usize>; 2] {
        [SENT, HEARD].map(|list| {
            let start = list + (number - 1) * ROW;
            start..start + ROW
        })
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        Self::rows(number).to_vec()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let [_, heard] = Self::rows(number);
        let row = &memory[heard];
        if row[0] == 0xff {
            return None;
        }
        let receive = read_frequency(&row[..4])?;
        let far = read_frequency(&row[DISTANCE..DISTANCE + 4]).unwrap_or(0);
        let switches = row[SWITCHES];
        Some(Channel {
            name: String::new(),
            receive,
            send: match switches & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone: read_tone(row[RECEIVE_TONE], switches & RECEIVE_TURNED != 0),
            send_tone: read_tone(row[SEND_TONE], switches & SEND_TURNED != 0),
            power: match switches & HIGH {
                0 => Power::Low,
                _ => Power::High,
            },
            wide: switches & WIDE != 0,
            scan: true,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        for place in Self::rows(number) {
            let row = &mut memory[place];
            let Some(channel) = channel else {
                row.fill(0xff);
                continue;
            };
            let send = channel.send.unwrap_or(channel.receive);
            let far = send.abs_diff(channel.receive);
            row[..4].copy_from_slice(&write_frequency(channel.receive));
            row[DISTANCE..DISTANCE + 4].copy_from_slice(&write_frequency(far));
            // As the program of others writes it, which the radios have taken for years.
            let sent = match far > FAR {
                true => [0xff; 4],
                false => write_frequency(channel.receive + far),
            };
            row[SEND..SEND + 4].copy_from_slice(&sent);
            let (receive_tone, receive_turned) = write_tone(channel.receive_tone);
            let (send_tone, send_turned) = write_tone(channel.send_tone);
            row[RECEIVE_TONE] = receive_tone;
            row[SEND_TONE] = send_tone;
            let mut switches = row[SWITCHES] & 0x14;
            for (bit, is_on) in [
                (HIGH, channel.power != Power::Low),
                (WIDE, channel.wide),
                (SEND_TURNED, send_turned),
                (RECEIVE_TURNED, receive_turned),
                (BELOW, send < channel.receive),
                (ABOVE, send > channel.receive),
            ] {
                switches |= if is_on { bit } else { 0 };
            }
            row[SWITCHES] = switches;
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let [_, heard] = Self::rows(number);
        memory[heard.start] == 0xff
    }

    fn can_skip(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Tone;

    #[test]
    fn both_rows_of_a_channel() {
        let mut memory = vec![0xff; 0x0e40];
        let channel = Channel {
            name: String::new(),
            receive: 439_012_500,
            send: Some(431_412_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Dcs(23, true),
            power: Power::High,
            wide: false,
            scan: true,
        };
        Rows.write(&mut memory, 3, Some(&channel));
        let [sent, heard] = Rows::rows(3);
        assert_eq!(memory[sent.clone()], memory[heard.clone()]);
        let row = &memory[heard];
        assert_eq!(row[..4], [0x50, 0x12, 0x90, 0x43]);
        assert_eq!(row[4..10], [51, 0, 0, 0x76, 0, 9]);
        // Two bits of which nothing is known stay as they were.
        assert_eq!(row[SWITCHES], HIGH | RECEIVE_TURNED | BELOW | 0x14);
        assert_eq!(row[SEND..], [0x50, 0x12, 0x66, 0x44]);
        assert_eq!(Rows.channel(&memory, 3), Some(channel));
        Rows.write(&mut memory, 3, None);
        assert!(Rows.is_free(&memory, 3));
        assert_eq!(memory[sent], [0xff; 16]);
    }
}
