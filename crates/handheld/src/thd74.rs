// SPDX-License-Identifier: MPL-2.0

//! Kenwood TH-D74 and TH-D75.
//!
//! They are told in a line of text to be programmed, and from then on give and take blocks of 256 bytes at a higher
//! speed. A channel is in three places: a mark that says whether it is there, the channel itself in groups of six,
//! and its name.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;

pub(crate) const BLOCK: usize = 256;
pub(crate) const SIZE: usize = 0x7a300;
pub(crate) const READS: u8 = b'R';
pub(crate) const WRITES: u8 = b'W';
pub(crate) const END: u8 = b'E';
pub(crate) const YES: u8 = 0x06;
pub(crate) const LINE: u8 = b'\r';
pub(crate) const PROGRAM: &str = "0M PROGRAM";
pub(crate) const PROGRAMMED: &str = "0M";
/// The speeds that can be set on the radio. Over USB any of them does.
const SPEEDS: [u32; 4] = [9600, 19200, 38400, 57600];
const FAST: u32 = 57600;
const PATIENCE: Duration = Duration::from_secs(2);
const SHORT: Duration = Duration::from_millis(300);

const MARKS: usize = 0x2000;
const MARK: usize = 4;
/// A mark says the band of a channel that is there.
const FREE: u8 = 0xff;
const PASSED: usize = 1;
const GROUP: usize = 2;
const ROWS: usize = 0x4000;
const ROW: usize = 40;
const NAMES: usize = 0x10000;
const NAME: usize = 16;
const RECEIVE: usize = 0;
const OFFSET: usize = 4;
const STEPS: usize = 8;
const MODE: usize = 9;
const NARROW: u8 = 0x08;
const FM: u8 = 0;
const NARROW_FM: u8 = 6;
const TONES_ON: usize = 10;
const TONE_ON: u8 = 0x80;
const BOTH_ON: u8 = 0x40;
const CODE_ON: u8 = 0x20;
const MIXED_ON: u8 = 0x10;
const APART: u8 = 0x04;
const WAY: u8 = 0x03;
const TONE: usize = 11;
const BOTH: usize = 12;
const CODE: usize = 13;
const MIXED: usize = 14;
/// Two bits that the program of the maker always sets.
const ALWAYS: u8 = 0x0c;
/// The furthest that the one to send on can be away as a distance.
const FURTHEST: u32 = 60_000_000;

