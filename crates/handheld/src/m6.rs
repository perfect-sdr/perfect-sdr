// SPDX-License-Identifier: MPL-2.0

//! KSUN M6: a small radio for 70 cm with 80 channels of ten bytes.
//!
//! It gives 16 bytes to each question, with a sum behind them. Before it takes anything it must be told so, and
//! it starts anew when that is over. Both frequencies of a channel share five bytes, counted in steps of 500 Hz.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;

pub(crate) const READS: u8 = b'R';
pub(crate) const WRITES: u8 = b'W';
pub(crate) const YES: u8 = 0x06;
/// Before it takes rows, and after them.
pub(crate) const TAKE: [u8; 4] = [0x32, 0x31, 0x05, 0x10];
pub(crate) const LEAVE: [u8; 4] = [0x32, 0x31, 0x05, 0xee];
/// Its memory begins here.
pub(crate) const FIRST: usize = 0x0050;
pub(crate) const PIECE: usize = 16;
const PATIENCE: Duration = Duration::from_secs(1);
/// So long it needs to start anew.
const RESTART: Duration = Duration::from_secs(2);
const TRIES: usize = 3;

const ROWS: usize = 16;
const ROW: usize = 10;
const COUNT: usize = 80;
const SIZE: usize = ROWS + COUNT * ROW;
const STEP: u32 = 500;
/// Two bits for the kind of a tone and twelve for the tone, with two marks above them.
const HEARD: usize = 5;
const LOW: u16 = 0x8000;
const QUIET: u16 = 0x4000;
const SENT: usize = 7;
const NARROW: u16 = 0x8000;
const PASSED: u16 = 0x4000;
const KIND: u16 = 0x3000;
const CODED: u16 = 0x1000;
const TURNED: u16 = 0x2000;
const NO_TONE: u16 = 0x3000;
const MORE: usize = 9;

