// SPDX-License-Identifier: MPL-2.0

//! The Yaesu FT-2800M for the car.
//!
//! It copies its memory when a key is pressed: eight bytes that say what it is, and then frames of 32 bytes, each
//! with its number and a sum, and each answered. Every byte has a ninth bit that makes its ones even. A channel has
//! 16 bytes, and its name of six letters is elsewhere.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::ft4::NO_ECHO;
use crate::job::Radio;
use crate::port::Port;
use crate::vx;
use crate::yaesu::{
    Copied, Hand, NOT_WAITING, NOTHING, OFFER, OFFERS, OTHER, OTHER_BACK, PATIENCE, Parts, WAIT,
};

const NUMBERS: Range<usize> = 0..200;
const SIZE: usize = 7680;
const ROW: usize = 16;
const NAMES: usize = 0x0e00;
const LETTERS: usize = 6;
const RECEIVE: Range<usize> = 0..4;
/// Bytes that the program of the maker fills in the same way for every channel.
const FILLED: Range<usize> = 4..8;
/// How far away it sends, in steps of 100 kHz.
const DISTANCE: Range<usize> = 8..10;
const EMPTY: Range<usize> = 10..12;
/// Where it sends in the lowest two bits, the power above, and above that the width and whether the scan passes it.
const WAY: usize = 12;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const NARROW: u8 = 0x10;
const ALWAYS: u8 = 0x20;
const PASSED: u8 = 0x40;
const FIRST: u8 = 0x80;
/// Which tone or code counts in the lowest two bits.
const KIND: usize = 13;
const KIND_ALWAYS: u8 = 0xf0;
const TONE: usize = 14;
const CODE: usize = 15;
const POWERS: [Power; 4] = [Power::High, Power::Middle, Power::Middle, Power::Low];
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789()+-=*/|_";
const FREE: u8 = 0xff;
/// So long the last word of the radio may take.
const LAST: Duration = Duration::from_millis(500);

/// What it says about itself has so many bytes.
pub(crate) const NAME: usize = 8;
pub(crate) const BLOCK: usize = 32;
pub(crate) const YES: [u8; 3] = [0x0c, 6, 0];
/// What follows the last frame.
pub(crate) const END: [u8; 8] = [0x0c, 2, 0x41, 0x33, 0x35, 0, 0, 0xb7];

pub(crate) const FT2800: Facts = Facts {
    model: "FT-2800M",
    numbers: NUMBERS,
    bands: &[(137_000_000, 174_000_000)],
    is_coarse: false,
    can_only_listen: false,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    baud: 9600,
    piece: BLOCK,
    block: BLOCK,
    layout: &Rows,
    speech: Speech::Copied(&Copied {
        model: b"\x0c\x01A35",
        parts: Parts::Framed,
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold MHz, LOW and D/MR",
            give: "Press MHz on the radio",
            take: "Press LOW on the radio so that it shows RX",
        },
    }),
    also: &[],
    name: Named::Nowhere,
    ..vx::FT1802
};

/// A frame with its number and the sum of all of it.
pub(crate) fn frame(number: usize, bytes: &[u8]) -> Vec<u8> {
    let mut frame = vec![0x0c, 3, 0, 0, number as u8];
    frame.extend(bytes);
    frame.push(frame.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)));
    frame
}

/// A number in digits, two in a byte, the highest ones first.
fn digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0, |sum, b| {
        let (high, low) = (u32::from(b >> 4), u32::from(b & 0x0f));
        (high < 10 && low < 10).then_some(sum * 100 + high * 10 + low)
    })
}

