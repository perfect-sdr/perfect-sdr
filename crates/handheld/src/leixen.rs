// SPDX-License-Identifier: MPL-2.0

//! The Leixen VV-898 for cars and those built alike.
//!
//! They are asked in frames: what is wanted, how long the rest is, the rest, and all of it folded into one byte. A
//! channel has 16 bytes, its name is in a list of its own. Which of them a radio is stands in its memory, and all say
//! the same word when they are opened. The later VV-898S has two lists of channels that take turns in the memory.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{CODES, Channel, Power, TONES, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::job::Radio;
use crate::port::Port;

const SIZE: usize = 0x2000;
const ROW: usize = 16;
const NAME: usize = 8;
const LETTERS: usize = 7;
/// Where a memory says which radio it is from, after the name of the maker.
pub(crate) const MODEL: Range<usize> = 0x0170..0x0176;
pub(crate) const MAKER: usize = 0x0168;

const RECEIVE: usize = 0;
const SEND: usize = 4;
/// The tone it waits for and its kind, then the same for the one it sends.
const HEARD: usize = 8;
const SENT: usize = 10;
/// Whether the scan passes it and whether its frequency is shown instead of its name. The later ones have the width here.
const MARKS: usize = 13;
const PASSED: u8 = 1;
const UNNAMED: u8 = 8;
const WIDE_LATER: u8 = 0x20;
/// The power, and in the first ones the width above it.
const POWER: usize = 14;
const WIDE_FIRST: u8 = 0x80;
/// A row that was never used, as the program of the maker begins it.
const FRESH: [u8; 8] = [0xff, 0x00, 0xff, 0x00, 0xff, 0xfe, 0xf0, 0xfc];
/// Tones and codes that only these have. Their lists count them in with the others.
const LOW_TONES: [u16; 8] = [560, 570, 580, 590, 600, 610, 620, 630];
const MORE_CODES: [u16; 2] = [17, 50];

/// What differs between them.
pub(crate) struct Kind {
    /// What its memory says that it is.
    pub model: &'static [u8; 6],
    rows: usize,
    names: usize,
    /// Channels before the first one, which the radio keeps for itself.
    before: usize,
    /// Whether it has three powers, and the width in another place.
    is_later: bool,
    /// Whether two lists take turns, the second one first.
    is_twin: bool,
}

const FIRST: Kind = Kind {
    model: b"LX-\x89\x85\x63",
    rows: 0x0d00,
    names: 0x19b0,
    before: 3,
    is_later: false,
    is_twin: false,
};

const JETSTREAM: Kind = Kind {
    model: b"LX-\x89\x85\x53",
    ..FIRST
};

const LATER: Kind = Kind {
    model: b"LX-\x89\x85\x75",
    is_later: true,
    ..FIRST
};

const TWIN: Kind = Kind {
    model: b"LX-\x89\x85\x85",
    rows: 0x0c00,
    names: 0x1900,
    before: 6,
    is_later: true,
    is_twin: true,
};

