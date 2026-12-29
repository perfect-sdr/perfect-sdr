// SPDX-License-Identifier: MPL-2.0

//! Alinco radios that are asked in lines of text.
//!
//! The program says the name of the radio, and the radio says OK. Then 16 bytes at a time are asked for or sent,
//! written as letters and digits. Nothing answers a line that was written, so what the radio has is read again.
//! A channel has 32 bytes, and a bit elsewhere says whether it is there. Two later ones differ: the DJ-175 has that
//! bit in the channel and answers without the address, the Jetstream JT220M has a channel where a frequency is.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::vx::{khz, khz_bytes};

pub(crate) const PIECE: usize = 16;
/// The newer DJ-G7 takes four times as much in a line.
pub(crate) const LONG: usize = 64;
const PATIENCE: Duration = Duration::from_millis(1500);
/// What comes back of a line that was said, on a cable with one wire, is over after this.
const ECHO: Duration = Duration::from_millis(100);
const TRIES: usize = 3;
const END: &[u8] = b"AL~E\r\n";
const OK: &[u8] = b"OK\r\n";

const SIZE: usize = 0x1000;
const THERE: usize = 0x0120;
const PASSED: usize = 0x0130;
const ROWS: usize = 0x0200;
const ROW: usize = 32;
const NARROW: u8 = 0x20;
const HIGH: u8 = 0x08;
/// On the DJ-175: the channel is there.
const MARKED: u8 = 0x80;
/// On the DJ-175: low, middle or high power.
const POWER: usize = 25;
const WAY: usize = 1;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
/// Which tone or code counts: one that is sent, one that is also needed, or a code.
const KIND: usize = 2;
const SENT: u8 = 1;
const NEEDED: u8 = 3;
const CODED: u8 = 12;
/// How far the knob goes: 5 kHz, or 12.5 kHz.
const KNOB: usize = 3;
const TWELVE: u8 = 2;
const RECEIVE: usize = 4;
const FAR: usize = 9;
const TONE: usize = 12;
const CODE: usize = 14;
const NAME: Range<usize> = 16..23;
/// Its letters begin with the digits here, and the space comes last.
const FIRST_LETTER: u8 = 0x30;
const LETTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ ";
/// The tones that it does not have.
const NO_TONES: [u16; 11] = [
    1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995, 2065, 2291, 2541,
];
const SAME: &str = "The radio has one tone or one code for a channel, the same in both directions";

/// The word that opens it, and what it has at one place in its memory, which tells sisters apart.
pub(crate) struct Asked {
    pub word: &'static [u8],
    pub mark: (usize, &'static [u8]),
    /// It answers with the bytes alone, without the address in front.
    pub is_bare: bool,
    /// Longer lines and addresses, and it says OK to what was written.
    pub is_long: bool,
}

impl Asked {
    /// Whether this memory is of this radio.
    pub(crate) fn is_of(&self, memory: &[u8]) -> bool {
        memory.get(self.mark.0..self.mark.0 + self.mark.1.len()) == Some(self.mark.1)
    }

    /// How many bytes go in a line.
    pub(crate) fn piece(&self) -> usize {
        if self.is_long { LONG } else { PIECE }
    }

    fn place(&self, address: usize) -> String {
        match self.is_long {
            true => format!("{address:05X}"),
            false => format!("{address:04X}"),
        }
    }

    fn end(&self) -> &'static str {
        if self.is_long { "\r" } else { "\r\n" }
    }

    /// The line that asks for the bytes at an address.
    pub(crate) fn asks(&self, address: usize) -> Vec<u8> {
        format!("AL~F{}R{}", self.place(address), self.end()).into_bytes()
    }

    /// The line that writes bytes at an address.
    pub(crate) fn writes(&self, address: usize, piece: &[u8]) -> Vec<u8> {
        let (place, end) = (self.place(address), self.end());
        format!("AL~F{place}W{}{end}", digits_of(piece)).into_bytes()
    }

