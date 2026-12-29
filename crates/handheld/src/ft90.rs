// SPDX-License-Identifier: MPL-2.0

//! The Yaesu FT-90 for the car.
//!
//! It copies its memory when a key is pressed, in pieces of different lengths, each with its number before it and
//! its sum behind it. A channel has 20 bytes, and a bit elsewhere says whether it is there.

use std::ops::Range;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::vx;
use crate::yaesu::{Copied, Hand, Parts};

const NUMBERS: Range<usize> = 1..181;
const SIZE: usize = 4063;
/// A bit for each channel.
const THERE: usize = 0x00eb;
const ROWS: usize = 0x0102;
const ROW: usize = 20;
/// Whether it is FM in the highest two bits, a bit for 70 cm, and the step in which it is tuned.
const KIND: usize = 0;
const FM: u8 = 0x40;
const HIGH_BAND: u8 = 0x20;
const TWELVE: u8 = 2;
/// The power in the bits 2 and 3, where it sends below them, and one more bit for 70 cm.
const WAY: usize = 1;
const HIGH_BAND_TOO: u8 = 0x10;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const ELSEWHERE: u8 = 3;
/// Whether the scan passes it, whether its name is shown, a bit for above 810 MHz, and which tone or code counts.
const SQUELCH: usize = 2;
const PASSED: u8 = 0x80;
const NAMED: u8 = 0x40;
const HIGHEST_BAND: u8 = 0x10;
const RECEIVE: Range<usize> = 3..7;
/// How far away it sends, or where.
const DISTANCE: Range<usize> = 7..11;
/// The place of the tone in its list in the lowest six bits. The highest bit says that the radio makes a name.
const TONE: usize = 11;
const OWN_NAME: u8 = 0x80;
const CODE: usize = 12;
const NAME: Range<usize> = 13..20;
/// What stands where there is no name.
const NO_NAME: [u8; 7] = [0x80, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
const POWERS: [Power; 4] = [Power::High, Power::Middle, Power::Middle, Power::Low];
/// The tones that it does not have.
const NO_TONES: [u16; 3] = [1655, 1713, 1773];
const LENGTHS: &[usize] = &[
    2, 232, 24, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200, 200,
    200, 200, 205,
];

pub(crate) const FT90: Facts = Facts {
    model: "FT-90",
    numbers: NUMBERS,
    letters: 7,
    bands: &[
        (100_000_000, 230_000_000),
        (300_000_000, 530_000_000),
        (810_000_000, 999_975_000),
    ],
    is_coarse: false,
    can_only_listen: false,
    size: SIZE,
    read: &[0..SIZE],
    baud: 9600,
    layout: &Rows,
    speech: Speech::Copied(&Copied {
        model: b"\x8e\xf6",
        parts: Parts::Numbered(LENGTHS),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold ACC on its microphone, so that it shows CLONE. Then plug the cable in where the microphone was",
            give: "Press SET on the radio",
            take: "Press DISP/SS on the radio so that it shows R",
        },
    }),
    has_small_letters: true,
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

    fn there(number: usize) -> (usize, u8) {
        (THERE + (number - 1) / 8, 1 << ((number - 1) % 8))
    }

    fn tones() -> impl Iterator<Item = u16> {
        TONES.into_iter().filter(|t| !NO_TONES.contains(t))
    }

    fn number(bytes: &[u8]) -> u32 {
        bytes.iter().fold(0, |sum, b| sum << 8 | u32::from(*b))
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![Self::there(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = Self::number(&row[RECEIVE]).checked_mul(10)?;
        let far = Self::number(&row[DISTANCE]).checked_mul(10)?;
        let tone = Self::tones().nth(usize::from(row[TONE] & 0x3f));
        let tone = tone.map_or(Tone::None, Tone::Ctcss);
        let code = Tone::at(2, row[CODE] & 0x7f);
        let (send_tone, receive_tone) = match row[SQUELCH] & 7 {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            4 => (code, code),
            _ => (Tone::None, Tone::None),
        };
        let is_text = row[NAME].iter().all(|l| (0x20..0x7f).contains(l));
        let name: String = row[NAME].iter().map(|l| char::from(*l)).collect();
        Some(Channel {
            name: if is_text {
                name.trim_end().into()
            } else {
                String::new()
            },
            receive,
            send: match row[WAY] & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                ELSEWHERE => Some(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[WAY] >> 2 & 3)],
            wide: true,
            scan: row[SQUELCH] & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let (at, bit) = Self::there(number);
        let Some(channel) = channel else {
            memory[at] &= !bit;
            return;
        };
        memory[at] |= bit;
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[Self::row(number)];
        if is_new {
            row.fill(0);
            row[KIND] = FM | TWELVE;
        }
        row[RECEIVE].copy_from_slice(&(channel.receive / 10).to_be_bytes());
        let high = if channel.receive > 300_000_000 {
            0xff
        } else {
            0
        };
        let highest = if channel.receive > 810_000_000 {
            0xff
        } else {
            0
        };
        row[KIND] = row[KIND] & !HIGH_BAND | high & HIGH_BAND;
        row[WAY] = row[WAY] & !HIGH_BAND_TOO | high & HIGH_BAND_TOO;
        row[SQUELCH] = row[SQUELCH] & !HIGHEST_BAND | highest & HIGHEST_BAND;
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let (way, far) = match send {
            send if far > 99_990_000 => (ELSEWHERE, send),
            send if send < channel.receive => (BELOW, far),
            send if send > channel.receive => (ABOVE, far),
            _ => (0, 0),
        };
        if way != 0 || row[WAY] & 3 != 0 {
            row[DISTANCE].copy_from_slice(&(far / 10).to_be_bytes());
        }
        row[WAY] = row[WAY] & !3 | way;
        let tones = (channel.send_tone, channel.receive_tone);
        if is_new || tones != (old.send_tone, old.receive_tone) {
            let kind = match tones {
                (Tone::Ctcss(_), Tone::None) => 1,
                (Tone::Ctcss(_), _) => 2,
                (Tone::Dcs(..), _) => 4,
                (Tone::None, _) => 0,
            };
            match channel.send_tone {
                Tone::Ctcss(tone) => {
                    let place = Self::tones().position(|t| t == tone).unwrap_or(0);
                    row[TONE] = row[TONE] & !0x3f | place as u8;
                }
                Tone::Dcs(..) => {
                    let place = channel.send_tone.place().map_or(0, |p| p.1);
                    row[CODE] = row[CODE] & 0x80 | place;
                }
                Tone::None => {}
            }
            row[SQUELCH] = row[SQUELCH] & !7 | kind;
        }
        if is_new || channel.power != old.power {
            let power = POWERS.iter().position(|p| *p == channel.power);
            row[WAY] = row[WAY] & !0x0c | (power.unwrap_or(0) as u8) << 2;
        }
        if is_new || channel.scan != old.scan {
            row[SQUELCH] = row[SQUELCH] & !PASSED | if channel.scan { 0 } else { PASSED };
        }
        if is_new || channel.name != old.name {
            let name = channel.name.trim_end();
            if name.is_empty() {
                row[NAME].copy_from_slice(&NO_NAME);
                row[SQUELCH] &= !NAMED;
            } else {
                row[NAME].fill(b' ');
                for (to, letter) in row[NAME].iter_mut().zip(name.bytes()) {
                    *to = if (0x20..0x7f).contains(&letter) {
                        letter
                    } else {
                        b' '
                    };
                }
                row[SQUELCH] |= NAMED;
                row[TONE] &= !OWN_NAME;
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let (at, bit) = Self::there(number);
        memory[at] & bit == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => !NO_TONES.contains(&tone),
            Tone::Dcs(_, is_turned) => !is_turned,
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_and_its_bit() {
        let mut memory = vec![0; SIZE];
        let channel = Channel {
            name: "Db0xy".into(),
            receive: 438_612_500,
            send: Some(431_012_500),
            send_tone: Tone::Ctcss(1799),
            receive_tone: Tone::Ctcss(1799),
            power: Power::Low,
            wide: true,
            scan: false,
        };
        assert!(Rows.fits(&channel).is_ok());
        Rows.write(&mut memory, 10, Some(&channel));
        let row = &memory[Rows::row(10)];
        assert_eq!(
            row[..3],
            [
                FM | HIGH_BAND | TWELVE,
                HIGH_BAND_TOO | 3 << 2 | BELOW,
                PASSED | NAMED | 2
            ]
        );
        assert_eq!(row[RECEIVE], 43_861_250u32.to_be_bytes());
        assert_eq!(row[DISTANCE], 760_000u32.to_be_bytes());
        // Three tones below this one are not there.
        assert_eq!((row[TONE], &row[NAME]), (30, &b"Db0xy  "[..]));
        assert_eq!(memory[THERE + 1], 2);
        assert_eq!(Rows.channel(&memory, 10), Some(channel.clone()));
        assert!(!Rows.knows(Tone::Ctcss(1713)));
        assert_eq!(LENGTHS.iter().sum::<usize>(), SIZE);
        Rows.write(&mut memory, 10, None);
        assert!(Rows.is_free(&memory, 10));
    }
}
