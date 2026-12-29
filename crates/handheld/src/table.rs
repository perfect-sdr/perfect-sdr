// SPDX-License-Identifier: MPL-2.0

//! The channels of radios that keep them in rows of the same length. Where each thing stands is written down in a
//! [`Table`], so that another radio needs no code of its own.

use std::ops::Range;

use crate::channel::{CODES, Channel, Power, TONES, Tone, read_frequency, write_frequency};
use crate::family::Layout;

/// How a frequency is written, mostly in four bytes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Digits {
    /// Two digits in each byte, the last ones first, in steps of 10 Hz.
    Decimal,
    /// A number, in steps of 10 Hz.
    Number,
    /// The same two, the other way round.
    DecimalFirst,
    NumberFirst,
    /// A number in three bytes, counted from this many steps on.
    Short(u32),
}

/// How a tone is written, mostly in two bytes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tones {
    /// Four digits. From 8000 on it is a DCS code, from 12000 on one that is upside down.
    Decimal,
    /// The same, the first digits first.
    DecimalFirst,
    /// A number of tenths of a Hz, or a DCS code as a number of eight digits with the first of these bits, or with
    /// the second ones if it is upside down.
    Apart { code: u16, turned: u16 },
    /// A number of tenths of a Hz, or a DCS code as if it were a number of eight digits, with these bits.
    Octal { code: u16, turned: u16 },
    /// Four digits for a tone, and a DCS code as in `Octal`.
    Mixed { code: u16, turned: u16 },
    /// Like `Octal`, with one more bit for each tone.
    Marked(Marks),
    /// The kind, and the place in the list of its kind. All codes are in it, or all but one.
    Listed { all: bool },
    /// A number of tenths of a Hz, or the place in the list of codes. All that are upside down come after the others.
    Counted,
    /// One byte that counts through some of the tones and then some of the codes.
    Few,
    /// The high byte first: a number of tenths of a Hz, or a code as a number of eight digits with one bit, or
    /// with the bit above it if it is upside down. Both bits mean that there is none.
    Either,
}

/// The bits that say what the number of a tone is.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Marks {
    pub code: u16,
    pub turned: u16,
    pub tone: u16,
    /// Whether a code is a number of eight digits.
    pub is_octal: bool,
    /// Whether the high byte is the first one.
    pub is_turned: bool,
}

impl Marks {
    fn swap(self, bytes: [u8; 2]) -> [u8; 2] {
        match self.is_turned {
            true => [bytes[1], bytes[0]],
            false => bytes,
        }
    }

    fn read(self, bytes: [u8; 2]) -> Tone {
        let word = u16::from_le_bytes(self.swap(bytes));
        if word & self.code != self.code {
            return match word & 0x3fff {
                number @ 600..=3000 => Tone::Ctcss(number),
                _ => Tone::None,
            };
        }
        let number = word & 0x3ff;
        let digits = [6, 3, 0].map(|bit| number >> bit & 7);
        let code = match self.is_octal {
            true => digits.into_iter().fold(0, |n, d| n * 10 + d),
            false => number,
        };
        match word != 0xffff && CODES.contains(&code) {
            true => Tone::Dcs(code, word & self.turned != 0),
            false => Tone::None,
        }
    }

    fn write(self, tone: Tone) -> [u8; 2] {
        let word = match tone {
            Tone::None => 0,
            Tone::Ctcss(tone) => tone | self.tone,
            Tone::Dcs(code, is_turned) => {
                let digits = [code / 100, code / 10 % 10, code % 10];
                let number = match self.is_octal {
                    true => digits.into_iter().fold(0, |n, d| n << 3 | d),
                    false => code,
                };
                number | self.code | if is_turned { self.turned } else { 0 }
            }
        };
        self.swap(word.to_le_bytes())
    }
}

/// The tones and codes that [`Tones::Few`] leaves out.
const NO_TONES: [u16; 12] = [
    693, 1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995, 2065, 2291, 2541,
];
const NO_CODES: [u16; 22] = [
    36, 53, 122, 145, 212, 225, 246, 252, 255, 266, 274, 325, 332, 356, 446, 452, 454, 455, 462,
    523, 526, 645,
];

