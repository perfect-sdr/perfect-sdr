// SPDX-License-Identifier: MPL-2.0

//! Older Icom radios, which keep their frequencies as digits.
//!
//! They give and take their memory like the newer ones. A channel has 8 bytes, and a byte elsewhere says whether it
//! is there, where it sends and which tone counts.

use std::ops::Range;

use crate::channel::{Channel, Tone};
use crate::family::{Facts, Layout, Speech};
use crate::icom::{Cloned, IC_V80};
use crate::vx::{distance, is_between, khz, khz_bytes};

const ROW: usize = 8;
const FREE: u8 = 0x80;
const BELOW: u8 = 2;
const ABOVE: u8 = 3;
const SENT: u8 = 2;
const NEEDED: u8 = 3;
const ONE_TONE: &str = "The radio has one tone for a channel, the same in both directions";

/// Where one of them has what. Its frequency is five digits of 10 kHz and half a byte that counts steps of 500 Hz.
pub(crate) struct Old {
    first: usize,
    marks: usize,
    /// How far the bits that say which tone counts, and those that say where it sends, are shifted.
    tones: u8,
    way: u8,
    /// The bit that says that the scan passes it.
    passed: u8,
    /// Whether the distance has two bytes that count steps of 10 kHz, and not three like the frequency.
    is_short: bool,
    /// Where the names are, of four letters each.
    names: Option<usize>,
}

const LETTERS: usize = 4;
const DISTANCE: usize = 3;
const SEND_TONE: usize = 6;
const RECEIVE_TONE: usize = 7;
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789";

const fn cloned(model: [u8; 4], size: usize) -> Cloned {
    Cloned {
        model,
        last: b"Icom Inc.",
        parts: match size {
            0x03b0 => &[(0, 0x03b0, 16)],
            0x07b0 => &[(0, 0x07b0, 16)],
            _ => &[(0, 0x07c0, 16)],
        },
        asks_twice: false,
        is_fast: false,
        is_raw: false,
        names_itself: false,
        is_exact: false,
    }
}

pub(crate) const IC_T7H: Facts = Facts {
    model: "IC-T7H",
    numbers: 1..61,
    letters: 0,
    bands: &[(118_000_000, 174_000_000), (400_000_000, 470_000_000)],
    has_power: false,
    can_only_listen: false,
    size: 0x03b0,
    read: &[0..0x03b0],
    layout: &Old {
        first: 1,
        marks: 0x0270,
        tones: 5,
        way: 3,
        passed: 2,
        is_short: true,
        names: None,
    },
    speech: Speech::Icom(&cloned([0x18, 0x10, 0, 1], 0x03b0)),
    has_middle: false,
    ..IC_V80
};

pub(crate) const IC_T8A: Facts = Facts {
    model: "IC-T8A",
    numbers: 0..100,
    letters: LETTERS,
    bands: &[
        (50_000_000, 54_000_000),
        (118_000_000, 174_000_000),
        (400_000_000, 470_000_000),
    ],
    size: 0x07b0,
    read: &[0..0x07b0],
    layout: &Old {
        first: 0,
        marks: 0x0600,
        tones: 4,
        way: 2,
        passed: 0x40,
        is_short: false,
        names: Some(0x0400),
    },
    speech: Speech::Icom(&cloned([0x19, 3, 0, 1], 0x07b0)),
    ..IC_T7H
};

/// Five digits of 10 kHz and half a byte of steps of 500 Hz.
fn fine(bytes: &[u8]) -> Option<u32> {
    let steps = u32::from(bytes[2] & 0x0f);
    let coarse = khz(&[bytes[0], bytes[1], bytes[2] & 0xf0])?;
    Some(coarse * 1000 + steps * 500)
}

fn fine_bytes(frequency: u32) -> [u8; 3] {
    let mut bytes = khz_bytes(frequency / 10_000 * 10);
    bytes[2] |= (frequency % 10_000 / 500) as u8;
    bytes
}

