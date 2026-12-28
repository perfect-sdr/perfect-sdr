// SPDX-License-Identifier: MPL-2.0

//! Rings when something somebody waits for is in a received text: a callsign, a prefix, words such as CQ DX, the own
//! callsign or a new country.

use std::collections::{BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

use gpui::{Context, Div, SharedString, SystemNotification, div, px, rgb};
use perfect_sdr_logbook::capitals;

use super::history::HeardText;
use super::words;
use crate::cluster::Worked;
use crate::screen::mhz;
use crate::sounds::Kind;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// All of them in one line. One that is off has a minus in front of it.
pub const ALARMS: &str = "Text alarms";
/// The field for another one.
pub const NEW: &str = "New text alarm";
/// The switches.
pub const OWN: &str = "Alarm for my callsign";
pub const COUNTRIES: &str = "Alarm for new countries in text";
pub const NOTIFY: &str = "Message for text alarms";

/// What is there at the first start. It is off, because a band is full of it.
pub const USUAL: &str = "-CQ, -CQ DX";

pub const HELP: &[(&str, &str)] = &[
    (
        ALARMS,
        "Rings when one of these is read in the digital modes or in Morse code, and lets its line stand out. Separate them with commas: words such as CQ DX, callsigns, or the beginning of callsigns with a star, such as 3Y*. A minus in front switches one off. Each rings once in ten minutes for a frequency.",
    ),
    (
        NEW,
        "A word, several words, a callsign or its beginning with a star, such as 3Y*. Enter adds it to the list.",
    ),
    (
        OWN,
        "Rings when somebody sends your callsign in a digital mode or in Morse code. What you send yourself does not count.",
    ),
    (
        COUNTRIES,
        "Rings when a station of a country is read that is not in your logbook yet. It needs at least one contact in the logbook.",
    ),
    (
        NOTIFY,
        "Shows an alarm of a text also as a message of the system, so that you see it while another program is in front.",
    ),
];

/// The same alarm on the same frequency rings again after so many seconds.
const AGAIN: f64 = 600.0;
/// Frequencies as close as this, in Hz, are the same signal.
const NEAR: f64 = 200.0;
/// Letters of the text in a message.
const SAID: usize = 60;

/// So many texts are remembered with whether an alarm is in them.
const REMEMBERED: usize = 2000;

/// An alarm and whether it is on.
pub type Alarm = (String, bool);

fn read(text: &str) -> Vec<Alarm> {
    let parts = text.split([',', ';']).map(str::trim);
    let alarms = parts.map(|part| match part.strip_prefix('-') {
        Some(rest) => (tidy(rest), false),
        None => (tidy(part), true),
    });
    // A star alone would ring for everything.
    let useful = |a: &Alarm| a.0.chars().any(char::is_alphanumeric);
    alarms.filter(useful).collect()
}

fn write(alarms: &[Alarm]) -> String {
    let parts = alarms.iter().map(|(name, on)| match on {
        true => name.clone(),
        false => format!("-{name}"),
    });
    parts.collect::<Vec<_>>().join(", ")
}

/// In capital letters with single spaces.
fn tidy(name: &str) -> String {
    let name = capitals(&name.replace([',', ';'], " "));
    let name = name.trim_start_matches('-');
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether what was waited for is in the text. A pattern only looks at callsigns that make sense, because noise has
/// every beginning.
fn is_in(alarm: &str, words: &[&str], calls: &BTreeSet<String>) -> bool {
    if let Some(start) = alarm.strip_suffix('*') {
        let parts = calls.iter().flat_map(|c| c.split('/').chain([c.as_str()]));
        return parts.into_iter().any(|p| p.starts_with(start));
    }
    let wanted: Vec<&str> = alarm.split(' ').collect();
    let is_same = |part: &[&str]| part == wanted;
    words.windows(wanted.len()).any(is_same)
        // Somebody who waits for Q1ABC also wants DL/Q1ABC/P.
        || calls.iter().any(|c| c.split('/').any(|p| p == alarm))
}

/// What rang, and where and when.
#[derive(Default)]
pub struct Rung(HashMap<String, Vec<(f64, f64)>>);

impl Rung {
    /// Whether this may ring now.
    fn may(&mut self, what: &str, hz: f64, now: f64) -> bool {
        let before = self.0.entry(what.into()).or_default();
        before.retain(|b| (now - b.1).abs() < AGAIN);
        let is_new = !before.iter().any(|b| (b.0 - hz).abs() < NEAR);
        if is_new {
            before.push((hz, now));
        }
        is_new
    }
}

impl Station {
    pub fn text_alarms(&self) -> Vec<Alarm> {
        read(self.text(ALARMS))
    }

    fn keep_alarms(&mut self, alarms: &[Alarm]) {
        self.texts.insert(ALARMS, write(alarms));
        self.unsaved = true;
    }

    pub fn toggle_text_alarm(&mut self, name: &str) {
        let mut alarms = self.text_alarms();
        for alarm in alarms.iter_mut().filter(|a| a.0 == name) {
            alarm.1 = !alarm.1;
        }
        self.keep_alarms(&alarms);
    }

    pub fn remove_text_alarm(&mut self, name: &str) {
        let mut alarms = self.text_alarms();
        alarms.retain(|a| a.0 != name);
        self.keep_alarms(&alarms);
    }

    /// Adds what was typed, or switches it on if it is there already.
    pub fn add_text_alarm(&mut self) {
        let mut alarms = self.text_alarms();
        for (name, _) in read(self.text(NEW)) {
            match alarms.iter_mut().find(|a| a.0 == name) {
                Some(alarm) => alarm.1 = true,
                None => alarms.push((name, true)),
            }
        }
        self.keep_alarms(&alarms);
        self.texts.insert(NEW, String::new());
    }

    /// Everything somebody waits for that is in this text.
    fn alarms_in(&self, text: &str) -> Vec<String> {
        let alarms = self.text_alarms();
        let own = self.text("Callsign").trim().to_uppercase();
        let (is_own, is_new) = (self.is_on(OWN) && !own.is_empty(), self.is_on(COUNTRIES));
        if !is_own && !is_new && alarms.iter().all(|a| !a.1) {
            return Vec::new();
        }
        let whole = text.to_uppercase();
        let is_part = |c: char| c.is_alphanumeric() || c == '/';
        let parts = whole.split(|c| !is_part(c)).filter(|w| !w.is_empty());
        let parts: Vec<&str> = parts.collect();
        let calls: BTreeSet<String> = words::found(text).into_iter().map(|f| f.call).collect();
        let on = alarms.into_iter().filter(|a| a.1).map(|a| a.0);
        let mut found: Vec<String> = on.filter(|a| is_in(a, &parts, &calls)).collect();
        if is_own && parts.iter().any(|w| super::history::is_own(w, &own)) {
            found.push(own);
        }
        // With an empty logbook every country would be new.
        if is_new && !self.award_log().contacts.is_empty() {
            let mut countries: Vec<String> = calls
                .iter()
                .map(|c| self.worked_word(c))
                .filter(|m| m.worked == Worked::Country)
                .map(|m| m.country)
                .collect();
            countries.dedup();
            found.extend(countries);
        }
        found
    }

    /// Whether something somebody waits for is in this text, so that its line and its signal are to stand out. Every
    /// picture asks it of every line, so the answers are remembered.
    pub fn alarm_in(&self, text: &str) -> bool {
        let mut hasher = DefaultHasher::new();
        for name in [ALARMS, "Callsign"] {
            self.text(name).hash(&mut hasher);
        }
        let switches = [self.is_on(OWN), self.is_on(COUNTRIES)];
        (switches, self.contacts.len(), text).hash(&mut hasher);
        let known = &self.digital.loud;
        let hash = hasher.finish();
        if let Some(is_loud) = known.borrow().get(&hash) {
            return *is_loud;
        }
        let is_loud = !self.alarms_in(text).is_empty();
        let mut known = known.borrow_mut();
        if known.len() > REMEMBERED {
            known.clear();
        }
        known.insert(hash, is_loud);
        is_loud
    }

    /// Rings for what came to a text. `calls` are the callsigns in it.
    pub(super) fn ring_for_text(&mut self, heard: &HeardText, new: &str, calls: &BTreeSet<String>) {
        // What one sends oneself is read too.
        if self.is_outgoing() {
            return;
        }
        // A callsign that is sure only now was maybe read before the part that is new.
        let known: Vec<&str> = calls.iter().map(String::as_str).collect();
        let more = known.iter().map(|c| format!(" DE {c}")).collect::<String>();
        for what in self.alarms_in(&format!("{new} {more}")) {
            if !self.digital.rung.may(&what, heard.hz, now()) {
                continue;
            }
            let title = format!("Alarm: {}", raw(format!("{what}, {}", heard.mode)));
            let said = super::tail(new, SAID);
            let text = raw(format!("{} MHz: {}", mhz(heard.hz), said.trim()));
            self.say(format!("{title}, {text}"));
            let is_own =
                super::history::is_own(&what, &self.text("Callsign").trim().to_uppercase());
            self.ring_for(if is_own { Kind::Message } else { Kind::Alarm });
            #[cfg(test)]
            self.digital.rang.push(what.clone());
            if self.is_on(NOTIFY) {
                self.watch.news.push(SystemNotification {
                    tag: SharedString::from(format!("text {what}")),
                    title: crate::words::t(title),
                    body: crate::words::t(text),
                    actions: Vec::new(),
                });
            }
        }
    }

    /// The list of the alarms with a switch for each.
    pub fn digital_alarms(&self, cx: &mut Context<Self>) -> Div {
        let small = |d: Div| d.text_size(px(small()));
        let rows: Vec<_> = self
            .text_alarms()
            .into_iter()
            .enumerate()
            .map(|(i, (name, on))| {
                let (switched, removed) = (name.clone(), name.clone());
                row()
                    .flex_none()
                    .min_h(px(tap(27.0)))
                    .gap(px(tight(8.0)))
                    .child(
                        checkbox(("text alarm", i), on)
                            .named(raw(&name))
                            .on_click(Self::act(cx, move |s| s.toggle_text_alarm(&switched))),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(raw(&name)))
                    .child(
                        close(("remove text alarm", i))
                            .named("Remove")
                            .on_click(Self::act(cx, move |s| s.remove_text_alarm(&removed))),
                    )
            })
            .collect();
        let switches = [
            (OWN, "My callsign"),
            (COUNTRIES, "New countries"),
            (NOTIFY, "Message of the system"),
        ];
        let switches = switches.map(|(key, label)| {
            row()
                .flex_none()
                .min_h(px(tap(27.0)))
                .gap(px(tight(8.0)))
                .child(
                    checkbox(key, self.is_on(key))
                        .named(label)
                        .on_click(Self::act(cx, move |s| s.toggle(key))),
                )
                .child(self.label(label, key, cx).flex_1())
        });
        let is_empty = rows.is_empty();
        column()
            .min_h_0()
            .gap(px(tight(6.0)))
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(6.0)))
                    .child(bold("Alarms"))
                    .children(self.info(ALARMS, cx)),
            )
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(6.0)))
                    .child(
                        div()
                            .flex_1()
                            .child(self.field(NEW, "CQ DX, Q1ABC or 3Y*", cx)),
                    )
                    .child(
                        button("add text alarm", "Add", false)
                            .on_click(Self::act(cx, Self::add_text_alarm)),
                    ),
            )
            .when(is_empty, |d| {
                d.child(small(dim("There is no alarm for words yet.")))
            })
            .children(rows)
            .child(rule().bg(rgb(hue().line)))
            .children(switches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_holds_all_alarms() {
        let alarms = read("cq,  -cq  dx; 3y*, *, , -");
        let of = |name: &str, on| (name.to_string(), on);
        assert_eq!(
            alarms,
            [of("CQ", true), of("CQ DX", false), of("3Y*", true)]
        );
        assert_eq!(read(&write(&alarms)), alarms);
        assert!(read(USUAL).iter().all(|a| !a.1));
    }

    #[test]
    fn words_callsigns_and_beginnings_ring() {
        let calls = BTreeSet::from(["DL/Q1ABC/P".to_string(), "Q9XYZ".into()]);
        let words = ["CQ", "CQ", "DX", "DE", "DL/Q1ABC/P", "Q9XYZ", "Q8"];
        for (alarm, rings) in [
            ("CQ", true),
            ("CQ DX", true),
            ("DX CQ", false),
            ("Q1ABC", true),
            ("Q1*", true),
            ("DL/*", true),
            ("Q9XY", false),
            // That is only noise.
            ("Q8*", false),
            ("C", false),
        ] {
            assert_eq!(is_in(alarm, &words, &calls), rings, "{alarm}");
        }
    }

    #[test]
    fn rings_once_for_a_signal() {
        let mut rung = Rung::default();
        assert!(rung.may("CQ", 14_070_500.0, 1e9));
        assert!(!rung.may("CQ", 14_070_520.0, 1e9 + 60.0));
        assert!(rung.may("CQ", 14_071_500.0, 1e9 + 60.0));
        assert!(rung.may("CQ DX", 14_070_500.0, 1e9 + 60.0));
        assert!(rung.may("CQ", 14_070_500.0, 1e9 + 700.0));
    }
}