fn few() -> impl Iterator<Item = Tone> {
    let tones = TONES.iter().filter(|t| !NO_TONES.contains(t));
    let codes = CODES.iter().filter(|c| !NO_CODES.contains(c));
    let tones = tones.map(|t| Tone::Ctcss(*t));
    tones.chain(codes.map(|c| Tone::Dcs(*c, false)))
}

/// One bit that says yes or no.
#[derive(Clone, Copy)]
pub(crate) enum Flag {
    None,
    /// The byte in the row, the bit, and what it is for yes.
    Bit(usize, u8, bool),
    /// One bit for each channel, from this address on, the lowest one first. Then what it is for yes.
    Map(usize, bool),
    /// Yes if any of these bits in this byte of the row is set, and what is written for yes.
    Any(usize, u8, u8),
    /// One byte for each channel, from this address on: what is written for yes and for no, and what is read as no.
    Byte(usize, u8, u8, Option<u8>),
}

#[derive(Clone, Copy)]
pub(crate) enum Names {
    None,
    /// In rows of their own: the first address, and how far they are apart.
    Apart(usize, usize),
    /// In the row, from this byte on.
    Inside(usize),
}

pub(crate) struct Table {
    /// The number of the first channel, and its address.
    pub first: usize,
    pub start: usize,
    /// How far the rows are apart.
    pub step: usize,
    pub digits: Digits,
    pub receive: usize,
    pub send: usize,
    pub tones: Tones,
    pub receive_tone: usize,
    pub send_tone: usize,
    /// The byte, its first bit, and what the numbers there mean. All bits that these need belong to it.
    pub power: (usize, u8, &'static [Power]),
    pub narrow: Flag,
    pub scan: Flag,
    /// Whether the place is in use.
    pub used: Flag,
    /// Whether it may send there.
    pub sends: Flag,
    /// Whether the radio shows the name.
    pub named: Flag,
    /// Whether it sends in another band.
    pub splits: Flag,
    pub names: Names,
    pub letters: usize,
    /// The letters that it counts through. Empty if they are written as everywhere.
    pub alphabet: &'static [u8],
    /// What the rest of a short name is filled with.
    pub pad: u8,
    /// What a new channel begins with. Fewer bytes than it has are repeated.
    pub fresh: &'static [u8],
    /// What an empty place is filled with.
    pub erased: u8,
    /// Each byte of the frequency to send on, if it only listens.
    pub silent: u8,
    /// Whether it is the same as the one that is heard instead, because `sends` says enough.
    pub repeats: bool,
    /// What stands for no tone.
    pub no_tone: [u8; 2],
    /// So many bytes at the end of the row are not of the channel, and stay.
    pub keeps: usize,
}

/// What many of them have.
pub(crate) const USUAL: Table = Table {
    first: 1,
    start: 0x10,
    step: 16,
    digits: Digits::Decimal,
    receive: 0,
    send: 4,
    tones: Tones::Decimal,
    receive_tone: 8,
    send_tone: 10,
    power: (0, 0, &[]),
    narrow: Flag::None,
    scan: Flag::None,
    used: Flag::None,
    sends: Flag::None,
    named: Flag::None,
    splits: Flag::None,
    names: Names::None,
    letters: 0,
    alphabet: &[],
    pad: 0xff,
    fresh: &[0],
    erased: 0xff,
    silent: 0xff,
    repeats: false,
    no_tone: [0xff; 2],
    keeps: 0,
};

impl Digits {
    fn width(self) -> usize {
        match self {
            Self::Short(_) => 3,
            _ => 4,
        }
    }

    pub(crate) fn read(self, bytes: &[u8]) -> Option<u32> {
        let mut four = [0; 4];
        four[..bytes.len()].copy_from_slice(bytes);
        if matches!(self, Self::DecimalFirst | Self::NumberFirst) {
            four.reverse();
        }
        match self {
            Self::Decimal | Self::DecimalFirst => read_frequency(&four),
            Self::Number | Self::NumberFirst => {
                let number = u32::from_le_bytes(four);
                number.checked_mul(10).filter(|n| *n > 0)
            }
            Self::Short(from) => {
                let number = u32::from_le_bytes(four);
                (number < 0xff_ffff).then(|| (number + from) * 10)
            }
        }
    }

