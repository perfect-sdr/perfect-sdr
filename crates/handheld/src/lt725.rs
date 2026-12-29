// SPDX-License-Identifier: MPL-2.0

//! Luiton LT-725UV and the Baojie BJ-218 and BJ-318, radios for cars with two receivers.
//!
//! The program says one word and the radio says yes. Then it gives what is asked for without anything around it,
//! and it does not say what it is. Each receiver has its own 128 channels, here the lower one follows the upper one.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;

pub(crate) const HELLO: &[u8; 8] = b"PROM_LIN";
pub(crate) const READS: &[u8; 4] = b"READ";
pub(crate) const WRITES: &[u8; 4] = b"WRIE";
pub(crate) const END: &[u8; 4] = b"EXIT";
pub(crate) const YES: u8 = 0x06;
const PATIENCE: Duration = Duration::from_secs(2);
const TRIES: usize = 2;

const SIZE: usize = 0x1c00;
const PIECE: usize = 0x40;
const UPPER: usize = 0x0400;
const LOWER: usize = 0x1000;
/// So many channels has each receiver.
const HALF: usize = 128;
const ROW: usize = 24;
const RECEIVE: usize = 0;
const RECEIVE_TONE: usize = 4;
const SEND: usize = 7;
const SEND_TONE: usize = 11;
const FLAGS: usize = 15;
const WIDE: u8 = 0x40;
/// The radio does not look at this one: the power is set for a whole receiver.
const HIGH: u8 = 0x80;
const LENGTH: usize = 16;
const NAME: Range<usize> = 17..24;
const NOTHING: u32 = 0xffff_ffff;
const CODED: u16 = 0x8000;
const TURNED: u16 = 0x4000;
const LETTERS: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789 `{|}!\"#$%&'()*+,-./:;<=>?@[]^_";

pub(crate) const LT725UV: Facts = Facts {
    maker: "Luiton",
    model: "LT-725UV",
    numbers: 1..2 * HALF + 1,
    letters: 7,
    bands: &[(136_000_000, 176_000_000), (400_000_000, 490_000_000)],
    is_coarse: false,
    has_power: false,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    // How it is set, and what each receiver does without a channel.
    own: &[0..UPPER],
    settings: &[],
    baud: 19200,
    piece: PIECE,
    block: PIECE,
    layout: &Rows,
    speech: Speech::Luiton(b"LT-725UV"),
    has_middle: false,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const BJ218: Facts = Facts {
    maker: "Baojie",
    model: "BJ-218",
    speech: Speech::Luiton(b"BJ-218"),
    ..LT725UV
};

pub(crate) const BJ318: Facts = Facts {
    maker: "Baojie",
    model: "BJ-318",
    speech: Speech::Luiton(b"BJ-318"),
    ..LT725UV
};

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = match number - 1 {
            place if place < HALF => UPPER + place * ROW,
            place => LOWER + (place - HALF) * ROW,
        };
        start..start + ROW
    }

    fn tone(bytes: &[u8]) -> Tone {
        let word = u16::from_be_bytes([bytes[0], bytes[1]]);
        let value = word & 0x3fff;
        let digit = |shift: u16| value >> shift & 0x0f;
        match word & CODED {
            _ if value == 0x3fff => Tone::None,
            0 => Tone::Ctcss(value),
            _ => Tone::Dcs(
                digit(8) * 100 + digit(4) * 10 + digit(0),
                word & TURNED != 0,
            ),
        }
    }

    fn tone_bytes(tone: Tone) -> [u8; 2] {
        let word = match tone {
            Tone::None => 0xffff,
            Tone::Ctcss(tone) => tone,
            Tone::Dcs(code, is_turned) => {
                let digits = (code / 100 % 10) << 8 | (code / 10 % 10) << 4 | (code % 10);
                CODED | if is_turned { TURNED } else { 0 } | digits
            }
        };
        word.to_be_bytes()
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
        let hz = |at: usize| {
            let tens = u32::from_be_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
            Some(tens).filter(|t| *t != NOTHING)?.checked_mul(10)
        };
        let length = usize::from(row[LENGTH]).min(NAME.len());
        let letters = row[NAME][..length]
            .iter()
            .filter(|l| l.is_ascii_graphic() || **l == b' ');
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive: hz(RECEIVE)?,
            send: hz(SEND),
            receive_tone: Self::tone(&row[RECEIVE_TONE..]),
            send_tone: Self::tone(&row[SEND_TONE..]),
            power: Power::High,
            wide: row[FLAGS] & WIDE != 0,
            scan: true,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let is_new = self.is_free(memory, number);
        let row = &mut memory[Self::row(number)];
        let Some(channel) = channel else {
            row.fill(0xff);
            row[LENGTH] = 0;
            return;
        };
        if is_new {
            row.fill(0xff);
            row[FLAGS] = HIGH;
        }
        row[RECEIVE..RECEIVE + 4].copy_from_slice(&(channel.receive / 10).to_be_bytes());
        let send = channel.send.map_or(NOTHING, |send| send / 10);
        row[SEND..SEND + 4].copy_from_slice(&send.to_be_bytes());
        row[RECEIVE_TONE..RECEIVE_TONE + 2]
            .copy_from_slice(&Self::tone_bytes(channel.receive_tone));
        row[SEND_TONE..SEND_TONE + 2].copy_from_slice(&Self::tone_bytes(channel.send_tone));
        row[FLAGS] = row[FLAGS] & !WIDE | if channel.wide { WIDE } else { 0 };
        let name = channel.name.trim_end().as_bytes();
        let name = &name[..name.len().min(NAME.len())];
        row[LENGTH] = name.len() as u8;
        row[NAME].fill(0xff);
        row[NAME][..name.len()].copy_from_slice(name);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)][RECEIVE] == 0xff
    }

    fn can_skip(&self) -> bool {
        false
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

/// What asks for bytes or brings them: the word, the address and the count.
pub(crate) fn head(word: &[u8; 4], address: usize, count: usize) -> Vec<u8> {
    let (address, count) = (address as u16, count as u16);
    [&word[..], &address.to_be_bytes(), &count.to_be_bytes()].concat()
}

pub(crate) struct Talk {
    name: &'static [u8],
    is_open: bool,
}

impl Talk {
    pub(crate) fn new(name: &'static [u8]) -> Self {
        Self {
            name,
            is_open: false,
        }
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        for attempt in 0..TRIES {
            // After something went wrong it may still wait for the rest of a row.
            if attempt > 0 || self.is_open {
                port.send(END)?;
                port.rest(Duration::from_millis(500));
            }
            self.is_open = false;
            port.clear()?;
            port.send(HELLO)?;
            if port.byte(PATIENCE)? == Some(YES) {
                self.is_open = true;
                return Ok(self.name.to_vec());
            }
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        port.send(&head(READS, address, count))?;
        let piece = port.bytes(count, PATIENCE)?;
        piece.ok_or_else(|| format!("The radio went silent at {address:04X}"))
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        port.send(&[&head(WRITES, address, row.len())[..], row].concat())?;
        match port.byte(PATIENCE)? {
            Some(YES) => Ok(()),
            _ => Err(format!(
                "The radio did not take what was written at {address:04X}"
            )),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        if std::mem::take(&mut self.is_open) {
            port.send(END)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_of_each_receiver() {
        let mut memory = vec![0xff; SIZE];
        let channel = Channel {
            name: "Relay".into(),
            receive: 145_125_000,
            send: Some(144_525_000),
            receive_tone: Tone::Dcs(23, true),
            send_tone: Tone::Ctcss(670),
            power: Power::High,
            wide: true,
            scan: true,
        };
        Rows.write(&mut memory, 1, Some(&channel));
        let row = &memory[UPPER..UPPER + ROW];
        assert_eq!(row[..7], [0x00, 0xdd, 0x71, 0x74, 0xc0, 0x23, 0xff]);
        assert_eq!(row[7..13], [0x00, 0xdc, 0x87, 0x14, 0x02, 0x9e]);
        assert_eq!(row[13..17], [0xff, 0xff, 0xc0, 5]);
        assert_eq!(row[17..], *b"Relay\xff\xff");
        assert_eq!(Rows.channel(&memory, 1), Some(channel.clone()));
        let quiet = Channel {
            send: None,
            ..channel
        };
        Rows.write(&mut memory, 129, Some(&quiet));
        assert_eq!(memory[LOWER + SEND..LOWER + SEND + 4], [0xff; 4]);
        assert_eq!(Rows.channel(&memory, 129), Some(quiet));
        Rows.write(&mut memory, 129, None);
        assert!(Rows.is_free(&memory, 129));
        assert_eq!(head(READS, 0x1bc0, PIECE), b"READ\x1b\xc0\x00\x40");
    }
}
