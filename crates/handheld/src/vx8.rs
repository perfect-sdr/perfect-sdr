// SPDX-License-Identifier: MPL-2.0

//! The Yaesu VX-8 in its three kinds, the FT-70D and the FT-1D to FT5D, which copy their memory like those in `vx.rs`.
//!
//! A channel has 32 bytes with a name of 16 letters in them, and a byte of its own that says whether it is there.
//! Frequencies are whole kHz. The three kinds differ in what they keep for APRS, which is behind the channels.
//! The FT-70D came later: it has the same rows in other places, shows six letters of a name as they are, and knows narrow
//! channels and a tone in one direction with a code in the other. The FT-1D, FT2D, FT3D and FT5D have twice the
//! memory, the rows where the FT-70D has them, and narrow channels. All but the FT-1D keep the letters of a name as
//! they are. The FTM-3200D and FTM-7250D for cars have 199 such rows.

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

pub(crate) struct Vx8 {
    marks: usize,
    rows: usize,
    sums: &'static [(usize, usize)],
    /// The FT-70D.
    is_later: bool,
    /// Those after the VX-8: narrow channels, and 12.5 kHz at another place in the list of steps.
    is_newer: bool,
    /// The letters of a name as they are, and not their places in a list.
    is_plain: bool,
    /// Those for cars. `Some` with what stands before a name that is not empty.
    car: Option<u8>,
}

const OLD: Vx8 = Vx8 {
    marks: MARKS,
    rows: ROWS,
    sums: &SUMS,
    is_later: false,
    is_newer: false,
    is_plain: false,
    car: None,
};

const LARGE: usize = 130_507;

const FT1: Vx8 = Vx8 {
    marks: LATER.marks,
    rows: LATER.rows,
    sums: &[SUMS[0], SUMS[1], SUMS[2], SUMS[3], (0, LARGE - 1)],
    is_later: false,
    is_newer: true,
    is_plain: false,
    car: None,
};

const FT2: Vx8 = Vx8 {
    is_plain: true,
    ..FT1
};

/// It keeps what it is set to twice, each with a sum, and one sum over everything.
const LATER: Vx8 = Vx8 {
    marks: 0x280a,
    rows: 0x2d4a,
    sums: &[
        (0x05ca, 0x0609),
        (0x060a, 0x0649),
        (0x064a, 0x06c9),
        (0x06ca, 0x0749),
        (0, SIZE - 1),
    ],
    is_later: true,
    is_newer: true,
    is_plain: true,
    car: None,
};

const FTM32: Vx8 = Vx8 {
    sums: &SUMS,
    is_plain: true,
    car: Some(0x80),
    ..FT1
};

const FTM72: Vx8 = Vx8 {
    car: Some(0),
    ..FTM32
};

const SHOWN_CAR: usize = 8;
const CAR_LETTERS: &[u8] =
    b"0123456789:>=<?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]_abcdefghijklmnopqrstuvwxyz%*+,-/=$ ";
/// The place of 6.25 kHz in the list of steps of those for cars, which begins with a step that the radio finds.
const SIXTH_CAR: u8 = 2;

/// The later one says in the first byte of a row whether it shows the name, and the newer ones whether the channel
/// is narrow.
const NAMED: u8 = 0x80;
const BY_HAND: u8 = 0x40;
const THIN: u8 = 0x20;
/// What a new row of it has: a five in the first byte and a tone to call with of 1600 Hz.
const CALL: usize = 29;
const CALLS: u8 = 13;
/// It finds the step by itself while this bit is set.
const LAST: usize = 31;
const BY_ITSELF: u8 = 0x10;
/// The place of 12.5 kHz in its list of steps.
const TWELVE_LATER: u8 = 4;
/// How it waits and sends, where the old ones only know the first four: nothing, a tone that is sent, a tone in
/// both directions, a code in both.
const CODE_SENT: u8 = 9;
const TONE_THEN_CODE: u8 = 10;
const CODE_THEN_TONE: u8 = 11;
const SHOWN_LATER: usize = 6;
const CAPITALS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ .,:;*#_-/&()@!?^";
/// From the lowest to the highest. It has no zero.
const POWERS_LATER: [Power; 4] = [Power::High, Power::Low, Power::Middle, Power::High];

