// SPDX-License-Identifier: MPL-2.0

//! The Yaesu FT-50.
//!
//! It copies its memory when a key is pressed, in a few long pieces, and wants every byte alone. A channel has 16
//! bytes, and a byte elsewhere says whether it is there and whether the radio passes it when it scans. That byte is
//! there twice.

use std::ops::Range;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::vx::{self, distance, is_between, khz, khz_bytes};
use crate::yaesu::{Copied, Hand, Parts};

const NUMBERS: Range<usize> = 1..101;
const SIZE: usize = 3723;
const SUM: usize = SIZE - 1;
/// A byte for each channel, and the place where all of them are once more.
const MARKS: usize = 0x001a;
const MARKS_AGAIN: usize = 0x079c;
const THERE: u8 = 1;
const SHOWN: u8 = 2;
const PASSED: u8 = 4;
const ROWS: usize = 0x00aa;
const ROW: usize = 16;
/// Whether the name is shown.
const KIND: usize = 0;
const NAMED: u8 = 0x80;
/// Whether it sends with all its power, which of the lower ones it has, and the step in which it is tuned.
const POWER: usize = 1;
const FULL: u8 = 0x80;
const TWELVE: u8 = 2;
/// Where it sends, in the lowest two bits.
const WAY: usize = 2;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
/// What a new channel has in the other bits there.
const WAY_NEW: u8 = 0x20;
/// Which tone or code counts in the highest two bits, and the place of the tone in its list.
const TONE: usize = 3;
const CODE: usize = 4;
const RECEIVE: usize = 6;
const DISTANCE: usize = 9;
const NAME: Range<usize> = 12..16;
/// The lower powers, from the lowest one.
const POWERS: [Power; 3] = [Power::Low, Power::Low, Power::Middle];
/// The tones that it does not have.
const NO_TONES: [u16; 11] = [
    1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995, 2065, 2291, 2541,
];
/// Three of its letters are not in other alphabets, and the digits are there twice.
const LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ ()+-=*/???|0123456789";
const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ ()+-=*/|";
const SPACE: u8 = 36;

