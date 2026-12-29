// SPDX-License-Identifier: MPL-2.0

//! Quansheng TK11, a handheld from long wave to 1160 MHz with 999 channels.
//!
//! It talks in the mixed messages of the UV-K5, with other numbers, longer pieces and addresses of four bytes. A
//! channel has 64 bytes, and one byte elsewhere says in which part of the spectrum it is.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::uvk5;

const SIZE: usize = 0x23000;
pub(crate) const PIECE: usize = 0x200;
const COUNT: usize = 999;
const ROW: usize = 64;
/// One byte for each channel: the part of the spectrum, or that there is none.
const PARTS: usize = 0x11000;
const NO_PART: u8 = 0xff;
const OFFSET: usize = 4;
const RECEIVE_KIND: usize = 10;
const SEND_KIND: usize = 11;
const WAY: usize = 12;
const ABOVE: u8 = 1;
const BELOW: u8 = 2;
/// The low half says whether it is narrow.
const WIDTH: usize = 13;
const POWER: usize = 16;
const POWERS: [Power; 3] = [Power::Low, Power::Middle, Power::High];
/// 0 is FM. The others stay as they are.
const MODE: usize = 21;
const LIST: usize = 22;
const NO_LIST: u8 = 0xff;
const SQUELCH: usize = 23;
const NAME: Range<usize> = 24..40;
const RECEIVE_TONE: usize = 40;
const SEND_TONE: usize = 44;
/// A tone that only this radio has.
const LOWEST: u16 = 630;
/// Where the parts of the spectrum end, in Hz.
const ENDS: [u32; 13] = [
    1_800_000,
    18_000_000,
    32_000_000,
    76_000_000,
    136_000_000,
    174_000_000,
    350_000_000,
    400_000_000,
    470_000_000,
    580_000_000,
    760_000_000,
    1_000_000_000,
    1_160_000_000,
];

pub(crate) const HELLO: u16 = 0x01f4;
pub(crate) const READ: u16 = 0x01fb;
pub(crate) const WRITE: u16 = 0x01fd;
pub(crate) const RESTART: u16 = 0x05dd;
/// What it calls the beginning of its memory.
pub(crate) const BASE: u32 = 0x0008_0000;
/// Any number, all messages must have the same.
pub(crate) const TIME: u32 = 5;
/// An answer has the address and the count again before what was asked for.
pub(crate) const BEFORE: usize = 8;
const PATIENCE: Duration = Duration::from_millis(2000);
const TRIES: usize = 4;

