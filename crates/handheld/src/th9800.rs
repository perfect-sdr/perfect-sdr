// SPDX-License-Identifier: MPL-2.0

//! The TYT TH-9800 and TH-7800 for cars.
//!
//! They are asked piece by piece and say yes with the letter A. A file begins with the 16 bytes that the radio says
//! about itself, and the memory follows from its address 0x100 on, so that a place in the file is 0xf0 below the
//! address in the radio. A channel has 32 bytes with frequencies and tones as digits, the lowest ones first. Which
//! channels are there, and which ones the scan takes, is in lists of one bit each.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::Radio;
use crate::port::Port;

/// What the radio says about itself, at the beginning of a file.
pub(crate) const IDENT: usize = 16;
/// How far a place in a file is below its address in the radio.
pub(crate) const SHIFT: usize = 0xf0;
pub(crate) const SIZE: usize = 0xff10;
/// What is written. Behind it is what belongs to the one radio, such as its bands and its number.
const WRITTEN: usize = 0xf400 - SHIFT;
const PIECE: usize = 0x80;
/// Where the memory of the radio ends.
const END: usize = 0x10000;
const NUMBERS: Range<usize> = 1..801;
const ROWS: usize = IDENT;
pub(crate) const ROW: usize = 32;
/// One bit for each channel: whether it is there, whether the scan takes it, and whether it comes first there.
pub(crate) const THERE: usize = 0xcb80 + IDENT;
pub(crate) const SCANNED: usize = THERE + 0x80;
pub(crate) const FIRST: usize = SCANNED + 0x80;

const RECEIVE: usize = 0;
const SEND: usize = 4;
const TONE: usize = 8;
const CODE: usize = 10;
/// The power in the highest two bits, whether the name is shown, and in the lowest two whether the scan passes it.
const POWER: usize = 12;
const NAMED: u8 = 4;
const PASSED: u8 = 1;
/// The width in the highest two bits, and whether the squelch waits for a tone.
const WIDTH: usize = 13;
const NARROW: u8 = 2;
const WAITS: u8 = 1;
/// Which tones count in the lowest two bits, and in the highest two which way round the code is in each direction.
const SQUELCH: usize = 15;
const DISTANCE: usize = 16;
const NAME: Range<usize> = 24..30;
/// A row that was never used, as the program of the maker leaves it.
const FRESH: [u8; ROW] = [
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x10, 0x23, 0x00, 0xc0, 0x08, 0x06, 0x00,
    0x00, 0x00, 0x76, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
];
/// From the lowest to the highest. Two of them are in the middle.
pub(crate) const POWERS: [Power; 4] = [Power::Low, Power::Middle, Power::Middle, Power::High];
pub(crate) const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 #*-+";

/// The words of one of them.
pub(crate) struct Tyt {
    /// What opens it, and what asks it what it is.
    pub open: &'static [u8],
    pub who: &'static [u8],
    /// What it says about itself begins with this.
    pub said: &'static [u8; IDENT],
    /// How another radio with the same words begins what it says.
    pub other: &'static [u8],
}

pub(crate) const YES: u8 = b'A';
pub(crate) const READS: u8 = b'R';
pub(crate) const WRITES: u8 = b'W';
pub(crate) const END_READ: &[u8] = b"ENDR";
pub(crate) const END_WRITE: &[u8] = b"ENDW";
/// What it says about itself in the files that are known.
pub(crate) const SAID: &[u8; IDENT] = b"TH9800\xff\xffV14x\xff\xff\xff\xff";

pub(crate) struct Rows;

pub(crate) const TH9800: Facts = Facts {
    maker: "TYT",
    model: "TH-9800",
    numbers: NUMBERS,
    letters: 6,
    bands: &[
        (26_000_000, 33_000_000),
        (47_000_000, 54_000_000),
        (108_000_000, 180_000_000),
        (220_000_000, 260_000_000),
        (350_000_000, 512_000_000),
        (750_000_000, 950_000_000),
    ],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..IDENT, IDENT..SIZE],
    own: &[WRITTEN..SIZE, 0..IDENT],
    settings: &[],
    baud: 38400,
    piece: PIECE,
    block: PIECE,
    layout: &Rows,
    speech: Speech::Tyt(&Tyt {
        open: b"\x02PROGRA",
        who: b"M\x02",
        said: SAID,
        other: b"TM-",
    }),
    has_middle: true,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const TH7800: Facts = Facts {
    model: "TH-7800",
    bands: &[(108_000_000, 180_000_000), (350_000_000, 512_000_000)],
    speech: Speech::Tyt(&Tyt {
        open: b"\x02SPECPR",
        who: b"G\x02",
        said: SAID,
        other: b"TM-",
    }),
    ..TH9800
};

