// SPDX-License-Identifier: MPL-2.0

//! The Kenwood TM-D710, TM-V71 and TH-D72, which are asked for one channel at a time in lines of text.
//!
//! They have no memory that could be copied. What is kept here instead is a row for each channel with the line the
//! radio answers, a list of numbers between commas, and the name behind it. A row of zeros is a channel that is not
//! there. A file of them is our own and no other program reads it.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, TONES, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::job::Radio;
use crate::port::Port;

pub(crate) const ROW: usize = 96;
/// The numbers of a channel as text, then its name.
pub(crate) const NAME: usize = 80;
const NUMBERS: Range<usize> = 0..1000;
const SIZE: usize = 1000 * ROW;
/// Tones that these do not have. Their list counts the others.
const LEFT_OUT: [u16; 8] = [1598, 1655, 1713, 1773, 1835, 1899, 1966, 1995];
/// The places of 5 and 6.25 kHz in the list of steps.
const STEPS: [(u32, &str); 2] = [(5000, "0"), (6250, "1")];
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
}

struct Places {
    tone: usize,
    offset: usize,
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

    fn send(&self) -> usize {
        self.offset + 2
    }

    fn passed(&self) -> usize {
        self.offset + 4
    }
}

const D710: Lines = Lines {
    said: "TM-D710",
    places: Places {
        tone: 7,
        offset: 10,
    },
    count: 15,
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
    },
    count: 17,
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

fn tones() -> impl Iterator<Item = u16> {
    TONES.iter().copied().filter(|t| !LEFT_OUT.contains(t))
}

/// The text in a part of a row, up to the first zero.
pub(crate) fn text(bytes: &[u8]) -> &str {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    std::str::from_utf8(&bytes[..end]).unwrap_or_default()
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
    fn at(number: usize) -> usize {
        number * ROW
    }

    /// A channel that is new: 12.5 kHz steps or less do not matter until a frequency is set.
    fn fresh(&self) -> Vec<String> {
        let mut numbers = vec!["0".to_string(); self.count];
        numbers[RECEIVE] = format!("{:010}", 0);
        numbers[self.places.tone] = "08".into();
        numbers[self.places.tone + 1] = "08".into();
        numbers[self.places.code()] = "000".into();
        numbers[self.places.offset] = format!("{:08}", 0);
        numbers[self.places.send()] = format!("{:010}", 0);
        numbers
    }
}

impl Layout for Lines {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let at = Self::at(number);
        vec![at..at + ROW]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[Self::at(number)..][..ROW];
        let numbers: Vec<&str> = text(&row[..NAME]).split(',').collect();
        if numbers.len() < self.count {
            return None;
        }
        let places = &self.places;
        let count = |at: usize| numbers[at].parse::<u32>().ok();
        let receive = count(RECEIVE).filter(|f| *f > 0)?;
        let offset = count(places.offset)?;
        let send = match (count(places.send())?, numbers[WAY]) {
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
            wide: numbers[places.mode()] != NARROW,
            scan: numbers[places.passed()] == "0",
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let at = Self::at(number);
        let Some(channel) = channel else {
            memory[at..at + ROW].fill(0);
            return;
        };
        let old = text(&memory[at..at + NAME]);
        let mut numbers: Vec<String> = old.split(',').map(str::to_owned).collect();
        if numbers.len() < self.count {
            numbers = self.fresh();
        }
        let places = &self.places;
        numbers[RECEIVE] = format!("{:010}", channel.receive);
        let step = STEPS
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
        numbers[places.offset] = format!("{offset:08}");
        numbers[places.send()] = format!("{written:010}");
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
        if channel.wide == (mode == NARROW) {
            *mode = if channel.wide { "0" } else { NARROW }.into();
        }
        numbers[places.passed()] = u8::from(!channel.scan).to_string();
        let name: String = channel.name.chars().filter(|l| *l != ',').collect();
        let new = row(&numbers.join(","), name.trim_end());
        memory[at..at + ROW].copy_from_slice(&new);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::at(number)] == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Ctcss(tone) => tones().any(|t| t == tone),
            Tone::Dcs(_, is_turned) => !is_turned,
            Tone::None => true,
        }
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let all = [Some(channel.receive), channel.send];
        let is_on_step = |f: &u32| f.is_multiple_of(5000) || f.is_multiple_of(6250);
        if !all.iter().flatten().all(is_on_step) {
            return Err("The radio only has frequencies in steps of 5 and 6.25 kHz".into());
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
    fn ask(port: &mut Port, words: &str, patience: Duration) -> Result<Option<String>, String> {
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

    /// What stands behind the number of the channel in an answer. `None` if it has none there.
    fn rest(answer: &str, number: usize) -> Option<&str> {
        let (_, rest) = answer.split_once(' ')?;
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
        // A later one of the same kind has a letter more.
        if !said.starts_with(self.how.said) {
            let other = Family::ALL
                .iter()
                .map(|f| f.facts())
                .find(|f| matches!(f.speech, Speech::Lines(how) if said.starts_with(how.said)));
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
        let silent = || format!("The radio went silent at channel {number}");
        let answer = Self::ask(port, &format!("ME {number:03}"), PATIENCE)?.ok_or_else(silent)?;
        let Some(numbers) = Self::rest(&answer, number) else {
            return Ok(vec![0; ROW]);
        };
        let name = Self::ask(port, &format!("MN {number:03}"), PATIENCE)?.ok_or_else(silent)?;
        let name = Self::rest(&name, number).unwrap_or_default();
        Ok(row(numbers, name).to_vec())
    }

    fn write(&mut self, port: &mut Port, address: usize, new: &[u8]) -> Result<(), String> {
        let number = address / ROW;
        let refused = || format!("The radio did not take channel {number}");
        let numbers = text(&new[..NAME]);
        let words = format!("ME {number:03},{numbers}");
        let answer = Self::ask(port, &words, PATIENCE)?.ok_or_else(refused)?;
        if answer == NO || answer == WHAT {
            return Err(refused());
        }
        if numbers.is_empty() {
            return Ok(());
        }
        port.rest(BETWEEN);
        let words = format!("MN {number:03},{}", text(&new[NAME..]));
        match Self::ask(port, &words, PATIENCE)? {
            Some(answer) if answer != NO && answer != WHAT => Ok(()),
            _ => Err(refused()),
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
        D72.write(&mut memory, 5, None);
        assert!(D72.is_free(&memory, 5));
    }
}
