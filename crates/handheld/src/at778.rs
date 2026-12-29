// SPDX-License-Identifier: MPL-2.0

//! The AnyTone AT-778UV for the car and those that Retevis, CRT, Midland and Yedro sell as their own.
//!
//! They are spoken to like the small Yaesu radios, with other rows: a channel has 32 bytes, and one bit each says
//! whether it is there and whether the radio stops at it when it scans. The whole memory is written, as its maker
//! does it.

use std::ops::Range;
use std::time::Duration;

use crate::at5888;
use crate::channel::{Channel, Power, TONES, Tone, read_frequency, write_frequency};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::ft4::{END, OPENED, READS, WHO, WRITES, YES, sum};
use crate::job::{Radio, SILENT};
use crate::port::Port;

const NUMBERS: Range<usize> = 1..201;
const ROW: usize = 32;
/// One bit for each channel: whether it is there, and whether the radio stops at it when it scans.
pub(crate) const USED: usize = 0x1940;
const SCANNED: usize = 0x1960;
const SIZE: usize = 0x32a0;

const RECEIVE: Range<usize> = 0..4;
/// How far away it sends, or the frequency itself.
const DISTANCE: Range<usize> = 4..8;
/// The power in two bits and the way to the frequency it sends on in the lowest two.
const WAY: usize = 9;
const ABOVE: u8 = 1;
const BELOW: u8 = 2;
const WRITTEN: u8 = 3;
const POWERS: [Power; 3] = [Power::Low, Power::Middle, Power::High];
/// The width in two bits, and whether it never sends in the lowest one.
const WIDTH: usize = 10;
const WIDE: u8 = 2 << 2;
const SILENCED: u8 = 1;
/// Which tones and codes count.
const COUNTS: usize = 11;
const HEARS_CODE: u8 = 8;
const HEARS_TONE: u8 = 4;
const SENDS_CODE: u8 = 2;
const SENDS_TONE: u8 = 1;
const RECEIVE_TONE: usize = 12;
const SEND_TONE: usize = 13;
/// A code in nine bits, and one more for whether it is upside down.
const RECEIVE_CODE: usize = 14;
const SEND_CODE: usize = 16;
const TURNED: u8 = 2;
/// Whether it stays quiet until it hears its tone or code.
const WAITS: usize = 20;
const NAME: Range<usize> = 24..30;
/// A tone lower than the usual ones, which the radio counts first.
const LOWEST: u16 = 625;

const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789- ";

pub(crate) struct Wide {
    /// Letters in a name. The older ones leave the first byte alone.
    letters: usize,
}

