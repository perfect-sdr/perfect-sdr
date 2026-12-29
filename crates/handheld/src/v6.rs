// SPDX-License-Identifier: MPL-2.0

//! Weierwei VEV-V6: a small radio for 70 cm that is asked slowly, 16 bytes at a time.
//!
//! Its memory is eight pages with gaps between them. Here the pages stand one behind the other, as in the files
//! of other programs. A channel has 14 bytes and no name. Its frequency is a count of 100 kHz and a small count
//! of steps of 5 or 6.25 kHz on top, and what it sends is that far above or below.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;

pub(crate) const HELLO: &[u8; 6] = b"FEIJIE";
pub(crate) const END: &[u8; 4] = b"DONE";
pub(crate) const READS: u8 = 0x52;
pub(crate) const WRITES: u8 = 0x57;
pub(crate) const YES: u8 = 0x06;
/// So long is what it says about itself. Its band is in there.
pub(crate) const SAYS: usize = 18;
const PATIENCE: Duration = Duration::from_secs(2);
/// The end of the talk before takes it a while at this speed.
const REST: Duration = Duration::from_millis(350);
const TRIES: usize = 3;

const PAGE: usize = 0x0100;
const PAGES: usize = 8;
const SIZE: usize = PAGES * PAGE;
/// Where the first page is in the radio, and how far it is to the next one.
const FIRST_PAGE: usize = 0xa000;
const APART: usize = 0x0200;
const PIECE: usize = 16;
const ROW: usize = 14;
const ON_A_PAGE: usize = 18;

const COARSE: usize = 0;
/// The steps on top of the 100 kHz, and the width.
const FINE: usize = 2;
const WIDE: u8 = 0x40;
const STEPS: u8 = 0x1f;
const FAR: usize = 4;
/// Without a distance it has this one, and both directions.
const NOT_FAR: u8 = 0x0a;
const FAR_FINE: usize = 5;
const BELOW: u8 = 0x80;
const ABOVE: u8 = 0x40;
const HEARD: usize = 6;
const SENT: usize = 7;
const POWER: usize = 8;
const HIGH: u8 = 0x02;
const MARKS: usize = 9;
/// The steps are 5 kHz, else 6.25 kHz.
const FIVE: u8 = 0x20;
const NOTHING_SENT: u8 = 0x06;
const IS_HEARD: u8 = 0x01;
/// What stays in that byte as it is.
const KEPT: u8 = 0x48;
const HUNDRED: u32 = 100_000;

