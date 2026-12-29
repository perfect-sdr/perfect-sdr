// SPDX-License-Identifier: MPL-2.0

//! The Yaesu VX-8 in its three kinds, which copy their memory like those in `vx.rs`.
//!
//! A channel has 32 bytes with a name of 16 letters in them, and a byte of its own that says whether it is there.
//! Frequencies are whole kHz. The three kinds differ in what they keep for APRS, which is behind the channels.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Speech};
use crate::vx::{VX6, distance, is_between, khz, khz_bytes};
use crate::vx7::{KHZ, UNSENT, keeps, send, sum_up, way};
use crate::yaesu::{Copied, Hand, Parts};

const NUMBERS: Range<usize> = 1..901;
const SIZE: usize = 65227;
/// Sums over what each of its tuners is set to, and one over everything.
const SUMS: [(usize, usize); 5] = [
    (0x064a, 0x06c9),
    (0x06ca, 0x0749),
    (0x074a, 0x07c9),
    (0x07ca, 0x0849),
    (0, SIZE - 1),
];
/// A byte for each channel.
const MARKS: usize = 0x2c4a;
const THERE: u8 = 1;
const SHOWN_ONE: u8 = 2;
const PASSED: u8 = 4;
/// Not for the second tuner, which does not reach every frequency.
const FIRST_ONLY: u8 = 0x80;
const ROWS: usize = 0x328a;
const ROW: usize = 32;
/// What frequencies between the steps of 5 kHz need so that the radio is really on them.
const FINE: usize = 0;
const BETWEEN: u8 = 5;
const WAY: usize = 1;
/// The places of the steps of 6.25 and 12.5 kHz in its list.
const SIXTH: u8 = 1;
const TWELVE: u8 = 5;
const RECEIVE: usize = 2;
/// The power in the highest two bits and which tones count in the lowest two.
const SQUELCH: usize = 5;
const NAME: Range<usize> = 8..24;
const DISTANCE: usize = 24;
const TONE: usize = 27;
const CODE: usize = 28;
const END: u8 = 0xff;
/// From the lowest to the highest. Two of them are in the middle.
const POWERS: [Power; 4] = [Power::Low, Power::Middle, Power::Middle, Power::High];

const SHOWN: &[u8] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz.,:;*#_-/&()@!?^";

const HAND: Hand = Hand {
    prepare: "Switch the radio on while you hold F/W, so that it shows CLONE",
    give: "Press BAND on the radio",
    take: "Press MODE on the radio so that it shows WAIT",
};

pub(crate) struct Vx8;

pub(crate) const VX8R: Facts = Facts {
    model: "VX-8R",
    numbers: NUMBERS,
    letters: 16,
    bands: &[(500_000, 999_900_000)],
    size: SIZE,
    read: &[0..SIZE],
    baud: 38400,
    layout: &Vx8,
    speech: Speech::Copied(&Copied {
        model: b"AH029",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: HAND,
    }),
    has_small_letters: true,
    ..VX6
};

pub(crate) const VX8DR: Facts = Facts {
    model: "VX-8DR",
    speech: Speech::Copied(&Copied {
        model: b"AH29D",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: HAND,
    }),
    ..VX8R
};

pub(crate) const VX8GE: Facts = Facts {
    model: "VX-8GE",
    speech: Speech::Copied(&Copied {
        model: b"AH041",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: HAND,
    }),
    ..VX8R
};

impl Vx8 {
    fn row(number: usize) -> usize {
        ROWS + (number - NUMBERS.start) * ROW
    }

    fn mark(number: usize) -> usize {
        MARKS + number - NUMBERS.start
    }

    fn sum_up(memory: &mut [u8]) {
        for (from, at) in SUMS {
            sum_up(memory, from, at);
        }
    }
}

