// SPDX-License-Identifier: MPL-2.0

//! Weierwei VEV-V8 Plus: it talks like a Leixen with another first word, and keeps its channels in its own way.
//!
//! A channel has no name and no code, only tones, and its frequency is in steps of 500 Hz.

use std::ops::Range;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::leixen::Hello;
use crate::vx::{khz, khz_bytes};

const SIZE: usize = 0x2000;
const ROWS: usize = 0x0310;
const ROW: usize = 16;
const RECEIVE: usize = 0;
const SEND: usize = 4;
/// In the byte behind the digits of a frequency: half a kHz more.
const HALF: u8 = 0x08;
/// The place of the tone it waits for and a mark that there is one, then the same for the one it sends.
const HEARD: usize = 8;
const SENT: usize = 10;
const IS_HEARD: u8 = 0x82;
const IS_SENT: u8 = 0x81;
const NO_TONE: u8 = 0xff;
const FLAGS: usize = 14;
const HIGH: u8 = 0x80;
const WIDE: u8 = 0x40;
/// Not known. The program of the maker mostly has this in a channel.
const LAST: usize = 15;
const USUAL: u8 = 0x70;
/// Its list of tones begins with one that others do not have, and ends earlier.
const FIRST_TONE: u16 = 630;
const LAST_TONE: u16 = 2291;

const HELLO: Hello = Hello {
    word: &[0x46, 0x4c, 0x74, 0x06, 0x45, 0x04],
    says: b"Linton",
};

pub(crate) const V8PLUS: Facts = Facts {
    maker: "Weierwei",
    model: "VEV-V8 Plus",
    numbers: 1..200,
    letters: 0,
    bands: &[(400_000_000, 470_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    // How it is set. Nothing of that is known.
    own: &[0..ROWS],
    settings: &[],
    baud: 9600,
    piece: ROW,
    block: ROW,
    layout: &Rows,
    speech: Speech::Framed(&HELLO),
    has_middle: false,
    has_small_letters: false,
    also: &["VEV-V8Plus"],
    name: Named::Nowhere,
    is_fixed: false,
};

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + (number - 1) * ROW;
        start..start + ROW
    }

    fn tones() -> impl Iterator<Item = u16> {
        let usual = TONES.into_iter().filter(|t| *t <= LAST_TONE);
        std::iter::once(FIRST_TONE).chain(usual)
    }

    fn tone(bytes: &[u8], mark: u8) -> Tone {
        let place = usize::from(bytes[0]).checked_sub(1);
        let tone = place.filter(|_| bytes[1] == mark && bytes[0] != NO_TONE);
        let tone = tone.and_then(|place| Self::tones().nth(place));
        tone.map_or(Tone::None, Tone::Ctcss)
    }

    fn tone_bytes(tone: Tone, mark: u8) -> [u8; 2] {
        let place = match tone {
            Tone::Ctcss(tone) => Self::tones().position(|t| t == tone),
            _ => None,
        };
        place.map_or([NO_TONE, 0], |place| [place as u8 + 1, mark])
    }

    fn hz(bytes: &[u8]) -> Option<u32> {
        let half = if bytes[3] & HALF == 0 { 0 } else { 500 };
        Some(khz(bytes)? * 1000 + half).filter(|hz| *hz > 0)
    }

    fn hz_bytes(hz: u32) -> [u8; 4] {
        let [a, b, c] = khz_bytes(hz / 1000);
        [a, b, c, if hz % 1000 >= 500 { HALF } else { 0 }]
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[Self::row(number)];
        let receive = Self::hz(&row[RECEIVE..])?;
        Some(Channel {
            name: String::new(),
            receive,
            send: Self::hz(&row[SEND..]),
            receive_tone: Self::tone(&row[HEARD..], IS_HEARD),
            send_tone: Self::tone(&row[SENT..], IS_SENT),
            power: match row[FLAGS] & HIGH {
                0 => Power::Low,
                _ => Power::High,
            },
            wide: row[FLAGS] & WIDE != 0,
            scan: true,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let is_new = self.is_free(memory, number);
        let row = &mut memory[Self::row(number)];
        let Some(channel) = channel else {
            row.fill(0xff);
            return;
        };
        if is_new {
            row.fill(0xff);
        }
        row[RECEIVE..RECEIVE + 4].copy_from_slice(&Self::hz_bytes(channel.receive));
        let send = channel.send.map_or([0xff; 4], Self::hz_bytes);
        row[SEND..SEND + 4].copy_from_slice(&send);
        row[HEARD..HEARD + 2].copy_from_slice(&Self::tone_bytes(channel.receive_tone, IS_HEARD));
        row[SENT..SENT + 2].copy_from_slice(&Self::tone_bytes(channel.send_tone, IS_SENT));
        let high = if channel.power == Power::Low { 0 } else { HIGH };
        let wide = if channel.wide { WIDE } else { 0 };
        row[FLAGS] = row[FLAGS] & !(HIGH | WIDE) | high | wide;
        if [0x00, 0xff].contains(&row[LAST]) {
            row[LAST] = USUAL;
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        Self::hz(&memory[Self::row(number)]).is_none()
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => Self::tones().any(|t| t == tone),
            Tone::Dcs(..) => false,
            Tone::None => true,
        }
    }

    fn can_skip(&self) -> bool {
        false
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        match channel.receive.is_multiple_of(500) && send.is_multiple_of(500) {
            true => Ok(()),
            false => Err("The radio only has frequencies in steps of 500 Hz".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_in_its_bytes() {
        let mut memory = vec![0xff; SIZE];
        let channel = Channel {
            name: String::new(),
            receive: 435_587_500,
            send: Some(431_587_500),
            receive_tone: Tone::Ctcss(885),
            send_tone: Tone::Ctcss(630),
            power: Power::Low,
            wide: true,
            scan: true,
        };
        Rows.write(&mut memory, 3, Some(&channel));
        let row = &memory[ROWS + 2 * ROW..ROWS + 3 * ROW];
        assert_eq!(row[..8], [0x43, 0x55, 0x87, 0x08, 0x43, 0x15, 0x87, 0x08]);
        assert_eq!(row[8..], [0x0a, 0x82, 0x01, 0x81, 0xff, 0xff, 0x7f, 0x70]);
        assert_eq!(Rows.channel(&memory, 3), Some(channel));
        Rows.write(&mut memory, 3, None);
        assert!(Rows.is_free(&memory, 3));
    }
}
