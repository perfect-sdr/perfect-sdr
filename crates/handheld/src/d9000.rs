// SPDX-License-Identifier: MPL-2.0

//! Zastone ZT-D9000, a radio for cars with 512 channels.
//!
//! What is said has a 2 in front and a 3 behind, and rows have a sum. A channel has 32 bytes, and its name stands
//! elsewhere. A frequency is counted in steps of 5 or of 6.25 kHz, and a byte says in which. Names may be in
//! Chinese writing: those stay as they are, here only the letters of them show that are written everywhere.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;

pub(crate) const FIRST: u8 = 0x02;
pub(crate) const LAST: u8 = 0x03;
/// What every kind of line begins with.
pub(crate) const HELLO: [u8; 4] = [FIRST, 0x23, 0xe0, 0xfb];
pub(crate) const BAND: [u8; 4] = [FIRST, 0x23, 0xe1, 0xfa];
pub(crate) const BAND_IS: [u8; 4] = [FIRST, 0x23, 0xe2, 0xf9];
pub(crate) const READS: [u8; 4] = [FIRST, 0x23, 0xe5, 0xf6];
pub(crate) const WRITES: [u8; 4] = [FIRST, 0x23, 0xe6, 0xf5];
pub(crate) const END: [u8; 4] = [FIRST, 0x23, 0xe7, 0xf4];
pub(crate) const YES: [u8; 5] = [FIRST, b'A', b'C', b'K', LAST];
pub(crate) const NO: [u8; 5] = [FIRST, b'N', b'A', b'K', LAST];
/// So long is what it says about its bands.
pub(crate) const BAND_SAYS: usize = 21;
pub(crate) const PIECE: usize = 64;
const PATIENCE: Duration = Duration::from_millis(500);
const TRIES: usize = 10;
const AGAIN: usize = 4;

const SIZE: usize = 0x8000;
const ROWS: usize = 0x2000;
const ROW: usize = 32;
const NAMES: usize = 0x6000;
const NAME: usize = 16;
const LETTERS: usize = 12;
const RECEIVE: usize = 0;
const FAR: usize = 4;
/// Every channel has this here.
const MARK: usize = 6;
const MARKED: u8 = 0x06;
const HEARD: usize = 7;
const SENT: usize = 9;
const TONE: u16 = 0x1000;
const TONE_SENT: u16 = 0x5000;
/// Whether the frequency is counted in 6.25 kHz, then the same for the distance.
const FINE: usize = 11;
const WAY: usize = 14;
const BELOW: u8 = 0x04;
const ABOVE: u8 = 0x08;
const WIDTH: usize = 15;
const WIDE: u8 = 0x04;
const THERE: usize = 16;
/// Without a distance it has this one.
const NOT_FAR: u16 = 1000;