    /// What the radio says when it is asked for the bytes at an address.
    pub(crate) fn answers(&self, address: usize, piece: &[u8]) -> Vec<u8> {
        let digits = digits_of(piece);
        match (self.is_bare, self.is_long) {
            (true, false) => format!("{digits}\r\n"),
            (true, true) => format!("\r\n{digits}\r\n"),
            (false, _) => format!("\r\n{}:{digits}\r\n", self.place(address)),
        }
        .into_bytes()
    }
}

const fn asked(word: &'static [u8], mark: &'static [u8]) -> Speech {
    Speech::Asked(Asked {
        word,
        mark: (0x64, mark),
        is_bare: false,
        is_long: false,
    })
}

/// How a channel says that it is there.
#[derive(Clone, Copy, PartialEq)]
enum There {
    /// A bit in a list before the channels.
    Listed,
    /// A bit in the channel itself.
    Marked,
    /// It is there when it has a frequency.
    Tuned,
}

pub(crate) const DR135: Facts = Facts {
    maker: "Alinco",
    model: "DR-135T",
    numbers: 0..100,
    letters: 7,
    bands: &[(118_000_000, 174_000_000)],
    is_coarse: false,
    has_power: false,
    can_only_listen: false,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    // What the radio is, and how it is set.
    own: &[0..0x0100],
    settings: &[],
    baud: 9600,
    piece: PIECE,
    block: PIECE,
    layout: &Rows {
        has_power: false,
        there: There::Listed,
    },
    speech: asked(b"DR135", &[0x01, 0x44]),
    has_middle: false,
    has_small_letters: false,
    also: &["DR135T", "DR-135", "DR-135E"],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const DR235: Facts = Facts {
    model: "DR-235T",
    bands: &[(216_000_000, 280_000_000)],
    speech: asked(b"DR235", &[0x02, 0x22]),
    also: &["DR235T", "DR-235"],
    ..DR135
};

pub(crate) const DR435: Facts = Facts {
    model: "DR-435T",
    bands: &[(350_000_000, 511_000_000)],
    speech: asked(b"DR435", &[0x04, 0x00]),
    also: &["DR435T", "DR-435", "DR-435E"],
    ..DR135
};

/// It opens with the word of a sister.
pub(crate) const DR03: Facts = Facts {
    model: "DR-03T",
    bands: &[(28_000_000, 29_695_000)],
    speech: asked(b"DR135", &[0x00, 0x28]),
    also: &["DR03T", "DR-03"],
    ..DR135
};

pub(crate) const DR06: Facts = Facts {
    model: "DR-06T",
    bands: &[(50_000_000, 53_995_000)],
    speech: asked(b"DR435", &[0x00, 0x50]),
    also: &["DR06T", "DR-06"],
    ..DR135
};

pub(crate) const DJ596: Facts = Facts {
    model: "DJ-596",
    bands: &[(136_000_000, 174_000_000), (400_000_000, 511_000_000)],
    has_power: true,
    layout: &Rows {
        has_power: true,
        there: There::Listed,
    },
    speech: asked(b"DJ596", &[0x45, 0x01]),
    also: &["DJ596", "DJ-596T", "DJ-596E"],
    ..DR135
};

/// Its memory is longer, and no place in it is known to tell what it is.
pub(crate) const DJ175: Facts = Facts {
    model: "DJ-175",
    bands: &[(136_000_000, 174_000_000), (400_000_000, 511_000_000)],
    has_power: true,
    has_middle: true,
    size: 0x1af0,
    read: &[0..0x1af0],
    layout: &Rows {
        has_power: true,
        there: There::Marked,
    },
    speech: Speech::Asked(Asked {
        word: b"DJ175",
        mark: (0, b""),
        is_bare: true,
        is_long: false,
    }),
    also: &["DJ175", "DJ-175T", "DJ-175E"],
    ..DR135
};

/// A radio for cars that Alinco built for Jetstream. A date stands in its memory.
pub(crate) const JT220M: Facts = Facts {
    maker: "Jetstream",
    model: "JT220M",
    bands: &[(216_000_000, 280_000_000)],
    size: 0x2000,
    read: &[0..0x2000],
    layout: &Rows {
        has_power: false,
        there: There::Tuned,
    },
    speech: Speech::Asked(Asked {
        word: b"DR136",
        mark: (0x60, b"2009"),
        is_bare: false,
        is_long: false,
    }),
    also: &["JT-220M"],
    ..DR135
};

struct Rows {
    has_power: bool,
    there: There,
}

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + number * ROW;
        start..start + ROW
    }

    fn bit(from: usize, number: usize) -> (usize, u8) {
        (from + number / 8, 0x80 >> (number % 8))
    }

    fn tone(place: u8) -> Tone {
        let tone = tones().nth(usize::from(place));
        tone.map_or(Tone::None, Tone::Ctcss)
    }

    /// The Jetstream has one code more than the others, in front of them.
    fn code(&self, place: u8) -> Tone {
        match self.there {
            There::Tuned if place == 0 => Tone::Dcs(17, false),
            There::Tuned => Tone::at(2, place - 1),
            _ => Tone::at(2, place),
        }
    }

    fn squelch(channel: &Channel) -> Option<u8> {
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) => Some(0),
            (Tone::Ctcss(_), Tone::None) => Some(SENT),
            (send @ Tone::Ctcss(_), receive) if send == receive => Some(NEEDED),
            (send @ Tone::Dcs(_, false), receive) if send == receive => Some(CODED),
            _ => None,
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let lists: &[usize] = match self.there {
            There::Listed => &[THERE, PASSED],
            _ => &[PASSED],
        };
        lists.iter().map(|from| Self::bit(*from, number)).collect()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let digits = |at: usize| Some(khz(&row[at..])? * 100 + digit(row[at + 3])?);
        let receive = digits(RECEIVE)?.checked_mul(100).filter(|f| *f > 0)?;
        let far = khz(&row[FAR..])? * 100;
        let (send_tone, receive_tone) = match row[KIND] & 0x0f {
            SENT => (Self::tone(row[TONE]), Tone::None),
            NEEDED => (Self::tone(row[TONE + 1]), Self::tone(row[TONE + 1])),
            CODED => (self.code(row[CODE]), self.code(row[CODE])),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter().take_while(|l| ![0, 0xff].contains(*l));
        let letters =
            letters.filter_map(|l| LETTERS.get(usize::from(l.wrapping_sub(FIRST_LETTER))));
        let name: String = letters.map(|l| char::from(*l)).collect();
        let (at, bit) = Self::bit(PASSED, number);
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match row[WAY] & 3 {
                BELOW => receive.checked_sub(far),
                ABOVE => receive.checked_add(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: match self.there {
                There::Marked => match row[POWER] & 3 {
                    0 => Power::Low,
                    1 => Power::Middle,
                    _ => Power::High,
                },
                _ if self.has_power && row[0] & HIGH == 0 => Power::Low,
                _ => Power::High,
            },
            wide: row[0] & NARROW == 0,
            scan: memory[at] & bit == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let (there, bit) = Self::bit(THERE, number);
        let is_new = self.is_free(memory, number);
        let Some(channel) = channel else {
            match self.there {
                There::Listed => memory[there] &= !bit,
                There::Marked => memory[Self::row(number).start] &= !MARKED,
                There::Tuned => memory[Self::row(number)][RECEIVE..RECEIVE + 4].fill(0),
            }
            return;
        };
        if self.there == There::Listed {
            memory[there] |= bit;
        }
        let passed = PASSED + number / 8;
        memory[passed] = memory[passed] & !bit | if channel.scan { 0 } else { bit };
        let row = &mut memory[Self::row(number)];
        if is_new {
            row.fill(0);
        }
        if self.there == There::Marked {
            row[0] |= MARKED;
            let power = match channel.power {
                Power::Low => 0,
                Power::Middle => 1,
                Power::High => 2,
            };
            row[POWER] = row[POWER] & !3 | power;
        }
        let receive = channel.receive / 100;
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(receive / 100));
        row[RECEIVE + 3] = two(receive % 100);
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        row[FAR..FAR + 3].copy_from_slice(&khz_bytes(far / 100));
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        row[WAY] = row[WAY] & !3 | way;
        let kind = Self::squelch(channel).unwrap_or(0);
        row[KIND] = row[KIND] & 0xf0 | kind;
        match channel.send_tone {
            Tone::Ctcss(tone) => {
                let place = tones().position(|t| t == tone).unwrap_or(0) as u8;
                row[TONE] = place;
                if kind == NEEDED {
                    row[TONE + 1] = place;
                }
            }
            Tone::Dcs(..) => {
                let place = channel.send_tone.place().map_or(0, |p| p.1);
                row[CODE..CODE + 2].fill(place + u8::from(self.there == There::Tuned));
            }
            Tone::None => {}
        }
        let between = !channel.receive.is_multiple_of(5000);
        if between {
            row[KNOB] = row[KNOB] & 0xf0 | TWELVE;
        } else if row[KNOB] & 0x0f == TWELVE && !channel.receive.is_multiple_of(12_500) {
            row[KNOB] &= 0xf0;
        }
        let narrow = if channel.wide { 0 } else { NARROW };
        let high = match self.has_power && self.there != There::Marked {
            true if channel.power != Power::Low => HIGH,
            true => 0,
            false => row[0] & HIGH,
        };
        row[0] = row[0] & !(NARROW | HIGH) | narrow | high;
        row[NAME].fill(0);
        let name = channel.name.trim_end().bytes();
        let known = name.filter_map(|l| LETTERS.iter().position(|s| *s == l.to_ascii_uppercase()));
        for (to, letter) in row[NAME].iter_mut().zip(known) {
            *to = letter as u8 + FIRST_LETTER;
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let (at, bit) = Self::bit(THERE, number);
        let row = &memory[Self::row(number)];
        match self.there {
            There::Listed => memory[at] & bit == 0,
            There::Marked => row[0] & MARKED == 0,
            There::Tuned => row[RECEIVE..RECEIVE + 4].iter().all(|b| *b == 0),
        }
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => !NO_TONES.contains(&tone),
            Tone::Dcs(_, is_turned) => !is_turned,
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let is_step = |f: u32| f.is_multiple_of(5000) || f.is_multiple_of(12_500);
        if !is_step(channel.receive) || !far.is_multiple_of(100) || far >= 100_000_000 {
            return Err("The radio only has frequencies in steps of 5 and 12.5 kHz".into());
        }
        Self::squelch(channel).map(|_| ()).ok_or(SAME.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

fn digit(byte: u8) -> Option<u32> {
    let (tens, ones) = (byte >> 4, byte & 0x0f);
    (tens < 10 && ones < 10).then_some(u32::from(tens * 10 + ones))
}

fn two(number: u32) -> u8 {
    (((number / 10 % 10) << 4) | (number % 10)) as u8
}

/// The tones that these radios have.
pub(crate) fn tones() -> impl Iterator<Item = u16> {
    TONES.into_iter().filter(|t| !NO_TONES.contains(t))
}

fn digits_of(piece: &[u8]) -> String {
    piece.iter().map(|b| format!("{b:02X}")).collect()
}

/// The bytes that a line of letters and digits stands for.
pub(crate) fn bytes_of(digits: &[u8]) -> Option<Vec<u8>> {
    let value = |d: u8| char::from(d).to_digit(16).map(|v| v as u8);
    let (pairs, rest) = digits.as_chunks::<2>();
    let bytes = pairs.iter().map(|p| Some(value(p[0])? << 4 | value(p[1])?));
    bytes
        .collect::<Option<Vec<u8>>>()
        .filter(|_| rest.is_empty())
}

pub(crate) struct Talk {
    how: &'static Asked,
    is_open: bool,
}

impl Talk {
    pub(crate) fn new(how: &'static Asked) -> Self {
        Self {
            how,
            is_open: false,
        }
    }

    /// Takes what comes until it ends like this. What was said comes back first on a cable with one wire.
    fn until(port: &mut Port, end: &[u8], most: usize) -> Result<Option<Vec<u8>>, String> {
        let mut heard = Vec::new();
        while heard.len() < most {
            match port.byte(PATIENCE)? {
                Some(byte) => heard.push(byte),
                None => return Ok(None),
            }
            if heard.ends_with(end) {
                return Ok(Some(heard));
            }
        }
        Ok(None)
    }

    /// Takes away what comes back of a line that nothing answers.
    fn drain(port: &mut Port) -> Result<(), String> {
        while port.byte(ECHO)?.is_some() {}
        Ok(())
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.is_open = false;
        for attempt in 0..TRIES {
            if attempt > 0 {
                port.rest(Duration::from_secs(1));
            }
            port.clear()?;
            port.send(&[self.how.word, b"\r\n"].concat())?;
            if Self::until(port, OK, 64)?.is_some() {
                self.is_open = true;
                return Ok(self.how.word.to_vec());
            }
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let mut all = Vec::new();
        let size = self.how.piece();
        for address in (address..address + count).step_by(size) {
            port.send(&self.how.asks(address))?;
            let silent = || format!("The radio went silent at {address:04X}");
            // Empty lines and the question itself, which comes back on a cable with one wire, come before it.
            let mut line = Vec::new();
            for _ in 0..4 {
                line = Self::until(port, b"\r\n", 2 * size + 32)?.ok_or_else(silent)?;
                line.truncate(line.len() - 2);
                if !line.is_empty() && !line.starts_with(b"AL~") {
                    break;
                }
            }
            let place = format!("{}:", self.how.place(address)).into_bytes();
            let digits = match self.how.is_bare {
                true => Some(&line[..]),
                false => line.strip_prefix(&place[..]),
            };
            match digits.and_then(bytes_of).filter(|p| p.len() == size) {
                Some(piece) => all.extend(piece),
                None => {
                    return Err("What the radio sent did not arrive whole. Read it again".into());
                }
            }
        }
        all.truncate(count);
        Ok(all)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let size = self.how.piece();
        for (at, piece) in row.chunks(size).enumerate() {
            let address = address + at * size;
            port.send(&self.how.writes(address, piece))?;
            if !self.how.is_long {
                Self::drain(port)?;
            } else if Self::until(port, OK, 4 * size)?.is_none() {
                return Err(format!(
                    "The radio did not take what was sent for {address:05X}"
                ));
            }
        }
        Ok(())
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        if std::mem::take(&mut self.is_open) {
            port.send(END)?;
            Self::drain(port)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_and_its_lines() {
        let Facts { layout, .. } = DJ596;
        let mut memory = vec![0; SIZE];
        let channel = Channel {
            name: "DB0 XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: false,
            scan: false,
        };
        assert!(layout.fits(&channel).is_ok());
        layout.write(&mut memory, 9, Some(&channel));
        assert_eq!(layout.channel(&memory, 9), Some(channel));
        let row = &memory[ROWS + 9 * ROW..][..ROW];
        assert_eq!(row[..8], [0x20, 1, 3, 2, 0x01, 0x45, 0x61, 0x25]);
        assert_eq!(row[8..16], [0, 0x00, 0x60, 0x00, 8, 8, 0, 0]);
        assert_eq!(row[NAME], [0x3d, 0x3b, 0x30, 0x54, 0x51, 0x52, 0]);
        assert_eq!((memory[THERE + 1], memory[PASSED + 1]), (0x40, 0x40));
        layout.write(&mut memory, 9, None);
        assert!(layout.is_free(&memory, 9));

        let Speech::Asked(how) = DJ596.speech else {
            panic!("It is asked in lines");
        };
        assert_eq!(how.asks(0x0120), b"AL~F0120R\r\n");
        assert_eq!(how.writes(0x01f0, &[0xab, 1]), b"AL~F01F0WAB01\r\n");
        assert_eq!(how.answers(0x01f0, &[0xab, 1]), b"\r\n01F0:AB01\r\n");
        assert_eq!(bytes_of(b"AB01"), Some(vec![0xab, 1]));
        assert_eq!(bytes_of(b"AX"), None);
    }
}