pub(crate) const VX8R: Facts = Facts {
    model: "VX-8R",
    numbers: NUMBERS,
    letters: 16,
    bands: &[(500_000, 999_900_000)],
    size: SIZE,
    read: &[0..SIZE],
    baud: 38400,
    layout: &OLD,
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

pub(crate) const FT70D: Facts = Facts {
    model: "FT-70D",
    letters: SHOWN_LATER,
    layout: &LATER,
    speech: Speech::Copied(&Copied {
        model: b"AH51G",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: Hand {
            prepare: "Take the battery off, hold AMS and the power key and put the battery back, so that it shows ADMS",
            ..HAND
        },
    }),
    has_small_letters: false,
    ..VX8R
};

pub(crate) const FT1D: Facts = Facts {
    model: "FT-1D",
    also: &["FT-1D R"],
    size: LARGE,
    read: &[0..LARGE],
    layout: &FT1,
    speech: Speech::Copied(&Copied {
        model: b"AH44M",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold F, so that it shows CLONE",
            take: "Press Dx on the radio so that it shows WAIT",
            ..HAND
        },
    }),
    ..VX8R
};

const TOUCHED: Hand = Hand {
    prepare: "Switch the radio on while you hold DISP, so that it shows CLONE",
    give: "Press SEND on the screen of the radio",
    take: "Press RECEIVE on the screen of the radio so that it shows WAIT",
};

pub(crate) const FT2D: Facts = Facts {
    model: "FT2D",
    also: &["FT2D R"],
    layout: &FT2,
    speech: Speech::Copied(&Copied {
        model: b"AH60M",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: TOUCHED,
    }),
    ..FT1D
};

pub(crate) const FT2D_LATER: Facts = Facts {
    model: "FT2D Rv2",
    also: &[],
    speech: Speech::Copied(&Copied {
        model: b"AH60G",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: TOUCHED,
    }),
    ..FT2D
};

pub(crate) const FT3D: Facts = Facts {
    model: "FT3D",
    also: &["FT3D R"],
    speech: Speech::Copied(&Copied {
        model: b"AH72M",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: TOUCHED,
    }),
    ..FT2D
};

pub(crate) const FT5D: Facts = Facts {
    model: "FT5D",
    also: &["FT5D R"],
    speech: Speech::Copied(&Copied {
        model: b"AH82M",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: TOUCHED,
    }),
    ..FT2D
};

const CAR_HAND: Hand = Hand {
    prepare: "Switch the radio on while you hold MHz, so that it shows CLONE",
    give: "Press REV on the radio",
    take: "Press MHz on the radio so that it shows WAIT",
};

pub(crate) const FTM3200D: Facts = Facts {
    model: "FTM-3200D",
    also: &["FTM-3200D R"],
    numbers: 1..200,
    letters: SHOWN_CAR,
    bands: &[(136_000_000, 174_000_000)],
    layout: &FTM32,
    speech: Speech::Copied(&Copied {
        model: b"AH52N",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: CAR_HAND,
    }),
    ..VX8R
};

pub(crate) const FTM7250D: Facts = Facts {
    model: "FTM-7250D",
    also: &["FTM-7250D R"],
    bands: &[(108_000_000, 580_000_000)],
    layout: &FTM72,
    speech: Speech::Copied(&Copied {
        model: b"AH75M",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: Hand {
            give: "Press GM on the radio",
            ..CAR_HAND
        },
    }),
    ..FTM3200D
};

impl Vx8 {
    fn row(&self, number: usize) -> usize {
        self.rows + (number - NUMBERS.start) * ROW
    }

    fn mark(&self, number: usize) -> usize {
        self.marks + number - NUMBERS.start
    }

    fn sum_up(&self, memory: &mut [u8]) {
        for (from, at) in self.sums {
            sum_up(memory, *from, *at);
        }
    }

    /// Whether it takes a tone in one direction with a code in the other, or a code that is only sent.
    fn crosses(&self) -> bool {
        self.is_later || self.car.is_some()
    }

    /// The bits that say how it waits and sends.
    fn kinds(&self) -> u8 {
        if self.is_newer { 0x0f } else { 3 }
    }

    fn powers(&self) -> &'static [Power; 4] {
        if self.is_later || self.car.is_some() {
            &POWERS_LATER
        } else {
            &POWERS
        }
    }

    fn name(&self) -> Range<usize> {
        match (self.is_later, self.car) {
            (true, _) => NAME.start..NAME.start + SHOWN_LATER,
            (_, Some(_)) => NAME.start..NAME.start + SHOWN_CAR,
            _ => NAME,
        }
    }
}