pub(crate) const D9000: Facts = Facts {
    maker: "Zastone",
    model: "ZT-D9000",
    numbers: 1..513,
    letters: LETTERS,
    bands: &[(108_000_000, 174_000_000), (400_000_000, 520_000_000)],
    is_coarse: false,
    has_power: false,
    can_only_listen: false,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    // How it is set and its bands.
    own: &[0..ROWS],
    settings: &[],
    baud: 19200,
    piece: PIECE,
    block: PIECE,
    layout: &Rows,
    speech: Speech::Bracketed,
    has_middle: false,
    has_small_letters: true,
    also: &["D9000"],
    name: Named::Nowhere,
    is_fixed: false,
};

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + (number - 1) * ROW;
        start..start + ROW
    }

    fn name(number: usize) -> Range<usize> {
        let start = NAMES + (number - 1) * NAME;
        start..start + NAME
    }

    /// The letters of a name that are written everywhere.
    fn letters(bytes: &[u8]) -> String {
        let name = bytes.split(|b| *b == 0xff).next().unwrap_or_default();
        let letters = name.iter().filter(|l| l.is_ascii_graphic() || **l == b' ');
        let name: String = letters.map(|l| char::from(*l)).collect();
        name.trim_end().into()
    }

    /// The step in which a frequency can be counted, and whether that is the finer one.
    fn step(hz: u32) -> Option<(u32, u8)> {
        let steps = [(5000, 0), (6250, 1)];
        steps.into_iter().find(|(step, _)| hz.is_multiple_of(*step))
    }

    fn tone(bytes: &[u8], kind: u16) -> Tone {
        let word = u16::from_be_bytes([bytes[0], bytes[1]]);
        match word & 0xf000 == kind {
            true => Tone::Ctcss(word & 0x0fff),
            false => Tone::None,
        }
    }

    /// Kinds that are not known stay.
    fn put_tone(bytes: &mut [u8], kind: u16, tone: Tone) {
        let word = u16::from_be_bytes([bytes[0], bytes[1]]);
        let new = match tone {
            Tone::Ctcss(tone) => kind | (tone & 0x0fff),
            _ if [0, kind].contains(&(word & 0xf000)) => 0,
            _ => word,
        };
        bytes[..2].copy_from_slice(&new.to_be_bytes());
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number), Self::name(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let step = |at: usize| if row[at] == 0 { 5000 } else { 6250 };
        let count = u32::from_be_bytes([0, row[RECEIVE], row[RECEIVE + 1], row[RECEIVE + 2]]);
        let receive = count.checked_mul(step(FINE))?;
        let far = i16::from_be_bytes([row[FAR], row[FAR + 1]]).unsigned_abs();
        let far = u32::from(far) * step(FINE + 1);
        Some(Channel {
            name: Self::letters(&memory[Self::name(number)]),
            receive,
            send: match row[WAY] {
                BELOW => Some(receive.checked_sub(far)?),
                ABOVE => Some(receive.checked_add(far)?),
                _ => Some(receive),
            },
            receive_tone: Self::tone(&row[HEARD..], TONE),
            send_tone: Self::tone(&row[SENT..], TONE_SENT),
            power: Power::High,
            wide: row[WIDTH] != 0,
            scan: true,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let Some(channel) = channel else {
            memory[Self::row(number)].fill(0);
            memory[Self::name(number)].fill(0xff);
            return;
        };
        if self.is_free(memory, number) {
            memory[Self::row(number)].fill(0);
            memory[Self::name(number)].fill(0xff);
        }
        let name = &mut memory[Self::name(number)];
        if Self::letters(name) != channel.name.trim_end() {
            let letters = channel.name.trim_end().bytes().filter(u8::is_ascii);
            name[..LETTERS].fill(b' ');
            name[LETTERS..].fill(0xff);
            for (to, letter) in name[..LETTERS].iter_mut().zip(letters) {
                *to = letter;
            }
        }
        let row = &mut memory[Self::row(number)];
        let (step, fine) = Self::step(channel.receive).unwrap_or((5000, 0));
        let count = (channel.receive / step).to_be_bytes();
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&count[1..]);
        row[RECEIVE + 3] = 0;
        row[FINE] = fine;
        row[MARK] = MARKED;
        row[THERE] = 1;
        row[WIDTH] = if channel.wide { WIDE } else { 0 };
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let (step, fine) = Self::step(far).unwrap_or((5000, 0));
        let (count, fine, way) = match send {
            send if send < channel.receive => ((far / step) as u16, fine, BELOW),
            send if send > channel.receive => ((far / step) as u16, fine, ABOVE),
            _ => (NOT_FAR, 0, 0),
        };
        row[FAR..FAR + 2].copy_from_slice(&count.to_be_bytes());
        row[FINE + 1] = fine;
        row[WAY] = way;
        Self::put_tone(&mut row[HEARD..], TONE, channel.receive_tone);
        Self::put_tone(&mut row[SENT..], TONE_SENT, channel.send_tone);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let row = &memory[Self::row(number)];
        row[THERE] != 1 || row[MARK] != MARKED
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(..))
    }

    fn can_skip(&self) -> bool {
        false
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let far = channel
            .send
            .unwrap_or(channel.receive)
            .abs_diff(channel.receive);
        match (Self::step(channel.receive), Self::step(far)) {
            (Some(_), Some((step, _))) if far / step <= 0x7fff => Ok(()),
            _ => Err("The radio only has frequencies in steps of 5 and 6.25 kHz".into()),
        }
    }
}

/// All bytes of a row with its address and length added up, and a little less.
pub(crate) fn sum(body: &[u8]) -> u8 {
    body.iter()
        .fold(0u8, |sum, b| sum.wrapping_add(*b))
        .wrapping_sub(25)
}

/// Where and how many: what follows the first bytes of a line about a row.
pub(crate) fn place(address: usize, count: usize) -> [u8; 3] {
    let [high, low] = (address as u16).to_be_bytes();
    [high, low, count as u8]
}

