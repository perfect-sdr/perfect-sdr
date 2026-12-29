// SPDX-License-Identifier: MPL-2.0

//! The Retevis RT98 and the AnyTone AT-779, small radios for the car with 199 channels.
//!
//! They are spoken to like the AnyTone AT-778UV. There is one for each of three bands, and each can be set up for
//! the channels that need no licence: the memory says which one it is, and what may be written follows from that.

use std::ops::Range;

use crate::at778::{frequency, frequency_bytes};
use crate::at5888::{code, code_number, tone, tone_count};
use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};

const SIZE: usize = 0x3e00;
const ROW: usize = 32;
/// One bit for each channel, the lowest one first: whether it is there, and whether it is scanned.
const USED: usize = 0x3240;
const SCANNED: usize = 0x3260;
/// Which of them it is: a name that ends with V, U or W.
const KIND: Range<usize> = 0x3d00..0x3d07;
/// For which frequencies it is set up. 0 is for the channels that need no licence.
const SET_UP: usize = 0x3d0d;
const OFFSET: Range<usize> = 4..8;
/// Whether it is silent, its power, where it sends, and how wide it is.
const WAY: usize = 9;
const SILENT: u8 = 0x40;
const POWERS: [Power; 4] = [Power::Low, Power::Middle, Power::High, Power::High];
const ABOVE: u8 = 1;
const BELOW: u8 = 2;
const WIDE: u8 = 2;
/// Whether a tone or code opens it, and four bits of its codes.
const CODES: usize = 10;
const OPENS: u8 = 0x10;
const HEARS_HIGH: u8 = 0x08;
const HEARS_TURNED: u8 = 0x04;
const SENDS_HIGH: u8 = 0x02;
const SENDS_TURNED: u8 = 0x01;
const KINDS: usize = 11;
const A_TONE: u8 = 1;
const A_CODE: u8 = 2;
const SEND_TONE: usize = 12;
const RECEIVE_TONE: usize = 13;
const SEND_CODE: usize = 14;
const RECEIVE_CODE: usize = 15;
const NAME: Range<usize> = 17..23;
const LOWEST: u16 = 625;
const FIXED: &str = "This radio is set up for the channels that need no licence, and the law has set their frequencies. Only tones and names can be changed";

pub(crate) const RT98: Facts = Facts {
    maker: "Retevis",
    model: "RT98",
    numbers: 1..200,
    letters: 6,
    bands: &[
        (136_000_000, 174_000_000),
        (400_000_000, 470_000_000),
        (66_000_000, 88_000_000),
    ],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    // What nobody writes: among it what says which radio it is.
    own: &[0x3310..0x3320, 0x3390..SIZE],
    settings: &[],
    baud: 9600,
    piece: 16,
    block: 16,
    layout: &Rows,
    speech: Speech::Plain(&["RT98V", "RT98U", "RT98W", "AT-779V", "AT-779U", "AT-779W"]),
    has_middle: true,
    has_small_letters: false,
    also: &["AT-779UV"],
    name: Named::Nowhere,
    is_fixed: false,
};

fn row(number: usize) -> Range<usize> {
    (number - 1) * ROW..number * ROW
}

fn is(memory: &[u8], list: usize, number: usize) -> bool {
    memory[list + (number - 1) / 8] >> ((number - 1) % 8) & 1 != 0
}

fn set(memory: &mut [u8], list: usize, number: usize, is_on: bool) {
    let bit = (number - 1) % 8;
    let byte = &mut memory[list + (number - 1) / 8];
    *byte = *byte & !(1 << bit) | u8::from(is_on) << bit;
}