pub(crate) const THD74: Facts = Facts {
    maker: "Kenwood",
    model: "TH-D74",
    numbers: 0..1000,
    letters: 16,
    bands: &[(100_000, 470_000_000)],
    is_coarse: true,
    has_power: false,
    can_only_listen: false,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    // The last two blocks are not written.
    own: &[SIZE - 2 * BLOCK..SIZE],
    settings: &[],
    baud: 9600,
    piece: BLOCK,
    block: BLOCK,
    layout: &Rows,
    speech: Speech::Programmed("TH-D74"),
    has_middle: false,
    has_small_letters: true,
    // What files of another program call it.
    also: &["TH-D74 (clone mode)"],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const THD75: Facts = Facts {
    model: "TH-D75",
    also: &[],
    speech: Speech::Programmed("TH-D75"),
    ..THD74
};

struct Rows;

impl Rows {
    fn mark(number: usize) -> usize {
        MARKS + number * MARK
    }

    fn row(number: usize) -> usize {
        ROWS + number / 6 * BLOCK + number % 6 * ROW
    }

    fn name(number: usize) -> usize {
        NAMES + number * NAME
    }

    fn number(row: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]])
    }

    /// The place of a step that a frequency fits.
    fn step(frequency: u32) -> u8 {
        u8::from(!frequency.is_multiple_of(5000))
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let (mark, row, name) = (Self::mark(number), Self::row(number), Self::name(number));
        vec![mark..mark + MARK, row..row + ROW, name..name + NAME]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = &memory[Self::mark(number)..][..MARK];
        if mark[0] == FREE {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let receive = Self::number(row, RECEIVE);
        let offset = Self::number(row, OFFSET);
        let on = row[TONES_ON];
        let send = match (on & APART != 0, on & WAY) {
            (true, _) => offset,
            (_, 1) => receive.checked_add(offset)?,
            (_, 2) => receive.checked_sub(offset)?,
            _ => receive,
        };
        let tone = |at: usize| Tone::at(1, row[at] & 0x3f);
        let code = Tone::at(2, row[CODE] & 0x7f);
        let (send_tone, receive_tone) = match () {
            () if on & TONE_ON != 0 => (tone(TONE), Tone::None),
            () if on & BOTH_ON != 0 => (tone(BOTH), tone(BOTH)),
            () if on & CODE_ON != 0 => (code, code),
            () if on & MIXED_ON != 0 => match row[MIXED] >> 4 & 3 {
                0 => (code, Tone::None),
                1 => (tone(TONE), code),
                2 => (code, tone(BOTH)),
                _ => (tone(TONE), tone(BOTH)),
            },
            () => (Tone::None, Tone::None),
        };
        let name = &memory[Self::name(number)..][..NAME];
        let name: String = name
            .iter()
            .take_while(|l| **l != 0)
            .map(|l| char::from(*l))
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: Some(send),
            receive_tone,
            send_tone,
            power: Power::High,
            wide: row[MODE] >> 4 & 7 != NARROW_FM,
            scan: mark[PASSED] & 1 == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let (mark, at, name) = (Self::mark(number), Self::row(number), Self::name(number));
        let Some(channel) = channel else {
            memory[mark] = FREE;
            memory[mark + PASSED] &= !1;
            memory[mark + GROUP] = 0;
            memory[at..at + ROW].fill(0xff);
            memory[name..name + NAME].fill(0);
            return;
        };
        let send = channel.send.unwrap_or(channel.receive);
        if memory[mark] == FREE {
            memory[mark + GROUP] = 0;
            memory[at..at + ROW].fill(0);
            memory[at + MIXED] = ALWAYS;
        }
        // The mark says the band of the frequency it sends on.
        memory[mark] = match send {
            0..150_000_000 => 0,
            150_000_000..400_000_000 => 1,
            _ => 2,
        };
        let passed = &mut memory[mark + PASSED];
        *passed = *passed & !1 | u8::from(!channel.scan);
        let row = &mut memory[at..at + ROW];
        row[RECEIVE..RECEIVE + 4].copy_from_slice(&channel.receive.to_le_bytes());
        let far = send.abs_diff(channel.receive);
        let (way, offset) = match far {
            0 => (0, 0),
            _ if far < FURTHEST && send > channel.receive => (1, far),
            _ if far < FURTHEST => (2, far),
            _ => (APART, send),
        };
        row[OFFSET..OFFSET + 4].copy_from_slice(&offset.to_le_bytes());
        let apart = if way == APART { Self::step(send) } else { 0 };
        row[STEPS] = Self::step(channel.receive) << 4 | apart;
        // Other ways of speaking than FM stay as they are.
        let mode = row[MODE] >> 4 & 7;
        if mode == FM || mode == NARROW_FM {
            let new = if channel.wide { FM } else { NARROW_FM };
            let narrow = if channel.wide { 0 } else { NARROW };
            row[MODE] = row[MODE] & 0x87 | new << 4 | narrow;
        }
        let place = |tone: Tone| tone.place().map_or(0, |(_, place)| place);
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
        row[TONES_ON] = on | way;
        row[MIXED] = row[MIXED] & !0x30 | mixed << 4;
        for (tone, is_sent) in [(channel.send_tone, true), (channel.receive_tone, false)] {
            match tone {
                Tone::Ctcss(_) if is_sent && on != BOTH_ON => row[TONE] = place(tone),
                Tone::Ctcss(_) => row[BOTH] = row[BOTH] & 0xc0 | place(tone),
                Tone::Dcs(..) => row[CODE] = row[CODE] & 0x80 | place(tone),
                Tone::None => {}
            }
        }
        let letters = channel.name.bytes().chain(std::iter::repeat(b' '));
        for (to, from) in memory[name..name + NAME].iter_mut().zip(letters) {
            *to = from;
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::mark(number)] == FREE
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => TONES.contains(&tone),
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
}

pub(crate) struct Talk {
    name: &'static str,
    is_open: bool,
}

impl Talk {
    pub(crate) fn new(name: &'static str) -> Self {
        Self {
            name,
            is_open: false,
        }
    }

    /// The line that the radio answers. `None` if it stays silent.
    fn ask(port: &mut Port, words: &str) -> Result<Option<String>, String> {
        port.send(&[words.as_bytes(), &[LINE]].concat())?;
        let mut line = Vec::new();
        loop {
            match port.byte(SHORT)? {
                Some(LINE) => break,
                Some(byte) if line.len() < 64 => line.push(byte),
                _ => return Ok(None),
            }
        }
        Ok(Some(String::from_utf8_lossy(&line).trim().to_owned()))
    }

    fn head(word: u8, address: usize) -> [u8; 5] {
        let block = (address / BLOCK) as u16;
        let [high, low] = block.to_be_bytes();
        [word, high, low, 0, 0]
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        // After something went wrong it may still be in the middle of it.
        if std::mem::take(&mut self.is_open) {
            port.send(&[END])?;
            port.rest(Duration::from_millis(500));
        }
        let mut said = None;
        for speed in SPEEDS {
            port.speed(speed)?;
            // Whatever was typed before is ended, and what the radio says to that is thrown away.
            Self::ask(port, "")?;
            port.rest(SHORT);
            port.clear()?;
            let answer = Self::ask(port, "ID")?;
            if let Some(name) = answer.as_deref().and_then(|a| a.strip_prefix("ID ")) {
                said = Some(name.trim().to_owned());
                break;
            }
        }
        let said = said.ok_or(SILENT)?;
        if said != self.name {
            return Err(format!(
                "This radio says that it is \"{said}\". Choose its kind and read it again. Nothing was written"
            ));
        }
        if Self::ask(port, PROGRAM)?.as_deref() != Some(PROGRAMMED) {
            return Err("The radio did not begin to be programmed".into());
        }
        port.speed(FAST)?;
        // It may say one more byte, which means nothing.
        port.byte(SHORT)?;
        self.is_open = true;
        Ok(said.into_bytes())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let silent = || format!("The radio went silent at {address:05X}");
        let head = Self::head(READS, address);
        port.send(&head)?;
        let answer = port.bytes(head.len(), PATIENCE)?.ok_or_else(silent)?;
        if answer[0] != WRITES || answer[1..3] != head[1..3] {
            return Err(format!("The radio gave something else than {address:05X}"));
        }
        let piece = port.bytes(BLOCK, PATIENCE)?.ok_or_else(silent)?;
        port.send(&[YES])?;
        match port.byte(PATIENCE)? {
            Some(YES) => Ok(piece[..count.min(BLOCK)].to_vec()),
            _ => Err(silent()),
        }
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        port.send(&[&Self::head(WRITES, address)[..], row].concat())?;
        match port.byte(PATIENCE)? {
            Some(YES) => Ok(()),
            _ => Err(format!(
                "The radio did not take what was written at {address:05X}"
            )),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        if std::mem::take(&mut self.is_open) {
            port.send(&[END])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_in_three_places() {
        let mut memory = vec![0xff; SIZE];
        let mut channel = Channel {
            name: "Relay".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            receive_tone: Tone::None,
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: true,
            scan: false,
        };
        Rows.write(&mut memory, 7, Some(&channel));
        assert_eq!(memory[MARKS + 28..][..3], [0, 0xff, 0]);
        let row = &memory[ROWS + BLOCK + ROW..][..ROW];
        assert_eq!(row[..4], 145_612_500u32.to_le_bytes());
        assert_eq!(row[4..8], 600_000u32.to_le_bytes());
        assert_eq!(row[8..15], [0x10, 0x00, 0x82, 8, 0, 0, 0x0c]);
        assert_eq!(&memory[NAMES + 7 * NAME..][..NAME], b"Relay           ");
        assert_eq!(Rows.channel(&memory, 7), Some(channel.clone()));
        // A tone one way and a code the other, narrow, and far away.
        channel.send_tone = Tone::Dcs(25, false);
        channel.receive_tone = Tone::Ctcss(1000);
        channel.send = Some(433_500_000);
        channel.wide = false;
        channel.scan = true;
        Rows.write(&mut memory, 7, Some(&channel));
        let row = &memory[ROWS + BLOCK + ROW..][..ROW];
        assert_eq!(row[4..8], 433_500_000u32.to_le_bytes());
        assert_eq!(row[8..15], [0x10, 0x68, 0x14, 8, 12, 1, 0x2c]);
        assert_eq!(memory[MARKS + 28..][..2], [2, 0xfe]);
        assert_eq!(Rows.channel(&memory, 7), Some(channel.clone()));
        channel.receive_tone = Tone::Dcs(31, false);
        assert!(Rows.fits(&channel).is_err());
        channel.send_tone = Tone::None;
        assert!(Rows.fits(&channel).is_err());
        assert!(!Rows.knows(Tone::Dcs(25, true)));
        Rows.write(&mut memory, 7, None);
        assert!(Rows.is_free(&memory, 7));
        assert_eq!(Rows.channel(&memory, 7), None);
    }
}