impl Layout for Vx8 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let (row, mark) = (self.row(number), self.mark(number));
        vec![mark..mark + 1, row..row + ROW]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = memory[self.mark(number)];
        if mark & THERE == 0 || mark & SHOWN_ONE == 0 {
            return None;
        }
        let row = &memory[self.row(number)..][..ROW];
        let receive = Some(distance(khz(&row[RECEIVE..])?)).filter(|f| *f > 0)?;
        let kept = khz(&row[DISTANCE..]).unwrap_or(0);
        let tone = Tone::at(1, row[TONE] & 0x3f);
        let code = Tone::at(2, row[CODE] & 0x7f);
        let (send_tone, receive_tone) = match row[SQUELCH] & self.kinds() {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            3 => (code, code),
            CODE_SENT if self.crosses() => (code, Tone::None),
            TONE_THEN_CODE if self.crosses() => (tone, code),
            CODE_THEN_TONE if self.crosses() => (code, tone),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[self.name()].iter().take_while(|l| **l != END);
        // The later one has the letters themselves, the old ones their places in a list.
        let letters = letters.map(|l| match self.is_plain {
            true => Some(*l).filter(|l| l.is_ascii_graphic() || *l == b' '),
            false => SHOWN.get(usize::from(*l)).copied(),
        });
        let name: String = letters.map(|l| char::from(l.unwrap_or(b'.'))).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send(receive, row[WAY] >> 4 & 3, kept),
            receive_tone,
            send_tone,
            power: self.powers()[usize::from(row[SQUELCH] >> 6)],
            wide: !self.is_newer || row[FINE] & THIN == 0,
            scan: mark & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let mark = self.mark(number);
        let Some(channel) = channel else {
            // It stays where it is and is only not shown any more.
            memory[mark] &= !SHOWN_ONE;
            self.sum_up(memory);
            return;
        };
        let is_new = memory[mark] & THERE == 0;
        let is_first = old.is_none();
        let old = old.unwrap_or_default();
        let place = self.row(number);
        let row = &mut memory[place..place + ROW];
        if is_new {
            row.fill(0);
        }
        let is_fine = !channel.receive.is_multiple_of(5000);
        if !self.is_newer {
            row[FINE] = row[FINE] & 0xe0 | if is_fine { BETWEEN } else { 0 };
        } else {
            if is_new {
                row[FINE] = BETWEEN;
            }
            if is_new && self.is_later {
                row[FINE] |= NAMED;
                row[CALL] = CALLS;
            }
            row[FINE] = row[FINE] & !THIN | if channel.wide { 0 } else { THIN };
        }
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(channel.receive / 1000));
        if is_first || (channel.send, channel.receive) != (old.send, old.receive) {
            let (way, kept) = way(channel);
            row[WAY] = row[WAY] & !0x30 | way << 4;
            row[DISTANCE..DISTANCE + 3].copy_from_slice(&khz_bytes(kept));
        }
        let step = match (is_between(channel.receive), is_fine, self.is_newer) {
            (true, _, true) => Some(TWELVE_LATER),
            (true, _, false) => Some(TWELVE),
            (false, true, _) if self.car.is_some() => Some(SIXTH_CAR),
            (false, true, _) => Some(SIXTH),
            _ => None,
        };
        if let Some(step) = step.filter(|s| row[WAY] & 0x0f != *s) {
            row[WAY] = row[WAY] & 0xf0 | step;
            // As when the step is chosen on the radio.
            if self.is_later {
                row[FINE] |= BY_HAND;
                row[LAST] &= !BY_ITSELF;
            }
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_first || tones != (old.send_tone, old.receive_tone) {
            let squelch = match tones {
                (Tone::None, _) => 0,
                (Tone::Dcs(..), Tone::None) if self.crosses() => CODE_SENT,
                (Tone::Dcs(..), Tone::Ctcss(_)) if self.crosses() => CODE_THEN_TONE,
                (Tone::Dcs(..), _) => 3,
                (_, Tone::None) => 1,
                (_, Tone::Dcs(..)) if self.crosses() => TONE_THEN_CODE,
                _ => 2,
            };
            row[SQUELCH] = row[SQUELCH] & !self.kinds() | squelch;
            for tone in [channel.send_tone, channel.receive_tone] {
                match tone.place() {
                    Ok((1, at)) => row[TONE] = row[TONE] & 0xc0 | at,
                    Ok((2, at)) => row[CODE] = row[CODE] & 0x80 | at,
                    _ => {}
                }
            }
        }
        if is_first || channel.power != old.power {
            let power = self.powers().iter().rposition(|p| *p == channel.power);
            row[SQUELCH] = row[SQUELCH] & 0x3f | (power.unwrap_or(3) as u8) << 6;
        }
        if is_first || channel.name != old.name {
            row[NAME].fill(END);
            // Its own letters only, not those of another language.
            row[NAME.start - 2..NAME.start].fill(0);
            if let Some(named) = self.car.filter(|_| !channel.name.trim_end().is_empty()) {
                row[NAME.start - 1] = named;
            }
            for (to, letter) in row[self.name()]
                .iter_mut()
                .zip(channel.name.trim_end().bytes())
            {
                let at = SHOWN.iter().position(|s| *s == letter);
                *to = match self.is_plain {
                    true => letter,
                    false => at.map_or(36, |a| a as u8),
                };
            }
        }
        let is_far = channel.receive < 30_000_000
            || (88_000_001..108_000_000).contains(&channel.receive)
            || channel.receive > 580_000_000;
        let mut flags = memory[mark] & !(PASSED | FIRST_ONLY) | THERE | SHOWN_ONE;
        flags |= if channel.scan { 0 } else { PASSED };
        flags |= if is_far { FIRST_ONLY } else { 0 };
        memory[mark] = flags;
        self.sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let mark = memory[self.mark(number)];
        mark & THERE == 0 || mark & SHOWN_ONE == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        if !keeps(channel) {
            return Err(KHZ.into());
        }
        if !channel.wide && !self.is_newer {
            return Err("The radio has no narrow channels".into());
        }
        let problem = match (channel.send_tone, channel.receive_tone) {
            (Tone::Dcs(..), Tone::None | Tone::Ctcss(_)) if self.crosses() => return Ok(()),
            (Tone::Ctcss(_), Tone::Dcs(..)) if self.crosses() => return Ok(()),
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
        match (self.is_later, self.car) {
            (true, _) => CAPITALS,
            (_, Some(_)) => CAR_LETTERS,
            _ => SHOWN,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_the_later_ones() {
        let mut memory = vec![0; LARGE];
        let mut channel = Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Dcs(23, false),
            power: Power::Low,
            wide: false,
            scan: true,
        };
        LATER.write(&mut memory, 1, Some(&channel));
        let row = &memory[LATER.rows..][..ROW];
        assert_eq!(
            row[..8],
            [
                NAMED | BY_HAND | THIN | BETWEEN,
                1 << 4 | TWELVE_LATER,
                0x14,
                0x56,
                0x12,
                1 << 6 | TONE_THEN_CODE,
                0,
                0
            ]
        );
        assert_eq!(
            row[NAME],
            *b"DB0XY\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff"
        );
        assert_eq!(row[CALL], CALLS);
        assert_eq!(memory[LATER.marks], THERE | SHOWN_ONE);
        assert_eq!(LATER.channel(&memory, 1).as_ref(), Some(&channel));
        for (from, at) in LATER.sums {
            let sum = memory[*from..*at]
                .iter()
                .fold(0u8, |s, b| s.wrapping_add(*b));
            assert_eq!(memory[*at], sum);
        }
        // The larger ones have neither the name shown by a bit nor two kinds of tone in a channel.
        assert!(FT1.fits(&channel).is_err());
        channel.receive_tone = Tone::None;
        channel.name = "Db0xy".into();
        FT1.write(&mut memory, 2, Some(&channel));
        let row = &memory[FT1.row(2)..][..ROW];
        assert_eq!(row[FINE], THIN | BETWEEN);
        assert_eq!(row[NAME][..6], [13, 38, 0, 60, 61, END]);
        assert_eq!(FT1.channel(&memory, 2).as_ref(), Some(&channel));
        assert_eq!(
            memory[LARGE - 1],
            memory[..LARGE - 1]
                .iter()
                .fold(0u8, |s, b| s.wrapping_add(*b))
        );
    }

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
        OLD.write(&mut memory, 2, Some(&channel));
        let row = &memory[OLD.row(2)..][..ROW];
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
        assert_eq!(OLD.channel(&memory, 2).as_ref(), Some(&channel));
        for (from, at) in SUMS {
            let sum = memory[from..at].iter().fold(0u8, |s, b| s.wrapping_add(*b));
            assert_eq!(memory[at], sum);
        }
        // The second tuner does not go up there.
        channel.receive = 868_006_250;
        channel.send = Some(868_006_250);
        channel.scan = true;
        OLD.write(&mut memory, 2, Some(&channel));
        assert_eq!(memory[MARKS + 1], THERE | SHOWN_ONE | FIRST_ONLY);
        assert_eq!(memory[OLD.row(2) + WAY], SIXTH);
        assert_eq!(OLD.channel(&memory, 2).as_ref(), Some(&channel));
        channel.wide = false;
        assert!(OLD.fits(&channel).is_err());
        OLD.write(&mut memory, 2, None);
        assert!(OLD.is_free(&memory, 2));
        assert_eq!(memory[MARKS + 1], THERE | FIRST_ONLY);
    }
}
