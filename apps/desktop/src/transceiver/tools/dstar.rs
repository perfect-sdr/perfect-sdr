// SPDX-License-Identifier: MPL-2.0

//! D-STAR with an Icom that has it: the callsigns it sends, a short message, and who was heard.
//!
//! The commands are those of Icom's CI-V reference guides, such as that of the IC-9700: `1F 00` to `1F 02` for what is
//! sent, `20 00 02`, `20 01 02` and `20 02 02` for what was received last. The IC-7100 and IC-9100 have the same.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use super::super::*;
use crate::station::now;
use crate::tablet::quick_log;

/// Own callsign with its note, whom it is for, the two repeaters, and the message.
pub const FIELDS: [&str; 5] = [
    "D-STAR own callsign",
    "D-STAR to",
    "D-STAR first repeater",
    "D-STAR second repeater",
    "D-STAR message",
];
pub const REPEATERS: &str = "D-STAR repeaters";
pub const REPEATER: &str = "Name of the repeater";
/// The switch for the list of who was heard.
pub const LISTEN: &str = "List heard D-STAR stations";

/// Seconds between two looks at what is received.
const EVERY: f64 = 0.8;
/// Stations in the list.
const MOST: usize = 100;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    Own,
    To,
    Message,
    /// Whether a voice is received now.
    Status,
    Heard,
    HeardMessage,
    /// Something was set, and is read again.
    Set,
}

impl Ask {
    fn command(self) -> &'static str {
        match self {
            Self::Own => "1F 00",
            Self::To => "1F 01",
            Self::Message => "1F 02",
            Self::Status => "20 02 02",
            Self::Heard => "20 00 02",
            Self::HeardMessage => "20 01 02",
            Self::Set => "",
        }
    }
}

/// A station that was heard.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Heard {
    pub call: String,
    pub note: String,
    pub to: String,
    pub repeaters: [String; 2],
    pub message: String,
    /// In seconds since 1970.
    pub time: f64,
}

/// A repeater somebody keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct Repeater {
    pub name: String,
    pub first: String,
    pub second: String,
    /// In Hz, or 0.
    pub hz: f64,
}

struct Waits {
    ask: Ask,
    answer: Receiver<Result<String, String>>,
    before: [String; 5],
}

#[derive(Default)]
pub struct Dstar {
    waits: Option<Waits>,
    queue: VecDeque<(Ask, String)>,
    /// The fields when they were last to be read. What somebody types until the answer is there stays.
    before: [String; 5],
    asked: Option<Instant>,
    receives: bool,
    pub heard: Vec<Heard>,
}

/// So many characters as Icom writes them, with blanks behind them.
fn padded(text: &str, length: usize) -> Result<String, String> {
    let text = text.trim_end().to_uppercase();
    let fits = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, ' ' | '/');
    if text.chars().count() > length || !text.chars().all(fits) {
        return Err(format!(
            "\"{text}\" does not fit: up to {length} letters, digits, blanks and /"
        ));
    }
    Ok(format!("{text:<length$}"))
}

fn hex(text: &str) -> String {
    let all: Vec<String> = text.bytes().map(|b| format!("{b:02X}")).collect();
    all.join(" ")
}

/// What follows the command in an answer. Nothing if it is the answer to something else.
fn content(answer: &str, command: &str) -> Option<Vec<u8>> {
    let rest = answer
        .lines()
        .find_map(|l| l.trim().strip_prefix(command))?;
    let bytes = rest.split_whitespace();
    bytes.map(|b| u8::from_str_radix(b, 16).ok()).collect()
}

fn letters(bytes: &[u8]) -> String {
    let all = bytes.iter().map(|b| match b {
        0x20..=0x7e => *b as char,
        _ => ' ',
    });
    all.collect::<String>().trim_end().to_string()
}

/// The station in an answer to `20 00 02`. Two bytes about the kind of signal come first.
fn station_in(bytes: &[u8]) -> Option<Heard> {
    if bytes.len() < 38 {
        return None;
    }
    let part = |from: usize, length: usize| letters(&bytes[from..from + length]);
    Some(Heard {
        call: part(2, 8),
        note: part(10, 4),
        to: part(14, 8),
        repeaters: [part(22, 8), part(30, 8)],
        ..Default::default()
    })
    .filter(|h| !h.call.is_empty())
}

