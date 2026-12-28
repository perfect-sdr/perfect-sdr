// SPDX-License-Identifier: MPL-2.0

//! What a contact with somebody who is heard in FT8 would be worth: marks, a filter for those who are still needed, and an
//! alarm for them.

use std::collections::HashMap;

use gpui::{Div, SystemNotification, div, px, rgb};
use perfect_sdr_engine::ft8::Message;
use perfect_sdr_entity::{About, Members, Standings, Status, Step, Thing, Wanted};
use serde_json::{Value, json};

use super::Heard;
use crate::station::*;
use crate::theme::hue;
use crate::words::prelude::*;

/// A choice of [`SHOWN`](super::SHOWN).
pub const ONLY: &str = "Needed";
/// The text with what counts as needed.
pub const NEEDED: &str = "FT8 needed";
pub const ALARM: &str = "Alarm for needed stations";
/// Leaves out who is in the logbook on this band in this mode, whatever else is chosen.
pub const FRESH: &str = "Hide FT8 stations in the log";
pub const SWITCHES: [&str; 2] = [ALARM, FRESH];
/// Whom to show, as far as the lists of `members.rs` tell.
pub const FROM: &str = "FT8 stations";
pub const FROM_CHOICES: &[&str] = &["Everybody", "LoTW users", "eQSL users"];

/// The same station does not ring again for so many seconds.
const QUIET: f64 = 1800.0;
/// More alarms at a time are told together.
const SEVERAL: usize = 3;

pub const HELP: &[(&str, &str)] = &[
    (
        NEEDED,
        "What makes a station needed. New at all is something that is not in your logbook, new on the band and new in the mode are missing only there; FT8 and FT4 are digital modes. Needed above the list then shows only these stations and whoever calls you.",
    ),
    (
        "FT8 marks",
        "What a contact would bring. C is the country, Z the CQ zone, G the grid, S the state and P the prefix. A full box is new at all, a frame is new on this band or in digital modes, a bright letter is not confirmed yet and a dark one is confirmed. The grid and the state are only known if somebody has said them.",
    ),
    (
        ALARM,
        "Tells you about each needed station once in half an hour, in the app and with a notice of the system, also while another screen is open.",
    ),
    (
        FROM,
        "Only stations that use LoTW or eQSL, so that a contact will probably be confirmed. The lists are loaded on the Countries page of the awards.",
    ),
    (
        FRESH,
        "Leaves out who is in your logbook on this band in this mode, so that only stations are left that you can still work.",
    ),
];

pub fn options() -> [(&'static str, &'static str); 1] {
    [(FROM, FROM_CHOICES[0])]
}

pub fn texts() -> [(&'static str, String); 1] {
    [(NEEDED, usual().write())]
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    (name == FROM).then(|| FROM_CHOICES.to_vec())
}

/// Countries that are new at all or on the band.
pub fn usual() -> Wanted {
    Wanted::default()
        .with(Thing::Country, Step::Ever, true)
        .with(Thing::Country, Step::Band, true)
}

/// What a station that is needed is needed for.
pub fn reason_words(thing: Thing, step: Step) -> &'static str {
    use Thing::*;
    let names = match thing {
        Country => [
            "New country",
            "New country on this band",
            "New country in this mode",
        ],
        CqZone => [
            "New CQ zone",
            "New CQ zone on this band",
            "New CQ zone in this mode",
        ],
        ItuZone => [
            "New ITU zone",
            "New ITU zone on this band",
            "New ITU zone in this mode",
        ],
        Continent => [
            "New continent",
            "New continent on this band",
            "New continent in this mode",
        ],
        Prefix => [
            "New prefix",
            "New prefix on this band",
            "New prefix in this mode",
        ],
        Grid => ["New grid", "New grid on this band", "New grid in this mode"],
        State => [
            "New state",
            "New state on this band",
            "New state in this mode",
        ],
        County => [
            "New county",
            "New county on this band",
            "New county in this mode",
        ],
        Reference => ["New park", "New park on this band", "New park in this mode"],
    };
    names[step as usize]
}

/// What the logbook and the lists say about the sender of a message.
#[derive(Clone, Debug, Default)]
pub struct Worth {
    pub grid: String,
    pub state: String,
    pub standings: Standings,
    pub members: Members,
    /// Why the station is needed.
    pub reason: Option<(Thing, Step)>,
}

impl Worth {
    /// The same in words.
    pub fn needed(&self) -> Option<String> {
        let (thing, step) = self.reason?;
        if self.standings.of(thing).on(step) == Status::New {
            return Some(reason_words(thing, step).into());
        }
        let place = match step {
            Step::Ever => "not confirmed",
            Step::Band => "not confirmed on this band",
            Step::Mode => "not confirmed in this mode",
        };
        Some(format!("{}, {place}", thing.label()))
    }
}

