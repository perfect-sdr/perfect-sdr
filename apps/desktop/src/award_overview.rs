// SPDX-License-Identifier: MPL-2.0

//! The first page of the awards: what is earned, what is close, and what to do next. Every screen and the tool `awards`
//! show the same, so it is made here once. Also the plain words for the states of an award.

use std::rc::Rc;

use perfect_sdr_entity::{Award, Kind, Status};

use crate::award_lists::{CONTACTS, LIST, MAP, MATRIX, NEED_QSL, PART, TOTALS, View};
use crate::awards::{ALL, MISSING, SHOWN};
use crate::cluster::Worked;
use crate::records::plural;
use crate::station::{Screen, Station};

/// The parts of an award as the screens offer them. The matrix is in the lines of the list.
pub const SHOWN_PARTS: [&str; 4] = [LIST, CONTACTS, MAP, TOTALS];
/// Info button of the overview and of the way of an award.
pub const OVERVIEW_HELP: &str = "Awards overview";
pub const WAY: &str = "Way of an award";
/// Which awards the first page lists below its answers.
pub const LISTED: &str = "Awards listed";
pub const STARTED: &str = "Started";
pub const NOT_STARTED: &str = "Not started";
pub const LISTED_CHOICES: &[&str] = &[ALL, STARTED, NOT_STARTED];
pub const FIND_AWARD: &str = "Find an award";
/// As many awards as each answer shows at most.
pub const MOST: usize = 3;
/// So many missing things are still named one by one.
const NAMED: usize = 6;

/// States in words that need no knowledge of awards. The keys stay as files and tools know them.
pub fn plain(word: &'static str) -> &'static str {
    match word {
        NEED_QSL => "Not confirmed yet",
        "Not submitted" => "Ready to apply",
        "Submitted" => "Applied for",
        TOTALS => "By band and mode",
        MATRIX => "Table of bands",
        word => word,
    }
}

/// The state of one thing or contact. Somebody who worked a country waits for its confirmation.
pub fn plain_state(state: &'static str) -> &'static str {
    match state {
        "Worked" => "Not confirmed yet",
        "Submitted" => "Applied for",
        state => state,
    }
}

/// What a box of the way means, in a few words.
pub fn step_words(shown: &str) -> &'static str {
    match shown {
        MISSING => "never worked",
        "Worked" => "in the logbook",
        NEED_QSL => "no confirmation",
        "Confirmed" => "these count",
        "Not submitted" => "not sent in",
        "Submitted" => "sent in",
        "Granted" => "credit is given",
        _ => "",
    }
}

/// What an award collects, for the name of its list.
pub fn things_word(award: &Award) -> &'static str {
    match award.counts {
        Kind::Entity | Kind::European | Kind::CqCountry => "Countries",
        Kind::CqZone | Kind::ItuZone => "Zones",
        Kind::Continent => "Continents",
        Kind::State => "States",
        Kind::County => "Counties",
        Kind::Grid | Kind::OwnGrid => "Grids",
        Kind::Iota => "Islands",
        Kind::Pota | Kind::OwnPota | Kind::Wwff | Kind::OwnWwff => "Parks",
        Kind::Sota | Kind::OwnSota => "Summits",
        Kind::Prefix => "Prefixes",
        Kind::Call => "Callsigns",
        _ => LIST,
    }
}

/// The group of an award on the first page.
pub fn group_word(award: &Award) -> &'static str {
    match award.counts {
        Kind::Entity | Kind::European | Kind::CqCountry | Kind::Prefix => "Countries and prefixes",
        Kind::CqZone | Kind::ItuZone | Kind::Continent => "Zones and continents",
        // Prefectures, cities and districts of Japan.
        _ if award.within == [339] => "Japan",
        Kind::State | Kind::County => "States and provinces",
        Kind::Grid | Kind::OwnGrid => "Grid squares",
        Kind::Iota | Kind::Pota | Kind::OwnPota | Kind::Wwff | Kind::OwnWwff => "Parks and islands",
        Kind::Sota | Kind::OwnSota => "Summits",
        Kind::Jcc | Kind::Jcg | Kind::Ku | Kind::Aja => "Japan",
        _ => "Others",
    }
}