pub(crate) const V6: Facts = Facts {
    maker: "Weierwei",
    model: "VEV-V6",
    numbers: 1..129,
    letters: 0,
    bands: &[(400_000_000, 470_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 2400,
    piece: PIECE,
    block: PIECE,
    layout: &Rows,
    speech: Speech::Paged,
    has_middle: false,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let place = number - 1;
        let start = place / ON_A_PAGE * PAGE + place % ON_A_PAGE * ROW;
        start..start + ROW
    }

    /// The step in which both can be counted, if there is one.
    fn step(receive: u32, far: u32) -> Option<u32> {
        [5000, 6250]
            .into_iter()
            .find(|step| receive.is_multiple_of(*step) && far.is_multiple_of(*step))
    }

    fn tone(place: u8) -> Tone {
        let tone = TONES.get(usize::from(place));
        tone.map_or(Tone::None, |tone| Tone::Ctcss(*tone))
    }

    fn place(tone: Tone) -> u8 {
        match tone {
            Tone::Ctcss(tone) => TONES.iter().position(|t| *t == tone).unwrap_or(0) as u8,
            _ => 0,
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
        let step = if row[MARKS] & FIVE == 0 { 6250 } else { 5000 };
        let coarse = u32::from(u16::from_be_bytes([row[COARSE], row[COARSE + 1]]));
        let receive = coarse * HUNDRED + u32::from(row[FINE] & STEPS) * step;
        let far = u32::from(row[FAR]) * HUNDRED + u32::from(row[FAR_FINE] & STEPS) * step;
        let send = match (row[FAR_FINE] & BELOW != 0, row[FAR_FINE] & ABOVE != 0) {
            (true, true) => Some(receive),
            (true, false) => receive.checked_sub(far),
            _ => receive.checked_add(far),
        };
        Some(Channel {
            name: String::new(),
            receive,
            send: Some(send?),
            receive_tone: match row[MARKS] & IS_HEARD {
                0 => Tone::None,
                _ => Self::tone(row[HEARD]),
            },
            send_tone: match row[MARKS] & NOTHING_SENT {
                NOTHING_SENT => Tone::None,
                _ => Self::tone(row[SENT]),
            },
            power: match row[POWER] & HIGH {
                0 => Power::Low,
                _ => Power::High,
            },
            wide: row[FINE] & WIDE != 0,
            scan: true,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let row = &mut memory[Self::row(number)];
        let Some(channel) = channel else {
            row.fill(0xff);
            return;
        };
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let step = Self::step(channel.receive, far).unwrap_or(5000);
        let fine = |hz: u32| (hz % HUNDRED / step) as u8 & STEPS;
        let coarse = (channel.receive / HUNDRED) as u16;
        row[COARSE..COARSE + 2].copy_from_slice(&coarse.to_be_bytes());
        let wide = if channel.wide { WIDE } else { 0 };
        row[FINE] = row[FINE] & !(WIDE | STEPS) | wide | fine(channel.receive);
        row[FINE + 1] = 0;
        let (count, way, steps) = match send {
            send if send > channel.receive => ((far / HUNDRED) as u8, ABOVE, fine(far)),
            send if send < channel.receive => ((far / HUNDRED) as u8, BELOW, fine(far)),
            _ => (NOT_FAR, ABOVE | BELOW, 0),
        };
        row[FAR] = count;
        row[FAR_FINE] = row[FAR_FINE] & !(ABOVE | BELOW | STEPS) | way | steps;
        row[HEARD] = Self::place(channel.receive_tone);
        row[SENT] = Self::place(channel.send_tone);
        let high = if channel.power == Power::Low { 0 } else { HIGH };
        row[POWER] = row[POWER] & 0xfc | high;
        let five = if step == 5000 { FIVE } else { 0 };
        let sent = match channel.send_tone {
            Tone::None => NOTHING_SENT,
            _ => 0,
        };
        let heard = u8::from(channel.receive_tone != Tone::None);
        row[MARKS] = row[MARKS] & KEPT | five | sent | heard;
        row[MARKS + 1..].fill(0xff);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)][..2] == [0xff; 2]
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
        if Self::step(channel.receive, far).is_none() {
            return Err("The radio only has frequencies in steps of 5 and 6.25 kHz".into());
        }
        match far / HUNDRED > 255 {
            true => {
                Err("The radio cannot send more than 25.5 MHz away from where it listens".into())
            }
            false => Ok(()),
        }
    }
}

/// Where in the radio a place of the memory is, which has its pages one behind the other.
pub(crate) fn there(address: usize) -> usize {
    FIRST_PAGE + address / PAGE * APART + address % PAGE
}

/// The other way round. `None` between the pages, where the radio has nothing.
pub(crate) fn here(address: usize) -> Option<usize> {
    let from = address.checked_sub(FIRST_PAGE)?;
    let page = from / APART;
    (from % APART < PAGE && page < PAGES).then_some(page * PAGE + from % APART)
}

/// What asks for bytes or brings them: what is wanted, how many, and where.
pub(crate) fn head(does: u8, address: usize, count: usize) -> [u8; 4] {
    let [high, low] = (there(address) as u16).to_be_bytes();
    [does, count as u8, high, low]
}

pub(crate) struct Talk {
    is_open: bool,
}

impl Talk {
    pub(crate) fn new() -> Self {
        Self { is_open: false }
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.is_open = false;
        for _ in 0..TRIES {
            // It may still be in a talk that was not ended.
            port.send(END)?;
            port.rest(REST);
            port.clear()?;
            port.send(HELLO)?;
            if port.bytes(SAYS, PATIENCE)?.is_some() {
                self.is_open = true;
                return Ok(HELLO.to_vec());
            }
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let mut all = Vec::new();
        for address in (address..address + count).step_by(PIECE) {
            port.send(&head(READS, address, PIECE))?;
            let silent = || format!("The radio went silent at {address:04X}");
            match port.bytes(1 + PIECE, PATIENCE)?.ok_or_else(silent)? {
                piece if piece[0] == YES => all.extend(&piece[1..]),
                _ => {
                    return Err(format!(
                        "The radio does not give what it has at {address:04X}"
                    ));
                }
            }
        }
        all.truncate(count);
        Ok(all)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        for (at, piece) in row.chunks(PIECE).enumerate() {
            let address = address + at * PIECE;
            port.send(&[&head(WRITES, address, piece.len())[..], piece].concat())?;
            if port.byte(PATIENCE)? != Some(YES) {
                return Err(format!(
                    "The radio did not take what was written at {address:04X}"
                ));
            }
        }
        Ok(())
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        if std::mem::take(&mut self.is_open) {
            port.send(END)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_and_its_place() {
        let mut memory = vec![0xff; SIZE];
        let mut channel = Channel {
            name: String::new(),
            receive: 435_587_500,
            send: Some(435_587_500),
            receive_tone: Tone::None,
            send_tone: Tone::None,
            power: Power::High,
            wide: true,
            scan: true,
        };
        Rows.write(&mut memory, 1, Some(&channel));
        assert_eq!(
            memory[..ROW],
            [
                0x11, 0x03, 0xee, 0, 0x0a, 0xe0, 0, 0, 0xfe, 0x4e, 0xff, 0xff, 0xff, 0xff
            ]
        );
        assert_eq!(Rows.channel(&memory, 1), Some(channel.clone()));
        channel.receive = 439_050_000;
        channel.send = Some(431_450_000);
        channel.send_tone = Tone::Ctcss(885);
        channel.receive_tone = Tone::Ctcss(885);
        Rows.write(&mut memory, 19, Some(&channel));
        assert_eq!(
            memory[PAGE..PAGE + 10],
            [0x11, 0x26, 0xea, 0, 76, 0xa0, 8, 8, 0xfe, 0x69]
        );
        assert_eq!(Rows.channel(&memory, 19), Some(channel));
        assert_eq!(head(READS, 0x0110, PIECE), [0x52, 16, 0xa2, 0x10]);
        assert_eq!(here(0xa210), Some(0x0110));
        assert_eq!(here(0xa100), None);
    }
}