impl Station {
    /// Whether the connected radio knows these commands.
    pub fn has_dstar(&self) -> bool {
        let portrait = &self.transceiver.status.portrait;
        portrait.raw && portrait.modes.iter().any(|m| m.starts_with("DV"))
    }

    fn need_dstar(&self) -> Result<(), String> {
        self.connected_transceiver_at_all()?;
        match self.has_dstar() {
            true => Ok(()),
            false => Err("This radio has no D-STAR that the app could control".into()),
        }
    }

    /// Reads what is set in the radio into the fields.
    pub fn read_dstar(&mut self) -> Result<(), String> {
        self.need_dstar()?;
        let all = [Ask::Own, Ask::To, Ask::Message];
        let before = FIELDS.map(|f| self.text(f).to_string());
        let state = &mut self.tools.dstar;
        state.before = before;
        state.queue.retain(|(a, _)| !all.contains(a));
        let all = all.map(|a| (a, a.command().to_string()));
        state.queue.extend(all);
        Ok(())
    }

    /// Sets the radio as the fields say. Nothing is transmitted by that.
    pub fn write_dstar(&mut self) -> Result<(), String> {
        self.need_dstar()?;
        let text = |i: usize| self.text(FIELDS[i]).to_string();
        let own = text(0);
        let (call, note) = own.split_once('/').unwrap_or((&own, ""));
        if call.trim().is_empty() {
            return Err("Type your own callsign first".into());
        }
        let own = padded(call, 8)? + &padded(note, 4)?;
        let to = match text(1).trim() {
            "" => "CQCQCQ".to_string(),
            _ => text(1),
        };
        let route = padded(&to, 8)? + &padded(&text(2), 8)? + &padded(&text(3), 8)?;
        let message = text(4);
        let plain = message.chars().all(|c| matches!(c, ' '..='~'));
        if message.len() > 20 || !plain {
            return Err("The message has up to 20 plain letters".into());
        }
        let message = match message.trim().is_empty() {
            true => "FF".to_string(),
            false => hex(&message),
        };
        let set = [
            format!("1F 00 {}", hex(&own)),
            format!("1F 01 {}", hex(&route)),
            format!("1F 02 {message}"),
        ];
        let queue = &mut self.tools.dstar.queue;
        queue.extend(set.map(|s| (Ask::Set, s)));
        self.read_dstar()
    }

    pub fn repeaters(&self) -> Vec<Repeater> {
        let all: Vec<(String, String, String, f64)> =
            serde_json::from_str(self.text(REPEATERS)).unwrap_or_default();
        let one = |(name, first, second, hz)| Repeater {
            name,
            first,
            second,
            hz,
        };
        all.into_iter().map(one).collect()
    }

    fn keep_repeaters(&mut self, all: &[Repeater]) {
        let all: Vec<_> = all
            .iter()
            .map(|r| (&r.name, &r.first, &r.second, r.hz))
            .collect();
        self.texts.insert(REPEATERS, json!(all).to_string());
        self.unsaved = true;
    }

    /// Keeps the two repeaters in the fields with the frequency of the radio.
    pub fn save_repeater(&mut self) -> Result<(), String> {
        let text = |name: &str| self.text(name).trim().to_uppercase();
        let (first, second) = (text(FIELDS[2]), text(FIELDS[3]));
        if first.is_empty() {
            return Err("Type the first repeater".into());
        }
        padded(&first, 8)?;
        padded(&second, 8)?;
        let name = self.text(REPEATER).trim().to_string();
        let name = if name.is_empty() { first.clone() } else { name };
        let hz = self.transceiver.there().map_or(0.0, |t| t.hz);
        let mut all = self.repeaters();
        all.retain(|r| !r.name.eq_ignore_ascii_case(&name));
        all.push(Repeater {
            name,
            first,
            second,
            hz,
        });
        all.sort_by_key(|r| r.name.to_lowercase());
        self.keep_repeaters(&all);
        self.texts.insert(REPEATER, String::new());
        Ok(())
    }

