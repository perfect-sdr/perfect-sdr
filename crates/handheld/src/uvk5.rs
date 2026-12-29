// SPDX-License-Identifier: MPL-2.0

//! The memory of a UV-K5 or UV-K6, and how it talks over its cable: 38400 baud.
//!
//! Each message has a head and a tail, a length and a check sum, and is mixed with a fixed row of bytes. It has a number
//! for what it means. The first one carries a number that all others have to repeat, and the radio answers with the version
//! of its program. The radio knows its channels only from the time it was switched on, so it has to start anew at the end.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::image::ROW;
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::settings::{LEVELS, SAVER, SWITCH, VOICE, setting};

const VOX: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
const SHOWN: &[&str] = &["Frequency", "Number", "Name"];
const WATCH: &[&str] = &["Off", "Upper line", "Lower line"];

const FLAGS: usize = 0x0d60;
const NAMES: usize = 0x0f50;
const NAME: usize = 10;

pub(crate) const FACTS: Facts = Facts {
    maker: "Quansheng",
    model: "UV-K5",
    numbers: 1..201,
    letters: NAME,
    bands: &[(50_000_000, 76_000_000), (108_000_000, 600_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: true,
    size: 0x2000,
    read: &[0..0x2000],
    // The password, the key and the lock of the bands, and the adjustment.
    own: &[0x0e90..0x0ea0, 0x0f30..0x0f50, 0x1d00..0x2000],
    settings: &[
        setting("Radio squelch", 0x0e71, LEVELS),
        setting("Battery saver", 0x0e7b, SAVER),
        setting("Sends when you speak", 0x0e75, SWITCH),
        setting("Voice level for sending", 0x0e76, VOX),
        setting("Dual watch", 0x0e7c, WATCH),
        setting("Voice of the radio", 0x0ea0, VOICE),
        setting("Channels are shown with", 0x0e79, SHOWN),
        setting("Keys are locked", 0x0e74, SWITCH),
    ],
    baud: 38400,
    piece: 0x80,
    block: ROW,
    layout: &Memory {
        kind: Kind::Usual,
        flags: FLAGS,
        names: NAMES,
        letters: NAME,
    },
    // Those of the maker, and two others that people put in.
    speech: Speech::UvK5(&["2.", "3.", "4.", "OEFW-", "EGZUMER"]),
    has_middle: true,
    has_small_letters: true,
    also: &["RA79", "TK-6", "UV-K5 egzumer"],
    name: Named::Nowhere,
    is_fixed: false,
};

/// The one after it, with the program of the maker.
pub(crate) const UVK1: Facts = Facts {
    model: "UV-K1",
    // Its settings are not known.
    own: &[0x0e40..0x0f50, 0x1bd0..0x2000],
    settings: &[],
    speech: Speech::UvK5(&["7.03."]),
    also: &[],
    ..FACTS
};

/// The free program of Armel, F4HWN, which went on from the one of egzumer.
pub(crate) const F4HWN: Facts = Facts {
    model: "UV-K5 F4HWN 4",
    bands: &[(18_000_000, 1_300_000_000)],
    own: &[0x0e40..0x0f50, 0x1bd0..0x2000],
    settings: &[],
    layout: &Memory {
        kind: Kind::EightPowers,
        flags: FLAGS,
        names: NAMES,
        letters: NAME,
    },
    speech: Speech::UvK5(&["F4HWN v4."]),
    also: &[],
    ..FACTS
};

/// Later it got 1024 channels, in the UV-K1 and the third UV-K5.
pub(crate) const F4HWN_WIDE: Facts = Facts {
    model: "UV-K1 F4HWN",
    numbers: 1..1025,
    size: 0xb190,
    read: &[0..0xb190],
    // Its settings, and the adjustment.
    own: &[0x8800..0xb190],
    block: 0x80,
    layout: &Memory {
        kind: Kind::Wide,
        flags: 0x8000,
        names: 0x4000,
        letters: NAME,
    },
    speech: Speech::UvK5(&["F4HWN v6.3.", "F4HWN v7.0."]),
    ..F4HWN
};

/// Dondji by BG8ADW is made from that.
pub(crate) const DONDJI: Facts = Facts {
    model: "UV-K5 Dondji",
    letters: 15,
    layout: &Memory {
        kind: Kind::Wide,
        flags: 0x8000,
        names: 0x4000,
        letters: 15,
    },
    speech: Speech::UvK5(&["BD1AHN", "Dondji"]),
    ..F4HWN_WIDE
};

/// Whether the memory of this program is known to be like one of these.
pub(crate) fn is_known(version: &str, known: &[&str]) -> bool {
    let version = version.trim_start_matches("k5_");
    known.iter().any(|v| version.starts_with(v))
}

/// Airplanes speak in AM here.
pub(crate) fn is_air(frequency: u32) -> bool {
    (108_000_000..136_000_000).contains(&frequency)
}

/// The beginnings of the bands of the radio, in Hz.
const BANDS: [u32; 7] = [
    50_000_000,
    108_000_000,
    136_000_000,
    174_000_000,
    350_000_000,
    400_000_000,
    470_000_000,
];

const CODES: usize = 8;
const KINDS: usize = 10;
const SHIFT: usize = 11;
const POWER: usize = 12;
const KEYS: usize = 13;
const STEP: usize = 14;
const SCRAMBLER: usize = 15;
const BELOW: u8 = 2;
const NARROW: u8 = 1 << 1;
const LISTS: u8 = 0xc0;
const FIRST_LIST: u8 = 0x80;

/// How a program writes its channels.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Usual,
    /// With eight powers and three lists for scanning.
    EightPowers,
    /// The same, but with a whole byte for the list.
    Wide,
}

impl Kind {
    fn power(self, byte: u8) -> Power {
        match (self, byte >> 2) {
            (Self::Usual, power) => match power & 3 {
                0 => Power::Low,
                1 => Power::Middle,
                _ => Power::High,
            },
            // The first one is what the person has set, the next five are low.
            (_, power) => match power & 7 {
                0..=5 => Power::Low,
                6 => Power::Middle,
                _ => Power::High,
            },
        }
    }

    /// The bits of it, and what they are for this power.
    fn power_bits(self, power: Power) -> (u8, u8) {
        let place = match (self, power) {
            (Self::Usual, Power::Low) => 0,
            (Self::Usual, Power::Middle) => 1,
            (Self::Usual, Power::High) => 2,
            // As much as the low power of the maker's program.
            (_, Power::Low) => 5,
            (_, Power::Middle) => 6,
            (_, Power::High) => 7,
        };
        match self {
            Self::Usual => (0b1100, place << 2),
            _ => (0b1_1100, place << 2),
        }
    }

    /// The bits for scanning in the last byte of the flags, and what they are for the first list.
    fn lists(self) -> (u8, u8) {
        match self {
            Self::Usual => (LISTS, FIRST_LIST),
            Self::EightPowers => (0xe0, 0x20),
            Self::Wide => (0xff, 1),
        }
    }

    /// Bytes of flags.
    fn width(self) -> usize {
        if self == Self::Wide { 2 } else { 1 }
    }
}

pub(crate) struct Memory {
    kind: Kind,
    flags: usize,
    names: usize,
    letters: usize,
}

impl Memory {
    fn flags(&self, number: usize) -> Range<usize> {
        let start = self.flags + (number - 1) * self.kind.width();
        start..start + self.kind.width()
    }

    fn name(&self, number: usize) -> Range<usize> {
        let start = self.names + (number - 1) * ROW;
        start..start + ROW
    }
}

impl Layout for Memory {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let place = number - 1;
        vec![
            place * ROW..(place + 1) * ROW,
            self.flags(number),
            self.name(number),
        ]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let place = number - 1;
        let flags = &memory[self.flags(number)];
        let (lists, _) = self.kind.lists();
        let row = &memory[place * ROW..][..ROW];
        let word = |at: usize| u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
        let receive = word(0).checked_mul(10)?;
        // Some programs also listen where the maker's does not.
        if flags[0] == 0xff || !(1_000_000..=1_300_000_000).contains(&receive) {
            return None;
        }
        let offset = word(4).saturating_mul(10);
        let name = memory[self.name(number)][..self.letters].iter();
        let name: String = name
            .take_while(|b| (32..127).contains(*b))
            .map(|b| char::from(*b))
            .collect();
        // Nothing is set yet if all bits are.
        let kind = if row[POWER] == 0xff { 8 } else { row[POWER] };
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[SHIFT] & 15 {
                1 => receive.checked_add(offset),
                BELOW => receive.checked_sub(offset).filter(|s| *s > 0),
                _ => Some(receive),
            },
            receive_tone: Tone::at(row[KINDS] & 15, row[CODES]),
            send_tone: Tone::at(row[KINDS] >> 4, row[CODES + 1]),
            power: self.kind.power(kind),
            wide: kind & NARROW == 0,
            scan: flags[flags.len() - 1] & lists != 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let place = number - 1;
        let Some(channel) = channel else {
            for place in self.places(number) {
                memory[place].fill(0xff);
            }
            return;
        };
        let row = &mut memory[place * ROW..][..ROW];
        if old.is_none() {
            row.fill(0);
            // 5 kHz.
            row[STEP] = 1;
        }
        // Not all of them are understood by every program.
        if row[POWER] == 0xff {
            row[POWER] = 8;
        }
        if row[KEYS] == 0xff {
            row[KEYS] = 0;
        }
        if row[SCRAMBLER] == 0xff {
            row[SCRAMBLER] = 0;
        }
        let is_moved = old.as_ref().is_none_or(|o| o.receive != channel.receive);
        // One that only listens gets the whole frequency as its offset. That leads to 0, where the radio does not send.
        let (direction, offset) = match channel.send {
            None => (BELOW, channel.receive),
            Some(send) if send > channel.receive => (1, send - channel.receive),
            Some(send) if send < channel.receive => (BELOW, channel.receive - send),
            Some(_) => (0, 0),
        };
        row[..4].copy_from_slice(&(channel.receive / 10).to_le_bytes());
        if old.as_ref().is_none_or(|o| o.send != channel.send) || is_moved {
            row[4..8].copy_from_slice(&(offset / 10).to_le_bytes());
            row[SHIFT] = row[SHIFT] & 0xf0 | direction;
        }
        if is_moved {
            row[SHIFT] = row[SHIFT] & 15 | u8::from(is_air(channel.receive)) << 4;
        }
        let (receive_kind, receive_place) = channel.receive_tone.place().unwrap_or_default();
        let (send_kind, send_place) = channel.send_tone.place().unwrap_or_default();
        row[CODES] = receive_place;
        row[CODES + 1] = send_place;
        row[KINDS] = send_kind << 4 | receive_kind;
        row[POWER] = row[POWER] & !NARROW | if channel.wide { 0 } else { NARROW };
        // There may be more powers than are told apart here.
        if old.as_ref().is_none_or(|o| o.power != channel.power) {
            let (bits, power) = self.kind.power_bits(channel.power);
            row[POWER] = row[POWER] & !bits | power;
        }

        let flags = &mut memory[self.flags(number)];
        if old.is_none() {
            flags.fill(0);
        }
        let band = BANDS.iter().rposition(|b| *b <= channel.receive);
        // Older programs only use three of these bits as well.
        let bits = if self.kind == Kind::Usual { 0xf0 } else { 0xf8 };
        flags[0] = flags[0] & bits | band.unwrap_or(0) as u8;
        let (lists, first) = self.kind.lists();
        let last = &mut flags[self.kind.width() - 1];
        if (*last & lists != 0) != channel.scan {
            *last = *last & !lists | if channel.scan { first } else { 0 };
        }
        if old.is_none_or(|o| o.name != channel.name) {
            let place = &mut memory[self.name(number)];
            place.fill(0);
            for (to, letter) in place[..self.letters].iter_mut().zip(channel.name.bytes()) {
                *to = letter;
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[self.flags(number).start] == 0xff
    }
}

// The cable

pub(crate) const HEAD: [u8; 2] = [0xab, 0xcd];
pub(crate) const TAIL: [u8; 2] = [0xdc, 0xba];
/// What every message is mixed with.
const MIX: [u8; 16] = [
    0x16, 0x6c, 0x14, 0xe6, 0x2e, 0x91, 0x0d, 0x40, 0x21, 0x35, 0xd5, 0x40, 0x13, 0x03, 0xe9, 0x80,
];
/// Any number, all messages must have the same.
const TIME: u32 = 0x0114_0729;
pub(crate) const HELLO: u16 = 0x0514;
pub(crate) const READ: u16 = 0x051b;
pub(crate) const WRITE: u16 = 0x051d;
pub(crate) const RESTART: u16 = 0x05dd;
const LONGEST: usize = 0x100;

const TRIES: usize = 4;
const PATIENCE: Duration = Duration::from_millis(1500);
/// Later ones keep their memory in a chip that has to be emptied first.
const LONG_PATIENCE: Duration = Duration::from_secs(6);

pub(crate) fn mix(bytes: &mut [u8]) {
    for (byte, with) in bytes.iter_mut().zip(MIX.iter().cycle()) {
        *byte ^= with;
    }
}

fn check_sum(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |sum, byte| {
        (0..8).fold(sum ^ u16::from(*byte) << 8, |sum, _| {
            sum << 1 ^ if sum & 0x8000 != 0 { 0x1021 } else { 0 }
        })
    })
}

/// A message as it goes over the cable.
pub(crate) fn wrap(number: u16, data: &[u8]) -> Vec<u8> {
    wrap_as(number, data.len() as u16, data)
}

/// The same for a radio that does not count all of what follows.
pub(crate) fn wrap_as(number: u16, count: u16, data: &[u8]) -> Vec<u8> {
    let count = count.to_le_bytes();
    let mut inner = [&number.to_le_bytes()[..], &count, data].concat();
    let size = (inner.len() as u16).to_le_bytes();
    inner.extend(check_sum(&inner).to_le_bytes());
    mix(&mut inner);
    [&HEAD[..], &size, &inner, &TAIL].concat()
}

/// The number and the data of a message without its head and length. `None` if they do not belong together. The check sum
/// is in the last two bytes, but radios do not calculate one.
pub(crate) fn unwrap(mut inner: Vec<u8>) -> Option<(u16, Vec<u8>)> {
    mix(&mut inner);
    let word = |at: usize| Some(u16::from_le_bytes([*inner.get(at)?, *inner.get(at + 1)?]));
    let data = inner.get(4..4 + usize::from(word(2)?))?;
    Some((word(0)?, data.into()))
}

pub(crate) struct Talk(pub Family);

impl Talk {
    /// Asks and waits for the answer with this number. Radios also send messages that nobody asked for.
    fn ask(
        port: &mut Port,
        number: u16,
        data: &[u8],
        answer: u16,
    ) -> Result<Option<Vec<u8>>, String> {
        port.send(&wrap(number, data))?;
        let mut patience = if number == WRITE {
            LONG_PATIENCE
        } else {
            PATIENCE
        };
        // So many bytes that are no answer are more than chatter.
        let mut before = 0;
        for _ in 0..0x400 {
            let Some(byte) = port.byte(patience)? else {
                return Ok(None);
            };
            patience = PATIENCE;
            if [before, byte] != HEAD {
                before = byte;
                continue;
            }
            before = 0;
            let Some(size) = port.bytes(2, PATIENCE)? else {
                return Ok(None);
            };
            let size = usize::from(u16::from_le_bytes([size[0], size[1]]));
            if size > LONGEST {
                continue;
            }
            // Check sum and tail.
            let Some(mut inner) = port.bytes(size + 4, PATIENCE)? else {
                return Ok(None);
            };
            if inner.split_off(size + 2) != TAIL {
                continue;
            }
            match unwrap(inner) {
                Some((number, data)) if number == answer => return Ok(Some(data)),
                _ => continue,
            }
        }
        Ok(None)
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        for _ in 0..TRIES {
            port.clear()?;
            let answer = Self::ask(port, HELLO, &TIME.to_le_bytes(), HELLO + 1)?;
            let Some(answer) = answer.filter(|a| a.len() > 16) else {
                continue;
            };
            if answer[16] != 0 {
                return Err(
                    "This radio is locked with a key of its own, so its memory cannot be read"
                        .into(),
                );
            }
            let version = answer[..16].iter().take_while(|b| (32..127).contains(*b));
            let version: Vec<u8> = version.copied().collect();
            let text = String::from_utf8_lossy(&version);
            let knows = |family: &Family| match family.facts().speech {
                Speech::UvK5(known) => is_known(&text, known),
                _ => false,
            };
            let right = Family::ALL.iter().find(|f| knows(f));
            return match right {
                Some(right) if *right != self.0 => Err(format!(
                    "The program {text} in this radio belongs to a {}. Choose what it is in its details",
                    right.model()
                )),
                _ => Ok(version),
            };
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let [low, high] = (address as u16).to_le_bytes();
        let head = [low, high, count as u8, 0];
        let data = [&head[..], &TIME.to_le_bytes()].concat();
        let answer = Self::ask(port, READ, &data, READ + 1)?
            .ok_or_else(|| format!("The radio went silent at {address:04X}"))?;
        if answer.len() != 4 + count || answer[..3] != head[..3] {
            return Err(format!(
                "The radio answered something else at {address:04X}"
            ));
        }
        Ok(answer[4..].into())
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let [low, high] = (address as u16).to_le_bytes();
        let head = [low, high, row.len() as u8, 1];
        let data = [&head[..], &TIME.to_le_bytes(), row].concat();
        let answer = Self::ask(port, WRITE, &data, WRITE + 1)?
            .ok_or_else(|| format!("The radio went silent at {address:04X}"))?;
        match answer.starts_with(&[low, high]) {
            true => Ok(()),
            false => Err(format!(
                "The radio refused what was written at {address:04X}"
            )),
        }
    }

    fn end(&mut self, port: &mut Port, is_changed: bool) -> Result<(), String> {
        match is_changed {
            true => port.send(&wrap(RESTART, &[])),
            false => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages() {
        // The usual test of this check sum.
        assert_eq!(check_sum(b"123456789"), 0x31c3);
        let message = wrap(HELLO, &[1, 2, 3, 4]);
        assert_eq!(message[..4], [0xab, 0xcd, 8, 0]);
        // 14 05 04 00 mixed.
        assert_eq!(message[4..8], [0x02, 0x69, 0x10, 0xe6]);
        assert_eq!(message.len(), 4 + 8 + 2 + 2);
        let inner = message[4..message.len() - 2].to_vec();
        assert_eq!(unwrap(inner), Some((HELLO, vec![1, 2, 3, 4])));
        assert_eq!(unwrap(vec![1, 2, 3]), None);
    }

    #[test]
    fn a_channel_as_the_program_of_the_radio_has_it() {
        let mut memory = vec![0xff; FACTS.size];
        let mut channel = Channel {
            name: "Tower".into(),
            receive: 118_275_000,
            send: None,
            scan: true,
            wide: true,
            ..Default::default()
        };
        FACTS.layout.write(&mut memory, 3, Some(&channel));
        // 11827500 is 0x00b4792c.
        let row = [
            0x2c, 0x79, 0xb4, 0, 0x2c, 0x79, 0xb4, 0, 0, 0, 0, 0x12, 8, 0, 1, 0,
        ];
        assert_eq!(memory[0x20..0x30], row, "AM, and nowhere to send");
        assert_eq!(memory[FLAGS + 2], 0x81);
        assert_eq!(&memory[NAMES + 0x20..][..6], b"Tower\0");
        assert_eq!(FACTS.layout.channel(&memory, 3), Some(channel.clone()));

        channel.receive = 438_800_000;
        channel.send = Some(431_200_000);
        channel.send_tone = Tone::Ctcss(1230);
        channel.power = Power::Low;
        FACTS.layout.write(&mut memory, 3, Some(&channel));
        assert_eq!(memory[0x20 + KINDS..][..3], [0x10, 0x02, 0]);
        assert_eq!(memory[0x20 + CODES + 1], 18);
        assert_eq!(memory[FLAGS + 2], 0x85);
        // Bits that mean something else stay.
        memory[0x20 + POWER] |= 0x10;
        memory[FLAGS + 2] |= 0x50;
        channel.name = "RPT".into();
        FACTS.layout.write(&mut memory, 3, Some(&channel));
        assert_eq!((memory[0x20 + POWER], memory[FLAGS + 2]), (0x10, 0xd5));
    }

    #[test]
    fn programs() {
        let Speech::UvK5(usual) = &FACTS.speech else {
            panic!("it talks like itself");
        };
        for known in [
            "k5_2.01.26",
            "2.01.31",
            "3.00.15",
            "4.00.01",
            "EGZUMER v0.22",
        ] {
            assert!(is_known(known, usual), "{known}");
        }
        for unknown in ["", "F4HWN v4.0", "7.03.01", "hello"] {
            assert!(!is_known(unknown, usual), "{unknown}");
        }
    }
}
