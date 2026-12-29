// SPDX-License-Identifier: MPL-2.0

//! AnyTone 5888UVIII, a radio for the car with three bands and 750 channels.
//!
//! It is spoken to like the first AT-5888UV, but a row of 32 bytes is laid out in another way: the frequency
//! has ten digits, and a byte for each channel elsewhere says whether it is there and whether it is passed.

use std::ops::Range;

use crate::at5888::{code, code_number, tone, tone_count};
use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};

const SIZE: usize = 0x8000;
const ROWS: usize = 0x2000;
const ROW: usize = 32;
/// What it says that it is stands here in its files.
pub(crate) const SAID: Range<usize> = 0x40..0x4e;
pub(crate) const NAME_SAID: &[u8] = b"588UVP";
/// One byte for each channel.
const MARKS: usize = 0x0100;
/// Only its left side can receive this channel.
const LEFT_ONLY: u8 = 0x80;
const FREE: u8 = 0x40;
const PASSED: u8 = 0x30;
const IS_PASSED: u8 = 0x10;
/// In no group of channels.
const ALONE: u8 = 10;
const OFFSET: usize = 5;
/// Whether it is silent, how wide it is, and four bits of its codes.
const WIDTH: usize = 9;
const SILENT: u8 = 0x01;
const NARROW: u8 = 2;
const SENDS_TURNED: u8 = 0x10;
const HEARS_TURNED: u8 = 0x20;
const SENDS_HIGH: u8 = 0x40;
const HEARS_HIGH: u8 = 0x80;
/// Where it sends, its power, and whether it is AM.
const WAY: usize = 10;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const IS_AM: u8 = 0x10;
const POWERS: [Power; 4] = [Power::High, Power::Middle, Power::Middle, Power::Low];
const KINDS: usize = 11;
const A_TONE: u8 = 1;
const A_CODE: u8 = 2;
const SEND_TONE: usize = 12;
const RECEIVE_TONE: usize = 13;
const SEND_CODE: usize = 14;
const RECEIVE_CODE: usize = 15;
/// In which of the four bands of its left side the channel lies.
const BAND: usize = 17;
/// What opens it: 0 any signal, 1 a tone or code, 2 a call alone, 3 and 4 both together.
const OPENS: usize = 18;
const NAME: Range<usize> = 23..30;
const LOWEST: u16 = 625;
const LEFT: [(u32, u32); 4] = [
    (108_000_000, 180_000_000),
    (220_000_000, 260_000_000),
    (350_000_000, 399_995_000),
    (400_000_000, 523_000_000),
];
const RIGHT: [(u32, u32); 2] = [(136_000_000, 174_000_000), (400_000_000, 523_000_000)];
/// The farthest that it can send from where it receives: six digits in steps of 100 Hz.
const FARTHEST: u32 = 99_999_900;

