// SPDX-License-Identifier: MPL-2.0

//! The Yaesu FT-8000 for the car.
//!
//! It sends its whole memory when a key is pressed and wants nothing said to it. What it takes goes byte by byte.
//! Each of its two receivers has its own 50 channels of 9 bytes without names: here those of the right one, for
//! 70 cm, follow those of the left one, for 2 m. A channel that is not there keeps one certain frequency and is
//! marked. What a receiver shows right now is kept once more, so that is written too.

use std::ops::Range;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::vx;
use crate::yaesu::{Copied, Hand, Parts};

const SIDE: usize = 50;
pub(crate) const SIZE: usize = 1860;
const MODEL: &[u8] = b"\x00\x01\x26\x21\x00";
const SUM: usize = SIZE - 1;
/// The sum is turned with this.
const TURN: u8 = 0xa5;
const ROW: usize = 9;
/// Where the rows of each receiver begin, and the frequency of a channel that is not there.
const SIDES: [(usize, u32); 2] = [(0x0409, 145_000_000), (0x021f, 433_000_000)];
/// Whether both receivers are on one band, and whether that is the one for 2 m.
const SET: usize = 0x000b;
const ONE_BAND: u8 = 0x10;
const BOTH_LEFT: u8 = 0x04;
/// What each receiver does now, and where that is kept while the other band has both: left, right.
const NOW: [usize; 2] = [0x011b, 0x001b];
const KEPT: [usize; 2] = [0x017a, 0x007a];
/// In what a receiver does: that it is on a channel, that the channel was tuned away from, that it is at home.
const ON_CHANNEL: u8 = 0x80;
const TUNED: u8 = 0x40;
const AT_HOME: u8 = 0x20;
/// The channel as it is shown, and which one it is, counted from nothing.
const SHOWN: usize = 6;
const WHICH: usize = 33;
/// In the first byte: that it is not there, that the scan passes it, where it sends, and the steps of what it
/// sends on and hears.
const KIND: usize = 0;
const GONE: u8 = 0x80;
const PASSED: u8 = 0x40;
const ABOVE: u8 = 1;
const BELOW: u8 = 2;
const ELSEWHERE: u8 = 3;
const TONE: usize = 1;
const RECEIVE: usize = 2;
const FAR: usize = 5;
/// The power, a bell, and that it is heard as airplanes speak.
const LAST: usize = 8;
const BELL: u8 = 0x04;
const AIR: u8 = 0x02;
const POWERS: [Power; 3] = [Power::High, Power::Middle, Power::Low];
/// The tones that it does not have.
const NO_TONES: [u16; 11] = [
    1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995, 2065, 2291, 2541,
];
const OWN_BAND: &str = "The channels 1 to 50 are those of the left receiver, below 280 MHz. Those from 51 on are those of the right one";
const STEPS: &str = "The radio only has frequencies in steps of 2.5 kHz";

pub(crate) const FT8000: Facts = Facts {
    model: "FT-8000R",
    numbers: 1..2 * SIDE + 1,
    letters: 0,
    bands: &[
        (110_000_000, 280_000_000),
        (280_000_000, 550_000_000),
        (750_000_000, 999_000_000),
    ],
    has_power: true,
    has_middle: true,
    can_only_listen: false,
    size: SIZE,
    read: &[0..SIZE],
    baud: 9600,
    piece: 32,
    // It only takes everything at once.
    block: SIZE,
    layout: &Rows,
    speech: Speech::Copied(&Copied {
        model: MODEL,
        parts: Parts::Silent,
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold F/W, until its whole display blinks",
            give: "Press RPT on the radio",
            take: "Press REV on the radio",
        },
    }),
    also: &["FT-8000"],
    // What it is, is kept beside the memory: nothing in the memory says it for sure.
    name: Named::Nowhere,
    ..vx::FT1802
};

/// Whether the sum at the end is right.
pub(crate) fn adds_up(memory: &[u8]) -> bool {
    memory.len() == SIZE && memory[SUM] == Rows::sum(memory)
}

struct Rows;

impl Rows {
    /// The receiver and the place in it, counted from nothing.
    fn side(number: usize) -> (usize, usize) {
        ((number - 1) / SIDE, (number - 1) % SIDE)
    }

    fn row(number: usize) -> Range<usize> {
        let (side, place) = Self::side(number);
        let start = SIDES[side].0 + place * ROW;
        start..start + ROW
    }

    fn tones() -> impl Iterator<Item = u16> {
        TONES.into_iter().filter(|t| !NO_TONES.contains(t))
    }

