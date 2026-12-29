// SPDX-License-Identifier: MPL-2.0

//! Quansheng TG-UV2+, a strong handheld with 200 channels.
//!
//! It is opened like many small radios, with a longer pause after every byte. A channel has its frequency as digits,
//! how far away it sends, and its tones as places in the usual lists. Which band it is in stands in a byte of its own.

use std::ops::Range;

use crate::bf888s;
use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::program::{self, Hears, Words, YES};

const SIZE: usize = 0x2000;
const COUNT: usize = 200;
const ROW: usize = 16;
/// One byte for each channel: whether it is scanned, and its band.
const MARKS: usize = 0x0d00;
const SCANNED: u8 = 0x80;
const BAND: u8 = 0x0f;
const NAMES: usize = 0x0f00;
const LETTERS: usize = 6;
const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_|* +-";
const OFFSET: usize = 4;
const RECEIVE_TONE: usize = 8;
const SEND_TONE: usize = 9;
/// The kinds of both tones.
const KINDS: usize = 10;
const WAY: usize = 11;
const ABOVE: u8 = 1;
const BELOW: u8 = 2;
const WIDTH: usize = 12;
const NARROW: u8 = 0x10;
const POWER: usize = 15;
const POWERS: [Power; 3] = [Power::High, Power::Middle, Power::Low];
/// What it can be tuned to. The first is only heard.
const BANDS: [(u32, u32); 5] = [
    (88_000_000, 108_000_000),
    (136_000_000, 174_000_000),
    (350_000_000, 390_000_000),
    (400_000_000, 470_000_000),
    (470_000_000, 520_000_000),
];

pub(crate) const TGUV2P: Facts = Facts {
    maker: "Quansheng",
    model: "TG-UV2+",
    numbers: 0..COUNT,
    letters: LETTERS,
    bands: &[
        (136_000_000, 174_000_000),
        (350_000_000, 390_000_000),
        (400_000_000, 520_000_000),
    ],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: 8,
    block: 8,
    layout: &Rows,
    speech: Speech::Words(Words {
        hello: &[b"\x02PnOGdAM"],
        steps: &[(b"\x4d\x02", Hears::Name(8)), (&[YES], Hears::Word(&[YES]))],
        names: &[b"P5555"],
        has_two_stops: true,
        ..program::USUAL
    }),
    has_middle: true,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    ..bf888s::FACTS
};

/// Eight digits in four bytes, the first ones first, in steps of 10 Hz.
fn digits(bytes: &[u8]) -> Option<u32> {
    let mut number = 0u32;
    for byte in bytes {
        if byte >> 4 > 9 || byte & 0x0f > 9 {
            return None;
        }
        number = number * 100 + u32::from(byte >> 4) * 10 + u32::from(byte & 0x0f);
    }
    number.checked_mul(10)
}

fn to_digits(hertz: u32, bytes: &mut [u8]) {
    let mut number = hertz / 10;
    for byte in bytes.iter_mut().rev() {
        *byte = (((number / 10 % 10) << 4) | (number % 10)) as u8;
        number /= 100;
    }
}

