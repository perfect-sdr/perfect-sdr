// SPDX-License-Identifier: MPL-2.0

//! The Yaesu VX-7 and VX-5, the older ones that copy their memory like those in `vx.rs`.
//!
//! Both have rows of 22 bytes with the name in them and frequencies in whole kHz. The VX-7 keeps whether a channel is
//! there in four bits like the VX-6, the VX-5 in a byte for each. Neither says what it is at the beginning.

use std::ops::Range;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Speech};
use crate::vx::{VX6, distance, is_between, khz, khz_bytes};
use crate::yaesu::{Copied, Hand, Parts};

const ROW: usize = 22;
const WAY: usize = 1;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const WRITTEN: u8 = 3;
const RECEIVE: usize = 2;
const NAME: usize = 6;
const LETTERS: usize = 8;
/// The place of the step of 12.5 kHz in the list of both.
const TWELVE: u8 = 2;
/// From the lowest to the highest. Two of them are in the middle.
const POWERS: [Power; 4] = [Power::Low, Power::Middle, Power::Middle, Power::High];

pub(crate) const KHZ: &str = "The radio only has frequencies in whole kHz or in steps of 6.25 kHz";
pub(crate) const UNSENT: &str = "The radio cannot wait for a tone or a code that it does not send";

pub(crate) fn sum_up(memory: &mut [u8], from: usize, at: usize) {
    memory[at] = memory[from..at]
        .iter()
        .fold(0, |sum, b| sum.wrapping_add(*b));
}

/// The way to the frequency it sends on, and what is kept for it in kHz.
pub(crate) fn way(channel: &Channel) -> (u8, u32) {
    let send = channel.send.unwrap_or(channel.receive);
    let far = send.abs_diff(channel.receive);
    match send {
        _ if far == 0 => (0, 0),
        _ if far.is_multiple_of(1000) && send > channel.receive => (ABOVE, far / 1000),
        _ if far.is_multiple_of(1000) => (BELOW, far / 1000),
        _ => (WRITTEN, send / 1000),
    }
}

pub(crate) fn send(receive: u32, way: u8, kept: u32) -> Option<u32> {
    match way {
        BELOW => receive.checked_sub(kept * 1000),
        ABOVE => receive.checked_add(kept * 1000),
        WRITTEN => Some(distance(kept)),
        _ => Some(receive),
    }
}

/// Whether both frequencies can be kept in whole kHz.
pub(crate) fn keeps(channel: &Channel) -> bool {
    let is_kept = |frequency: u32| distance(frequency / 1000) == frequency;
    let send = channel.send.unwrap_or(channel.receive);
    let far = send.abs_diff(channel.receive);
    is_kept(channel.receive) && (far.is_multiple_of(1000) || is_kept(send))
}

pub(crate) struct Vx7;

const NUMBERS_7: Range<usize> = 1..451;
const SIZE_7: usize = 16211;
/// Sums over parts of the settings, and one over everything.
const SUMS_7: [(usize, usize); 3] = [(0x0592, 0x0611), (0x0612, 0x0691), (0, SIZE_7 - 1)];
/// Four bits for each channel, the lower ones for the first of two.
const MARKS_7: usize = 0x1202;
const SHOWN_ONE: u8 = 1;
const THERE: u8 = 2;
const PASSED: u8 = 4;
const ROWS_7: usize = 0x1322;
/// What a row that was never used has at its beginning and beside its mode.
const FRESH_7: (u8, u8) = (5, 0x30);
const MODE_7: usize = 5;
const DISTANCE_7: usize = 15;
const TONE_7: usize = 18;
const CODE_7: usize = 19;
/// Which tones count, and a bit that gives the same numbers another meaning.
const SQUELCH_7: usize = 20;
const CROSSED: u8 = 4;
const SPACE_7: u8 = 10;
/// Only two of the powers are there between these frequencies.
const WEAK: Range<u32> = 222_000_000..225_000_001;

const SHOWN_7: &[u8] =
    b"0123456789 ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz.,:;!\"#$%&'()*+-.=<>?@[?]^_\\{|}";

