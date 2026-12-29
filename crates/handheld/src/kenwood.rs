// SPDX-License-Identifier: MPL-2.0

//! The Kenwood TM-D710, TM-V71, TH-D72, TH-K2 and TM-271, which are asked for one channel at a time in lines of text.
//!
//! They have no memory that could be copied. What is kept here instead is a row for each channel with the line the
//! radio answers, a list of numbers between commas, and the name behind it. A row of zeros is a channel that is not
//! there. A file of them is our own and no other program reads it.
//!
//! The TH-F6 and TH-F7 are older and have other words for the same. A frequency to send on that is far away is asked
//! for by itself there, and is kept behind the numbers of the channel, after a semicolon.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::job::Radio;
use crate::kenwood_old::Old;
use crate::port::Port;

pub(crate) const ROW: usize = 96;
/// The numbers of a channel as text, then its name.
pub(crate) const NAME: usize = 80;
const NUMBERS: Range<usize> = 0..1000;
const SIZE: usize = 1000 * ROW;
/// The small ones have half as many channels while they show names, which is how they come.
const SMALL: usize = 100;
const SMALLEST: usize = 50;
const OLDER: usize = 400;
pub(crate) const CAPITALS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-/";
/// Tones that these do not have. Their list counts the others.
const LEFT_OUT: [u16; 8] = [1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995];
/// The places of 5 and 6.25 kHz in the list of steps.
const STEPS: &[(u32, &str)] = &[(5000, "0"), (6250, "1")];
const NARROW: &str = "1";
const ABOVE: &str = "1";
const BELOW: &str = "2";

/// What differs between them.
pub(crate) struct Lines {
    /// What it answers when it is asked what it is.
    pub said: &'static str,
    /// The places of the numbers in a line, counted behind the number of the channel.
    places: Places,
    /// How many numbers a line has.
    count: usize,
    /// How many digits the number of a channel has.
    digits: usize,
    /// The steps that a frequency must fit, and what is written for each. Empty if the radio finds it by itself.
    steps: &'static [(u32, &'static str)],
    /// The letters of a name. Empty if there are all.
    letters: &'static [u8],
    /// How many digits a frequency has, and the distance to the one to send on.
    widths: (usize, usize),
    has_narrow: bool,
    /// The oldest ones, which have other lines.
    pub(crate) old: Option<&'static Old>,
}

/// One of the oldest ones.
pub(crate) const fn old(said: &'static str, old: &'static Old, letters: &'static [u8]) -> Lines {
    Lines {
        said,
        letters,
        has_narrow: false,
        old: Some(old),
        ..D710
    }
}

/// Stands between the numbers of a channel and a frequency to send on that was asked for by itself.
pub(crate) const APART: char = ';';

struct Places {
    tone: usize,
    offset: usize,
    /// A frequency to send on that is far away. The small ones always have zero there, and the older ones are asked
    /// for it by itself.
    send: Option<usize>,
    passed: usize,
}

/// The first numbers are in the same places in all of them.
const RECEIVE: usize = 0;
const STEP: usize = 1;
const WAY: usize = 2;
/// Three that say which tones count: one that is sent, one in both directions, a code.
const COUNTS: usize = 4;

impl Places {
    fn code(&self) -> usize {
        self.tone + 2
    }

    fn mode(&self) -> usize {
        self.offset + 1
    }
}

const D710: Lines = Lines {
    said: "TM-D710",
    places: Places {
        tone: 7,
        offset: 10,
        send: Some(12),
        passed: 14,
    },
    count: 15,
    digits: 3,
    steps: STEPS,
    letters: &[],
    widths: (10, 8),
    has_narrow: true,
    old: None,
};

const V71: Lines = Lines {
    said: "TM-V71",
    ..D710
};

const D72: Lines = Lines {
    said: "TH-D72",
    places: Places {
        tone: 8,
        offset: 12,
        send: Some(14),
        passed: 16,
    },
    count: 17,
    ..D710
};

