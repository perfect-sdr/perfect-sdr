// SPDX-License-Identifier: MPL-2.0

//! The Baofeng UV-17 and UV-13 Pro and the Radtel RT-620, which keep their memory in blocks that the radio moves around.
//!
//! Every block of 4096 bytes ends with its number. The radio is asked where each one is before anything is read, and
//! what is kept here are the nine blocks with channels, names and settings in a fixed order, so that a file does not
//! depend on where they were. The UV-17 Pro is another radio and is in `uv17pro.rs`.
//!
//! The RT-620 has a third power and a wider kind of channel in the same rows. The block with its adjustment is read
//! as a tenth one for the backup and never written.
//!
//! The later Radioddity GA-510 talks the same way and has 128 rows in one block.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::Radio;
use crate::port::Port;

pub(crate) const BLOCK: usize = 0x1000;
pub(crate) const PIECE: usize = 0x40;
/// The numbers of the blocks that are kept, in the order of the file: four with channels, three with names, the
/// settings and what the radio sends as its own code.
pub(crate) const ORDER: [u8; 9] = [16, 17, 18, 19, 24, 25, 26, 4, 6];
const SIZE: usize = ORDER.len() * BLOCK;
/// With the adjustment of the radio behind them.
const ORDER_LATER: [u8; 10] = [16, 17, 18, 19, 24, 25, 26, 4, 6, 2];
const SIZE_LATER: usize = ORDER_LATER.len() * BLOCK;
const ROW: usize = 16;
/// The first block has some rows less, for what the radio is tuned to without a channel.
const FIRST: usize = 0x30;
const IN_FIRST: usize = 252;
/// The last 16 bytes of a block are not a row.
const IN_BLOCK: usize = 255;
const NAMES: usize = 4 * BLOCK;
const NAME: usize = 11;
const NAMES_IN_BLOCK: usize = 372;
const SEND: usize = 4;
const RECEIVE_TONE: usize = 9;
const KIND: usize = 13;
const WIDE: u8 = 4;
const HIGH: u8 = 2;
/// The later one has its tones a byte earlier, and two bits each for the width and the power.
const KIND_LATER: usize = 12;
const WIDTH: u8 = 0x0c;
const WIDE_LATER: u8 = 1 << 2;
const POWER: u8 = 3;
const POWERS: [Power; 3] = [Power::Low, Power::Middle, Power::High];
/// The step of the knob, where 5 kHz is the second.
const STEP: usize = 15;
const MORE: usize = 14;
const SCANNED: u8 = 1;
/// The first of its codes to call with, which a new channel has.
const FIRST_CODE: u8 = 1 << 4;
const CODE: u16 = 0x8000;
const TURNED: u16 = 0x4000;
const FREE: u8 = 0xff;

/// What differs between them.
pub(crate) struct Map {
    /// What the radio says it is.
    pub said: &'static [u8; 7],
    /// How much memory it says it has.
    pub size: u32,
    /// The numbers of the blocks that are kept, in the order of the file.
    pub order: &'static [u8],
    /// Whether it must have exactly that much memory.
    pub is_measured: bool,
}

pub(crate) struct Blocks {
    /// The RT-620.
    is_later: bool,
    /// The GA-510, with all rows in the fourth block of its file and their names in the fifth.
    is_small: bool,
}

const FIRST_KIND: Blocks = Blocks {
    is_later: false,
    is_small: false,
};
const LATER: Blocks = Blocks {
    is_later: true,
    is_small: false,
};
const SMALL: Blocks = Blocks {
    is_later: false,
    is_small: true,
};
/// The adjustment, the settings, the codes, the rows and their names.
const ORDER_SMALL: [u8; 5] = [2, 4, 6, 16, 24];
const SIZE_SMALL: usize = ORDER_SMALL.len() * BLOCK;
const ROWS_SMALL: usize = 0x3040;
const NAMES_SMALL: usize = 0x400b;

