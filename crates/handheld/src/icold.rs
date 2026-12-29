// SPDX-License-Identifier: MPL-2.0

//! Older Icom radios, which keep their frequencies as digits.
//!
//! They give and take their memory like the newer ones. A channel has 8 bytes, and a byte elsewhere says whether it
//! is there, where it sends and which tone counts.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone};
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
            0x07c0 => &[(0, 0x07c0, 16)],
            _ => &[],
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

/// The Icom IC-W32: each of its two bands has its own hundred channels. Here those of 70 cm follow those of 2 m.
pub(crate) struct W32;

const SIDE: usize = 100;
/// Where the rows of each band begin, and the bytes that say what is in them.
const SIDES: [(usize, usize); 2] = [(0, 0x0dc0), (0x06e0, 0x0e2e)];
const W32_ROW: usize = 16;
const W32_NAME: usize = 8;
const W32_PASSED: u8 = 0x40;
/// Two bits that say that a band is being scanned. That of a band is taken away with a change in it.
const SCANNING: [usize; 2] = [0x0e9f, 0x0e9d];
const W32_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789-./";
const OWN_BAND: &str =
    "The channels 0 to 99 are those of the band of 2 m, those from 100 on are those of 70 cm";

pub(crate) const IC_W32A: Facts = Facts {
    model: "IC-W32A",
    numbers: 0..2 * SIDE,
    letters: W32_NAME,
    bands: &[(118_000_000, 174_000_000), (400_000_000, 470_000_000)],
    size: 4064,
    read: &[0..4064],
    layout: &W32,
    speech: Speech::Icom(&Cloned {
        model: [0x18, 0x82, 0, 1],
        parts: &[(0, 0x0fe0, 16)],
        ..cloned([0; 4], 0)
    }),
    ..IC_T7H
};

pub(crate) const IC_W32E: Facts = Facts {
    model: "IC-W32E",
    speech: Speech::Icom(&Cloned {
        model: [0x18, 0x82, 0, 2],
        parts: &[(0, 0x0fe0, 16)],
        ..cloned([0; 4], 0)
    }),
    ..IC_W32A
};

impl W32 {
    fn row(number: usize) -> Range<usize> {
        let start = SIDES[number / SIDE].0 + number % SIDE * W32_ROW;
        start..start + W32_ROW
    }

    fn mark(number: usize) -> usize {
        SIDES[number / SIDE].1 + number % SIDE
    }
}

