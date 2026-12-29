// SPDX-License-Identifier: MPL-2.0

//! The AnyTone AT-5888UV for the car, which Intek, Polmar and Powerwerx sell as their own.
//!
//! It is spoken to like the AT-778UV. A channel has 32 bytes, and half a byte elsewhere says whether it is there
//! and whether the radio passes it when it scans.
//!
//! The TYT TH-9000D, which Luiton and Retevis sell too, has the same rows and one bit for each of the two.

use std::ops::Range;

use crate::at5888iii;
use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::ft4::OPEN;
use crate::termn;

const NUMBERS: Range<usize> = 1..751;
const ROWS: usize = 0x2000;
const ROW: usize = 32;
/// Half a byte for each channel, the lower half first. All of its bits say that nothing is there.
const MARKS: usize = 0x0100;
const FREE: u8 = 0x0f;
const PASSED: u8 = 0x01;
const PASSED_TOO: u8 = 0x02;

/// Where it sends: nowhere, below or above.
const WAY: usize = 10;
/// In the byte before: whether it is silent, how wide it is, and what belongs to the codes.
const WIDTH: usize = 9;
const SILENT: u8 = 0x01;
const NARROW: u8 = 2 << 2;
const SENDS_TURNED: u8 = 0x10;
const HEARS_TURNED: u8 = 0x20;
const SENDS_HIGH: u8 = 0x40;
const HEARS_HIGH: u8 = 0x80;
/// Two bits each for what is sent and what is needed: a tone or a code.
const KINDS: usize = 11;
const A_TONE: u8 = 1;
const A_CODE: u8 = 2;
const SEND_TONE: usize = 12;
const RECEIVE_TONE: usize = 13;
const SEND_CODE: usize = 14;
const RECEIVE_CODE: usize = 15;
/// Whether a tone or a code opens it at all.
const OPENS: usize = 18;
const LOWEST: u16 = 625;
/// A tone of its own, which is kept elsewhere.
const OWN_TONE: u8 = 51;
/// One bit for each channel of the TH-9000D, the lowest one first: whether it is free, and whether it is passed.
const FREE_ONES: usize = 0x0100;
const PASSED_ONES: usize = 0x0120;
/// Where its bands are kept: four numbers of two bytes, each with two empty ones behind.
const LIMITS: usize = 0x0200;
/// The later ones of them are woken with another word, which has to be tried first.
const LATER_OPEN: &[u8] = b"PROGRA:";
const TH9000: &[&str] = &["TH-9000"];

/// With which words such a radio is woken, in the order in which they are tried.
pub(crate) fn opens(names: &[&str]) -> &'static [&'static [u8]] {
    match names == TH9000 {
        true => &[LATER_OPEN, OPEN],
        false => &[OPEN],
    }
}

