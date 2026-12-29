// SPDX-License-Identifier: MPL-2.0

//! The AnyTone AT-5888UV for the car, which Intek, Polmar and Powerwerx sell as their own.
//!
//! It is spoken to like the AT-778UV. A channel has 32 bytes, and half a byte elsewhere says whether it is there
//! and whether the radio passes it when it scans.

use std::ops::Range;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};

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
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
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
const NAME: Range<usize> = 23..30;
const LOWEST: u16 = 625;
/// A tone of its own, which is kept elsewhere.
const OWN_TONE: u8 = 51;
const POWERS: [Power; 4] = [Power::High, Power::Middle, Power::Middle, Power::Low];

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
    layout: &Rows,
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

struct Rows;

/// Eight digits, the first ones first. `None` if they are no digits.
fn digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0u32, |number, byte| {
        let (high, low) = (u32::from(byte >> 4), u32::from(byte & 0x0f));
        (high < 10 && low < 10).then(|| number * 100 + high * 10 + low)
    })
}

fn digit_bytes(number: u32) -> [u8; 4] {
    let two = |n: u32| (((n / 10 % 10) << 4) | (n % 10)) as u8;
    [
        two(number / 1_000_000),
        two(number / 10_000),
        two(number / 100),
        two(number),
    ]
}

/// The number of a code as the radio keeps it: its three digits count in eights.
fn code_number(code: u16) -> u16 {
    code / 100 * 64 + code / 10 % 10 * 8 + code % 10
}

fn code(number: u16, is_turned: bool) -> Tone {
    let code = number / 64 * 100 + number / 8 % 8 * 10 + number % 8;
    Tone::Dcs(code, is_turned)
}

fn tone(count: u8) -> Tone {
    match count {
        0 => Tone::Ctcss(LOWEST),
        OWN_TONE => Tone::Ctcss(885),
        _ => Tone::at(1, count - 1),
    }
}

fn tone_count(tone: u16) -> u8 {
    let place = TONES.iter().position(|t| *t == tone);
    place.map_or(0, |p| p as u8 + 1)
}

/// In steps of 100 Hz. Half a step more is meant where the last digit shows that one was cut off.
fn frequency(steps: u32) -> u32 {
    let half = if matches!(steps % 10, 2 | 7) { 50 } else { 0 };
    steps * 100 + half
}

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + (number - NUMBERS.start) * ROW;
        start..start + ROW
    }

    /// The byte with the marks of a channel, and how far they are from its lowest bit.
    fn marks(number: usize) -> (usize, u8) {
        let place = number - NUMBERS.start;
        (
            MARKS + place / 2,
            if place.is_multiple_of(2) { 0 } else { 4 },
        )
    }

    fn marked(memory: &[u8], number: usize) -> u8 {
        let (at, shift) = Self::marks(number);
        memory[at] >> shift & 0x0f
    }

    fn mark(memory: &mut [u8], number: usize, marks: u8) {
        let (at, shift) = Self::marks(number);
        memory[at] = memory[at] & !(0x0f << shift) | marks << shift;
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let (at, shift) = Self::marks(number);
        vec![(at, 0x0f << shift)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let marks = Self::marked(memory, number);
        if marks == FREE {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = frequency(digits(&row[..4])?);
        let distance = digits(&row[4..8]).map(|d| d * 100);
        let send = match row[WAY] & 3 {
            BELOW => distance.and_then(|d| receive.checked_sub(d)),
            ABOVE => distance.and_then(|d| receive.checked_add(d)),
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
        // Only if it listens for one at all.
        let opens = matches!(row[OPENS] & 7, 1 | 3 | 4);
        let receive_tone = match row[KINDS] >> 2 & 3 {
            A_TONE if opens => tone(row[RECEIVE_TONE] & 0x3f),
            A_CODE if opens => code(
                high(HEARS_HIGH) | u16::from(row[RECEIVE_CODE]),
                row[WIDTH] & HEARS_TURNED != 0,
            ),
            _ => Tone::None,
        };
        let name = row[NAME].iter().filter(|b| (32..127).contains(*b));
        let name: String = name.map(|b| char::from(*b)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send.filter(|_| row[WIDTH] & SILENT == 0),
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[WAY] >> 2 & 3)],
            wide: row[WIDTH] >> 2 & 3 != 2,
            scan: marks & (PASSED | PASSED_TOO) == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let Some(channel) = channel else {
            Self::mark(memory, number, FREE);
            return;
        };
        if self.fits(channel).is_err() {
            return;
        }
        let passed = Self::marked(memory, number) & PASSED_TOO;
        Self::mark(
            memory,
            number,
            match (channel.scan, old.is_some()) {
                (true, _) => 0,
                (false, true) if passed != 0 => PASSED_TOO,
                (false, _) => PASSED,
            },
        );
        let row = &mut memory[Self::row(number)];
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
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        row[WAY] = row[WAY] & !3 | way;
        let silent = if channel.send.is_none() { SILENT } else { 0 };
        row[WIDTH] = row[WIDTH] & !SILENT | silent;
        if is_new || channel.wide != old.wide {
            row[WIDTH] = row[WIDTH] & !(3 << 2) | if channel.wide { 0 } else { NARROW };
        }
        if is_new || channel.power != old.power {
            let power = POWERS.iter().position(|p| *p == channel.power).unwrap_or(0);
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
            row[OPENS] = row[OPENS] & !7 | u8::from(tones.1 != Tone::None);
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
            let name = format!("{:7}", channel.name);
            row[NAME].copy_from_slice(&name.as_bytes()[..7]);
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        Self::marked(memory, number) == FREE
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => tone == LOWEST || TONES.contains(&tone),
            _ => true,
        }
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
        Rows.write(&mut memory, 4, Some(&channel));
        let row = &memory[Rows::row(4)];
        assert_eq!(row[..8], [0x04, 0x39, 0x00, 0x62, 0, 0x07, 0x60, 0]);
        assert_eq!(row[WIDTH], SENDS_HIGH | SENDS_TURNED | NARROW);
        assert_eq!(row[WAY], 3 << 2 | BELOW);
        assert_eq!(row[KINDS], A_TONE << 2 | A_CODE);
        assert_eq!(
            (row[SEND_CODE], row[RECEIVE_TONE], row[OPENS]),
            (0xec, 9, 1)
        );
        // The fourth channel has the upper half of the second byte.
        assert_eq!(memory[MARKS + 1], 0x1f);
        assert_eq!(Rows.channel(&memory, 4), Some(channel));
        Rows.write(&mut memory, 4, None);
        assert!(Rows.is_free(&memory, 4));
    }
}