pub(crate) const M6: Facts = Facts {
    maker: "KSUN",
    model: "M6",
    numbers: 1..COUNT + 1,
    letters: 0,
    bands: &[(400_000_000, 480_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    // How it is set.
    own: &[0..ROWS],
    settings: &[],
    baud: 4800,
    piece: PIECE,
    block: PIECE,
    layout: &Rows,
    speech: Speech::Summed,
    has_middle: false,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + (number - 1) * ROW;
        start..start + ROW
    }

    fn word(bytes: &[u8]) -> u16 {
        u16::from_be_bytes([bytes[0], bytes[1]])
    }

    /// A code is kept as the number that its digits make when they are read in eights.
    fn tone(word: u16) -> Tone {
        let value = word & 0x0fff;
        let code = (value >> 6) * 100 + (value >> 3 & 7) * 10 + (value & 7);
        match word & KIND {
            0 => Tone::Ctcss(value),
            CODED => Tone::Dcs(code, false),
            TURNED => Tone::Dcs(code, true),
            _ => Tone::None,
        }
    }

    fn tone_bits(tone: Tone) -> u16 {
        let eights = |code: u16| (code / 100 % 10) << 6 | (code / 10 % 10) << 3 | (code % 10);
        match tone {
            Tone::None => NO_TONE,
            Tone::Ctcss(tone) => tone & 0x0fff,
            Tone::Dcs(code, false) => CODED | eights(code),
            Tone::Dcs(code, true) => TURNED | eights(code),
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let [a, b, c, d, e] = [row[0], row[1], row[2], row[3], row[4]].map(u32::from);
        let receive = (a << 12 | b << 4 | c >> 4) * STEP;
        let send = ((c & 0x0f) << 16 | d << 8 | e) * STEP;
        let (heard, sent) = (Self::word(&row[HEARD..]), Self::word(&row[SENT..]));
        Some(Channel {
            name: String::new(),
            receive,
            send: (heard & QUIET == 0).then_some(send),
            receive_tone: Self::tone(heard),
            send_tone: Self::tone(sent),
            power: match heard & LOW {
                0 => Power::High,
                _ => Power::Low,
            },
            wide: sent & NARROW == 0,
            scan: sent & PASSED == 0,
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
            row[MORE] = 0;
        }
        let receive = channel.receive / STEP;
        let send = channel.send.unwrap_or(channel.receive) / STEP;
        row[0] = (receive >> 12) as u8;
        row[1] = (receive >> 4) as u8;
        row[2] = ((receive & 0x0f) << 4) as u8 | (send >> 16 & 0x0f) as u8;
        row[3] = (send >> 8) as u8;
        row[4] = send as u8;
        let low = if channel.power == Power::Low { LOW } else { 0 };
        let quiet = if channel.send.is_none() { QUIET } else { 0 };
        let heard = low | quiet | Self::tone_bits(channel.receive_tone);
        row[HEARD..HEARD + 2].copy_from_slice(&heard.to_be_bytes());
        let narrow = if channel.wide { 0 } else { NARROW };
        let passed = if channel.scan { 0 } else { PASSED };
        let sent = narrow | passed | Self::tone_bits(channel.send_tone);
        row[SENT..SENT + 2].copy_from_slice(&sent.to_be_bytes());
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)][..5] == [0xff; 5]
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        match channel.receive.is_multiple_of(STEP) && send.is_multiple_of(STEP) {
            true => Ok(()),
            false => Err("The radio only has frequencies in steps of 500 Hz".into()),
        }
    }
}

/// What is said gets this behind it: all of it added up, and two more.
pub(crate) fn summed(said: &[u8]) -> Vec<u8> {
    let sum = said.iter().fold(2u8, |sum, b| sum.wrapping_add(*b));
    [said, &[sum]].concat()
}

/// The beginning of what asks for a row or brings one. The memory of the radio begins further up.
pub(crate) fn head(does: u8, address: usize) -> [u8; 3] {
    let [high, low] = ((FIRST + address) as u16).to_be_bytes();
    [does, high, low]
}

pub(crate) struct Talk {
    /// Whether it was told that rows come.
    takes: bool,
}

impl Talk {
    pub(crate) fn new() -> Self {
        Self { takes: false }
    }

    fn ask(port: &mut Port, address: usize) -> Result<Option<Vec<u8>>, String> {
        let head = head(READS, address);
        port.send(&summed(&head))?;
        let Some(answer) = port.bytes(head.len() + PIECE + 1, PATIENCE)? else {
            return Ok(None);
        };
        let (said, _) = answer.split_at(answer.len() - 1);
        let is_whole = said.starts_with(&head) && summed(said) == answer;
        Ok(is_whole.then(|| said[head.len()..].to_vec()))
    }

    /// Ends the taking of rows. The radio starts anew and says nothing to it.
    fn leave(&mut self, port: &mut Port) -> Result<(), String> {
        if std::mem::take(&mut self.takes) {
            port.send(&summed(&LEAVE))?;
            port.rest(RESTART);
        }
        Ok(())
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.leave(port)?;
        // It does not say what it is. That it answers in this way must do.
        for _ in 0..TRIES {
            port.clear()?;
            if Self::ask(port, 0)?.is_some() {
                return Ok(b"M6".to_vec());
            }
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        self.leave(port)?;
        let mut all = Vec::new();
        for address in (address..address + count).step_by(PIECE) {
            let mut piece = None;
            for _ in 0..TRIES {
                piece = Self::ask(port, address)?;
                if piece.is_some() {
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
        if !self.takes {
            port.send(&summed(&TAKE))?;
            if port.byte(PATIENCE)? != Some(YES) {
                return Err(
                    "The radio does not take anything now. Switch it off and on and try again"
                        .into(),
                );
            }
            self.takes = true;
        }
        for (at, piece) in row.chunks(PIECE).enumerate() {
            let address = address + at * PIECE;
            port.send(&summed(&[&head(WRITES, address)[..], piece].concat()))?;
            if port.byte(PATIENCE)? != Some(YES) {
                return Err(format!(
                    "The radio did not take what was written at {address:04X}"
                ));
            }
        }
        Ok(())
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        self.leave(port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_and_what_is_said() {
        let mut memory = vec![0xff; SIZE];
        let channel = Channel {
            name: String::new(),
            receive: 446_006_000,
            send: Some(446_006_000),
            receive_tone: Tone::Dcs(23, false),
            send_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: false,
            scan: false,
        };
        Rows.write(&mut memory, 1, Some(&channel));
        let row = &memory[ROWS..ROWS + ROW];
        assert_eq!(row[..5], [0xd9, 0xc6, 0xcd, 0x9c, 0x6c]);
        assert_eq!(row[5..], [0x90, 0x13, 0xc3, 0x75, 0]);
        assert_eq!(Rows.channel(&memory, 1), Some(channel.clone()));
        let quiet = Channel {
            send: None,
            ..channel
        };
        Rows.write(&mut memory, 80, Some(&quiet));
        assert_eq!(Rows.channel(&memory, 80), Some(quiet));
        assert_eq!(summed(&head(READS, 0x10)), [b'R', 0x00, 0x60, 0xb4]);
    }
}