/// The first of the bands that a radio is made for. The TH-7800 has none there.
const FIRST_BAND: Range<usize> = 0xfe40..0xfe50;
/// The name of both in what belongs to the one radio.
pub(crate) const NAMED_AT: Range<usize> = 0xfe18..0xfe1e;

/// Whether this file of one of them is of the one with fewer bands. `None` if it is of neither.
pub(crate) fn is_narrower(file: &[u8]) -> Option<bool> {
    let name = file.get(NAMED_AT)?;
    let is_one = name == b"TH9800" || name == b"TH7800";
    let band = file.get(FIRST_BAND).filter(|_| is_one)?;
    Some(band.iter().all(|d| *d == 0))
}

/// A number in digits, two in a byte, the lowest ones first.
pub(crate) fn digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().rev().try_fold(0, |sum, b| {
        let (high, low) = (u32::from(b >> 4), u32::from(b & 0x0f));
        (high < 10 && low < 10).then_some(sum * 100 + high * 10 + low)
    })
}

pub(crate) fn to_digits(mut number: u32, bytes: &mut [u8]) {
    for byte in bytes {
        *byte = (((number / 10 % 10) << 4) | (number % 10)) as u8;
        number /= 100;
    }
}

impl Rows {
    pub(crate) fn row(number: usize) -> usize {
        ROWS + (number - NUMBERS.start) * ROW
    }

    /// The place of the bit of a channel in one of the lists.
    pub(crate) fn bit(list: usize, number: usize) -> (usize, u8) {
        let place = number - NUMBERS.start;
        (list + place / 8, 1 << (place % 8))
    }

    pub(crate) fn has(memory: &[u8], list: usize, number: usize) -> bool {
        let (at, bit) = Self::bit(list, number);
        memory[at] & bit != 0
    }