pub(crate) const UV17: Facts = Facts {
    maker: "Baofeng",
    model: "UV-17",
    numbers: 1..1000,
    letters: NAME,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 520_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 57600,
    piece: PIECE,
    block: PIECE,
    layout: &FIRST_KIND,
    speech: Speech::Mapped(&Map {
        said: b"UV15999",
        size: 0xffff,
        order: &ORDER,
        is_measured: true,
    }),
    has_middle: false,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const UV13PRO: Facts = Facts {
    model: "UV-13Pro",
    speech: Speech::Mapped(&Map {
        said: b"UV15999",
        size: 0x0003_1fff,
        order: &ORDER,
        is_measured: true,
    }),
    also: &["UV-13 Pro"],
    ..UV17
};

pub(crate) const RT620: Facts = Facts {
    maker: "Radtel",
    model: "RT-620",
    bands: &[(108_000_000, 560_000_000)],
    size: SIZE_LATER,
    read: &[0..SIZE_LATER],
    own: &[SIZE..SIZE_LATER],
    layout: &LATER,
    speech: Speech::Mapped(&Map {
        said: b"PROGR6F",
        size: 0x0002_efff,
        order: &ORDER_LATER,
        is_measured: true,
    }),
    has_middle: true,
    also: &[],
    ..UV17
};

pub(crate) const GA510_LATER: Facts = Facts {
    maker: "Radioddity",
    model: "GA-510 V2",
    numbers: 1..129,
    letters: 8,
    size: SIZE_SMALL,
    read: &[0..SIZE_SMALL],
    own: &[0..BLOCK],
    layout: &SMALL,
    speech: Speech::Mapped(&Map {
        said: b"DMR1702",
        size: 0x0001_0000,
        order: &ORDER_SMALL,
        is_measured: false,
    }),
    has_middle: true,
    also: &[],
    ..UV17
};

/// A number as digits of four bits, the lowest first.
fn digits(mut number: u32, bytes: &mut [u8]) {
    for byte in bytes {
        *byte = (number % 10 + number / 10 % 10 * 16) as u8;
        number /= 100;
    }
}

fn number(bytes: &[u8]) -> Option<u32> {
    bytes.iter().rev().try_fold(0u32, |sum, byte| {
        let (tens, ones) = (u32::from(byte >> 4), u32::from(byte & 0x0f));
        (tens < 10 && ones < 10).then(|| sum * 100 + tens * 10 + ones)
    })
}

/// A tone is written as its digits, a code too, with a bit that says so and one for upside down.
fn tone(bytes: &[u8]) -> Tone {
    let value = u16::from_le_bytes([bytes[0], bytes[1]]);
    let digits = if value & CODE != 0 {
        value & 0x0fff
    } else {
        value
    };
    let Some(shown) = number(&digits.to_le_bytes()).filter(|n| *n > 0) else {
        return Tone::None;
    };
    match value {
        0xffff => Tone::None,
        _ if value & CODE != 0 => Tone::Dcs(shown as u16, value & TURNED != 0),
        _ => Tone::Ctcss(shown as u16),
    }
}

fn tone_bytes(tone: Tone, none: u8) -> [u8; 2] {
    let (shown, bits) = match tone {
        Tone::None => return [none; 2],
        Tone::Ctcss(tone) => (tone, 0),
        Tone::Dcs(code, is_turned) => (code, CODE | if is_turned { TURNED } else { 0 }),
    };
    let mut bytes = [0; 2];
    digits(u32::from(shown), &mut bytes);
    (u16::from_le_bytes(bytes) | bits).to_le_bytes()
}

impl Blocks {
    /// Where a row has its two tones, and where its width and power.
    fn inside(&self) -> (usize, usize) {
        match self.is_later {
            true => (RECEIVE_TONE - 1, KIND_LATER),
            false => (RECEIVE_TONE, KIND),
        }
    }

    fn row(&self, number: usize) -> usize {
        match (number - 1).checked_sub(IN_FIRST) {
            _ if self.is_small => ROWS_SMALL + (number - 1) * ROW,
            None => FIRST + (number - 1) * ROW,
            Some(more) => (1 + more / IN_BLOCK) * BLOCK + more % IN_BLOCK * ROW,
        }
    }

    fn name(&self, number: usize) -> usize {
        let place = number - 1;
        if self.is_small {
            return NAMES_SMALL + place * NAME;
        }
        NAMES + place / NAMES_IN_BLOCK * BLOCK + place % NAMES_IN_BLOCK * NAME
    }
}

impl Layout for Blocks {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let (row, name) = (self.row(number), self.name(number));
        vec![row..row + ROW, name..name + NAME]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[self.row(number)..][..ROW];
        if row[0] == FREE {
            return None;
        }
        let receive = number_of(&row[..SEND])?;
        let (tones, kind) = self.inside();
        let letters = &memory[self.name(number)..][..NAME];
        let letters = letters.iter().take_while(|l| **l != 0 && **l != FREE);
        let name: String = letters
            .map(|l| {
                if l.is_ascii_graphic() {
                    char::from(*l)
                } else {
                    ' '
                }
            })
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: number_of(&row[SEND..SEND + 4]),
            receive_tone: tone(&row[tones..]),
            send_tone: tone(&row[tones + 2..]),
            power: match self.is_later || self.is_small {
                true => POWERS[usize::from(row[kind] & POWER).min(2)],
                false if row[kind] & HIGH != 0 => Power::High,
                false => Power::Low,
            },
            wide: match self.is_later {
                true => row[kind] & WIDTH != 0,
                false => row[kind] & WIDE != 0,
            },
            scan: row[MORE] & SCANNED != 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let at = self.row(number);
        let Some(channel) = channel else {
            memory[at..at + ROW].fill(FREE);
            return;
        };
        let name = self.name(number);
        memory[name..name + NAME].fill(0);
        for (to, letter) in memory[name..name + NAME]
            .iter_mut()
            .zip(channel.name.bytes())
        {
            *to = letter;
        }
        let row = &mut memory[at..at + ROW];
        if row[0] == FREE {
            row.fill(0);
            row[MORE] = FIRST_CODE;
            if self.is_later {
                row[STEP] = 1;
            }
        }
        let (tones, kind) = self.inside();
        let none = if self.is_later { FREE } else { 0 };
        digits(channel.receive / 10, &mut row[..SEND]);
        match channel.send {
            Some(send) => digits(send / 10, &mut row[SEND..SEND + 4]),
            None => row[SEND..SEND + 4].fill(FREE),
        }
        row[tones..tones + 2].copy_from_slice(&tone_bytes(channel.receive_tone, none));
        row[tones + 2..tones + 4].copy_from_slice(&tone_bytes(channel.send_tone, none));
        if self.is_later || self.is_small {
            let power = POWERS.iter().position(|p| *p == channel.power);
            row[kind] = row[kind] & !POWER | power.unwrap_or(2) as u8;
        }
        if self.is_later {
            // A channel that is wider than wide stays so.
            if channel.wide != (row[kind] & WIDTH != 0) {
                row[kind] = row[kind] & !WIDTH | if channel.wide { WIDE_LATER } else { 0 };
            }
        } else {
            row[kind] = row[kind] & !WIDE | if channel.wide { WIDE } else { 0 };
        }
        if !self.is_later && !self.is_small {
            row[kind] = row[kind] & !HIGH | if channel.power == Power::Low { 0 } else { HIGH };
        }
        row[MORE] = row[MORE] & !SCANNED | if channel.scan { SCANNED } else { 0 };
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[self.row(number)] == FREE
    }
}

