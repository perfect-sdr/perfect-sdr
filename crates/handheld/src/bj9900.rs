// SPDX-License-Identifier: MPL-2.0

//! Baojie BJ-9900, a radio for cars with two receivers.
//!
//! The cable goes where the front of the radio was. Nothing is said first: the program asks for bytes and gets
//! them with nothing around them, and the radio does not say what it is. The memory is kept here in the order in
//! which the program of the maker reads it, which is not the order in the radio: the channels first, 128 for each
//! receiver, then how it is set.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::lt725::{READS, WRITES, YES, head};
use crate::port::Port;

pub(crate) const READY: &str = "Switch the radio off, take its front off and plug the cable in where the front was, not where the microphone is";
pub(crate) const NAME: &[u8] = b"BJ-9900";
const PATIENCE: Duration = Duration::from_secs(2);
const TRIES: usize = 2;

pub(crate) const SIZE: usize = 0x18f1;
const PIECE: usize = 0x30;
/// Where the channels end and how it is set begins.
const CHANNELS: usize = 0x1800;
/// The last part is a byte longer than a piece, and the radio gives it only as a whole.
const LAST: usize = 0x18c0;
/// Where each part is in the radio, in the order in which they are kept here, and how long it is.
const PARTS: [(usize, usize); 6] = [
    (0x0400, CHANNELS),
    (0x0300, PIECE),
    (0x0380, PIECE),
    (0x0200, PIECE),
    (0x0240, PIECE),
    (0x0270, PIECE + 1),
];
/// So many channels has each receiver.
const HALF: usize = 128;
const ROW: usize = 24;
const RECEIVE: usize = 0;
const RECEIVE_TONE: usize = 4;
/// What it does with tones of the keys. Nothing here.
const KEYS: [usize; 2] = [6, 14];
const SEND: usize = 8;
const SEND_TONE: usize = 12;
const FLAGS: usize = 15;
const HIGH: u8 = 0x80;
const WIDE: u8 = 0x40;
const LENGTH: usize = 16;
const LETTERS: Range<usize> = 17..24;
const NOTHING: u32 = 0xffff_ffff;
const CODED: u16 = 0x8000;
const TURNED: u16 = 0x4000;
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz1234567890-";

