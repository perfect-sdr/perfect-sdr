// SPDX-License-Identifier: MPL-2.0

//! The TYT TH-UV88 and its many names. Everything they say stands in a frame: `FE FE`, who hears it and who says it, a
//! letter for what it is about, and `FD` at the end.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::channel::{CODES, Channel, Power, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::program::sum;
use crate::settings::{GRADES, SWITCH, Setting, bits};

const NUMBERS: Range<usize> = 1..201;
const ROW: usize = 21;
/// The first letters of a name stand in the row, the others elsewhere.
const IN_ROW: usize = 6;
const LETTERS: usize = 16;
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
    layout: &OLD,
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

/// It talks like the others, but with every byte moved.
pub(crate) const RA89R: Facts = Facts {
    maker: "Retevis",
    model: "RA89R",
    bands: &[
        (108_000_000, 136_000_000),
        (136_000_000, 174_000_000),
        (400_000_000, 480_000_000),
    ],
    size: 0x2f00,
    read: &[0x0000..0x2f00],
    own: &[0x2600..0x2f00],
    settings: &[],
    piece: 0x200,
    block: 0x200,
    layout: &LATER,
    speech: Speech::Uv88(CODED),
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

/// Where the rest of the names is, the marks of the channels in use and of those that are scanned, and whether it
/// has the air band.
struct Rows {
    names: usize,
    used: usize,
    scanned: usize,
    has_air: bool,
}

const OLD: Rows = Rows {
    names: 0x1960,
    used: 0x1180,
    scanned: 0x11a0,
    has_air: false,
};

const LATER: Rows = Rows {
    names: 0x1140,
    used: 0x1f00,
    scanned: 0x1f20,
    has_air: true,
};

const AIR: Range<u32> = 108_000_000..136_000_000;

impl Rows {
    fn row(number: usize) -> usize {
        (number - NUMBERS.start) * ROW
    }

    fn rest(&self, number: usize) -> Range<usize> {
        let count = LETTERS - IN_ROW;
        let start = self.names + (number - NUMBERS.start) * count;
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
        vec![row..row + ROW, self.rest(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![
            Self::bit(self.used, number),
            Self::bit(self.scanned, number),
        ]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if !Self::is(memory, self.used, number) {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let word = |at: usize| u16::from_le_bytes([row[at], row[at + 1]]);
        let (receive_tone, send_tone) = (word(8), word(10));
        let letters = [&row[15..], &memory[self.rest(number)]].concat();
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
            scan: Self::is(memory, self.scanned, number),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        Self::set(memory, self.used, number, channel.is_some());
        let place = Self::row(number);
        let Some(channel) = channel else {
            memory[place..place + ROW].fill(0xff);
            memory[self.rest(number)].fill(0xff);
            return;
        };
        Self::set(memory, self.scanned, number, channel.scan);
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
        // What is heard there is not FM.
        if self.has_air && AIR.contains(&channel.receive) {
            row[12] = row[12] & 0xcf | 0x20;
        }
        if is_new || channel.name != old.name {
            let name = format!("{:LETTERS$}", channel.name);
            let (first, rest) = name.as_bytes().split_at(IN_ROW);
            row[15..].copy_from_slice(first);
            // Whether the radio shows the name.
            row[13] = row[13] & !4 | if channel.name.is_empty() { 0 } else { 4 };
            let place = self.rest(number);
            let count = place.len();
            memory[place].copy_from_slice(&rest[..count]);
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        !Self::is(memory, self.used, number)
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

/// The one that moves every byte.
pub(crate) const CODED: &[u8; 4] = b"RA89";
/// What follows its name, and what it is told before it reads or writes.
const AFTER: u8 = 4;
const BEGINS: [u8; 9] = [0, 0, 0, 0, 0, 0, 0x2f, 0x80, 0xaf];
const ESCAPE: u8 = 0xff;
const LONGEST: usize = 0x500;

/// Bytes as that one sends them: moved by half, and the highest ones in two bytes, since they would end the frame.
pub(crate) fn coded(bytes: &[u8]) -> Vec<u8> {
    let moved = bytes.iter().map(|b| b.wrapping_add(0x80));
    moved
        .flat_map(|b| match b {
            0xfa.. => vec![ESCAPE, b & 0x0f],
            b => vec![b],
        })
        .collect()
}

pub(crate) fn plain(bytes: &[u8]) -> Vec<u8> {
    let mut plain = Vec::new();
    let mut bytes = bytes.iter();
    while let Some(byte) = bytes.next() {
        let byte = match *byte {
            ESCAPE => 0xf0 | bytes.next().copied().unwrap_or(0x0f),
            byte => byte,
        };
        plain.push(byte.wrapping_add(0x80));
    }
    plain
}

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
    is_coded: bool,
}

impl Talk {
    pub(crate) fn new(family: Family, word: &'static [u8; 4]) -> Self {
        Self {
            family,
            word,
            does: None,
            is_coded: word == CODED,
        }
    }

    fn say(&self, port: &mut Port, about: u8, bytes: &[u8]) -> Result<(), String> {
        let coded = coded(bytes);
        let bytes = if self.is_coded { &coded[..] } else { bytes };
        port.send(&[&ASKS[..], &[about], bytes, &[END]].concat())
    }

    /// Its name as it is told who is asked, to begin and to stop.
    fn name(&self) -> Vec<u8> {
        let after: &[u8] = if self.is_coded { &[AFTER] } else { &[] };
        [&self.word[..], after].concat()
    }

    /// A frame of the one that moves every byte: what it is about and what is in it. Such frames have no fixed
    /// length.
    fn hear(port: &mut Port) -> Result<Option<(u8, Vec<u8>)>, String> {
        let end = Instant::now() + PATIENCE;
        let mut frame = Vec::new();
        while frame.last() != Some(&END) && frame.len() < LONGEST {
            let left = end.saturating_duration_since(Instant::now());
            match port.byte(left)? {
                Some(byte) => frame.push(byte),
                None => return Ok(None),
            }
        }
        let is_frame = frame.len() >= 6 && frame.starts_with(SAYS) && frame.ends_with(&[END]);
        Ok(Some(match is_frame {
            true => (frame[4], plain(&frame[5..frame.len() - 1])),
            false => (0, Vec::new()),
        }))
    }

    fn agrees(&self, port: &mut Port) -> Result<Option<bool>, String> {
        if self.is_coded {
            let answer = Self::hear(port)?;
            return Ok(answer.map(|(about, said)| about == AGREES && said == [0, 0]));
        }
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
        let begins = if self.is_coded {
            BEGINS.to_vec()
        } else {
            self.word.to_vec()
        };
        self.say(port, to, &begins)?;
        match self.agrees(port)? {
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
            self.say(port, STOPS, &self.name())?;
            port.rest(REST);
        }
        for _ in 0..TRIES {
            port.clear()?;
            self.say(port, WHO, &self.name())?;
            if self.is_coded {
                match Self::hear(port)? {
                    Some((NAME, name)) if name.starts_with(self.word) => {
                        // As it came over the cable, like the others.
                        return Ok([&SAYS[..], &[NAME], &coded(&name), &[END]].concat());
                    }
                    Some((NAME, _)) => {
                        return Err(format!(
                            "The radio on the cable is not a {}. Choose what it is in its details",
                            self.family.model()
                        ));
                    }
                    Some(_) => port.rest(REST),
                    None => {}
                }
                continue;
            }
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
        // The last piece may be a short one.
        let count = count.min(self.family.facts().size.saturating_sub(address));
        let place = head(address, count);
        if self.is_coded {
            let asked = [&place[..], &[((address + count) >> 8) as u8]].concat();
            self.say(port, GIVE, &asked)?;
            let wrong = || format!("The radio answered something else at {address:04X}");
            let (about, said) = Self::hear(port)?
                .ok_or_else(|| format!("The radio went silent at {address:04X}"))?;
            let is_right = about == PIECE && said.len() > 6 + count && said[..6] == place;
            return match is_right {
                true => Ok(said[6..6 + count].to_vec()),
                false => Err(wrong()),
            };
        }
        self.say(port, GIVE, &place)?;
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
        self.say(port, PIECE, &bytes)?;
        match self.agrees(port)? {
            Some(true) => Ok(()),
            Some(false) => Err(format!(
                "The radio refused what was written at {address:04X}"
            )),
            None => Err(format!("The radio went silent at {address:04X}")),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        self.does = None;
        self.say(port, STOPS, &self.name())
    }
}