pub(crate) const VX7: Facts = Facts {
    model: "VX-7",
    numbers: NUMBERS_7,
    letters: LETTERS,
    size: SIZE_7,
    read: &[0..SIZE_7],
    layout: &Vx7,
    speech: Speech::Copied(&Copied {
        model: b"",
        parts: Parts::Rest(&[10, 8], 8),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold MON-F, so that it shows CLONE",
            give: "Press BAND on the radio",
            take: "Press V/M on the radio so that it shows CLONE WAIT",
        },
    }),
    has_small_letters: true,
    ..VX6
};

impl Vx7 {
    fn row(number: usize) -> usize {
        ROWS_7 + (number - NUMBERS_7.start) * ROW
    }

    fn marks(number: usize) -> (usize, u8) {
        let place = number - NUMBERS_7.start;
        (MARKS_7 + place / 2, (place % 2 * 4) as u8)
    }

    fn mark(memory: &[u8], number: usize) -> u8 {
        let (at, shift) = Self::marks(number);
        memory[at] >> shift & 0x0f
    }

    fn sum_up(memory: &mut [u8]) {
        for (from, at) in SUMS_7 {
            sum_up(memory, from, at);
        }
    }
}

impl Layout for Vx7 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = Self::row(number);
        vec![row..row + ROW]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let (at, shift) = Self::marks(number);
        vec![(at, 0x0f << shift)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = Self::mark(memory, number);
        if mark & SHOWN_ONE == 0 || mark & THERE == 0 {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let receive = Some(distance(khz(&row[RECEIVE..])?)).filter(|f| *f > 0)?;
        let kept = khz(&row[DISTANCE_7..]).unwrap_or(0);
        let tone = Tone::at(1, row[TONE_7] & 0x3f);
        let code = Tone::at(2, row[CODE_7] & 0x7f);
        let (send_tone, receive_tone) = match (row[SQUELCH_7] & CROSSED != 0, row[SQUELCH_7] & 3) {
            (false, 1) => (tone, Tone::None),
            (false, 2) => (tone, tone),
            (false, 3) => (code, code),
            (true, 0) => (code, Tone::None),
            (true, 1) => (tone, code),
            (true, 2) => (code, tone),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME..NAME + LETTERS].iter();
        let letters = letters.map_while(|l| SHOWN_7.get(usize::from(*l)));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send(receive, row[WAY] >> 4 & 3, kept),
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[WAY] >> 6)],
            wide: true,
            scan: mark & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let (at, shift) = Self::marks(number);
        let Some(channel) = channel else {
            // It stays where it is and is only not shown any more.
            memory[at] &= !(SHOWN_ONE << shift);
            Self::sum_up(memory);
            return;
        };
        let is_new = Self::mark(memory, number) & THERE == 0;
        let is_first = old.is_none();
        let old = old.unwrap_or_default();
        let place = Self::row(number);
        let row = &mut memory[place..place + ROW];
        if is_new {
            row.fill(0);
            (row[0], row[MODE_7]) = FRESH_7;
        }
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(channel.receive / 1000));
        if is_first || (channel.send, channel.receive) != (old.send, old.receive) {
            let (way, kept) = way(channel);
            row[WAY] = row[WAY] & !0x30 | way << 4;
            row[DISTANCE_7..DISTANCE_7 + 3].copy_from_slice(&khz_bytes(kept));
        }
        if is_between(channel.receive) {
            row[WAY] = row[WAY] & 0xf0 | TWELVE;
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_first || tones != (old.send_tone, old.receive_tone) {
            let is_code = |tone: Tone| matches!(tone, Tone::Dcs(..));
            let (send, receive) = tones;
            let squelch = match (send, receive) {
                (Tone::None, _) => 0,
                (_, Tone::None) if is_code(send) => CROSSED,
                (_, Tone::None) => 1,
                _ => match (is_code(send), is_code(receive)) {
                    (false, false) => 2,
                    (true, true) => 3,
                    (false, true) => CROSSED | 1,
                    (true, false) => CROSSED | 2,
                },
            };
            row[SQUELCH_7] = row[SQUELCH_7] & !(CROSSED | 3) | squelch;
            for tone in [receive, send] {
                match tone.place() {
                    Ok((1, at)) => row[TONE_7] = row[TONE_7] & 0xc0 | at,
                    Ok((2, at)) => row[CODE_7] = row[CODE_7] & 0x80 | at,
                    _ => {}
                }
            }
        }
        if is_first || channel.power != old.power || WEAK.contains(&channel.receive) {
            let power = POWERS.iter().rposition(|p| *p == channel.power);
            let most = if WEAK.contains(&channel.receive) {
                1
            } else {
                3
            };
            row[WAY] = row[WAY] & 0x3f | (power.unwrap_or(3).min(most) as u8) << 6;
        }
        if is_first || channel.name != old.name {
            let name = &mut row[NAME..NAME + LETTERS];
            name.fill(SPACE_7);
            for (to, letter) in name.iter_mut().zip(channel.name.bytes()) {
                let at = SHOWN_7.iter().position(|s| *s == letter);
                *to = at.map_or(SPACE_7, |a| a as u8);
            }
        }
        let mut mark = Self::mark(memory, number) | SHOWN_ONE | THERE;
        mark = mark & !PASSED | if channel.scan { 0 } else { PASSED };
        memory[at] = memory[at] & !(0x0f << shift) | mark << shift;
        Self::sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let mark = Self::mark(memory, number);
        mark & SHOWN_ONE == 0 || mark & THERE == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        if !keeps(channel) {
            return Err(KHZ.into());
        }
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        let is_code = |tone: Tone| matches!(tone, Tone::Dcs(..));
        let (send, receive) = (channel.send_tone, channel.receive_tone);
        let problem = match (send, receive) {
            (_, Tone::None) => return Ok(()),
            (Tone::None, _) => UNSENT,
            _ if is_code(send) == is_code(receive) && send != receive => {
                "The radio has one tone and one code for a channel, not two different ones"
            }
            _ => return Ok(()),
        };
        Err(problem.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        SHOWN_7
    }
}