pub(crate) const AT5888UV3: Facts = Facts {
    maker: "AnyTone",
    model: "5888UVIII",
    numbers: 1..751,
    letters: 7,
    bands: &LEFT,
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    // What lies between is not asked for by anyone.
    read: &[
        0..0x0500,
        0x0540..0x08e0,
        0x1980..0x1fc0,
        0x2000..0x7f00,
        0x7f20..0x7f40,
        0x7f80..0x7f90,
        0x7fc0..0x7fd0,
    ],
    // Its maker does not write the beginning either.
    own: &[0..0x0100],
    settings: &[],
    baud: 9600,
    piece: 16,
    block: 16,
    layout: &Rows,
    speech: Speech::Plain(&["588UVP"]),
    has_middle: true,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

fn row(number: usize) -> Range<usize> {
    ROWS + (number - 1) * ROW..ROWS + number * ROW
}

/// Digits in halves of bytes, the first ones first. `None` if they are no digits.
fn digits(bytes: &[u8]) -> Option<u64> {
    bytes.iter().try_fold(0, |all, byte| {
        (byte >> 4 < 10 && byte & 15 < 10)
            .then(|| all * 100 + u64::from(byte >> 4) * 10 + u64::from(byte & 15))
    })
}

fn put_digits(to: &mut [u8], mut number: u64) {
    for byte in to.iter_mut().rev() {
        *byte = ((number / 10 % 10) << 4 | (number % 10)) as u8;
        number /= 100;
    }
}

struct Rows;

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![row(number), MARKS + number - 1..MARKS + number]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[row(number)];
        let receive = u32::try_from(digits(&row[..OFFSET])?).ok()?;
        let distance = digits(&row[OFFSET..8]).map(|d| d as u32 * 100);
        let send = match row[WAY] & 3 {
            BELOW => distance.and_then(|d| receive.checked_sub(d)),
            ABOVE => distance.and_then(|d| receive.checked_add(d)),
            3 => None,
            _ => Some(receive),
        };
        let one = |kind: u8, tone_at: usize, code_at: usize, high: u8, turned: u8| match kind & 3 {
            A_TONE => tone(row[tone_at] & 0x3f),
            A_CODE => code(
                u16::from(row[WIDTH] & high != 0) << 8 | u16::from(row[code_at]),
                row[WIDTH] & turned != 0,
            ),
            _ => Tone::None,
        };
        // Only if it listens for one at all.
        let receive_tone = match row[OPENS] & 7 {
            0 | 2 => Tone::None,
            _ => one(
                row[KINDS] >> 2,
                RECEIVE_TONE,
                RECEIVE_CODE,
                HEARS_HIGH,
                HEARS_TURNED,
            ),
        };
        let name = row[NAME].iter().filter(|b| (32..127).contains(*b));
        let name: String = name.map(|b| char::from(*b)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send.filter(|_| row[WIDTH] & SILENT == 0),
            receive_tone,
            send_tone: one(row[KINDS], SEND_TONE, SEND_CODE, SENDS_HIGH, SENDS_TURNED),
            power: POWERS[usize::from(row[WAY] >> 2 & 3)],
            wide: row[WIDTH] >> 2 & 3 != NARROW,
            scan: memory[MARKS + number - 1] & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let mark = MARKS + number - 1;
        let Some(channel) = channel else {
            memory[row(number)].fill(0);
            memory[mark] = memory[mark] & 0xb0 | FREE | ALONE;
            return;
        };
        if self.fits(channel).is_err() {
            return;
        }
        let old = self.channel(memory, number);
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[row(number)];
        if is_new {
            row.fill(0);
            // Steps of 5 kHz.
            row[8] = 1;
        }
        put_digits(&mut row[..OFFSET], u64::from(channel.receive));
        let send = channel.send.unwrap_or(channel.receive);
        put_digits(
            &mut row[OFFSET..8],
            u64::from(send.abs_diff(channel.receive) / 100),
        );
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        row[WAY] = row[WAY] & !3 | way;
        if is_new || channel.power != old.power {
            let power = POWERS.iter().position(|p| *p == channel.power).unwrap_or(0) as u8;
            row[WAY] = row[WAY] & !(3 << 2) | power << 2;
        }
        let silent = if channel.send.is_none() { SILENT } else { 0 };
        // A width between the two stays as it is on a wide channel.
        let width = match (channel.wide, row[WIDTH] >> 2 & 3) {
            (false, _) => NARROW,
            (true, NARROW) => 0,
            (true, width) => width,
        };
        row[WIDTH] = row[WIDTH] & 0x02 | width << 2 | silent;
        let kind = |tone: Tone| match tone {
            Tone::None => 0,
            Tone::Ctcss(_) => A_TONE,
            Tone::Dcs(..) => A_CODE,
        };
        row[KINDS] = row[KINDS] & 0xf0 | kind(channel.receive_tone) << 2 | kind(channel.send_tone);
        row[OPENS] = row[OPENS] & !7
            | match (channel.receive_tone, row[OPENS] & 7) {
                (Tone::None, 2..=4) => 2,
                (Tone::None, _) => 0,
                (_, opens @ 3..=4) => opens,
                _ => 1,
            };
        for (tone, tone_at, code_at, high, turned) in [
            (
                channel.send_tone,
                SEND_TONE,
                SEND_CODE,
                SENDS_HIGH,
                SENDS_TURNED,
            ),
            (
                channel.receive_tone,
                RECEIVE_TONE,
                RECEIVE_CODE,
                HEARS_HIGH,
                HEARS_TURNED,
            ),
        ] {
            match tone {
                Tone::None => {}
                Tone::Ctcss(tone) => row[tone_at] = row[tone_at] & 0xc0 | tone_count(tone),
                Tone::Dcs(code, is_turned) => {
                    let number = code_number(code);
                    row[code_at] = number as u8;
                    row[WIDTH] |= if number > 0xff { high } else { 0 };
                    row[WIDTH] |= if is_turned { turned } else { 0 };
                }
            }
        }
        let band = LEFT
            .iter()
            .position(|b| (b.0..=b.1).contains(&channel.receive));
        row[BAND] = row[BAND] & !3 | band.unwrap_or(0) as u8;
        let letters = channel.name.bytes().chain(std::iter::repeat(b' '));
        for (to, from) in row[NAME].iter_mut().zip(letters) {
            *to = from;
        }
        let is_am = row[WAY] & IS_AM != 0;
        let is_right = RIGHT.iter().any(|b| (b.0..=b.1).contains(&channel.receive));
        let left = if is_am || !is_right { LEFT_ONLY } else { 0 };
        let group = if is_new { ALONE } else { memory[mark] & 0x0f };
        let passed = match (channel.scan, memory[mark] & PASSED) {
            (true, _) => 0,
            (false, kept) if kept != 0 && !is_new => kept,
            (false, _) => IS_PASSED,
        };
        memory[mark] = left | passed | group;
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[MARKS + number - 1] & FREE != 0
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => tone == LOWEST || TONES.contains(&tone),
            _ => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let far = channel.send.map_or(0, |s| s.abs_diff(channel.receive));
        if !far.is_multiple_of(100) {
            return Err("The radio keeps the distance to where it sends in steps of 100 Hz".into());
        }
        if far > FARTHEST {
            return Err("The radio cannot send that far from where it receives".into());
        }
        Ok(())
    }

    fn alphabet(&self) -> &'static [u8] {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_with_ten_digits() {
        let mut memory = vec![0; SIZE];
        memory[MARKS..MARKS + 750].fill(FREE | ALONE);
        let mut channel = Channel {
            name: "RELAY-7".into(),
            receive: 223_506_250,
            send: Some(221_906_250),
            send_tone: Tone::Dcs(754, true),
            receive_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: false,
            scan: false,
        };
        assert!(Rows.is_free(&memory, 3));
        Rows.write(&mut memory, 3, Some(&channel));
        let at = ROWS + 2 * ROW;
        assert_eq!(
            memory[at..at + 8],
            [0x02, 0x23, 0x50, 0x62, 0x50, 0x01, 0x60, 0x00]
        );
        assert_eq!(
            memory[at + 8..at + 16],
            [1, 0x58, 0x0d, 0x06, 0, 9, 0xec, 0]
        );
        assert_eq!(memory[at + 17..at + 19], [1, 1]);
        assert_eq!(memory[at + 23..at + 30], *b"RELAY-7");
        assert_eq!(memory[MARKS + 2], LEFT_ONLY | IS_PASSED | ALONE);
        assert_eq!(Rows.channel(&memory, 3), Some(channel.clone()));
        channel.receive = 145_500_000;
        channel.send = None;
        channel.send_tone = Tone::None;
        channel.receive_tone = Tone::None;
        channel.scan = true;
        channel.wide = true;
        Rows.write(&mut memory, 3, Some(&channel));
        assert_eq!(memory[at + 9..at + 12], [0x01, 0x0c, 0]);
        assert_eq!(memory[at + 17..at + 19], [0, 0]);
        assert_eq!(memory[MARKS + 2], ALONE);
        assert_eq!(Rows.channel(&memory, 3), Some(channel));
        Rows.write(&mut memory, 3, None);
        assert!(Rows.is_free(&memory, 3));
        assert_eq!(memory[at..at + ROW], [0; ROW]);
    }
}
