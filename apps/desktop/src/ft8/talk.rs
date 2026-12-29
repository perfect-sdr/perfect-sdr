// SPDX-License-Identifier: MPL-2.0

//! What is heard in FT8 as people would say it: the stations with what each does now, and the talk with one of them.

use std::collections::{HashMap, VecDeque};

use perfect_sdr_engine::ft8::{Message, Say, Step, To};

use super::{Ft8, Heard};
use crate::station::*;
use crate::words::raw;

/// Whoever was not heard for so many seconds before the last message is no longer in the list.
const RECENT: f64 = 300.0;
/// So far back goes a talk, in seconds, and so many messages of it are drawn.
const TALK: f64 = 1800.0;
const SHOWN: usize = 40;
/// Own messages that are kept.
const KEPT: usize = 200;

/// A message of one's own.
#[derive(Clone, Debug)]
pub struct Said {
    /// Beginning of its slot, in seconds since 1970.
    pub time: f64,
    /// `None` for a call to everybody.
    pub to: Option<String>,
    pub text: String,
    pub words: String,
}

/// One message of a talk.
#[derive(Clone, Debug)]
pub struct Part {
    /// Who sent it, `None` for oneself.
    pub from: Option<String>,
    pub time: f64,
    /// As it is sent, and in words.
    pub text: String,
    pub words: String,
}

#[derive(Default)]
pub struct Own(VecDeque<Said>);

impl Own {
    pub fn note(&mut self, time: f64, to: Option<&str>, message: &Message) {
        if self.0.len() == KEPT {
            self.0.pop_front();
        }
        self.0.push_back(Said {
            time,
            to: to.map(str::to_uppercase),
            text: message.to_string(),
            words: own_words(message),
        });
    }
}

fn report(db: i32) -> String {
    format!("{db:+03}").replace('-', "\u{2212}")
}

/// What somebody says to the station that is meant.
fn said(say: &Say) -> String {
    match say {
        Say::Nothing => "I answer you".into(),
        Say::Grid(grid, _) => format!("I am in {}", raw(grid)),
        Say::Report(db, false) => format!("I hear you with {} dB", report(*db)),
        Say::Report(db, true) => format!("I hear you too, with {} dB", report(*db)),
        Say::Rrr => "Everything received".into(),
        Say::Rr73 => "Everything received, goodbye".into(),
        Say::Bye => "Goodbye".into(),
    }
}

/// A call to everybody. The word says who shall answer.
fn call_words(word: Option<&str>) -> String {
    match word {
        None => "Calls everybody".into(),
        Some("DX") => "Calls stations far away".into(),
        Some("POTA") => "Calls everybody, from a park".into(),
        Some("SOTA") => "Calls everybody, from a summit".into(),
        Some(word) => format!("Calls {}", raw(word)),
    }
}

fn talks_with(call: Option<&str>) -> String {
    match call {
        Some(call) => format!("Talks with {}", raw(call)),
        None => "Talks with somebody".into(),
    }
}

/// An own message.
fn own_words(message: &Message) -> String {
    match message {
        Message::Contact {
            to: To::Station(_),
            say,
            ..
        } => said(say),
        _ => "I call everybody".into(),
    }
}

/// What a message means. `own` is the own callsign. `short` is for the list, where the sender stands beside it.
fn words_of(message: &Message, own: &str, short: bool) -> String {
    let is_me = |call: Option<&str>| !own.is_empty() && call.is_some_and(|c| c == own);
    match message {
        Message::Contact { to, say, .. } => match to {
            To::Cq(word) => call_words(word.as_deref()),
            To::De => "Is on the air".into(),
            To::Qrz => "Asks who called".into(),
            To::Station(call) if !is_me(call.name()) => talks_with(call.name()),
            To::Station(_) if !short => said(say),
            To::Station(_) => match say {
                Say::Nothing | Say::Grid(..) => "Answers you",
                Say::Report(_, false) => "Hears you",
                Say::Report(_, true) => "Hears you too",
                Say::Rrr => "Has received everything",
                Say::Rr73 | Say::Bye => "Says goodbye",
            }
            .into(),
        },
        Message::Two {
            done, next, report, ..
        } => match (is_me(done.name()), is_me(next.name())) {
            (true, _) => said(&Say::Rr73),
            (_, true) => said(&Say::Report(*report, false)),
            _ => talks_with(next.name()),
        },
        Message::Contest { to, rest, .. } if is_me(to.name()) => {
            format!("Sends {} for the contest", raw(rest))
        }
        Message::Contest { to, .. } => talks_with(to.name()),
        Message::Text(text) | Message::Data(text) => raw(text).to_string(),
    }
}

impl Ft8 {
    /// What came from a station lately and what was sent to it, the oldest first.
    fn talk(&self, call: Option<&str>, own: &str, until: f64) -> Vec<Part> {
        let since = until - TALK;
        let heard = self.heard.iter().filter(|h| h.start >= since);
        let heard = heard.filter(|h| call.is_some() && h.call.as_deref() == call);
        let mut all: Vec<Part> = heard
            .map(|h| Part {
                from: h.call.clone(),
                time: h.start,
                text: h.text.clone(),
                words: words_of(&h.message, own, false),
            })
            .collect();
        let sent = self.own.0.iter().filter(|s| s.time >= since);
        all.extend(sent.filter(|s| s.to.as_deref() == call).map(|s| Part {
            from: None,
            time: s.time,
            text: s.text.clone(),
            words: s.words.clone(),
        }));
        all.sort_by(|a, b| a.time.total_cmp(&b.time));
        all.split_off(all.len().saturating_sub(SHOWN))
    }
}

impl Station {
    fn own_call(&self) -> String {
        self.text("Callsign").trim().to_uppercase()
    }

