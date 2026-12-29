// SPDX-License-Identifier: MPL-2.0

//! The Retevis MA1 for cars.
//!
//! It is asked with the words of the TYT TH-9800 and keeps the same lists of one bit for each channel, but it has
//! 999 channels, and a channel has a tone or a code of its own for each direction.

use std::ops::Range;

use crate::channel::{Channel, Tone};
use crate::family::{Facts, Layout, Speech};
use crate::th9800::{
    ALPHABET, FIRST, IDENT, NAMED_AT, POWERS, ROW, Rows, SCANNED, TH9800, THERE, Tyt, digits,
    to_digits,
};

const RECEIVE: Range<usize> = 0..4;
const SEND: Range<usize> = 4..8;
const RECEIVE_TONE: Range<usize> = 8..10;
const SEND_TONE: Range<usize> = 10..12;
/// The power in the highest two bits, and in the lowest one whether the scan passes it.
const POWER: usize = 12;
const PASSED: u8 = 1;
/// The width in the highest two bits.
const WIDTH: usize = 13;
const NARROW: u8 = 2;
/// What kind of tone is sent in the highest two bits, and what kind is waited for in the bits 2 and 3.
const KINDS: usize = 15;
const DISTANCE: Range<usize> = 16..20;
const NAME: Range<usize> = 24..30;
/// A row before a channel is put into it.
const FRESH: [u8; ROW] = [
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xc0, 0x08, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff,
];
const SAID: &[u8; IDENT] = b"TM-D60W\0V2.17S\0\0";

pub(crate) struct Ma1;

pub(crate) const MA1: Facts = Facts {
    maker: "Retevis",
    model: "MA1",
    numbers: 1..1000,
    bands: &[(108_000_000, 180_000_000), (400_000_000, 512_000_000)],
    layout: &Ma1,
    speech: Speech::Tyt(&Tyt {
        open: b"\x02PROGRA",
        who: b"M\x02",
        said: SAID,
        other: b"TH",
    }),
    ..TH9800
};

/// Whether this file is of one.
pub(crate) fn is_one(file: &[u8]) -> bool {
    file.get(NAMED_AT) == Some(&SAID[..NAMED_AT.len()])
}

/// A tone or a code of the kind that the two bits tell.
fn tone(digits: Option<u32>, kind: u8) -> Tone {
    match (digits, kind & 3) {
        (Some(tone), 1) => Tone::Ctcss(tone as u16),
        (Some(code), 2) => Tone::Dcs(code as u16, false),
        (Some(code), 3) => Tone::Dcs(code as u16, true),
        _ => Tone::None,
    }
}

/// Puts a tone or a code into its two bytes, and gives its kind.
fn put(tone: Tone, bytes: &mut [u8]) -> u8 {
    match tone {
        Tone::None => {
            bytes.fill(0xff);
            0
        }
        Tone::Ctcss(tone) => {
            to_digits(u32::from(tone), bytes);
            1
        }
        Tone::Dcs(code, is_turned) => {
            to_digits(u32::from(code), bytes);
            2 + u8::from(is_turned)
        }
    }
}

impl Layout for Ma1 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = Rows::row(number);
        vec![row..row + ROW]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        [THERE, SCANNED, FIRST]
            .map(|list| Rows::bit(list, number))
            .to_vec()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if !Rows::has(memory, THERE, number) {
            return None;
        }
        let row = &memory[Rows::row(number)..][..ROW];
        let receive = digits(&row[RECEIVE])?.checked_mul(10)?;
        let send = match digits(&row[SEND]) {
            Some(0) => None,
            Some(send) => send.checked_mul(10),
            None => Some(receive),
        };
        let letters = row[NAME].iter().take_while(|l| (0x20..0x7f).contains(*l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send,
            receive_tone: tone(digits(&row[RECEIVE_TONE]), row[KINDS] >> 2),
            send_tone: tone(digits(&row[SEND_TONE]), row[KINDS] >> 6),
            power: POWERS[usize::from(row[POWER] >> 6)],
            wide: row[WIDTH] >> 6 != NARROW,
            scan: Rows::has(memory, SCANNED, number),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let place = Rows::row(number);
        let Some(channel) = channel else {
            Rows::set(memory, THERE, number, false);
            memory[place..place + ROW].fill(0xff);
            return;
        };
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[place..place + ROW];
        if is_new {
            row.copy_from_slice(&FRESH);
        }
        to_digits(channel.receive / 10, &mut row[RECEIVE]);
        to_digits(channel.send.unwrap_or(0) / 10, &mut row[SEND]);
        let far = channel.send.map_or(0, |s| s.abs_diff(channel.receive));
        to_digits(far / 10, &mut row[DISTANCE]);
        if is_new || channel.receive_tone != old.receive_tone {
            let kind = put(channel.receive_tone, &mut row[RECEIVE_TONE]);
            row[KINDS] = row[KINDS] & !0x0c | kind << 2;
        }
        if is_new || channel.send_tone != old.send_tone {
            let kind = put(channel.send_tone, &mut row[SEND_TONE]);
            row[KINDS] = row[KINDS] & 0x3f | kind << 6;
        }
        if is_new || channel.power != old.power {
            let power = POWERS.iter().position(|p| *p == channel.power);
            row[POWER] = row[POWER] & 0x3f | (power.unwrap_or(3) as u8) << 6;
        }
        if channel.wide != (row[WIDTH] >> 6 != NARROW) {
            let width = if channel.wide { 0 } else { NARROW };
            row[WIDTH] = row[WIDTH] & 0x3f | width << 6;
        }
        if is_new || channel.name != old.name {
            row[NAME].fill(0);
            for (to, letter) in row[NAME].iter_mut().zip(channel.name.trim_end().bytes()) {
                let letter = letter.to_ascii_uppercase();
                *to = if ALPHABET.contains(&letter) {
                    letter
                } else {
                    b' '
                };
            }
        }
        if is_new || channel.scan != old.scan {
            row[POWER] = row[POWER] & !PASSED | if channel.scan { 0 } else { PASSED };
            Rows::set(memory, SCANNED, number, channel.scan);
            Rows::set(memory, FIRST, number, false);
        }
        Rows::set(memory, THERE, number, true);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        !Rows::has(memory, THERE, number)
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}