pub(crate) const BJ9900: Facts = Facts {
    maker: "Baojie",
    model: "BJ-9900",
    numbers: 1..2 * HALF + 1,
    letters: 7,
    bands: &[(109_000_000, 174_000_000), (400_000_000, 470_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: false,
    size: SIZE,
    // The last piece comes with the byte behind it.
    read: &[0..SIZE - 1],
    // How it is set.
    own: &[CHANNELS..SIZE],
    settings: &[],
    baud: 115_200,
    piece: PIECE,
    block: PIECE,
    layout: &Rows,
    speech: Speech::Unasked,
    has_middle: false,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

/// Where the radio has what is kept at this place here.
pub(crate) fn in_radio(place: usize) -> Option<usize> {
    let mut start = 0;
    for (address, length) in PARTS {
        if place < start + length {
            return Some(address + place - start);
        }
        start += length;
    }
    None
}

/// Where what the radio has at this address is kept here.
pub(crate) fn kept(address: usize) -> Option<usize> {
    let mut start = 0;
    for (first, length) in PARTS {
        if (first..first + length).contains(&address) {
            return Some(start + address - first);
        }
        start += length;
    }
    None
}

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = (number - 1) * ROW;
        start..start + ROW
    }

    fn tone(bytes: &[u8]) -> Tone {
        let word = u16::from_be_bytes([bytes[0], bytes[1]]);
        let value = word & 0x3fff;
        match word & CODED {
            _ if value == 0x3fff => Tone::None,
            0 => Tone::Ctcss(value),
            _ => Tone::Dcs(value, word & TURNED != 0),
        }
    }

    fn tone_bytes(tone: Tone) -> [u8; 2] {
        let word = match tone {
            Tone::None => 0xffff,
            Tone::Ctcss(tone) => tone,
            Tone::Dcs(code, is_turned) => CODED | if is_turned { TURNED } else { 0 } | code,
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
        let tens = |at: usize| u32::from_be_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
        let receive = tens(RECEIVE).checked_mul(10)?;
        // Without a frequency to send on it sends where it listens.
        let send = Some(tens(SEND)).filter(|t| *t != NOTHING);
        let send = send.map_or(Some(receive), |t| t.checked_mul(10))?;
        let length = usize::from(row[LENGTH]).min(LETTERS.len());
        let letters = row[LETTERS][..length]
            .iter()
            .filter(|l| l.is_ascii_graphic() || **l == b' ');
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: Some(send),
            receive_tone: Self::tone(&row[RECEIVE_TONE..]),
            send_tone: Self::tone(&row[SEND_TONE..]),
            power: match row[FLAGS] & HIGH {
                0 => Power::Low,
                _ => Power::High,
            },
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
            row.fill(0);
        }
        let receive = channel.receive / 10;
        row[RECEIVE..RECEIVE + 4].copy_from_slice(&receive.to_be_bytes());
        let send = channel.send.map_or(receive, |send| send / 10);
        row[SEND..SEND + 4].copy_from_slice(&send.to_be_bytes());
        row[RECEIVE_TONE..RECEIVE_TONE + 2]
            .copy_from_slice(&Self::tone_bytes(channel.receive_tone));
        row[SEND_TONE..SEND_TONE + 2].copy_from_slice(&Self::tone_bytes(channel.send_tone));
        if is_new {
            for at in KEYS {
                row[at] = 0;
            }
        }
        let high = if channel.power == Power::Low { 0 } else { HIGH };
        let wide = if channel.wide { WIDE } else { 0 };
        row[FLAGS] = row[FLAGS] & !(HIGH | WIDE) | high | wide;
        let name = channel.name.trim_end().as_bytes();
        let name = &name[..name.len().min(LETTERS.len())];
        row[LENGTH] = name.len() as u8;
        row[LETTERS].fill(b' ');
        row[LETTERS][..name.len()].copy_from_slice(name);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)][RECEIVE] == 0xff
    }

    fn can_skip(&self) -> bool {
        false
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

#[derive(Default)]
pub(crate) struct Talk;

impl Talk {
    /// The piece that begins here, as long as the radio gives it.
    fn asks(port: &mut Port, place: usize) -> Result<Option<Vec<u8>>, String> {
        let count = if place == LAST { PIECE + 1 } else { PIECE };
        let address = in_radio(place).ok_or("The radio has nothing there")?;
        port.send(&head(READS, address, count))?;
        port.bytes(count, PATIENCE)
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        // It has no word to begin with. Whether it is there shows when it is asked for something.
        for attempt in 0..TRIES {
            if attempt > 0 {
                port.rest(Duration::from_millis(500));
            }
            port.clear()?;
            if Self::asks(port, 0)?.is_some() {
                return Ok(NAME.to_vec());
            }
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, _: usize) -> Result<Vec<u8>, String> {
        let piece = Self::asks(port, address)?;
        piece.ok_or_else(|| format!("The radio went silent at {address:04X}"))
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let there = in_radio(address).ok_or("The radio has nothing there")?;
        port.send(&[&head(WRITES, there, row.len())[..], row].concat())?;
        match port.byte(PATIENCE)? {
            Some(YES) => Ok(()),
            _ => Err(format!(
                "The radio did not take what was written at {address:04X}"
            )),
        }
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
        assert_eq!(memory[..8], [0x00, 0xdd, 0x71, 0x74, 0xc0, 0x17, 0, 0]);
        assert_eq!(memory[8..16], [0x00, 0xdc, 0x87, 0x14, 0x02, 0x9e, 0, 0xc0]);
        assert_eq!(memory[16..24], *b"\x05Relay  ");
        assert_eq!(Rows.channel(&memory, 1), Some(channel.clone()));
        let low = Channel {
            power: Power::Low,
            wide: false,
            ..channel
        };
        Rows.write(&mut memory, 129, Some(&low));
        assert_eq!(memory[0x0c00 + FLAGS], 0);
        assert_eq!(Rows.channel(&memory, 129), Some(low));
        Rows.write(&mut memory, 129, None);
        assert!(Rows.is_free(&memory, 129));
        assert_eq!(memory[0x0c00 + LENGTH], 0);
    }

    #[test]
    fn the_parts_are_elsewhere_in_the_radio() {
        assert_eq!(in_radio(0), Some(0x0400));
        assert_eq!(in_radio(0x17ff), Some(0x1bff));
        assert_eq!(in_radio(0x1800), Some(0x0300));
        assert_eq!(in_radio(0x1830), Some(0x0380));
        assert_eq!(in_radio(0x1860), Some(0x0200));
        assert_eq!(in_radio(0x1890), Some(0x0240));
        assert_eq!(in_radio(LAST), Some(0x0270));
        assert_eq!(in_radio(SIZE - 1), Some(0x02a0));
        assert_eq!(in_radio(SIZE), None);
        for place in [0, 0x17ff, 0x1800, 0x1830, 0x1860, 0x1890, LAST, SIZE - 1] {
            assert_eq!(in_radio(place).and_then(kept), Some(place));
        }
        assert_eq!(kept(0x0100), None);
    }
}
