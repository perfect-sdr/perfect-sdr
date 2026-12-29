// SPDX-License-Identifier: MPL-2.0

//! The memory of a BF-888S: 16 channels without names, for the knob at its top.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone, read_frequency, write_frequency};
use crate::family::{Facts, Layout};
use crate::image::ROW;
use crate::settings::{LEVELS, SWITCH, bits, setting};

const SIDE_KEY: &[&str] = &["Off", "Monitor", "Power", "Alarm"];
const SPOKEN: &[&str] = &["English", "Chinese"];
const VOX: &[&str] = &["1", "2", "3", "4", "5"];

pub(crate) const FACTS: Facts = Facts {
    maker: "Baofeng",
    model: "BF-888S",
    numbers: 1..17,
    letters: 0,
    bands: &[(400_000_000, 470_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: false,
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
};

// The bits of the byte with the kind of sending. All are 1 when something is off.
const NARROW: u8 = 1 << 2;
const STRONG: u8 = 1 << 3;
const NOT_SCANNED: u8 = 1 << 4;
const KIND: usize = 12;
const EMPTY: [u8; ROW] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xfb, 0xff, 0xff, 0xff];

/// Four digits. From 8000 on it is a DCS code, from 12000 on one that is upside down.
fn read_tone(bytes: &[u8]) -> Tone {
    if bytes == [0xff; 2] {
        return Tone::None;
    }
    let digits = [bytes[1] >> 4, bytes[1] & 15, bytes[0] >> 4, bytes[0] & 15];
    // The first one can be more than 9.
    let number = digits.iter().fold(0, |n, d| n * 10 + u16::from(*d));
    match number {
        600..=3000 => Tone::Ctcss(number),
        8001..=11999 => Tone::Dcs(number - 8000, false),
        12001..=12999 => Tone::Dcs(number - 12000, true),
        _ => Tone::None,
    }
}

fn write_tone(tone: Tone) -> [u8; 2] {
    let number = match tone {
        Tone::None => 0,
        Tone::Ctcss(tone) => tone,
        Tone::Dcs(code, false) => 8000 + code,
        Tone::Dcs(code, true) => 12000 + code,
    };
    let two = |n: u16| (n / 10 * 16 + n % 10) as u8;
    [two(number % 100), two(number / 100)]
}

pub(crate) struct Memory;

impl Layout for Memory {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![number * ROW..(number + 1) * ROW]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[number * ROW..][..ROW];
        Some(Channel {
            name: String::new(),
            receive: read_frequency(&row[..4])?,
            send: read_frequency(&row[4..8]),
            receive_tone: read_tone(&row[8..10]),
            send_tone: read_tone(&row[10..12]),
            power: match row[KIND] & STRONG {
                0 => Power::Low,
                _ => Power::High,
            },
            wide: row[KIND] & NARROW == 0,
            scan: row[KIND] & NOT_SCANNED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let row = &mut memory[number * ROW..][..ROW];
        if old.is_none() || channel.is_none() {
            row.copy_from_slice(&EMPTY);
        }
        let Some(channel) = channel else {
            return;
        };
        let old = old.unwrap_or_default();
        row[..4].copy_from_slice(&write_frequency(channel.receive));
        if let Some(send) = channel.send {
            row[4..8].copy_from_slice(&write_frequency(send));
        }
        if old.receive_tone != channel.receive_tone {
            row[8..10].copy_from_slice(&write_tone(channel.receive_tone));
        }
        if old.send_tone != channel.send_tone {
            row[10..12].copy_from_slice(&write_tone(channel.send_tone));
        }
        let mut set = |bit: u8, on: bool| row[KIND] = row[KIND] & !bit | if on { bit } else { 0 };
        set(NARROW, !channel.wide);
        set(STRONG, channel.power != Power::Low);
        set(NOT_SCANNED, !channel.scan);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let row = &memory[number * ROW..][..4];
        row == [0; 4] || row == [0xff; 4]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How a radio had it.
    #[test]
    fn a_channel_as_it_is_known() {
        let mut memory = vec![0xff; FACTS.size];
        let row = [
            0x00, 0x25, 0x21, 0x46, 0x00, 0x25, 0x21, 0x46, 0x93, 0x06, 0x93, 0x06, 0x1b, 0xff,
            0xff, 0xff,
        ];
        memory[0x10..0x20].copy_from_slice(&row);
        let mut channel = Memory.channel(&memory, 1).unwrap();
        assert_eq!(channel.receive, 462_125_000);
        assert_eq!(channel.send, Some(462_125_000));
        assert_eq!(channel.send_tone, Tone::Ctcss(693));
        assert!(channel.wide && !channel.scan && channel.power == Power::High);
        channel.scan = true;
        Memory.write(&mut memory, 1, Some(&channel));
        assert_eq!(memory[0x10 + KIND], 0x0b, "the other bits stay");
        assert_eq!(memory[0x10..0x1c], row[..12]);
        assert_eq!(write_tone(Tone::Dcs(25, false)), [0x25, 0x80]);
        assert_eq!(write_tone(Tone::Dcs(155, true)), [0x55, 0xc1]);
        assert_eq!(read_tone(&[0x55, 0xc1]), Tone::Dcs(155, true));
    }
}
