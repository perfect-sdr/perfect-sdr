// SPDX-License-Identifier: MPL-2.0

//! The TYT TH-UV88 and its many names. Everything they say stands in a frame: `FE FE`, who hears it and who says it, a
//! letter for what it is about, and `FD` at the end.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{CODES, Channel, Power, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::program::sum;
use crate::settings::{GRADES, SWITCH, Setting, bits};

const NUMBERS: Range<usize> = 1..201;
const ROW: usize = 21;
/// The first letters of a name stand in the row, the others here.
const REST_OF_NAMES: usize = 0x1960;
const IN_ROW: usize = 6;
const LETTERS: usize = 16;
/// One bit for each channel: whether it is in use, and whether the radio stops there when it scans.
const USED: usize = 0x1180;
const SCANNED: usize = 0x11a0;

const POWERS: [Power; 3] = [Power::High, Power::Middle, Power::Low];

pub(crate) const UV88: Facts = Facts {
    maker: "TYT",
    model: "TH-UV88",
    numbers: NUMBERS,
    letters: LETTERS,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 480_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x22a0,
    read: &[0x0000..0x22a0],
    // The country is there, which says where it may send.
    own: &[0x1680..0x1940],
    settings: SETTINGS,
    baud: 57600,
    piece: 0x20,
    block: 0x20,
    layout: &Rows,
    speech: Speech::Uv88(b"UV88"),
    has_middle: true,
    has_small_letters: true,
    also: &["RT85"],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const UV98: Facts = Facts {
    model: "TH-UV98",
    speech: Speech::Uv88(b"UV98"),
    also: &[],
    ..UV88
};

pub(crate) const RA89: Facts = Facts {
    maker: "Retevis",
    model: "RA89",
    speech: Speech::Uv88(b"UV99"),
    also: &[],
    ..UV88
};

pub(crate) const P2: Facts = Facts {
    model: "P2",
    speech: Speech::Uv88(b"UV29"),
    also: &["P62"],
    ..RA89
};

pub(crate) const QRZ1: Facts = Facts {
    maker: "Explorer",
    model: "QRZ-1",
    speech: Speech::Uv88(b"UV78"),
    also: &[],
    ..UV88
};

const SETTINGS: &[Setting] = &[
    bits("Radio squelch", 0x116c, (0, 4), GRADES),
    bits(
        "Battery saver",
        0x1176,
        (2, 2),
        &["Off", "1:1", "1:2", "1:4"],
    ),
    bits("Sends when you speak", 0x1175, (7, 1), SWITCH),
    bits("Dual watch", 0x1174, (4, 1), SWITCH),
    bits("Key beep", 0x116d, (7, 1), SWITCH),
];

struct Rows;

impl Rows {
    fn row(number: usize) -> usize {
        (number - NUMBERS.start) * ROW
    }

    fn rest(number: usize) -> Range<usize> {
        let count = LETTERS - IN_ROW;
        let start = REST_OF_NAMES + (number - NUMBERS.start) * count;
        start..start + count
    }

    fn bit(start: usize, number: usize) -> (usize, u8) {
        let place = number - NUMBERS.start;
        (start + place / 8, 1 << (place % 8))
    }

    fn is(memory: &[u8], start: usize, number: usize) -> bool {
        let (at, bit) = Self::bit(start, number);
        memory[at] & bit != 0
    }

    fn set(memory: &mut [u8], start: usize, number: usize, value: bool) {
        let (at, bit) = Self::bit(start, number);
        memory[at] = memory[at] & !bit | if value { bit } else { 0 };
    }
}

fn frequency(bytes: &[u8]) -> Option<u32> {
    let number = u32::from_le_bytes(bytes.try_into().ok()?);
    number.checked_mul(10).filter(|n| *n > 0)
}

/// The lower twelve bits are a tone in tenths of a Hz, or a DCS code as a number of eight digits.
fn tone(word: u16, is_turned: bool) -> Tone {
    match word & 0xfff {
        number @ 1..=511 => {
            let digits = [6, 3, 0].map(|bit| number >> bit & 7);
            let code = digits.into_iter().fold(0, |n, d| n * 10 + d);
            match CODES.contains(&code) {
                true => Tone::Dcs(code, is_turned),
                false => Tone::None,
            }
        }
        number @ 600..=2600 => Tone::Ctcss(number),
        _ => Tone::None,
    }
}

fn tone_word(tone: Tone) -> u16 {
    match tone {
        Tone::None => 0xfff,
        Tone::Ctcss(tone) => tone,
        Tone::Dcs(code, _) => {
            let digits = [code / 100, code / 10 % 10, code % 10];
            digits.into_iter().fold(0, |n, d| n << 3 | d)
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = Self::row(number);
        vec![row..row + ROW, Self::rest(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![Self::bit(USED, number), Self::bit(SCANNED, number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if !Self::is(memory, USED, number) {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let word = |at: usize| u16::from_le_bytes([row[at], row[at + 1]]);
        let (receive_tone, send_tone) = (word(8), word(10));
        let letters = [&row[15..], &memory[Self::rest(number)]].concat();
        let letters = letters.iter().take_while(|b| (32..127).contains(*b));
        let name: String = letters.map(|b| char::from(*b)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive: frequency(&row[..4])?,
            send: frequency(&row[4..8]),
            receive_tone: tone(receive_tone, send_tone & 0x8000 != 0),
            send_tone: tone(send_tone, send_tone & 0x4000 != 0),
            power: *POWERS
                .get(usize::from(row[12] >> 6))
                .unwrap_or(&Power::High),
            // 0 and 1 are both wide.
            wide: row[12] >> 4 & 3 < 2,
            scan: Self::is(memory, SCANNED, number),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        Self::set(memory, USED, number, channel.is_some());
        let place = Self::row(number);
        let Some(channel) = channel else {
            memory[place..place + ROW].fill(0xff);
            memory[Self::rest(number)].fill(0xff);
            return;
        };
        Self::set(memory, SCANNED, number, channel.scan);
        let row = &mut memory[place..][..ROW];
        if old.is_none() {
            row.fill(0);
        }
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        row[..4].copy_from_slice(&(channel.receive / 10).to_le_bytes());
        let send = channel.send.map_or(u32::MAX, |s| s / 10);
        row[4..8].copy_from_slice(&send.to_le_bytes());
        // Who hears it and who sends it have their signs beside each other.
        for (at, new, old, sign) in [
            (8, channel.receive_tone, old.receive_tone, 0x80),
            (10, channel.send_tone, old.send_tone, 0x40),
        ] {
            if is_new || new != old {
                let [low, high] = tone_word(new).to_le_bytes();
                row[at] = low;
                row[at + 1] = row[at + 1] & 0xf0 | high;
                let is_turned = matches!(new, Tone::Dcs(_, true));
                row[11] = row[11] & !sign | if is_turned { sign } else { 0 };
            }
        }
        if is_new || channel.power != old.power {
            let power = POWERS.iter().position(|p| *p == channel.power);
            row[12] = row[12] & 0x3f | (power.unwrap_or(0) as u8) << 6;
        }
        if is_new || channel.wide != old.wide {
            row[12] = row[12] & 0xcf | if channel.wide { 0x10 } else { 0x20 };
        }
        if is_new || channel.name != old.name {
            let name = format!("{:LETTERS$}", channel.name);
            let (first, rest) = name.as_bytes().split_at(IN_ROW);
            row[15..].copy_from_slice(first);
            // Whether the radio shows the name.
            row[13] = row[13] & !4 | if channel.name.is_empty() { 0 } else { 4 };
            let place = Self::rest(number);
            let count = place.len();
            memory[place].copy_from_slice(&rest[..count]);
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        !Self::is(memory, USED, number)
    }
}

/// How each frame of the program and of the radio begins.
pub(crate) const ASKS: &[u8; 4] = b"\xfe\xfe\xee\xef";
pub(crate) const SAYS: &[u8; 4] = b"\xfe\xfe\xef\xee";
pub(crate) const END: u8 = 0xfd;
/// What a frame is about.
pub(crate) const WHO: u8 = 0xe0;
pub(crate) const NAME: u8 = 0xe1;
pub(crate) const READS: u8 = 0xe2;
pub(crate) const WRITES: u8 = 0xe3;
pub(crate) const PIECE: u8 = 0xe4;
pub(crate) const STOPS: u8 = 0xe5;
pub(crate) const AGREES: u8 = 0xe6;
pub(crate) const GIVE: u8 = 0xeb;
/// The bytes with which it says what it is.
pub(crate) const IDENT: usize = 36;

const TRIES: usize = 5;
const PATIENCE: Duration = Duration::from_millis(2000);
const REST: Duration = Duration::from_millis(500);

/// All bytes and this one make 0.
pub(crate) fn check(bytes: &[u8]) -> u8 {
    sum(bytes).wrapping_neg()
}

/// The address and the length of a piece.
pub(crate) fn head(address: usize, count: usize) -> [u8; 6] {
    let [a, b, c, d] = (address as u32).to_be_bytes();
    let [e, f] = (count as u16).to_be_bytes();
    [a, b, c, d, e, f]
}

pub(crate) struct Talk {
    family: Family,
    word: &'static [u8; 4],
    /// Whether it was told to read or to write.
    does: Option<u8>,
}

impl Talk {
    pub(crate) fn new(family: Family, word: &'static [u8; 4]) -> Self {
        Self {
            family,
            word,
            does: None,
        }
    }

    fn say(port: &mut Port, about: u8, bytes: &[u8]) -> Result<(), String> {
        port.send(&[&ASKS[..], &[about], bytes, &[END]].concat())
    }

    fn agrees(port: &mut Port) -> Result<Option<bool>, String> {
        let answer = port.bytes(7, PATIENCE)?;
        Ok(answer.map(|a| a[..4] == SAYS[..] && a[4..] == [AGREES, 0, END]))
    }

    /// Makes it read or write. It has to be greeted again in between.
    fn turn(&mut self, port: &mut Port, to: u8) -> Result<(), String> {
        if self.does == Some(to) {
            return Ok(());
        }
        if self.does.is_some() {
            self.greet(port)?;
        }
        Self::say(port, to, self.word)?;
        match Self::agrees(port)? {
            Some(true) => {}
            Some(false) => return Err("The radio does not let its memory be read".into()),
            None => return Err(SILENT.into()),
        }
        self.does = Some(to);
        Ok(())
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        if self.does.take().is_some() {
            Self::say(port, STOPS, self.word)?;
            port.rest(REST);
        }
        for _ in 0..TRIES {
            port.clear()?;
            Self::say(port, WHO, self.word)?;
            if let Some(name) = port.bytes(IDENT, PATIENCE)? {
                let is_frame = name.starts_with(SAYS) && name[4] == NAME && name.ends_with(&[END]);
                if !is_frame {
                    port.rest(REST);
                    continue;
                }
                return match name[5..].starts_with(self.word) {
                    true => Ok(name),
                    false => Err(format!(
                        "The radio on the cable is not a {}. Choose what it is in its details",
                        self.family.model()
                    )),
                };
            }
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        self.turn(port, READS)?;
        let place = head(address, count);
        Self::say(port, GIVE, &place)?;
        let answer = port
            .bytes(count + 13, PATIENCE)?
            .ok_or_else(|| format!("The radio went silent at {address:04X}"))?;
        let is_right = answer.starts_with(SAYS)
            && answer[4] == PIECE
            && answer[5..11] == place
            && answer.ends_with(&[END]);
        if !is_right {
            return Err(format!(
                "The radio answered something else at {address:04X}"
            ));
        }
        Ok(answer[11..11 + count].to_vec())
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        self.turn(port, WRITES)?;
        let mut bytes = [&head(address, row.len())[..], row].concat();
        bytes.push(check(&bytes));
        Self::say(port, PIECE, &bytes)?;
        match Self::agrees(port)? {
            Some(true) => Ok(()),
            Some(false) => Err(format!(
                "The radio refused what was written at {address:04X}"
            )),
            None => Err(format!("The radio went silent at {address:04X}")),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        self.does = None;
        Self::say(port, STOPS, self.word)
    }
}