pub(crate) const FT50: Facts = Facts {
    model: "FT-50",
    numbers: NUMBERS,
    letters: 4,
    bands: &[
        (76_000_000, 200_000_000),
        (300_000_000, 540_000_000),
        (590_000_000, 999_000_000),
    ],
    can_only_listen: false,
    size: SIZE,
    read: &[0..SIZE],
    baud: 9600,
    layout: &Rows,
    speech: Speech::Copied(&Copied {
        model: b"",
        parts: Parts::Paced(&[10, 16, 112, 16, 16, 1776, 1776]),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold PTT and the knob",
            give: "Press PTT on the radio",
            take: "Press MONI on the radio so that it shows WAIT",
        },
    }),
    also: &[],
    name: Named::Nowhere,
    ..vx::FT1802
};

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + (number - 1) * ROW;
        start..start + ROW
    }

    fn tones() -> impl Iterator<Item = u16> {
        TONES.into_iter().filter(|t| !NO_TONES.contains(t))
    }

    fn sum_up(memory: &mut [u8]) {
        memory[SUM] = memory[..SUM].iter().fold(0, |sum, b| sum.wrapping_add(*b));
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let mark = number - 1;
        vec![
            Self::row(number),
            MARKS + mark..MARKS + mark + 1,
            MARKS_AGAIN + mark..MARKS_AGAIN + mark + 1,
        ]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = Some(distance(khz(&row[RECEIVE..])?)).filter(|f| *f > 0)?;
        let far = distance(khz(&row[DISTANCE..])?);
        let tone = Self::tones().nth(usize::from(row[TONE] & 0x3f));
        let tone = tone.map_or(Tone::None, Tone::Ctcss);
        let code = Tone::at(2, row[CODE] & 0x7f);
        let (send_tone, receive_tone) = match row[TONE] >> 6 {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            3 => (code, code),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter();
        let letters = letters.filter_map(|l| LETTERS.get(usize::from(*l & 0x7f)));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[WAY] & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: match row[POWER] & FULL {
                0 => POWERS[usize::from(row[POWER] >> 5 & 3).min(2)],
                _ => Power::High,
            },
            wide: true,
            scan: memory[MARKS + number - 1] & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let mark = MARKS + number - 1;
        let again = MARKS_AGAIN + number - 1;
        let Some(channel) = channel else {
            memory[mark] &= !THERE;
            memory[again] &= !THERE;
            Self::sum_up(memory);
            return;
        };
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[Self::row(number)];
        if is_new {
            row.fill(0);
            row[WAY] = WAY_NEW;
            row[POWER] = 2 << 5;
        }
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(channel.receive / 1000));
        if is_between(channel.receive) {
            row[POWER] = row[POWER] & !0x0f | TWELVE;
        } else if row[POWER] & 0x0f == TWELVE {
            row[POWER] &= !0x0f;
        }
        let send = channel.send.unwrap_or(channel.receive);
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        let far = send.abs_diff(channel.receive);
        row[DISTANCE..DISTANCE + 3].copy_from_slice(&khz_bytes(far / 1000));
        row[WAY] = row[WAY] & !3 | way;
        let tones = (channel.send_tone, channel.receive_tone);
        if is_new || tones != (old.send_tone, old.receive_tone) {
            let kind = match tones {
                (Tone::Ctcss(_), Tone::None) => 1,
                (Tone::Ctcss(_), _) => 2,
                (Tone::Dcs(..), _) => 3,
                (Tone::None, _) => 0,
            };
            let mut place = row[TONE] & 0x3f;
            match channel.send_tone {
                Tone::Ctcss(tone) => {
                    place = Self::tones().position(|t| t == tone).unwrap_or(0) as u8;
                }
                Tone::Dcs(..) => {
                    let code = channel.send_tone.place().map_or(0, |p| p.1);
                    row[CODE] = row[CODE] & 0x80 | code;
                }
                Tone::None => {}
            }
            row[TONE] = kind << 6 | place;
        }
        if is_new || channel.power != old.power {
            match channel.power {
                // The lower power that it had stays for later.
                Power::High => row[POWER] |= FULL,
                lower => {
                    let power = POWERS.iter().rposition(|p| *p == lower).unwrap_or(2);
                    row[POWER] = row[POWER] & 0x1f | (power as u8) << 5;
                }
            }
        }
        if is_new || channel.name != old.name {
            let name = channel.name.trim_end();
            row[NAME].fill(SPACE);
            for (to, letter) in row[NAME].iter_mut().zip(name.bytes()) {
                let letter = letter.to_ascii_uppercase();
                let at = LETTERS.iter().position(|s| *s == letter);
                *to = at.filter(|_| letter != b'?').map_or(SPACE, |a| a as u8);
            }
            row[KIND] = row[KIND] & !NAMED | if name.is_empty() { 0 } else { NAMED };
        }
        let passed = if channel.scan { 0 } else { PASSED };
        let shown = if is_new { SHOWN } else { 0 };
        for at in [mark, again] {
            memory[at] = memory[at] & !PASSED | THERE | shown | passed;
        }
        Self::sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[MARKS + number - 1] & THERE == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => !NO_TONES.contains(&tone),
            Tone::Dcs(_, is_turned) => !is_turned,
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let is_whole = |f: u32| distance(f / 1000) == f;
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        if !is_whole(channel.receive) || !is_whole(far) || far > 99_999_000 {
            return Err(
                "The radio only has frequencies in whole kHz or in steps of 6.25 kHz".into(),
            );
        }
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) | (Tone::Ctcss(_), Tone::None) => Ok(()),
            (send, receive) if send == receive => Ok(()),
            (Tone::None, _) => {
                Err("The radio cannot wait for a tone or a code that it does not send".into())
            }
            (Tone::Dcs(..), Tone::None) => {
                Err("The radio cannot send a code without waiting for it".into())
            }
            _ => Err(
                "The radio has one tone or one code for a channel, the same in both directions"
                    .into(),
            ),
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
            name: "DB0X".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: true,
            scan: false,
        };
        assert!(Rows.fits(&channel).is_ok());
        Rows.write(&mut memory, 3, Some(&channel));
        let row = &memory[Rows::row(3)];
        assert_eq!(
            row[..4],
            [NAMED, 1 << 5 | TWELVE, WAY_NEW | BELOW, 2 << 6 | 8]
        );
        assert_eq!(row[RECEIVE..NAME.start], [0x14, 0x56, 0x12, 0, 0x06, 0]);
        assert_eq!(row[NAME], [13, 11, 0, 33]);
        assert_eq!(memory[MARKS + 2], THERE | SHOWN | PASSED);
        assert_eq!(memory[MARKS_AGAIN + 2], memory[MARKS + 2]);
        assert_eq!(Rows.channel(&memory, 3), Some(channel.clone()));
        let sum = memory[..SUM]
            .iter()
            .fold(0u8, |sum, b| sum.wrapping_add(*b));
        assert_eq!(memory[SUM], sum);
        let full = Channel {
            power: Power::High,
            ..channel
        };
        Rows.write(&mut memory, 3, Some(&full));
        assert_eq!(memory[Rows::row(3)][POWER], FULL | 1 << 5 | TWELVE);
        Rows.write(&mut memory, 3, None);
        assert!(Rows.is_free(&memory, 3));
    }
}
