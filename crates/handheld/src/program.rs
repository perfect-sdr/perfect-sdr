// SPDX-License-Identifier: MPL-2.0

//! How most small radios talk over their cable. They only differ in their [`Words`].
//!
//! A word such as `PROGRAM` begins, the radio agrees with [`YES`]. It says what it is after a 2, and agrees once more. Then
//! `R`, an address and a length read a piece, and `W`, an address, a length and the bytes write one.

use std::time::Duration;

use crate::family::{Family, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::uv17pro;

pub(crate) const YES: u8 = 6;
const TRIES: usize = 6;
const PATIENCE: Duration = Duration::from_millis(1500);
/// For what may not come at all.
const SHORT: Duration = Duration::from_millis(300);
/// The radio needs a moment to keep what it was given.
const REST: Duration = Duration::from_millis(30);

pub(crate) struct Words {
    /// The first word. If there are more, they are tried in turns.
    pub hello: &'static [&'static [u8]],
    /// Whether it answers that with [`YES`]. If not, it says at once what it is.
    pub agrees: bool,
    /// What follows, and what the radio says to it.
    pub steps: &'static [(&'static [u8], Hears)],
    /// What is in the name that the radio says, if it is one of these. Empty if it is not known what it says.
    pub names: &'static [&'static [u8]],
    /// The letter with which the radio gives a piece.
    pub gives: u8,
    /// Whether the sum of the bytes stands behind each piece.
    pub has_sum: bool,
    /// Whether the radio wants to hear that a piece arrived, and answers that.
    pub thanks: bool,
    /// Said at the end.
    pub end: &'static [u8],
    /// Whether that is only needed after something was written, because the radio begins anew.
    pub restarts: bool,
    /// Whether everything that is sent comes back first, because both share one wire.
    pub echoes: bool,
    /// Whether it misses letters that come at full speed.
    pub is_slow: bool,
    /// Four letters with which each piece is mixed, up to this address.
    pub mix: Option<(&'static [u8; 4], usize)>,
    /// With which letter a piece is agreed to.
    pub yes: u8,
    /// Said at the end if something was written. Empty if that is the same word.
    pub end_written: &'static [u8],
    /// Whether a piece from the radio begins with its place. If not, it is not known what stands there.
    pub tells_place: bool,
    /// So many bytes more than were asked for come with every piece.
    pub spare: usize,
    /// Whether it answers when it is told that a piece arrived.
    pub nods: bool,
    /// If not 0, every piece has so many bytes. Then nobody says how many there are, and what is asked, given
    /// and written ends with a byte into which all of it is added, the letter and the address too.
    pub always: usize,
    /// Whether it wants to hear a second time that a piece arrived, and also after it agreed to what was written.
    pub twice: bool,
    /// Whether every byte has one bit more that makes the number of its ones even.
    pub is_even: bool,
    /// Whether it wants a pause of two bits after every byte.
    pub has_two_stops: bool,
    /// If not 0, so many bytes are written at a time without saying how many. Then the low byte of an address
    /// comes first, and what the radio gives is nothing but the piece and its sum.
    pub bare: usize,
    /// How much further on in the radio everything lies than in its files.
    pub shift: usize,
    /// Whether it sometimes says twice that it agrees, or begins a piece with one letter too many.
    pub stutters: bool,
    /// If set, an address counts pieces. What is read begins at this number, what is written at 0 and with this
    /// letter.
    pub counted: Option<(usize, u8)>,
    /// Where the parts begin that can be written, each with its own letter and its pieces counted from 0.
    pub parts: &'static [(usize, u8)],
    /// Whether its first word must come letter by letter, with a pause after each.
    pub spells: bool,
    /// Whether it gives and takes whole pages of 256 bytes by their number, with their sum behind them, and
    /// says an empty one with one letter.
    pub pages: bool,
    /// Whether it only answers to a page when it is told once more that the page is all.
    pub urges: bool,
    /// Whether a page of one byte again and again is said with the letter for an empty one and that byte.
    pub fills: bool,
    /// A part behind the pages that is asked for and written by its address.
    pub tail: Option<Tail>,
}