fn to_digits(mut number: u32, bytes: &mut [u8]) {
    for byte in bytes.iter_mut().rev() {
        *byte = (((number / 10 % 10) << 4) | (number % 10)) as u8;
        number /= 100;
    }
}

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        number * ROW..(number + 1) * ROW
    }

    fn name(number: usize) -> Range<usize> {
        let start = NAMES + number * LETTERS;
        start..start + LETTERS
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number), Self::name(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[Self::row(number)];
        if row[0] == FREE {
            return None;
        }
        let receive = digits(&row[RECEIVE])?.checked_mul(10)?;
        let far = digits(&row[DISTANCE])? * 100_000;
        let (send_tone, receive_tone) = match row[KIND] & 3 {
            1 => (Tone::at(1, row[TONE]), Tone::None),
            2 => (Tone::at(1, row[TONE]), Tone::at(1, row[TONE])),
            3 => (Tone::at(2, row[CODE]), Tone::at(2, row[CODE])),
            _ => (Tone::None, Tone::None),
        };
        let letters = memory[Self::name(number)].iter();
        let letters = letters.take_while(|l| (0x20..0x7f).contains(*l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[WAY] & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[WAY] >> 2 & 3)],
            wide: row[WAY] & NARROW == 0,
            scan: row[WAY] & (PASSED | FIRST) == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let Some(channel) = channel else {
            memory[Self::row(number)].fill(FREE);
            return;
        };
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[Self::row(number)];
        if row[0] == FREE {
            row.fill(0);
        }
        row[FILLED].fill(0xff);
        row[EMPTY].fill(0);
        row[WAY] |= ALWAYS;
        row[KIND] = row[KIND] & 3 | KIND_ALWAYS;
        to_digits(channel.receive / 10, &mut row[RECEIVE]);
        let send = channel.send.unwrap_or(channel.receive);
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        to_digits(send.abs_diff(channel.receive) / 100_000, &mut row[DISTANCE]);
        row[WAY] = row[WAY] & !3 | way;
        let tones = (channel.send_tone, channel.receive_tone);
        if is_new || tones != (old.send_tone, old.receive_tone) {
            let kind = match tones {
                (Tone::Ctcss(_), Tone::None) => 1,
                (Tone::Ctcss(_), _) => 2,
                (Tone::Dcs(..), _) => 3,
                (Tone::None, _) => 0,
            };
            match channel.send_tone.place() {
                Ok((1, at)) => row[TONE] = at,
                Ok((2, at)) => row[CODE] = at,
                _ => {}
            }
            row[KIND] = row[KIND] & !3 | kind;
        }
        if is_new || channel.power != old.power {
            let power = POWERS.iter().position(|p| *p == channel.power);
            row[WAY] = row[WAY] & !0x0c | (power.unwrap_or(0) as u8) << 2;
        }
        row[WAY] = row[WAY] & !NARROW | if channel.wide { 0 } else { NARROW };
        if is_new || channel.scan != old.scan {
            row[WAY] = row[WAY] & !(PASSED | FIRST) | if channel.scan { 0 } else { PASSED };
        }
        if is_new || channel.name != old.name {
            let name = &mut memory[Self::name(number)];
            name.fill(b' ');
            for (to, letter) in name.iter_mut().zip(channel.name.bytes()) {
                let letter = letter.to_ascii_uppercase();
                *to = if ALPHABET.contains(&letter) {
                    letter
                } else {
                    b' '
                };
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)][0] == FREE
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        if !far.is_multiple_of(100_000) || far > 99_900_000 {
            return Err("The radio sends at a distance in steps of 100 kHz".into());
        }
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) | (Tone::Ctcss(_), Tone::None) => Ok(()),
            (send, receive) if send == receive => Ok(()),
            (Tone::None, _) => {
                Err("The radio cannot wait for a tone or a code that it does not send".into())
            }
            (Tone::Dcs(..), Tone::None) => {
                Err("The radio cannot send a code without waiting for it".into())
            }
            _ => Err(
                "The radio has one tone or one code for a channel, the same in both directions"
                    .into(),
            ),
        }
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

pub(crate) struct Talk {
    how: &'static Copied,
    size: usize,
    /// What it said that it is.
    name: Vec<u8>,
    /// What the radio has, as far as it came.
    memory: Vec<u8>,
    /// What it takes, and how much of it went.
    wanted: Vec<u8>,
    gone: usize,
    is_taking: bool,
}

impl Talk {
    pub(crate) fn new(how: &'static Copied, size: usize) -> Self {
        Self {
            how,
            size,
            name: Vec::new(),
            memory: Vec::new(),
            wanted: Vec::new(),
            gone: 0,
            is_taking: false,
        }
    }

    /// The cable has one wire, so that everything comes back.
    fn say(port: &mut Port, words: &[u8]) -> Result<(), String> {
        port.send(words)?;
        match port.bytes(words.len(), PATIENCE)? {
            Some(echo) if echo == words => Ok(()),
            Some(_) => Err(OTHER_BACK.into()),
            None => Err(NO_ECHO.into()),
        }
    }

