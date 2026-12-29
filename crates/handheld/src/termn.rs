// SPDX-License-Identifier: MPL-2.0

//! AnyTone TERMN-8R and OBLTR-8R, two handhelds with 200 channels, and the AnyTone AT-5189 for the 4 m band.
//!
//! They are spoken to like the AnyTone radios for the car and keep their channels in the same rows of 32 bytes,
//! with some bits in other places. In the handhelds one bit elsewhere says that a channel is free and another
//! one that it is passed; the AT-5189 has a byte for each channel instead.

use std::ops::Range;

use crate::at5888::{code, code_number, digit_bytes, digits, frequency, tone, tone_count};
use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};

const SIZE: usize = 0x8000;
const COUNT: usize = 200;
const SMALL: usize = 0x4000;
const ROWS: usize = 0x2000;
const ROW: usize = 32;
/// One bit for each channel, the lowest one first.
const FREE: usize = 0x0100;
const PASSED: usize = 0x0120;
/// One byte for each channel of the AT-5189: all bits set if it is free, one of them if it is passed.
const MARKS: usize = 0x0100;
const NO_MARK: u8 = 0xff;
const NEW_MARK: u8 = 0xcf;
const IS_PASSED: u8 = 0x10;
/// What it says that it is stands here in its files.
pub(crate) const SAID: Range<usize> = 0x10..0x20;
const OFFSET: usize = 4;
/// Whether it is silent, how wide it is, and two bits of the code that it sends.
const WIDTH: usize = 9;
const SILENT: u8 = 0x01;
/// In both bytes: the code is upside down, and it is one of the higher ones.
const TURNED: u8 = 0x10;
const HIGH: u8 = 0x20;
/// Where it sends, its power, and two bits of the code that it needs.
const WAY: usize = 10;
const BELOW: u8 = 2;
const ABOVE: u8 = 3;
const POWERS: [Power; 4] = [Power::High, Power::Middle, Power::Low, Power::Low];
const KINDS: usize = 11;
const A_TONE: u8 = 1;
const A_CODE: u8 = 2;
const SEND_TONE: usize = 12;
const RECEIVE_TONE: usize = 13;
const SEND_CODE: usize = 14;
const RECEIVE_CODE: usize = 15;
const NAME: usize = 19;
/// The upper half is how much noise it lets through.
const SQUELCH: usize = 25;
/// Whether a tone or a code opens it.
const OPENS: usize = 27;
const LOWEST: u16 = 625;