    pub(crate) fn write(self, frequency: u32) -> [u8; 4] {
        let mut four = write_frequency(frequency);
        match self {
            Self::Decimal => {}
            Self::DecimalFirst => four.reverse(),
            Self::Number => four = (frequency / 10).to_le_bytes(),
            Self::NumberFirst => four = (frequency / 10).to_be_bytes(),
            Self::Short(from) => four = (frequency / 10).saturating_sub(from).to_le_bytes(),
        }
        four
    }
}

impl Tones {
    pub(crate) fn read(self, bytes: &[u8]) -> Tone {
        let word = u16::from_le_bytes([bytes[0], bytes[1]]);
        match self {
            Self::Decimal => {
                if word == 0xffff {
                    return Tone::None;
                }
                // The first digit can be more than 9.
                let digits = [12, 8, 4, 0].map(|bit| word >> bit & 15);
                match digits.into_iter().fold(0, |n, d| n * 10 + d) {
                    number @ 600..=3000 => Tone::Ctcss(number),
                    number @ 8001..=11999 => Tone::Dcs(number - 8000, false),
                    number @ 12001..=12999 => Tone::Dcs(number - 12000, true),
                    _ => Tone::None,
                }
            }
            Self::DecimalFirst => Self::Decimal.read(&[bytes[1], bytes[0]]),
            Self::Apart { code, turned } => {
                let digits = [6, 3, 0].map(|bit| word >> bit & 7);
                let digits = digits.into_iter().fold(0, |n, d| n * 10 + d);
                match word {
                    600..=3000 => Tone::Ctcss(word),
                    // Not everything that writes them sets all of these bits.
                    _ if word & 0xf000 == code & 0xf000 => Tone::Dcs(digits, false),
                    _ if word & 0xf000 == turned & 0xf000 => Tone::Dcs(digits, true),
                    _ => Tone::None,
                }
            }
            Self::Listed { all } => match (bytes[0], CODES.get(usize::from(bytes[1]))) {
                (kind @ 2..=3, Some(code)) if all => Tone::Dcs(*code, kind == 3),
                (kind, _) => Tone::at(kind, bytes[1]),
            },
            Self::Marked(marks) => marks.read([bytes[0], bytes[1]]),
            Self::Counted => Tone::read(word),
            Self::Either => {
                let word = word.swap_bytes();
                let digits = [6, 3, 0].map(|bit| word >> bit & 7);
                let code = digits.into_iter().fold(0, |n, d| n * 10 + d);
                match (word >> 14, word & 0x3fff) {
                    (0, tone @ 600..=3000) => Tone::Ctcss(tone),
                    (1, _) if CODES.contains(&code) => Tone::Dcs(code, false),
                    (2, _) if CODES.contains(&code) => Tone::Dcs(code, true),
                    _ => Tone::None,
                }
            }
            Self::Few => match usize::from(bytes[0]) {
                0 | 0xff => Tone::None,
                place => few().nth(place - 1).unwrap_or_default(),
            },
            Self::Mixed { .. } if word < 0x4000 => Self::Decimal.read(bytes),
            Self::Octal { code, turned } | Self::Mixed { code, turned } => {
                let digits = [6, 3, 0].map(|bit| word >> bit & 7);
                let digits = digits.into_iter().fold(0, |n, d| n * 10 + d);
                match word {
                    0xffff => Tone::None,
                    600..=3000 => Tone::Ctcss(word),
                    _ if code & 0x800 != 0 && word & !(0x7ff | turned) == code & !0x800 => {
                        // Older programs had the digits of the code as they are, or forgot a bit.
                        let plain = [8, 4, 0].map(|bit| word >> bit & 7);
                        let written = plain.into_iter().fold(0, |n, d| n * 10 + d);
                        let is_plain = word & 0x888 == 0 && CODES.contains(&written);
                        let code = if is_plain { written } else { digits };
                        match CODES.contains(&code) {
                            true => Tone::Dcs(code, word & turned != 0),
                            false => Tone::None,
                        }
                    }
                    _ if word & !0x1ff == code | turned => Tone::Dcs(digits, true),
                    _ if word & !0x1ff == code => Tone::Dcs(digits, false),
                    _ => Tone::None,
                }
            }
        }
    }