    /// What it is goes again and again until it waits for it.
    fn offer(&self, port: &mut Port) -> Result<(), String> {
        for _ in 0..OFFERS {
            Self::say(port, &self.name)?;
            match port.bytes(YES.len(), OFFER)? {
                Some(yes) if yes == YES => return Ok(()),
                Some(_) => break,
                None => {}
            }
        }
        Err(NOT_WAITING.into())
    }
}

impl Radio for Talk {
    /// Waits until the radio begins to send. What it is comes first.
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        *self = Self::new(self.how, self.size);
        port.even()?;
        let end = Instant::now() + WAIT;
        let mut heard: Vec<u8> = Vec::new();
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match port.byte(left.min(Duration::from_secs(1)))? {
                Some(byte) => heard.push(byte),
                None if heard.len() >= NAME => return Err(OTHER.into()),
                None if Instant::now() >= end => return Err(NOTHING.into()),
                None => continue,
            }
            let first = heard.len().saturating_sub(NAME);
            if heard.len() >= NAME && heard[first..].starts_with(self.how.model) {
                self.name = heard.split_off(first);
                break;
            }
            if heard.len() > 4 * NAME {
                return Err(OTHER.into());
            }
        }
        Self::say(port, &YES)?;
        Ok(self.name.clone())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let end = (address + count).min(self.size);
        while self.memory.len() < end {
            let at = self.memory.len();
            let Some(framed) = port.bytes(BLOCK + 6, PATIENCE)? else {
                return Err(format!("The radio went silent at {at:04X}"));
            };
            let bytes = &framed[5..5 + BLOCK];
            if framed != frame(usize::from(framed[4]), bytes) {
                return Err("What the radio sent did not arrive whole. Read it again".into());
            }
            self.memory.extend(bytes);
            Self::say(port, &YES)?;
            if self.memory.len() >= self.size {
                // It ends with a word that needs no answer.
                port.bytes(END.len(), LAST)?;
            }
        }
        Ok(self.memory[address.min(end)..end].to_vec())
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        if !self.is_taking {
            if self.memory.len() < self.size {
                return Err("Read the radio first".into());
            }
            self.wanted = self.memory.clone();
            self.gone = 0;
            self.is_taking = true;
        }
        let behind = address + row.len();
        self.wanted[address..behind].copy_from_slice(row);
        while self.gone + BLOCK <= behind.min(self.size) {
            if self.gone == 0 {
                self.offer(port)?;
            }
            let bytes = &self.wanted[self.gone..self.gone + BLOCK];
            Self::say(port, &frame(self.gone / BLOCK, bytes))?;
            if port.bytes(YES.len(), PATIENCE)?.as_deref() != Some(&YES[..]) {
                return Err(format!(
                    "The radio did not take what was written at {:04X}",
                    self.gone
                ));
            }
            self.gone += BLOCK;
            if self.gone >= self.size {
                Self::say(port, &END)?;
                self.memory = self.wanted.clone();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_and_its_name() {
        let mut memory = vec![FREE; SIZE];
        let channel = Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: false,
            scan: false,
        };
        assert!(Rows.fits(&channel).is_ok());
        Rows.write(&mut memory, 3, Some(&channel));
        let row = &memory[Rows::row(3)];
        assert_eq!(row[..4], [0x14, 0x56, 0x12, 0x50]);
        assert_eq!(row[4..12], [0xff, 0xff, 0xff, 0xff, 0, 6, 0, 0]);
        assert_eq!(row[WAY], PASSED | ALWAYS | NARROW | 3 << 2 | BELOW);
        assert_eq!(row[KIND..], [KIND_ALWAYS | 2, 8, 0]);
        assert_eq!(&memory[Rows::name(3)], b"DB0XY ");
        assert_eq!(Rows.channel(&memory, 3), Some(channel.clone()));
        let far = Channel {
            send: Some(145_050_000),
            ..channel
        };
        assert!(Rows.fits(&far).is_err());
        Rows.write(&mut memory, 3, None);
        assert!(Rows.is_free(&memory, 3));
    }

    #[test]
    fn a_frame_and_its_sum() {
        let framed = frame(2, &[1; BLOCK]);
        assert_eq!(framed[..5], [0x0c, 3, 0, 0, 2]);
        assert_eq!(framed[BLOCK + 5], 0x0c + 3 + 2 + 32);
    }
}
