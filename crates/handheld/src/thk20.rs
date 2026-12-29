// SPDX-License-Identifier: MPL-2.0

//! Kenwood TH-K20.
//!
//! A word opens it at one speed, and it goes on at twice that. It says what it is in 44 bytes, and is answered with a
//! byte that is counted from them. From then on every byte in both directions is turned with one key. A channel is in
//! three places: its row, its name and a mark.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::kenwood;
use crate::port::Port;

pub(crate) const HELLO: &[u8; 7] = b"$AMAPRG";
pub(crate) const HEARD: u8 = b'&';
pub(crate) const YES: u8 = 0x16;
pub(crate) const WHO: u8 = 0x12;
/// So long is what it says about itself.
pub(crate) const SAID: usize = 44;
pub(crate) const NAME_SAID: &[u8] = b"TH-K20";
/// Every byte is turned with this once the radio was answered.
pub(crate) const KEY: u8 = 0x41;
pub(crate) const READS: u8 = b'c';
pub(crate) const GIVES: u8 = b'h';
pub(crate) const END: u8 = b'U';
const SLOW: u32 = 9600;
const FAST: u32 = 19200;
const PATIENCE: Duration = Duration::from_secs(3);

const SIZE: usize = 0x1e60;
/// Channels and how the radio is set. What is behind belongs to the radio and is never written.
const WRITTEN: usize = 0x15c0;
const ROWS: usize = 0x0180;
const ROW: usize = 16;
const NAMES: usize = 0x0f40;
const NAME: usize = 6;
const MARKS: usize = 0x1480;
const FREE: u8 = 0xff;
const PASSED: u8 = 0x80;
const COUNT: usize = 200;
const RECEIVE: usize = 0;
const STEP: usize = 4;
const WIDTH: usize = 5;
const NARROW: u8 = 0x02;
const TONES_ON: usize = 6;
const APART: u8 = 0x04;
const WAY: u8 = 0x03;
const MIXED_ON: u8 = 0x10;
const CODE_ON: u8 = 0x20;
const BOTH_ON: u8 = 0x40;
const TONE_ON: u8 = 0x80;
const TONE: usize = 7;
const BOTH: usize = 8;
const CODE: usize = 9;
const MIXED: usize = 10;
const OFFSET: usize = 11;
const SEND_STEP: usize = 15;
/// What the program of the maker has in a channel that was never set.
const FRESH: [u8; ROW] = [0, 0, 0, 0, 0, 0xfc, 0, 8, 8, 0, 0, 0, 0, 0, 0, 0];
/// The furthest that the one to send on can be away as a distance.
const FURTHEST: u32 = 30_000_000;