/// A row as the program writes it and as the radio gives it.
pub(crate) fn brings(address: usize, piece: &[u8]) -> Vec<u8> {
    let body = [&place(address, piece.len())[..], piece].concat();
    [&WRITES[..], &body[..], &[sum(&body), LAST]].concat()
}

pub(crate) struct Talk {
    is_open: bool,
}

impl Talk {
    pub(crate) fn new() -> Self {
        Self { is_open: false }
    }

    fn says(port: &mut Port, line: [u8; 4]) -> Result<(), String> {
        port.send(&[&line[..], &[LAST]].concat())
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.is_open = false;
        for _ in 0..TRIES {
            port.clear()?;
            Self::says(port, HELLO)?;
            if port.bytes(YES.len(), PATIENCE)?.as_deref() != Some(&YES[..]) {
                continue;
            }
            // It wants to be asked for its bands before anything else.
            Self::says(port, BAND)?;
            let band = port.bytes(BAND_SAYS, PATIENCE)?;
            if band.is_some_and(|band| band.starts_with(&BAND_IS)) {
                self.is_open = true;
                return Ok(b"HRK-2820H".to_vec());
            }
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let mut all = Vec::new();
        for address in (address..address + count).step_by(PIECE) {
            let asks = [&READS[..], &place(address, PIECE)[..], &[LAST]].concat();
            let mut piece = None;
            for _ in 0..AGAIN {
                port.send(&asks)?;
                let answer = port.bytes(PIECE + 9, PATIENCE)?;
                // The address in the answer is not looked at by the program of the maker either.
                let is_whole = |a: &Vec<u8>| {
                    let body = &a[4..7 + PIECE];
                    a[0] == FIRST
                        && usize::from(a[6]) == PIECE
                        && a[7 + PIECE..] == [sum(body), LAST]
                };
                if let Some(answer) = answer.filter(is_whole) {
                    piece = Some(answer[7..7 + PIECE].to_vec());
                    break;
                }
                port.clear()?;
            }
            all.extend(piece.ok_or_else(|| format!("The radio went silent at {address:04X}"))?);
        }
        all.truncate(count);
        Ok(all)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        for (at, piece) in row.chunks(PIECE).enumerate() {
            let address = address + at * PIECE;
            let mut is_taken = false;
            for _ in 0..AGAIN {
                port.send(&brings(address, piece))?;
                if port.bytes(YES.len(), PATIENCE)?.as_deref() == Some(&YES[..]) {
                    is_taken = true;
                    break;
                }
                port.clear()?;
            }
            if !is_taken {
                return Err(format!(
                    "The radio did not take what was written at {address:04X}"
                ));
            }
        }
        Ok(())
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        if std::mem::take(&mut self.is_open) {
            Self::says(port, END)?;
            port.bytes(YES.len(), PATIENCE)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_and_a_row() {
        let mut memory = vec![0; SIZE];
        let mut channel = Channel {
            name: "Relay 3".into(),
            receive: 439_150_000,
            send: Some(431_550_000),
            receive_tone: Tone::Ctcss(885),
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: true,
            scan: true,
        };
        Rows.write(&mut memory, 1, Some(&channel));
        let row = &memory[ROWS..ROWS + ROW];
        assert_eq!(row[..9], [0x01, 0x57, 0x16, 0, 0x05, 0xf0, 6, 0x13, 0x75]);
        assert_eq!(row[9..17], [0x53, 0x75, 0, 0, 0, BELOW, WIDE, 1]);
        assert_eq!(
            memory[NAMES..NAMES + NAME],
            *b"Relay 3     \xff\xff\xff\xff"
        );
        assert_eq!(Rows.channel(&memory, 1), Some(channel.clone()));
        // A name in other writing stays when something else changes.
        memory[NAMES..NAMES + 4].copy_from_slice(&[0xcb, 0xbd, 0xd3, 0xd0]);
        channel.name = Rows.channel(&memory, 1).unwrap().name;
        channel.receive = 145_512_500;
        channel.send = None;
        Rows.write(&mut memory, 1, Some(&channel));
        assert_eq!(memory[NAMES..NAMES + 4], [0xcb, 0xbd, 0xd3, 0xd0]);
        assert_eq!(memory[ROWS..ROWS + 6], [0x00, 0x5a, 0xf2, 0, 0x03, 0xe8]);
        assert_eq!(memory[ROWS + FINE], 1);
        assert_eq!(sum(&[0x20, 0x00, 0x02, 1, 2]), 12);
    }
}
