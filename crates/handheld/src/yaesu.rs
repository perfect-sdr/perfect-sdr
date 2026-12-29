// SPDX-License-Identifier: MPL-2.0

//! Yaesu radios that copy their whole memory to another radio: the FT-60, and the FT-7800 and FT-7900 for the car.
//!
//! Nothing can be asked of them. The radio is put into its copy mode by hand, and a key on it sends everything it
//! has; another key makes it wait for a copy. The cable has one wire for both directions, so everything that is said
//! comes back. The last byte of the memory is the sum of all others.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::ft4::{NO_ECHO, YES};
use crate::job::Radio;
use crate::port::Port;

/// How one of them copies.
pub(crate) struct Copied {
    /// How its memory begins.
    pub model: &'static [u8],
    pub parts: Parts,
    /// Whether it needs a pause after every byte and block.
    pub is_slow: bool,
    pub hand: Hand,
}

/// In which pieces a memory is copied.
pub(crate) enum Parts {
    /// Eight bytes, and then so many at once. Each piece is answered with a yes.
    Each(usize),
    /// Pieces of these lengths that are answered, and the rest in one go, sent so many bytes at once.
    Rest(&'static [usize], usize),
    /// So many bytes that say what it is and are answered, the memory in one go, sent so many bytes at once,
    /// and a byte into which all of it is added. A file only has the memory.
    Apart(usize, usize),
    /// Eight bytes that say what it is, and then the memory in frames of 32 bytes, each with its number and a sum.
    /// A file only has the memory.
    Framed,
    /// Pieces of these lengths, each with its number before it and its sum behind it, and each answered.
    Numbered(&'static [usize]),
    /// Pieces of these lengths that are answered, and one byte at the end that is not. It wants every byte alone,
    /// with a pause.
    Paced(&'static [usize]),
    /// Everything in one go, with nothing that says what it is. What takes it says this byte at the end.
    Whole(u8),
    /// A line that says what it is and so many bytes more, then the memory so many bytes at once. Each piece is
    /// answered, and the last one twice. A file only has the memory.
    Named(usize, usize),
    /// Everything in one go, and nothing is answered. It takes every byte alone, with a pause, over a cable that
    /// gives back what is said, and a yes at the end.
    Silent,
}

/// What a person does on a radio that cannot be asked.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hand {
    /// Before anything else.
    pub prepare: &'static str,
    /// So that it sends what it has.
    pub give: &'static str,
    /// So that it waits for what it gets.
    pub take: &'static str,
}

/// The memory begins with what the radio is.
pub(crate) const HEAD: usize = 8;

const ROW: usize = 16;
const NAME: usize = 8;
const LETTERS: usize = 6;

/// Whether it is there, its width and the way to the frequency it sends on.
const KIND: usize = 0;
const USED: u8 = 0x80;
const NARROW: u8 = 0x20;
const BELOW: u8 = 2;
const ABOVE: u8 = 3;
const WRITTEN: u8 = 4;
const SILENCED: u8 = 5;
const RECEIVE: usize = 1;
/// The step in three bits and which tones count in the lowest three.
const SQUELCH: usize = 4;
const SEND: usize = 5;
/// The power in the highest two bits, the tone in the others.
const TONE: usize = 8;
const CODE: usize = 9;
/// How far away it sends, in steps of 50 kHz.
const DISTANCE: usize = 11;
const STEP: u32 = 50_000;
/// In a frequency: 5 kHz more, and 2.5 kHz more.
const HALF: u8 = 0x80;
const QUARTER: u8 = 0x40;
/// The step of 12.5 kHz, which the frequencies between the others need.
const FINE: u8 = 2 << 4;

const SPACE: u8 = 36;

/// Where one of them has its channels, and what it can do with them.
pub(crate) struct Sixteen {
    first: usize,
    rows: usize,
    names: usize,
    /// Two bits for each channel: whether the radio passes it when it scans.
    passed: usize,
    /// Whether the first channel of four has the highest bits there.
    is_turned: bool,
    /// The last byte, the sum of everything before it.
    sum: usize,
    /// The letters in the order in which it counts them.
    shown: &'static [u8; 64],
    alphabet: &'static [u8],
    powers: &'static [Power],
    /// Whether a tone can go with a code, and a code can be sent without waiting for it.
    crosses: bool,
    /// Whether a channel can be kept from sending.
    silences: bool,
    /// Whether the distance to the frequency it sends on has two bytes.
    is_far: bool,
}

const FT60_ROWS: Sixteen = Sixteen {
    first: 1,
    rows: 0x0248,
    names: 0x4708,
    passed: 0x6ec8,
    is_turned: false,
    sum: 0x6fc8,
    shown: b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ !`o$%&'()*+,-./|;/=>?@[u]^_",
    alphabet: b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ !$%&'()*+,-./;=>?@[]^_",
    powers: &[Power::High, Power::Middle, Power::Low],
    crosses: true,
    silences: true,
    is_far: true,
};

const FT7800_ROWS: Sixteen = Sixteen {
    rows: 0x04c8,
    names: 0x4988,
    passed: 0x7648,
    is_turned: true,
    sum: 0x7b48,
    shown: b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ          *+,- /|      [ ] _",
    alphabet: b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ *+,-/|[]_",
    powers: &[Power::High, Power::Middle, Power::Middle, Power::Low],
    crosses: false,
    silences: false,
    is_far: false,
    ..FT60_ROWS
};

pub(crate) const FT60: Facts = Facts {
    maker: "Yaesu",
    model: "FT-60",
    numbers: 1..1001,
    letters: LETTERS,
    bands: &[(108_000_000, 520_000_000), (700_000_000, 999_990_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: true,
    size: 0x6fc9,
    read: &[0..0x6fc9],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: 64,
    // The memory has no whole number of rows of any length.
    block: 1,
    layout: &FT60_ROWS,
    speech: Speech::Copied(&Copied {
        model: b"AH017",
        parts: Parts::Each(64),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold MONI, turn the knob to F8 CLONE and press F/W",
            give: "Hold PTT on the radio for a second",
            take: "Press MONI on the radio so that it shows RX",
        },
    }),
    has_middle: true,
    has_small_letters: false,
    also: &[],
    name: Named::Inside,
    is_fixed: false,
};

pub(crate) const FT7800: Facts = Facts {
    // As CHIRP calls both in its files.
    model: "FT-7800/7900",
    numbers: 1..1000,
    can_only_listen: false,
    size: 0x7b49,
    read: &[0..0x7b49],
    layout: &FT7800_ROWS,
    speech: Speech::Copied(&Copied {
        model: b"AH016",
        parts: Parts::Each(64),
        is_slow: true,
        hand: Hand {
            prepare: "Switch the radio on while you hold MHz, turn the knob to F-7 CLONE and hold BAND until it shows CLONE",
            give: "Press V/M on the radio",
            take: "Press LOW on the radio so that it shows RX",
        },
    }),
    also: &["FT-7800", "FT-7900"],
    ..FT60
};

/// The VX-170 and VX-177 have the rows of the FT-7800 in a much smaller memory.
const VX170_ROWS: Sixteen = Sixteen {
    rows: 0x0168,
    names: 0x0f28,
    passed: 0x1768,
    is_turned: false,
    sum: 0x17a8,
    powers: &[Power::High, Power::Middle, Power::Low],
    ..FT7800_ROWS
};

pub(crate) const VX170: Facts = Facts {
    model: "VX-170",
    numbers: 1..201,
    bands: &[(137_000_000, 174_000_000)],
    size: 0x17a9,
    read: &[0..0x17a9],
    piece: 32,
    layout: &VX170_ROWS,
    speech: Speech::Copied(&Copied {
        model: b"AH022$",
        parts: Parts::Each(32),
        is_slow: true,
        hand: Hand {
            prepare: "Switch the radio on while you hold MONI, choose CLONE in the menu and press F, so that it shows CLONE",
            give: "Hold PTT on the radio for a moment so that it shows TX",
            take: "Press MONI on the radio so that it shows RX",
        },
    }),
    also: &[],
    ..FT7800
};

pub(crate) const VX177: Facts = Facts {
    model: "VX-177",
    bands: &[(420_000_000, 470_000_000)],
    speech: Speech::Copied(&Copied {
        model: b"AH022U",
        parts: Parts::Each(32),
        is_slow: true,
        hand: Hand {
            prepare: "Switch the radio on while you hold MONI, choose CLONE in the menu and press F, so that it shows CLONE",
            give: "Hold PTT on the radio for a moment so that it shows TX",
            take: "Press MONI on the radio so that it shows RX",
        },
    }),
    ..VX170
};

/// Six digits in steps of 10 kHz, and two bits for what is between them.
pub(crate) fn frequency(bytes: &[u8]) -> Option<u32> {
    let digits = [
        bytes[0] & 0x0f,
        bytes[1] >> 4,
        bytes[1] & 0x0f,
        bytes[2] >> 4,
        bytes[2] & 0x0f,
    ];
    if digits.iter().any(|d| *d > 9) {
        return None;
    }
    let count = digits.iter().fold(0, |sum, d| sum * 10 + u32::from(*d));
    let half = if bytes[0] & HALF != 0 { 5000 } else { 0 };
    let quarter = if bytes[0] & QUARTER != 0 { 2500 } else { 0 };
    Some(count * 10_000 + half + quarter).filter(|f| *f > 0)
}

pub(crate) fn frequency_bytes(frequency: u32) -> [u8; 3] {
    let count = frequency / 10_000;
    let digit = |place: u32| (count / place % 10) as u8;
    let rest = frequency % 10_000;
    let half = if rest >= 5000 { HALF } else { 0 };
    let quarter = if rest.is_multiple_of(5000) {
        0
    } else {
        QUARTER
    };
    [
        half | quarter | digit(10_000),
        digit(1000) << 4 | digit(100),
        digit(10) << 4 | digit(1),
    ]
}

impl Sixteen {
    fn row(&self, number: usize) -> usize {
        self.rows + (number - self.first) * ROW
    }

    fn name(&self, number: usize) -> Range<usize> {
        let start = self.names + (number - self.first) * NAME;
        start..start + NAME
    }

    /// The byte with the two bits of this channel, and how far they are shifted.
    fn passed(&self, number: usize) -> (usize, u8) {
        let place = number - self.first;
        let shift = if self.is_turned {
            3 - place % 4
        } else {
            place % 4
        };
        (self.passed + place / 4, (shift * 2) as u8)
    }

    /// Fixes the sum at the end.
    fn sum_up(&self, memory: &mut [u8]) {
        let sum = memory[..self.sum].iter();
        memory[self.sum] = sum.fold(0, |sum, b| sum.wrapping_add(*b));
    }

    fn distance(&self, row: &[u8]) -> u32 {
        let far = if self.is_far { row[DISTANCE] & 0x7f } else { 0 };
        u32::from(u16::from_be_bytes([far, row[DISTANCE + 1]])) * STEP
    }
}

impl Layout for Sixteen {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = self.row(number);
        vec![row..row + ROW, self.name(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let (at, shift) = self.passed(number);
        vec![(at, 3 << shift)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[self.row(number)..][..ROW];
        if row[KIND] & USED == 0 {
            return None;
        }
        let receive = frequency(&row[RECEIVE..])?;
        let distance = self.distance(row);
        let send = match row[KIND] & 7 {
            BELOW => receive.checked_sub(distance),
            ABOVE => receive.checked_add(distance),
            WRITTEN => frequency(&row[SEND..]),
            SILENCED if self.silences => None,
            _ => Some(receive),
        };
        let tone = Tone::at(1, row[TONE] & 0x3f);
        let code = Tone::at(2, row[CODE] & 0x7f);
        let (send_tone, receive_tone) = match row[SQUELCH] & 7 {
            1 => (tone, Tone::None),
            // One of them opens when the tone is missing, which is kept as it is.
            2 | 3 => (tone, tone),
            4 => (code, code),
            5 => (code, Tone::None),
            6 => (tone, code),
            7 => (code, tone),
            _ => (Tone::None, Tone::None),
        };
        let name = &memory[self.name(number)];
        // The later ones have one mark less to tell that there is a name.
        let is_named = name[7] & 0x80 != 0 && (name[6] & 0x80 != 0 || !self.is_far);
        let letters = name[..LETTERS].iter().take_while(|l| **l < 64);
        let letters = letters.map(|l| char::from(self.shown[usize::from(*l)]));
        let name: String = letters.take(if is_named { LETTERS } else { 0 }).collect();
        let (at, shift) = self.passed(number);
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send,
            receive_tone,
            send_tone,
            power: self.powers[usize::from(row[TONE] >> 6).min(self.powers.len() - 1)],
            wide: row[KIND] & NARROW == 0,
            scan: memory[at] >> shift & 3 != 1,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let place = self.row(number);
        let Some(channel) = channel else {
            memory[place + KIND] &= !USED;
            self.sum_up(memory);
            return;
        };
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[place..place + ROW];
        if row[KIND] & USED == 0 {
            row.fill(0);
        }
        row[KIND] |= USED;
        row[KIND] = row[KIND] & !NARROW | if channel.wide { 0 } else { NARROW };
        let receive = frequency_bytes(channel.receive);
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&receive);
        if receive[0] & QUARTER != 0 {
            row[SQUELCH] = row[SQUELCH] & !0x70 | FINE;
        }
        if is_new || (channel.send, channel.receive) != (old.send, old.receive) {
            let distance = channel.send.map(|s| s.abs_diff(channel.receive));
            let most = if self.is_far { 0x7fff } else { 0xff };
            let (way, steps, written) = match (channel.send, distance) {
                (Some(_), Some(0)) => (0, 0, 0),
                (Some(send), Some(d)) if d.is_multiple_of(STEP) && d / STEP <= most => {
                    let way = if send > channel.receive { ABOVE } else { BELOW };
                    (way, (d / STEP) as u16, 0)
                }
                (Some(send), _) => (WRITTEN, 0, send),
                _ if self.silences => (SILENCED, 0, 0),
                _ => (0, 0, 0),
            };
            row[KIND] = row[KIND] & !7 | way;
            let [far, near] = steps.to_be_bytes();
            if self.is_far {
                row[DISTANCE] = row[DISTANCE] & 0x80 | far;
            }
            row[DISTANCE + 1] = near;
            row[SEND..SEND + 3].copy_from_slice(&frequency_bytes(written));
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_new || tones != (old.send_tone, old.receive_tone) {
            let is_code = |tone: Tone| matches!(tone, Tone::Dcs(..));
            let (send, receive) = tones;
            let squelch = match (send, receive) {
                (Tone::None, _) => 0,
                (_, Tone::None) if is_code(send) => 5,
                (_, Tone::None) => 1,
                _ => match (is_code(send), is_code(receive)) {
                    (false, false) => 2,
                    (true, true) => 4,
                    (false, true) => 6,
                    (true, false) => 7,
                },
            };
            row[SQUELCH] = row[SQUELCH] & !7 | squelch;
            for tone in [receive, send] {
                match tone.place() {
                    Ok((1, at)) => row[TONE] = row[TONE] & 0xc0 | at,
                    Ok((2, at)) => row[CODE] = row[CODE] & 0x80 | at,
                    _ => {}
                }
            }
        }
        if is_new || channel.power != old.power {
            let power = self.powers.iter().position(|p| *p == channel.power);
            row[TONE] = row[TONE] & 0x3f | (power.unwrap_or(0) as u8) << 6;
        }
        if is_new || channel.name != old.name {
            let shown = self.shown;
            let name = &mut memory[self.name(number)];
            name[..LETTERS].fill(SPACE);
            for (to, letter) in name[..LETTERS].iter_mut().zip(channel.name.bytes()) {
                let at = shown.iter().position(|s| *s == letter.to_ascii_uppercase());
                *to = at.map_or(SPACE, |a| a as u8);
            }
            let is_named = if channel.name.trim().is_empty() {
                0
            } else {
                0x80
            };
            name[6] = name[6] & 0x7f | is_named;
            name[7] = name[7] & 0x7f | is_named;
        }
        let (at, shift) = self.passed(number);
        if channel.scan != (memory[at] >> shift & 3 != 1) {
            let passed = u8::from(!channel.scan) << shift;
            memory[at] = memory[at] & !(3 << shift) | passed;
        }
        self.sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[self.row(number) + KIND] & USED == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let all = [Some(channel.receive), channel.send];
        if all.iter().flatten().any(|f| !f.is_multiple_of(2500)) {
            return Err("The radio only has frequencies in steps of 2.5 kHz".into());
        }
        let is_code = |tone: Tone| matches!(tone, Tone::Dcs(..));
        let (send, receive) = (channel.send_tone, channel.receive_tone);
        let is_alike = is_code(send) == is_code(receive);
        let problem = match (send, receive) {
            (Tone::None, Tone::None) => return Ok(()),
            (Tone::None, _) => "The radio cannot wait for a tone or a code that it does not send",
            (_, Tone::None) if self.crosses || !is_code(send) => return Ok(()),
            (_, Tone::None) => "The radio cannot send a code without waiting for it",
            _ if is_alike && send != receive => {
                "The radio has one tone and one code for a channel, not two different ones"
            }
            _ if !is_alike && !self.crosses => {
                "The radio cannot have a tone in one direction and a code in the other"
            }
            _ => return Ok(()),
        };
        Err(problem.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        self.alphabet
    }
}

/// So long a person has to press the key.
pub(crate) const WAIT: Duration = Duration::from_secs(30);
pub(crate) const PATIENCE: Duration = Duration::from_secs(2);
/// So often it is asked whether it waits for a copy, a little more than a minute long.
pub(crate) const OFFERS: usize = 45;
pub(crate) const OFFER: Duration = Duration::from_millis(1500);
/// The pause after a byte for those that need one.
const BETWEEN: Duration = Duration::from_millis(2);
/// So long a byte that the cable gives back may take.
const BACK: Duration = Duration::from_millis(300);
/// So long a radio may take that keeps a numbered piece before it answers, and the pause before the next one.
const SLOW: Duration = Duration::from_secs(5);
/// A radio that takes everything in one go answers when it has put it away.
const TAKING: Duration = Duration::from_secs(7);
const NOT_TAKEN: &str =
    "The radio did not take what was written. Read it again and see that it waits for it";
const BEFORE: Duration = Duration::from_millis(400);
/// The pause after a byte for one that is slower still.
const PACE: Duration = Duration::from_millis(20);
/// The pause between pieces that the radio does not answer.
const BREATH: Duration = Duration::from_millis(30);
pub(crate) const OTHER: &str = "Another radio than the chosen kind is sending. Choose its kind and read it again. Nothing was written";
pub(crate) const NOTHING: &str =
    "The radio sent nothing. Put it into its copy mode and press the key that sends";
pub(crate) const NOT_WAITING: &str = "The radio does not wait for a copy. Put it into its copy mode, press the key that makes it wait and write again";
pub(crate) const OTHER_BACK: &str =
    "The cable gives back something else than was sent. Push the plug in until it clicks";

impl Copied {
    /// Whether most of what it takes goes without a yes.
    pub(crate) fn is_unanswered(&self) -> bool {
        matches!(
            self.parts,
            Parts::Rest(..) | Parts::Apart(..) | Parts::Silent
        )
    }

    /// Whether a file has nothing that says what the radio is.
    pub(crate) fn is_apart(&self) -> bool {
        matches!(
            self.parts,
            Parts::Apart(..) | Parts::Framed | Parts::Whole(_) | Parts::Named(..)
        )
    }

    pub(crate) fn is_framed(&self) -> bool {
        matches!(self.parts, Parts::Framed)
    }

    /// How many bytes come before the memory, and how many after it, that a file does not have.
    pub(crate) fn around(&self) -> (usize, usize) {
        match self.parts {
            Parts::Apart(head, _) => (head, 1),
            Parts::Named(more, _) => (self.model.len() + more, 0),
            _ => (0, 0),
        }
    }

    /// Where each piece of the memory ends, and whether the one who gets it says yes to it.
    pub(crate) fn pieces(&self, size: usize) -> Vec<(usize, bool)> {
        match self.parts {
            Parts::Each(block) => {
                let rest = (HEAD..size).step_by(block);
                let rest = rest.map(|at| ((at + block).min(size), true));
                [(HEAD, true)].into_iter().chain(rest).collect()
            }
            Parts::Numbered(lengths) => {
                let ends = lengths.iter().scan(0, |at, length| {
                    *at += length;
                    Some((*at, true))
                });
                ends.collect()
            }
            Parts::Whole(_) => vec![(size, true)],
            Parts::Named(more, block) => {
                let line = self.model.len();
                let size = size + line + more;
                let rest = (line + more..size).step_by(block);
                let rest = rest.map(|at| ((at + block).min(size), true));
                [(line, true), (line + more, true)]
                    .into_iter()
                    .chain(rest)
                    .collect()
            }
            Parts::Silent => vec![(size, false)],
            Parts::Framed => {
                let ends = (0..size).step_by(crate::ft2800::BLOCK);
                ends.map(|at| (at + crate::ft2800::BLOCK, true)).collect()
            }
            Parts::Apart(head, chunk) => {
                let size = size + head + 1;
                let rest = (head..size).step_by(chunk);
                let rest = rest.map(|at| ((at + chunk).min(size), false));
                [(head, true)].into_iter().chain(rest).collect()
            }
            Parts::Rest(heads, _) | Parts::Paced(heads) => {
                let chunk = match self.parts {
                    Parts::Rest(_, chunk) => chunk,
                    _ => 8,
                };
                let mut ends = Vec::new();
                let mut at = 0;
                for head in heads {
                    at += head;
                    ends.push((at, true));
                }
                let rest = (at..size).step_by(chunk);
                ends.extend(rest.map(|at| ((at + chunk).min(size), false)));
                ends
            }
        }
    }
}

pub(crate) struct Talk {
    how: &'static Copied,
    size: usize,
    pieces: Vec<(usize, bool)>,
    /// Whether the cable gives back what is said, once that is known.
    echoes: Option<bool>,
    /// What the radio has, as far as it came.
    memory: Vec<u8>,
    /// What it takes, and how much of it went.
    wanted: Vec<u8>,
    gone: usize,
    is_taking: bool,
}

impl Talk {
    pub(crate) fn new(how: &'static Copied, size: usize) -> Self {
        let (before, behind) = how.around();
        Self {
            how,
            size: before + size + behind,
            pieces: how.pieces(size),
            // The cable of these has one wire.
            echoes: matches!(
                how.parts,
                Parts::Each(_) | Parts::Numbered(_) | Parts::Silent | Parts::Named(..)
            )
            .then_some(true),
            memory: Vec::new(),
            wanted: Vec::new(),
            gone: 0,
            is_taking: false,
        }
    }

    /// Says something and takes what the cable gives back, if it does that.
    fn say(&self, port: &mut Port, words: &[u8]) -> Result<(), String> {
        // Some lose bytes that come one right after the other. The made-up ones do not.
        if (self.how.is_slow || self.is_paced()) && !cfg!(test) {
            let pause = if self.is_paced() { PACE } else { BETWEEN };
            for byte in words {
                port.send(&[*byte])?;
                port.rest(pause);
            }
        } else {
            port.send(words)?;
        }
        if self.echoes != Some(true) {
            return Ok(());
        }
        match port.bytes(words.len(), PATIENCE)? {
            Some(echo) if echo == words => Ok(()),
            Some(_) => Err(OTHER_BACK.into()),
            None => Err(NO_ECHO.into()),
        }
    }

    fn rest(&self, port: &mut Port) {
        if self.how.is_slow && !cfg!(test) {
            port.rest(BETWEEN * 5);
        }
    }

    /// The next bytes of the radio. Right after a yes it shows whether the cable gives back what is said: then the
    /// yes comes first, and one byte more than was asked for.
    fn hear(&mut self, port: &mut Port, count: usize) -> Result<Option<Vec<u8>>, String> {
        let Some(mut bytes) = port.bytes(count, PATIENCE)? else {
            return Ok(None);
        };
        if self.echoes.is_none() {
            let more = match bytes[0] {
                YES => port.byte(BACK)?,
                _ => None,
            };
            if let Some(more) = more {
                bytes.remove(0);
                bytes.push(more);
            }
            self.echoes = Some(more.is_some());
        }
        Ok(Some(bytes))
    }

    fn is_paced(&self) -> bool {
        matches!(self.how.parts, Parts::Paced(_))
    }

    fn is_numbered(&self) -> bool {
        matches!(self.how.parts, Parts::Numbered(_))
    }

    /// Hears everything that a radio sends in one go. Nothing is said to it.
    fn hear_whole(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        let end = Instant::now() + WAIT;
        let mut heard = Vec::new();
        let model = self.how.model;
        while heard.len() < self.size {
            match port.byte(Duration::from_secs(1))? {
                Some(byte) => heard.push(byte),
                None if !heard.is_empty() => return Err(OTHER.into()),
                None if Instant::now() >= end => return Err(NOTHING.into()),
                None => {}
            }
            // Two bytes that mean nothing can come first.
            if heard.len() == model.len() + 2 && !heard.starts_with(model) {
                heard.drain(..2);
                if !heard.starts_with(model) {
                    return Err(OTHER.into());
                }
            }
        }
        let adds_up = match self.how.parts {
            Parts::Silent => crate::ft8000::adds_up(&heard),
            _ => crate::vx1::adds_up(&heard),
        };
        if !adds_up {
            return Err("What the radio sent did not arrive whole. Read it again".into());
        }
        self.memory = heard;
        // Beyond how it begins, nothing in it says for sure what it is.
        let mut ident = model.to_vec();
        ident.resize(HEAD, 0);
        Ok(ident)
    }

    /// Gives everything byte by byte, each with a pause, and a yes at the end. The cable must give each one back.
    fn give_silent(&self, port: &mut Port, all: &[u8]) -> Result<(), String> {
        let pause = |port: &Port, long: bool| {
            if !cfg!(test) {
                port.rest(Duration::from_millis(if long { 150 } else { 10 }));
            }
        };
        port.clear()?;
        for (place, byte) in all.iter().enumerate() {
            pause(port, place == 0);
            self.say(port, &[*byte])?;
        }
        pause(port, true);
        self.say(port, &[YES])
    }

    /// Gives everything in one go and waits for the byte that says it was taken.
    fn give_whole(&self, port: &mut Port, all: &[u8], taken: u8) -> Result<(), String> {
        let refused = || NOT_TAKEN.to_string();
        port.clear()?;
        port.send(all)?;
        let first = port.byte(TAKING)?.ok_or_else(refused)?;
        // A cable with one wire gives back what was said, and the answer comes after that.
        let more = match first == taken {
            true => port.byte(BACK)?.map(|_| 2),
            false => Some(1),
        };
        let Some(back) = more else {
            return Ok(());
        };
        port.bytes(all.len() - back, TAKING)?.ok_or_else(refused)?;
        match port.byte(TAKING)? {
            Some(answer) if answer == taken => Ok(()),
            _ => Err(refused()),
        }
    }

    /// A piece as it goes over the cable.
    fn packed(&self, at: usize, piece: &[u8]) -> Vec<u8> {
        if !self.is_numbered() {
            return piece.to_vec();
        }
        let number = self.pieces.iter().take_while(|p| p.0 <= at).count();
        let sum = piece.iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
        [&[number as u8][..], piece, &[sum]].concat()
    }

    /// The piece that begins here and ends there, taken out of what comes over the cable.
    fn unpacked(&mut self, port: &mut Port, at: usize, until: usize) -> Result<Vec<u8>, String> {
        let silent = || format!("The radio went silent at {at:04X}");
        if !self.is_numbered() {
            return self.hear(port, until - at)?.ok_or_else(silent);
        }
        let packed = port.bytes(until - at + 2, SLOW)?.ok_or_else(silent)?;
        let piece = &packed[1..packed.len() - 1];
        if packed != self.packed(at, piece) {
            return Err("What the radio sent did not arrive whole. Read it again".into());
        }
        Ok(piece.to_vec())
    }

    /// How long it may take to answer a piece.
    fn patience(&self) -> Duration {
        if self.is_numbered() { SLOW } else { PATIENCE }
    }

    /// The first bytes go again and again until it waits for them.
    fn offer(&self, port: &mut Port, first: &[u8]) -> Result<(), String> {
        for _ in 0..OFFERS {
            self.say(port, first)?;
            let patience = if self.is_numbered() { SLOW } else { OFFER };
            match port.byte(patience)? {
                Some(YES) => return Ok(()),
                Some(_) => break,
                None => {}
            }
        }
        Err(NOT_WAITING.into())
    }

    /// The piece that begins here: where it ends, and whether it is answered.
    fn piece_at(&self, at: usize) -> (usize, bool) {
        let next = self.pieces.iter().find(|p| p.0 > at);
        next.copied().unwrap_or((self.size, false))
    }
}

impl Radio for Talk {
    /// Waits until the radio begins to send. What it is stands at the beginning.
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        let (before, behind) = self.how.around();
        *self = Self::new(self.how, self.size - before - behind);
        if let Parts::Whole(_) | Parts::Silent = self.how.parts {
            return self.hear_whole(port);
        }
        let (head, _) = self.piece_at(0);
        let end = Instant::now() + WAIT;
        let mut heard: Vec<u8> = Vec::new();
        let model = self.how.model;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match port.byte(left.min(Duration::from_secs(1)))? {
                Some(byte) => heard.push(byte),
                None if heard.len() >= head => return Err(OTHER.into()),
                None if Instant::now() >= end => return Err(NOTHING.into()),
                None => continue,
            }
            let first = heard.len().saturating_sub(head);
            if heard.len() >= head && heard[first..].starts_with(model) {
                self.memory = heard.split_off(first);
                if self.is_numbered() {
                    // The sum of the first piece.
                    port.byte(PATIENCE)?;
                }
                break;
            }
            if heard.len() > 4 * head {
                return Err(OTHER.into());
            }
        }
        self.say(port, &[YES])?;
        Ok(self.memory[..HEAD.min(self.memory.len())].to_vec())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let (before, behind) = self.how.around();
        let address = address + before;
        let end = (address + count).min(self.size - behind);
        // What follows the memory comes with its last piece.
        let until = if end + behind == self.size {
            self.size
        } else {
            end
        };
        while self.memory.len() < until {
            let at = self.memory.len();
            let (until, is_answered) = self.piece_at(at);
            let block = self.unpacked(port, at, until)?;
            self.memory.extend(block);
            if is_answered {
                self.rest(port);
                self.say(port, &[YES])?;
            }
            // One wants to hear at the end that all of it came.
            if self.memory.len() == self.size && matches!(self.how.parts, Parts::Named(..)) {
                self.rest(port);
                self.say(port, &[YES])?;
            }
        }
        let is_whole = matches!(
            self.how.parts,
            Parts::Whole(_) | Parts::Silent | Parts::Named(..)
        );
        if self.memory.len() == self.size && !self.is_numbered() && !is_whole {
            let sum = self.memory[..self.size - 1].iter();
            let sum = sum.fold(0u8, |sum, b| sum.wrapping_add(*b));
            if sum != self.memory[self.size - 1] {
                return Err("What the radio sent did not arrive whole. Read it again".into());
            }
        }
        Ok(self.memory[address.min(end)..end].to_vec())
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        if !self.is_taking {
            if self.memory.len() < self.size {
                return Err("Read the radio first".into());
            }
            self.wanted = self.memory.clone();
            self.gone = 0;
            self.is_taking = true;
        }
        let (before, after) = self.how.around();
        let address = address + before;
        let mut behind = address + row.len();
        self.wanted[address..behind].copy_from_slice(row);
        if after > 0 && behind + after == self.size {
            let sum = self.wanted[..behind].iter();
            self.wanted[behind] = sum.fold(0u8, |sum, b| sum.wrapping_add(*b));
            behind = self.size;
        }
        while self.gone < self.size {
            let (next, is_answered) = self.piece_at(self.gone);
            if next > behind {
                break;
            }
            let piece = &self.packed(self.gone, &self.wanted[self.gone..next]);
            if let Parts::Whole(taken) = self.how.parts {
                self.give_whole(port, piece, taken)?;
            } else if let Parts::Silent = self.how.parts {
                self.give_silent(port, piece)?;
            } else if self.gone == 0 {
                self.offer(port, piece)?;
            } else {
                self.rest(port);
                if self.is_numbered() && !cfg!(test) {
                    port.rest(BEFORE);
                }
                self.say(port, piece)?;
                if !is_answered {
                    port.rest(if cfg!(test) { Duration::ZERO } else { BREATH });
                } else if port.byte(self.patience())? != Some(YES) {
                    return Err(format!(
                        "The radio did not take what was written at {:04X}",
                        self.gone
                    ));
                }
            }
            self.gone = next;
        }
        // It cannot be asked what it has now. Its yes counts, and where it gives none, what its display says.
        if self.gone >= self.size {
            self.memory = self.wanted.clone();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: Sixteen = FT60_ROWS;

    #[test]
    fn rows_names_and_the_sum() {
        let mut memory = vec![0; 0x6fc9];
        let mut channel = Channel {
            name: "ISS R1".into(),
            receive: 437_807_500,
            send: Some(145_990_000),
            send_tone: Tone::Ctcss(670),
            power: Power::Low,
            wide: true,
            scan: false,
            ..Default::default()
        };
        ROWS.write(&mut memory, 6, Some(&channel));
        let row = &memory[ROWS.row(6)..][..ROW];
        assert_eq!(
            row[..5],
            [USED | WRITTEN, HALF | QUARTER | 4, 0x37, 0x80, FINE | 1]
        );
        assert_eq!(row[5..9], [1, 0x45, 0x99, 2 << 6]);
        let name = [18, 28, 28, SPACE, 27, 1, 0x80, 0x80];
        assert_eq!(memory[ROWS.name(6)], name);
        assert_eq!(memory[ROWS.passed + 1], 1 << 2);
        let sum = memory[..ROWS.sum]
            .iter()
            .fold(0u8, |s, b| s.wrapping_add(*b));
        assert_eq!(memory[ROWS.sum], sum);
        assert_eq!(ROWS.channel(&memory, 6).as_ref(), Some(&channel));
        // A repeater is a distance in steps of 50 kHz.
        channel.receive = 439_325_000;
        channel.send = Some(431_725_000);
        channel.send_tone = Tone::Dcs(23, false);
        channel.receive_tone = Tone::Ctcss(885);
        channel.scan = true;
        ROWS.write(&mut memory, 6, Some(&channel));
        let row = &memory[ROWS.row(6)..][..ROW];
        assert_eq!(row[..5], [USED | BELOW, HALF | 4, 0x39, 0x32, FINE | 7]);
        assert_eq!(row[TONE..DISTANCE + 2], [2 << 6 | 8, 0, 0, 0, 152]);
        assert_eq!(memory[ROWS.passed + 1], 0);
        assert_eq!(ROWS.channel(&memory, 6).as_ref(), Some(&channel));
        // Only listening.
        channel.send = None;
        ROWS.write(&mut memory, 6, Some(&channel));
        assert_eq!(memory[ROWS.row(6)] & 0x0f, SILENCED);
        assert_eq!(ROWS.channel(&memory, 6).as_ref(), Some(&channel));
        assert!(ROWS.fits(&channel).is_ok());
        channel.send_tone = Tone::None;
        assert!(ROWS.fits(&channel).is_err());
        channel.receive_tone = Tone::None;
        channel.receive = 145_006_250;
        assert!(ROWS.fits(&channel).is_err());
        ROWS.write(&mut memory, 6, None);
        assert!(ROWS.is_free(&memory, 6));
        assert_eq!(ROWS.channel(&memory, 6), None);
    }

    #[test]
    fn rows_of_those_for_the_car() {
        let rows = FT7800_ROWS;
        let mut memory = vec![0; 0x7b49];
        let mut channel = Channel {
            name: "DB0-XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(770),
            receive_tone: Tone::Ctcss(770),
            power: Power::Low,
            wide: false,
            scan: false,
        };
        rows.write(&mut memory, 2, Some(&channel));
        let row = &memory[rows.row(2)..][..ROW];
        assert_eq!(
            row[..5],
            [USED | NARROW | BELOW, QUARTER | 1, 0x45, 0x61, FINE | 2]
        );
        assert_eq!(row[TONE..DISTANCE + 2], [3 << 6 | 4, 0, 0, 0, 12]);
        assert_eq!(memory[rows.name(2)], [13, 11, 0, 49, 33, 34, 0x80, 0x80]);
        // The first of four has the highest bits.
        assert_eq!(memory[rows.passed], 1 << 4);
        assert_eq!(rows.channel(&memory, 2).as_ref(), Some(&channel));
        // The second of its two middle powers stays when something else changes.
        memory[rows.row(2) + TONE] = 2 << 6 | 4;
        channel.power = Power::Middle;
        channel.scan = true;
        rows.write(&mut memory, 2, Some(&channel));
        assert_eq!(memory[rows.row(2) + TONE], 2 << 6 | 4);
        assert_eq!(memory[rows.passed], 0);
        // Farther away than a byte of steps it is written as a frequency.
        channel.send = Some(431_012_500);
        rows.write(&mut memory, 2, Some(&channel));
        assert_eq!(memory[rows.row(2)] & 7, WRITTEN);
        assert_eq!(rows.channel(&memory, 2).as_ref(), Some(&channel));
        assert!(rows.fits(&channel).is_ok());
        channel.receive_tone = Tone::None;
        assert!(rows.fits(&channel).is_ok());
        channel.send_tone = Tone::Dcs(23, false);
        assert!(rows.fits(&channel).is_err());
        channel.receive_tone = Tone::Ctcss(770);
        assert!(rows.fits(&channel).is_err());
    }
}