/// Whether a frequency can be written like that.
fn is_fine(frequency: u32) -> bool {
    frequency.is_multiple_of(500) && frequency % 10_000 / 500 < 16
}

/// The tone in a place that is counted from one.
fn tone(place: u8) -> Tone {
    Tone::at(1, place.wrapping_sub(1))
}

/// What a channel says about its tones: `None` if the radio cannot have that.
fn squelch(channel: &Channel) -> Option<(u8, Tone)> {
    match (channel.send_tone, channel.receive_tone) {
        (Tone::None, Tone::None) => Some((0, Tone::None)),
        (tone @ Tone::Ctcss(_), Tone::None) => Some((SENT, tone)),
        (send @ Tone::Ctcss(_), receive) if send == receive => Some((NEEDED, send)),
        _ => None,
    }
}

impl Old {
    fn row(&self, number: usize) -> Range<usize> {
        let start = (number - self.first) * ROW;
        start..start + ROW
    }

    fn mark(&self, number: usize) -> usize {
        self.marks + number - self.first
    }

    fn name(&self, number: usize) -> Option<Range<usize>> {
        let start = self.names? + (number - self.first) * LETTERS;
        Some(start..start + LETTERS)
    }
}

impl Layout for Old {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let mark = self.mark(number);
        let mut places = vec![self.row(number), mark..mark + 1];
        places.extend(self.name(number));
        places
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = memory[self.mark(number)];
        if mark & FREE != 0 {
            return None;
        }
        let row = &memory[self.row(number)];
        let receive = fine(row)?;
        let far = match self.is_short {
            true => khz(&[0, row[DISTANCE], row[DISTANCE + 1]])? * 10_000,
            false => fine(&row[DISTANCE..])?,
        };
        let (send_tone, receive_tone) = match mark >> self.tones & 3 {
            SENT => (tone(row[SEND_TONE]), Tone::None),
            NEEDED => (tone(row[RECEIVE_TONE]), tone(row[RECEIVE_TONE])),
            _ => (Tone::None, Tone::None),
        };
        let name = self.name(number).map(|n| &memory[n]);
        let letters = name.into_iter().flatten();
        let letters = letters.take_while(|l| (0x20..0x7f).contains(*l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match mark >> self.way & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            wide: true,
            scan: mark & self.passed == 0,
            ..Channel::default()
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let at = self.mark(number);
        let Some(channel) = channel else {
            memory[at] |= FREE;
            return;
        };
        let is_new = memory[at] & FREE != 0;
        let row = &mut memory[self.row(number)];
        if is_new {
            row.fill(0);
            // The first tone of the list, as an empty row of the radio has it.
            row[SEND_TONE] = 1;
            row[RECEIVE_TONE] = 1;
        }
        row[..3].copy_from_slice(&fine_bytes(channel.receive));
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        match self.is_short {
            true => row[DISTANCE..DISTANCE + 2].copy_from_slice(&khz_bytes(far / 10_000)[1..]),
            false => row[DISTANCE..DISTANCE + 3].copy_from_slice(&fine_bytes(far)),
        }
        let (kind, tone) = squelch(channel).unwrap_or((0, Tone::None));
        if let Ok((1, place)) = tone.place() {
            let to = if kind == NEEDED {
                RECEIVE_TONE
            } else {
                SEND_TONE
            };
            row[to] = place + 1;
        }
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        let ours = FREE | 3 << self.tones | 3 << self.way | self.passed;
        let passed = if channel.scan { 0 } else { self.passed };
        let kept = if is_new { 0 } else { memory[at] & !ours };
        memory[at] = kept | kind << self.tones | way << self.way | passed;
        if let Some(place) = self.name(number) {
            let name = channel.name.trim_end();
            let to = &mut memory[place];
            to.fill(if name.is_empty() { 0xff } else { b' ' });
            for (to, letter) in to.iter_mut().zip(name.bytes()) {
                let letter = letter.to_ascii_uppercase();
                *to = if ALPHABET.contains(&letter) {
                    letter
                } else {
                    b' '
                };
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[self.mark(number)] & FREE != 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(..))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let is_near = match self.is_short {
            true => far.is_multiple_of(10_000) && far < 100_000_000,
            false => is_fine(far),
        };
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        if !is_fine(channel.receive) || !is_near {
            return Err("The radio only has frequencies in steps of 5 and 12.5 kHz".into());
        }
        squelch(channel).map(|_| ()).ok_or(ONE_TONE.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

/// The Icom IC-Q7: whole kHz with a bit for the steps between, and both tones in two bytes.
pub(crate) struct Q7;

const Q7_MARKS: usize = 0x0690;
const Q7_FINE: usize = 3;
const Q7_FAR: usize = 4;
const Q7_TONES: usize = 6;
const Q7_PASSED: u8 = 8;
const Q7_FIRST: u8 = 4;
/// The steps of the knob that fit: 5 kHz and 12.5 kHz.
const Q7_STEPS: (u16, u16) = (0, 3);

pub(crate) const IC_Q7: Facts = Facts {
    model: "IC-Q7A",
    numbers: 0..200,
    bands: &[
        (30_000_000, 823_995_000),
        (849_000_000, 868_995_000),
        (894_000_000, 1_309_995_000),
    ],
    size: 0x07c0,
    read: &[0..0x07c0],
    layout: &Q7,
    speech: Speech::Icom(&cloned([0x19, 0x95, 0, 1], 0x07c0)),
    also: &["IC-Q7E"],
    ..IC_T7H
};

impl Q7 {
    fn row(number: usize) -> Range<usize> {
        number * ROW..(number + 1) * ROW
    }

    /// Six digits of kHz. The first one counts up to thirteen, for what is above 1000 MHz.
    fn khz(row: &[u8]) -> Option<u32> {
        let rest = khz(&[row[0] & 0x0f, row[1], row[2]])?;
        Some(u32::from(row[0] >> 4) * 100_000 + rest)
    }
}

impl Layout for Q7 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number), Q7_MARKS + number..Q7_MARKS + number + 1]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = memory[Q7_MARKS + number];
        if mark == 0xff {
            return None;
        }
        let row = &memory[Self::row(number)];
        let near = Self::khz(row)?;
        let receive = match row[Q7_FINE] & 0x80 {
            0 => near * 1000,
            _ => distance(near),
        };
        let far = khz(&[0, row[Q7_FAR], row[Q7_FAR + 1]])? * 1000;
        let tones = u16::from_be_bytes([row[Q7_TONES], row[Q7_TONES + 1]]);
        let (send, needed) = ((tones >> 4 & 0x3f) as u8, (tones >> 10) as u8);
        let (send_tone, receive_tone) = match mark >> 6 {
            SENT => (Tone::at(1, send), Tone::None),
            NEEDED => (Tone::at(1, needed), Tone::at(1, needed)),
            _ => (Tone::None, Tone::None),
        };
        Some(Channel {
            receive,
            send: match mark >> 4 & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            wide: true,
            scan: mark & (Q7_PASSED | Q7_FIRST) == 0,
            ..Channel::default()
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let at = Q7_MARKS + number;
        let Some(channel) = channel else {
            memory[at] = 0xff;
            return;
        };
        let is_new = memory[at] == 0xff;
        let row = &mut memory[Self::row(number)];
        if is_new {
            row.fill(0);
        }
        row[..3].copy_from_slice(&khz_bytes(channel.receive / 1000 % 1_000_000));
        // Above 1000 MHz the first half byte counts on, up to thirteen.
        row[0] = row[0] & 0x0f | ((channel.receive / 100_000_000) as u8) << 4;
        let between = !channel.receive.is_multiple_of(1000);
        row[Q7_FINE] = row[Q7_FINE] & 0x7f | if between { 0x80 } else { 0 };
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        row[Q7_FAR..Q7_FAR + 2].copy_from_slice(&khz_bytes(far / 1000)[1..]);
        let mut tones = u16::from_be_bytes([row[Q7_TONES], row[Q7_TONES + 1]]);
        let step = match is_between(channel.receive) {
            true => Some(Q7_STEPS.1),
            false if is_new || tones & 0x0f == Q7_STEPS.1 => Some(Q7_STEPS.0),
            false => None,
        };
        if let Some(step) = step {
            tones = tones & !0x0f | step;
        }
        let (kind, tone) = squelch(channel).unwrap_or((0, Tone::None));
        if let Ok((1, place)) = tone.place() {
            let place = u16::from(place);
            tones = match kind {
                NEEDED => tones & 0x03ff | place << 10,
                _ => tones & !0x03f0 | place << 4,
            };
        }
        row[Q7_TONES..Q7_TONES + 2].copy_from_slice(&tones.to_be_bytes());
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        let passed = if channel.scan { 0 } else { Q7_PASSED };
        // The lowest two bits say that it is FM, or what else it was.
        let kept = if is_new { 0 } else { memory[at] & 3 };
        memory[at] = kind << 6 | way << 4 | passed | kept;
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Q7_MARKS + number] == 0xff
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(..))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let is_whole = |f: u32| distance(f / 1000) == f || f.is_multiple_of(1000);
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        if !is_whole(channel.receive) || !far.is_multiple_of(1000) || far > 9_999_000 {
            return Err(
                "The radio only has frequencies in whole kHz or in steps of 6.25 kHz".into(),
            );
        }
        squelch(channel).map(|_| ()).ok_or(ONE_TONE.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel() -> Channel {
        Channel {
            name: "DB0X".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Ctcss(885),
            wide: true,
            scan: false,
            ..Channel::default()
        }
    }

    #[test]
    fn rows_of_the_two_with_half_a_byte_of_steps() {
        let Facts { layout, size, .. } = IC_T8A;
        let mut memory = vec![0xff; size];
        let channel = channel();
        assert!(layout.fits(&channel).is_ok());
        layout.write(&mut memory, 3, Some(&channel));
        assert_eq!(memory[24..32], [0x14, 0x56, 0x15, 0, 0x06, 0, 1, 9]);
        assert_eq!(memory[0x0603], NEEDED << 4 | BELOW << 2 | 0x40);
        assert_eq!(&memory[0x040c..0x0410], b"DB0X");
        assert_eq!(layout.channel(&memory, 3), Some(channel.clone()));
        layout.write(&mut memory, 3, None);
        assert!(layout.is_free(&memory, 3));

        let Facts { layout, size, .. } = IC_T7H;
        let mut memory = vec![0xff; size];
        let unnamed = Channel {
            name: String::new(),
            ..channel
        };
        layout.write(&mut memory, 3, Some(&unnamed));
        assert_eq!(memory[16..24], [0x14, 0x56, 0x15, 0, 0x60, 0, 1, 9]);
        assert_eq!(memory[0x0272], NEEDED << 5 | BELOW << 3 | 2);
        assert_eq!(layout.channel(&memory, 3), Some(unnamed));
    }

    #[test]
    fn a_row_of_the_one_with_whole_khz() {
        let mut memory = vec![0xff; IC_Q7.size];
        let channel = Channel {
            name: String::new(),
            ..channel()
        };
        assert!(Q7.fits(&channel).is_ok());
        Q7.write(&mut memory, 3, Some(&channel));
        assert_eq!(memory[24..32], [0x14, 0x56, 0x12, 0x80, 0x06, 0, 8 << 2, 3]);
        assert_eq!(memory[Q7_MARKS + 3], NEEDED << 6 | BELOW << 4 | Q7_PASSED);
        assert_eq!(Q7.channel(&memory, 3), Some(channel));
    }
}