pub(crate) struct Vx5;

const NUMBERS_5: Range<usize> = 1..221;
const SIZE_5: usize = 8123;
/// A byte for each channel.
const MARKS_5: usize = 0x012a;
const USED: u8 = 1;
const SEEN: u8 = 2;
const PASSED_5: u8 = 4;
const ROWS_5: usize = 0x026a;
const NARROW: u8 = 0x20;
/// The picture beside the name in the higher bits, here the one that new channels get.
const PICTURE: usize = 5;
const CABINET: u8 = 12 << 2;
const DISTANCE_5: usize = 14;
/// Which tones count in the highest four bits, the power in the next two and the way in the lowest.
const SQUELCH_5: usize = 17;
const TONE_5: usize = 18;
const CODE_5: usize = 19;
/// Tones that came later and that it does not have. Its list counts the others.
const LATER: [u16; 11] = [
    1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995, 2065, 2291, 2541,
];

pub(crate) const VX5: Facts = Facts {
    model: "VX-5",
    numbers: NUMBERS_5,
    letters: LETTERS,
    bands: &[
        (500_000, 16_000_000),
        (48_000_000, 729_000_000),
        (800_000_000, 999_000_000),
    ],
    size: SIZE_5,
    read: &[0..SIZE_5],
    layout: &Vx5,
    speech: Speech::Copied(&Copied {
        model: b"",
        parts: Parts::Rest(&[10, 16], 8),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold F/W, so that it shows CLONE",
            give: "Press VFO on the radio",
            take: "Press MR on the radio so that it shows CLONE WAIT",
        },
    }),
    has_small_letters: true,
    ..VX6
};

impl Vx5 {
    fn row(number: usize) -> usize {
        ROWS_5 + (number - NUMBERS_5.start) * ROW
    }

    fn mark(number: usize) -> usize {
        MARKS_5 + number - NUMBERS_5.start
    }

    fn old_tones() -> impl Iterator<Item = u16> {
        TONES.iter().copied().filter(|t| !LATER.contains(t))
    }
}