/// Where a part behind the pages lies here and in the radio, how long it is, and in which pieces it goes. Some
/// want a sum behind what is written, and to hear that their answer arrived.
#[derive(Clone, Copy)]
pub(crate) struct Tail {
    pub from: usize,
    pub at: usize,
    pub len: usize,
    pub piece: usize,
    pub has_sum: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Hears {
    Word(&'static [u8]),
    /// So many bytes with which it says what it is.
    Name(usize),
    /// A word from which it is known what it is, and the name that is kept for it.
    Means(&'static [u8], &'static [u8]),
    /// So many bytes of which it is not known what they are.
    Some(usize),
    /// A word that some of them leave out.
    Maybe(&'static [u8]),
}

/// How long a page is, and the letter that says that one is empty.
pub(crate) const PAGE: usize = 0x100;
pub(crate) const EMPTY: u8 = b'Z';

pub(crate) const USUAL: Words = Words {
    hello: &[b"PROGRAM"],
    agrees: true,
    steps: &[(&[2], Hears::Name(8)), (&[YES], Hears::Word(&[YES]))],
    names: &[],
    gives: b'W',
    has_sum: false,
    thanks: true,
    end: b"",
    restarts: false,
    echoes: false,
    is_slow: false,
    mix: None,
    yes: YES,
    end_written: b"",
    tells_place: true,
    spare: 0,
    nods: true,
    always: 0,
    twice: false,
    is_even: false,
    has_two_stops: false,
    bare: 0,
    shift: 0,
    stutters: false,
    counted: None,
    parts: &[],
    spells: false,
    pages: false,
    urges: false,
    fills: false,
    tail: None,
};

impl Words {
    /// Mixes a piece, or makes it clear again.
    pub(crate) fn mix(&self, address: usize, piece: &mut [u8]) {
        if let Some((letters, end)) = self.mix
            && address < end
        {
            uv17pro::mix(piece, letters);
        }
    }

    /// How many bytes it says about itself, which files of it begin with.
    pub(crate) fn head(&self) -> Option<usize> {
        self.steps.iter().find_map(|step| match step.1 {
            Hears::Name(count) => Some(count),
            _ => None,
        })
    }

    pub(crate) fn knows(&self, name: &[u8]) -> bool {
        let is_in = |n: &&[u8]| name.windows(n.len()).any(|w| w == *n);
        self.names.is_empty() || self.names.iter().any(is_in)
    }
}

pub(crate) fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, b| sum.wrapping_add(*b))
}

pub(crate) struct Talk {
    family: Family,
    words: &'static Words,
}

impl Talk {
    pub(crate) fn new(family: Family, words: &'static Words) -> Self {
        Self { family, words }
    }

    fn say(&self, port: &mut Port, bytes: &[u8]) -> Result<(), String> {
        if self.words.is_slow {
            for byte in bytes {
                port.send(&[*byte])?;
                port.rest(Duration::from_millis(5));
            }
        } else {
            port.send(bytes)?;
        }
        if self.words.echoes {
            port.bytes(bytes.len(), PATIENCE)?;
        }
        Ok(())
    }

    /// Whether the radio is the right one.
    fn check(&self, name: &[u8], hello: &[u8]) -> Result<(), String> {
        if self.words.knows(name) {
            return Ok(());
        }
        let is_other = |f: &&Family| match &f.facts().speech {
            Speech::Words(words) => !words.names.is_empty() && words.knows(name),
            _ => false,
        };
        let mut others: Vec<_> = Family::ALL.iter().filter(is_other).collect();
        // Some say the same about themselves, but are woken with another word.
        let wakes = |f: &&Family| match &f.facts().speech {
            Speech::Words(words) => words.hello.iter().any(|h| hello.ends_with(h)),
            _ => false,
        };
        if others.len() > 1 && others.iter().any(wakes) {
            others.retain(wakes);
        }
        Err(match others[..] {
            [other] => format!(
                "The radio on the cable is a {}, not a {}. Choose what it is in its details",
                other.model(),
                self.family.model()
            ),
            [_, ..] => format!(
                "The radio on the cable is not a {}. Choose what it is in its details",
                self.family.model()
            ),
            [] => "This radio is of a kind that is not known here. Nothing was written".into(),
        })
    }

    /// Where the part begins in which an address is, and the letter that writes there.
    fn part(&self, address: usize) -> (usize, u8) {
        let letter = self.words.counted.map_or(b'W', |counted| counted.1);
        let parts = self.words.parts.iter().rev();
        let part = parts.copied().find(|part| part.0 <= address);
        part.unwrap_or((0, letter))
    }

    /// An address as the radio wants to hear it.
    fn place(&self, address: usize, is_written: bool) -> [u8; 2] {
        let place = match self.words.counted {
            Some(_) if is_written => (address - self.part(address).0) / self.words.always,
            Some((first, _)) => address / self.words.always + first,
            None => address + self.words.shift,
        };
        (place as u16).to_be_bytes()
    }