pub(crate) const VV898: Facts = Facts {
    maker: "Leixen",
    model: "VV-898",
    numbers: 1..200,
    letters: LETTERS,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 480_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    // The settings and what the radio is stay as they are.
    own: &[0..0x0d00],
    settings: &[],
    baud: 9600,
    piece: ROW,
    block: ROW,
    layout: &FIRST,
    speech: Speech::Leixen(&FIRST),
    has_middle: false,
    has_small_letters: true,
    also: &["LT-898UV"],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const JT270M: Facts = Facts {
    maker: "Jetstream",
    model: "JT270M",
    layout: &JETSTREAM,
    speech: Speech::Leixen(&JETSTREAM),
    also: &[],
    ..VV898
};

pub(crate) const VV898S: Facts = Facts {
    model: "VV-898S",
    layout: &LATER,
    speech: Speech::Leixen(&LATER),
    has_middle: true,
    also: &["VV-898E"],
    ..VV898
};

pub(crate) const VV898S_TWIN: Facts = Facts {
    model: "VV-898S Dual Bank",
    numbers: 1..199,
    own: &[0..0x0c00],
    layout: &TWIN,
    speech: Speech::Leixen(&TWIN),
    has_middle: true,
    also: &["VV-898E Dual Bank", "JT270MH"],
    ..VV898
};

/// Eight digits in steps of 10 Hz. `None` where nothing is written.
fn frequency(bytes: &[u8]) -> Option<u32> {
    let digits = bytes[..4].iter().flat_map(|b| [b >> 4, b & 0x0f]);
    let count = digits
        .into_iter()
        .try_fold(0u32, |sum, d| (d < 10).then_some(sum * 10 + u32::from(d)))?;
    count.checked_mul(10)
}

fn frequency_bytes(frequency: u32) -> [u8; 4] {
    let count = frequency / 10;
    let two = |place: u32| (((count / place / 10 % 10) << 4) | (count / place % 10)) as u8;
    [two(1_000_000), two(10_000), two(100), two(1)]
}

fn codes() -> Vec<u16> {
    let mut codes: Vec<u16> = CODES.iter().copied().chain(MORE_CODES).collect();
    codes.sort_unstable();
    codes.dedup();
    codes
}

/// The tone at a place of their lists, which count from one, and its kind: a tone, a code, a code turned round.
fn tone(place: u8, kind: u8) -> Tone {
    let at = usize::from(place).wrapping_sub(1);
    let tones = || LOW_TONES.iter().chain(TONES.iter()).nth(at).copied();
    let found = match kind & 3 {
        1 => tones().map(Tone::Ctcss),
        2 | 3 => codes().get(at).map(|c| Tone::Dcs(*c, kind & 3 == 3)),
        _ => None,
    };
    found.unwrap_or_default()
}

/// The place and the kind of a tone. `None` if they do not have it.
fn tone_place(tone: Tone) -> Option<(u8, u8)> {
    let (at, kind) = match tone {
        Tone::None => return Some((0xff, 0)),
        Tone::Ctcss(tone) => {
            let mut tones = LOW_TONES.iter().chain(TONES.iter());
            (tones.position(|t| *t == tone)?, 1)
        }
        Tone::Dcs(code, is_turned) => (
            codes().iter().position(|c| *c == code)?,
            2 + u8::from(is_turned),
        ),
    };
    Some((at as u8 + 1, kind))
}

impl Kind {
    /// The place of a channel in the lists of rows and names.
    fn place(&self, number: usize) -> usize {
        let place = match self.is_twin {
            true if number < 100 => 2 * number - 1,
            true => 2 * (number - 99) - 2,
            false => number - 1,
        };
        self.before + place
    }

    fn row(&self, number: usize) -> usize {
        self.rows + self.place(number) * ROW
    }

    fn name(&self, number: usize) -> Range<usize> {
        let start = self.names + self.place(number) * NAME;
        start..start + LETTERS
    }

    /// The byte and the bit that make a channel wide.
    fn wide(&self) -> (usize, u8) {
        match self.is_later {
            true => (MARKS, WIDE_LATER),
            false => (POWER, WIDE_FIRST),
        }
    }

    fn powers(&self) -> &'static [Power] {
        match self.is_later {
            true => &[Power::Low, Power::Middle, Power::High],
            false => &[Power::Low, Power::High],
        }
    }

    /// How far the power is shifted, and its bits.
    fn power(&self) -> (u8, u8) {
        if self.is_later { (6, 3) } else { (6, 1) }
    }
}