/// A frequency in steps of 10 Hz. `None` where the radio has none.
fn number_of(bytes: &[u8]) -> Option<u32> {
    number(bytes).filter(|n| *n > 0)?.checked_mul(10)
}

/// The number of a block as it stands in its last byte.
pub(crate) fn mark(block: u8) -> u8 {
    ((block / 10) << 4) | (block % 10)
}

// The cable

pub(crate) const YES: u8 = 6;
pub(crate) const FIRST_WORD: &[u8] = b"PSEARCH";
/// What follows, and how many bytes the radio answers to each.
pub(crate) const WORDS: [(&[u8], usize); 8] = [
    (b"PASSSTA", 3),
    (b"SYSINFO", 1),
    (b"\x56\x00\x00\x0a\x0d", 13),
    (&[YES], 1),
    (b"\x56\x00\x10\x0a\x0d", 13),
    (&[YES], 1),
    (b"\x56\x00\x20\x0a\x0d", 13),
    (&[YES], 1),
];
/// The answer to this has the size of the memory in its last four bytes.
pub(crate) const HOW_MUCH: &[u8] = b"\x56\x00\x00\x00\x0a";
pub(crate) const HOW_MUCH_SAID: usize = 11;
pub(crate) const OPEN: &[u8] = b"\xff\xff\xff\xff\x0c";
const PATIENCE: Duration = Duration::from_millis(1500);
const SILENT: &str = "The radio does not answer. Switch it on, turn up its volume and push the plug in until it clicks";
const ANOTHER: &str = "Another radio than the chosen kind answers. Choose its kind and read it again. Nothing was written";
const DISORDER: &str = "The memory of the radio is not in order: a part of it is missing. Nothing was written. \
                        The program of the maker can put it in order";

pub(crate) struct Talk {
    how: &'static Map,
    /// The number of each block of the radio, from its second one on.
    blocks: Vec<u8>,
}

impl Talk {
    pub(crate) fn new(how: &'static Map) -> Self {
        Self {
            how,
            blocks: Vec::new(),
        }
    }