pub(crate) const THK20: Facts = Facts {
    maker: "Kenwood",
    model: "TH-K20",
    numbers: 0..COUNT,
    letters: NAME,
    bands: &[(136_000_000, 174_000_000)],
    is_coarse: true,
    has_power: false,
    can_only_listen: false,
    counts_tones: true,
    size: SIZE,
    read: &[0..WRITTEN, 0x1dc0..0x1e10, 0x1e50..SIZE],
    own: &[WRITTEN..SIZE],
    settings: &[],
    baud: SLOW,
    // The parts that are read do not all end with a longer piece.
    piece: 0x10,
    block: 0x10,
    layout: &Rows,
    speech: Speech::Keyed,
    has_middle: false,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

/// The byte that answers what the radio said about itself.
pub(crate) fn answer(said: &[u8]) -> u8 {
    let sum = said[28..40].iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
    sum ^ 0u8.wrapping_sub(KEY)
}

struct Rows;

impl Rows {
    fn row(number: usize) -> usize {
        ROWS + number * ROW
    }

    fn name(number: usize) -> usize {
        NAMES + number * NAME
    }

    /// The place of a step that a frequency fits.
    fn step(frequency: u32) -> u8 {
        u8::from(!frequency.is_multiple_of(5000))
    }

    fn tone(place: u8) -> Tone {
        kenwood::tones()
            .nth(usize::from(place))
            .map_or(Tone::None, Tone::Ctcss)
    }

    fn place(tone: Tone) -> u8 {
        match tone {
            Tone::Ctcss(tone) => kenwood::tones().position(|t| t == tone).unwrap_or(8) as u8,
            tone => tone.place().map_or(0, |(_, place)| place),
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let (row, name, mark) = (Self::row(number), Self::name(number), MARKS + number);
        vec![row..row + ROW, name..name + NAME, mark..mark + 1]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let count =
            |at: usize| u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
        let (receive, offset) = (count(RECEIVE), count(OFFSET));
        let on = row[TONES_ON];
        let send = match (on & APART != 0, on & WAY) {
            (true, _) => offset,
            (_, 1) => receive.checked_add(offset)?,
            (_, 2) => receive.checked_sub(offset)?,
            _ => receive,
        };
        let code = Tone::at(2, row[CODE]);
        let (send_tone, receive_tone) = match on & 0xf0 {
            TONE_ON => (Self::tone(row[TONE]), Tone::None),
            BOTH_ON => (Self::tone(row[BOTH]), Self::tone(row[BOTH])),
            CODE_ON => (code, code),
            MIXED_ON => match row[MIXED] {
                0 => (code, Tone::None),
                1 => (Self::tone(row[TONE]), code),
                2 => (code, Self::tone(row[BOTH])),
                3 => (Self::tone(row[TONE]), Self::tone(row[BOTH])),
                _ => (Tone::None, Tone::None),
            },
            _ => (Tone::None, Tone::None),
        };
        let name = &memory[Self::name(number)..][..NAME];
        let name: String = name
            .iter()
            .map(|l| if *l == 0xff { ' ' } else { char::from(*l) })
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: Some(send),
            receive_tone,
            send_tone,
            power: Power::High,
            wide: row[WIDTH] & NARROW == 0,
            scan: memory[MARKS + number] & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let (at, name, mark) = (Self::row(number), Self::name(number), MARKS + number);
        let Some(channel) = channel else {
            memory[at..at + ROW].fill(0xff);
            memory[name..name + NAME].fill(0xff);
            memory[mark] = FREE;
            return;
        };
        if self.is_free(memory, number) {
            memory[at..at + ROW].copy_from_slice(&FRESH);
        }
        memory[mark] = if channel.scan { 0 } else { PASSED };
        let row = &mut memory[at..at + ROW];
        row[RECEIVE..RECEIVE + 4].copy_from_slice(&channel.receive.to_le_bytes());
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let (way, offset) = match far {
            0 => (0, 0),
            _ if far < FURTHEST && send > channel.receive => (1, far),
            _ if far < FURTHEST => (2, far),
            _ => (APART, send),
        };
        row[OFFSET..OFFSET + 4].copy_from_slice(&offset.to_le_bytes());
        row[STEP] = Self::step(channel.receive);
        row[SEND_STEP] = Self::step(send);
        row[WIDTH] = row[WIDTH] & !NARROW | if channel.wide { 0 } else { NARROW };
        let (on, mixed) = match (channel.send_tone, channel.receive_tone) {
            (Tone::None, _) => (0, 0),
            (Tone::Ctcss(_), Tone::None) => (TONE_ON, 0),
            (Tone::Ctcss(a), Tone::Ctcss(b)) if a == b => (BOTH_ON, 0),
            (Tone::Ctcss(_), Tone::Ctcss(_)) => (MIXED_ON, 3),
            (Tone::Ctcss(_), Tone::Dcs(..)) => (MIXED_ON, 1),
            (Tone::Dcs(..), Tone::None) => (MIXED_ON, 0),
            (Tone::Dcs(..), Tone::Ctcss(_)) => (MIXED_ON, 2),
            (Tone::Dcs(..), Tone::Dcs(..)) => (CODE_ON, 0),
        };
        // Whether it listens where it sends is left as it is.
        row[TONES_ON] = row[TONES_ON] & 0x08 | on | way;
        row[MIXED] = mixed;
        for (tone, is_sent) in [(channel.send_tone, true), (channel.receive_tone, false)] {
            match tone {
                Tone::Ctcss(_) if is_sent && on != BOTH_ON => row[TONE] = Self::place(tone),
                Tone::Ctcss(_) => row[BOTH] = Self::place(tone),
                Tone::Dcs(..) => row[CODE] = Self::place(tone),
                Tone::None => {}
            }
        }
        let letters = channel.name.bytes().chain(std::iter::repeat(0xff));
        for (to, from) in memory[name..name + NAME].iter_mut().zip(letters) {
            *to = from;
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let row = Self::row(number);
        memory[MARKS + number] == FREE || memory[row..row + 4] == [0xff; 4]
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => kenwood::tones().any(|t| t == tone),
            Tone::Dcs(_, is_turned) => !is_turned && tone.place().is_ok(),
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let problem = match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) => return Ok(()),
            (Tone::None, _) => "The radio cannot wait for a tone or a code that it does not send",
            (Tone::Dcs(a, _), Tone::Dcs(b, _)) if a != b => {
                "The radio has one code for a channel, the same in both directions"
            }
            _ => return Ok(()),
        };
        Err(problem.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        kenwood::CAPITALS
    }
}

#[derive(Default)]
pub(crate) struct Talk {
    is_open: bool,
}

impl Talk {
    fn send(port: &mut Port, bytes: &[u8]) -> Result<(), String> {
        let turned: Vec<u8> = bytes.iter().map(|b| b ^ KEY).collect();
        port.send(&turned)
    }

    fn bytes(port: &mut Port, count: usize) -> Result<Option<Vec<u8>>, String> {
        let bytes = port.bytes(count, PATIENCE)?;
        Ok(bytes.map(|bytes| bytes.iter().map(|b| b ^ KEY).collect()))
    }

    fn head(word: u8, address: usize, count: usize) -> [u8; 4] {
        [word, (address >> 8) as u8, address as u8, count as u8]
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        // After something went wrong it may still be in the middle of it.
        if std::mem::take(&mut self.is_open) {
            Self::send(port, &[END])?;
            port.rest(Duration::from_millis(500));
        }
        port.speed(SLOW)?;
        port.clear()?;
        port.send(HELLO)?;
        if port.byte(PATIENCE)? != Some(HEARD) {
            return Err(SILENT.into());
        }
        port.speed(FAST)?;
        let silent = || "The radio went silent before it said what it is".to_string();
        if port.byte(PATIENCE)? != Some(YES) {
            return Err(silent());
        }
        port.send(&[WHO])?;
        let said = port.bytes(SAID, PATIENCE)?.ok_or_else(silent)?;
        if !said.windows(NAME_SAID.len()).any(|w| w == NAME_SAID) {
            return Err(
                "This radio says that it is something else. Choose its kind and read it again. Nothing was written"
                    .into(),
            );
        }
        port.send(&[answer(&said), YES])?;
        if port.byte(PATIENCE)? != Some(YES) {
            return Err(silent());
        }
        self.is_open = true;
        Ok(NAME_SAID.to_vec())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let silent = || format!("The radio went silent at {address:04X}");
        Self::send(port, &Self::head(READS, address, count))?;
        let piece = Self::bytes(port, 1 + count)?.ok_or_else(silent)?;
        if piece[0] != GIVES {
            return Err(format!("The radio gave something else than {address:04X}"));
        }
        Self::send(port, &[YES])?;
        match Self::bytes(port, 1)?.as_deref() {
            Some([YES]) => Ok(piece[1..].to_vec()),
            _ => Err(silent()),
        }
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        Self::send(
            port,
            &[&Self::head(GIVES, address, row.len())[..], row].concat(),
        )?;
        match Self::bytes(port, 1)?.as_deref() {
            Some([YES]) => Ok(()),
            _ => Err(format!(
                "The radio did not take what was written at {address:04X}"
            )),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        if std::mem::take(&mut self.is_open) {
            Self::send(port, &[END])?;
            port.byte(Duration::from_millis(500))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_with_its_name_and_mark() {
        let mut memory = vec![0xff; SIZE];
        let mut channel = Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            receive_tone: Tone::None,
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: true,
            scan: false,
        };
        Rows.write(&mut memory, 3, Some(&channel));
        let row = &memory[ROWS + 3 * ROW..][..ROW];
        assert_eq!(row[..4], 145_612_500u32.to_le_bytes());
        assert_eq!(row[4..11], [1, 0xfc, 0x82, 8, 8, 0, 0]);
        assert_eq!(row[11..15], 600_000u32.to_le_bytes());
        assert_eq!(row[15], 1);
        assert_eq!(&memory[NAMES + 3 * NAME..][..NAME], b"DB0XY\xff");
        assert_eq!(memory[MARKS + 3], PASSED);
        assert_eq!(Rows.channel(&memory, 3), Some(channel.clone()));
        // A tone one way and a code the other, narrow, and far away. The list of tones skips some.
        channel.send_tone = Tone::Ctcss(1622);
        channel.receive_tone = Tone::Dcs(25, false);
        channel.receive = 140_000_000;
        channel.send = Some(172_000_000);
        channel.wide = false;
        channel.scan = true;
        Rows.write(&mut memory, 3, Some(&channel));
        let row = &memory[ROWS + 3 * ROW..][..ROW];
        assert_eq!(row[4..11], [0, 0xfe, 0x14, 26, 8, 1, 1]);
        assert_eq!(row[11..], [0x00, 0x83, 0x40, 0x0a, 0]);
        assert_eq!(memory[MARKS + 3], 0);
        assert_eq!(Rows.channel(&memory, 3), Some(channel.clone()));
        channel.send_tone = Tone::None;
        assert!(Rows.fits(&channel).is_err());
        assert!(!Rows.knows(Tone::Ctcss(1598)));
        Rows.write(&mut memory, 3, None);
        assert!(Rows.is_free(&memory, 3));
        // What answers the radio makes its sum come out as nothing.
        let mut said = [0; SAID];
        said[28..40].copy_from_slice(b"TH-K20A 1.00");
        let sum = said[28..40].iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
        assert_eq!((sum ^ answer(&said)).wrapping_add(KEY), 0);
    }
}