    pub(crate) fn write(self, tone: Tone) -> Option<[u8; 2]> {
        let word = match (self, tone) {
            (_, Tone::None) => return None,
            (Self::Marked(marks), tone) => return Some(marks.write(tone)),
            (Self::Counted, tone) => tone.write(),
            (Self::Either, Tone::Ctcss(tone)) => tone.swap_bytes(),
            (Self::Either, Tone::Dcs(code, is_turned)) => {
                let digits = [code / 100, code / 10 % 10, code % 10];
                let number = digits.into_iter().fold(0, |n, d| n << 3 | d);
                (number | if is_turned { 0x8000 } else { 0x4000 }).swap_bytes()
            }
            (Self::Listed { all: true }, Tone::Dcs(code, is_turned)) => {
                let place = CODES.iter().position(|c| *c == code)?;
                return Some([2 + u8::from(is_turned), place as u8]);
            }
            (Self::Listed { .. }, tone) => return tone.place().ok().map(|(kind, at)| [kind, at]),
            (Self::Few, tone) => {
                let place = few().position(|t| t == tone)? as u8 + 1;
                return Some([place, place]);
            }
            (Self::Decimal, tone) | (Self::Mixed { .. }, tone @ Tone::Ctcss(_)) => {
                let number = match tone {
                    Tone::None => 0,
                    Tone::Ctcss(tone) => tone,
                    Tone::Dcs(code, false) => 8000 + code,
                    Tone::Dcs(code, true) => 12000 + code,
                };
                let digits = [
                    number / 1000,
                    number / 100 % 10,
                    number / 10 % 10,
                    number % 10,
                ];
                digits.into_iter().fold(0, |n, d| n << 4 | d)
            }
            (Self::DecimalFirst, tone) => {
                return Self::Decimal.write(tone).map(|two| [two[1], two[0]]);
            }
            (Self::Apart { .. }, Tone::Ctcss(tone)) => tone,
            (Self::Apart { code, turned }, Tone::Dcs(number, is_turned)) => {
                let digits = [number / 100, number / 10 % 10, number % 10];
                let number = digits.into_iter().fold(0, |n, d| n << 3 | d);
                number | if is_turned { turned } else { code }
            }
            (Self::Octal { .. }, Tone::Ctcss(tone)) => tone,
            (
                Self::Octal { code, turned } | Self::Mixed { code, turned },
                Tone::Dcs(number, is_turned),
            ) => {
                let digits = [number / 100, number / 10 % 10, number % 10];
                let number = digits.into_iter().fold(0, |n, d| n << 3 | d);
                number | code | if is_turned { turned } else { 0 }
            }
        };
        Some(word.to_le_bytes())
    }
}

impl Table {
    fn row(&self, number: usize) -> usize {
        self.start + (number - self.first) * self.step
    }

    /// The address and the bit, and what it is for yes.
    fn bit(&self, flag: Flag, number: usize) -> Option<(usize, u8, bool)> {
        let place = number - self.first;
        let bit = (place % 8) as u8;
        match flag {
            Flag::None | Flag::Any(..) | Flag::Byte(..) => None,
            Flag::Bit(byte, bit, yes) => Some((self.row(number) + byte, 1 << bit, yes)),
            Flag::Map(start, yes) => Some((start + place / 8, 1 << bit, yes)),
        }
    }

