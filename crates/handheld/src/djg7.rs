// SPDX-License-Identifier: MPL-2.0

//! Alinco DJ-G7: a thousand channels of 64 bytes, asked for in lines of text like its older sisters.
//!
//! A frequency is a number in Hz, and a name has a zero after each letter.

use std::ops::Range;

use crate::alinco::{self, Asked};
use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};

/// It listens to the cable only after this, and only with its later firmware.
pub(crate) const READY: &str = "Switch the radio on and press PTT three times while you hold MONI. It needs firmware 4.10 or newer";

const SIZE: usize = 0x1a7c0;
const ROWS: usize = 0x1200;
const ROW: usize = 64;
/// Zero if the channel is free. Else it says on which of its two receivers the radio shows it.
const SHOWN: usize = 0;
const ON_ONE: u8 = 1;
const ON_BOTH: u8 = 2;
const RECEIVE: usize = 1;
/// Narrow FM, FM, AM, wide FM.
const KIND: usize = 5;
const FM: u8 = 1;
const KNOB: usize = 6;
/// How far the knob goes at each turn, in Hz.
const KNOBS: [u32; 16] = [
    5000, 6250, 8330, 10_000, 12_500, 15_000, 20_000, 25_000, 30_000, 50_000, 100_000, 125_000,
    150_000, 200_000, 500_000, 1_000_000,
];
const FAR: usize = 7;
const WAY: usize = 11;
const ABOVE: u8 = 1;
const BELOW: u8 = 2;
const SQUELCH: usize = 12;
const SENT: u8 = 2;
const NEEDED: u8 = 3;
const CODED: u8 = 5;
/// The tone that is sent and the one that is needed, counted from one.
const TONE: usize = 13;
const USUAL_TONE: u8 = 9;
const CODE: usize = 15;
/// Bytes whose meaning is not known. The program of the maker wants these in a channel.
const FIXED: [(usize, u8); 4] = [(16, 0x1c), (17, 0x00), (18, 0x3e), (20, 0x0a)];
const PASSED: usize = 19;
const NAME: Range<usize> = 32..64;
/// Where its main receiver can listen.
const MAIN: [Range<u32>; 3] = [
    136_000_000..174_000_000,
    400_000_000..470_000_000,
    1_240_000_000..1_300_000_000,
];