pub(crate) const AT778UV: Facts = Facts {
    maker: "AnyTone",
    model: "778UV",
    numbers: NUMBERS,
    letters: 5,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 490_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: 16,
    block: 16,
    layout: &Wide { letters: 5 },
    speech: Speech::Plain(&["AT778UV V100", "AT778UV V200"]),
    has_middle: true,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const RT95: Facts = Facts {
    maker: "Retevis",
    model: "RT95",
    speech: Speech::Plain(&["RT95 V100"]),
    ..AT778UV
};

pub(crate) const MICRON_UV: Facts = Facts {
    maker: "CRT",
    model: "Micron UV",
    speech: Speech::Plain(&["MICRON V100"]),
    ..AT778UV
};

pub(crate) const DBR2500: Facts = Facts {
    maker: "Midland",
    model: "DBR2500",
    speech: Speech::Plain(&["DBR2500 V100"]),
    ..AT778UV
};

pub(crate) const YCM04VUS: Facts = Facts {
    maker: "Yedro",
    model: "YC-M04VUS",
    speech: Speech::Plain(&["YCM04UV V100"]),
    ..AT778UV
};

/// The later ones, which can send when someone speaks.
pub(crate) const AT778UV_VOX: Facts = Facts {
    model: "778UV VOX",
    letters: 6,
    layout: &Wide { letters: 6 },
    speech: Speech::Plain(&["778UV-P V100"]),
    ..AT778UV
};

pub(crate) const RT95_VOX: Facts = Facts {
    maker: "Retevis",
    model: "RT95 VOX",
    speech: Speech::Plain(&["RT95-P V100"]),
    ..AT778UV_VOX
};

pub(crate) const MICRON_UV_V2: Facts = Facts {
    maker: "CRT",
    model: "Micron UV V2",
    speech: Speech::Plain(&["MICRONP V100"]),
    ..AT778UV_VOX
};

/// Two digits in each byte, the first ones first, in steps of 10 Hz.
pub(crate) fn frequency(bytes: &[u8]) -> Option<u32> {
    read_frequency(&[bytes[3], bytes[2], bytes[1], bytes[0]])
}

pub(crate) fn frequency_bytes(frequency: u32) -> [u8; 4] {
    let mut bytes = write_frequency(frequency);
    bytes.reverse();
    bytes
}

/// The number of a code as the radio keeps it: its three digits count in eights.
fn code_number(code: u16) -> u16 {
    code / 100 * 64 + code / 10 % 10 * 8 + code % 10
}

fn code(two: &[u8]) -> Tone {
    let number = u16::from(two[1] & 1) << 8 | u16::from(two[0]);
    let code = number / 64 * 100 + number / 8 % 8 * 10 + number % 8;
    Tone::Dcs(code, two[1] & TURNED != 0)
}

fn tone(count: u8) -> Tone {
    match count {
        0 => Tone::Ctcss(LOWEST),
        _ => Tone::at(1, count - 1),
    }
}

fn tone_count(tone: u16) -> u8 {
    let place = TONES.iter().position(|t| *t == tone);
    place.map_or(0, |p| p as u8 + 1)
}

impl Wide {
    fn row(number: usize) -> usize {
        (number - NUMBERS.start) * ROW
    }

    fn bit(start: usize, number: usize) -> (usize, u8) {
        let place = number - NUMBERS.start;
        (start + place / 8, 1 << (place % 8))
    }

    fn is(memory: &[u8], start: usize, number: usize) -> bool {
        let (at, bit) = Self::bit(start, number);
        memory[at] & bit != 0
    }

    fn set(memory: &mut [u8], start: usize, number: usize, value: bool) {
        let (at, bit) = Self::bit(start, number);
        memory[at] = memory[at] & !bit | if value { bit } else { 0 };
    }

    fn name(&self) -> Range<usize> {
        NAME.end - self.letters..NAME.end
    }
}

impl Layout for Wide {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = Self::row(number);
        vec![row..row + ROW]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![Self::bit(USED, number), Self::bit(SCANNED, number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if !Self::is(memory, USED, number) {
            return None;
        }
        let row = &memory[Self::row(number)..][..ROW];
        let receive = frequency(&row[RECEIVE])?;
        let distance = frequency(&row[DISTANCE]).unwrap_or(0);
        let send = match row[WAY] & 3 {
            ABOVE => receive.checked_add(distance),
            BELOW => receive.checked_sub(distance),
            WRITTEN => Some(distance),
            _ => Some(receive),
        };
        let counts = row[COUNTS];
        let send_tone = match counts {
            c if c & SENDS_CODE != 0 => code(&row[SEND_CODE..]),
            c if c & SENDS_TONE != 0 => tone(row[SEND_TONE]),
            _ => Tone::None,
        };
        let receive_tone = match counts {
            _ if row[WAITS] & 1 == 0 => Tone::None,
            c if c & HEARS_CODE != 0 => code(&row[RECEIVE_CODE..]),
            c if c & HEARS_TONE != 0 => tone(row[RECEIVE_TONE]),
            _ => Tone::None,
        };
        let letters = row[self.name()].iter().take_while(|b| **b != 0);
        let name: String = letters
            .filter(|b| (32..127).contains(*b))
            .map(|b| char::from(*b))
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send.filter(|_| row[WIDTH] & SILENCED == 0),
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[WAY] >> 2 & 3).min(2)],
            wide: row[WIDTH] & (3 << 2) != 0,
            scan: Self::is(memory, SCANNED, number),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let was_there = Self::is(memory, USED, number);
        Self::set(memory, USED, number, channel.is_some());
        let place = Self::row(number);
        let row = &mut memory[place..place + ROW];
        let Some(channel) = channel else {
            row.fill(0xff);
            Self::set(memory, SCANNED, number, false);
            return;
        };
        if !was_there {
            row.fill(0);
        }
        row[RECEIVE].copy_from_slice(&frequency_bytes(channel.receive));
        let send = channel.send.unwrap_or(channel.receive);
        let way = match send {
            s if s > channel.receive => ABOVE,
            s if s < channel.receive => BELOW,
            _ => 0,
        };
        row[DISTANCE].copy_from_slice(&frequency_bytes(send.abs_diff(channel.receive)));
        let power = POWERS.iter().position(|p| *p == channel.power);
        row[WAY] = row[WAY] & 0xf0 | (power.unwrap_or(2) as u8) << 2 | way;
        let width = if channel.wide { WIDE } else { 0 };
        let silenced = if channel.send.is_none() { SILENCED } else { 0 };
        row[WIDTH] = row[WIDTH] & !(3 << 2 | SILENCED) | width | silenced;
        let mut counts = 0;
        row[RECEIVE_TONE..SEND_CODE + 2].fill(0);
        for (tone, at_tone, at_code, is_tone, is_code) in [
            (
                channel.send_tone,
                SEND_TONE,
                SEND_CODE,
                SENDS_TONE,
                SENDS_CODE,
            ),
            (
                channel.receive_tone,
                RECEIVE_TONE,
                RECEIVE_CODE,
                HEARS_TONE,
                HEARS_CODE,
            ),
        ] {
            match tone {
                Tone::None => {}
                Tone::Ctcss(tone) => {
                    row[at_tone] = tone_count(tone);
                    counts |= is_tone;
                }
                Tone::Dcs(code, turned) => {
                    let [low, high] = code_number(code).to_le_bytes();
                    row[at_code] = low;
                    row[at_code + 1] = high & 1 | if turned { TURNED } else { 0 };
                    counts |= is_code;
                }
            }
        }
        row[COUNTS] = row[COUNTS] & 0xf0 | counts;
        row[WAITS] = row[WAITS] & !1 | u8::from(channel.receive_tone != Tone::None);
        row[NAME].fill(0);
        let name = &mut row[self.name()];
        name.fill(b' ');
        for (to, letter) in name.iter_mut().zip(channel.name.bytes()) {
            *to = letter;
        }
        Self::set(memory, SCANNED, number, channel.scan);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        !Self::is(memory, USED, number)
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::None => true,
            Tone::Ctcss(tone) => tone == LOWEST || TONES.contains(&tone),
            Tone::Dcs(code, _) => code < 778 && code % 10 < 8 && code / 10 % 10 < 8,
        }
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

const TRIES: usize = 3;
const PATIENCE: Duration = Duration::from_secs(1);
const REST: Duration = Duration::from_millis(300);
/// What it says about itself: a letter, seven of its name, where it may send, six of its version and its yes.
pub(crate) const IDENT: usize = 16;
/// Its maker reads this row before it writes.
const BEFORE: usize = 0x3b10;

pub(crate) struct Talk {
    /// What it may say that it is, with its version.
    names: &'static [&'static str],
    /// The words that wake it, in the order in which they are tried.
    opens: &'static [&'static [u8]],
    is_open: bool,
    /// Whether it was read or written since it was opened.
    does: Option<u8>,
}

