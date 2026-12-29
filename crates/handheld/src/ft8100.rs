// SPDX-License-Identifier: MPL-2.0

//! The Yaesu FT-8100 for the car.
//!
//! It copies its memory when a key is pressed, in many short pieces. Each of its two bands has its own 99 channels
//! of 9 bytes: here those of 70 cm follow those of 2 m. A bit elsewhere says whether a channel is there, but the
//! first one of each band always is.

use std::ops::Range;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Speech};
use crate::vx::{self, distance, khz, khz_bytes};
use crate::yaesu::{Copied, Hand, Parts};

const SIDE: usize = 99;
const SIZE: usize = 2968;
const SUM: usize = SIZE - 1;
const ROW: usize = 9;
/// Where the rows of each band begin, where the bits are that say which are there, and which channel the first
/// bit is for.
const SIDES: [(usize, usize, usize); 2] = [(0x0447, 0x004d, 0), (0x07e6, 0x005a, 1)];
/// The pieces in which it comes: all of them are answered, and a byte follows into which everything is added.
const PIECES: [usize; 219] = {
    let mut pieces = [9; 219];
    let first = [10, 32, 114, 101, 101, 97, 128, 128, 128, 128, 128];
    let mut at = 0;
    while at < first.len() {
        pieces[at] = first[at];
        at += 1;
    }
    pieces
};
/// What only this channel of the row means: the bits around stay empty.
const KIND: usize = 0;
const WAY: usize = 1;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const ELSEWHERE: u8 = 3;
const TONE: usize = 2;
const SENT: u8 = 0x40;
const RECEIVE: usize = 3;
const FAR: usize = 6;
const POWERS: [Power; 3] = [Power::Low, Power::Middle, Power::High];
/// The tones that it does not have.
const NO_TONES: [u16; 11] = [
    1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995, 2065, 2291, 2541,
];
const OWN_BAND: &str =
    "The channels 1 to 99 are those of the band of 2 m, those from 100 on are those of 70 cm";

pub(crate) const FT8100: Facts = Facts {
    model: "FT-8100",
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
    layout: &Rows,
    speech: Speech::Copied(&Copied {
        model: b"\x0a\x01\x01\x07\x08\x02\x01\x01",
        parts: Parts::Paced(&PIECES),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold F/W, so that it shows CLONE",
            give: "Press RPT on the radio",
            take: "Press REV on the radio",
        },
    }),
    also: &["FT-8100R"],
    ..vx::FT1802
};

struct Rows;

impl Rows {
    /// The place in its band, counted from nothing.
    fn side(number: usize) -> (usize, usize) {
        ((number - 1) / SIDE, (number - 1) % SIDE)
    }

    fn row(number: usize) -> Range<usize> {
        let (side, place) = Self::side(number);
        let start = SIDES[side].0 + place * ROW;
        start..start + ROW
    }

