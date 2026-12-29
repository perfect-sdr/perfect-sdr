// SPDX-License-Identifier: MPL-2.0

//! Radtel RT-880G: 1024 channels in a memory of nearly 900 kB, of which only four parts are ever written.
//!
//! It is asked like the Ruyage UV58 Plus, a kilobyte at a time. What is read is counted from the eighth
//! kilobyte on. Each part that can be written has a letter of its own and counts its kilobytes from 0.
//!
//! A channel has 48 bytes with its name at the end. Frequencies are counted in steps of 10 Hz.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::program::{self, Words};

const PIECE: usize = 0x400;
const SIZE: usize = 0x35b * PIECE;
const ROWS: usize = 0x2000;
const ROW: usize = 48;
const COUNT: usize = 1024;
/// 0 with frequency, 1 with amplitude as aircraft are heard, 2 with one side band.
const KIND: usize = 0;
const AM: u8 = 1;
const IN_USE: usize = 2;
const NARROW: usize = 3;
const HEARD: Range<usize> = 4..6;
const RECEIVE: Range<usize> = 6..10;
const SEND: Range<usize> = 10..14;
const SENT: Range<usize> = 14..16;
/// In a tone: it is a code, and either that there is a tone or that the code is turned.
const IS_CODE: u16 = 0x2000;
const IS_TONE_OR_TURNED: u16 = 0x1000;
const VALUE: u16 = 0x0fff;
const POWER: usize = 16;
const MARKS: usize = 19;
const NOT_SCANNED: u8 = 0x80;
/// What a new channel has there, as the radio makes one itself.
const NEW_MARKS: u8 = 0x10;
const NAME: Range<usize> = 32..48;
const AIR: Range<u32> = 108_000_000..136_000_000;