impl Talk {
    pub(crate) fn new(names: &'static [&'static str]) -> Self {
        Self {
            names,
            opens: at5888::opens(names),
            is_open: false,
            does: None,
        }
    }

    /// The answer of so many bytes. Some cables have one wire, so that what was said comes back first. `None` if
    /// the radio stays silent.
    fn ask(port: &mut Port, words: &[u8], count: usize) -> Result<Option<Vec<u8>>, String> {
        port.send(words)?;
        let first = count.min(words.len());
        let Some(mut answer) = port.bytes(first, PATIENCE)? else {
            return Ok(None);
        };
        let comes_back = answer == words[..first];
        let more = match comes_back {
            true => words.len() + count - first,
            false => count - first,
        };
        if more > 0 {
            let Some(rest) = port.bytes(more, PATIENCE)? else {
                return Ok(None);
            };
            answer.extend(rest);
        }
        if comes_back {
            answer.drain(..words.len());
        }
        Ok(Some(answer))
    }

    fn open(&mut self, port: &mut Port) -> Result<bool, String> {
        let opened = [&OPENED[..], &[YES]].concat();
        for round in 0..2 {
            for attempt in 0..TRIES {
                if round + attempt > 0 {
                    port.rest(REST);
                }
                for word in self.opens {
                    port.clear()?;
                    if Self::ask(port, word, opened.len())?.as_ref() == Some(&opened) {
                        return Ok(true);
                    }
                }
            }
            // It may still be open from the last time.
            port.clear()?;
            Self::ask(port, END, 1)?;
        }
        Ok(false)
    }

    fn close(&mut self, port: &mut Port) -> Result<(), String> {
        self.does = None;
        if std::mem::take(&mut self.is_open) {
            Self::ask(port, END, 1)?;
        }
        Ok(())
    }

    fn read(port: &mut Port, address: usize, count: usize) -> Result<Option<Vec<u8>>, String> {
        let [high, low] = (address as u16).to_be_bytes();
        let ask = [READS, high, low, count as u8];
        for attempt in 0..TRIES {
            if attempt > 0 {
                port.rest(REST);
                port.clear()?;
            }
            let Some(answer) = Self::ask(port, &ask, 4 + count + 2)? else {
                continue;
            };
            let (body, check) = answer.split_at(4 + count);
            if body[1..4] == ask[1..] && sum(&body[1..]) == check[0] && check[1] == YES {
                return Ok(Some(body[4..].to_vec()));
            }
        }
        Ok(None)
    }
}