    fn is(&self, memory: &[u8], flag: Flag, number: usize) -> Option<bool> {
        match flag {
            Flag::Any(byte, mask, _) => return Some(memory[self.row(number) + byte] & mask != 0),
            Flag::Byte(start, _, _, no) => {
                let byte = memory[start + number - self.first];
                return no.map(|no| byte != no);
            }
            _ => {}
        }
        let (address, bit, yes) = self.bit(flag, number)?;
        Some((memory[address] & bit != 0) == yes)
    }

    fn set(&self, memory: &mut [u8], flag: Flag, number: usize, value: bool) {
        match flag {
            Flag::Any(byte, mask, yes) if self.is(memory, flag, number) != Some(value) => {
                let byte = &mut memory[self.row(number) + byte];
                *byte = *byte & !mask | if value { yes } else { 0 };
            }
            Flag::Byte(start, yes, no, _) => {
                memory[start + number - self.first] = if value { yes } else { no };
            }
            _ => {}
        }
        if let Some((address, bit, yes)) = self.bit(flag, number) {
            memory[address] &= !bit;
            if value == yes {
                memory[address] |= bit;
            }
        }
    }

    fn name(&self, number: usize) -> Option<Range<usize>> {
        let start = match self.names {
            Names::None => return None,
            Names::Apart(start, step) => start + (number - self.first) * step,
            Names::Inside(byte) => self.row(number) + byte,
        };
        Some(start..start + self.letters)
    }

    /// Whether the radio says that there is something. Not all have such a sign, or keep to it.
    fn is_used(&self, memory: &[u8], number: usize) -> bool {
        match self.used {
            Flag::Byte(..) => self.is(memory, self.used, number) != Some(false),
            _ => true,
        }
    }

    fn letter(&self, byte: u8) -> Option<u8> {
        match self.alphabet {
            [] => Some(byte).filter(|b| (32..127).contains(b)),
            letters => letters.get(usize::from(byte)).copied(),
        }
    }