pub(crate) const RT880G: Facts = Facts {
    maker: "Radtel",
    model: "RT-880G",
    numbers: 1..COUNT + 1,
    letters: 16,
    bands: &[
        (18_000_000, 64_000_000),
        (64_000_000, 620_000_000),
        (840_000_000, 1_000_000_000),
    ],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    // What lies between the parts that can be written.
    own: &[
        0x1000..0x2000,
        0xe000..0x1a000,
        0x3a000..0xd4000,
        0xd5000..SIZE,
    ],
    settings: &[],
    baud: 115_200,
    piece: PIECE,
    block: PIECE,
    layout: &Rows,
    speech: Speech::Words(Words {
        hello: &[b"4R\x05\x10\x9b"],
        steps: &[],
        thanks: false,
        end: b"4R\x05\xee\x79",
        always: PIECE,
        counted: Some((8, b'W')),
        parts: &[(0, 0x90), (ROWS, 0x91), (0x1a000, 0x92), (0xd4000, 0x99)],
        ..program::USUAL
    }),
    has_middle: true,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

/// A code as it is written, from the number that the radio keeps.
fn spelled(code: u16) -> u16 {
    (code >> 6 & 7) * 100 + (code >> 3 & 7) * 10 + (code & 7)
}

fn counted(code: u16) -> u16 {
    code / 100 % 10 * 64 + code / 10 % 10 * 8 + code % 10
}

fn tone(bytes: &[u8]) -> Tone {
    let both = u16::from_le_bytes([bytes[0], bytes[1]]);
    match (both & IS_CODE != 0, both & IS_TONE_OR_TURNED != 0) {
        (false, false) => Tone::None,
        (false, true) => Tone::Ctcss(both & VALUE),
        (true, turned) => Tone::Dcs(spelled(both & VALUE), turned),
    }
}

fn tone_bytes(tone: Tone) -> [u8; 2] {
    let both = match tone {
        Tone::None => 0,
        Tone::Ctcss(tone) => IS_TONE_OR_TURNED | tone & VALUE,
        Tone::Dcs(code, false) => IS_CODE | counted(code),
        Tone::Dcs(code, true) => IS_CODE | IS_TONE_OR_TURNED | counted(code),
    };
    both.to_le_bytes()
}

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + (number - 1) * ROW;
        start..start + ROW
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let name: Vec<u8> = row[NAME].iter().copied().filter(|b| *b != 0xff).collect();
        let hz = |place: Range<usize>| {
            let tens = u32::from_le_bytes(row[place].try_into().ok()?);
            tens.checked_mul(10)
        };
        Some(Channel {
            name: String::from_utf8_lossy(&name).trim_end().to_string(),
            receive: hz(RECEIVE)?,
            send: Some(hz(SEND)?),
            receive_tone: tone(&row[HEARD]),
            send_tone: tone(&row[SENT]),
            power: match row[POWER] {
                2 => Power::High,
                1 => Power::Middle,
                _ => Power::Low,
            },
            wide: row[NARROW] == 0,
            scan: row[MARKS] & NOT_SCANNED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let was_free = self.is_free(memory, number);
        let row = &mut memory[Self::row(number)];
        let Some(channel) = channel else {
            row.fill(0xff);
            return;
        };
        if was_free {
            row[..NAME.start].fill(0);
            row[MARKS] = NEW_MARKS;
        }
        // Aircraft are heard with amplitude. Whatever else was set for a channel stays.
        row[KIND] = match (AIR.contains(&channel.receive), row[KIND]) {
            (true, _) => AM,
            (false, AM) => 0,
            (false, kind) => kind,
        };
        row[IN_USE] = 1;
        row[NARROW] = u8::from(!channel.wide && row[KIND] == 0);
        row[HEARD].copy_from_slice(&tone_bytes(channel.receive_tone));
        row[RECEIVE].copy_from_slice(&(channel.receive / 10).to_le_bytes());
        let send = channel.send.unwrap_or(channel.receive);
        row[SEND].copy_from_slice(&(send / 10).to_le_bytes());
        row[SENT].copy_from_slice(&tone_bytes(channel.send_tone));
        row[POWER] = match channel.power {
            Power::High => 2,
            Power::Middle => 1,
            Power::Low => 0,
        };
        let not_scanned = if channel.scan { 0 } else { NOT_SCANNED };
        row[MARKS] = row[MARKS] & !NOT_SCANNED | not_scanned;
        row[NAME].fill(0xff);
        let name = channel.name.trim_end().as_bytes();
        let letters = name.len().min(NAME.len());
        row[NAME.start..NAME.start + letters].copy_from_slice(&name[..letters]);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let receive = &memory[Self::row(number)][RECEIVE];
        receive == [0; 4] || receive == [0xff; 4]
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let sends = channel.send.unwrap_or(channel.receive);
        match channel.receive.is_multiple_of(10) && sends.is_multiple_of(10) {
            true => Ok(()),
            false => Err("The radio only has frequencies in steps of 10 Hz".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_of_48_bytes() {
        let mut memory = vec![0xff; SIZE];
        let mut channel = Channel {
            name: "Repeater 1".into(),
            receive: 146_985_000,
            send: Some(146_385_000),
            receive_tone: Tone::None,
            send_tone: Tone::Dcs(36, false),
            power: Power::High,
            wide: true,
            scan: true,
        };
        Rows.write(&mut memory, 2, Some(&channel));
        let row = &memory[ROWS + ROW..ROWS + 2 * ROW];
        assert_eq!(
            row[..20],
            [
                0, 0, 1, 0, 0, 0, 0x04, 0x48, 0xe0, 0, 0xa4, 0x5d, 0xdf, 0, 0x1e, 0x20, 2, 0, 0,
                0x10
            ]
        );
        assert_eq!(row[32..44], *b"Repeater 1\xff\xff");
        assert_eq!(Rows.channel(&memory, 2), Some(channel.clone()));
        assert_eq!(Rows.channel(&memory, 1), None);

        channel.receive = 118_500_000;
        channel.send = Some(118_500_000);
        channel.send_tone = Tone::Ctcss(885);
        channel.receive_tone = Tone::Dcs(754, true);
        channel.wide = false;
        channel.scan = false;
        Rows.write(&mut memory, 2, Some(&channel));
        let row = &memory[ROWS + ROW..ROWS + 2 * ROW];
        assert_eq!(row[..6], [1, 0, 1, 0, 0xec, 0x31]);
        assert_eq!(row[14..16], [0x75, 0x13]);
        assert_eq!(row[19], 0x90);
        // With amplitude there is no narrow.
        channel.wide = true;
        assert_eq!(Rows.channel(&memory, 2), Some(channel));
    }
}