    pub fn delete_repeater(&mut self, name: &str) -> Result<(), String> {
        let mut all = self.repeaters();
        let count = all.len();
        all.retain(|r| r.name != name);
        if all.len() == count {
            return Err(format!("There is no repeater \"{name}\""));
        }
        self.keep_repeaters(&all);
        Ok(())
    }

    /// Puts a repeater into the fields, and with a radio tunes to it and sets it there.
    pub fn use_repeater(&mut self, name: &str) -> Result<(), String> {
        let all = self.repeaters();
        let found = all.iter().find(|r| r.name == name);
        let found = found.ok_or(format!("There is no repeater \"{name}\""))?;
        self.texts.insert(FIELDS[2], found.first.clone());
        self.texts.insert(FIELDS[3], found.second.clone());
        self.unsaved = true;
        if !self.has_dstar() {
            return Ok(());
        }
        if found.hz > 0.0 {
            self.set_transceiver(Some(found.hz), None)?;
        }
        self.write_dstar()
    }

    /// Begins a contact with a station that was heard.
    pub fn log_dstar(&mut self, call: &str) {
        let line = self.text(quick_log::LINE).trim().to_string();
        if !line
            .split_whitespace()
            .any(|w| w.eq_ignore_ascii_case(call))
        {
            let line = format!("{line} {call} ").trim_start().to_string();
            self.texts.insert(quick_log::LINE, line);
        }
        self.say(format!("{call} stands in the line of the logbook"));
    }

    /// Takes over the way back to a station that was heard.
    pub fn answer_heard(&mut self, heard: &Heard) -> Result<(), String> {
        self.texts.insert(FIELDS[1], heard.call.clone());
        self.write_dstar()
    }