    fn sum(memory: &[u8]) -> u8 {
        let sum = memory[MODEL.len()..SUM].iter();
        sum.fold(0u8, |sum, b| sum.wrapping_add(*b)) ^ TURN
    }

    /// Three bytes that count steps of 100 Hz.
    fn steps(bytes: &[u8]) -> u32 {
        u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]])
    }

    /// A frequency. Where the radio itself left out the half of a step of 2.5 kHz, it is added again.
    fn hz(bytes: &[u8]) -> u32 {
        let hz = Self::steps(bytes) * 100;
        match hz % 10_000 {
            2000 | 7000 => hz + 500,
            _ => hz,
        }
    }

    fn put(to: &mut [u8], hz: u32) {
        to.copy_from_slice(&(hz / 100).to_be_bytes()[1..]);
    }

    /// Which kind of step a frequency is on, as the radio counts them.
    fn step(hz: u32) -> u8 {
        let is_low = hz < 280_000_000;
        match hz {
            hz if is_low && hz.is_multiple_of(5000) => 0,
            hz if hz.is_multiple_of(6250) => 1,
            hz if !is_low && hz.is_multiple_of(10_000) => 0,
            _ => 1,
        }
    }

    /// Which tone counts, as the radio says it: `None` if it cannot have that.
    fn squelch(channel: &Channel) -> Option<u8> {
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) => Some(0),
            (Tone::Ctcss(_), Tone::None) => Some(1),
            (send @ Tone::Ctcss(_), receive) if send == receive => Some(3),
            _ => None,
        }
    }

    /// Where the channel is kept once more, because a receiver shows it right now.
    fn shown(memory: &[u8], number: usize) -> Vec<usize> {
        let (side, place) = Self::side(number);
        // The band that has no receiver while the other one has both.
        let idle = match memory[SET] {
            set if set & ONE_BAND == 0 => None,
            set if set & BOTH_LEFT != 0 => Some(1),
            _ => Some(0),
        };
        let states = match idle {
            Some(idle) if idle == side => vec![KEPT[side], KEPT[1 - side]],
            Some(_) => NOW.to_vec(),
            None => vec![NOW[side]],
        };
        let is_on = |state: &usize| {
            let does = memory[*state];
            let is_here = does & (TUNED | AT_HOME) == 0 && does & ON_CHANNEL != 0;
            is_here && usize::from(memory[state + WHICH]) == place
        };
        let on = states.into_iter().filter(is_on);
        on.map(|state| state + SHOWN).collect()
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
        let receive = Self::hz(&row[RECEIVE..FAR]);
        let far = Self::steps(&row[FAR..LAST]) * 100;
        let tone = Self::tones().nth(usize::from(row[TONE] & 0x3f));
        let tone = tone.map_or(Tone::None, Tone::Ctcss);
        let (send_tone, receive_tone) = match row[TONE] >> 6 {
            1 => (tone, Tone::None),
            3 => (tone, tone),
            _ => (Tone::None, Tone::None),
        };
        Some(Channel {
            receive,
            send: match row[KIND] >> 4 & 3 {
                ABOVE => receive.checked_add(far),
                BELOW => receive.checked_sub(far),
                ELSEWHERE => Some(Self::hz(&row[FAR..LAST])),
                _ => Some(receive),
            },
            send_tone,
            receive_tone,
            power: *POWERS
                .get(usize::from(row[LAST] >> 6))
                .unwrap_or(&Power::High),
            wide: true,
            scan: row[KIND] & PASSED == 0,
            ..Channel::default()
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let (side, _) = Self::side(number);
        let Some(channel) = channel else {
            let row = &mut memory[Self::row(number)];
            row[KIND] |= GONE;
            Self::put(&mut row[RECEIVE..FAR], SIDES[side].1);
            memory[SUM] = Self::sum(memory);
            return;
        };
        let is_new = self.is_free(memory, number);
        let shown = Self::shown(memory, number);
        let row = &mut memory[Self::row(number)];
        let receive = channel.receive;
        let send = channel.send.unwrap_or(receive);
        let far = send.abs_diff(receive);
        let (way, far) = match send {
            _ if far >= 100_000_000 => (ELSEWHERE, send),
            send if send > receive => (ABOVE, far),
            send if send < receive => (BELOW, far),
            _ => (0, 0),
        };
        Self::put(&mut row[RECEIVE..FAR], receive);
        Self::put(&mut row[FAR..LAST], far);
        let passed = if channel.scan { 0 } else { PASSED };
        row[KIND] = passed | way << 4 | Self::step(send) << 2 | Self::step(receive);
        let kind = Self::squelch(channel).unwrap_or(0);
        let place = match channel.send_tone {
            Tone::Ctcss(tone) => Self::tones().position(|t| t == tone),
            // The one that a new channel of the radio has.
            _ if is_new => Self::tones().position(|t| t == 885),
            _ => None,
        };
        let place = place.map_or(row[TONE] & 0x3f, |p| p as u8);
        row[TONE] = kind << 6 | place;
        let power = POWERS.iter().position(|p| *p == channel.power);
        // Airplanes are heard in their own way. The bell only rings with a tone that is waited for.
        let air = match is_new {
            true if (108_000_000..137_000_000).contains(&receive) => AIR,
            true => 0,
            false => row[LAST] & AIR,
        };
        let bell = if kind == 3 { row[LAST] & BELL } else { 0 };
        row[LAST] = row[LAST] & 0x39 & !BELL | (power.unwrap_or(0) as u8) << 6 | bell | air;
        let row = memory[Self::row(number)].to_vec();
        for at in shown {
            memory[at..at + ROW].copy_from_slice(&row);
        }
        memory[SUM] = Self::sum(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let (side, _) = Self::side(number);
        let row = &memory[Self::row(number)];
        let kept = Self::steps(&row[RECEIVE..FAR]) * 100;
        kept == 0 || row[KIND] & GONE != 0 && kept == SIDES[side].1
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => !NO_TONES.contains(&tone),
            Tone::Dcs(..) => false,
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        if !channel.receive.is_multiple_of(2500) || !send.is_multiple_of(2500) {
            return Err(STEPS.into());
        }
        let same = "The radio has one tone for a channel, the same in both directions";
        Self::squelch(channel).map(|_| ()).ok_or(same.into())
    }

    fn takes(&self, number: usize, channel: &Channel) -> Result<(), String> {
        match (number - 1) / SIDE * SIDE == self.behind(channel.receive) {
            true => Ok(()),
            false => Err(OWN_BAND.into()),
        }
    }

    fn behind(&self, receive: u32) -> usize {
        if receive < 280_000_000 { 0 } else { SIDE }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_of_each_receiver() {
        let mut memory = vec![0; SIZE];
        memory[..MODEL.len()].copy_from_slice(MODEL);
        for number in FT8000.numbers {
            Rows.write(&mut memory, number, None);
            assert!(Rows.is_free(&memory, number));
        }
        let channel = Channel {
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: true,
            scan: false,
            ..Channel::default()
        };
        assert!(Rows.fits(&channel).is_ok());
        assert!(Rows.takes(2, &channel).is_ok());
        assert!(Rows.takes(51, &channel).is_err());
        // The left receiver shows its second channel right now.
        memory[NOW[0]] = ON_CHANNEL;
        memory[NOW[0] + WHICH] = 1;
        Rows.write(&mut memory, 2, Some(&channel));
        assert_eq!(Rows.channel(&memory, 2), Some(channel.clone()));
        let row = SIDES[0].0 + ROW;
        assert_eq!(
            memory[row..row + ROW],
            [0x65, 0x48, 0x16, 0x37, 0xfd, 0x00, 0x17, 0x70, 0x40]
        );
        assert_eq!(memory[NOW[0] + SHOWN..][..ROW], memory[row..row + ROW]);
        assert!(adds_up(&memory));
        memory[row] ^= 1;
        assert!(!adds_up(&memory));
        memory[row] ^= 1;
        let both = Channel {
            receive: 433_500_000,
            send: Some(145_500_000),
            receive_tone: Tone::Ctcss(885),
            power: Power::Low,
            scan: true,
            ..channel.clone()
        };
        assert!(Rows.takes(51, &both).is_ok());
        Rows.write(&mut memory, 51, Some(&both));
        assert_eq!(Rows.channel(&memory, 51), Some(both.clone()));
        let row = SIDES[1].0;
        assert_eq!(memory[row], ELSEWHERE << 4 | 1);
        assert_eq!(memory[row + TONE], 3 << 6 | 8);
        Rows.write(&mut memory, 51, None);
        assert!(Rows.is_free(&memory, 51));
        assert!(adds_up(&memory));
        let waits = Channel {
            send_tone: Tone::None,
            ..both
        };
        assert!(Rows.fits(&waits).is_err());
        let fine = Channel {
            receive: 145_606_250,
            ..channel
        };
        assert!(Rows.fits(&fine).is_err());
    }
}