/// What the radio says that it is, and its version.
fn said(ident: &[u8]) -> String {
    let text = |bytes: &[u8]| {
        let letters = bytes.iter().filter(|b| (33..127).contains(*b));
        letters.map(|b| char::from(*b)).collect::<String>()
    };
    format!("{} {}", text(&ident[1..8]), text(&ident[9..15]))
}

/// Whether it is one of these. Where no version is named, any will do.
fn is_one(names: &[&str], said: &str, whole: &str) -> bool {
    names
        .iter()
        .any(|n| *n == said || (!n.contains(' ') && whole.contains(n)))
}

fn is_loose(names: &[&str]) -> bool {
    names.iter().all(|n| !n.contains(' '))
}

/// All letters that it said.
fn whole(ident: &[u8]) -> String {
    let letters = ident.iter().filter(|b| (33..127).contains(*b));
    letters.map(|b| char::from(*b)).collect()
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.close(port)?;
        if !self.open(port)? {
            return Err(SILENT.into());
        }
        let ident = match Self::ask(port, &[WHO], IDENT)? {
            Some(ident) if ident[0] == b'I' && ident[IDENT - 1] == YES => ident,
            // It is not known how those begin and end of which only the name is.
            Some(ident) if is_loose(self.names) => ident,
            _ => return Err(SILENT.into()),
        };
        let said = said(&ident);
        let whole = whole(&ident);
        if !is_one(self.names, &said, &whole) {
            Self::ask(port, END, 1)?;
            // The later ones look the same from outside.
            let other = Family::ALL
                .iter()
                .map(|f| f.facts())
                .find(|f| matches!(f.speech, Speech::Plain(names) if is_one(names, &said, &whole)));
            let kind = match other {
                Some(facts) => format!("the kind \"{} {}\"", facts.maker, facts.model),
                None => "its kind".into(),
            };
            return Err(format!(
                "This radio says that it is \"{said}\". Choose {kind} and read it again. Nothing was written"
            ));
        }
        self.is_open = true;
        Ok(ident[..IDENT - 1].to_vec())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        if self.does != Some(READS) || !self.is_open {
            self.greet(port)?;
            self.does = Some(READS);
        }
        Self::read(port, address, count)?
            .ok_or_else(|| format!("The radio went silent at {address:04X}"))
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        if self.does != Some(WRITES) || !self.is_open {
            self.greet(port)?;
            self.does = Some(WRITES);
            Self::read(port, BEFORE, 16)?;
        }
        let [high, low] = (address as u16).to_be_bytes();
        let body = [&[high, low, row.len() as u8], row].concat();
        let words = [&[WRITES], &body[..], &[sum(&body), YES]].concat();
        match Self::ask(port, &words, 1)?.as_deref() {
            Some([YES]) => Ok(()),
            _ => Err(format!(
                "The radio did not take what was written at {address:04X}"
            )),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        self.close(port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_both_kinds() {
        let mut memory = vec![0xff; SIZE];
        memory[USED..USED + 0x40].fill(0);
        let mut channel = Channel {
            name: "RELAY".into(),
            receive: 439_325_000,
            send: Some(431_725_000),
            send_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: true,
            scan: true,
            ..Default::default()
        };
        let (old, new) = (Wide { letters: 5 }, Wide { letters: 6 });
        old.write(&mut memory, 3, Some(&channel));
        let row = &memory[Wide::row(3)..][..ROW];
        assert_eq!(row[..8], [0x43, 0x93, 0x25, 0, 0, 0x76, 0, 0]);
        assert_eq!(row[8..14], [0, 1 << 2 | BELOW, WIDE, SENDS_TONE, 0, 9]);
        assert_eq!(&row[NAME], b"\0RELAY");
        assert_eq!((memory[USED], memory[SCANNED]), (4, 4));
        assert_eq!(old.channel(&memory, 3).as_ref(), Some(&channel));
        // A code is the number that its digits make in eights.
        channel.name = "QUIET6".into();
        channel.send = None;
        channel.send_tone = Tone::Dcs(754, true);
        channel.receive_tone = Tone::Dcs(23, false);
        channel.scan = false;
        new.write(&mut memory, 3, Some(&channel));
        let row = &memory[Wide::row(3)..][..ROW];
        assert_eq!(row[RECEIVE_CODE..SEND_CODE + 2], [19, 0, 0xec, 1 | TURNED]);
        assert_eq!((row[COUNTS], row[WAITS]), (HEARS_CODE | SENDS_CODE, 1));
        assert_eq!(row[WIDTH], WIDE | SILENCED);
        assert_eq!(&row[NAME], b"QUIET6");
        assert_eq!(memory[SCANNED], 0);
        assert_eq!(new.channel(&memory, 3).as_ref(), Some(&channel));
        // Somewhere else it sends, written as it is.
        let place = Wide::row(3);
        memory[place + WAY] |= WRITTEN;
        memory[place + WIDTH] &= !SILENCED;
        memory[place..][DISTANCE].copy_from_slice(&[0x14, 0x52, 0, 0]);
        assert_eq!(
            new.channel(&memory, 3).and_then(|c| c.send),
            Some(145_200_000)
        );
        new.write(&mut memory, 3, None);
        assert!(new.is_free(&memory, 3));
        assert_eq!(memory[place..place + ROW], [0xff; ROW]);
    }
}