    /// `None` if it did not answer as it should, so that it is worth another try.
    fn begin(&self, port: &mut Port, hello: &[u8]) -> Result<Option<Vec<u8>>, String> {
        port.clear()?;
        if self.words.spells {
            for letter in hello {
                port.send(&[*letter])?;
                port.rest(Duration::from_millis(50));
            }
        } else {
            self.say(port, hello)?;
        }
        if self.words.agrees && port.byte(PATIENCE)? != Some(YES) {
            return Ok(None);
        }
        let mut name = Vec::new();
        for (say, hears) in self.words.steps {
            self.say(port, say)?;
            match hears {
                Hears::Name(count) => {
                    let Some(told) = port.bytes(*count, PATIENCE)? else {
                        return Ok(None);
                    };
                    self.check(&told, hello)?;
                    name = told;
                }
                Hears::Word(word) => {
                    if port.bytes(word.len(), PATIENCE)?.as_deref() != Some(word) {
                        return Err("The radio does not let its memory be read".into());
                    }
                }
                Hears::Some(count) => {
                    if port.bytes(*count, PATIENCE)?.is_none() {
                        return Ok(None);
                    }
                }
                Hears::Maybe(word) => {
                    let heard = port.bytes(word.len(), SHORT)?;
                    if heard.is_some_and(|h| h != *word) {
                        return Err("The radio does not let its memory be read".into());
                    }
                }
                Hears::Means(word, kept) => {
                    if port.bytes(word.len(), PATIENCE)?.as_deref() != Some(word) {
                        return Ok(None);
                    }
                    name = kept.to_vec();
                }
            }
        }
        Ok(Some(name))
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        if self.words.is_even {
            port.even()?;
        }
        if self.words.has_two_stops {
            port.pause()?;
        }
        for hello in self.words.hello.iter().cycle().take(TRIES) {
            if let Some(name) = self.begin(port, hello)? {
                // These need a moment before they give their first page.
                if self.words.pages {
                    port.rest(Duration::from_secs(1));
                }
                return Ok(name);
            }
            port.rest(Duration::from_millis(500));
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let [high, low] = self.place(address, false);
        if let Some(tail) = self.words.tail
            && address >= tail.from
        {
            let silent = || format!("The radio went silent at {address:04X}");
            let mut all = Vec::new();
            for start in (address - tail.from..tail.len).step_by(tail.piece) {
                let at = ((tail.at + start) as u16).to_be_bytes();
                self.say(port, &[b'S', at[0], at[1], tail.piece as u8])?;
                if port.byte(PATIENCE)?.ok_or_else(silent)? != b'X' {
                    return Err(format!(
                        "The radio answered something else at {address:04X}"
                    ));
                }
                all.extend(port.bytes(tail.piece, PATIENCE)?.ok_or_else(silent)?);
                self.say(port, &[self.words.yes])?;
                port.byte(PATIENCE)?.ok_or_else(silent)?;
            }
            return Ok(all);
        }
        if self.words.pages {
            let page = (address / PAGE) as u16;
            self.say(port, &[&b"R"[..], &page.to_be_bytes()].concat())?;
            let silent = || format!("The radio went silent at {address:04X}");
            let piece = match port.byte(PATIENCE)?.ok_or_else(silent)? {
                EMPTY => {
                    let fill = port.byte(PATIENCE)?.ok_or_else(silent)?;
                    vec![fill; count]
                }
                b'W' => {
                    let mut piece = port.bytes(count + 1, PATIENCE)?.ok_or_else(silent)?;
                    if piece.pop() != Some(sum(&piece)) {
                        return Err(format!(
                            "Something was lost on the way from the radio at {address:04X}"
                        ));
                    }
                    piece
                }
                _ => {
                    return Err(format!(
                        "The radio answered something else at {address:04X}"
                    ));
                }
            };
            self.say(port, &[self.words.yes])?;
            port.byte(PATIENCE)?.ok_or_else(silent)?;
            return Ok(piece);
        }
        if self.words.bare > 0 {
            self.say(port, &[b'R', low, high, count as u8])?;
            let silent = || format!("The radio went silent at {address:04X}");
            let mut piece = port.bytes(count + 1, PATIENCE)?.ok_or_else(silent)?;
            if piece.pop() != Some(sum(&piece)) {
                return Err(format!(
                    "Something was lost on the way from the radio at {address:04X}"
                ));
            }
            return Ok(piece);
        }
        if self.words.always > 0 {
            let ask = [b'R', high, low];
            self.say(port, &[&ask[..], &[sum(&ask)]].concat())?;
            let silent = || format!("The radio went silent at {address:04X}");
            let answer = port.bytes(ask.len() + count + 1, PATIENCE)?;
            let answer = answer.ok_or_else(silent)?;
            let (given, added) = answer.split_at(answer.len() - 1);
            if given[..ask.len()] != ask {
                return Err(format!(
                    "The radio answered something else at {address:04X}"
                ));
            }
            if added[0] != sum(given) {
                return Err(format!(
                    "Something was lost on the way from the radio at {address:04X}"
                ));
            }
            return Ok(given[ask.len()..].to_vec());
        }
        self.say(port, &[b'R', high, low, count as u8])?;
        let silent = || format!("The radio went silent at {address:04X}");
        let mut head = port.bytes(4, PATIENCE)?.ok_or_else(silent)?;
        if self.words.stutters && head[..3] == [b'W', b'W', high] {
            head.remove(0);
            head.push(port.byte(PATIENCE)?.ok_or_else(silent)?);
        }
        // Some old radios are not described well enough to know which of the two they say.
        let is_it = matches!(head[0], b'R' | b'W') && head[1..] == [high, low, count as u8];
        if self.words.tells_place && !is_it {
            return Err(format!(
                "The radio answered something else at {address:04X}"
            ));
        }
        let mut piece = port.bytes(count, PATIENCE)?.ok_or_else(silent)?;
        if self.words.spare > 0 {
            port.bytes(self.words.spare, PATIENCE)?.ok_or_else(silent)?;
        }
        if self.words.has_sum && port.byte(PATIENCE)? != Some(sum(&piece)) {
            return Err(format!(
                "Something was lost on the way from the radio at {address:04X}"
            ));
        }
        if self.words.thanks {
            self.say(port, &[self.words.yes])?;
            if self.words.nods {
                // The UV-B5 answers that with changing bytes.
                port.byte(PATIENCE)?.ok_or_else(silent)?;
            }
        }
        if self.words.twice {
            self.say(port, &[self.words.yes])?;
            port.byte(PATIENCE)?.ok_or_else(silent)?;
        }
        self.words.mix(address, &mut piece);
        Ok(piece)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        if let Some(tail) = self.words.tail
            && address >= tail.from
        {
            let silent = || format!("The radio went silent at {address:04X}");
            let rows = row[..tail.len - (address - tail.from)].chunks(tail.piece);
            for (number, piece) in rows.enumerate() {
                let at = tail.at + address - tail.from + number * tail.piece;
                let at = (at as u16).to_be_bytes();
                let mut message = [&[b'X', at[0], at[1], piece.len() as u8], piece].concat();
                if tail.has_sum {
                    let all: u32 = piece.iter().map(|b| u32::from(*b)).sum();
                    message.push((all % 255) as u8);
                }
                self.say(port, &message)?;
                if port.byte(PATIENCE)?.ok_or_else(silent)? != self.words.yes {
                    return Err(format!(
                        "The radio refused what was written at {address:04X}"
                    ));
                }
                if tail.has_sum {
                    self.say(port, &[self.words.yes])?;
                }
            }
            return Ok(());
        }
        let [high, low] = self.place(address, true);
        let letter = self.part(address).1;
        let mut message = [&[letter, high, low, row.len() as u8], row].concat();
        if self.words.always > 0 {
            message.remove(3);
            message.push(sum(&message));
        }
        if self.words.bare > 0 {
            message = [&[b'W', low, high], row, &[sum(row)]].concat();
        }
        if self.words.pages {
            let page = (address / PAGE) as u16;
            let fill = if self.words.fills { row[0] } else { 0xff };
            message = match row.iter().all(|b| *b == fill) {
                true => [&[EMPTY][..], &page.to_be_bytes(), &[fill]].concat(),
                false => [&b"W"[..], &page.to_be_bytes(), row, &[sum(row)]].concat(),
            };
        }
        self.words.mix(address, &mut message[4..]);
        if self.words.has_sum {
            message.push(sum(row));
        }
        self.say(port, &message)?;
        if self.words.urges {
            self.say(port, &[self.words.yes])?;
        }
        let answer = port.byte(PATIENCE)?;
        port.rest(REST);
        match answer {
            Some(yes) if yes == self.words.yes => {}
            Some(_) => {
                return Err(format!(
                    "The radio refused what was written at {address:04X}"
                ));
            }
            None => return Err(format!("The radio went silent at {address:04X}")),
        }
        if self.words.stutters {
            port.clear()?;
        }
        if self.words.twice {
            self.say(port, &[self.words.yes])?;
            if port.byte(PATIENCE)?.is_none() {
                return Err(format!("The radio went silent at {address:04X}"));
            }
        }
        Ok(())
    }

    fn end(&mut self, port: &mut Port, is_changed: bool) -> Result<(), String> {
        if self.words.restarts && !is_changed {
            return Ok(());
        }
        let end = match self.words.end_written {
            word if is_changed && !word.is_empty() => word,
            _ => self.words.end,
        };
        if !end.is_empty() {
            self.say(port, end)?;
        }
        // All is written and checked by then, so that the answer does not matter.
        if self.words.restarts {
            port.byte(PATIENCE)?;
        }
        Ok(())
    }
}
