// SPDX-License-Identifier: MPL-2.0

//! The memory of a BF-T1: 20 channels without names. The power is the same in all of them.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone, read_frequency, write_frequency};
use crate::family::{Facts, Layout, Named, Speech};
use crate::image::ROW;
use crate::program::{self, Words};
use crate::settings::{LEVELS, SWITCH, VOICE, bits, setting};

const LIGHT: &[&str] = &["Off", "With keys", "On"];
const POWER: &[&str] = &["Low", "High"];

pub(crate) const FACTS: Facts = Facts {
    maker: "Baofeng",
    model: "BF-T1",
    // The place before is something else.
    numbers: 1..21,
    letters: 0,
    bands: &[(400_000_000, 470_000_000)],
    is_coarse: true,
    has_power: false,
    can_only_listen: false,
    counts_tones: true,
    size: 0x800,
    read: &[0..0x800],
    // The limits of its bands, and what no program writes.
    own: &[0x150..0x160, 0x180..0x800],
    settings: &[
        setting("Radio squelch", 0x162, LEVELS),
        bits("Battery saver", 0x165, (7, 1), SWITCH),
        setting("Voice level for sending", 0x163, LEVELS),
        bits("Key beep", 0x165, (3, 1), SWITCH),
        setting("Voice of the radio", 0x16a, VOICE),
        bits("Light", 0x165, (0, 2), LIGHT),
        bits("Not on a busy channel", 0x165, (4, 1), SWITCH),
        setting("Power in all channels", 0x16f, POWER),
    ],
    baud: 9600,
    piece: 0x10,
    block: ROW,
    layout: &Memory,
    // It does not want to hear that a piece arrived, and begins anew at the end.
    speech: Speech::Words(Words {
        names: &[b" BF9100S"],
        thanks: false,
        end: b"b",
        restarts: true,
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

const RECEIVE_TONE: usize = 4;
const OFFSET: usize = 5;
const SEND_TONE: usize = 9;
const KIND: usize = 10;
// Its bits.
const BELOW: u8 = 1;
const ABOVE: u8 = 1 << 1;
const RECEIVE_TURNED: u8 = 1 << 3;
const SEND_TURNED: u8 = 1 << 5;
const WIDE: u8 = 1 << 6;
const SCANNED: u8 = 1 << 7;

/// The tones and codes in one list, 0 is none.
pub(crate) fn read_tone(place: u8, is_turned: bool) -> Tone {
    match place {
        0 => Tone::None,
        1..=50 => Tone::at(1, place - 1),
        _ => Tone::at(if is_turned { 3 } else { 2 }, place - 51),
    }
}

/// The place in that list, and whether it is upside down.
pub(crate) fn write_tone(tone: Tone) -> (u8, bool) {
    match tone.place() {
        Ok((1, place)) => (place + 1, false),
        Ok((kind @ 2.., place)) => (place + 51, kind == 3),
        _ => (0, false),
    }
}

pub(crate) struct Memory;

impl Layout for Memory {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![number * ROW..(number + 1) * ROW]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[number * ROW..][..ROW];
        let receive = read_frequency(&row[..4])?;
        let kind = row[KIND];
        let offset = read_frequency(&row[OFFSET..OFFSET + 4]).unwrap_or(0);
        Some(Channel {
            name: String::new(),
            receive,
            send: match kind & (BELOW | ABOVE) {
                BELOW => receive.checked_sub(offset),
                ABOVE => receive.checked_add(offset),
                _ => Some(receive),
            },
            receive_tone: read_tone(row[RECEIVE_TONE], kind & RECEIVE_TURNED != 0),
            send_tone: read_tone(row[SEND_TONE], kind & SEND_TURNED != 0),
            power: Power::High,
            wide: kind & WIDE != 0,
            scan: kind & SCANNED != 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let is_new = self.channel(memory, number).is_none();
        let row = &mut memory[number * ROW..][..ROW];
        if is_new || channel.is_none() {
            row.fill(0xff);
        }
        let Some(channel) = channel else {
            return;
        };
        if is_new {
            row[KIND] = 0;
        }
        let send = channel.send.unwrap_or(channel.receive);
        row[..4].copy_from_slice(&write_frequency(channel.receive));
        let offset = write_frequency(send.abs_diff(channel.receive));
        row[OFFSET..OFFSET + 4].copy_from_slice(&offset);
        let (receive_tone, receive_turned) = write_tone(channel.receive_tone);
        let (send_tone, send_turned) = write_tone(channel.send_tone);
        row[RECEIVE_TONE] = receive_tone;
        row[SEND_TONE] = send_tone;
        for (bit, on) in [
            (BELOW, send < channel.receive),
            (ABOVE, send > channel.receive),
            (RECEIVE_TURNED, receive_turned),
            (SEND_TURNED, send_turned),
            (WIDE, channel.wide),
            (SCANNED, channel.scan),
        ] {
            row[KIND] = row[KIND] & !bit | if on { bit } else { 0 };
        }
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
            0x00, 0x50, 0x71, 0x43, 0x02, 0, 0, 0, 0, 0x02, 0x40, 0xff, 0xff, 0xff, 0xff, 0xff,
        ];
        memory[0x10..0x20].copy_from_slice(&row);
        let channel = Memory.channel(&memory, 1).unwrap();
        assert_eq!(channel.receive, 437_150_000);
        assert_eq!(channel.send, Some(437_150_000));
        assert_eq!(channel.receive_tone, Tone::Ctcss(693));
        assert!(channel.wide && !channel.scan);
        Memory.write(&mut memory, 2, Some(&channel));
        assert_eq!(memory[0x20..0x30], row);
    }
}
