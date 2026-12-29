// SPDX-License-Identifier: MPL-2.0

//! Yaesu radios that copy their whole memory to another radio, here the FT-60.
//!
//! Nothing can be asked of them. The radio is put into its copy mode by hand, and a key on it sends everything it
//! has; another key makes it wait for a copy. The cable has one wire for both directions, so everything that is said
//! comes back. The last byte of the memory is the sum of all others.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::ft4::{NO_ECHO, YES};
use crate::job::Radio;
use crate::port::Port;

/// How one of them copies.
pub(crate) struct Copied {
    /// How its memory begins.
    pub model: &'static [u8],
    /// Bytes that it gives and takes at once behind the first ones.
    pub block: usize,
    pub hand: Hand,
}

/// What a person does on a radio that cannot be asked.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hand {
    /// Before anything else.
    pub prepare: &'static str,
    /// So that it sends what it has.
    pub give: &'static str,
    /// So that it waits for what it gets.
    pub take: &'static str,
}

/// The memory begins with what the radio is.
pub(crate) const HEAD: usize = 8;

const NUMBERS: Range<usize> = 1..1001;
const SIZE: usize = 0x6fc9;
const ROWS: usize = 0x0248;
const ROW: usize = 16;
const NAMES: usize = 0x4708;
const NAME: usize = 8;
const LETTERS: usize = 6;
/// Two bits for each channel: whether the radio passes it when it scans.
const PASSED: usize = 0x6ec8;
/// The sum of everything before it.
const SUM: usize = SIZE - 1;

/// Whether it is there, its width and the way to the frequency it sends on.
const KIND: usize = 0;
const USED: u8 = 0x80;
const NARROW: u8 = 0x20;
const BELOW: u8 = 2;
const ABOVE: u8 = 3;
const WRITTEN: u8 = 4;
const SILENCED: u8 = 5;
const RECEIVE: usize = 1;
/// The step in three bits and which tones count in the lowest three.
const SQUELCH: usize = 4;
const SEND: usize = 5;
/// The power in the highest two bits, the tone in the others.
const TONE: usize = 8;
const CODE: usize = 9;
/// How far away it sends, in steps of 50 kHz.
const DISTANCE: usize = 11;
const STEP: u32 = 50_000;
const POWERS: [Power; 3] = [Power::High, Power::Middle, Power::Low];
/// In a frequency: 5 kHz more, and 2.5 kHz more.
const HALF: u8 = 0x80;
const QUARTER: u8 = 0x40;
/// The step of 12.5 kHz, which the frequencies between the others need.
const FINE: u8 = 2 << 4;