    /// What the sender of a message does, in a few words.
    pub fn ft8_deed(&self, heard: &Heard) -> String {
        words_of(&heard.message, &self.own_call(), true)
    }

    /// The last message of every station: first who talks to us, then who calls everybody, then the others.
    pub fn ft8_stations(&self) -> Vec<&Heard> {
        let Some(newest) = self.ft8.heard.back() else {
            return Vec::new();
        };
        let recent = self.ft8.heard.iter().rev();
        let recent = recent.take_while(|h| h.start > newest.start - RECENT);
        let mut places: HashMap<&str, usize> = HashMap::new();
        let mut all: Vec<&Heard> = Vec::new();
        for heard in recent {
            match places.get(heard.call.as_deref().unwrap_or(&heard.text)) {
                // An answer is not covered by what the station sent to somebody else afterwards.
                Some(place) if heard.for_me && !all[*place].for_me => all[*place] = heard,
                Some(_) => {}
                None => {
                    places.insert(heard.call.as_deref().unwrap_or(&heard.text), all.len());
                    all.push(heard);
                }
            }
        }
        all.retain(|h| self.shows_heard(h));
        // By callsign, so that a button does not move away with every turn.
        all.sort_by_key(|h| (!h.for_me, !h.cq, h.call.clone()));
        all
    }

    /// With whom the talk is that is shown: the chosen station, otherwise the one that is worked.
    pub fn ft8_partner(&self) -> Option<String> {
        let chosen = self.ft8_chosen().and_then(|h| h.call.clone());
        chosen.or_else(|| self.ft8_worked_now())
    }

    /// Where a station is, as far as it or its callsign says.
    pub fn ft8_place_words(&self, call: &str) -> String {
        let of = |h: &&Heard| h.call.as_deref() == Some(call);
        let country = self.ft8.heard.iter().rev().find(of);
        let country = country.and_then(|h| h.country.clone());
        let placed = |h: &&Heard| of(h) && h.km.is_some();
        let km = self.ft8.heard.iter().rev().find(placed);
        let km = km.and_then(|h| h.km).map(crate::units::exactly);
        let grid = raw(self.ft8_grid(call)).to_string();
        let parts = [country.unwrap_or_default(), grid, km.unwrap_or_default()];
        let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        parts.join(", ")
    }

    pub fn ft8_talk(&self) -> Vec<Part> {
        let partner = self.ft8_partner();
        let newest = self.ft8.heard.back().map_or(0.0, |h| h.start);
        let sent = self.ft8.own.0.back().map_or(0.0, |s| s.time);
        let until = newest.max(sent);
        self.ft8.talk(partner.as_deref(), &self.own_call(), until)
    }
}

/// The message that is on its way or comes next, and what follows by itself.
pub struct Next {
    pub is_out: bool,
    pub text: String,
    pub words: String,
    /// When and where, such as `In 6 s at 1500 Hz`.
    pub about: String,
    pub then: &'static str,
}

impl Next {
    pub fn of(message: &Message, step: Step, logs: bool, is_out: bool, about: String) -> Self {
        let then = match (step, logs) {
            (Step::Cq, _) => "Whoever answers gets the next message",
            (Step::Answer, _) => "Then both tell how well they hear each other",
            (Step::Report | Step::ReportBack, true) => {
                "Then the goodbye, and it goes into the logbook"
            }
            (Step::Report | Step::ReportBack, false) => "Then the goodbye",
            (_, true) => "Then it goes into the logbook",
            (_, false) => "Then the contact is over",
        };
        Self {
            is_out,
            text: message.to_string(),
            words: own_words(message),
            about,
            then,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::t;

    fn words(text: &str, short: bool) -> String {
        let message = Message::parse(text).unwrap();
        t(words_of(&message, "Q0OWN", short)).to_string()
    }

    #[test]
    fn a_message_is_told_in_words() {
        for (text, list, talk) in [
            ("CQ Q1ABC JO62", "Calls everybody", "Calls everybody"),
            (
                "CQ POTA Q1ABC JO62",
                "Calls everybody, from a park",
                "Calls everybody, from a park",
            ),
            ("Q0OWN Q1ABC JO62", "Answers you", "I am in JO62"),
            (
                "Q0OWN Q1ABC -07",
                "Hears you",
                "I hear you with \u{2212}07 dB",
            ),
            (
                "Q0OWN Q1ABC R+12",
                "Hears you too",
                "I hear you too, with +12 dB",
            ),
            (
                "Q0OWN Q1ABC RR73",
                "Says goodbye",
                "Everything received, goodbye",
            ),
            ("Q0OWN Q1ABC 73", "Says goodbye", "Goodbye"),
            ("Q2XYZ Q1ABC -07", "Talks with Q2XYZ", "Talks with Q2XYZ"),
        ] {
            assert_eq!(
                (words(text, true), words(text, false)),
                (list.into(), talk.into())
            );
        }
    }

    #[test]
    fn own_messages_are_kept_with_the_station() {
        let mut ft8 = Ft8::default();
        let cq = Message::parse("CQ Q0OWN KN41").unwrap();
        let answer = Message::parse("Q1ABC Q0OWN KN41").unwrap();
        ft8.own.note(1_000.0, None, &cq);
        ft8.own.note(1_030.0, Some("Q1ABC"), &answer);
        let talk = ft8.talk(Some("Q1ABC"), "Q0OWN", 1_030.0);
        assert_eq!(talk.len(), 1);
        assert_eq!(t(talk[0].words.clone()), "I am in KN41");
        assert_eq!(
            ft8.talk(None, "Q0OWN", 1_030.0)[0].words,
            "I call everybody"
        );
        assert!(ft8.talk(Some("Q1ABC"), "Q0OWN", 9_000.0).is_empty());
    }
}