pub(crate) const TK11: Facts = Facts {
    maker: "Quansheng",
    model: "TK11",
    numbers: 1..COUNT + 1,
    letters: NAME.end - NAME.start,
    bands: &[(150_000, 76_000_000), (108_000_000, 1_160_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 38400,
    piece: PIECE,
    block: PIECE,
    layout: &Rows,
    speech: Speech::Wide,
    has_middle: true,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

fn part(hertz: u32) -> u8 {
    let found = ENDS.iter().position(|end| hertz <= *end);
    found.unwrap_or(ENDS.len()) as u8
}

fn tone(kind: u8, bytes: &[u8]) -> Tone {
    let value = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let Ok(value) = u16::try_from(value) else {
        return Tone::None;
    };
    match kind {
        1 if TONES.contains(&value) => Tone::Ctcss(value),
        1 => Tone::Ctcss(LOWEST),
        // A code is the number that its three digits make in eights.
        2 | 3 => {
            let code = (value >> 6) * 100 + (value >> 3 & 7) * 10 + (value & 7);
            Tone::Dcs(code, kind == 3)
        }
        _ => Tone::None,
    }
}

fn to_tone(tone: Tone) -> (u8, u32) {
    match tone {
        Tone::None => (0, 0),
        Tone::Ctcss(tone) => (1, u32::from(tone)),
        Tone::Dcs(code, is_turned) => {
            let number = code / 100 * 64 + code / 10 % 10 * 8 + code % 10;
            (2 + u8::from(is_turned), u32::from(number))
        }
    }
}

struct Rows;

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let place = number - 1;
        vec![
            place * ROW..(place + 1) * ROW,
            PARTS + place..PARTS + place + 1,
        ]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[(number - 1) * ROW..][..ROW];
        let count =
            |at: usize| u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
        let receive = count(0).checked_mul(10)?;
        let offset = count(OFFSET).checked_mul(10)?;
        let send = match row[WAY] {
            ABOVE => receive.checked_add(offset)?,
            BELOW => receive.checked_sub(offset)?,
            _ => receive,
        };
        let name = match row[NAME.start] {
            0xff => "",
            _ => std::str::from_utf8(&row[NAME]).unwrap_or_default(),
        };
        Some(Channel {
            name: name.trim_end_matches([' ', '\0']).into(),
            receive,
            send: Some(send),
            receive_tone: tone(row[RECEIVE_KIND], &row[RECEIVE_TONE..]),
            send_tone: tone(row[SEND_KIND], &row[SEND_TONE..]),
            power: *POWERS.get(usize::from(row[POWER])).unwrap_or(&Power::High),
            wide: row[MODE] != 0 || row[WIDTH] & 0x0f != 1,
            scan: true,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let was_free = self.is_free(memory, number);
        let place = number - 1;
        let Some(channel) = channel else {
            memory[place * ROW..][..ROW].fill(0);
            memory[PARTS + place] = NO_PART;
            return;
        };
        memory[PARTS + place] = part(channel.receive);
        let row = &mut memory[place * ROW..][..ROW];
        if was_free {
            row.fill(0);
            row[LIST] = NO_LIST;
            row[SQUELCH] = 4;
        }
        let send = channel.send.unwrap_or(channel.receive);
        row[..OFFSET].copy_from_slice(&(channel.receive / 10).to_le_bytes());
        let offset = send.abs_diff(channel.receive) / 10;
        row[OFFSET..OFFSET + 4].copy_from_slice(&offset.to_le_bytes());
        row[WAY] = match () {
            () if send > channel.receive => ABOVE,
            () if send < channel.receive => BELOW,
            () => 0,
        };
        // Narrow is only there for FM. AM and the others stay what they are.
        if !channel.wide {
            row[MODE] = 0;
        }
        row[WIDTH] = row[WIDTH] & 0xf0 | u8::from(!channel.wide);
        row[POWER] = POWERS.iter().position(|p| *p == channel.power).unwrap_or(0) as u8;
        let letters = channel.name.bytes().chain(std::iter::repeat(0));
        for (to, from) in row[NAME].iter_mut().zip(letters) {
            *to = from;
        }
        let (kind, number) = to_tone(channel.receive_tone);
        row[RECEIVE_KIND] = kind;
        row[RECEIVE_TONE..RECEIVE_TONE + 4].copy_from_slice(&number.to_le_bytes());
        let (kind, number) = to_tone(channel.send_tone);
        row[SEND_KIND] = kind;
        row[SEND_TONE..SEND_TONE + 4].copy_from_slice(&number.to_le_bytes());
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let place = number - 1;
        memory[place * ROW..][..OFFSET] == [0; 4] || memory[PARTS + place] == NO_PART
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => tone == LOWEST || TONES.contains(&tone),
            _ => true,
        }
    }

    fn can_skip(&self) -> bool {
        false
    }
}

/// A message with its number, the count it claims and what follows.
pub(crate) fn asks(number: u16, address: usize, count: usize, more: &[u8]) -> Vec<u8> {
    let place = BASE + address as u32;
    let head = [
        &place.to_le_bytes()[..],
        &(count as u16).to_le_bytes(),
        &[0, 0],
        &TIME.to_le_bytes(),
    ]
    .concat();
    uvk5::wrap_as(number, head.len() as u16, &[&head[..], more].concat())
}

pub(crate) struct Talk;

impl Talk {
    /// Sends a message and waits for the one with the next number. Returns what is in it behind its number and count.
    fn ask(port: &mut Port, message: &[u8], answer: u16) -> Result<Option<Vec<u8>>, String> {
        port.send(message)?;
        let mut before = 0;
        for _ in 0..0x400 {
            let Some(byte) = port.byte(PATIENCE)? else {
                return Ok(None);
            };
            if [before, byte] != uvk5::HEAD {
                before = byte;
                continue;
            }
            before = 0;
            let Some(size) = port.bytes(2, PATIENCE)? else {
                return Ok(None);
            };
            let size = usize::from(u16::from_le_bytes([size[0], size[1]]));
            if size > PIECE + 0x20 {
                continue;
            }
            let Some(mut inner) = port.bytes(size + 4, PATIENCE)? else {
                return Ok(None);
            };
            if inner.split_off(size + 2) != uvk5::TAIL {
                continue;
            }
            inner.truncate(size);
            uvk5::mix(&mut inner);
            if inner.len() >= 4 && inner[..2] == answer.to_le_bytes() {
                return Ok(Some(inner.split_off(4)));
            }
        }
        Ok(None)
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        for _ in 0..TRIES {
            port.clear()?;
            let hello = uvk5::wrap(HELLO, &TIME.to_le_bytes());
            let Some(answer) = Self::ask(port, &hello, HELLO + 1)? else {
                continue;
            };
            let version = answer
                .iter()
                .take(16)
                .take_while(|b| (32..127).contains(*b));
            return Ok(version.copied().collect());
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let answer = Self::ask(port, &asks(READ, address, count, &[]), READ + 1)?
            .ok_or_else(|| format!("The radio went silent at {address:05X}"))?;
        match answer.get(BEFORE..BEFORE + count) {
            Some(piece) => Ok(piece.to_vec()),
            None => Err(format!(
                "The radio answered something else at {address:05X}"
            )),
        }
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let answer = Self::ask(port, &asks(WRITE, address, row.len(), row), WRITE + 1)?;
        match answer {
            Some(_) => Ok(()),
            None => Err(format!("The radio went silent at {address:05X}")),
        }
    }

    fn end(&mut self, port: &mut Port, is_changed: bool) -> Result<(), String> {
        match is_changed {
            true => port.send(&uvk5::wrap(RESTART, &[])),
            false => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_of_64_bytes_and_its_part() {
        let mut memory = vec![0; SIZE];
        memory[PARTS..PARTS + 1011].fill(NO_PART);
        let mut channel = Channel {
            name: "Db0xy".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            receive_tone: Tone::None,
            send_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: true,
            scan: true,
        };
        assert!(Rows.is_free(&memory, 2));
        Rows.write(&mut memory, 2, Some(&channel));
        let row = &memory[ROW..2 * ROW];
        assert_eq!(row[..4], 14_561_250u32.to_le_bytes());
        assert_eq!(row[4..8], 60_000u32.to_le_bytes());
        assert_eq!(
            row[8..24],
            [0, 0, 0, 1, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0xff, 4]
        );
        assert_eq!(row[NAME], *b"Db0xy\0\0\0\0\0\0\0\0\0\0\0");
        assert_eq!(row[40..48], [0, 0, 0, 0, 0x75, 3, 0, 0]);
        assert_eq!(memory[PARTS + 1], 5);
        assert_eq!(Rows.channel(&memory, 2), Some(channel.clone()));
        channel.receive_tone = Tone::Dcs(32, false);
        channel.send_tone = Tone::Dcs(754, true);
        channel.receive = 433_500_000;
        channel.send = None;
        channel.wide = false;
        Rows.write(&mut memory, 2, Some(&channel));
        let row = &memory[ROW..2 * ROW];
        assert_eq!(row[10..14], [2, 3, 0, 1]);
        assert_eq!(row[40..48], [26, 0, 0, 0, 0xec, 1, 0, 0]);
        assert_eq!(memory[PARTS + 1], 8);
        channel.send = Some(channel.receive);
        assert_eq!(Rows.channel(&memory, 2), Some(channel));
        Rows.write(&mut memory, 2, None);
        assert!(Rows.is_free(&memory, 2));
        assert_eq!(memory[PARTS + 1], NO_PART);
        assert_eq!(
            [
                part(150_000),
                part(1_800_000),
                part(7_100_000),
                part(120_000_000)
            ],
            [0, 0, 1, 4]
        );
        assert_eq!([part(50_000_000), part(1_100_000_000)], [3, 12]);
    }
}