pub(crate) const TERMN8R: Facts = Facts {
    maker: "AnyTone",
    model: "TERMN-8R",
    numbers: 0..COUNT,
    letters: 6,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 520_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    // Its maker does not write the beginning either.
    own: &[0..0x0100],
    settings: &[],
    baud: 9600,
    piece: 16,
    block: 16,
    layout: &HANDHELD,
    speech: Speech::Plain(&["TERMN8R"]),
    has_middle: true,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const OBLTR8R: Facts = Facts {
    model: "OBLTR-8R",
    speech: Speech::Plain(&["OBLTR8R"]),
    ..TERMN8R
};

/// The AnyTone AT-5189, a radio for the car between 66 and 88 MHz.
pub(crate) const AT5189: Facts = Facts {
    model: "AT-5189",
    numbers: 1..251,
    letters: 8,
    bands: &[(66_000_000, 88_000_000)],
    size: SMALL,
    read: &[0..SMALL],
    layout: &CAR,
    speech: Speech::Plain(&["QX-589"]),
    ..TERMN8R
};

/// Which of them a file is of.
pub(crate) fn told(file: &[u8]) -> Option<Family> {
    let said = file.get(SAID)?;
    let has = |name: &[u8]| said.windows(name.len()).any(|w| w == name);
    [
        (Family::Termn8r, &b"TERMN8R"[..]),
        (Family::Obltr8r, b"OBLTR8R"),
        (Family::At5189, b"QX-589"),
    ]
    .into_iter()
    .find_map(|(family, name)| has(name).then_some(family))
}

struct Rows {
    /// The number of the first channel.
    first: usize,
    /// Whether each channel has a byte that says if it is free or passed, instead of two bits.
    has_bytes: bool,
    letters: usize,
    /// Whether half a step of 100 Hz is meant where the last digit shows that one was cut off.
    has_halves: bool,
    /// What says in two bits that it is narrow.
    narrow: u8,
    /// What a row is filled with that is deleted.
    gone: u8,
    /// What a new row holds besides zeros.
    fresh: &'static [(usize, u8)],
}

const HANDHELD: Rows = Rows {
    first: 0,
    has_bytes: false,
    letters: 6,
    has_halves: true,
    narrow: 1,
    gone: 0xff,
    fresh: &[(SQUELCH, 3 << 4)],
};

const CAR: Rows = Rows {
    first: 1,
    has_bytes: true,
    letters: 8,
    has_halves: false,
    narrow: 2,
    gone: 0,
    // Steps of 8.33 kHz, and it shows how strong the signal is.
    fresh: &[(8, 2), (31, 1)],
};

fn row(number: usize) -> Range<usize> {
    ROWS + number * ROW..ROWS + (number + 1) * ROW
}

fn is(memory: &[u8], list: usize, number: usize) -> bool {
    memory[list + number / 8] >> (number % 8) & 1 != 0
}

fn set(memory: &mut [u8], list: usize, number: usize, is_on: bool) {
    let byte = &mut memory[list + number / 8];
    *byte = *byte & !(1 << (number % 8)) | u8::from(is_on) << (number % 8);
}

impl Rows {
    fn name(&self) -> Range<usize> {
        NAME..NAME + self.letters
    }

    fn is_passed(&self, memory: &[u8], place: usize) -> bool {
        match self.has_bytes {
            true => memory[MARKS + place] & IS_PASSED != 0,
            false => is(memory, PASSED, place),
        }
    }

    /// Notes that a channel is there, or that it is not, and whether it is passed.
    fn mark(&self, memory: &mut [u8], place: usize, is_there: bool, is_passed: bool) {
        if !self.has_bytes {
            set(memory, FREE, place, !is_there);
            set(memory, PASSED, place, is_passed);
            return;
        }
        let mark = &mut memory[MARKS + place];
        *mark = match (is_there, *mark) {
            (false, _) => NO_MARK,
            (true, NO_MARK) => NEW_MARK,
            (true, mark) => mark,
        };
        if is_there {
            *mark = *mark & !IS_PASSED | if is_passed { IS_PASSED } else { 0 };
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![row(number - self.first)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let place = number - self.first;
        if self.has_bytes {
            return vec![(MARKS + place, 0xff)];
        }
        let bit = 1 << (place % 8);
        vec![(FREE + place / 8, bit), (PASSED + place / 8, bit)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let place = number - self.first;
        let row = &memory[row(place)];
        let steps = digits(&row[..OFFSET])?;
        let receive = if self.has_halves {
            frequency(steps)
        } else {
            steps * 100
        };
        let distance = digits(&row[OFFSET..8]).map(|d| d * 100);
        let send = match row[WAY] & 3 {
            BELOW => distance.and_then(|d| receive.checked_sub(d)),
            ABOVE => distance.and_then(|d| receive.checked_add(d)),
            _ => Some(receive),
        };
        let one = |kind: u8, tone_at: usize, code_at: usize, bits: u8| match kind & 3 {
            A_TONE => tone(row[tone_at] & 0x3f),
            A_CODE => code(
                u16::from(bits & HIGH != 0) << 8 | u16::from(row[code_at]),
                bits & TURNED != 0,
            ),
            _ => Tone::None,
        };
        let name = row[self.name()].iter().filter(|b| (32..127).contains(*b));
        let name: String = name.map(|b| char::from(*b)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send.filter(|_| row[WIDTH] & SILENT == 0),
            receive_tone: one(row[KINDS] >> 2, RECEIVE_TONE, RECEIVE_CODE, row[WAY]),
            send_tone: one(row[KINDS], SEND_TONE, SEND_CODE, row[WIDTH]),
            power: POWERS[usize::from(row[WAY] >> 2 & 3)],
            wide: row[WIDTH] >> 2 & 3 != self.narrow,
            scan: !self.is_passed(memory, place),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let place = number - self.first;
        let Some(channel) = channel else {
            self.mark(memory, place, false, true);
            memory[row(place)].fill(self.gone);
            return;
        };
        if self.fits(channel).is_err() {
            return;
        }
        let was_free = self.is_free(memory, number);
        self.mark(memory, place, true, !channel.scan);
        let name = self.name();
        let row = &mut memory[row(place)];
        if was_free || row.iter().all(|b| *b == 0xff) {
            row.fill(0);
            for (at, value) in self.fresh {
                row[*at] = *value;
            }
        }
        row[..OFFSET].copy_from_slice(&digit_bytes(channel.receive / 100));
        let send = channel.send.unwrap_or(channel.receive);
        row[OFFSET..8].copy_from_slice(&digit_bytes(send.abs_diff(channel.receive) / 100));
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        let power = POWERS.iter().position(|p| *p == channel.power).unwrap_or(0) as u8;
        row[WAY] = row[WAY] & 0xc0 | power << 2 | way;
        let silent = if channel.send.is_none() { SILENT } else { 0 };
        // A width between the two stays as it is on a wide channel.
        let width = match (channel.wide, row[WIDTH] >> 2 & 3) {
            (false, _) => self.narrow,
            (true, width) if width == self.narrow => 0,
            (true, width) => width,
        };
        row[WIDTH] = row[WIDTH] & 0xc2 | width << 2 | silent;
        let kind = |tone: Tone| match tone {
            Tone::None => 0,
            Tone::Ctcss(_) => A_TONE,
            Tone::Dcs(..) => A_CODE,
        };
        row[KINDS] = row[KINDS] & 0xf0 | kind(channel.receive_tone) << 2 | kind(channel.send_tone);
        if !self.has_bytes {
            row[OPENS] = row[OPENS] & !1 | u8::from(channel.receive_tone != Tone::None);
        }
        for (tone, tone_at, code_at, bits) in [
            (channel.send_tone, SEND_TONE, SEND_CODE, WIDTH),
            (channel.receive_tone, RECEIVE_TONE, RECEIVE_CODE, WAY),
        ] {
            match tone {
                Tone::None => {}
                Tone::Ctcss(tone) => row[tone_at] = row[tone_at] & 0xc0 | tone_count(tone),
                Tone::Dcs(code, is_turned) => {
                    let number = code_number(code);
                    row[code_at] = number as u8;
                    row[bits] |= if number > 0xff { HIGH } else { 0 };
                    row[bits] |= if is_turned { TURNED } else { 0 };
                }
            }
        }
        let letters = channel.name.bytes().chain(std::iter::repeat(b' '));
        for (to, from) in row[name].iter_mut().zip(letters) {
            *to = from;
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let place = number - self.first;
        match self.has_bytes {
            true => memory[MARKS + place] == NO_MARK,
            false => is(memory, FREE, place),
        }
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => tone == LOWEST || TONES.contains(&tone),
            _ => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        // It keeps steps of 100 Hz, and the handhelds know the half one of the steps of 6.25 kHz.
        let is_kept =
            |f: u32| f.is_multiple_of(100) || (self.has_halves && frequency(f / 100) == f);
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
    fn a_row_with_its_two_bits() {
        let mut memory = vec![0xff; SIZE];
        let mut channel = Channel {
            name: "Relay7".into(),
            receive: 439_006_250,
            send: Some(431_406_250),
            send_tone: Tone::Dcs(754, true),
            receive_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: false,
            scan: false,
        };
        assert!(HANDHELD.is_free(&memory, 10));
        HANDHELD.write(&mut memory, 10, Some(&channel));
        let at = ROWS + 10 * ROW;
        assert_eq!(
            memory[at..at + 8],
            [0x04, 0x39, 0x00, 0x62, 0, 0x07, 0x60, 0]
        );
        assert_eq!(
            memory[at + 8..at + 16],
            [0, 0x34, 0x0a, 0x06, 0, 9, 0xec, 0]
        );
        assert_eq!(memory[at + 19..at + 28], *b"Relay7\x30\0\x01");
        assert_eq!((memory[FREE + 1], memory[PASSED + 1]), (0xfb, 0xff));
        assert_eq!(HANDHELD.channel(&memory, 10), Some(channel.clone()));
        channel.send = None;
        channel.receive_tone = Tone::Dcs(23, false);
        channel.send_tone = Tone::None;
        channel.scan = true;
        channel.wide = true;
        channel.power = Power::High;
        HANDHELD.write(&mut memory, 10, Some(&channel));
        assert_eq!(memory[at + 8..at + 12], [0, 0x01, 0x00, 0x08]);
        assert_eq!(memory[at + 15], 0o23);
        assert_eq!((memory[FREE + 1], memory[PASSED + 1]), (0xfb, 0xfb));
        assert_eq!(HANDHELD.channel(&memory, 10), Some(channel));
        HANDHELD.write(&mut memory, 10, None);
        assert!(HANDHELD.is_free(&memory, 10));
        assert_eq!(memory[PASSED + 1], 0xff);
    }

    #[test]
    fn a_row_with_a_byte_of_its_own() {
        let mut memory = vec![0; SMALL];
        memory[MARKS..MARKS + 0x100].fill(NO_MARK);
        let mut channel = Channel {
            name: "Four m 1".into(),
            receive: 70_450_000,
            send: Some(70_450_000),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Dcs(23, true),
            power: Power::Middle,
            wide: false,
            scan: false,
        };
        assert!(CAR.is_free(&memory, 2));
        CAR.write(&mut memory, 2, Some(&channel));
        let at = ROWS + ROW;
        assert_eq!(memory[at..at + 9], [0, 0x70, 0x45, 0, 0, 0, 0, 0, 2]);
        assert_eq!(memory[at + 9..at + 16], [0x08, 0x14, 0x09, 9, 0, 0, 0o23]);
        assert_eq!(memory[at + 19..at + 27], *b"Four m 1");
        assert_eq!((memory[at + 31], memory[MARKS + 1]), (1, 0xdf));
        assert_eq!(CAR.channel(&memory, 2), Some(channel.clone()));
        channel.scan = true;
        channel.wide = true;
        CAR.write(&mut memory, 2, Some(&channel));
        assert_eq!((memory[at + 9], memory[MARKS + 1]), (0, 0xcf));
        assert_eq!(CAR.channel(&memory, 2), Some(channel));
        CAR.write(&mut memory, 2, None);
        assert!(CAR.is_free(&memory, 2));
        assert_eq!(memory[at..at + ROW], [0; ROW]);
    }
}