const SHOWN: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ !`o$%&'()*+,-./|;/=>?@[u]^_";
const SPACE: u8 = 36;
const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ !$%&'()*+,-./;=>?@[]^_";

pub(crate) struct Ft60;

pub(crate) const FT60: Facts = Facts {
    maker: "Yaesu",
    model: "FT-60",
    numbers: NUMBERS,
    letters: LETTERS,
    bands: &[(108_000_000, 520_000_000), (700_000_000, 999_990_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: 64,
    // The memory has no whole number of rows of any length.
    block: 1,
    layout: &Ft60,
    speech: Speech::Copied(&Copied {
        model: b"AH017",
        block: 64,
        hand: Hand {
            prepare: "Switch the radio on while you hold MONI, turn the knob to F8 CLONE and press F/W",
            give: "Hold PTT on the radio for a second",
            take: "Press MONI on the radio so that it shows RX",
        },
    }),
    has_middle: true,
    has_small_letters: false,
    also: &[],
    name: Named::Inside,
    is_fixed: false,
};

/// Six digits in steps of 10 kHz, and two bits for what is between them.
fn frequency(bytes: &[u8]) -> Option<u32> {
    let digits = [
        bytes[0] & 0x0f,
        bytes[1] >> 4,
        bytes[1] & 0x0f,
        bytes[2] >> 4,
        bytes[2] & 0x0f,
    ];
    if digits.iter().any(|d| *d > 9) {
        return None;
    }
    let count = digits.iter().fold(0, |sum, d| sum * 10 + u32::from(*d));
    let half = if bytes[0] & HALF != 0 { 5000 } else { 0 };
    let quarter = if bytes[0] & QUARTER != 0 { 2500 } else { 0 };
    Some(count * 10_000 + half + quarter).filter(|f| *f > 0)
}

fn frequency_bytes(frequency: u32) -> [u8; 3] {
    let count = frequency / 10_000;
    let digit = |place: u32| (count / place % 10) as u8;
    let rest = frequency % 10_000;
    let half = if rest >= 5000 { HALF } else { 0 };
    let quarter = if rest.is_multiple_of(5000) {
        0
    } else {
        QUARTER
    };
    [
        half | quarter | digit(10_000),
        digit(1000) << 4 | digit(100),
        digit(10) << 4 | digit(1),
    ]
}

/// Fixes the sum at the end.
fn sum_up(memory: &mut [u8]) {
    memory[SUM] = memory[..SUM].iter().fold(0, |sum, b| sum.wrapping_add(*b));
}

impl Ft60 {
    fn row(number: usize) -> usize {
        ROWS + (number - NUMBERS.start) * ROW
    }

    fn name(number: usize) -> Range<usize> {
        let start = NAMES + (number - NUMBERS.start) * NAME;
        start..start + NAME
    }

    /// The byte with the two bits of this channel, and how far they are shifted.
    fn passed(number: usize) -> (usize, u8) {
        let place = number - NUMBERS.start;
        (PASSED + place / 4, (place % 4 * 2) as u8)
    }
}

impl Layout for Ft60 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = Self::row(number);
        vec![row..row + ROW, Self::name(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let (at, shift) = Self::passed(number);
        vec![(at, 3 << shift)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[Self::row(number)..][..ROW];
        if row[KIND] & USED == 0 {
            return None;
        }
        let receive = frequency(&row[RECEIVE..])?;
        let distance = u16::from_be_bytes([row[DISTANCE], row[DISTANCE + 1]]) & 0x7fff;
        let distance = u32::from(distance) * STEP;
        let send = match row[KIND] & 0x0f {
            BELOW => receive.checked_sub(distance),
            ABOVE => receive.checked_add(distance),
            WRITTEN => frequency(&row[SEND..]),
            SILENCED => None,
            _ => Some(receive),
        };
        let tone = Tone::at(1, row[TONE] & 0x3f);
        let code = Tone::at(2, row[CODE] & 0x7f);
        let (send_tone, receive_tone) = match row[SQUELCH] & 7 {
            1 => (tone, Tone::None),
            // One of them opens when the tone is missing, which is kept as it is.
            2 | 3 => (tone, tone),
            4 => (code, code),
            5 => (code, Tone::None),
            6 => (tone, code),
            7 => (code, tone),
            _ => (Tone::None, Tone::None),
        };
        let name = &memory[Self::name(number)];
        let is_named = name[6] & 0x80 != 0 && name[7] & 0x80 != 0;
        let letters = name[..LETTERS].iter().take_while(|l| **l != 0xff);
        let letters = letters.map(|l| char::from(SHOWN[usize::from(*l & 63)]));
        let name: String = letters.take(if is_named { LETTERS } else { 0 }).collect();
        let (at, shift) = Self::passed(number);
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send,
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[TONE] >> 6).min(2)],
            wide: row[KIND] & NARROW == 0,
            scan: memory[at] >> shift & 3 != 1,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let place = Self::row(number);
        let Some(channel) = channel else {
            memory[place + KIND] &= !USED;
            sum_up(memory);
            return;
        };
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[place..place + ROW];
        if row[KIND] & USED == 0 {
            row.fill(0);
        }
        row[KIND] |= USED;
        row[KIND] = row[KIND] & !NARROW | if channel.wide { 0 } else { NARROW };
        let receive = frequency_bytes(channel.receive);
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&receive);
        if receive[0] & QUARTER != 0 {
            row[SQUELCH] = row[SQUELCH] & !0x70 | FINE;
        }
        if is_new || (channel.send, channel.receive) != (old.send, old.receive) {
            let distance = channel.send.map(|s| s.abs_diff(channel.receive));
            let (way, steps, written) = match (channel.send, distance) {
                (Some(_), Some(0)) => (0, 0, 0),
                (Some(send), Some(d)) if d.is_multiple_of(STEP) && d / STEP <= 0x7fff => {
                    let way = if send > channel.receive { ABOVE } else { BELOW };
                    (way, (d / STEP) as u16, 0)
                }
                (Some(send), _) => (WRITTEN, 0, send),
                _ => (SILENCED, 0, 0),
            };
            row[KIND] = row[KIND] & 0xf0 | way;
            let steps = u16::from(row[DISTANCE] & 0x80) << 8 | steps;
            row[DISTANCE..DISTANCE + 2].copy_from_slice(&steps.to_be_bytes());
            row[SEND..SEND + 3].copy_from_slice(&frequency_bytes(written));
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_new || tones != (old.send_tone, old.receive_tone) {
            let is_code = |tone: Tone| matches!(tone, Tone::Dcs(..));
            let (send, receive) = tones;
            let squelch = match (send, receive) {
                (Tone::None, _) => 0,
                (_, Tone::None) if is_code(send) => 5,
                (_, Tone::None) => 1,
                _ => match (is_code(send), is_code(receive)) {
                    (false, false) => 2,
                    (true, true) => 4,
                    (false, true) => 6,
                    (true, false) => 7,
                },
            };
            row[SQUELCH] = row[SQUELCH] & !7 | squelch;
            for tone in [receive, send] {
                match tone.place() {
                    Ok((1, at)) => row[TONE] = row[TONE] & 0xc0 | at,
                    Ok((2, at)) => row[CODE] = row[CODE] & 0x80 | at,
                    _ => {}
                }
            }
        }
        let power = POWERS.iter().position(|p| *p == channel.power);
        row[TONE] = row[TONE] & 0x3f | (power.unwrap_or(0) as u8) << 6;
        if is_new || channel.name != old.name {
            let name = &mut memory[Self::name(number)];
            name[..LETTERS].fill(SPACE);
            for (to, letter) in name[..LETTERS].iter_mut().zip(channel.name.bytes()) {
                let at = SHOWN.iter().position(|s| *s == letter.to_ascii_uppercase());
                *to = at.map_or(SPACE, |a| a as u8);
            }
            let is_named = if channel.name.trim().is_empty() {
                0
            } else {
                0x80
            };
            name[6] = name[6] & 0x7f | is_named;
            name[7] = name[7] & 0x7f | is_named;
        }
        let (at, shift) = Self::passed(number);
        if channel.scan != (memory[at] >> shift & 3 != 1) {
            let passed = u8::from(!channel.scan) << shift;
            memory[at] = memory[at] & !(3 << shift) | passed;
        }
        sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number) + KIND] & USED == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let all = [Some(channel.receive), channel.send];
        if all.iter().flatten().any(|f| !f.is_multiple_of(2500)) {
            return Err("The radio only has frequencies in steps of 2.5 kHz".into());
        }
        let is_code = |tone: Tone| matches!(tone, Tone::Dcs(..));
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) | (_, Tone::None) => Ok(()),
            (Tone::None, _) => {
                Err("The radio cannot wait for a tone or a code that it does not send".into())
            }
            (send, receive) if is_code(send) == is_code(receive) && send != receive => Err(
                "The radio has one tone and one code for a channel, not two different ones".into(),
            ),
            _ => Ok(()),
        }
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

/// So long a person has to press the key.
const WAIT: Duration = Duration::from_secs(30);
const PATIENCE: Duration = Duration::from_secs(2);
/// So often it is asked whether it waits for a copy, a little more than a minute long.
const OFFERS: usize = 45;
const OFFER: Duration = Duration::from_millis(1500);
const OTHER: &str = "Another radio than the chosen kind is sending. Choose its kind and read it again. Nothing was written";
const NOTHING: &str =
    "The radio sent nothing. Put it into its copy mode and press the key that sends";
const NOT_WAITING: &str = "The radio does not wait for a copy. Put it into its copy mode, press the key that makes it wait and write again";

pub(crate) struct Talk {
    how: &'static Copied,
    size: usize,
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
            memory: Vec::new(),
            wanted: Vec::new(),
            gone: 0,
            is_taking: false,
        }
    }

    /// Says something and takes what the cable gives back.
    fn say(port: &mut Port, words: &[u8]) -> Result<(), String> {
        port.send(words)?;
        match port.bytes(words.len(), PATIENCE)? {
            Some(echo) if echo == words => Ok(()),
            Some(_) => Err("The cable gives back something else than was sent. Push the plug in until it clicks".into()),
            None => Err(NO_ECHO.into()),
        }
    }

    /// The first bytes go again and again until it waits for them.
    fn offer(&self, port: &mut Port) -> Result<(), String> {
        for _ in 0..OFFERS {
            Self::say(port, &self.wanted[..HEAD])?;
            match port.byte(OFFER)? {
                Some(YES) => return Ok(()),
                Some(_) => break,
                None => {}
            }
        }
        Err(NOT_WAITING.into())
    }
}

impl Radio for Talk {
    /// Waits until the radio begins to send. What it is stands at the beginning.
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        *self = Self::new(self.how, self.size);
        let end = Instant::now() + WAIT;
        let mut heard: Vec<u8> = Vec::new();
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match port.byte(left.min(Duration::from_secs(1)))? {
                Some(byte) => heard.push(byte),
                None if heard.len() >= HEAD => return Err(OTHER.into()),
                None if Instant::now() >= end => return Err(NOTHING.into()),
                None => continue,
            }
            let first = heard.len().saturating_sub(HEAD);
            if heard.len() >= HEAD && heard[first..].starts_with(self.how.model) {
                self.memory = heard.split_off(first);
                break;
            }
            if heard.len() > 4 * HEAD {
                return Err(OTHER.into());
            }
        }
        Self::say(port, &[YES])?;
        Ok(self.memory.clone())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let end = (address + count).min(self.size);
        while self.memory.len() < end {
            let count = self.how.block.min(self.size - self.memory.len());
            let Some(block) = port.bytes(count, PATIENCE)? else {
                return Err(format!(
                    "The radio went silent at {:04X}",
                    self.memory.len()
                ));
            };
            self.memory.extend(block);
            Self::say(port, &[YES])?;
        }
        if self.memory.len() == self.size {
            let sum = self.memory[..self.size - 1].iter();
            let sum = sum.fold(0u8, |sum, b| sum.wrapping_add(*b));
            if sum != self.memory[self.size - 1] {
                return Err("What the radio sent did not arrive whole. Read it again".into());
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
        loop {
            let next = match self.gone {
                0 => HEAD,
                gone => (gone + self.how.block).min(self.size),
            };
            if next > behind || self.gone >= self.size {
                break;
            }
            if self.gone == 0 {
                self.offer(port)?;
            } else {
                Self::say(port, &self.wanted[self.gone..next])?;
                if port.byte(PATIENCE)? != Some(YES) {
                    return Err(format!(
                        "The radio did not take what was written at {:04X}",
                        self.gone
                    ));
                }
            }
            self.gone = next;
        }
        // It cannot be asked what it has now, so its yes counts.
        if self.gone >= self.size {
            self.memory = self.wanted.clone();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_names_and_the_sum() {
        let mut memory = vec![0; SIZE];
        let mut channel = Channel {
            name: "ISS R1".into(),
            receive: 437_807_500,
            send: Some(145_990_000),
            send_tone: Tone::Ctcss(670),
            power: Power::Low,
            wide: true,
            scan: false,
            ..Default::default()
        };
        Ft60.write(&mut memory, 6, Some(&channel));
        let row = &memory[Ft60::row(6)..][..ROW];
        assert_eq!(
            row[..5],
            [USED | WRITTEN, HALF | QUARTER | 4, 0x37, 0x80, FINE | 1]
        );
        assert_eq!(row[5..9], [1, 0x45, 0x99, 2 << 6]);
        let name = [18, 28, 28, SPACE, 27, 1, 0x80, 0x80];
        assert_eq!(memory[Ft60::name(6)], name);
        assert_eq!(memory[PASSED + 1], 1 << 2);
        let sum = memory[..SUM].iter().fold(0u8, |s, b| s.wrapping_add(*b));
        assert_eq!(memory[SUM], sum);
        assert_eq!(Ft60.channel(&memory, 6).as_ref(), Some(&channel));
        // A repeater is a distance in steps of 50 kHz.
        channel.receive = 439_325_000;
        channel.send = Some(431_725_000);
        channel.send_tone = Tone::Dcs(23, false);
        channel.receive_tone = Tone::Ctcss(885);
        channel.scan = true;
        Ft60.write(&mut memory, 6, Some(&channel));
        let row = &memory[Ft60::row(6)..][..ROW];
        assert_eq!(row[..5], [USED | BELOW, HALF | 4, 0x39, 0x32, FINE | 7]);
        assert_eq!(row[TONE..DISTANCE + 2], [2 << 6 | 8, 0, 0, 0, 152]);
        assert_eq!(memory[PASSED + 1], 0);
        assert_eq!(Ft60.channel(&memory, 6).as_ref(), Some(&channel));
        // Only listening.
        channel.send = None;
        Ft60.write(&mut memory, 6, Some(&channel));
        assert_eq!(memory[Ft60::row(6)] & 0x0f, SILENCED);
        assert_eq!(Ft60.channel(&memory, 6).as_ref(), Some(&channel));
        assert!(Ft60.fits(&channel).is_ok());
        channel.send_tone = Tone::None;
        assert!(Ft60.fits(&channel).is_err());
        channel.receive_tone = Tone::None;
        channel.receive = 145_006_250;
        assert!(Ft60.fits(&channel).is_err());
        Ft60.write(&mut memory, 6, None);
        assert!(Ft60.is_free(&memory, 6));
        assert_eq!(Ft60.channel(&memory, 6), None);
    }
}
