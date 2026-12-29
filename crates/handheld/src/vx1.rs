// SPDX-License-Identifier: MPL-2.0

//! The Yaesu VX-1.
//!
//! It copies its whole memory in one go when a key is pressed, and says a byte of its own when it took one. It has
//! two ways to use its memory. Here are the 52 channels of the first one, which have all that a channel can have.
//! The radio keeps a frequency in kHz, so the half kHz of a step of 12.5 kHz is not written down. For each band it
//! has a list of the channels that are in it.

use std::ops::Range;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::yaesu::{self, Copied, Hand, Parts};

const NUMBERS: Range<usize> = 1..53;
pub(crate) const SIZE: usize = 4818;
/// What the radio says when it took everything.
const TAKEN: u8 = 0x21;
/// Two sums: one of the beginning, and one of everything that is taken away from zero.
const SUMMED: Range<usize> = 1..0x00a0;
const SUM: usize = 0x00a0;
const LAST: usize = SIZE - 1;
const ROWS: usize = 0x0bd1;
const ROW: usize = 16;
/// The first rows are the channels that each band comes home to.
const HOMES: usize = 8;
const FAR: usize = 3;
/// Whether the scan passes it, whether the name is shown, how it is heard, where it sends and which tone counts.
const KIND: usize = 6;
const PASSED: u8 = 0x80;
const NAMED: u8 = 0x40;
const BROADCAST: u8 = 1 << 4;
const AIR: u8 = 2 << 4;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const ELSEWHERE: u8 = 3;
/// The power, a clock that is moved, and the step.
const STEP: usize = 7;
const HIGH: u8 = 0x10;
const MOVED: u8 = 0x08;
const STEPS: [u32; 8] = [
    5000, 10_000, 12_500, 15_000, 20_000, 25_000, 50_000, 100_000,
];
const TONE: usize = 8;
const CODE: usize = 9;
const NAME: Range<usize> = 10..16;
const NO_LETTER: u8 = 0x3f;
/// The lists of the bands: 256 bits for each, the lowest bit of a byte first. These are for the other way to use
/// the memory, and then come ours.
const LISTS: usize = 0x10d1;
const OTHERS: usize = 176;
const BANDS: [u32; 9] = [
    76_000_000,
    108_000_000,
    137_000_000,
    170_000_000,
    222_000_000,
    420_000_000,
    470_000_000,
    800_000_000,
    999_000_000,
];
/// The tones that it does not have.
const NO_TONES: [u16; 11] = [
    1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995, 2065, 2291, 2541,
];
const LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ ()+-=*/";
const WHOLE: &str = "The radio keeps frequencies in whole kHz, and the half of a step of 12.5 kHz";
const SAME: &str = "The radio has one tone or one code for a channel, the same in both directions";