/// The state from what is exchanged in a contest, such as "599 MA". Other contests send sections or numbers.
pub fn state_in(exchange: &str) -> Option<&str> {
    let mut words = exchange.split_whitespace().rev();
    let (state, report) = (words.next()?, words.next()?);
    let is_state = state.len() == 2 && state.bytes().all(|b| b.is_ascii_uppercase());
    let is_report = report.len() == 3 && report.starts_with('5') && report.ends_with('9');
    (is_state && is_report).then_some(state)
}

/// Short names of the steps, for narrow columns.
pub fn step_word(step: Step) -> &'static str {
    ["At all", "Band", "Mode"][step as usize]
}

/// What can be known about somebody in FT8.
pub const THINGS: [Thing; 7] = [
    Thing::Country,
    Thing::CqZone,
    Thing::ItuZone,
    Thing::Continent,
    Thing::Prefix,
    Thing::Grid,
    Thing::State,
];

/// The things with a letter in the list.
const LETTERS: [(Thing, &str); 5] = [
    (Thing::Country, "C"),
    (Thing::CqZone, "Z"),
    (Thing::Grid, "G"),
    (Thing::State, "S"),
    (Thing::Prefix, "P"),
];

/// The letters of a line. `height` is that of the boxes.
pub fn letters_of(standings: &Standings, height: f32) -> Div {
    let letters = LETTERS.iter().map(|(thing, letter)| {
        let marks = standings.of(*thing);
        let there = marks.band == Status::New || marks.mode == Status::New;
        let color = match thing {
            Thing::Country => hue().rare,
            _ => hue().wanted,
        };
        let place = div()
            .flex_none()
            .w(px(height))
            .h(px(height))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.0))
            .border_1()
            .border_color(gpui::transparent_black())
            .text_size(px(height * 0.72))
            .line_height(px(height));
        match (standings.knows(*thing), marks.ever) {
            (false, _) => place,
            (_, Status::New) => place
                .bg(rgb(color))
                .text_color(rgb(hue().background))
                .child(*letter),
            (_, ever) => place
                .when(there, |d| d.border_color(rgb(color)))
                .text_color(rgb(match ever {
                    Status::Confirmed => hue().text_faint,
                    _ => hue().text_strong,
                }))
                .child(*letter),
        }
    });
    div().flex().flex_none().gap(px(1.0)).children(letters)
}

/// What of a line of the list has room in this width, at the usual size of letters.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Room {
    pub tone: bool,
    /// Whether the station is in the log, and which lists it is in.
    pub words: bool,
}

impl Room {
    pub fn of(width: f32) -> Self {
        Self {
            tone: width >= 560.0,
            words: width >= 420.0,
        }
    }
}

impl Station {
    pub fn ft8_wanted(&self) -> Wanted {
        Wanted::read(self.text(NEEDED))
    }

    pub fn set_ft8_wanted(&mut self, wanted: Wanted) {
        self.texts.insert(NEEDED, wanted.write());
        self.unsaved = true;
        self.look_up_worked();
    }

    /// The same as another program says it. It must not be a mistake that switches everything off.
    pub fn name_ft8_wanted(&mut self, text: &str) -> Result<(), String> {
        let wanted = Wanted::read(text);
        let written = wanted.write();
        let known = |part: &str| written.split(", ").any(|w| w == part);
        let mut parts = text.split(',').map(str::trim).filter(|p| !p.is_empty());
        if let Some(part) = parts.find(|p| !known(p)) {
            return Err(format!(
                "\"{part}\" is not known. It looks like Country 0, Grid 1 or unconfirmed"
            ));
        }
        self.set_ft8_wanted(wanted);
        Ok(())
    }

    pub fn toggle_ft8_wanted(&mut self, thing: Thing, step: Step) {
        let wanted = self.ft8_wanted();
        self.set_ft8_wanted(wanted.with(thing, step, !wanted.has(thing, step)));
    }

    /// What a contact with somebody would be worth on this frequency in Hz.
    pub fn ft8_worth(&self, call: &str, grid: &str, state: &str, frequency: f64) -> Worth {
        let about = About {
            grid,
            state,
            ..About::default()
        };
        let standings = self.standings(call, frequency, "FT8", &about);
        Worth {
            grid: grid.into(),
            state: state.into(),
            reason: self.ft8_wanted().reason(&standings),
            members: self.member_of(call),
            standings,
        }
    }

    /// The state of a station, if it said so in a contest or the callbook was asked before.
    pub(super) fn ft8_state_of(&self, call: &str, message: &Message) -> String {
        let said = match message {
            Message::Contest { rest, .. } => state_in(rest).map(String::from),
            _ => None,
        };
        let person = || self.facts_of(call).person.map(|p| p.state.clone());
        said.or_else(person).unwrap_or_default()
    }

