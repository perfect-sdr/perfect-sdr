// SPDX-License-Identifier: MPL-2.0

//! The Yaesu FT-2900 and FT-1900 for the car.
//!
//! They copy their memory when a key is pressed: first ten bytes that say what they are, then the memory, and a byte
//! into which all of it is added. A channel has 20 bytes, and four bits elsewhere say whether it is there and
//! whether the radio passes it when it scans.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::vx::{self, distance, is_between, khz, khz_bytes};
use crate::yaesu::{Copied, Hand, Parts};

const NUMBERS: Range<usize> = 0..200;
const SIZE: usize = 8000;
/// Four bits for each channel, those of the even numbers in the lower half of a byte.
const MARKS: usize = 0x06e4;
const SHOWN: u8 = 1;
const THERE: u8 = 2;
const PASSED: u8 = 4;
const FIRST: u8 = 8;
const ROWS: usize = 0x0764;
const ROW: usize = 20;
const NARROW: u8 = 0x20;
/// The step in which it is tuned in the lowest three bits, and above them where it sends.
const STEP: usize = 1;
const TWELVE: u8 = 2;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const ELSEWHERE: u8 = 3;
const RECEIVE: usize = 2;
/// The power in the highest two bits, and in the lowest three which tones and codes count.
const KIND: usize = 5;
const NAME: Range<usize> = 6..12;
/// How far away it sends, or where.
const DISTANCE: usize = 12;
/// The places in the lists of tones and codes. The highest bit says that the other direction has another one.
const RECEIVE_TONE: usize = 15;
const RECEIVE_CODE: usize = 16;
const SEND_TONE: usize = 18;
const SEND_CODE: usize = 19;
const OTHER: u8 = 0x80;
const POWERS: [Power; 4] = [Power::Low, Power::Middle, Power::Middle, Power::High];
const LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-/?C[] _";
const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-/?[]_";
const SPACE: u8 = 36;
const END: u8 = 0xff;