pub(crate) const VX1: Facts = Facts {
    model: "VX-1",
    numbers: NUMBERS,
    letters: NAME.end - NAME.start,
    bands: &[(76_000_000, 999_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: false,
    size: SIZE,
    read: &[0..SIZE],
    piece: 32,
    // It only takes everything at once.
    block: SIZE,
    layout: &Rows,
    speech: Speech::Copied(&Copied {
        model: b"",
        parts: Parts::Whole(TAKEN),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold FW, so that it shows CLONE",
            give: "Press the key with the arrow down on the radio so that it shows CLN OUT",
            take: "Press the key with the arrow up on the radio so that it shows CLN IN",
        },
    }),
    also: &[],
    // What it is, is kept beside the memory: nothing in the memory says it for sure.
    name: Named::Nowhere,
    ..yaesu::VX170
};

/// Whether a file of this length is of this radio: it names its maker.
pub(crate) fn is_vx1(file: &[u8]) -> bool {
    file.get(0x00e6..0x00eb) == Some(b"YAESU")
}

/// Whether both sums are right.
pub(crate) fn adds_up(memory: &[u8]) -> bool {
    let mut again = memory.to_vec();
    Rows::sum_up(&mut again);
    memory.len() == SIZE && again == memory
}

struct Rows;

/// Digits, two in a byte, the last ones first.
fn number_of(bytes: &[u8]) -> Option<u32> {
    bytes.iter().rev().try_fold(0, |number, byte| {
        let (tens, ones) = (u32::from(byte >> 4), u32::from(byte & 0x0f));
        (tens < 10 && ones < 10).then_some(number * 100 + tens * 10 + ones)
    })
}

fn digits(mut number: u32, to: &mut [u8]) {
    for byte in to {
        *byte = (((number / 10 % 10) << 4) | (number % 10)) as u8;
        number /= 100;
    }
}

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + (HOMES + number - 1) * ROW;
        start..start + ROW
    }

    fn sum_up(memory: &mut [u8]) {
        let add = |sum: u8, b: &u8| sum.wrapping_add(*b);
        memory[SUM] = memory[SUMMED].iter().fold(0, add);
        memory[LAST] = memory[1..LAST].iter().fold(0, add).wrapping_neg();
    }

    fn tones() -> impl Iterator<Item = u16> {
        TONES.into_iter().filter(|t| !NO_TONES.contains(t))
    }

    /// Which tone or code counts, as the radio says it: `None` if it cannot have that.
    fn squelch(channel: &Channel) -> Option<u8> {
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) => Some(0),
            (Tone::Ctcss(_), Tone::None) => Some(1),
            (send @ Tone::Ctcss(_), receive) if send == receive => Some(2),
            (send @ Tone::Dcs(_, false), receive) if send == receive => Some(3),
            _ => None,
        }
    }

    /// In which band a frequency is.
    fn band(frequency: u32) -> Option<usize> {
        BANDS
            .windows(2)
            .position(|b| (b[0]..b[1]).contains(&frequency))
    }

    /// Puts the channel on the list of this band and takes it off all others.
    fn list(memory: &mut [u8], number: usize, band: Option<usize>) {
        for list in 0..BANDS.len() - 1 {
            let bit = OTHERS + HOMES + list * 256 + number - 1;
            let (byte, mask) = (LISTS + bit / 8, 1u8 << (bit % 8));
            match band == Some(list) {
                true => memory[byte] |= mask,
                false => memory[byte] &= !mask,
            }
        }
    }

    /// What the radio keeps of a frequency, if it can.
    fn kept(frequency: u32) -> Option<u32> {
        let is_half = frequency % 1000 == 500 && frequency.is_multiple_of(12_500);
        (frequency.is_multiple_of(1000) || is_half).then_some(frequency / 1000)
    }

    /// The frequency in Hz, with the half kHz that the radio does not keep.
    fn hz(khz: u32) -> Option<u32> {
        let hz = khz.checked_mul(1000)?;
        Some(if (hz + 500).is_multiple_of(12_500) {
            hz + 500
        } else {
            hz
        })
    }

    /// Where it sends, and what the radio keeps for that: nothing, a distance or a frequency.
    fn way(channel: &Channel) -> Option<(u8, u32)> {
        let receive = channel.receive;
        let send = channel.send.unwrap_or(receive);
        let far = send.abs_diff(receive);
        match send {
            send if send == receive => Some((0, 0)),
            send if far.is_multiple_of(1000) && far < 100_000_000 => {
                Some((if send < receive { BELOW } else { ABOVE }, far / 1000))
            }
            send => send
                .is_multiple_of(1000)
                .then_some((ELSEWHERE, send / 1000)),
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = Self::hz(number_of(&row[..FAR])?)?;
        let far = number_of(&row[FAR..KIND])?.checked_mul(1000)?;
        let tone = Self::tones().nth(usize::from(row[TONE] & 0x3f));
        let tone = tone.map_or(Tone::None, Tone::Ctcss);
        let code = Tone::at(2, row[CODE]);
        let (send_tone, receive_tone) = match row[KIND] & 3 {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            3 => (code, code),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter().take_while(|l| **l != NO_LETTER);
        let letters = letters.map(|l| LETTERS.get(usize::from(*l)).copied().unwrap_or(b' '));
        let name: String = letters.map(char::from).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[KIND] >> 2 & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                ELSEWHERE => Some(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: match row[STEP] & HIGH {
                0 => Power::Low,
                _ => Power::High,
            },
            wide: true,
            scan: row[KIND] & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let Some(channel) = channel else {
            // The radio only marks the row.
            memory[Self::row(number).start] = 0xff;
            Self::list(memory, number, None);
            Self::sum_up(memory);
            return;
        };
        let is_new = self.is_free(memory, number);
        let row = &mut memory[Self::row(number)];
        let receive = channel.receive;
        let band = Self::band(receive);
        if is_new {
            row.fill(0);
            // Radio and airplanes are heard in their own ways.
            row[KIND] = match band {
                Some(0) => BROADCAST,
                Some(1) => AIR,
                _ => 0,
            };
        }
        digits(receive / 1000, &mut row[..FAR]);
        let (way, far) = Self::way(channel).unwrap_or((0, 0));
        digits(far, &mut row[FAR..KIND]);
        let kind = Self::squelch(channel).unwrap_or(0);
        match channel.send_tone {
            Tone::Ctcss(tone) => {
                let place = Self::tones().position(|t| t == tone).unwrap_or(0) as u8;
                row[TONE] = row[TONE] & 0xc0 | place;
            }
            Tone::Dcs(..) => row[CODE] = channel.send_tone.place().map_or(0, |p| p.1),
            Tone::None => {}
        }
        let name = channel.name.trim_end();
        let passed = if channel.scan { 0 } else { PASSED };
        let named = if name.is_empty() { 0 } else { NAMED };
        row[KIND] = row[KIND] & 0x30 | passed | named | way << 2 | kind;
        // A step that the frequency is on, the one it had if that still fits.
        let fits = |step: &u32| receive.is_multiple_of(*step);
        let had = usize::from(row[STEP] & 7);
        let step = match fits(&STEPS[had]) && !is_new {
            true => had,
            false => STEPS.iter().position(fits).unwrap_or(0),
        };
        let high = if channel.power == Power::Low { 0 } else { HIGH };
        row[STEP] = row[STEP] & !(HIGH | MOVED | 7) | high | step as u8;
        row[NAME].fill(NO_LETTER);
        for (to, letter) in row[NAME].iter_mut().zip(name.bytes()) {
            let letter = letter.to_ascii_uppercase();
            let at = LETTERS.iter().position(|s| *s == letter);
            *to = at.map_or(NO_LETTER, |a| a as u8);
        }
        Self::list(memory, number, band);
        Self::sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number).start] == 0xff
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
        if Self::kept(channel.receive).is_none() || Self::way(channel).is_none() {
            return Err(WHOLE.into());
        }
        Self::squelch(channel).map(|_| ()).ok_or(SAME.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_as_the_radio_has_it() {
        let mut memory = vec![0; SIZE];
        for number in NUMBERS {
            Rows.write(&mut memory, number, None);
            assert!(Rows.is_free(&memory, number));
        }
        let channel = Channel {
            name: "DB0XYZ".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: true,
            scan: false,
        };
        assert!(Rows.fits(&channel).is_ok());
        Rows.write(&mut memory, 2, Some(&channel));
        assert_eq!(Rows.channel(&memory, 2), Some(channel.clone()));
        let row = ROWS + 9 * ROW;
        assert_eq!(
            memory[row..row + ROW],
            [
                0x12, 0x56, 0x14, 0, 0x06, 0, 0xc6, 0x12, 8, 0, 13, 11, 0, 33, 34, 35
            ]
        );
        // It is on the list of the band for 2 m, and on no other.
        let bit = OTHERS + HOMES + 2 * 256 + 1;
        assert_eq!(memory[LISTS + bit / 8], 1 << (bit % 8));
        assert_eq!(memory[LISTS + (bit + 256) / 8], 0);
        assert!(adds_up(&memory));
        let sum = memory[1..LAST].iter().fold(0u8, |s, b| s.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(memory[LAST]), 0);
        memory[0x0100] ^= 1;
        assert!(!adds_up(&memory));
        memory[0x0100] ^= 1;
        let far = Channel {
            name: String::new(),
            receive: 433_500_000,
            send: Some(145_500_000),
            send_tone: Tone::Dcs(23, false),
            receive_tone: Tone::Dcs(23, false),
            power: Power::Low,
            scan: true,
            ..channel.clone()
        };
        Rows.write(&mut memory, 2, Some(&far));
        assert_eq!(Rows.channel(&memory, 2), Some(far));
        assert_eq!(memory[row + KIND], ELSEWHERE << 2 | 3);
        assert_eq!(memory[LISTS + bit / 8], 0);
        Rows.write(&mut memory, 2, None);
        assert_eq!(memory[LISTS + (bit + 3 * 256) / 8], 0);
        let fine = Channel {
            receive: 145_606_250,
            ..channel.clone()
        };
        assert!(Rows.fits(&fine).is_err());
        let narrow = Channel {
            wide: false,
            ..channel
        };
        assert!(Rows.fits(&narrow).is_err());
    }
}