    /// Whether the sender is one of those that shall be shown, apart from what the station is needed for.
    pub(super) fn is_ft8_wanted(&self, heard: &Heard) -> bool {
        let members = &heard.worth.members;
        let is_from = match self.option(FROM) {
            "LoTW users" => members.lotw.is_some(),
            "eQSL users" => members.eqsl,
            _ => true,
        };
        is_from && (!self.is_on(FRESH) || heard.worked != super::Worked::Same)
    }

    /// Tells about needed stations. With an empty logbook everybody would be one.
    pub(super) fn ring_ft8(&mut self, heard: &[Heard]) {
        if !self.is_on(ALARM) || self.award_log().contacts.is_empty() {
            return;
        }
        let own = self.text("Callsign").trim().to_uppercase();
        let now = now();
        self.ft8.rung.retain(|_, time| now - *time < QUIET);
        let mut told: Vec<(String, String)> = Vec::new();
        for h in heard {
            let (Some(call), Some(needed)) = (&h.call, h.worth.needed()) else {
                continue;
            };
            let key = (call.clone(), h.band());
            if *call == own || !self.is_ft8_wanted(h) || self.ft8.rung.contains_key(&key) {
                continue;
            }
            self.ft8.rung.insert(key, now);
            let mut text = vec![needed];
            text.extend(h.country.clone());
            text.push(format!("{} dB", h.report()));
            told.push((format!("{call} on {}", h.band()), text.join(", ")));
        }
        if told.len() > SEVERAL {
            let first = |t: &(String, String)| t.0.split(' ').next().unwrap_or("").to_string();
            let calls: Vec<_> = told.iter().map(first).take(12).collect();
            told = vec![(format!("{} needed stations", told.len()), calls.join(", "))];
        }
        for (title, text) in told {
            #[cfg(test)]
            self.ft8.told.push(format!("{title}. {text}"));
            self.say(format!("{title}. {text}"));
            self.watch.news.push(SystemNotification {
                tag: format!("ft8 {title}").into(),
                title: title.into(),
                body: text.into(),
                actions: Vec::new(),
            });
        }
    }

    /// Rings for everybody in the list, as if they were heard right now.
    #[cfg(test)]
    pub fn ring_ft8_again(&mut self) {
        let all: Vec<_> = self.ft8.heard.iter().cloned().collect();
        self.ring_ft8(&all);
    }

    /// Everything that a contact with the sender would bring, in one line.
    pub fn worth_of(&self, heard: &Heard) -> String {
        let mut all = Vec::new();
        for (thing, marks) in heard.worth.standings.known() {
            let new = Step::ALL.into_iter().find(|s| marks.on(*s) == Status::New);
            all.extend(new.map(|step| reason_words(thing, step).to_string()));
        }
        if all.is_empty() && heard.worth.standings.entity.is_some() {
            all.push("Nothing new".into());
        }
        all.join(", ")
    }

    /// Shows what counts as needed in the place of the list, or the list again.
    pub fn choose_ft8_needed(&mut self) {
        self.ft8.choosing = !self.ft8.choosing;
    }

    pub fn is_choosing_ft8(&self) -> bool {
        self.ft8.choosing
    }

    pub fn toggle_ft8_unconfirmed(&mut self) {
        let wanted = self.ft8_wanted();
        self.set_ft8_wanted(Wanted {
            unconfirmed: !wanted.unconfirmed,
            ..wanted
        });
    }

    pub(super) fn needed_state(&self) -> Value {
        json!({
            "what": self.text(NEEDED), "stations": self.option(FROM),
            "hide_in_log": self.is_on(FRESH), "alarm": self.is_on(ALARM),
        })
    }
}

/// When each station rang last, by callsign and band.
pub type Rung = HashMap<(String, String), f64>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_state_in_a_contest() {
        assert_eq!(state_in("599 MA"), Some("MA"));
        assert_eq!(state_in("R 559 CA"), Some("CA"));
        for other in ["599 0013", "2A ORG", "MA", "", "6A WI"] {
            assert_eq!(state_in(other), None, "{other}");
        }
    }

    #[test]
    fn says_what_is_not_confirmed() {
        let mut worth = Worth {
            reason: Some((Thing::Grid, Step::Band)),
            ..Worth::default()
        };
        assert_eq!(worth.needed().unwrap(), "New grid on this band");
        worth.standings.grid.band = Status::Worked;
        assert_eq!(worth.needed().unwrap(), "Grid, not confirmed on this band");
    }

    #[test]
    fn every_reason_has_words() {
        let mut all: Vec<_> = Thing::ALL
            .into_iter()
            .flat_map(|t| Step::ALL.map(|s| reason_words(t, s)))
            .collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 27);
        assert!(!usual().is_empty());
    }
}