    pub(super) fn follow_dstar(&mut self) {
        let connected = self.transceiver.status.connection == Connection::Connected;
        if !connected || !self.has_dstar() {
            let heard = std::mem::take(&mut self.tools.dstar.heard);
            self.tools.dstar = Dstar {
                heard,
                ..Default::default()
            };
            return;
        }
        if let Some(waits) = self.tools.dstar.waits.take() {
            let answer = match waits.answer.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => {
                    self.tools.dstar.waits = Some(waits);
                    return;
                }
                Err(TryRecvError::Disconnected) => Err("the connection is gone".into()),
            };
            match answer {
                Ok(answer) => self.dstar_answered(waits.ask, &answer, &waits.before),
                Err(e) => self.say(e),
            }
        }
        let listens = self.is_on(LISTEN) && !self.transceiver.status.sending;
        let state = &mut self.tools.dstar;
        let is_time = state
            .asked
            .is_none_or(|a| a.elapsed().as_secs_f64() > EVERY);
        if state.queue.is_empty() && listens && is_time {
            state.asked = Some(Instant::now());
            state
                .queue
                .push_back((Ask::Status, Ask::Status.command().into()));
        }
        if let Some((ask, command)) = state.queue.pop_front()
            && let Some((_, rig)) = &self.transceiver.rig
        {
            state.waits = Some(Waits {
                ask,
                answer: rig.raw(&command),
                before: state.before.clone(),
            });
        }
    }

    fn dstar_answered(&mut self, ask: Ask, answer: &str, before: &[String; 5]) {
        if ask == Ask::Set {
            if !answer.contains("OK") {
                self.say("The radio does not take these callsigns. It has to be in the mode DV");
            }
            return;
        }
        let Some(bytes) = content(answer, ask.command()) else {
            // One without a certain command is only asked what it knows.
            return;
        };
        let nothing = bytes.first() == Some(&0xff);
        let mut fill = |i: usize, text: String| {
            if self.text(FIELDS[i]) == before[i] {
                self.texts.insert(FIELDS[i], text);
            }
        };
        match ask {
            Ask::Own if bytes.len() >= 12 => {
                let (call, note) = (letters(&bytes[..8]), letters(&bytes[8..12]));
                let own = match note.is_empty() {
                    true => call,
                    false => format!("{call}/{note}"),
                };
                fill(0, own);
            }
            Ask::To if bytes.len() >= 24 => {
                for (i, part) in bytes[..24].chunks(8).enumerate() {
                    fill(i + 1, letters(part));
                }
            }
            Ask::Message => {
                let text = if nothing {
                    String::new()
                } else {
                    letters(&bytes)
                };
                fill(4, text);
            }
            Ask::Status => {
                let receives = bytes.first().is_some_and(|b| b & 0x40 != 0);
                let state = &mut self.tools.dstar;
                // Not at the first look: the last station may be from yesterday. The callsigns stay after the end.
                if receives || state.receives {
                    state
                        .queue
                        .push_back((Ask::Heard, Ask::Heard.command().into()));
                }
                if state.receives && !receives {
                    let ask = Ask::HeardMessage;
                    state.queue.push_back((ask, ask.command().into()));
                }
                state.receives = receives;
            }
            Ask::Heard if !nothing => {
                let Some(mut heard) = station_in(&bytes) else {
                    return;
                };
                let state = &mut self.tools.dstar;
                heard.time = now();
                let old = state.heard.iter().position(|h| h.call == heard.call);
                if let Some(old) = old {
                    let old = state.heard.remove(old);
                    heard.message = old.message;
                    if !state.receives {
                        heard.time = old.time;
                    }
                }
                state.heard.insert(0, heard);
                state.heard.truncate(MOST);
            }
            Ask::HeardMessage if !nothing && bytes.len() >= 28 => {
                let call = letters(&bytes[20..28]);
                let all = &mut self.tools.dstar.heard;
                if let Some(heard) = all.iter_mut().find(|h| h.call == call) {
                    heard.message = letters(&bytes[..20]);
                }
            }
            _ => {}
        }
    }

    pub fn dstar_words(&self) -> String {
        if self.connected_transceiver_at_all().is_err() {
            return "Connect the transceiver first".into();
        }
        match self.has_dstar() {
            true if self.tools.dstar.receives => "A voice is received".into(),
            true => "Ready".into(),
            false => "This radio has no D-STAR that the app could control".into(),
        }
    }

    pub(super) fn dstar_state(&self) -> Value {
        let heard = |h: &Heard| {
            json!({
                "callsign": h.call,
                "note": h.note,
                "to": h.to,
                "repeaters": h.repeaters,
                "message": h.message,
                "time": h.time,
            })
        };
        let repeater = |r: &Repeater| json!({"name": r.name, "first": r.first, "second": r.second, "frequency_hz": r.hz});
        json!({
            "possible": self.has_dstar(),
            "status": self.dstar_words(),
            "own": self.text(FIELDS[0]),
            "to": self.text(FIELDS[1]),
            "first_repeater": self.text(FIELDS[2]),
            "second_repeater": self.text(FIELDS[3]),
            "message": self.text(FIELDS[4]),
            "heard": self.tools.dstar.heard.iter().map(heard).collect::<Vec<_>>(),
            "repeaters": self.repeaters().iter().map(repeater).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callsigns_have_eight_places() {
        assert_eq!(padded("q1abc", 8).as_deref(), Ok("Q1ABC   "));
        // The place of the letter for the port counts.
        assert_eq!(padded("Q1ABC  B", 8).as_deref(), Ok("Q1ABC  B"));
        for wrong in ["Q1ABC-9", "Q1ABCDEFG", "Ü"] {
            assert!(padded(wrong, 8).is_err(), "{wrong}");
        }
        assert_eq!(hex("CQ "), "43 51 20");
    }

    #[test]
    fn a_station_is_read() {
        let text = "Q2XYZ   IC97CQCQCQ  Q1ABC  GQ1ABC  B";
        let answer = format!("20 00 02 00 00 {}", hex(text));
        let bytes = content(&answer, "20 00 02").unwrap();
        let heard = station_in(&bytes).unwrap();
        assert_eq!(
            (heard.call.as_str(), heard.note.as_str()),
            ("Q2XYZ", "IC97")
        );
        assert_eq!(heard.to, "CQCQCQ");
        assert_eq!(heard.repeaters, ["Q1ABC  G", "Q1ABC  B"]);
        assert_eq!(station_in(&bytes[..30]), None);
        assert_eq!(content("Not accepted", "20 00 02"), None);
    }
}