/// Where this radio may be, as its memory says. `None` if the law has set its channels.
fn band(memory: &[u8]) -> Option<(u32, u32)> {
    let kind = &memory[KIND];
    let last = kind.iter().rev().find(|b| **b > b' ');
    let band = match (last, memory[SET_UP]) {
        (Some(b'W'), _) => (66, 88),
        (Some(b'U' | b'V'), 0) => return None,
        (Some(b'U'), 2) => (450, 470),
        (Some(b'U'), _) => (400, 470),
        (Some(b'V'), 2) => (147, 174),
        (Some(b'V'), _) => (136, 174),
        // It is not known which one it is.
        _ => (0, 4000),
    };
    Some((band.0 * 1_000_000, band.1 * 1_000_000))
}

struct Rows;

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let (at, bit) = ((number - 1) / 8, 1 << ((number - 1) % 8));
        vec![(USED + at, bit), (SCANNED + at, bit)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[row(number)];
        let receive = frequency(&row[..4])?;
        let distance = frequency(&row[OFFSET]);
        let send = match row[WAY] >> 2 & 3 {
            BELOW => distance.and_then(|d| receive.checked_sub(d)),
            ABOVE => distance.and_then(|d| receive.checked_add(d)),
            _ => Some(receive),
        };
        let one = |kind: u8, tone_at: usize, code_at: usize, high: u8, turned: u8| match kind & 3 {
            A_TONE => tone(row[tone_at] & 0x3f),
            A_CODE => code(
                u16::from(row[CODES] & high != 0) << 8 | u16::from(row[code_at]),
                row[CODES] & turned != 0,
            ),
            _ => Tone::None,
        };
        let name = row[NAME].iter().filter(|b| (32..127).contains(*b));
        let name: String = name.map(|b| char::from(*b)).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send.filter(|_| row[WAY] & SILENT == 0),
            receive_tone: one(
                row[KINDS] >> 2,
                RECEIVE_TONE,
                RECEIVE_CODE,
                HEARS_HIGH,
                HEARS_TURNED,
            ),
            send_tone: one(row[KINDS], SEND_TONE, SEND_CODE, SENDS_HIGH, SENDS_TURNED),
            power: POWERS[usize::from(row[WAY] >> 4 & 3)],
            wide: row[WAY] & 3 != 0,
            scan: is(memory, SCANNED, number),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let Some(channel) = channel else {
            set(memory, USED, number, false);
            set(memory, SCANNED, number, false);
            memory[row(number)].fill(0xff);
            return;
        };
        if self.fits(channel).is_err() {
            return;
        }
        let is_new = self.is_free(memory, number);
        set(memory, USED, number, true);
        set(memory, SCANNED, number, channel.scan);
        let row = &mut memory[row(number)];
        if is_new {
            row.fill(0);
        }
        row[..4].copy_from_slice(&frequency_bytes(channel.receive));
        let send = channel.send.unwrap_or(channel.receive);
        row[OFFSET].copy_from_slice(&frequency_bytes(send.abs_diff(channel.receive)));
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        let power = POWERS.iter().position(|p| *p == channel.power).unwrap_or(2) as u8;
        // A width between the two stays as it is on a wide channel.
        let width = match (channel.wide, row[WAY] & 3) {
            (false, _) => 0,
            (true, 0) => WIDE,
            (true, width) => width,
        };
        let silent = if channel.send.is_none() { SILENT } else { 0 };
        row[WAY] = row[WAY] & 0x80 | silent | power << 4 | way << 2 | width;
        let kind = |tone: Tone| match tone {
            Tone::None => 0,
            Tone::Ctcss(_) => A_TONE,
            Tone::Dcs(..) => A_CODE,
        };
        row[KINDS] = row[KINDS] & 0xf0 | kind(channel.receive_tone) << 2 | kind(channel.send_tone);
        let opens = if channel.receive_tone == Tone::None {
            0
        } else {
            OPENS
        };
        row[CODES] = row[CODES] & 0xe0 | opens;
        for (tone, tone_at, code_at, high, turned) in [
            (
                channel.send_tone,
                SEND_TONE,
                SEND_CODE,
                SENDS_HIGH,
                SENDS_TURNED,
            ),
            (
                channel.receive_tone,
                RECEIVE_TONE,
                RECEIVE_CODE,
                HEARS_HIGH,
                HEARS_TURNED,
            ),
        ] {
            match tone {
                Tone::None => {}
                Tone::Ctcss(tone) => row[tone_at] = row[tone_at] & 0xc0 | tone_count(tone),
                Tone::Dcs(code, is_turned) => {
                    let number = code_number(code);
                    row[code_at] = number as u8;
                    row[CODES] |= if number > 0xff { high } else { 0 };
                    row[CODES] |= if is_turned { turned } else { 0 };
                }
            }
        }
        let letters = channel.name.bytes().chain(std::iter::repeat(b' '));
        for (to, from) in row[NAME].iter_mut().zip(letters) {
            *to = from;
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let row = &memory[row(number)];
        !is(memory, USED, number) || row[0] == 0xff || row[..4] == [0; 4]
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => tone == LOWEST || TONES.contains(&tone),
            _ => true,
        }
    }

    fn allows(&self, memory: &[u8], number: usize, channel: &Channel) -> Result<(), String> {
        let Some((low, high)) = band(memory) else {
            let old = self.channel(memory, number);
            let is_same = old.is_some_and(|o| {
                (o.receive, o.send, o.wide, o.power)
                    == (channel.receive, channel.send, channel.wide, channel.power)
            });
            return if is_same { Ok(()) } else { Err(FIXED.into()) };
        };
        let is_in = |f: u32| (low..=high).contains(&f);
        if is_in(channel.receive) && channel.send.is_none_or(is_in) {
            return Ok(());
        }
        Err(format!(
            "This radio is set up for {} to {} MHz",
            low / 1_000_000,
            high / 1_000_000
        ))
    }

    fn alphabet(&self) -> &'static [u8] {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789- "
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_its_memory_allows() {
        let mut memory = vec![0; SIZE];
        memory[KIND].copy_from_slice(b"RT98U\0\0");
        memory[SET_UP] = 1;
        let mut channel = Channel {
            name: "RELAY".into(),
            receive: 439_012_500,
            send: Some(431_412_500),
            send_tone: Tone::Dcs(754, true),
            receive_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: false,
            scan: true,
        };
        assert!(Rows.is_free(&memory, 9));
        assert!(Rows.allows(&memory, 9, &channel).is_ok());
        Rows.write(&mut memory, 9, Some(&channel));
        let at = 8 * ROW;
        assert_eq!(memory[at..at + 8], [0x43, 0x90, 0x12, 0x50, 0, 0x76, 0, 0]);
        assert_eq!(
            memory[at + 8..at + 16],
            [0, 0x18, 0x13, 0x06, 0, 9, 0xec, 0]
        );
        assert_eq!(memory[at + 17..at + 23], *b"RELAY ");
        assert_eq!((memory[USED + 1], memory[SCANNED + 1]), (1, 1));
        assert_eq!(Rows.channel(&memory, 9), Some(channel.clone()));
        // The one for 2 m must not get this, and neither one that is set up for the upper part alone.
        memory[SET_UP] = 2;
        assert!(Rows.allows(&memory, 9, &channel).is_err());
        memory[KIND].copy_from_slice(b"AT-779V");
        assert!(Rows.allows(&memory, 9, &channel).is_err());
        // Where the law has set the channels, only tones and names change.
        memory[KIND].copy_from_slice(b"RT98U\0\0");
        memory[SET_UP] = 0;
        channel.receive_tone = Tone::None;
        channel.name = "OTHER".into();
        assert!(Rows.allows(&memory, 9, &channel).is_ok());
        channel.power = Power::High;
        assert_eq!(Rows.allows(&memory, 9, &channel), Err(FIXED.into()));
        assert!(Rows.allows(&memory, 10, &channel).is_err());
        Rows.write(&mut memory, 9, None);
        assert!(Rows.is_free(&memory, 9));
        assert_eq!((memory[USED + 1], memory[SCANNED + 1]), (0, 0));
    }
}