    /// The bits of the power, where they begin.
    fn power_bits(&self) -> u8 {
        (self.power.2.len().next_power_of_two() - 1) as u8
    }
}

impl Layout for Table {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = self.row(number);
        let mut places = vec![row..row + self.step - self.keeps];
        if let Names::Apart(..) = self.names {
            places.extend(self.name(number));
        }
        places
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let flags = [self.narrow, self.scan, self.used].into_iter();
        let shared = flags.filter(|f| matches!(f, Flag::Map(..)));
        let mut bits: Vec<_> = shared
            .filter_map(|f| self.bit(f, number))
            .map(|(address, bit, _)| (address, bit))
            .collect();
        if let Flag::Byte(start, ..) = self.used {
            bits.push((start + number - self.first, 0xff));
        }
        bits
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if !self.is_used(memory, number) {
            return None;
        }
        let row = &memory[self.row(number)..][..self.step];
        let width = self.digits.width();
        let receive = self.digits.read(&row[self.receive..][..width])?;
        let name = self.name(number).map(|place| {
            let letters = memory[place].iter().map_while(|b| self.letter(*b));
            letters.map(char::from).collect::<String>()
        });
        let (byte, bit, powers) = self.power;
        let power = usize::from(row[byte] >> bit & self.power_bits());
        Some(Channel {
            name: name
                .filter(|_| self.is(memory, self.named, number) != Some(false))
                .unwrap_or_default()
                .trim_end()
                .into(),
            receive,
            send: self
                .digits
                .read(&row[self.send..][..width])
                .filter(|_| self.is(memory, self.sends, number) != Some(false)),
            receive_tone: self.tones.read(&row[self.receive_tone..][..2]),
            send_tone: self.tones.read(&row[self.send_tone..][..2]),
            power: match powers.get(power) {
                Some(power) => *power,
                None => powers.last().copied().unwrap_or(Power::High),
            },
            wide: self.is(memory, self.narrow, number) != Some(true),
            scan: self.is(memory, self.scan, number) != Some(false),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let tones = if self.tones == Tones::Few { 1 } else { 2 };
        let place = self.row(number);
        self.set(memory, self.used, number, channel.is_some());
        let row = &mut memory[place..][..self.step - self.keeps];
        let width = self.digits.width();
        let Some(channel) = channel else {
            row.fill(self.erased);
            if let Some(place) = self.name(number) {
                memory[place].fill(self.erased);
            }
            return;
        };
        if old.is_none() {
            for (to, byte) in row.iter_mut().zip(self.fresh.iter().cycle()) {
                *to = *byte;
            }
            for at in [self.receive_tone, self.send_tone] {
                row[at..at + tones].copy_from_slice(&self.no_tone[..tones]);
            }
        }
        let old_one = old.clone().unwrap_or_default();
        let receive = self.digits.write(channel.receive);
        row[self.receive..][..width].copy_from_slice(&receive[..width]);
        if old.is_none() || old_one.send != channel.send {
            let send = channel.send.map(|s| self.digits.write(s));
            let send = send.unwrap_or(match self.repeats {
                true => receive,
                false => [self.silent; 4],
            });
            row[self.send..][..width].copy_from_slice(&send[..width]);
        }
        // What a tone means that is not understood must survive a change of the name.
        for (at, tone, old) in [
            (
                self.receive_tone,
                channel.receive_tone,
                old_one.receive_tone,
            ),
            (self.send_tone, channel.send_tone, old_one.send_tone),
        ] {
            if tone != old {
                let two = self.tones.write(tone).unwrap_or(self.no_tone);
                row[at..at + tones].copy_from_slice(&two[..tones]);
            }
        }
        let (byte, bit, powers) = self.power;
        if let Some(power) = powers.iter().rposition(|p| *p == channel.power)
            && (old.is_none() || old_one.power != channel.power)
        {
            row[byte] = row[byte] & !(self.power_bits() << bit) | (power as u8) << bit;
        }
        self.set(memory, self.narrow, number, !channel.wide);
        self.set(memory, self.scan, number, channel.scan);
        self.set(memory, self.sends, number, channel.send.is_some());
        if old.is_none() || old_one.send != channel.send {
            let far = channel.send.map_or(0, |s| s.abs_diff(channel.receive));
            self.set(memory, self.splits, number, far > 70_000_000);
        }
        if old.is_none_or(|o| o.name != channel.name)
            && let Some(place) = self.name(number)
        {
            let name = &mut memory[place];
            name.fill(self.pad);
            for (to, letter) in name.iter_mut().zip(channel.name.bytes()) {
                let place = self.alphabet.iter().position(|a| *a == letter);
                *to = place.map_or(letter, |place| place as u8);
            }
            self.set(memory, self.named, number, !channel.name.is_empty());
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let row = &memory[self.row(number) + self.receive..][..self.digits.width()];
        let is_empty = row.iter().all(|b| *b == 0) || row.iter().all(|b| *b == 0xff);
        is_empty || !self.is_used(memory, number)
    }

    fn alphabet(&self) -> &'static [u8] {
        self.alphabet
    }

    fn knows(&self, tone: Tone) -> bool {
        tone == Tone::None || self.tones.write(tone).is_some()
    }

    fn can_skip(&self) -> bool {
        !matches!(self.scan, Flag::None)
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        // Where no channel says how wide it is, the radio has one width for all of them.
        match (&self.narrow, channel.wide) {
            (Flag::None, false) => Err("The radio has one width for all its channels".into()),
            _ => Ok(()),
        }
    }
}

/// Two tables one after the other, for radios that got more channels later. The second one begins with this number.
pub(crate) struct Two(pub Table, pub usize, pub Table);

impl Two {
    fn of(&self, number: usize) -> &Table {
        match number < self.1 {
            true => &self.0,
            false => &self.2,
        }
    }
}

impl Layout for Two {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        self.of(number).places(number)
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        self.of(number).bits(number)
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        self.of(number).channel(memory, number)
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        self.of(number).write(memory, number, channel);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        self.of(number).is_free(memory, number)
    }

    fn knows(&self, tone: Tone) -> bool {
        self.0.knows(tone)
    }

    fn can_skip(&self) -> bool {
        self.0.can_skip()
    }

    fn alphabet(&self) -> &'static [u8] {
        self.0.alphabet
    }
}
