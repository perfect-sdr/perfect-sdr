// SPDX-License-Identifier: MPL-2.0

//! BridgeCom BCM-220, a radio for the car on 1.25 m with 250 channels.
//!
//! It is either read or written: which of the two is said when it is opened, and for the other it must start anew.
//! All of its memory is written at once, in blocks of 256 bytes that each end with their sum. What the radio notes
//! for itself is always written as zeros, as its maker does, or it may lose channels when it is switched on.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;

pub(crate) const BLOCK: usize = 0x100;
const SIZE: usize = 40 * BLOCK;
const COUNT: usize = 250;
const ROWS: usize = 0x100;
const ROW: usize = 40;
/// Which of its sisters it is, for another band. This one is 0.
pub(crate) const MODEL: usize = 0x0c;
/// One bit for each channel, the highest first: whether it is there, and whether it is scanned.
const THERE: usize = 0x1c;
const SCANNED: usize = 0x3c;
/// What the radio writes by itself.
const STATE: usize = 0x5d;
const SEND: usize = 4;
const RECEIVE_TONE: usize = 8;
const SEND_TONE: usize = 9;
const FLAGS: usize = 10;
const WIDE: u8 = 0x40;
/// The microphone is off, as the law wants it between 219 and 220 MHz.
const DATA: u8 = 0x20;
const SCAN: u8 = 0x10;
const NEW: u8 = 0x09;
const POWER: usize = 11;
/// 5, 10, 20 and 30 W.
const POWERS: [Power; 4] = [Power::Low, Power::Middle, Power::High, Power::High];
const NAME: Range<usize> = 12..28;
/// The radio writes there.
const NOTES: Range<usize> = 28..40;
const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ 1234567890abcdefghijklmnopqrstuvwxyz-/";
const DATA_BAND: (u32, u32) = (219_000_000, 220_000_000);
const NO_TONES: [u16; 12] = [
    693, 1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995, 2065, 2291, 2541,
];
const CODES: [u16; 83] = [
    23, 25, 26, 31, 32, 43, 47, 51, 54, 65, 71, 72, 73, 74, 114, 115, 116, 125, 131, 132, 134, 143,
    152, 155, 156, 162, 165, 172, 174, 205, 223, 226, 243, 244, 245, 251, 261, 263, 265, 271, 306,
    311, 315, 331, 343, 346, 351, 364, 365, 371, 411, 412, 413, 423, 431, 432, 445, 464, 465, 466,
    503, 506, 516, 532, 546, 565, 606, 612, 624, 627, 631, 632, 654, 662, 664, 703, 712, 723, 731,
    732, 734, 743, 754,
];

pub(crate) const READS: u8 = 0x37;
pub(crate) const WRITES: u8 = 0x36;
pub(crate) const PLACE: u8 = 0xbb;
pub(crate) const RESET: u8 = 0xee;
pub(crate) const YES: u8 = 0xaa;
pub(crate) const OPENED: u8 = 0x55;
pub(crate) const CLOSED: u8 = 0;
pub(crate) const SAID: &[u8] = b"BCM-220";
const PATIENCE: Duration = Duration::from_secs(3);
/// A made-up radio in a test does not need the time.
const KNOCK: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 1000 });