pub(crate) const DJG7EG: Facts = Facts {
    maker: "Alinco",
    model: "DJ-G7EG",
    numbers: 0..1000,
    letters: 16,
    bands: &[(500_000, 1_300_000_000)],
    is_coarse: false,
    has_power: false,
    can_only_listen: false,
    counts_tones: true,
    size: SIZE,
    read: &[0x0200..SIZE],
    // Its groups of channels and how it is set.
    own: &[0..ROWS],
    settings: &[],
    baud: 57600,
    piece: alinco::LONG,
    block: alinco::LONG,
    layout: &Rows,
    speech: Speech::Asked(Asked {
        word: b"AL~DJ-G7EG",
        mark: (0, b""),
        is_bare: true,
        is_long: true,
    }),
    has_middle: false,
    has_small_letters: true,
    also: &["DJ-G7E"],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const DJG7T: Facts = Facts {
    model: "DJ-G7T",
    speech: Speech::Asked(Asked {
        word: b"AL~DJ-G7T",
        mark: (0, b""),
        is_bare: true,
        is_long: true,
    }),
    also: &[],
    ..DJG7EG
};

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + number * ROW;
        start..start + ROW
    }

    fn number(bytes: &[u8]) -> u32 {
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    }

    fn tone(place: u8) -> Tone {
        let tone = usize::from(place).checked_sub(1);
        let tone = tone.and_then(|place| alinco::tones().nth(place));
        tone.map_or(Tone::None, Tone::Ctcss)
    }

    fn place(tone: u16) -> u8 {
        let place = alinco::tones().position(|t| t == tone);
        place.map_or(USUAL_TONE, |place| place as u8 + 1)
    }

    fn squelch(channel: &Channel) -> Option<u8> {
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) => Some(0),
            (Tone::Ctcss(_), Tone::None) => Some(SENT),
            (Tone::Ctcss(_), Tone::Ctcss(_)) => Some(NEEDED),
            (send @ Tone::Dcs(_, false), receive) if send == receive => Some(CODED),
            _ => None,
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[Self::row(number)];
        let receive = Self::number(&row[RECEIVE..]);
        if row[SHOWN] == 0 || receive == 0 {
            return None;
        }
        let far = Self::number(&row[FAR..]);
        let (send_tone, receive_tone) = match row[SQUELCH] {
            SENT => (Self::tone(row[TONE]), Tone::None),
            NEEDED => (Self::tone(row[TONE]), Self::tone(row[TONE + 1])),
            CODED => (Tone::at(2, row[CODE]), Tone::at(2, row[CODE])),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter().step_by(2).take_while(|l| **l != 0);
        let name: String = letters.map(|l| char::from(*l)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[WAY] {
                ABOVE => receive.checked_add(far),
                BELOW => receive.checked_sub(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: Power::High,
            wide: row[KIND] != 0,
            scan: row[PASSED] == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let is_new = self.is_free(memory, number);
        let row = &mut memory[Self::row(number)];
        let Some(channel) = channel else {
            row.fill(0xff);
            row[SHOWN] = 0;
            return;
        };
        if is_new {
            row.fill(0);
            row[TONE..TONE + 2].fill(USUAL_TONE);
        }
        for (at, byte) in FIXED {
            row[at] = byte;
        }
        row[RECEIVE..RECEIVE + 4].copy_from_slice(&channel.receive.to_le_bytes());
        // What is neither kind of FM stays, as long as the channel is not made narrow.
        row[KIND] = match channel.wide {
            true if row[KIND] > FM => row[KIND],
            wide => u8::from(wide),
        };
        let fits = |knob: usize| channel.receive.is_multiple_of(KNOBS[knob]) && knob != 2;
        if is_new || !fits(usize::from(row[KNOB]) % KNOBS.len()) {
            row[KNOB] = [0, 1, 4].into_iter().find(|k| fits(*k)).unwrap_or(0) as u8;
        }
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        row[FAR..FAR + 4].copy_from_slice(&far.to_le_bytes());
        row[WAY] = match send {
            send if send > channel.receive => ABOVE,
            send if send < channel.receive => BELOW,
            _ => 0,
        };
        row[SQUELCH] = Self::squelch(channel).unwrap_or(0);
        if let Tone::Ctcss(tone) = channel.send_tone {
            row[TONE] = Self::place(tone);
        }
        match channel.receive_tone {
            Tone::Ctcss(tone) => row[TONE + 1] = Self::place(tone),
            Tone::Dcs(..) => row[CODE] = channel.receive_tone.place().map_or(0, |p| p.1),
            Tone::None => {}
        }
        row[PASSED] = u8::from(!channel.scan);
        row[NAME].fill(0);
        let letters = channel.name.trim_end().bytes().filter(u8::is_ascii);
        for (to, letter) in row[NAME].iter_mut().step_by(2).zip(letters) {
            *to = letter;
        }
        let is_fm = row[KIND] <= FM;
        row[SHOWN] = match is_fm && MAIN.iter().any(|band| band.contains(&channel.receive)) {
            true => ON_BOTH,
            false => ON_ONE,
        };
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)][SHOWN] == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => alinco::tones().any(|t| t == tone),
            Tone::Dcs(_, is_turned) => !is_turned,
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let fits = Self::squelch(channel).map(|_| ());
        fits.ok_or("The radio has a code only for both directions, and it is the same".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_in_its_bytes() {
        let mut memory = vec![0xff; SIZE];
        let channel = Channel {
            name: "Relay 7".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            receive_tone: Tone::Ctcss(1000),
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: false,
            scan: false,
        };
        Rows.write(&mut memory, 0, None);
        assert!(Rows.is_free(&memory, 0));
        Rows.write(&mut memory, 0, Some(&channel));
        let row = &memory[ROWS..ROWS + ROW];
        assert_eq!(row[..7], [ON_BOTH, 0xd4, 0xde, 0xad, 0x08, 0, 1]);
        assert_eq!(row[7..16], [0xc0, 0x27, 0x09, 0, BELOW, NEEDED, 9, 13, 0]);
        assert_eq!(row[16..24], [0x1c, 0, 0x3e, 1, 0x0a, 0, 0, 0]);
        assert_eq!(row[32..38], *b"R\0e\0l\0");
        assert_eq!(Rows.channel(&memory, 0), Some(channel));
    }
}