pub(crate) const TMD710: Facts = Facts {
    maker: "Kenwood",
    model: "TM-D710",
    numbers: NUMBERS,
    letters: 8,
    bands: &[(118_000_000, 524_000_000), (800_000_000, 1_300_000_000)],
    is_coarse: true,
    has_power: false,
    can_only_listen: false,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: ROW,
    block: ROW,
    layout: &D710,
    speech: Speech::Lines(&D710),
    has_middle: false,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const TMV71: Facts = Facts {
    model: "TM-V71",
    layout: &V71,
    speech: Speech::Lines(&V71),
    has_small_letters: false,
    ..TMD710
};

pub(crate) const THD72: Facts = Facts {
    model: "TH-D72",
    layout: &D72,
    speech: Speech::Lines(&D72),
    ..TMD710
};

const K2: Lines = Lines {
    said: "TH-K2",
    places: Places {
        tone: 7,
        offset: 10,
        send: Some(13),
        passed: 15,
    },
    count: 16,
    digits: 2,
    steps: &[],
    letters: CAPITALS,
    ..D710
};

const M271: Lines = Lines {
    said: "TM-271",
    digits: 3,
    ..K2
};

const M281: Lines = Lines {
    said: "TM-281",
    ..M271
};

const M471: Lines = Lines {
    said: "TM-471",
    ..M271
};

pub(crate) const THK2: Facts = Facts {
    model: "TH-K2",
    numbers: 0..SMALLEST,
    letters: 6,
    bands: &[(136_000_000, 174_000_000)],
    size: SMALLEST * ROW,
    read: &[0..SMALLEST * ROW],
    layout: &K2,
    speech: Speech::Lines(&K2),
    has_small_letters: false,
    ..TMD710
};

pub(crate) const TM271: Facts = Facts {
    model: "TM-271",
    numbers: 0..SMALL,
    bands: &[(137_000_000, 174_000_000)],
    size: SMALL * ROW,
    read: &[0..SMALL * ROW],
    layout: &M271,
    speech: Speech::Lines(&M271),
    ..THK2
};

pub(crate) const TM281: Facts = Facts {
    model: "TM-281",
    layout: &M281,
    speech: Speech::Lines(&M281),
    ..TM271
};

pub(crate) const TM471: Facts = Facts {
    model: "TM-471",
    bands: &[(444_000_000, 480_000_000)],
    layout: &M471,
    speech: Speech::Lines(&M471),
    ..TM271
};

const F6: Lines = Lines {
    said: "TH-F6",
    places: Places {
        tone: 7,
        offset: 10,
        send: None,
        passed: 12,
    },
    count: 13,
    widths: (11, 9),
    has_narrow: false,
    ..D710
};

const F7: Lines = Lines {
    said: "TH-F7",
    ..F6
};

pub(crate) const THF6: Facts = Facts {
    model: "TH-F6",
    numbers: 0..OLDER,
    bands: &[(100_000, 1_300_000_000)],
    size: OLDER * ROW,
    read: &[0..OLDER * ROW],
    layout: &F6,
    speech: Speech::Lines(&F6),
    ..TMD710
};

pub(crate) const THF7: Facts = Facts {
    model: "TH-F7",
    layout: &F7,
    speech: Speech::Lines(&F7),
    ..THF6
};

pub(crate) fn tones() -> impl Iterator<Item = u16> {
    TONES.iter().copied().filter(|t| !LEFT_OUT.contains(t))
}

/// The text in a part of a row, up to the first zero.
pub(crate) fn text(bytes: &[u8]) -> &str {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    std::str::from_utf8(&bytes[..end]).unwrap_or_default()
}

/// The numbers of a channel, and what was asked for by itself.
pub(crate) fn apart(numbers: &str) -> (&str, Option<&str>) {
    match numbers.split_once(APART) {
        Some((numbers, apart)) => (numbers, Some(apart)),
        None => (numbers, None),
    }
}

/// A row from the numbers of a channel and its name.
pub(crate) fn row(numbers: &str, name: &str) -> [u8; ROW] {
    let mut row = [0; ROW];
    for (to, from) in row[..NAME].iter_mut().zip(numbers.bytes()) {
        *to = from;
    }
    for (to, from) in row[NAME..].iter_mut().zip(name.bytes()) {
        *to = from;
    }
    row
}

impl Lines {
    fn at(&self, number: usize) -> usize {
        number.saturating_sub(self.old.map_or(0, Old::first)) * ROW
    }

    /// A channel that is new: 12.5 kHz steps or less do not matter until a frequency is set.
    fn fresh(&self) -> Vec<String> {
        let mut numbers = vec!["0".to_string(); self.count];
        numbers[RECEIVE] = "0".repeat(self.widths.0);
        numbers[self.places.tone] = "08".into();
        numbers[self.places.tone + 1] = "08".into();
        numbers[self.places.code()] = "000".into();
        numbers[self.places.offset] = "0".repeat(self.widths.1);
        if let Some(send) = self.places.send {
            numbers[send] = "0".repeat(10);
        }
        numbers
    }
}

impl Layout for Lines {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let at = self.at(number);
        vec![at..at + ROW]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[self.at(number)..][..ROW];
        if let Some(old) = self.old {
            return old.channel(row);
        }
        let (numbers, apart) = apart(text(&row[..NAME]));
        let numbers: Vec<&str> = numbers.split(',').collect();
        if numbers.len() < self.count {
            return None;
        }
        let places = &self.places;
        let count = |at: usize| numbers[at].parse::<u32>().ok();
        let receive = count(RECEIVE).filter(|f| *f > 0)?;
        let offset = count(places.offset)?;
        let far = match places.send {
            Some(at) => count(at)?,
            None => apart.and_then(|a| a.parse().ok()).unwrap_or(0),
        };
        let send = match (far, numbers[WAY]) {
            (0, ABOVE) => receive.checked_add(offset)?,
            (0, BELOW) => receive.checked_sub(offset)?,
            (0, _) => receive,
            (send, _) => send,
        };
        let tone = |at: usize| {
            let tone = count(at).and_then(|t| tones().nth(t as usize));
            tone.map_or(Tone::None, Tone::Ctcss)
        };
        let is_on = |at: usize| numbers[COUNTS + at] != "0";
        let (send_tone, receive_tone) = match () {
            () if is_on(0) => (tone(places.tone), Tone::None),
            () if is_on(1) => (tone(places.tone + 1), tone(places.tone + 1)),
            () if is_on(2) => {
                let code = Tone::at(2, count(places.code())? as u8);
                (code, code)
            }
            () => (Tone::None, Tone::None),
        };
        Some(Channel {
            name: text(&row[NAME..]).trim_end().into(),
            receive,
            send: Some(send),
            receive_tone,
            send_tone,
            power: Power::High,
            wide: !self.has_narrow || numbers[places.mode()] != NARROW,
            scan: numbers[places.passed] == "0",
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let at = self.at(number);
        let Some(channel) = channel else {
            memory[at..at + ROW].fill(0);
            return;
        };
        if let Some(old) = self.old {
            return old.write(&mut memory[at..at + ROW], channel);
        }
        let (old, _) = apart(text(&memory[at..at + NAME]));
        let mut numbers: Vec<String> = old.split(',').map(str::to_owned).collect();
        if numbers.len() < self.count {
            numbers = self.fresh();
        }
        let places = &self.places;
        let (wide, narrow) = self.widths;
        numbers[RECEIVE] = format!("{:0wide$}", channel.receive);
        let step = self
            .steps
            .iter()
            .find(|(step, _)| channel.receive.is_multiple_of(*step));
        if let Some((_, step)) = step {
            numbers[STEP] = (*step).into();
        }
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        // A distance has eight digits. What is further away is written as it is.
        let (way, offset, written) = match far {
            0 => ("0", 0, 0),
            _ if far < 100_000_000 && send > channel.receive => (ABOVE, far, 0),
            _ if far < 100_000_000 => (BELOW, far, 0),
            _ => ("0", 0, send),
        };
        numbers[WAY] = way.into();
        numbers[places.offset] = format!("{offset:0narrow$}");
        if let Some(send) = places.send {
            numbers[send] = format!("{written:010}");
        }
        let counts = match (channel.send_tone, channel.receive_tone) {
            (Tone::None, _) => [false; 3],
            (Tone::Dcs(..), _) => [false, false, true],
            (_, Tone::None) => [true, false, false],
            _ => [false, true, false],
        };
        for (at, is_on) in counts.into_iter().enumerate() {
            numbers[COUNTS + at] = u8::from(is_on).to_string();
        }
        match channel.send_tone {
            Tone::Ctcss(tone) => {
                let place = tones().position(|t| t == tone).unwrap_or(8);
                let at = places.tone + usize::from(counts[1]);
                numbers[at] = format!("{place:02}");
            }
            tone => {
                if let Ok((2, place)) = tone.place() {
                    numbers[places.code()] = format!("{place:03}");
                }
            }
        }
        let mode = &mut numbers[places.mode()];
        if self.has_narrow && channel.wide == (mode == NARROW) {
            *mode = if channel.wide { "0" } else { NARROW }.into();
        }
        numbers[places.passed] = u8::from(!channel.scan).to_string();
        let name: String = channel.name.chars().filter(|l| *l != ',').collect();
        let mut numbers = numbers.join(",");
        if places.send.is_none() && written > 0 {
            numbers = format!("{numbers}{APART}{written:011}");
        }
        let new = row(&numbers, name.trim_end());
        memory[at..at + ROW].copy_from_slice(&new);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[self.at(number)] == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        if let Some(old) = self.old {
            return old.knows(tone);
        }
        match tone {
            Tone::Ctcss(tone) => tones().any(|t| t == tone),
            Tone::Dcs(_, is_turned) => !is_turned,
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        if !self.has_narrow && !channel.wide {
            return Err("The radio has no narrow channels".into());
        }
        let all = [Some(channel.receive), channel.send];
        let finest = if self.steps.is_empty() { 2500 } else { 5000 };
        let is_on_step = |f: &u32| f.is_multiple_of(finest) || f.is_multiple_of(6250);
        if !all.iter().flatten().all(is_on_step) {
            let problem = match finest {
                5000 => "The radio only has frequencies in steps of 5 and 6.25 kHz",
                _ => "The radio only has frequencies in steps of 2.5 and 6.25 kHz",
            };
            return Err(problem.into());
        }
        let problem = match (channel.send_tone, channel.receive_tone) {
            (Tone::Dcs(..), Tone::None) => "The radio cannot send a code without waiting for it",
            (_, Tone::None) => return Ok(()),
            (Tone::None, _) => "The radio cannot wait for a tone or a code that it does not send",
            (send, receive) if send != receive => {
                "The radio has one tone or one code for a channel, the same in both directions"
            }
            _ => return Ok(()),
        };
        Err(problem.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        self.letters
    }

    fn takes(&self, number: usize, channel: &Channel) -> Result<(), String> {
        self.old.map_or(Ok(()), |old| old.takes(number, channel))
    }

    fn behind(&self, receive: u32) -> usize {
        self.old.map_or(0, |old| old.behind(receive))
    }
}

pub(crate) const END: u8 = b'\r';
/// What it answers when it does not have or take something, and when it does not understand.
pub(crate) const NO: &str = "N";
pub(crate) const WHAT: &str = "?";
/// The speeds that can be set on the radio, the usual one first.
const SPEEDS: [u32; 5] = [9600, 57600, 38400, 19200, 4800];
const PATIENCE: Duration = Duration::from_secs(1);
const SHORT: Duration = Duration::from_millis(300);
/// The radio needs a moment between the numbers of a channel and its name.
const BETWEEN: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 500 });
const SILENT: &str =
    "The radio does not answer. Switch it on and look at the plug of the cable on both ends";

pub(crate) struct Talk {
    how: &'static Lines,
}

impl Talk {
    pub(crate) fn new(how: &'static Lines) -> Self {
        Self { how }
    }

    /// The line that the radio answers. `None` if it stays silent.
    pub(crate) fn ask(
        port: &mut Port,
        words: &str,
        patience: Duration,
    ) -> Result<Option<String>, String> {
        port.send(&[words.as_bytes(), &[END]].concat())?;
        let mut line = Vec::new();
        loop {
            match port.byte(patience)? {
                Some(END) => break,
                Some(byte) if line.len() < 2 * ROW => line.push(byte),
                _ => return Ok(None),
            }
        }
        Ok(Some(String::from_utf8_lossy(&line).trim().to_owned()))
    }

    /// What stands behind the number of the channel in an answer. `None` if it has none there. The older ones say
    /// their word and a number once more before it, which is cut off before.
    fn rest(answer: &str, number: usize, is_cut: bool) -> Option<&str> {
        let rest = match is_cut {
            true => answer,
            false => answer.split_once(' ')?.1,
        };
        let (said, rest) = rest.split_once(',')?;
        (said.trim().parse() == Ok(number)).then_some(rest)
    }
}

impl Radio for Talk {
    /// Finds the speed that is set on the radio, and hears what it is.
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        let mut said = None;
        for speed in SPEEDS {
            port.speed(speed)?;
            // Whatever was typed before is ended, and what the radio says to that is thrown away.
            Self::ask(port, "", SHORT)?;
            port.clear()?;
            let answer = Self::ask(port, "ID", SHORT)?;
            if let Some((_, name)) = answer.as_deref().and_then(|a| a.split_once(' ')) {
                said = Some(name.trim().to_owned());
                break;
            }
        }
        let said = said.ok_or(SILENT)?;
        // A later one of the same kind has a letter more. One with a digit more is another radio.
        let is_like = |name: &str| {
            let more = said.strip_prefix(name).and_then(|m| m.chars().next());
            said.starts_with(name) && !more.is_some_and(|m| m.is_ascii_digit())
        };
        if !is_like(self.how.said) {
            let other = Family::ALL
                .iter()
                .map(|f| f.facts())
                .find(|f| matches!(f.speech, Speech::Lines(how) if is_like(how.said)));
            let kind = match other {
                Some(facts) => format!("the kind \"{} {}\"", facts.maker, facts.model),
                None => "its kind".into(),
            };
            return Err(format!(
                "This radio says that it is \"{said}\". Choose {kind} and read it again. Nothing was written"
            ));
        }
        // It shall not speak by itself while it is asked.
        Self::ask(port, "AI 0", SHORT)?;
        Ok(said.into_bytes())
    }

    fn piece(&mut self, port: &mut Port, address: usize, _: usize) -> Result<Vec<u8>, String> {
        let number = address / ROW;
        if let Some(old) = self.how.old {
            return old.piece(port, number);
        }
        let digits = self.how.digits;
        let is_older = self.how.places.send.is_none();
        let silent = || format!("The radio went silent at channel {number}");
        let mut ask = |words: String| Self::ask(port, &words, PATIENCE)?.ok_or_else(silent);
        let answer = ask(match is_older {
            true => format!("MR 0,{number:03}"),
            false => format!("ME {number:0digits$}"),
        })?;
        let answer = answer.strip_prefix("MR 0,").map_or(answer.as_str(), |a| a);
        let Some(numbers) = Self::rest(answer, number, is_older) else {
            return Ok(vec![0; ROW]);
        };
        let name = ask(match is_older {
            true => format!("MNA {number:03}"),
            false => format!("MN {number:0digits$}"),
        })?;
        let name = Self::rest(&name, number, false).unwrap_or_default();
        if !is_older {
            return Ok(row(numbers, name).to_vec());
        }
        // The one to send on, if it is far away. The answer has it first and a zero behind.
        let far = ask(format!("MR 1,{number:03}"))?;
        let far = far.strip_prefix("MR 1,").map_or(far.as_str(), |a| a);
        let far = Self::rest(far, number, true).and_then(|f| f.split(',').next());
        let numbers = match far.and_then(|f| f.trim().parse::<u32>().ok()) {
            Some(far) if far > 0 => format!("{numbers}{APART}{far:011}"),
            _ => numbers.to_owned(),
        };
        Ok(row(&numbers, name).to_vec())
    }

    fn write(&mut self, port: &mut Port, address: usize, new: &[u8]) -> Result<(), String> {
        let number = address / ROW;
        if let Some(old) = self.how.old {
            return old.send(port, number, new);
        }
        let digits = self.how.digits;
        let is_older = self.how.places.send.is_none();
        let refused = || format!("The radio did not take channel {number}");
        let is_taken = |answer: &Option<String>| matches!(answer.as_deref(), Some(answer) if answer != NO && answer != WHAT);
        let (numbers, far) = apart(text(&new[..NAME]));
        let words = match (is_older, numbers.is_empty()) {
            (true, true) => format!("MW 0,{number:03}"),
            (true, false) => format!("MW 0,{number:03},{numbers}"),
            (false, _) => format!("ME {number:0digits$},{numbers}"),
        };
        if !is_taken(&Self::ask(port, &words, PATIENCE)?) {
            return Err(refused());
        }
        if numbers.is_empty() {
            return Ok(());
        }
        port.rest(BETWEEN);
        let name = text(&new[NAME..]);
        let words = match is_older {
            true => format!("MNA {number:03},{name}"),
            false => format!("MN {number:0digits$},{name}"),
        };
        match Self::ask(port, &words, PATIENCE)? {
            answer @ Some(_) if is_taken(&answer) => {}
            // A small one that is set to twice as many channels has no names.
            Some(_) if name.is_empty() => {}
            Some(_) => {
                return Err(format!(
                    "The radio did not take the name of channel {number}. If it is set to more channels without names, leave the names empty"
                ));
            }
            None => return Err(refused()),
        }
        let Some(far) = far else {
            return Ok(());
        };
        let words = format!("MW 1,{number:03},{far},0");
        match is_taken(&Self::ask(port, &words, PATIENCE)?) {
            true => Ok(()),
            false => Err(refused()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_both_shapes() {
        let mut memory = vec![0; SIZE];
        let mut channel = Channel {
            name: "Db0xy".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: false,
            scan: false,
            ..Default::default()
        };
        D710.write(&mut memory, 5, Some(&channel));
        let row = &memory[5 * ROW..][..ROW];
        assert_eq!(
            text(&row[..NAME]),
            "0145612500,1,2,0,1,0,0,08,08,000,00600000,1,0000000000,0,1"
        );
        assert_eq!(text(&row[NAME..]), "Db0xy");
        assert_eq!(D710.channel(&memory, 5).as_ref(), Some(&channel));
        // A tone in both directions is the second of the two, and the list skips some.
        channel.send_tone = Tone::Ctcss(1622);
        channel.receive_tone = Tone::Ctcss(1622);
        channel.send = Some(439_000_000);
        channel.wide = true;
        channel.scan = true;
        D72.write(&mut memory, 5, Some(&channel));
        let row = &memory[5 * ROW..][..ROW];
        assert_eq!(
            text(&row[..NAME]),
            "0145612500,1,0,0,0,1,0,0,08,26,000,0,00000000,0,0439000000,0,0"
        );
        assert_eq!(D72.channel(&memory, 5).as_ref(), Some(&channel));
        channel.receive_tone = Tone::Ctcss(885);
        assert!(D72.fits(&channel).is_err());
        assert!(!D72.knows(Tone::Ctcss(1598)));
        // The small ones leave the step to the radio and have a number more before the last.
        channel.receive_tone = Tone::Ctcss(1622);
        channel.send = Some(145_012_500);
        channel.name = "DB0XY".into();
        K2.write(&mut memory, 7, Some(&channel));
        assert_eq!(
            text(&memory[7 * ROW..][..NAME]),
            "0145612500,0,2,0,0,1,0,08,26,000,00600000,0,0,0000000000,0,0"
        );
        assert_eq!(K2.channel(&memory, 7).as_ref(), Some(&channel));
        // The older ones keep a far frequency to send on behind the rest.
        channel.send = Some(435_000_000);
        channel.name = "Db0xy".into();
        F6.write(&mut memory, 9, Some(&channel));
        assert_eq!(
            text(&memory[9 * ROW..][..NAME]),
            "00145612500,1,0,0,0,1,0,08,26,000,000000000,0,0;00435000000"
        );
        assert_eq!(F6.channel(&memory, 9).as_ref(), Some(&channel));
        channel.wide = false;
        assert!(F6.fits(&channel).is_err());
        D72.write(&mut memory, 5, None);
        assert!(D72.is_free(&memory, 5));
    }
}