struct Rows;

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let name = NAMES + number * ROW;
        vec![
            number * ROW..(number + 1) * ROW,
            MARKS + number..MARKS + number + 1,
            name..name + LETTERS,
        ]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[number * ROW..][..ROW];
        let receive = digits(&row[..OFFSET])?;
        let offset = digits(&row[OFFSET..RECEIVE_TONE]).unwrap_or(0);
        let send = match row[WAY] {
            ABOVE => receive.checked_add(offset)?,
            BELOW => receive.checked_sub(offset)?,
            _ => receive,
        };
        let letters = memory[NAMES + number * ROW..][..LETTERS].iter();
        let name: String = letters
            .map_while(|l| ALPHABET.get(usize::from(*l)))
            .map(|l| char::from(*l))
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: Some(send),
            receive_tone: Tone::at(row[KINDS] & 3, row[RECEIVE_TONE]),
            send_tone: Tone::at(row[KINDS] >> 4 & 3, row[SEND_TONE]),
            power: *POWERS.get(usize::from(row[POWER])).unwrap_or(&Power::High),
            wide: row[WIDTH] & NARROW == 0,
            scan: memory[MARKS + number] & SCANNED != 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let was_free = self.is_free(memory, number);
        let Some(channel) = channel else {
            memory[number * ROW..][..ROW].fill(0xff);
            memory[MARKS + number] = 0xff;
            return;
        };
        let band = BANDS
            .iter()
            .rposition(|(from, to)| (*from..=*to).contains(&channel.receive));
        let scanned = if channel.scan { 0 } else { SCANNED };
        memory[MARKS + number] = (!BAND & !scanned) | band.unwrap_or(0x0f) as u8;
        let letters = channel.name.bytes().map(|l| {
            let place = ALPHABET.iter().position(|a| *a == l.to_ascii_uppercase());
            place.map_or(0xff, |p| p as u8)
        });
        let letters = letters.chain(std::iter::repeat(0xff));
        for (to, from) in memory[NAMES + number * ROW..][..LETTERS]
            .iter_mut()
            .zip(letters)
        {
            *to = from;
        }
        let row = &mut memory[number * ROW..][..ROW];
        if was_free {
            row.fill(0);
            row[WIDTH..WIDTH + 2].fill(0xff);
        }
        let send = channel.send.unwrap_or(channel.receive);
        to_digits(channel.receive, &mut row[..OFFSET]);
        to_digits(
            send.abs_diff(channel.receive),
            &mut row[OFFSET..RECEIVE_TONE],
        );
        row[WAY] = match () {
            () if send > channel.receive => ABOVE,
            () if send < channel.receive => BELOW,
            () => 0,
        };
        let (receive_kind, receive_place) = channel.receive_tone.place().unwrap_or_default();
        let (send_kind, send_place) = channel.send_tone.place().unwrap_or_default();
        row[RECEIVE_TONE] = receive_place;
        row[SEND_TONE] = send_place;
        row[KINDS] = row[KINDS] & 0xcc | send_kind << 4 | receive_kind;
        row[WIDTH] = row[WIDTH] & !NARROW | if channel.wide { 0 } else { NARROW };
        row[POWER] = POWERS.iter().position(|p| *p == channel.power).unwrap_or(0) as u8;
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[number * ROW] == 0xff || memory[MARKS + number] & BAND == BAND
    }

    fn knows(&self, tone: Tone) -> bool {
        tone.place().is_ok()
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_with_its_band_apart() {
        let mut memory = vec![0xff; SIZE];
        let mut channel = Channel {
            name: "DB0XY".into(),
            receive: 438_725_000,
            send: Some(431_125_000),
            receive_tone: Tone::None,
            send_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: true,
            scan: true,
        };
        assert!(Rows.is_free(&memory, 3));
        Rows.write(&mut memory, 3, Some(&channel));
        assert_eq!(
            memory[3 * ROW..4 * ROW],
            [
                0x43, 0x87, 0x25, 0, 0, 0x76, 0, 0, 0, 8, 0x10, 2, 0xef, 0xff, 0, 1
            ]
        );
        assert_eq!(memory[MARKS + 3], 0xf3);
        assert_eq!(
            memory[NAMES + 3 * ROW..][..LETTERS],
            [13, 11, 0, 33, 34, 0xff]
        );
        assert_eq!(Rows.channel(&memory, 3), Some(channel.clone()));
        channel.receive_tone = Tone::Dcs(23, true);
        channel.send_tone = Tone::Dcs(23, false);
        channel.send = None;
        channel.wide = false;
        channel.scan = false;
        Rows.write(&mut memory, 3, Some(&channel));
        assert_eq!(
            memory[3 * ROW + 8..4 * ROW],
            [0, 0, 0x23, 0, 0xff, 0xff, 0, 1]
        );
        assert_eq!(memory[MARKS + 3], 0x73);
        channel.send = Some(channel.receive);
        assert_eq!(Rows.channel(&memory, 3), Some(channel));
        Rows.write(&mut memory, 3, None);
        assert!(Rows.is_free(&memory, 3));
    }
}