pub(crate) const AT5888UV: Facts = Facts {
    maker: "AnyTone",
    model: "5888UV",
    numbers: NUMBERS,
    letters: 7,
    bands: &[(108_000_000, 500_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x8000,
    read: &[0..0x8000],
    // Its maker does not write the beginning either.
    own: &[0..0x0100],
    settings: &[],
    baud: 9600,
    piece: 16,
    block: 16,
    layout: &HALVES,
    speech: Speech::Plain(&["QX588UV"]),
    has_middle: true,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const HR2040: Facts = Facts {
    maker: "Intek",
    model: "HR-2040",
    speech: Speech::Plain(&["HR-2040"]),
    ..AT5888UV
};

pub(crate) const DB50M: Facts = Facts {
    maker: "Polmar",
    model: "DB-50M",
    speech: Speech::Plain(&["DB-50M"]),
    ..AT5888UV
};

pub(crate) const DB750X: Facts = Facts {
    maker: "Powerwerx",
    model: "DB-750X",
    speech: Speech::Plain(&["DB-750X"]),
    ..AT5888UV
};

/// Which of them a file without a note is of. They keep a name of theirs a little after the beginning.
pub(crate) fn told(file: &[u8]) -> Option<Family> {
    if let Some(family) = termn::told(file) {
        return Some(family);
    }
    let later = at5888iii::NAME_SAID;
    if file
        .get(at5888iii::SAID)?
        .windows(later.len())
        .any(|w| w == later)
    {
        return Some(Family::At5888uv3);
    }
    if file.len() == TH9000_144.size {
        // What it may receive, in MHz: a byte of hundreds and one with two digits.
        let lowest = u32::from(*file.get(LIMITS + 8)?) * 100 + digits(&file[LIMITS + 9..][..1])?;
        let family = [
            Family::Th9000d144,
            Family::Th9000d220,
            Family::Th9000d440,
            Family::Rt9000d66,
        ];
        let has = |f: &Family| {
            f.facts()
                .bands
                .iter()
                .any(|b| (b.0..b.1).contains(&(lowest * 1_000_000)))
        };
        return family.into_iter().find(has);
    }
    let said = file.get(0x20..0x40)?;
    let has = |name: &[u8]| said.windows(name.len()).any(|w| w == name);
    [
        (Family::At5888uv, &b"588UV"[..]),
        (Family::Hr2040, b"HR-2040"),
        (Family::Db50m, b"DB-50M"),
        (Family::Db750x, b"DB-750X"),
    ]
    .into_iter()
    .find_map(|(family, name)| has(name).then_some(family))
}

/// The TYT TH-9000D for 2 m. The later "Plus" is the same from here.
pub(crate) const TH9000_144: Facts = Facts {
    maker: "TYT",
    // As other programs name it in their files.
    model: "TH9000_144",
    numbers: 0..200,
    bands: &[(136_000_000, 174_000_000)],
    size: 0x4000,
    read: &[0..0x4000],
    layout: &ONES,
    speech: Speech::Plain(TH9000),
    has_small_letters: false,
    also: &["TH9000_144 Plus", "LT-580_VHF", "RT9000D_136-174"],
    ..AT5888UV
};

pub(crate) const TH9000_220: Facts = Facts {
    model: "TH9000_220",
    bands: &[(220_000_000, 260_000_000)],
    also: &["TH9000_220 Plus", "RT9000D_220-260"],
    ..TH9000_144
};

pub(crate) const TH9000_440: Facts = Facts {
    model: "TH9000_440",
    bands: &[(400_000_000, 490_000_000)],
    also: &["TH9000_440 Plus", "LT-580_UHF", "RT9000D_400-490"],
    ..TH9000_144
};

pub(crate) const RT9000D_66: Facts = Facts {
    maker: "Retevis",
    model: "RT9000D_66-88",
    bands: &[(66_000_000, 88_000_000)],
    also: &[],
    ..TH9000_144
};

struct Rows {
    /// The number of the first channel.
    first: usize,
    /// Whether one bit says that a channel is free and another one that it is passed, instead of half a byte.
    has_bits: bool,
    /// Where the name begins in a row.
    name: usize,
    /// What says that it sends below, and above.
    ways: (u8, u8),
    powers: [Power; 4],
    /// The letters of a name. Empty if it takes them all.
    alphabet: &'static [u8],
}

/// Eight digits, the first ones first. `None` if they are no digits.
pub(crate) fn digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0u32, |number, byte| {
        let (high, low) = (u32::from(byte >> 4), u32::from(byte & 0x0f));
        (high < 10 && low < 10).then(|| number * 100 + high * 10 + low)
    })
}

pub(crate) fn digit_bytes(number: u32) -> [u8; 4] {
    let two = |n: u32| (((n / 10 % 10) << 4) | (n % 10)) as u8;
    [
        two(number / 1_000_000),
        two(number / 10_000),
        two(number / 100),
        two(number),
    ]
}

/// The number of a code as the radio keeps it: its three digits count in eights.
pub(crate) fn code_number(code: u16) -> u16 {
    code / 100 * 64 + code / 10 % 10 * 8 + code % 10
}

pub(crate) fn code(number: u16, is_turned: bool) -> Tone {
    let code = number / 64 * 100 + number / 8 % 8 * 10 + number % 8;
    Tone::Dcs(code, is_turned)
}

pub(crate) fn tone(count: u8) -> Tone {
    match count {
        0 => Tone::Ctcss(LOWEST),
        OWN_TONE => Tone::Ctcss(885),
        _ => Tone::at(1, count - 1),
    }
}

pub(crate) fn tone_count(tone: u16) -> u8 {
    let place = TONES.iter().position(|t| *t == tone);
    place.map_or(0, |p| p as u8 + 1)
}

/// In steps of 100 Hz. Half a step more is meant where the last digit shows that one was cut off.
pub(crate) fn frequency(steps: u32) -> u32 {
    let half = if matches!(steps % 10, 2 | 7) { 50 } else { 0 };
    steps * 100 + half
}

const HALVES: Rows = Rows {
    first: 1,
    has_bits: false,
    name: 23,
    ways: (1, 2),
    powers: [Power::High, Power::Middle, Power::Middle, Power::Low],
    alphabet: b"",
};

const ONES: Rows = Rows {
    first: 0,
    has_bits: true,
    name: 19,
    ways: (2, 3),
    powers: [Power::High, Power::Middle, Power::Low, Power::Low],
    alphabet: b"ABCDEFGHIJKLMNOPQRSTUVWXYZ 1234567890-",
};

impl Rows {
    fn row(&self, number: usize) -> Range<usize> {
        let start = ROWS + (number - self.first) * ROW;
        start..start + ROW
    }

    fn name(&self) -> Range<usize> {
        self.name..self.name + 7
    }

    /// The byte with the marks of a channel, and how far they are from its lowest bit.
    fn marks(&self, number: usize) -> (usize, u8) {
        let place = number - self.first;
        match self.has_bits {
            true => (place / 8, (place % 8) as u8),
            false => (
                MARKS + place / 2,
                if place.is_multiple_of(2) { 0 } else { 4 },
            ),
        }
    }

    /// The marks of a channel as the AT-5888UV keeps them.
    fn marked(&self, memory: &[u8], number: usize) -> u8 {
        let (at, shift) = self.marks(number);
        if !self.has_bits {
            return memory[at] >> shift & 0x0f;
        }
        let has = |list: usize| memory[list + at] >> shift & 1 != 0;
        match (has(FREE_ONES), has(PASSED_ONES)) {
            (true, _) => FREE,
            (false, true) => PASSED,
            (false, false) => 0,
        }
    }

    fn mark(&self, memory: &mut [u8], number: usize, marks: u8) {
        let (at, shift) = self.marks(number);
        if !self.has_bits {
            memory[at] = memory[at] & !(0x0f << shift) | marks << shift;
            return;
        }
        for (list, is_on) in [(FREE_ONES, marks == FREE), (PASSED_ONES, marks != 0)] {
            let byte = &mut memory[list + at];
            *byte = *byte & !(1 << shift) | u8::from(is_on) << shift;
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![self.row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let (at, shift) = self.marks(number);
        match self.has_bits {
            true => vec![(FREE_ONES + at, 1 << shift), (PASSED_ONES + at, 1 << shift)],
            false => vec![(at, 0x0f << shift)],
        }
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let marks = self.marked(memory, number);
        if marks == FREE {
            return None;
        }
        let row = &memory[self.row(number)];
        let (below, above) = self.ways;
        let receive = frequency(digits(&row[..4])?);
        let distance = digits(&row[4..8]).map(|d| d * 100);
        let send = match row[WAY] & 3 {
            way if way == below => distance.and_then(|d| receive.checked_sub(d)),
            way if way == above => distance.and_then(|d| receive.checked_add(d)),
            _ => Some(receive),
        };
        let high = |bit: u8| u16::from(row[WIDTH] & bit != 0) << 8;
        let send_tone = match row[KINDS] & 3 {
            A_TONE => tone(row[SEND_TONE] & 0x3f),
            A_CODE => code(
                high(SENDS_HIGH) | u16::from(row[SEND_CODE]),
                row[WIDTH] & SENDS_TURNED != 0,
            ),
            _ => Tone::None,
        };
        // Only if it listens for one at all. The TH-9000D has no such switch.
        let opens = self.has_bits || matches!(row[OPENS] & 7, 1 | 3 | 4);
        let receive_tone = match row[KINDS] >> 2 & 3 {
            A_TONE if opens => tone(row[RECEIVE_TONE] & 0x3f),
            A_CODE if opens => code(
                high(HEARS_HIGH) | u16::from(row[RECEIVE_CODE]),
                row[WIDTH] & HEARS_TURNED != 0,
            ),
            _ => Tone::None,
        };
        let name = row[self.name()].iter().filter(|b| (32..127).contains(*b));
        let name: String = name.map(|b| char::from(*b)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send.filter(|_| row[WIDTH] & SILENT == 0),
            receive_tone,
            send_tone,
            power: self.powers[usize::from(row[WAY] >> 2 & 3)],
            wide: row[WIDTH] >> 2 & 3 != 2,
            scan: marks & (PASSED | PASSED_TOO) == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let Some(channel) = channel else {
            self.mark(memory, number, FREE);
            return;
        };
        if self.fits(channel).is_err() {
            return;
        }
        let passed = self.marked(memory, number) & PASSED_TOO;
        self.mark(
            memory,
            number,
            match (channel.scan, old.is_some()) {
                (true, _) => 0,
                (false, true) if passed != 0 => PASSED_TOO,
                (false, _) => PASSED,
            },
        );
        let name = self.name();
        let (below, above) = self.ways;
        let row = &mut memory[self.row(number)];
        let is_new = old.is_none();
        if is_new {
            row.fill(0);
            // Steps of 5 kHz.
            row[8] = 1;
        }
        let old = old.unwrap_or_default();
        row[..4].copy_from_slice(&digit_bytes(channel.receive / 100));
        let send = channel.send.unwrap_or(channel.receive);
        row[4..8].copy_from_slice(&digit_bytes(send.abs_diff(channel.receive) / 100));
        let way = match send {
            send if send < channel.receive => below,
            send if send > channel.receive => above,
            _ => 0,
        };
        row[WAY] = row[WAY] & !3 | way;
        let silent = if channel.send.is_none() { SILENT } else { 0 };
        row[WIDTH] = row[WIDTH] & !SILENT | silent;
        if is_new || channel.wide != old.wide {
            row[WIDTH] = row[WIDTH] & !(3 << 2) | if channel.wide { 0 } else { NARROW };
        }
        if is_new || channel.power != old.power {
            let powers = self.powers.iter();
            let power = powers
                .clone()
                .position(|p| *p == channel.power)
                .unwrap_or(0);
            row[WAY] = row[WAY] & !(3 << 2) | (power as u8) << 2;
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_new || tones != (old.send_tone, old.receive_tone) {
            let kind = |tone: Tone| match tone {
                Tone::None => 0,
                Tone::Ctcss(_) => A_TONE,
                Tone::Dcs(..) => A_CODE,
            };
            row[KINDS] = row[KINDS] & 0xf0 | kind(tones.1) << 2 | kind(tones.0);
            if !self.has_bits {
                row[OPENS] = row[OPENS] & !7 | u8::from(tones.1 != Tone::None);
            }
            for (tone, place, code_place, high, turned) in [
                (tones.0, SEND_TONE, SEND_CODE, SENDS_HIGH, SENDS_TURNED),
                (
                    tones.1,
                    RECEIVE_TONE,
                    RECEIVE_CODE,
                    HEARS_HIGH,
                    HEARS_TURNED,
                ),
            ] {
                row[WIDTH] &= !(high | turned);
                match tone {
                    Tone::None => {}
                    Tone::Ctcss(tone) => row[place] = row[place] & 0xc0 | tone_count(tone),
                    Tone::Dcs(code, is_turned) => {
                        let number = code_number(code);
                        row[code_place] = number as u8;
                        row[WIDTH] |= if number > 0xff { high } else { 0 };
                        row[WIDTH] |= if is_turned { turned } else { 0 };
                    }
                }
            }
        }
        if is_new || channel.name != old.name {
            let letters = format!("{:7}", channel.name);
            row[name].copy_from_slice(&letters.as_bytes()[..7]);
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        self.marked(memory, number) == FREE
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => tone == LOWEST || TONES.contains(&tone),
            _ => true,
        }
    }

    fn alphabet(&self) -> &'static [u8] {
        self.alphabet
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        // It keeps steps of 100 Hz, and knows the half one of the steps of 6.25 kHz.
        let is_kept = |f: u32| f.is_multiple_of(100) || frequency(f / 100) == f;
        let far = channel.send.map_or(0, |s| s.abs_diff(channel.receive));
        if !is_kept(channel.receive) || !far.is_multiple_of(100) {
            return Err("The radio keeps frequencies in steps of 100 Hz".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_and_its_marks() {
        let mut memory = vec![0xff; 0x8000];
        let channel = Channel {
            name: "RELAY 7".into(),
            receive: 439_006_250,
            send: Some(431_406_250),
            send_tone: Tone::Dcs(754, true),
            receive_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: false,
            scan: false,
        };
        HALVES.write(&mut memory, 4, Some(&channel));
        let row = &memory[HALVES.row(4)];
        assert_eq!(row[..8], [0x04, 0x39, 0x00, 0x62, 0, 0x07, 0x60, 0]);
        assert_eq!(row[WIDTH], SENDS_HIGH | SENDS_TURNED | NARROW);
        assert_eq!(row[WAY], 3 << 2 | 1);
        assert_eq!(row[KINDS], A_TONE << 2 | A_CODE);
        assert_eq!(
            (row[SEND_CODE], row[RECEIVE_TONE], row[OPENS]),
            (0xec, 9, 1)
        );
        // The fourth channel has the upper half of the second byte.
        assert_eq!(memory[MARKS + 1], 0x1f);
        assert_eq!(HALVES.channel(&memory, 4), Some(channel));
        HALVES.write(&mut memory, 4, None);
        assert!(HALVES.is_free(&memory, 4));

        // The other kind counts from nothing and has a bit in each of two lists.
        let channel = Channel {
            name: "DB0XY".into(),
            receive: 145_600_000,
            send: Some(145_000_000),
            power: Power::Low,
            wide: true,
            scan: false,
            ..Default::default()
        };
        ONES.write(&mut memory, 9, Some(&channel));
        let row = &memory[ONES.row(9)];
        assert_eq!(row[..8], [0x01, 0x45, 0x60, 0x00, 0, 0x00, 0x60, 0]);
        assert_eq!(row[WAY], 2 << 2 | 2);
        assert_eq!(&row[19..26], b"DB0XY  ");
        assert_eq!(
            (memory[FREE_ONES + 1], memory[PASSED_ONES + 1]),
            (0xfd, 0xff)
        );
        assert_eq!(ONES.channel(&memory, 9), Some(channel));
        ONES.write(&mut memory, 9, None);
        assert_eq!(memory[FREE_ONES + 1], 0xff);
    }
}