    /// The bit that says that it is there. The first one of a band has none that counts.
    fn bit(number: usize) -> Option<(usize, u8)> {
        let (side, place) = Self::side(number);
        let (_, bits, first) = SIDES[side];
        let place = place.checked_sub(first)?;
        (number % SIDE != 1).then_some((bits + place / 8, 1 << (place % 8)))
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
        vec![Self::row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        Self::bit(number).into_iter().collect()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let receive = Some(distance(khz(&row[RECEIVE..])?)).filter(|f| *f > 0)?;
        let far = distance(khz(&row[FAR..])?);
        let tone = Self::tones().nth(usize::from(row[TONE] & 0x3f))?;
        Some(Channel {
            receive,
            send: match row[WAY] >> 4 & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                ELSEWHERE => Some(far),
                _ => Some(receive),
            },
            send_tone: match row[TONE] & SENT {
                0 => Tone::None,
                _ => Tone::Ctcss(tone),
            },
            power: *POWERS.get(usize::from(row[WAY] >> 6))?,
            wide: true,
            scan: true,
            ..Channel::default()
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let bit = Self::bit(number);
        let Some(channel) = channel else {
            if let Some((at, bit)) = bit {
                memory[at] &= !bit;
            }
            Self::sum_up(memory);
            return;
        };
        if let Some((at, bit)) = bit {
            memory[at] |= bit;
        }
        let row = &mut memory[Self::row(number)];
        // AM stays as it was. The bits around must be empty, or the radio does odd things.
        row[KIND] &= 0x10;
        let receive = channel.receive;
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(receive / 1000));
        let send = channel.send.unwrap_or(receive);
        let far = send.abs_diff(receive);
        let (way, far) = match send {
            _ if far >= 100_000_000 => (ELSEWHERE, send),
            send if send < receive => (BELOW, far),
            send if send > receive => (ABOVE, far),
            _ => (0, 0),
        };
        row[FAR..FAR + 3].copy_from_slice(&khz_bytes(far / 1000));
        let power = POWERS.iter().position(|p| *p == channel.power);
        row[WAY] = (power.unwrap_or(2) as u8) << 6 | way << 4;
        let place = match channel.send_tone {
            Tone::Ctcss(tone) => Self::tones()
                .position(|t| t == tone)
                .map(|p| p as u8 | SENT),
            _ => None,
        };
        row[TONE] = place.unwrap_or(row[TONE] & 0x3f);
        if Self::tones().nth(usize::from(row[TONE] & 0x3f)).is_none() {
            row[TONE] &= SENT;
        }
        Self::sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let row = &memory[Self::row(number)];
        let is_there = Self::bit(number).is_none_or(|(at, bit)| memory[at] & bit != 0);
        let is_whole = usize::from(row[TONE] & 0x3f) < TONES.len() - NO_TONES.len();
        !is_there || !is_whole || row[RECEIVE..RECEIVE + 3] == [0; 3]
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => !NO_TONES.contains(&tone),
            Tone::Dcs(..) => false,
            Tone::None => true,
        }
    }

    fn can_skip(&self) -> bool {
        false
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let is_whole = |f: u32| distance(f / 1000) == f || f.is_multiple_of(1000);
        if !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        if !is_whole(channel.receive) || !is_whole(send) {
            return Err(
                "The radio only has frequencies in whole kHz or in steps of 6.25 kHz".into(),
            );
        }
        match channel.receive_tone {
            Tone::None => Ok(()),
            _ => Err("The radio only has a tone that is sent".into()),
        }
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

    fn keeps(&self, number: usize) -> bool {
        Self::bit(number).is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_of_each_band() {
        let mut memory = vec![0; SIZE];
        let channel = Channel {
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: true,
            scan: true,
            ..Channel::default()
        };
        assert!(Rows.fits(&channel).is_ok());
        assert!(Rows.takes(2, &channel).is_ok());
        assert!(Rows.takes(100, &channel).is_err());
        Rows.write(&mut memory, 2, Some(&channel));
        assert_eq!(Rows.channel(&memory, 2), Some(channel.clone()));
        let row = [0, 0x50, 0x48, 0x14, 0x56, 0x12, 0, 0x06, 0];
        assert_eq!(memory[0x0447 + 9..0x0447 + 18], row);
        assert_eq!(memory[0x004d], 2);
        let high = Channel {
            receive: 438_800_000,
            send: Some(145_500_000),
            ..channel
        };
        Rows.write(&mut memory, 101, Some(&high));
        assert_eq!(Rows.channel(&memory, 101), Some(high.clone()));
        assert_eq!(memory[0x005a], 1);
        assert_eq!(memory[0x07e6 + 9 + WAY], 0x70);
        Rows.write(&mut memory, 101, None);
        assert!(Rows.is_free(&memory, 101));
        // The first one of a band stays.
        assert!(Rows.keeps(1) && Rows.keeps(100) && !Rows.keeps(2));
        Rows.write(&mut memory, 100, Some(&high));
        Rows.write(&mut memory, 100, None);
        assert_eq!(Rows.channel(&memory, 100), Some(high));
        let sum = memory[..SUM]
            .iter()
            .fold(0u8, |sum, b| sum.wrapping_add(*b));
        assert_eq!(memory[SUM], sum);
    }
}