pub(crate) const FT2900: Facts = Facts {
    model: "FT-2900R/1900R",
    numbers: NUMBERS,
    bands: &[(136_000_000, 174_000_000)],
    can_only_listen: false,
    size: SIZE,
    read: &[0..SIZE],
    baud: 19200,
    layout: &Rows,
    speech: Speech::Copied(&Copied {
        model: b"VC23\0\x02",
        parts: Parts::Apart(10, 32),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold LOW",
            give: "Press MHz on the radio",
            take: "Press D/MR on the radio so that it shows WAIT",
        },
    }),
    also: &["FT-2900E/1900E", "FT-2900R/1900R(TXMod)"],
    name: Named::Nowhere,
    ..vx::FT1802
};

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + number * ROW;
        start..start + ROW
    }

    /// The byte with the four bits of a channel, and how far they are shifted.
    fn marks(number: usize) -> (usize, u8) {
        (MARKS + number / 2, (number % 2 * 4) as u8)
    }

    fn mark(memory: &[u8], number: usize) -> u8 {
        let (at, shift) = Self::marks(number);
        memory[at] >> shift & 0x0f
    }

    fn tone(byte: u8) -> Tone {
        Tone::at(1, byte & !OTHER)
    }

    fn code(byte: u8) -> Tone {
        Tone::at(2, byte & !OTHER)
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
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let near = khz(&row[RECEIVE..])?;
        let receive = match row[STEP] & 7 {
            TWELVE => distance(near),
            _ => near * 1000,
        };
        let far = distance(khz(&row[DISTANCE..])?);
        let (send_tone, receive_tone) = match row[KIND] & 7 {
            1 => (Self::tone(row[SEND_TONE]), Tone::None),
            2 => (Self::tone(row[SEND_TONE]), Self::tone(row[RECEIVE_TONE])),
            3 => (Self::code(row[SEND_CODE]), Self::code(row[RECEIVE_CODE])),
            5 => (Self::code(row[SEND_CODE]), Tone::None),
            6 => (Self::tone(row[SEND_TONE]), Self::code(row[RECEIVE_CODE])),
            7 => (Self::code(row[SEND_CODE]), Self::tone(row[RECEIVE_TONE])),
            _ => (Tone::None, Tone::None),
        };
        let is_named = row[NAME.start] & 0x80 != 0;
        let letters = row[NAME].iter().take_while(|l| **l & 0x7f != 0x7f);
        let letters = letters.filter_map(|l| LETTERS.get(usize::from(*l & 0x7f)));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: if is_named {
                name.trim().into()
            } else {
                String::new()
            },
            receive,
            send: match row[STEP] >> 4 & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                ELSEWHERE => Some(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[KIND] >> 6)],
            wide: row[0] & NARROW == 0,
            scan: Self::mark(memory, number) & (PASSED | FIRST) == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let (at, shift) = Self::marks(number);
        let Some(channel) = channel else {
            memory[at] &= !(SHOWN << shift);
            return;
        };
        let is_new = Self::mark(memory, number) & THERE == 0;
        let is_first = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[Self::row(number)];
        if is_new || row[0] == END {
            row.fill(0);
        }
        row[0] = row[0] & !NARROW | if channel.wide { 0 } else { NARROW };
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(channel.receive / 1000));
        if is_between(channel.receive) {
            row[STEP] = row[STEP] & !7 | TWELVE;
        } else if row[STEP] & 7 == TWELVE {
            row[STEP] &= !7;
        }
        let send = channel.send.unwrap_or(channel.receive);
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        let far = send.abs_diff(channel.receive);
        row[DISTANCE..DISTANCE + 3].copy_from_slice(&khz_bytes(far / 1000));
        row[STEP] = row[STEP] & !0x30 | way << 4;
        let tones = (channel.send_tone, channel.receive_tone);
        if is_first || tones != (old.send_tone, old.receive_tone) {
            let place = |tone: Tone| tone.place().map_or(0, |p| p.1);
            for at in [RECEIVE_TONE, RECEIVE_CODE, SEND_TONE, SEND_CODE] {
                row[at] &= !OTHER;
            }
            let kind = match tones {
                (Tone::None, _) => 0,
                (Tone::Ctcss(_), Tone::None) => 1,
                (Tone::Ctcss(_), Tone::Ctcss(_)) => 2,
                (Tone::Dcs(..), Tone::Dcs(..)) => 3,
                (Tone::Dcs(..), Tone::None) => 5,
                (Tone::Ctcss(_), Tone::Dcs(..)) => 6,
                (Tone::Dcs(..), Tone::Ctcss(_)) => 7,
            };
            // Where one direction has none, it gets what the other one has, as the radio does it.
            let (send, receive) = match tones {
                (send, Tone::None) => (send, send),
                both => both,
            };
            for (tone, places) in [
                (send, [SEND_TONE, SEND_CODE]),
                (receive, [RECEIVE_TONE, RECEIVE_CODE]),
            ] {
                match tone {
                    Tone::Ctcss(_) => row[places[0]] = place(tone),
                    Tone::Dcs(..) => row[places[1]] = place(tone),
                    Tone::None => {}
                }
            }
            match tones {
                (Tone::Ctcss(a), Tone::Ctcss(b)) if a != b => row[SEND_TONE] |= OTHER,
                (Tone::Dcs(a, _), Tone::Dcs(b, _)) if a != b => row[SEND_CODE] |= OTHER,
                _ => {}
            }
            row[KIND] = row[KIND] & !7 | kind;
        }
        if is_first || channel.power != old.power {
            let power = POWERS
                .iter()
                .rposition(|p| *p == channel.power)
                .unwrap_or(3);
            row[KIND] = row[KIND] & 0x3f | (power as u8) << 6;
        }
        if is_first || channel.name != old.name {
            row[NAME].fill(END);
            if !channel.name.trim().is_empty() {
                row[NAME].fill(SPACE);
                for (to, letter) in row[NAME].iter_mut().zip(channel.name.bytes()) {
                    let letter = letter.to_ascii_uppercase();
                    let at = LETTERS.iter().position(|s| *s == letter);
                    *to = at.map_or(SPACE, |a| a as u8);
                }
                row[NAME.start] |= 0x80;
            }
        }
        let mark = if channel.scan { 0 } else { PASSED };
        memory[at] = memory[at] & !(0x0f << shift) | (SHOWN | THERE | mark) << shift;
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let mark = Self::mark(memory, number);
        mark & SHOWN == 0 || mark & THERE == 0 || memory[Self::row(number)][0] == END
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let is_whole = |f: u32| f.is_multiple_of(1000) || is_between(f);
        if !is_whole(channel.receive) || distance(far / 1000) != far {
            return Err(
                "The radio only has frequencies in whole kHz or in steps of 12.5 kHz".into(),
            );
        }
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::Ctcss(_) | Tone::Dcs(..)) => {
                Err("The radio cannot wait for a tone or a code that it does not send".into())
            }
            _ => Ok(()),
        }
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_and_its_marks() {
        let mut memory = vec![0; SIZE];
        let channel = Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Dcs(26, false),
            power: Power::Low,
            wide: false,
            scan: false,
        };
        assert!(Rows.fits(&channel).is_ok());
        Rows.write(&mut memory, 3, Some(&channel));
        let row = &memory[Rows::row(3)];
        assert_eq!(row[..6], [NARROW, BELOW << 4 | TWELVE, 0x14, 0x56, 0x12, 6]);
        assert_eq!(row[NAME], [13 | 0x80, 11, 0, 33, 34, SPACE]);
        assert_eq!(row[DISTANCE..DISTANCE + 3], [0, 0x06, 0]);
        assert_eq!((row[SEND_TONE], row[RECEIVE_CODE]), (8, 2));
        assert_eq!(memory[MARKS + 1], (SHOWN | THERE | PASSED) << 4);
        assert_eq!(Rows.channel(&memory, 3), Some(channel.clone()));
        let apart = Channel {
            receive_tone: Tone::Ctcss(1000),
            ..channel
        };
        Rows.write(&mut memory, 3, Some(&apart));
        assert_eq!(memory[Rows::row(3)][SEND_TONE], 8 | OTHER);
        assert_eq!(Rows.channel(&memory, 3), Some(apart));
        Rows.write(&mut memory, 3, None);
        assert!(Rows.is_free(&memory, 3));
        assert_eq!(memory[MARKS + 1], (THERE | PASSED) << 4);
    }
}
