// SPDX-License-Identifier: MPL-2.0

//! Alinco DR-735T, a radio for the car with 1000 channels.
//!
//! It is asked in lines of text like the older Alincos, but for one channel of 64 bytes at a time, and it must be
//! told before the first one is written. At the end it starts anew.

use std::ops::Range;
use std::time::Duration;

use crate::alinco;
use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;

pub(crate) const ROW: usize = 64;
pub(crate) const WHO: &str = "AL~WHO";
pub(crate) const SAID: &[u8] = b"DR735TN";
const SAID_TOO: &[u8] = b"DR735TE";
/// Said before the first channel is written.
pub(crate) const OPEN: &str = "AL~DR735J";
pub(crate) const END: &str = "AL~RESET";
pub(crate) const ASK: &str = "AL~EEPEL";
pub(crate) const OK: &[u8] = b"OK";
pub(crate) const LINE: &[u8] = b"\r\n";
const PATIENCE: Duration = Duration::from_millis(1500);
const ECHO: Duration = Duration::from_millis(100);

const COUNT: usize = 1000;
const THERE: usize = 0;
const IS_THERE: u8 = 0x55;
const PASSED: usize = 1;
const RECEIVE: usize = 4;
const OFFSET: usize = 8;
const WAY: usize = 12;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const KIND: usize = 13;
const SENT: u8 = 1;
const NEEDED: u8 = 3;
const CODED: u8 = 12;
/// The tone that is sent alone, and the one for both directions.
const TONE: usize = 14;
const BOTH: usize = 15;
const CODE: usize = 16;
const POWER: usize = 18;
const MODE: usize = 20;
const NARROW: u8 = 1;
/// The radio chooses by the frequency.
const AS_USUAL: u8 = 0x80;
const NAME: Range<usize> = 24..30;
const FIRST_LETTER: u8 = 0x30;
const LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ ";
const POWERS: [Power; 3] = [Power::High, Power::Middle, Power::Low];