    pub(crate) fn set(memory: &mut [u8], list: usize, number: usize, is_set: bool) {
        let (at, bit) = Self::bit(list, number);
        memory[at] = memory[at] & !bit | if is_set { bit } else { 0 };
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = Self::row(number);
        vec![row..row + ROW]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let lists = [THERE, SCANNED, FIRST];
        lists.map(|list| Self::bit(list, number)).to_vec()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if !Self::has(memory, THERE, number) {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let receive = digits(&row[RECEIVE..SEND])?.checked_mul(10)?;
        let send = match digits(&row[SEND..TONE]) {
            Some(0) => None,
            Some(send) => send.checked_mul(10),
            None => Some(receive),
        };
        let tone = digits(&row[TONE..CODE]).map_or(Tone::None, |t| Tone::Ctcss(t as u16));
        let code = digits(&row[CODE..POWER]).map(|c| c as u16);
        let code = |is_turned: bool| code.map_or(Tone::None, |c| Tone::Dcs(c, is_turned));
        let turned = row[SQUELCH] >> 6;
        let (send_tone, receive_tone) = match row[SQUELCH] & 3 {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            3 => (code(turned & 1 != 0), code(turned & 2 != 0)),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter().take_while(|l| (0x20..0x7f).contains(*l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send,
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[POWER] >> 6)],
            wide: row[WIDTH] >> 6 != NARROW,
            scan: Self::has(memory, SCANNED, number),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let place = Self::row(number);
        let Some(channel) = channel else {
            Self::set(memory, THERE, number, false);
            memory[place..place + ROW].copy_from_slice(&FRESH);
            return;
        };
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[place..place + ROW];
        if is_new {
            row.copy_from_slice(&FRESH);
        }
        to_digits(channel.receive / 10, &mut row[RECEIVE..SEND]);
        to_digits(channel.send.unwrap_or(0) / 10, &mut row[SEND..TONE]);
        if let Some(send) = channel.send.filter(|s| *s != channel.receive) {
            let far = send.abs_diff(channel.receive);
            to_digits(far / 10, &mut row[DISTANCE..DISTANCE + 4]);
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_new || tones != (old.send_tone, old.receive_tone) {
            let (squelch, waits) = match tones {
                (Tone::None, _) => (0, 0),
                (Tone::Ctcss(tone), receive) => {
                    to_digits(u32::from(tone), &mut row[TONE..CODE]);
                    match receive {
                        Tone::None => (1, 0),
                        _ => (2, WAITS),
                    }
                }
                (Tone::Dcs(code, is_turned), receive) => {
                    to_digits(u32::from(code), &mut row[CODE..POWER]);
                    let other = matches!(receive, Tone::Dcs(_, true));
                    (3 | u8::from(is_turned) << 6 | u8::from(other) << 7, WAITS)
                }
            };
            row[SQUELCH] = row[SQUELCH] & 0x3c | squelch;
            row[WIDTH] = row[WIDTH] & !WAITS | waits;
        }
        if is_new || channel.power != old.power {
            let power = POWERS.iter().rposition(|p| *p == channel.power);
            row[POWER] = row[POWER] & 0x3f | (power.unwrap_or(3) as u8) << 6;
        }
        if channel.wide != (row[WIDTH] >> 6 != NARROW) {
            let width = if channel.wide { 0 } else { NARROW };
            row[WIDTH] = row[WIDTH] & 0x3f | width << 6;
        }
        if is_new || channel.name != old.name {
            row[NAME].fill(0xff);
            for (to, letter) in row[NAME].iter_mut().zip(channel.name.trim_end().bytes()) {
                let letter = letter.to_ascii_uppercase();
                *to = if ALPHABET.contains(&letter) {
                    letter
                } else {
                    b' '
                };
            }
            let named = if channel.name.trim().is_empty() {
                0
            } else {
                NAMED
            };
            row[POWER] = row[POWER] & !NAMED | named;
        }
        if is_new || channel.scan != old.scan {
            row[POWER] = row[POWER] & !3 | if channel.scan { 0 } else { PASSED };
            Self::set(memory, SCANNED, number, channel.scan);
            Self::set(memory, FIRST, number, false);
        }
        Self::set(memory, THERE, number, true);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        !Self::has(memory, THERE, number)
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let code = |tone: Tone| match tone {
            Tone::Dcs(code, _) => Some(code),
            _ => None,
        };
        let problem = match (channel.send_tone, channel.receive_tone) {
            (Tone::Dcs(..), Tone::None) => "The radio cannot send a code without waiting for it",
            (_, Tone::None) => return Ok(()),
            (Tone::None, _) => "The radio cannot wait for a tone or a code that it does not send",
            (send, receive) if send == receive => return Ok(()),
            // The same code may be the other way round in one direction.
            (send, receive) if code(send).is_some() && code(send) == code(receive) => {
                return Ok(());
            }
            _ => "The radio has one tone or one code for a channel, the same in both directions",
        };
        Err(problem.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

const TRIES: usize = 3;
const PATIENCE: Duration = Duration::from_secs(1);
const REST: Duration = Duration::from_millis(300);
const SILENT: &str = "The radio does not answer. Switch it on and push the plug in until it clicks";

pub(crate) struct Talk {
    how: &'static Tyt,
    /// What it said that it is, when it was opened.
    ident: Vec<u8>,
    /// Whether it is read or written since it was opened.
    does: Option<u8>,
    /// The piece that was read last, and its address in the radio.
    kept: Option<(usize, Vec<u8>)>,
}

impl Talk {
    pub(crate) fn new(how: &'static Tyt) -> Self {
        Self {
            how,
            ident: Vec::new(),
            does: None,
            kept: None,
        }
    }

    /// Whether it said yes.
    fn agrees(port: &mut Port, words: &[u8]) -> Result<bool, String> {
        port.send(words)?;
        Ok(port.byte(PATIENCE)? == Some(YES))
    }

    /// Ends what was begun, in the way that fits it.
    fn close(&mut self, port: &mut Port) -> Result<(), String> {
        match self.does.take() {
            Some(WRITES) => {
                port.send(END_WRITE)?;
                // Three bytes that nobody could explain yet.
                port.bytes(3, PATIENCE)?;
            }
            Some(_) => port.send(END_READ)?,
            None => {}
        }
        Ok(())
    }

    fn open(&mut self, port: &mut Port) -> Result<Option<Vec<u8>>, String> {
        for attempt in 0..TRIES {
            if attempt > 0 {
                port.rest(REST);
            }
            port.clear()?;
            if !Self::agrees(port, self.how.open)? {
                continue;
            }
            port.send(self.how.who)?;
            let Some(mut ident) = port.bytes(IDENT - 1, PATIENCE)? else {
                continue;
            };
            // Some leave out the last byte, which is always the same.
            ident.push(port.byte(REST)?.unwrap_or(0));
            if Self::agrees(port, &[YES])? {
                return Ok(Some(ident));
            }
        }
        Ok(None)
    }

    /// The piece at this address of the radio, which is kept until another one is asked for.
    fn block(&mut self, port: &mut Port, at: usize) -> Result<&[u8], String> {
        if self.kept.as_ref().is_none_or(|(kept, _)| *kept != at) {
            let [high, low] = (at as u16).to_be_bytes();
            let ask = [READS, high, low, PIECE as u8];
            port.send(&ask)?;
            let silent = || format!("The radio went silent at {at:04X}");
            let answer = port.bytes(4 + PIECE, PATIENCE)?.ok_or_else(silent)?;
            if answer[1..4] != ask[1..] || !Self::agrees(port, &[YES])? {
                return Err(silent());
            }
            self.kept = Some((at, answer[4..].to_vec()));
        }
        Ok(self.kept.as_ref().map_or(&[], |(_, block)| block))
    }

    /// Opens it once more if it does something else than before.
    fn turn_to(&mut self, port: &mut Port, does: u8) -> Result<(), String> {
        if self.does != Some(does) {
            self.greet(port)?;
            self.does = Some(does);
        }
        Ok(())
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.close(port)?;
        self.kept = None;
        self.ident = self.open(port)?.ok_or(SILENT)?;
        if self.ident.starts_with(self.how.other) {
            self.close(port)?;
            return Err(
                "Another kind of radio is on the cable. Choose its model in the list".into(),
            );
        }
        // Opened without anything asked for: it ends like a reading.
        self.does = Some(READS);
        Ok(self.ident.clone())
    }

    /// Any part of a file. The radio is asked for whole pieces at the places where its own program asks.
    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        self.turn_to(port, READS)?;
        let mut bytes = Vec::with_capacity(count);
        for place in address..address + count {
            let at = place + SHIFT;
            let byte = match place {
                _ if place < IDENT => self.ident[place],
                _ if at >= END => 0,
                _ => self.block(port, at / PIECE * PIECE)?[at % PIECE],
            };
            bytes.push(byte);
        }
        Ok(bytes)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        self.turn_to(port, WRITES)?;
        self.kept = None;
        let [high, low] = ((address + SHIFT) as u16).to_be_bytes();
        let words = [&[WRITES, high, low, row.len() as u8], row].concat();
        match Self::agrees(port, &words)? {
            true => Ok(()),
            false => Err(format!(
                "The radio did not take what was written at {address:04X}"
            )),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        self.close(port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_lists() {
        let mut memory = vec![0xff; SIZE];
        memory[THERE..FIRST + 0x80].fill(0);
        let mut channel = Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: false,
            scan: true,
            ..Default::default()
        };
        Rows.write(&mut memory, 10, Some(&channel));
        let row = &memory[Rows::row(10)..][..ROW];
        assert_eq!(row[..8], [0x50, 0x12, 0x56, 0x14, 0x50, 0x12, 0x50, 0x14]);
        assert_eq!(row[8..16], [0x85, 0x08, 0x23, 0, 0x84, 0x88, 6, 1]);
        assert_eq!(row[DISTANCE..DISTANCE + 4], [0, 0, 6, 0]);
        assert_eq!(&row[NAME], b"DB0XY\xff");
        assert_eq!((memory[THERE + 1], memory[SCANNED + 1]), (2, 2));
        assert_eq!(Rows.channel(&memory, 10).as_ref(), Some(&channel));
        // A code that is the other way round when it is sent.
        channel.send_tone = Tone::Dcs(205, true);
        channel.receive_tone = Tone::Dcs(205, false);
        channel.send = None;
        channel.scan = false;
        channel.wide = true;
        assert!(Rows.fits(&channel).is_ok());
        Rows.write(&mut memory, 10, Some(&channel));
        let row = &memory[Rows::row(10)..][..ROW];
        assert_eq!(row[SEND..TONE], [0; 4]);
        assert_eq!(row[CODE..POWER], [5, 2]);
        assert_eq!((row[SQUELCH], row[WIDTH]), (0x43, 0x09));
        assert_eq!(row[POWER], 0x80 | NAMED | PASSED);
        assert_eq!(memory[SCANNED + 1], 0);
        assert_eq!(Rows.channel(&memory, 10).as_ref(), Some(&channel));
        channel.receive_tone = Tone::Dcs(23, false);
        assert!(Rows.fits(&channel).is_err());
        Rows.write(&mut memory, 10, None);
        assert!(Rows.is_free(&memory, 10));
        assert_eq!(memory[Rows::row(10)..][..ROW], FRESH);
    }
}