impl Layout for Kind {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = self.row(number);
        vec![row..row + ROW, self.name(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[self.row(number)..][..ROW];
        let receive = frequency(&row[RECEIVE..])?;
        let send = match row[SEND..SEND + 4] == [0xff; 4] {
            true => None,
            false => Some(frequency(&row[SEND..]).unwrap_or(receive)),
        };
        let letters = memory[self.name(number)].iter();
        let letters = letters.filter(|l| (0x20..0x7f).contains(*l));
        let name: String = letters.map(|l| char::from(*l)).collect();
        let (at, bit) = self.wide();
        let (shift, bits) = self.power();
        let powers = self.powers();
        let power = usize::from(row[POWER] >> shift & bits).min(powers.len() - 1);
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send,
            receive_tone: tone(row[HEARD], row[HEARD + 1]),
            send_tone: tone(row[SENT], row[SENT + 1]),
            power: powers[power],
            wide: row[at] & bit != 0,
            scan: row[MARKS] & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let place = self.row(number);
        let Some(channel) = channel else {
            memory[place..place + ROW].fill(0xff);
            return;
        };
        let row = &mut memory[place..place + ROW];
        if row[..4] == [0xff; 4] {
            row[8..].copy_from_slice(&FRESH);
        }
        row[RECEIVE..SEND].copy_from_slice(&frequency_bytes(channel.receive));
        let send = channel.send.map_or([0xff; 4], frequency_bytes);
        row[SEND..SEND + 4].copy_from_slice(&send);
        for (at, tone) in [(HEARD, channel.receive_tone), (SENT, channel.send_tone)] {
            if let Some((place, kind)) = tone_place(tone) {
                row[at] = place;
                row[at + 1] = row[at + 1] & !3 | kind;
            }
        }
        let (at, bit) = self.wide();
        row[at] = row[at] & !bit | if channel.wide { bit } else { 0 };
        let (shift, bits) = self.power();
        let power = self.powers().iter().rposition(|p| *p == channel.power);
        let power = power.unwrap_or(self.powers().len() - 1) as u8;
        row[POWER] = row[POWER] & !(bits << shift) | power << shift;
        row[MARKS] = row[MARKS] & !PASSED | if channel.scan { 0 } else { PASSED };
        let is_named = !channel.name.trim().is_empty();
        row[MARKS] = row[MARKS] & !UNNAMED | if is_named { 0 } else { UNNAMED };
        let name = &mut memory[self.name(number)];
        name.fill(b' ');
        for (to, letter) in name.iter_mut().zip(channel.name.bytes()) {
            *to = if (0x20..0x7f).contains(&letter) {
                letter
            } else {
                b' '
            };
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[self.row(number)..][..4] == [0xff; 4]
    }

    fn knows(&self, tone: Tone) -> bool {
        tone_place(tone).is_some()
    }
}

pub(crate) const HELLO: u8 = 0x02;
/// The word that opens it, and what it says to that.
pub(crate) struct Hello {
    pub word: &'static [u8],
    pub says: &'static [u8],
}

pub(crate) const USUAL: Hello = Hello {
    word: b"LEIXEN",
    says: b"leixen",
};
pub(crate) const YES: u8 = 0x06;
pub(crate) const NO: u8 = 0x09;
pub(crate) const READS: u8 = b'R';
pub(crate) const WRITES: u8 = b'W';
pub(crate) const END: u8 = 0x64;
const END_WITH: &[u8] = &[0x6f];
const TRIES: usize = 3;
const PATIENCE: Duration = Duration::from_secs(1);
const REST: Duration = Duration::from_millis(500);
const SILENT: &str = "The radio does not answer. Switch it on and push the plug in until it clicks";

/// What is wanted, how long the rest is, the rest, and all of it folded into one byte.
pub(crate) fn frame(kind: u8, rest: &[u8]) -> Vec<u8> {
    let mut frame = [&[kind, rest.len() as u8], rest].concat();
    frame.push(frame.iter().fold(0, |all, b| all ^ b));
    frame
}

pub(crate) struct Talk {
    hello: &'static Hello,
    /// Which Leixen it is, if it is one. Others only talk like them.
    how: Option<&'static Kind>,
    is_open: bool,
    /// Whether it is read or written since it was opened.
    does: Option<u8>,
}

impl Talk {
    pub(crate) fn new(how: &'static Kind) -> Self {
        Self {
            hello: &USUAL,
            how: Some(how),
            is_open: false,
            does: None,
        }
    }

    pub(crate) fn like(hello: &'static Hello) -> Self {
        Self {
            hello,
            how: None,
            is_open: false,
            does: None,
        }
    }

    /// Says yes and hears whether the radio does too.
    fn agrees(port: &mut Port) -> Result<bool, String> {
        let yes = frame(YES, &[]);
        port.send(&yes)?;
        Ok(port.bytes(yes.len(), PATIENCE)?.as_ref() == Some(&yes))
    }

    fn close(&mut self, port: &mut Port) -> Result<(), String> {
        self.does = None;
        if std::mem::take(&mut self.is_open) {
            port.send(&frame(END, END_WITH))?;
            // It says something about itself, which nobody needs.
            port.bytes(8, PATIENCE)?;
        }
        Ok(())
    }

    fn open(&self, port: &mut Port) -> Result<bool, String> {
        let Hello { word, says } = self.hello;
        for attempt in 0..TRIES {
            if attempt > 0 {
                port.rest(REST);
            }
            port.clear()?;
            port.send(&frame(HELLO, word))?;
            let Some(answer) = port.bytes(says.len() + 3, PATIENCE)? else {
                continue;
            };
            let said = &answer[2..2 + says.len()];
            if answer[0] == YES && said.eq_ignore_ascii_case(says) && Self::agrees(port)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Opens it once more if it does something else than before.
    fn turn_to(&mut self, port: &mut Port, does: u8) -> Result<(), String> {
        if self.does != Some(does) || !self.is_open {
            self.greet(port)?;
            self.does = Some(does);
        }
        Ok(())
    }

    /// Tells which kind to choose if the memory is of another one.
    fn check(&self, said: &[u8]) -> Result<(), String> {
        if self.how.is_none_or(|how| said == how.model) {
            return Ok(());
        }
        let other = Family::ALL
            .iter()
            .map(|f| f.facts())
            .find(|f| matches!(f.speech, Speech::Leixen(kind) if kind.model == said));
        let kind = match other {
            Some(facts) => format!("the kind \"{} {}\"", facts.maker, facts.model),
            None => "another kind".into(),
        };
        Err(format!(
            "This radio is built in another way than the chosen kind. Choose {kind} and read it again. Nothing was written"
        ))
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.close(port)?;
        if !self.open(port)? {
            return Err(SILENT.into());
        }
        self.is_open = true;
        Ok(self.hello.says.to_vec())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        self.turn_to(port, READS)?;
        let [high, low] = (address as u16).to_be_bytes();
        port.send(&frame(READS, &[high, low, count as u8]))?;
        let silent = || format!("The radio went silent at {address:04X}");
        let head = port.bytes(3, PATIENCE)?.ok_or_else(silent)?;
        if head == frame(NO, &[]) {
            return Err(format!(
                "The radio does not give what it has at {address:04X}"
            ));
        }
        // The rest of the address, what was asked for, and the byte that all is folded into.
        let rest = port.bytes(1 + count + 1, PATIENCE)?.ok_or_else(silent)?;
        if usize::from(head[1]) != count + 2 || [head[2], rest[0]] != [high, low] {
            return Err(silent());
        }
        let piece = rest[1..1 + count].to_vec();
        if address <= MODEL.start && MODEL.end <= address + count {
            self.check(&piece[MODEL.start - address..MODEL.end - address])?;
        }
        Ok(piece)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        self.turn_to(port, WRITES)?;
        let [high, low] = (address as u16).to_be_bytes();
        port.send(&frame(WRITES, &[&[high, low], row].concat()))?;
        match Self::agrees(port)? {
            true => Ok(()),
            false => Err(format!(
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
    fn rows_of_the_kinds() {
        let mut memory = vec![0xff; SIZE];
        let mut channel = Channel {
            name: "Db0xy".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            receive_tone: Tone::Dcs(23, true),
            power: Power::High,
            wide: true,
            scan: false,
        };
        FIRST.write(&mut memory, 1, Some(&channel));
        // Three channels of its own come first.
        let row = &memory[0x0d30..][..ROW];
        assert_eq!(row[..8], [0x14, 0x56, 0x12, 0x50, 0x14, 0x50, 0x12, 0x50]);
        // The tones count from one, with eight low ones first, the codes with one more before 023.
        assert_eq!(row[8..], [2, 3, 17, 1, 0xff, 0xf7, 0xf0, 0xfc]);
        assert_eq!(&memory[0x19b0 + 3 * NAME..][..NAME], b"Db0xy  \xff");
        assert_eq!(FIRST.channel(&memory, 1).as_ref(), Some(&channel));
        // The later ones have a power in the middle and the width elsewhere.
        channel.power = Power::Middle;
        channel.wide = false;
        channel.send = None;
        channel.name = String::new();
        channel.scan = true;
        LATER.write(&mut memory, 1, Some(&channel));
        let row = &memory[0x0d30..][..ROW];
        assert_eq!(row[SEND..HEARD], [0xff; 4]);
        assert_eq!((row[MARKS], row[POWER]), (0xde, 0x70));
        assert_eq!(LATER.channel(&memory, 1).as_ref(), Some(&channel));
        LATER.write(&mut memory, 1, None);
        assert!(LATER.is_free(&memory, 1));
        // Two lists take turns, the second one first.
        TWIN.write(&mut memory, 1, Some(&channel));
        TWIN.write(&mut memory, 100, Some(&channel));
        assert!(!TWIN.is_free(&memory, 1) && !TWIN.is_free(&memory, 100));
        assert_eq!(memory[0x0c00 + 7 * ROW], 0x14);
        assert_eq!(memory[0x0c00 + 6 * ROW], 0x14);
        assert_eq!(memory[0x0c00 + 8 * ROW], 0xff);
        assert!(!FIRST.knows(Tone::Ctcss(555)) && FIRST.knows(Tone::Dcs(645, false)));
    }
}