    fn ask(port: &mut Port, words: &[u8], count: usize) -> Result<Vec<u8>, String> {
        port.send(words)?;
        port.bytes(count, PATIENCE)?.ok_or_else(|| SILENT.into())
    }

    fn frame(word: u8, address: usize, count: usize) -> [u8; 5] {
        let [low, middle, high, _] = (address as u32).to_le_bytes();
        [word, low, middle, high, count as u8]
    }

    /// Where the radio has what the file has at this address.
    fn place(&self, address: usize) -> Result<usize, String> {
        let block = self.how.order[address / BLOCK];
        let found = self.blocks.iter().position(|b| *b == block);
        let found = found.ok_or(DISORDER)?;
        Ok((found + 1) * BLOCK + address % BLOCK)
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        port.clear()?;
        let said = Self::ask(port, FIRST_WORD, 1 + self.how.said.len())?;
        if said[0] != YES || said[1..] != self.how.said[..] {
            return Err(ANOTHER.into());
        }
        for (words, count) in WORDS {
            Self::ask(port, words, count)?;
        }
        let much = Self::ask(port, HOW_MUCH, HOW_MUCH_SAID)?;
        if self.how.is_measured && much[HOW_MUCH_SAID - 4..] != self.how.size.to_le_bytes() {
            return Err(ANOTHER.into());
        }
        Self::ask(port, &[YES], 1)?;
        Self::ask(port, &[OPEN, &self.how.said[..]].concat(), 1)?;
        Self::ask(port, &[2], 8)?;
        Self::ask(port, &[YES], 1)?;
        // The number of every block, which stands in its last byte.
        self.blocks.clear();
        let end = self.how.size as usize + BLOCK;
        for last in (2 * BLOCK - 1..end).step_by(BLOCK) {
            let answer = Self::ask(port, &Self::frame(b'R', last, 1), 6)?;
            let mark = answer[5];
            self.blocks.push((mark >> 4) * 10 + (mark & 0x0f));
            Self::ask(port, &[YES], 1)?;
        }
        if self
            .how
            .order
            .iter()
            .any(|block| !self.blocks.contains(block))
        {
            return Err(DISORDER.into());
        }
        Ok(said)
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let place = self.place(address)?;
        let answer = Self::ask(port, &Self::frame(b'R', place, count), 5 + count)
            .map_err(|_| format!("The radio went silent at {address:04X}"))?;
        Self::ask(port, &[YES], 1)?;
        Ok(answer[5..].to_vec())
    }

    fn write(&mut self, port: &mut Port, address: usize, block: &[u8]) -> Result<(), String> {
        let place = self.place(address)?;
        port.send(&[&Self::frame(b'W', place, block.len())[..], block].concat())?;
        match port.byte(PATIENCE)? {
            Some(YES) => Ok(()),
            Some(_) => Err(format!(
                "The radio refused what was written at {address:04X}"
            )),
            None => Err(format!("The radio went silent at {address:04X}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_in_blocks() {
        assert_eq!(FIRST_KIND.row(1), 0x30);
        assert_eq!(FIRST_KIND.row(252), 0x0fe0);
        assert_eq!(FIRST_KIND.row(253), 0x1000);
        assert_eq!(FIRST_KIND.row(507), 0x1fe0);
        assert_eq!(FIRST_KIND.row(508), 0x2000);
        assert_eq!(FIRST_KIND.row(999), 0x3000 + 236 * 16);
        assert_eq!(FIRST_KIND.name(372), 0x4000 + 371 * 11);
        assert_eq!(FIRST_KIND.name(373), 0x5000);
        assert_eq!(FIRST_KIND.name(999), 0x6000 + 254 * 11);
        let mut memory = vec![0xff; SIZE];
        let channel = Channel {
            name: "Db0xy".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            receive_tone: Tone::Dcs(754, true),
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: false,
            scan: true,
        };
        FIRST_KIND.write(&mut memory, 253, Some(&channel));
        assert_eq!(
            memory[0x1000..0x1010],
            [
                0x50, 0x12, 0x56, 0x14, 0x50, 0x12, 0x50, 0x14, 0, 0x54, 0xc7, 0x85, 0x08, 2, 0x11,
                0
            ]
        );
        assert_eq!(memory[0x4000 + 252 * 11..][..NAME], *b"Db0xy\0\0\0\0\0\0");
        assert_eq!(FIRST_KIND.channel(&memory, 253).as_ref(), Some(&channel));
        FIRST_KIND.write(&mut memory, 253, None);
        assert!(FIRST_KIND.is_free(&memory, 253));
        assert_eq!(mark(26), 0x26);
    }
}