pub(crate) const BCM220: Facts = Facts {
    maker: "BridgeCom",
    model: "BCM-220",
    numbers: 1..COUNT + 1,
    letters: NAME.end - NAME.start,
    bands: &[(222_000_000, 225_000_000), DATA_BAND],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 38400,
    piece: BLOCK,
    block: SIZE,
    layout: &Rows,
    speech: Speech::Either,
    has_middle: true,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

fn tones() -> impl Iterator<Item = u16> {
    TONES.iter().copied().filter(|t| !NO_TONES.contains(t))
}

/// Tones are counted from 1, then the codes, then the codes upside down.
fn tone(number: u8) -> Tone {
    let place = usize::from(number).wrapping_sub(1);
    let count = tones().count();
    match place.checked_sub(count) {
        None => tones().nth(place).map_or(Tone::None, Tone::Ctcss),
        Some(code) => match CODES.get(code % CODES.len()) {
            Some(found) if code < 2 * CODES.len() => Tone::Dcs(*found, code >= CODES.len()),
            _ => Tone::None,
        },
    }
}

fn number(tone: Tone) -> Option<u8> {
    let place = match tone {
        Tone::None => return Some(0),
        Tone::Ctcss(tone) => tones().position(|t| t == tone)?,
        Tone::Dcs(code, is_turned) => {
            let place = CODES.iter().position(|c| *c == code)?;
            tones().count() + place + if is_turned { CODES.len() } else { 0 }
        }
    };
    Some(place as u8 + 1)
}

fn is_data(hertz: u32) -> bool {
    (DATA_BAND.0..=DATA_BAND.1).contains(&hertz)
}

/// The bit of a channel in one of the two lists.
fn bit(list: usize, number: usize) -> (usize, u8) {
    let place = number - 1;
    (list + place / 8, 0x80 >> (place % 8))
}

fn row(number: usize) -> Range<usize> {
    let start = ROWS + (number - 1) * ROW;
    start..(start + ROW).min(SIZE)
}

/// What the radio notes for itself becomes zeros.
fn without_notes(address: usize, piece: &mut [u8]) {
    for (place, byte) in piece.iter_mut().enumerate() {
        let at = address + place;
        let in_row = at.checked_sub(ROWS).map(|r| r % ROW);
        if at == STATE || in_row.is_some_and(|r| NOTES.contains(&r)) {
            *byte = 0;
        }
    }
}

struct Rows;

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![bit(THERE, number), bit(SCANNED, number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[row(number)];
        let count =
            |at: usize| u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
        let name = &row[NAME.start..NAME.end.min(row.len())];
        let (scanned, mask) = bit(SCANNED, number);
        Some(Channel {
            name: String::from_utf8_lossy(name)
                .trim_end_matches([' ', '\0'])
                .into(),
            receive: count(0),
            send: Some(count(SEND)),
            receive_tone: tone(row[RECEIVE_TONE]),
            send_tone: tone(row[SEND_TONE]),
            power: *POWERS.get(usize::from(row[POWER])).unwrap_or(&Power::High),
            wide: row[FLAGS] & WIDE != 0,
            scan: memory[scanned] & mask != 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let was_free = self.is_free(memory, number);
        let old = self.channel(memory, number);
        let (there, is_there) = bit(THERE, number);
        let (scanned, is_scanned) = bit(SCANNED, number);
        let Some(channel) = channel else {
            memory[row(number)].fill(0);
            memory[there] &= !is_there;
            memory[scanned] &= !is_scanned;
            return;
        };
        memory[there] |= is_there;
        memory[scanned] = memory[scanned] & !is_scanned | if channel.scan { is_scanned } else { 0 };
        let row = &mut memory[row(number)];
        if was_free {
            row.fill(0);
            row[FLAGS] = NEW;
        }
        let send = channel.send.unwrap_or(channel.receive);
        row[..SEND].copy_from_slice(&channel.receive.to_le_bytes());
        row[SEND..RECEIVE_TONE].copy_from_slice(&send.to_le_bytes());
        row[RECEIVE_TONE] = number_of(channel.receive_tone);
        row[SEND_TONE] = number_of(channel.send_tone);
        let mut flags = row[FLAGS] & !(WIDE | SCAN);
        if channel.wide {
            flags |= WIDE;
        }
        if channel.scan {
            flags |= SCAN;
        }
        if is_data(channel.receive) || is_data(send) {
            flags |= DATA;
        }
        row[FLAGS] = flags;
        // 20 W stays 20 W as long as the power is not changed.
        if old.is_none_or(|o| o.power != channel.power) {
            row[POWER] = POWERS
                .iter()
                .rposition(|p| *p == channel.power)
                .unwrap_or(3) as u8;
        }
        let end = NAME.end.min(row.len());
        let letters = channel.name.bytes().chain(std::iter::repeat(b' '));
        for (to, from) in row[NAME.start..end].iter_mut().zip(letters) {
            *to = from;
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let (there, mask) = bit(THERE, number);
        memory[there] & mask == 0 || memory[row(number)][..SEND] == [0; 4]
    }

    fn knows(&self, tone: Tone) -> bool {
        number(tone).is_some()
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        if is_data(channel.receive) != is_data(send) {
            return Err(
                "The radio must hear and send in the same part of its band: both between 219 and 220 MHz, or both above 222 MHz"
                    .into(),
            );
        }
        Ok(())
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

fn number_of(tone: Tone) -> u8 {
    number(tone).unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Reads,
    Writes,
}

#[derive(Default)]
pub(crate) struct Talk {
    mode: Option<Mode>,
}

impl Talk {
    /// Opens the radio for one of the two. It listens only after it was knocked at twice.
    fn open(&mut self, port: &mut Port, mode: Mode) -> Result<(), String> {
        if self.mode == Some(mode) {
            return Ok(());
        }
        self.close(port)?;
        let word = match mode {
            Mode::Reads => READS,
            Mode::Writes => WRITES,
        };
        for _ in 0..3 {
            port.clear()?;
            for _ in 0..2 {
                port.send(&[YES])?;
                port.rest(KNOCK);
            }
            port.send(&[word, YES])?;
            if port.byte(PATIENCE)? == Some(OPENED) {
                self.mode = Some(mode);
                return Ok(());
            }
        }
        Err(SILENT.into())
    }

    fn close(&mut self, port: &mut Port) -> Result<(), String> {
        if self.mode.take().is_some() {
            port.send(&[RESET])?;
            port.byte(PATIENCE)?;
        }
        Ok(())
    }

    fn place(port: &mut Port, block: usize) -> Result<(), String> {
        port.send(&[PLACE, block as u8, (block >> 8) as u8])?;
        match port.byte(PATIENCE)? {
            Some(YES) => Ok(()),
            _ => Err(format!("The radio went silent at {:04X}", block * BLOCK)),
        }
    }

    fn block(port: &mut Port, block: usize) -> Result<Vec<u8>, String> {
        Self::place(port, block)?;
        port.send(&[YES])?;
        let silent = || format!("The radio went silent at {:04X}", block * BLOCK);
        let mut bytes = port.bytes(BLOCK + 1, PATIENCE)?.ok_or_else(silent)?;
        let sum = bytes.pop().unwrap_or_default();
        if sum != bytes.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) {
            return Err("What the radio sent did not arrive whole. Read it again".into());
        }
        Ok(bytes)
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        // After something went wrong it may still be open for the other.
        self.close(port)?;
        self.open(port, Mode::Reads)?;
        let first = Self::block(port, 0)?;
        match first[MODEL] {
            1 | 2 => Err(
                "This radio says that it is something else. Choose its kind and read it again. Nothing was written"
                    .into(),
            ),
            _ => Ok(SAID.to_vec()),
        }
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        self.open(port, Mode::Reads)?;
        let mut piece = Self::block(port, address / BLOCK)?;
        piece.truncate(count);
        without_notes(address, &mut piece);
        Ok(piece)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        self.open(port, Mode::Writes)?;
        for (place, block) in row.chunks(BLOCK).enumerate() {
            let at = address + place * BLOCK;
            let mut block = block.to_vec();
            without_notes(at, &mut block);
            Self::place(port, at / BLOCK)?;
            let sum = block.iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
            block.push(sum.wrapping_neg());
            port.send(&block)?;
            match port.byte(PATIENCE)? {
                Some(YES) => {}
                Some(_) => return Err(format!("The radio refused what was written at {at:04X}")),
                None => return Err(format!("The radio went silent at {at:04X}")),
            }
        }
        Ok(())
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        self.close(port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_of_40_bytes() {
        let mut memory = vec![0; SIZE];
        let mut channel = Channel {
            name: "Db0xy".into(),
            receive: 224_940_000,
            send: Some(223_340_000),
            receive_tone: Tone::None,
            send_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: true,
            scan: true,
        };
        assert!(Rows.is_free(&memory, 10));
        Rows.write(&mut memory, 10, Some(&channel));
        let at = ROWS + 9 * ROW;
        assert_eq!(memory[at..at + 4], 224_940_000u32.to_le_bytes());
        assert_eq!(memory[at + 4..at + 8], 223_340_000u32.to_le_bytes());
        assert_eq!(memory[at + 8..at + 12], [0, 8, 0x59, 1]);
        assert_eq!(memory[at + 12..at + 28], *b"Db0xy           ");
        assert_eq!((memory[THERE + 1], memory[SCANNED + 1]), (0x40, 0x40));
        assert_eq!(Rows.channel(&memory, 10), Some(channel.clone()));
        channel.receive_tone = Tone::Dcs(23, true);
        channel.send_tone = Tone::Dcs(754, false);
        channel.receive = 219_500_000;
        channel.send = Some(219_500_000);
        channel.wide = false;
        channel.scan = false;
        Rows.write(&mut memory, 10, Some(&channel));
        assert_eq!(memory[at + 8..at + 12], [122, 121, 0x29, 1]);
        assert_eq!((memory[THERE + 1], memory[SCANNED + 1]), (0x40, 0));
        assert_eq!(Rows.channel(&memory, 10), Some(channel.clone()));
        channel.send = Some(223_500_000);
        assert!(Rows.fits(&channel).is_err());
        assert!(!Rows.knows(Tone::Ctcss(693)));
        Rows.write(&mut memory, 10, None);
        assert!(Rows.is_free(&memory, 10));
        // The last one ends with the memory.
        assert_eq!(row(COUNT), SIZE - 24..SIZE);
        let mut piece = vec![1; BLOCK];
        without_notes(0, &mut piece);
        assert_eq!(piece[STATE - 1..STATE + 2], [1, 0, 1]);
        without_notes(BLOCK, &mut piece);
        assert_eq!(piece[27..41], [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    }
}