/// The name of a part on the screen.
pub fn part_word(award: &Award, part: &'static str) -> &'static str {
    match part {
        LIST => things_word(award),
        part => plain(part),
    }
}

/// An award that is complete.
#[derive(Clone, Debug, PartialEq)]
pub struct Earned {
    pub id: String,
    pub short: String,
    pub name: String,
    pub words: String,
    /// Nobody has sent it in yet, as far as the logbook knows.
    pub to_apply: bool,
    pub link: String,
}

/// An award that is on its way.
#[derive(Clone, Debug, PartialEq)]
pub struct Near {
    pub id: String,
    pub short: String,
    pub name: String,
    pub have: usize,
    pub need: usize,
    pub part: f32,
    pub words: String,
}

/// An award in the list of all.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub id: String,
    pub short: String,
    pub name: String,
    pub words: String,
    pub part: f32,
    pub done: bool,
    pub started: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    /// Opens the things of an award that nobody has confirmed yet.
    Confirm(String),
    Spots,
    /// Opens an award with what can be sent in.
    Apply(String),
    Guide,
}

impl Deed {
    pub fn label(&self) -> &'static str {
        match self {
            Deed::Confirm(_) => "Show them",
            Deed::Spots => "Open DX spots",
            Deed::Apply(_) => "Show it",
            Deed::Guide => "Open the guide",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub title: String,
    pub words: String,
    pub deed: Deed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overview {
    pub earned: Vec<Earned>,
    pub near: Vec<Near>,
    pub steps: Vec<Step>,
    /// Awards with at least one contact, and all that are shown.
    pub started: usize,
    pub all: usize,
}

impl Overview {
    pub fn earned_words(&self) -> String {
        match self.earned.len() {
            0 => "No award is complete yet".into(),
            1 => "1 award is earned".into(),
            n => format!("{n} awards are earned"),
        }
    }

    pub fn near_words(&self) -> String {
        match self.near.len() {
            0 => "Nothing has begun yet".into(),
            1 => "1 award is on its way".into(),
            n => format!("{n} awards are nearest"),
        }
    }

    pub fn steps_words(&self) -> String {
        match self.steps.len() {
            1 => "1 step".into(),
            n => format!("{n} steps, the shortest way first"),
        }
    }
}

impl Station {
    /// The three answers of the first page, counted with the bands, modes and days that are chosen.
    pub fn award_overview(&self) -> Rc<Overview> {
        let filter = self.award_filter();
        let all = self.awards();
        let hidden = self.hidden_awards();
        let mut overview = Overview::default();
        let mut near: Vec<(Near, usize)> = Vec::new();
        for award in all.0.iter().filter(|a| !hidden.contains(&a.id)) {
            overview.all += 1;
            let tally = self.tally(award, filter);
            let Some(score) = tally.scores.first() else {
                continue;
            };
            if tally.scores.iter().any(|s| s.worked > 0) {
                overview.started += 1;
            }
            let totals = self.award_rows(award, filter)[0].totals;
            if tally.is_done(award) {
                let to_apply = totals.submitted + totals.granted == 0;
                let words = match (to_apply, totals.granted > 0) {
                    (true, _) => "Everything is confirmed. You have not applied for it yet.",
                    (_, true) => "Credit is given.",
                    _ => "Applied for.",
                };
                overview.earned.push(Earned {
                    id: award.id.clone(),
                    short: award.short.clone(),
                    name: award.name.clone(),
                    words: words.into(),
                    to_apply,
                    link: award.link.clone(),
                });
                continue;
            }
            // Awards for each band have no single number to be close to.
            let (Some(need), false) = (score.need, award.counts_cells()) else {
                continue;
            };
            if score.worked == 0 {
                continue;
            }
            let part = self.award_part(award, &tally);
            let waiting = totals.need_qsl;
            let to_go = need.saturating_sub(score.confirmed);
            let words = match () {
                _ if waiting >= to_go => match waiting {
                    1 => "1 is worked, its confirmation is missing".to_string(),
                    n => format!("{n} are worked, their confirmation is missing"),
                },
                _ if waiting > 0 => format!(
                    "{waiting} wait for their confirmation, {} more to go",
                    to_go - waiting
                ),
                _ => self.to_go_words(award, to_go, totals.missing),
            };
            let one = Near {
                id: award.id.clone(),
                short: award.short.clone(),
                name: award.name.clone(),
                have: score.confirmed,
                need,
                part,
                words,
            };
            near.push((one, waiting));
        }
        near.sort_by(|a, b| b.0.part.total_cmp(&a.0.part));
        // The shortest way: confirmations that are only waited for.
        let confirm = near.iter().find(|(_, waiting)| *waiting > 0);
        if let Some((one, waiting)) = confirm {
            let reach = (one.have + waiting).min(one.need);
            overview.steps.push(Step {
                title: match waiting {
                    1 => "Ask for 1 confirmation".into(),
                    n => format!("Ask for {n} confirmations"),
                },
                words: match reach >= one.need {
                    true => format!("They are worked already. Then {} is complete.", one.short),
                    false => format!(
                        "They are worked already. Then {} has {reach} of {}.",
                        one.short, one.need
                    ),
                },
                deed: Deed::Confirm(one.id.clone()),
            });
        }
        let on_air = self.needed_on_air();
        if !on_air.is_empty() {
            let calls: Vec<&str> = on_air.iter().take(2).map(|c| c.as_str()).collect();
            let more = on_air.len() - calls.len();
            overview.steps.push(Step {
                title: match on_air.len() {
                    1 => "1 station that you need is on the air".into(),
                    n => format!("{n} stations that you need are on the air"),
                },
                words: match more {
                    0 => calls.join(", "),
                    more => format!("{} and {more} more", calls.join(", ")),
                },
                deed: Deed::Spots,
            });
        }
        let ready: Vec<&Earned> = overview.earned.iter().filter(|e| e.to_apply).collect();
        if let Some(first) = ready.first() {
            let names: Vec<&str> = ready.iter().take(2).map(|e| e.short.as_str()).collect();
            overview.steps.push(Step {
                title: format!("Apply for {}", names.join(", ")),
                words: "All contacts are confirmed. Save or print the list for the application."
                    .into(),
                deed: Deed::Apply(first.id.clone()),
            });
        }
        if overview.steps.is_empty() {
            overview.steps.push(Step {
                title: "Make contacts".into(),
                words: "Every contact in the logbook is counted here by itself. The guide shows what to say and when a contact counts.".into(),
                deed: Deed::Guide,
            });
        }
        overview.near = near.into_iter().take(MOST).map(|n| n.0).collect();
        Rc::new(overview)
    }

    /// Never replace a live suggestion or a filtered log with the introductory example.
    pub(crate) fn show_first_award(&self, overview: &Overview) -> bool {
        self.award_log().contacts.is_empty()
            && matches!(
                overview.steps.as_slice(),
                [Step {
                    deed: Deed::Guide,
                    ..
                }]
            )
            && !self.is_award_hidden("wac")
            && self.award("wac").is_some()
    }

    /// The awards of the first page in their groups, with how far each one is: its words, its part, and whether it is
    /// complete.
    pub fn listed_awards(&self) -> Vec<(&'static str, Vec<Listed>)> {
        let filter = self.award_filter();
        let all = self.awards();
        let hidden = self.hidden_awards();
        let (listed, find) = (
            self.option(LISTED),
            self.text(FIND_AWARD).trim().to_uppercase(),
        );
        let mut groups: Vec<(&'static str, Vec<Listed>)> = Vec::new();
        for award in all.0.iter().filter(|a| !hidden.contains(&a.id)) {
            let tally = self.tally(award, filter);
            let started = tally.scores.iter().any(|s| s.worked > 0);
            let fits = match listed {
                STARTED => started,
                NOT_STARTED => !started,
                _ => true,
            };
            let found = find.split_whitespace().all(|w| {
                award.short.to_uppercase().contains(w) || award.name.to_uppercase().contains(w)
            });
            if !fits || !found {
                continue;
            }
            let one = Listed {
                id: award.id.clone(),
                short: award.short.clone(),
                name: award.name.clone(),
                words: self.award_words(award, &tally),
                part: self.award_part(award, &tally),
                done: tally.is_done(award),
                started,
            };
            let group = group_word(award);
            match groups.iter_mut().find(|g| g.0 == group) {
                Some(g) => g.1.push(one),
                None => groups.push((group, vec![one])),
            }
        }
        groups
    }

    /// How many are missing, with their names if they are few.
    fn to_go_words(&self, award: &Award, to_go: usize, missing: Option<usize>) -> String {
        let few = missing.is_some_and(|m| m > 0 && m <= NAMED);
        let names = few.then(|| {
            let view = View {
                shown: MISSING,
                ..View::new(self.award_filter())
            };
            let things = self.award_things(award, &view);
            let names = things.iter().filter(|t| t.status == Status::New);
            let names: Vec<String> = names
                .map(|t| match t.name.is_empty() {
                    true => t.key.clone(),
                    false => t.name.clone(),
                })
                .collect();
            names.join(", ")
        });
        match names.filter(|n| !n.is_empty()) {
            Some(names) => format!("{to_go} to go: {names}"),
            None => format!("{to_go} to go"),
        }
    }

    /// Callsigns of DX spots that would bring a new country, band or mode, the newest first.
    pub fn needed_on_air(&self) -> Vec<String> {
        let mut calls: Vec<String> = Vec::new();
        for spot in self.cluster.spots.iter() {
            let worth = self.worked(spot);
            let new = matches!(worth, Worked::Country | Worked::Band | Worked::Mode);
            if new && !calls.contains(&spot.call) {
                calls.push(spot.call.clone());
            }
        }
        calls
    }

    /// Does what the button of a step says.
    pub fn do_award_step(&mut self, deed: &Deed) {
        match deed {
            Deed::Confirm(id) => {
                self.choose_award(id);
                self.set_option(SHOWN, NEED_QSL);
            }
            Deed::Apply(id) => {
                self.choose_award(id);
                self.set_option(SHOWN, "Not submitted");
            }
            Deed::Spots => self.show(Screen::Spots),
            Deed::Guide => self.open_contact_guide(),
        }
    }

    /// Back to the first page.
    pub fn show_award_overview(&mut self) {
        self.close_lookup();
        self.set_option(crate::awards::VIEW, crate::awards::OVERVIEW);
    }

    /// A box of the way lists what it counts, and a second press lists everything again.
    pub fn press_award_step(&mut self, shown: &'static str) {
        let now = self.option(SHOWN);
        self.set_option(SHOWN, if now == shown { ALL } else { shown });
        if !SHOWN_PARTS[..3].contains(&self.option(PART)) {
            self.set_option(PART, LIST);
        }
        self.awards.look.thing = None;
        self.awards.look.chosen.clear();
    }

    /// Chooses a thing of the list and leaves the list open, with its contacts beside it.
    pub fn look_at_award_thing(&mut self, key: &str) {
        let same = self.awards.look.thing.as_deref() == Some(key);
        self.awards.look.thing = (!same).then(|| key.to_string());
        self.awards.look.chosen.clear();
        // What the buttons beside the list do, they do with all its contacts unless some are ticked off.
        if !same {
            self.choose_all_award_contacts();
        }
    }

    /// Ticks every contact that waits for its confirmation and opens the cards for them.
    pub fn ask_for_confirmations(&mut self) {
        let Some(award) = self.open_award() else {
            return;
        };
        let view = View {
            shown: NEED_QSL,
            thing: None,
            ..self.award_view()
        };
        let contacts = self.award_contacts(&award, &view);
        let ids: Vec<String> = contacts.iter().map(|m| m.id.clone()).collect();
        let result = self.cards_for(&ids);
        self.tell(result);
    }

    /// The numbers of the award that is open, in a sentence for its first line.
    pub fn award_sum_words(&self, award: &Award) -> String {
        let tally = self.tally(award, self.award_filter());
        let mut words = self.award_words(award, &tally);
        let next: Vec<String> = award.levels.iter().take(3).map(|l| l.to_string()).collect();
        if !next.is_empty() && !award.counts_cells() {
            words = format!("{words}, then {}", next.join("/"));
        }
        words
    }

    pub fn award_overview_json(&self) -> serde_json::Value {
        let o = self.award_overview();
        serde_json::json!({
            "earned": o.earned.iter().map(|e| serde_json::json!({
                "award": e.short, "name": e.name, "state": e.words, "rules": e.link,
            })).collect::<Vec<_>>(),
            "close_to": o.near.iter().map(|n| serde_json::json!({
                "award": n.short, "name": n.name, "confirmed": n.have, "needed": n.need, "missing": n.words,
            })).collect::<Vec<_>>(),
            "next_steps": o.steps.iter().map(|s| serde_json::json!({
                "step": s.title, "about": s.words,
            })).collect::<Vec<_>>(),
            "awards_started": o.started,
            "awards": o.all,
        })
    }
}

/// How many contacts the logbook has, for the line beside the title.
pub fn log_words(station: &Station) -> String {
    let log = station.award_log();
    let call = station.only_logged_as().map(str::to_string);
    let call = call.unwrap_or_else(|| station.first_callsign());
    let count = plural(log.contacts.len(), "contact");
    match call.is_empty() {
        true => format!("{count} in the logbook"),
        false => format!("{call} \u{b7} {count} in the logbook"),
    }
}

pub const HELP: &[(&str, &str)] = &[
    (
        OVERVIEW_HELP,
        "The first page answers three questions from your logbook. Earned: every confirmation that the award asks for is there. Close: the awards with the largest part done. Next: what brings you forward fastest. Press an award to see what is behind it.",
    ),
    (
        LISTED,
        "All awards, only those with at least one contact, or only those that have not begun.",
    ),
    (
        FIND_AWARD,
        "A part of the short or the long name of an award.",
    ),
    (
        WAY,
        "The way of a country, zone or park through an award. Worked: it is in your logbook. Not confirmed yet: the other station has not confirmed the contact by a card or an online log. Confirmed: it counts. Ready to apply: confirmed and not sent to the sponsor of the award yet. Applied for and Granted are marks that you set yourself when you send in an application and when it is accepted. Press a box to list what it counts, press it again to list everything.",
    ),
];