pub(crate) const DR735: Facts = Facts {
    maker: "Alinco",
    model: "DR-735T",
    numbers: 0..COUNT,
    letters: NAME.end - NAME.start,
    bands: &[(108_000_000, 174_000_000), (400_000_000, 480_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: false,
    counts_tones: true,
    size: COUNT * ROW,
    read: &[0..COUNT * ROW],
    own: &[],
    settings: &[],
    baud: 38400,
    piece: ROW,
    block: ROW,
    layout: &Rows,
    speech: Speech::Rowwise,
    has_middle: true,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

struct Rows;

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![number * ROW..(number + 1) * ROW]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[number * ROW..][..ROW];
        if row[THERE] != IS_THERE {
            return None;
        }
        let count =
            |at: usize| u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
        let (receive, offset) = (count(RECEIVE), count(OFFSET));
        let send = match row[WAY] {
            BELOW => receive.checked_sub(offset)?,
            ABOVE => receive.checked_add(offset)?,
            _ => receive,
        };
        let tone = |at: usize| {
            let tone = alinco::tones().nth(usize::from(row[at]));
            tone.map_or(Tone::None, Tone::Ctcss)
        };
        let (send_tone, receive_tone) = match row[KIND] {
            SENT => (tone(TONE), Tone::None),
            NEEDED => (tone(BOTH), tone(BOTH)),
            CODED => (Tone::at(2, row[CODE]), Tone::at(2, row[CODE])),
            _ => (Tone::None, Tone::None),
        };
        let letter = |l: &u8| {
            let place = usize::from(l.wrapping_sub(FIRST_LETTER));
            char::from(*LETTERS.get(place).unwrap_or(&b' '))
        };
        let name: String = row[NAME].iter().map(letter).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: Some(send),
            receive_tone,
            send_tone,
            power: *POWERS.get(usize::from(row[POWER])).unwrap_or(&Power::High),
            wide: row[MODE] == AS_USUAL || row[MODE] & NARROW == 0,
            scan: row[PASSED] == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let row = &mut memory[number * ROW..][..ROW];
        let Some(channel) = channel else {
            row[THERE] = 0;
            row[RECEIVE..WAY + 1].fill(0);
            row[KIND..CODE + 1].fill(0);
            row[POWER] = 0;
            row[MODE] = AS_USUAL;
            row[NAME].fill(0);
            return;
        };
        if row[THERE] != IS_THERE {
            row.fill(0);
        }
        row[THERE] = IS_THERE;
        row[PASSED] = u8::from(!channel.scan);
        row[RECEIVE..RECEIVE + 4].copy_from_slice(&channel.receive.to_le_bytes());
        let send = channel.send.unwrap_or(channel.receive);
        let offset = send.abs_diff(channel.receive);
        row[OFFSET..OFFSET + 4].copy_from_slice(&offset.to_le_bytes());
        row[WAY] = match () {
            () if send > channel.receive => ABOVE,
            () if send < channel.receive => BELOW,
            () => 0,
        };
        let place = |tone: u16| alinco::tones().position(|t| t == tone).unwrap_or(0) as u8;
        row[KIND] = match (channel.send_tone, channel.receive_tone) {
            (Tone::Ctcss(tone), Tone::None) => {
                // Both places, so that it does not matter which one the radio sends.
                (row[TONE], row[BOTH]) = (place(tone), place(tone));
                SENT
            }
            (Tone::Ctcss(tone), _) => {
                (row[TONE], row[BOTH]) = (place(tone), place(tone));
                NEEDED
            }
            (tone @ Tone::Dcs(..), _) => {
                row[CODE] = tone.place().map_or(0, |(_, place)| place);
                CODED
            }
            (Tone::None, _) => 0,
        };
        row[POWER] = POWERS.iter().position(|p| *p == channel.power).unwrap_or(0) as u8;
        // AM stays AM.
        let kept = if row[MODE] == AS_USUAL {
            0
        } else {
            row[MODE] & !NARROW
        };
        row[MODE] = kept | if channel.wide { 0 } else { NARROW };
        let letters = channel.name.bytes().chain(std::iter::repeat(b' '));
        for (to, from) in row[NAME].iter_mut().zip(letters) {
            let place = LETTERS.iter().position(|l| *l == from.to_ascii_uppercase());
            *to = FIRST_LETTER + place.unwrap_or(LETTERS.len() - 1) as u8;
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[number * ROW + THERE] != IS_THERE
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => alinco::tones().any(|t| t == tone),
            Tone::Dcs(_, is_turned) => !is_turned && tone.place().is_ok(),
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let problem = match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) | (Tone::Ctcss(_), Tone::None) => return Ok(()),
            (Tone::None, _) => "The radio cannot wait for a tone or a code that it does not send",
            (Tone::Dcs(..), Tone::None) => "The radio cannot send a code without waiting for it",
            (send, receive) if send != receive => {
                "The radio has one tone or one code for a channel, the same in both directions"
            }
            _ => return Ok(()),
        };
        Err(problem.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

#[derive(Default)]
pub(crate) struct Talk {
    is_open: bool,
}

impl Talk {
    /// The next line that is not empty and not what was said itself, which comes back on some cables.
    fn line(port: &mut Port) -> Result<Option<Vec<u8>>, String> {
        for _ in 0..4 {
            let mut heard = Vec::new();
            while !heard.ends_with(LINE) {
                match port.byte(PATIENCE)? {
                    Some(byte) if heard.len() < 4 * ROW => heard.push(byte),
                    _ => return Ok(None),
                }
            }
            heard.truncate(heard.len() - LINE.len());
            if !heard.is_empty() && !heard.starts_with(b"AL~") {
                return Ok(Some(heard));
            }
        }
        Ok(None)
    }

    fn say(port: &mut Port, words: &str) -> Result<(), String> {
        port.send(&[words.as_bytes(), LINE].concat())
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.is_open = false;
        port.clear()?;
        Self::say(port, WHO)?;
        let said = Self::line(port)?.ok_or(SILENT)?;
        match said == SAID || said == SAID_TOO {
            true => Ok(SAID.to_vec()),
            false => Err(
                "This radio says that it is something else. Choose its kind and read it again. Nothing was written"
                    .into(),
            ),
        }
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        Self::say(port, &format!("{ASK}{address:04X}R"))?;
        let silent = || format!("The radio went silent at {address:04X}");
        let line = Self::line(port)?.ok_or_else(silent)?;
        match alinco::bytes_of(&line).filter(|p| p.len() == ROW) {
            Some(mut piece) => {
                piece.truncate(count);
                Ok(piece)
            }
            None => Err("What the radio sent did not arrive whole. Read it again".into()),
        }
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let refused = || format!("The radio did not take what was sent for {address:04X}");
        if !self.is_open {
            Self::say(port, OPEN)?;
            if Self::line(port)?.as_deref() != Some(OK) {
                return Err(refused());
            }
            self.is_open = true;
        }
        let digits: String = row.iter().map(|b| format!("{b:02X}")).collect();
        Self::say(port, &format!("{ASK}{address:04X}W{digits}"))?;
        match Self::line(port)?.as_deref() == Some(OK) {
            true => Ok(()),
            false => Err(refused()),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        if std::mem::take(&mut self.is_open) {
            Self::say(port, END)?;
            while port.byte(ECHO)?.is_some() {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_of_64_bytes() {
        let mut memory = vec![0xff; DR735.size];
        let mut channel = Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            receive_tone: Tone::None,
            send_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: true,
            scan: false,
        };
        Rows.write(&mut memory, 2, Some(&channel));
        let row = &memory[2 * ROW..][..ROW];
        assert_eq!(row[..4], [0x55, 1, 0, 0]);
        assert_eq!(row[4..8], 145_612_500u32.to_le_bytes());
        assert_eq!(row[8..12], 600_000u32.to_le_bytes());
        assert_eq!(row[12..21], [1, 1, 8, 8, 0, 0, 1, 0, 0]);
        assert_eq!(row[NAME], [0x3d, 0x3b, 0x30, 0x51, 0x52, 0x54]);
        assert_eq!(Rows.channel(&memory, 2), Some(channel.clone()));
        channel.send_tone = Tone::Dcs(25, false);
        channel.receive_tone = Tone::Dcs(25, false);
        channel.send = Some(146_212_500);
        channel.wide = false;
        channel.scan = true;
        Rows.write(&mut memory, 2, Some(&channel));
        let row = &memory[2 * ROW..][..ROW];
        assert_eq!(row[12..21], [2, 12, 8, 8, 1, 0, 1, 0, 1]);
        assert_eq!(Rows.channel(&memory, 2), Some(channel.clone()));
        channel.receive_tone = Tone::None;
        assert!(Rows.fits(&channel).is_err());
        assert!(!Rows.knows(Tone::Ctcss(1598)));
        Rows.write(&mut memory, 2, None);
        assert!(Rows.is_free(&memory, 2));
    }
}