impl Layout for W32 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let mark = Self::mark(number);
        vec![Self::row(number), mark..mark + 1]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![(SCANNING[number / SIDE], 0x80)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = memory[Self::mark(number)];
        if mark & FREE != 0 {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = distance(khz(row)?);
        let far = khz(&row[3..])? * 100;
        let (send_tone, receive_tone) = match mark >> 4 & 3 {
            SENT => (Tone::at(1, row[RECEIVE_TONE]), Tone::None),
            NEEDED => (Tone::at(1, row[SEND_TONE]), Tone::at(1, row[SEND_TONE])),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[W32_NAME..].iter();
        let letters = letters.take_while(|l| (0x20..0x7f).contains(*l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match mark >> 2 & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            wide: true,
            scan: mark & W32_PASSED == 0,
            ..Channel::default()
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let at = Self::mark(number);
        memory[SCANNING[number / SIDE]] &= 0x7f;
        let Some(channel) = channel else {
            memory[at] |= FREE;
            return;
        };
        let is_new = memory[at] & FREE != 0;
        let row = &mut memory[Self::row(number)];
        if is_new {
            row[SEND_TONE..W32_NAME].fill(0);
        }
        row[..3].copy_from_slice(&khz_bytes(channel.receive / 1000));
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        row[3..6].copy_from_slice(&khz_bytes(far / 100));
        let (kind, tone) = squelch(channel).unwrap_or((0, Tone::None));
        if let Ok((1, place)) = tone.place() {
            let to = if kind == NEEDED {
                SEND_TONE
            } else {
                RECEIVE_TONE
            };
            row[to] = place;
        }
        let name = channel.name.trim_end();
        let to = &mut row[W32_NAME..];
        to.fill(if name.is_empty() { 0xff } else { b' ' });
        for (to, letter) in to.iter_mut().zip(name.bytes()) {
            let letter = letter.to_ascii_uppercase();
            *to = if W32_ALPHABET.contains(&letter) {
                letter
            } else {
                b' '
            };
        }
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        let passed = if channel.scan { 0 } else { W32_PASSED };
        // The lowest bits say whether it is AM, which stays as it was.
        let kept = if is_new { 0 } else { memory[at] & 3 };
        memory[at] = kind << 4 | way << 2 | passed | kept;
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::mark(number)] & FREE != 0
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
        if !is_whole(channel.receive) || !far.is_multiple_of(100) || far >= 100_000_000 {
            return Err(
                "The radio only has frequencies in whole kHz or in steps of 6.25 kHz".into(),
            );
        }
        squelch(channel).map(|_| ()).ok_or(ONE_TONE.into())
    }

    fn takes(&self, number: usize, channel: &Channel) -> Result<(), String> {
        match number / SIDE * SIDE == self.behind(channel.receive) {
            true => Ok(()),
            false => Err(OWN_BAND.into()),
        }
    }

    fn behind(&self, receive: u32) -> usize {
        if receive < 300_000_000 { 0 } else { SIDE }
    }

    fn alphabet(&self) -> &'static [u8] {
        W32_ALPHABET
    }
}

/// The Icom IC-2100H for the car, with rows of 16 bytes and a bit for each channel that says that it is empty.
pub(crate) struct C2100;

const C2100_PASSED: usize = 0x06f0;
const C2100_FREE: usize = 0x0700;
const C2100_FAR: usize = 4;
const C2100_KIND: usize = 6;
const C2100_NAME: Range<usize> = 9..15;
/// The bit that says that the frequency is on the steps of 12.5 kHz, and the one that says that the name is shown.
const HALVES: u8 = 0x80;
const SHOWN: u8 = 0x20;
/// In the last half byte of the distance, this stands for 5 kHz.
const FIVE: u8 = 0x0a;
const C2100_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789-/";

pub(crate) const IC_2100: Facts = Facts {
    model: "IC-2100H",
    numbers: 1..101,
    letters: 6,
    bands: &[(118_000_000, 174_000_000)],
    size: 2016,
    read: &[0..2016],
    layout: &C2100,
    speech: Speech::Icom(&Cloned {
        model: [0x20, 0x88, 0, 1],
        parts: &[(0, 0x07e0, 32)],
        ..cloned([0; 4], 0)
    }),
    also: &["IC-2100"],
    ..IC_T7H
};

impl C2100 {
    fn row(number: usize) -> Range<usize> {
        (number - 1) * 16..number * 16
    }

    /// The byte and the bit of a channel in a row of bits.
    fn bit(from: usize, number: usize) -> (usize, u8) {
        (from + (number - 1) / 8, 1 << ((number - 1) % 8))
    }
}

impl Layout for C2100 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        [C2100_PASSED, C2100_FREE]
            .map(|from| Self::bit(from, number))
            .into()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let digit = u32::from(row[2] >> 1 & 7);
        let coarse = khz(&[0, row[0], row[1]])? * 100_000 + u32::from(row[2] >> 4) * 10_000;
        let mut receive = coarse + digit * 1000;
        if row[C2100_KIND] & HALVES != 0 && !receive.is_multiple_of(12_500) {
            receive += match digit {
                2 | 7 => 500,
                5 => 2500,
                _ => 0,
            };
        }
        let five = row[C2100_FAR + 1] & 0x0f == FIVE;
        let last = if five { 0xf0 } else { 0xff };
        let far = khz(&[0, row[C2100_FAR], row[C2100_FAR + 1] & last])? * 1000;
        let far = far + if five { 5000 } else { 0 };
        let (send_tone, receive_tone) = match row[C2100_KIND] & 3 {
            1 => (Tone::at(1, row[8]), Tone::None),
            3 => (Tone::at(1, row[7]), Tone::at(1, row[7])),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[C2100_NAME].iter();
        let letters = letters.take_while(|l| (0x20..0x7f).contains(*l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        let (at, bit) = Self::bit(C2100_PASSED, number);
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            // Here above comes first.
            send: match row[C2100_KIND] >> 2 & 3 {
                2 => receive.checked_add(far),
                3 => receive.checked_sub(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            wide: true,
            scan: memory[at] & bit == 0,
            ..Channel::default()
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let (at, bit) = Self::bit(C2100_FREE, number);
        let Some(channel) = channel else {
            memory[at] |= bit;
            return;
        };
        let is_new = memory[at] & bit != 0;
        memory[at] &= !bit;
        let (at, bit) = Self::bit(C2100_PASSED, number);
        memory[at] = memory[at] & !bit | if channel.scan { 0 } else { bit };
        let row = &mut memory[Self::row(number)];
        if is_new {
            row.fill(0);
        }
        let receive = channel.receive;
        row[..2].copy_from_slice(&khz_bytes(receive / 100_000)[1..]);
        row[2] = ((receive / 10_000 % 10) << 4 | (receive / 1000 % 10) << 1) as u8;
        let send = channel.send.unwrap_or(receive);
        let far = send.abs_diff(receive) / 1000;
        let five = far % 10 == 5;
        row[C2100_FAR..C2100_FAR + 2].copy_from_slice(&khz_bytes(far)[1..]);
        if five {
            row[C2100_FAR + 1] = row[C2100_FAR + 1] & 0xf0 | FIVE;
        }
        let (kind, tone) = squelch(channel).unwrap_or((0, Tone::None));
        if let Ok((1, place)) = tone.place() {
            row[if kind == NEEDED { 7 } else { 8 }] = place;
        }
        let kind = match kind {
            SENT => 1,
            other => other,
        };
        let way = match send {
            send if send > receive => 2,
            send if send < receive => 3,
            _ => 0,
        };
        let name = channel.name.trim_end();
        let halves = if receive.is_multiple_of(12_500) {
            HALVES
        } else {
            0
        };
        let shown = if name.is_empty() { 0 } else { SHOWN };
        let kept = row[C2100_KIND] & 0x50;
        row[C2100_KIND] = kept | halves | shown | way << 2 | kind;
        let to = &mut row[C2100_NAME];
        to.fill(b' ');
        for (to, letter) in to.iter_mut().zip(name.bytes()) {
            let letter = letter.to_ascii_uppercase();
            if C2100_ALPHABET.contains(&letter) {
                *to = letter;
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let (at, bit) = Self::bit(C2100_FREE, number);
        memory[at] & bit != 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(..))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let is_step = |f: u32| f.is_multiple_of(5000) || f.is_multiple_of(12_500);
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        if !is_step(channel.receive) || !far.is_multiple_of(5000) || far >= 10_000_000 {
            return Err("The radio only has frequencies in steps of 5 and 12.5 kHz".into());
        }
        squelch(channel).map(|_| ()).ok_or(ONE_TONE.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        C2100_ALPHABET
    }
}

/// The Icom IC-208H and ID-800H for the car: frequencies counted in steps, and names of six bits a letter.
pub(crate) struct C208 {
    first: usize,
    row: usize,
    marks: usize,
    /// The letters in the order in which the radio counts them, and where to begin to look for one. Nothing where
    /// it has none.
    letters: &'static [u8],
    from: usize,
    /// Where it says what it is set to, if it can also do digital voice.
    mode: Option<usize>,
}

const C208_NARROW: u8 = 0x10;
const C208_MODE: u8 = 0x70;
const C208_DIGITAL: u8 = 0x40;
const C208_FREE: u8 = 0x40;
const C208_PASSED: u8 = 0x10;
const C208_FIRST: u8 = 0x20;
/// What the lower half of the byte says while the channel is in no group.
const NO_GROUP: u8 = 0x0a;
const C208_KIND: usize = 10;
const SIXTH: u8 = 0x80;
const IS_FM: u8 = 0x20;
const IS_WIDE: u8 = 0x10;
const C208_NAME: usize = 11;
const NAMED: u16 = 1 << 13;
const C208_LETTERS: &[u8; 0x3b] =
    b" \0\0\0\0\0\0\0()*+\0-\0/0123456789\0\0|=\0\0\0ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const D800_LETTERS: &[u8; 0x3b] = b" 123456789+-=*/(0123456789+-=*/(\0ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const D800_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789+-=*/(";
const C208_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789()*+-/|=";
const SAME: &str = "This radio can only have the same tone or code in both directions, or a tone that is only sent";

pub(crate) const IC_208: Facts = Facts {
    model: "IC-208H",
    numbers: 1..501,
    letters: 6,
    bands: &[
        (118_000_000, 174_000_000),
        (230_000_000, 550_000_000),
        (810_000_000, 999_995_000),
    ],
    has_power: true,
    has_middle: true,
    size: 0x2600,
    read: &[0..0x2600],
    layout: &C208 {
        first: 0,
        row: 16,
        marks: 0x1fe0,
        letters: C208_LETTERS,
        from: 0,
        mode: None,
    },
    speech: Speech::Icom(&Cloned {
        model: [0x26, 0x32, 0, 1],
        last: b"Icom Inc.30",
        parts: &[(0, 0x2600, 32)],
        is_fast: true,
        ..cloned([0; 4], 0)
    }),
    also: &["IC-E208"],
    ..IC_T7H
};

pub(crate) const ID_800: Facts = Facts {
    model: "ID-800H",
    numbers: 1..500,
    size: 14528,
    read: &[0..14528],
    layout: &C208 {
        first: 0x20,
        row: 22,
        marks: 0x2bf4,
        letters: D800_LETTERS,
        from: 16,
        mode: Some(21),
    },
    speech: Speech::Icom(&Cloned {
        model: [0x27, 0x88, 2, 0],
        last: b"Icom Inc.CB",
        parts: &[
            (0x0020, 0x2b18, 32),
            (0x2b18, 0x2b20, 8),
            (0x2b20, 0x2be0, 32),
            (0x2be0, 0x2bf4, 20),
            (0x2bf4, 0x2c00, 12),
            (0x2c00, 0x2de0, 32),
            (0x2de0, 0x2df4, 20),
            (0x2df4, 0x2e00, 12),
            (0x2e00, 0x2e20, 32),
            (0x2f00, 0x3070, 32),
            (0x30d0, 0x30e0, 16),
            (0x30e0, 0x3160, 32),
            (0x3160, 0x3180, 16),
            (0x3180, 0x31a0, 32),
            (0x31a0, 0x31b0, 16),
            (0x3220, 0x3240, 32),
            (0x3240, 0x3260, 16),
            (0x3260, 0x3560, 32),
            (0x3560, 0x3580, 16),
            (0x3580, 0x3720, 32),
            (0x3720, 0x3780, 8),
            (0x3798, 0x37a0, 8),
            (0x37a0, 0x37b0, 16),
            (0x37b0, 0x37b1, 1),
            (0x37d8, 0x37e0, 8),
            (0x37e0, 0x3898, 32),
            (0x3898, 0x389a, 2),
            (0x38a8, 0x38c0, 16),
        ],
        is_fast: true,
        ..cloned([0; 4], 0)
    }),
    also: &["ID-800"],
    ..IC_208
};

impl C208 {
    fn row(&self, number: usize) -> Range<usize> {
        let start = self.first + (number - 1) * self.row;
        start..start + self.row
    }

    fn mark(&self, number: usize) -> usize {
        self.marks + number - 1
    }

    /// The kind of squelch, the two tones, the code and how it is turned: `None` if the radio cannot have that.
    fn squelch(channel: &Channel) -> Option<(u8, Tone, u8)> {
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) => Some((0, Tone::None, 0)),
            (tone @ Tone::Ctcss(_), Tone::None) => Some((1, tone, 0)),
            (send @ Tone::Ctcss(_), receive) if send == receive => Some((2, send, 0)),
            (send @ Tone::Dcs(code, sent), Tone::Dcs(heard, turned)) if code == heard => {
                Some((3, send, u8::from(sent) << 1 | u8::from(turned)))
            }
            _ => None,
        }
    }
}

impl Layout for C208 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let mark = self.mark(number);
        vec![self.row(number), mark..mark + 1]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = memory[self.mark(number)];
        if mark & C208_FREE != 0 {
            return None;
        }
        let row = &memory[self.row(number)];
        let kind = row[C208_KIND];
        let step = if kind & SIXTH != 0 { 6250 } else { 5000 };
        let steps = u32::from_be_bytes([0, row[0], row[1], row[2]]);
        let receive = steps.checked_mul(step).filter(|f| *f > 0)?;
        let far = u32::from(u16::from_be_bytes([row[3], row[4]])) * 5000;
        let turned = row[C208_NAME] >> 6;
        let code = |turned: u8| Tone::at(2 + (turned & 1), row[7] & 0x7f);
        let (send_tone, receive_tone) = match kind & 3 {
            1 => (Tone::at(1, row[5] & 0x3f), Tone::None),
            2 => (Tone::at(1, row[6] & 0x3f), Tone::at(1, row[6] & 0x3f)),
            3 => (code(turned >> 1), code(turned)),
            _ => (Tone::None, Tone::None),
        };
        let name = u64::from(u32::from_be_bytes([0, row[13], row[14], row[15]]))
            | u64::from(u16::from_be_bytes([row[11], row[12]]) & 0x0fff) << 24;
        let letters = (0..6).rev().map(|n| (name >> (n * 6) & 0x3f) as usize);
        let letters = letters.map(|l| self.letters.get(l).copied().unwrap_or(0));
        let letters = letters.map(|l| if l == 0 { b' ' } else { l });
        let name: String = letters.map(char::from).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[6] >> 6 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: match row[5] >> 6 {
                1 => Power::Low,
                2 => Power::Middle,
                _ => Power::High,
            },
            wide: match self.mode {
                Some(at) => row[at] & C208_DIGITAL != 0 || row[at] & C208_NARROW == 0,
                None => kind & IS_WIDE != 0,
            },
            scan: mark & (C208_PASSED | C208_FIRST) == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let at = self.mark(number);
        let Some(channel) = channel else {
            memory[at] = memory[at] & 0xf0 | C208_FREE | NO_GROUP;
            return;
        };
        let is_new = memory[at] & C208_FREE != 0;
        memory[at] &= !C208_FREE;
        let passed = memory[at] & (C208_PASSED | C208_FIRST) != 0;
        if channel.scan {
            memory[at] &= !(C208_PASSED | C208_FIRST);
        } else if !passed {
            memory[at] |= C208_PASSED;
        }
        let row = &mut memory[self.row(number)];
        match self.mode {
            // Here an empty row keeps what the radio has in it, and becomes FM without the names of stations.
            Some(at) if is_new => {
                row[at - 3..at].fill(0);
                row[at] &= !C208_MODE;
            }
            None if is_new => {
                row.fill(0);
                row[C208_KIND] = IS_FM;
            }
            _ => {}
        }
        let receive = channel.receive;
        let sixth = !receive.is_multiple_of(5000);
        let steps = receive / if sixth { 6250 } else { 5000 };
        row[..3].copy_from_slice(&steps.to_be_bytes()[1..]);
        let send = channel.send.unwrap_or(receive);
        let far = (send.abs_diff(receive) / 5000) as u16;
        row[3..5].copy_from_slice(&far.to_be_bytes());
        let (kind, tone, turned) = Self::squelch(channel).unwrap_or((0, Tone::None, 0));
        let power = match channel.power {
            Power::High => 0,
            Power::Low => 1,
            Power::Middle => 2,
        };
        row[5] = row[5] & 0x3f | power << 6;
        let way = match send {
            send if send < receive => BELOW,
            send if send > receive => ABOVE,
            _ => 0,
        };
        row[6] = row[6] & 0x3f | way << 6;
        match (kind, tone.place()) {
            (1, Ok((_, place))) => row[5] = row[5] & 0xc0 | place,
            (2, Ok((_, place))) => row[6] = row[6] & 0xc0 | place,
            (3, Ok((_, place))) => row[7] = row[7] & 0x80 | place,
            _ => {}
        }
        // The knob goes in steps of 12.5 kHz where those of 5 kHz do not lead.
        if sixth {
            row[8] = row[8] & 0x0f | 0x20;
        } else if row[8] >> 4 == 2 && !receive.is_multiple_of(12_500) {
            row[8] &= 0x0f;
        }
        let sixth = if sixth { SIXTH } else { 0 };
        match self.mode {
            Some(at) if row[at] & C208_DIGITAL == 0 => {
                let narrow = if channel.wide { 0 } else { C208_NARROW };
                row[at] = row[at] & !C208_NARROW | narrow;
                row[C208_KIND] = row[C208_KIND] & !(SIXTH | 3) | sixth | kind;
            }
            Some(_) => row[C208_KIND] = row[C208_KIND] & !(SIXTH | 3) | sixth | kind,
            None => {
                let wide = if channel.wide { IS_WIDE } else { 0 };
                row[C208_KIND] = row[C208_KIND] & !(SIXTH | IS_WIDE | 3) | sixth | wide | kind;
            }
        }
        let name = channel.name.trim_end();
        let mut packed = 0u64;
        for at in 0..6 {
            let letter = name.as_bytes().get(at).map_or(b' ', u8::to_ascii_uppercase);
            let known = self.letters[self.from..].iter();
            let place = known.into_iter().position(|l| *l == letter);
            let place = place.map_or(0, |p| p + self.from);
            packed = packed << 6 | if letter == b' ' { 0 } else { place as u64 };
        }
        let about = if name.is_empty() { 0 } else { NAMED } | u16::from(turned) << 14;
        // Two halves: the first two letters with the bits beside them, and the other four.
        let first = about | (packed >> 24) as u16;
        row[C208_NAME..C208_NAME + 2].copy_from_slice(&first.to_be_bytes());
        row[13..16].copy_from_slice(&packed.to_be_bytes()[5..]);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[self.mark(number)] & C208_FREE != 0
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let is_step = |f: u32| f.is_multiple_of(5000) || f.is_multiple_of(6250);
        if !is_step(channel.receive) || !far.is_multiple_of(5000) || far / 5000 > 0xffff {
            return Err("The radio only has frequencies in steps of 5 and 6.25 kHz".into());
        }
        Self::squelch(channel).map(|_| ()).ok_or(SAME.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        match self.mode {
            Some(_) => D800_ALPHABET,
            None => C208_ALPHABET,
        }
    }
}

/// The Icom IC-P7: frequencies counted in thirds of a hertz, and three bits for each channel elsewhere.
pub(crate) struct P7;

const P7_ROW: usize = 21;
const P7_FREE: usize = 0x689e;
const P7_PASSED: usize = 0x6922;
const P7_FIRST: usize = 0x69a6;
const P7_NAME: usize = 15;
/// What the radio has in a row that is empty.
const P7_EMPTY: [u8; P7_NAME] = [
    0x98, 0x3a, 0, 0, 0x68, 0xfd, 0x9b, 0x1c, 0xff, 0xff, 0xff, 0xff, 0xff, 0x03, 0xff,
];
/// The tone of a kind of squelch that is not used here, as the radio has it.
const P7_OTHER: u16 = 228;
/// How far the knob goes, in Hz. Nothing where it does not go evenly.
const P7_STEPS: [u32; 13] = [
    5000, 6250, 0, 9000, 10_000, 12_500, 15_000, 20_000, 25_000, 30_000, 50_000, 100_000, 200_000,
];

pub(crate) const IC_P7: Facts = Facts {
    model: "IC-P7",
    numbers: 0..1000,
    letters: 6,
    bands: &[(495_000, 999_990_000)],
    size: 0x7500,
    read: &[0..0x7500],
    layout: &P7,
    speech: Speech::Icom(&Cloned {
        model: [0x28, 0x69, 0, 1],
        last: b"Icom Inc.A8",
        parts: &[(0, 0x7500, 32)],
        is_fast: true,
        ..cloned([0; 4], 0)
    }),
    also: &["IC-P7A", "IC-E7"],
    ..IC_T7H
};

impl P7 {
    fn row(number: usize) -> Range<usize> {
        number * P7_ROW..(number + 1) * P7_ROW
    }

    fn bit(from: usize, number: usize) -> (usize, u8) {
        (from + number / 8, 1 << (number % 8))
    }

    fn word(row: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([row[at], row[at + 1]])
    }

    fn third(row: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]) / 3
    }

    /// How far the knob has to go for a frequency: 5 kHz, or 12.5 or 6.25 kHz where those do not lead.
    fn knob(receive: u32) -> u8 {
        let wanted = [0, 5, 1].into_iter();
        let mut fitting = wanted.filter(|at| receive.is_multiple_of(P7_STEPS[*at]));
        fitting.next().unwrap_or(0) as u8
    }

    /// The kind of squelch as the radio counts it.
    fn squelch(channel: &Channel) -> Option<(u16, Tone, u8)> {
        let (kind, tone, turned) = C208::squelch(channel)?;
        Some((if kind == 3 { 4 } else { kind.into() }, tone, turned))
    }
}

impl Layout for P7 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        [P7_FREE, P7_PASSED, P7_FIRST]
            .map(|from| Self::bit(from, number))
            .into()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = Some(Self::third(row, 0)).filter(|f| *f > 0)?;
        let far = Self::third(row, 4);
        let (kind, tones, code) = (Self::word(row, 8), Self::word(row, 10), row[12] & 0x7f);
        let turned = row[14] & 3;
        let tone = |shift: u16| Tone::at(1, (tones >> shift & 0x3f) as u8);
        let (send_tone, receive_tone) = match kind >> 11 & 7 {
            1 => (tone(6), Tone::None),
            2 => (tone(0), tone(0)),
            4 => (
                Tone::at(2 + (turned >> 1), code),
                Tone::at(2 + (turned & 1), code),
            ),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[P7_NAME..].iter();
        let letters = letters.take_while(|l| (0x20..0x7f).contains(*l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        let (at, bit) = Self::bit(P7_PASSED, number);
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match kind >> 9 & 3 {
                1 => receive.checked_sub(far),
                2 => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            wide: true,
            scan: memory[at] & bit == 0,
            ..Channel::default()
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let (free, bit) = Self::bit(P7_FREE, number);
        let is_new = memory[free] & bit != 0;
        let Some(channel) = channel else {
            memory[free] |= bit;
            for from in [P7_PASSED, P7_FIRST] {
                memory[Self::bit(from, number).0] |= bit;
            }
            let row = &mut memory[Self::row(number)];
            row[..P7_NAME].copy_from_slice(&P7_EMPTY);
            row[P7_NAME..].fill(b' ');
            return;
        };
        memory[free] &= !bit;
        let (passed, first) = (P7_PASSED + number / 8, P7_FIRST + number / 8);
        if channel.scan {
            memory[passed] &= !bit;
            memory[first] &= !bit;
        } else if is_new || memory[passed] & bit == 0 {
            memory[passed] |= bit;
            memory[first] &= !bit;
        }
        let row = &mut memory[Self::row(number)];
        if is_new {
            // FM, and nothing of what it does not use.
            row[8..P7_NAME].copy_from_slice(&[0, 0, 0, 0, 0, 0, 0xfc]);
        }
        let receive = channel.receive;
        row[..4].copy_from_slice(&(receive * 3).to_le_bytes());
        let send = channel.send.unwrap_or(receive);
        row[4..8].copy_from_slice(&(send.abs_diff(receive) * 3).to_le_bytes());
        let (kind, tone, turned) = Self::squelch(channel).unwrap_or((0, Tone::None, 0));
        let way = match send {
            send if send < receive => 1,
            send if send > receive => 2,
            _ => 0,
        };
        row[8..10].copy_from_slice(&(kind << 11 | way << 9 | P7_OTHER).to_le_bytes());
        let mut tones = Self::word(row, 10);
        let step = usize::from(tones >> 12);
        let fits = |step: &u32| *step > 0 && receive.is_multiple_of(*step);
        if is_new || !P7_STEPS.get(step).is_some_and(fits) {
            let step = u16::from(P7::knob(receive));
            tones = tones & 0x0fff | step << 12;
        }
        match (kind, tone.place()) {
            (1, Ok((_, place))) => tones = tones & !0x0fc0 | u16::from(place) << 6,
            (2, Ok((_, place))) => tones = tones & !0x003f | u16::from(place),
            (4, Ok((_, place))) => row[12] = row[12] & 0x80 | place,
            _ => {}
        }
        row[10..12].copy_from_slice(&tones.to_le_bytes());
        row[14] = row[14] & 0xfc | turned;
        let to = &mut row[P7_NAME..];
        to.fill(b' ');
        let letters = channel.name.bytes().filter(|l| (0x20..0x7f).contains(l));
        for (to, letter) in to.iter_mut().zip(letters) {
            *to = letter;
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let (at, bit) = Self::bit(P7_FREE, number);
        memory[at] & bit != 0
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let is_step = |f: u32| f.is_multiple_of(5000) || f.is_multiple_of(6250);
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        if !is_step(channel.receive) {
            return Err("The radio only has frequencies in steps of 5 and 6.25 kHz".into());
        }
        Self::squelch(channel).map(|_| ()).ok_or(SAME.into())
    }
}

/// The Icom IC-E90 and IC-T90: frequencies counted in steps, the lowest byte first.
pub(crate) struct E90;

const E90_ROW: usize = 16;
const E90_MARKS: usize = 0x2260;
/// In the two bytes of a channel elsewhere: that it is not shown, and that the scan passes it in one way or the other.
const E90_HIDDEN: u8 = 0x80;
const E90_FIRST: u8 = 0x40;
const E90_PASSED: u8 = 0x20;
const E90_NO_GROUP: u8 = 0x1f;
const E90_NAME: usize = 10;
const E90_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789()*+-,/|= ";

pub(crate) const IC_E90: Facts = Facts {
    model: "IC-E90",
    numbers: 0..500,
    letters: 6,
    bands: &[(495_000, 999_990_000)],
    size: 0x2d40,
    read: &[0..0x2d40],
    layout: &E90,
    speech: Speech::Icom(&Cloned {
        model: [0x25, 7, 0, 1],
        parts: &[(0, 0x2d40, 32)],
        ..cloned([0; 4], 0)
    }),
    also: &["IC-T90", "IC-T90A"],
    ..IC_T7H
};

impl E90 {
    fn row(number: usize) -> Range<usize> {
        number * E90_ROW..(number + 1) * E90_ROW
    }

    fn mark(number: usize) -> usize {
        E90_MARKS + number * 2
    }

    fn step(is_sixth: bool) -> u32 {
        if is_sixth { 6250 } else { 5000 }
    }
}

impl Layout for E90 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let mark = Self::mark(number);
        vec![Self::row(number), mark..mark + 1]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[Self::row(number)];
        let steps = u32::from_le_bytes([row[0], row[1], row[2], 0]);
        let receive = Some(steps * Self::step(row[3] & 1 != 0)).filter(|f| *f > 0)?;
        let far = u32::from(u16::from_le_bytes([row[5], row[6]])) * Self::step(row[3] & 8 != 0);
        let turned = row[3] >> 6;
        let sent = (row[9] & 3) << 4 | row[8] >> 4;
        let (send_tone, receive_tone) = match row[4] & 7 {
            1 => (Tone::at(1, sent), Tone::None),
            2 => (Tone::at(1, row[9] >> 2), Tone::at(1, row[9] >> 2)),
            3 => (
                Tone::at(2 + (turned >> 1), row[7]),
                Tone::at(2 + (turned & 1), row[7]),
            ),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[E90_NAME..].iter();
        let letters = letters.take_while(|l| (0x20..0x7f).contains(*l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        let mark = memory[Self::mark(number)];
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[4] >> 5 & 3 {
                1 => receive.checked_sub(far),
                2 => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            wide: true,
            scan: mark & (E90_PASSED | E90_FIRST) == 0,
            ..Channel::default()
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let at = Self::mark(number);
        let Some(channel) = channel else {
            memory[Self::row(number)].fill(0);
            memory[at] = E90_HIDDEN | E90_NO_GROUP | memory[at] & E90_PASSED;
            return;
        };
        memory[at] &= !E90_HIDDEN;
        let passed = memory[at] & (E90_PASSED | E90_FIRST) != 0;
        if channel.scan {
            memory[at] &= !(E90_PASSED | E90_FIRST);
        } else if !passed {
            memory[at] |= E90_PASSED;
        }
        let row = &mut memory[Self::row(number)];
        let receive = channel.receive;
        let sixth = !receive.is_multiple_of(5000);
        let steps = receive / Self::step(sixth);
        row[..3].copy_from_slice(&steps.to_le_bytes()[..3]);
        let send = channel.send.unwrap_or(receive);
        let far = send.abs_diff(receive);
        let far_sixth = !far.is_multiple_of(5000);
        let far = (far / Self::step(far_sixth)) as u16;
        row[5..7].copy_from_slice(&far.to_le_bytes());
        let (kind, tone, turned) = C208::squelch(channel).unwrap_or((0, Tone::None, 0));
        row[3] = row[3] & 0x36 | turned << 6 | u8::from(far_sixth) << 3 | u8::from(sixth);
        let way = match send {
            send if send < receive => 1,
            send if send > receive => 2,
            _ => 0,
        };
        row[4] = row[4] & 0x98 | way << 5 | kind;
        match (kind, tone.place()) {
            (1, Ok((_, place))) => {
                row[8] = row[8] & 0x0f | place << 4;
                row[9] = row[9] & 0xfc | place >> 4;
            }
            (2, Ok((_, place))) => row[9] = row[9] & 3 | place << 2,
            (3, Ok((_, place))) => row[7] = place,
            _ => {}
        }
        // The knob goes in steps of 5 kHz, or of 12.5 and 6.25 kHz where those do not lead.
        let knob = usize::from(row[8] & 0x0f);
        let fits = |step: &u32| *step > 0 && receive.is_multiple_of(*step);
        if !P7_STEPS.get(knob).is_some_and(fits) {
            let knob = P7::knob(receive);
            row[8] = row[8] & 0xf0 | knob;
        }
        let to = &mut row[E90_NAME..];
        to.fill(b' ');
        for (to, letter) in to.iter_mut().zip(channel.name.bytes()) {
            let letter = letter.to_ascii_uppercase();
            if E90_ALPHABET.contains(&letter) {
                *to = letter;
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)][..3] == [0; 3]
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let is_step = |f: u32| f.is_multiple_of(5000) || f.is_multiple_of(6250);
        let far_sixth = !far.is_multiple_of(5000);
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        if !is_step(channel.receive) || !is_step(far) || far / Self::step(far_sixth) > 0xffff {
            return Err("The radio only has frequencies in steps of 5 and 6.25 kHz".into());
        }
        C208::squelch(channel).map(|_| ()).ok_or(SAME.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        E90_ALPHABET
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

    #[test]
    fn rows_of_those_for_the_car_and_of_the_one_with_two_bands() {
        let channel = Channel {
            name: "DB0XYZ".into(),
            ..channel()
        };
        let mut memory = vec![0xff; IC_2100.size];
        assert!(C2100.fits(&channel).is_ok());
        C2100.write(&mut memory, 10, Some(&channel));
        assert_eq!(memory[144..153], [0x14, 0x56, 0x14, 0, 0x06, 0, 0xaf, 8, 0]);
        assert_eq!(memory[C2100_FREE + 1] & 2, 0);
        assert_eq!(memory[C2100_PASSED + 1] & 2, 2);
        assert_eq!(C2100.channel(&memory, 10), Some(channel.clone()));

        let code = Channel {
            send_tone: Tone::Dcs(23, true),
            receive_tone: Tone::Dcs(23, false),
            power: Power::Middle,
            wide: false,
            ..channel.clone()
        };
        let mut memory = vec![0xff; IC_208.size];
        let Facts { layout, .. } = IC_208;
        assert!(layout.fits(&code).is_ok());
        layout.write(&mut memory, 500, Some(&code));
        assert_eq!(layout.channel(&memory, 500), Some(code));
        assert_eq!(memory[499 * 16..499 * 16 + 5], [0, 0x5b, 0x02, 0, 120]);

        let mut memory = vec![0xff; IC_W32A.size];
        let high = Channel {
            name: "DB0/X.-".into(),
            receive: 438_612_500,
            send: Some(431_012_500),
            ..channel
        };
        assert!(W32.takes(100, &high).is_ok());
        assert!(W32.takes(99, &high).is_err());
        W32.write(&mut memory, 101, Some(&high));
        assert_eq!(
            memory[0x06f0..0x06f8],
            [0x43, 0x86, 0x12, 0x07, 0x60, 0, 8, 0]
        );
        assert_eq!(memory[0x0e2f], NEEDED << 4 | BELOW << 2 | W32_PASSED);
        assert_eq!(memory[SCANNING[1]] & 0x80, 0);
        assert_eq!(W32.channel(&memory, 101), Some(high));
    }

    #[test]
    fn rows_of_those_that_count_steps() {
        let code = Channel {
            name: "DB0XYZ".into(),
            send_tone: Tone::Dcs(23, true),
            receive_tone: Tone::Dcs(23, false),
            ..channel()
        };
        let mut memory = vec![0xff; IC_P7.size];
        assert!(P7.fits(&code).is_ok());
        P7.write(&mut memory, 9, Some(&code));
        assert_eq!(P7.channel(&memory, 9), Some(code.clone()));
        let row = &memory[9 * P7_ROW..10 * P7_ROW];
        assert_eq!(row[..8], [0x7c, 0x9c, 0x09, 0x1a, 0x40, 0x77, 0x1b, 0]);
        assert_eq!(row[8..15], [0xe4, 0x22, 0, 0x50, 0, 0, 0xfe]);
        assert_eq!(memory[P7_FREE + 1] & 2, 0);
        assert_eq!(memory[P7_PASSED + 1] & 2, 2);
        P7.write(&mut memory, 9, None);
        assert!(P7.is_free(&memory, 9));
        assert_eq!(memory[9 * P7_ROW..9 * P7_ROW + P7_NAME], P7_EMPTY);

        let mut memory = vec![0; IC_E90.size];
        assert!(E90.fits(&code).is_ok());
        E90.write(&mut memory, 2, Some(&code));
        assert_eq!(E90.channel(&memory, 2), Some(code.clone()));
        assert_eq!(
            memory[32..42],
            [0x02, 0x5b, 0, 0x81, 0x23, 0x78, 0, 0, 5, 0]
        );
        E90.write(&mut memory, 2, None);
        assert!(E90.is_free(&memory, 2));
        assert_eq!(
            memory[E90_MARKS + 4],
            E90_HIDDEN | E90_NO_GROUP | E90_PASSED
        );

        let Facts { layout, size, .. } = ID_800;
        let mut memory = vec![0; size];
        let narrow = Channel {
            name: "D-0(*1".into(),
            wide: false,
            ..code
        };
        layout.write(&mut memory, 1, Some(&narrow));
        assert_eq!(layout.channel(&memory, 1), Some(narrow));
        assert_eq!(memory[0x20 + 21], C208_NARROW);
    }
}