impl Layout for Vx5 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let (row, mark) = (Self::row(number), Self::mark(number));
        vec![mark..mark + 1, row..row + ROW]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = memory[Self::mark(number)];
        if mark & USED == 0 || mark & SEEN == 0 {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let receive = Some(distance(khz(&row[RECEIVE..])?)).filter(|f| *f > 0)?;
        let kept = khz(&row[DISTANCE_5..]).unwrap_or(0);
        let tone = Self::old_tones().nth(usize::from(row[TONE_5] & 0x3f));
        let tone = tone.map_or(Tone::None, Tone::Ctcss);
        let code = Tone::at(2, row[CODE_5] & 0x7f);
        let (send_tone, receive_tone) = match row[SQUELCH_5] >> 4 & 3 {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            3 => (code, code),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME..NAME + LETTERS].iter();
        let letters = letters.filter(|l| (0x20..0x7f).contains(*l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send(receive, row[SQUELCH_5] & 3, kept),
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[SQUELCH_5] >> 2 & 3)],
            wide: row[0] & NARROW == 0,
            scan: mark & PASSED_5 == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let mark = Self::mark(number);
        let Some(channel) = channel else {
            // It stays where it is and is only not shown any more.
            memory[mark] &= !SEEN;
            sum_up(memory, 0, SIZE_5 - 1);
            return;
        };
        let is_new = memory[mark] & USED == 0;
        let is_first = old.is_none();
        let old = old.unwrap_or_default();
        let place = Self::row(number);
        let row = &mut memory[place..place + ROW];
        if is_new {
            row.fill(0);
            row[PICTURE] = CABINET;
        }
        row[0] = row[0] & !NARROW | if channel.wide { 0 } else { NARROW };
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(channel.receive / 1000));
        if is_first || (channel.send, channel.receive) != (old.send, old.receive) {
            let (way, kept) = way(channel);
            row[SQUELCH_5] = row[SQUELCH_5] & !3 | way;
            row[DISTANCE_5..DISTANCE_5 + 3].copy_from_slice(&khz_bytes(kept));
        }
        if is_between(channel.receive) {
            row[WAY] = row[WAY] & 0xf0 | TWELVE;
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_first || tones != (old.send_tone, old.receive_tone) {
            let squelch = match tones {
                (Tone::None, _) => 0,
                (Tone::Dcs(..), _) => 3,
                (_, Tone::None) => 1,
                _ => 2,
            };
            row[SQUELCH_5] = row[SQUELCH_5] & 0x0f | squelch << 4;
            match channel.send_tone {
                Tone::Ctcss(tone) => {
                    let at = Self::old_tones().position(|t| t == tone).unwrap_or(0);
                    row[TONE_5] = row[TONE_5] & 0xc0 | at as u8;
                }
                tone => {
                    if let Ok((2, at)) = tone.place() {
                        row[CODE_5] = row[CODE_5] & 0x80 | at;
                    }
                }
            }
        }
        if is_first || channel.power != old.power {
            let power = POWERS.iter().rposition(|p| *p == channel.power);
            row[SQUELCH_5] = row[SQUELCH_5] & !0x0c | (power.unwrap_or(3) as u8) << 2;
        }
        if is_first || channel.name != old.name {
            let name = &mut row[NAME..NAME + LETTERS];
            name.fill(b' ');
            for (to, letter) in name.iter_mut().zip(channel.name.bytes()) {
                *to = if (0x20..0x7f).contains(&letter) {
                    letter
                } else {
                    b' '
                };
            }
        }
        memory[mark] |= USED | SEEN;
        memory[mark] = memory[mark] & !PASSED_5 | if channel.scan { 0 } else { PASSED_5 };
        sum_up(memory, 0, SIZE_5 - 1);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let mark = memory[Self::mark(number)];
        mark & USED == 0 || mark & SEEN == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => !LATER.contains(&tone),
            Tone::Dcs(_, is_turned) => !is_turned,
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        if !keeps(channel) {
            return Err(KHZ.into());
        }
        let problem = match (channel.send_tone, channel.receive_tone) {
            (Tone::Dcs(..), Tone::None) => "The radio cannot send a code without waiting for it",
            (_, Tone::None) => return Ok(()),
            (Tone::None, _) => UNSENT,
            (send, receive) if send != receive => {
                "The radio has one tone or one code for a channel, the same in both directions"
            }
            _ => return Ok(()),
        };
        Err(problem.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel() -> Channel {
        Channel {
            name: "Db0xy".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: true,
            scan: false,
            ..Default::default()
        }
    }

    #[test]
    fn rows_of_the_seven() {
        let mut memory = vec![0; SIZE_7];
        let mut channel = channel();
        Vx7.write(&mut memory, 2, Some(&channel));
        let row = &memory[Vx7::row(2)..][..ROW];
        assert_eq!(
            row[..6],
            [5, 3 << 6 | BELOW << 4 | TWELVE, 0x14, 0x56, 0x12, 0x30]
        );
        assert_eq!(row[NAME..NAME + LETTERS], [14, 38, 0, 60, 61, 10, 10, 10]);
        assert_eq!(row[DISTANCE_7..], [0, 6, 0, 8, 0, 1, 0]);
        assert_eq!(memory[MARKS_7], (SHOWN_ONE | THERE | PASSED) << 4);
        assert_eq!(Vx7.channel(&memory, 2).as_ref(), Some(&channel));
        for (from, at) in SUMS_7 {
            let sum = memory[from..at].iter().fold(0u8, |s, b| s.wrapping_add(*b));
            assert_eq!(memory[at], sum);
        }
        channel.send = Some(145_600_000);
        channel.send_tone = Tone::Dcs(23, false);
        channel.receive_tone = Tone::Ctcss(885);
        Vx7.write(&mut memory, 2, Some(&channel));
        let row = &memory[Vx7::row(2)..][..ROW];
        assert_eq!(row[WAY] >> 4 & 3, WRITTEN);
        assert_eq!(row[DISTANCE_7..TONE_7], [0x14, 0x56, 0]);
        assert_eq!(row[SQUELCH_7], CROSSED | 2);
        assert_eq!(Vx7.channel(&memory, 2).as_ref(), Some(&channel));
        // Between these it has only its two low powers.
        channel.receive = 223_500_000;
        channel.send = None;
        Vx7.write(&mut memory, 2, Some(&channel));
        assert_eq!(memory[Vx7::row(2) + WAY] >> 6, 1);
        channel.wide = false;
        assert!(Vx7.fits(&channel).is_err());
        Vx7.write(&mut memory, 2, None);
        assert!(Vx7.is_free(&memory, 2));
    }

    #[test]
    fn rows_of_the_five() {
        let mut memory = vec![0; SIZE_5];
        let mut channel = channel();
        channel.wide = false;
        // The tone after those it does not have.
        channel.send_tone = Tone::Ctcss(1622);
        Vx5.write(&mut memory, 2, Some(&channel));
        let row = &memory[Vx5::row(2)..][..ROW];
        assert_eq!(row[..6], [NARROW, TWELVE, 0x14, 0x56, 0x12, CABINET]);
        assert_eq!(&row[NAME..NAME + LETTERS], b"Db0xy   ");
        assert_eq!(
            row[DISTANCE_5..],
            [0, 6, 0, 1 << 4 | 3 << 2 | BELOW, 26, 0, 0, 0]
        );
        assert_eq!(memory[MARKS_5 + 1], USED | SEEN | PASSED_5);
        assert_eq!(Vx5.channel(&memory, 2).as_ref(), Some(&channel));
        let sum = memory[..SIZE_5 - 1]
            .iter()
            .fold(0u8, |s, b| s.wrapping_add(*b));
        assert_eq!(memory[SIZE_5 - 1], sum);
        assert!(!Vx5.knows(Tone::Ctcss(1598)));
        channel.send_tone = Tone::Dcs(23, false);
        assert!(Vx5.fits(&channel).is_err());
        channel.receive_tone = Tone::Dcs(23, false);
        assert!(Vx5.fits(&channel).is_ok());
        Vx5.write(&mut memory, 2, Some(&channel));
        assert_eq!(Vx5.channel(&memory, 2).as_ref(), Some(&channel));
        Vx5.write(&mut memory, 2, None);
        assert!(Vx5.is_free(&memory, 2));
        assert_eq!(memory[MARKS_5 + 1], USED | PASSED_5);
    }
}