impl Layout for Vx8 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let (row, mark) = (Self::row(number), Self::mark(number));
        vec![mark..mark + 1, row..row + ROW]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = memory[Self::mark(number)];
        if mark & THERE == 0 || mark & SHOWN_ONE == 0 {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let receive = Some(distance(khz(&row[RECEIVE..])?)).filter(|f| *f > 0)?;
        let kept = khz(&row[DISTANCE..]).unwrap_or(0);
        let tone = Tone::at(1, row[TONE] & 0x3f);
        let code = Tone::at(2, row[CODE] & 0x7f);
        let (send_tone, receive_tone) = match row[SQUELCH] & 3 {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            3 => (code, code),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter().take_while(|l| **l != END);
        let letters = letters.map(|l| SHOWN.get(usize::from(*l)).copied());
        let name: String = letters.map(|l| char::from(l.unwrap_or(b'.'))).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send(receive, row[WAY] >> 4 & 3, kept),
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[SQUELCH] >> 6)],
            wide: true,
            scan: mark & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let mark = Self::mark(number);
        let Some(channel) = channel else {
            // It stays where it is and is only not shown any more.
            memory[mark] &= !SHOWN_ONE;
            Self::sum_up(memory);
            return;
        };
        let is_new = memory[mark] & THERE == 0;
        let is_first = old.is_none();
        let old = old.unwrap_or_default();
        let place = Self::row(number);
        let row = &mut memory[place..place + ROW];
        if is_new {
            row.fill(0);
        }
        let is_fine = !channel.receive.is_multiple_of(5000);
        row[FINE] = row[FINE] & 0xe0 | if is_fine { BETWEEN } else { 0 };
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(channel.receive / 1000));
        if is_first || (channel.send, channel.receive) != (old.send, old.receive) {
            let (way, kept) = way(channel);
            row[WAY] = row[WAY] & !0x30 | way << 4;
            row[DISTANCE..DISTANCE + 3].copy_from_slice(&khz_bytes(kept));
        }
        if is_between(channel.receive) {
            row[WAY] = row[WAY] & 0xf0 | TWELVE;
        } else if is_fine {
            row[WAY] = row[WAY] & 0xf0 | SIXTH;
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_first || tones != (old.send_tone, old.receive_tone) {
            let squelch = match tones {
                (Tone::None, _) => 0,
                (Tone::Dcs(..), _) => 3,
                (_, Tone::None) => 1,
                _ => 2,
            };
            row[SQUELCH] = row[SQUELCH] & !3 | squelch;
            match channel.send_tone.place() {
                Ok((1, at)) => row[TONE] = row[TONE] & 0xc0 | at,
                Ok((2, at)) => row[CODE] = row[CODE] & 0x80 | at,
                _ => {}
            }
        }
        if is_first || channel.power != old.power {
            let power = POWERS.iter().rposition(|p| *p == channel.power);
            row[SQUELCH] = row[SQUELCH] & 0x3f | (power.unwrap_or(3) as u8) << 6;
        }
        if is_first || channel.name != old.name {
            row[NAME].fill(END);
            // Its own letters only, not those of another language.
            row[NAME.start - 2..NAME.start].fill(0);
            for (to, letter) in row[NAME].iter_mut().zip(channel.name.trim_end().bytes()) {
                let at = SHOWN.iter().position(|s| *s == letter);
                *to = at.map_or(36, |a| a as u8);
            }
        }
        let is_far = channel.receive < 30_000_000
            || (88_000_001..108_000_000).contains(&channel.receive)
            || channel.receive > 580_000_000;
        let mut flags = memory[mark] & !(PASSED | FIRST_ONLY) | THERE | SHOWN_ONE;
        flags |= if channel.scan { 0 } else { PASSED };
        flags |= if is_far { FIRST_ONLY } else { 0 };
        memory[mark] = flags;
        Self::sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let mark = memory[Self::mark(number)];
        mark & THERE == 0 || mark & SHOWN_ONE == 0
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

    fn alphabet(&self) -> &'static [u8] {
        SHOWN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_marks() {
        let mut memory = vec![0; SIZE];
        let mut channel = Channel {
            name: "Db0xy Nord".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: true,
            scan: false,
            ..Default::default()
        };
        Vx8.write(&mut memory, 2, Some(&channel));
        let row = &memory[Vx8::row(2)..][..ROW];
        assert_eq!(
            row[..8],
            [BETWEEN, 1 << 4 | TWELVE, 0x14, 0x56, 0x12, 3 << 6 | 1, 0, 0]
        );
        assert_eq!(
            row[NAME][..11],
            [13, 38, 0, 60, 61, 36, 23, 51, 54, 40, END]
        );
        assert_eq!(row[DISTANCE..], [0, 6, 0, 8, 0, 0, 0, 0]);
        assert_eq!(memory[MARKS + 1], THERE | SHOWN_ONE | PASSED);
        assert_eq!(Vx8.channel(&memory, 2).as_ref(), Some(&channel));
        for (from, at) in SUMS {
            let sum = memory[from..at].iter().fold(0u8, |s, b| s.wrapping_add(*b));
            assert_eq!(memory[at], sum);
        }
        // The second tuner does not go up there.
        channel.receive = 868_006_250;
        channel.send = Some(868_006_250);
        channel.scan = true;
        Vx8.write(&mut memory, 2, Some(&channel));
        assert_eq!(memory[MARKS + 1], THERE | SHOWN_ONE | FIRST_ONLY);
        assert_eq!(memory[Vx8::row(2) + WAY], SIXTH);
        assert_eq!(Vx8.channel(&memory, 2).as_ref(), Some(&channel));
        channel.wide = false;
        assert!(Vx8.fits(&channel).is_err());
        Vx8.write(&mut memory, 2, None);
        assert!(Vx8.is_free(&memory, 2));
        assert_eq!(memory[MARKS + 1], THERE | FIRST_ONLY);
    }
}
