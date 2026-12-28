// SPDX-License-Identifier: MPL-2.0

//! A transceiver that works through a satellite: it gets both frequencies with the Doppler shift, the modes and the
//! tone, and after the pass everything it had before.
//!
//! [`Goal`] is what a radio should be, and a [`Hand`] turns its knobs until it is. What a radio cannot do it does not
//! have in its portrait, and then the hand says so once. The frequencies themselves come from `sat/tuning.rs`.
//!
//! A radio with only one frequency goes to the send frequency when the person keys it through the app, and is keyed
//! only when it says that it is there: it would otherwise send on the frequency of the satellite.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use perfect_sdr_rig::{Address, Kind, Protocol, like};

use super::beside::{SHOWN, UPLINK};
use super::setup::{KEYING, VOX};
use super::*;
use crate::choice::At;
use crate::orbit::SATELLITES;
use crate::sat::tuning::{DOWNLINK, Link, MODES, RECEIVER as APP, SATELLITE_MODE, TONES};

/// Where a frequency can go.
pub const MAIN: &str = "Main frequency";
pub const SECOND: &str = "Second frequency";
pub const SUB: &str = "Sub band";
pub const XIT: &str = "XIT";
pub const SWAPS: &str = "Main frequency while sending";

/// The radio still has another frequency after this time, in seconds, so nothing is sent.
const PATIENCE: f64 = 3.0;
/// It is there if it is not further away than this, because some radios round. In Hz.
const THERE: f64 = 150.0;
/// A radio that is so far from what it was told did not take it, in Hz.
const REFUSED: f64 = 50e3;
/// A change larger than this does not wait, because it was made by hand, in Hz.
const BY_HAND: f64 = 500.0;
/// After somebody has turned the knob, it is theirs for this long.
const THEIRS: Duration = Duration::from_millis(1200);
/// Both ways are in one band if they are not further apart, in Hz.
const ONE_BAND: f64 = 30e6;
/// What a radio is asked for one after the other is known after this time, in seconds. The rest it does not have.
const TELLS_WITHIN: f64 = 5.0;
/// A control that was set and has no value after this time was refused, in seconds.
const TAKES_WITHIN: f64 = 1.5;
/// The controls that a satellite needs.
const NEEDED: [&str; 10] = [
    "satellite",
    "split",
    "b",
    "b_mode",
    "sub",
    "sub_mode",
    "tone",
    "tone_hz",
    "xit",
    "xit_offset",
];
/// How long the tone is sent that switches a satellite on, and how long the radio may take to begin, in seconds.
const ARMING: f64 = 2.0;
const ARMS_WITHIN: f64 = 8.0;

/// What a radio should be for the satellite. What is not given stays as it is.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Goal {
    pub main: Option<(f64, Mode)>,
    pub second: Option<(f64, Mode)>,
    pub sub: Option<(f64, Mode)>,
    /// Reached with XIT.
    pub beside: Option<f64>,
    pub split: bool,
    pub satellite: bool,
    pub tone: Option<f64>,
}

impl Goal {
    /// What cannot change without beginning anew.
    fn shape(&self) -> [bool; 6] {
        [
            self.main.is_some(),
            self.second.is_some(),
            self.sub.is_some(),
            self.beside.is_some(),
            self.split,
            self.satellite,
        ]
    }
}

/// How often and how exactly a radio is tuned.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub least: f64,
    pub every: f64,
    pub modes: bool,
}

/// How a radio was before the satellite came.
struct Before {
    hz: Option<f64>,
    mode: Option<String>,
    values: BTreeMap<String, f64>,
}

#[derive(Default)]
pub struct Hand {
    before: Option<Before>,
    shape: [bool; 6],
    /// What it was told last, by the names of its controls; `a` is the main frequency.
    sent: BTreeMap<&'static str, (f64, Instant)>,
    modes: BTreeMap<&'static str, Mode>,
    /// What it would need and does not have.
    missing: BTreeSet<&'static str>,
    refused: Option<f64>,
    /// What the main frequency was at the last look, once it had answered.
    seen: Option<f64>,
    turned: Option<Instant>,
    /// Since when the radio is connected.
    connected: Option<Instant>,
}

/// Whether a radio has this control and lets it be set.
pub fn has(status: &Status, name: &str) -> bool {
    let all = &status.portrait.controls;
    all.iter().any(|c| c.name == name && c.settable)
}

/// The same, and the radio has told its value. Files for many models know more than each of them has.
fn tells(status: &Status, name: &str) -> bool {
    has(status, name) && status.values.contains_key(name)
}

fn kind<'a>(status: &'a Status, name: &str) -> Option<&'a Kind> {
    let all = &status.portrait.controls;
    all.iter().find(|c| c.name == name).map(|c| &c.kind)
}

/// The value of a choice between modes or tones, or the number itself.
fn value_for(kind: &Kind, fits: impl Fn(&str) -> bool, number: f64) -> Option<f64> {
    match kind {
        Kind::Choice(all) => all.iter().position(|c| fits(c)).map(|i| i as f64),
        _ => Some(number),
    }
}

impl Hand {
    pub fn holds(&self) -> bool {
        self.before.is_some()
    }

    /// Whether the main frequency belongs to the satellite now.
    pub fn holds_main(&self) -> bool {
        self.holds() && self.sent.contains_key("a")
    }

    /// The connection is gone.
    pub(super) fn lose(&mut self) {
        self.forget();
        self.connected = None;
    }

    /// Whether it is known what the radio has.
    pub(super) fn knows(&mut self, status: &Status) -> bool {
        let since = *self.connected.get_or_insert_with(Instant::now);
        let all = NEEDED.iter().filter(|n| has(status, n));
        since.elapsed().as_secs_f64() > TELLS_WITHIN || all.clone().all(|n| tells(status, n))
    }

    /// The radio has to hear everything again.
    fn forget(&mut self) {
        self.sent.clear();
        self.modes.clear();
        self.seen = None;
    }

    fn put(&mut self, rig: &Rig, status: &Status, name: &'static str, value: f64, pace: Pace) {
        if !has(status, name) && name != "a" {
            self.missing.insert(name);
            return;
        }
        if let Some((sent, at)) = self.sent.get(name) {
            let silent = name != "a" && !status.values.contains_key(name);
            if silent && at.elapsed().as_secs_f64() > TAKES_WITHIN {
                self.missing.insert(name);
                return;
            }
            let far = (sent - value).abs();
            if far < pace.least || far < BY_HAND && at.elapsed().as_secs_f64() < pace.every {
                return;
            }
        }
        if name == "a" {
            rig.set_frequency(value);
            self.seen = None;
        } else if rig.set(name, value).is_err() {
            self.missing.insert(name);
        }
        self.sent.insert(name, (value, Instant::now()));
    }

    /// Something that is only ever set once, such as a switch.
    fn once(&mut self, rig: &Rig, status: &Status, name: &'static str, value: f64) {
        if self.sent.get(name).is_none_or(|s| s.0 != value) {
            let at_once = Pace {
                least: 0.0,
                every: 0.0,
                modes: true,
            };
            self.put(rig, status, name, value, at_once);
        }
    }

    fn mode(&mut self, rig: &Rig, status: &Status, name: &'static str, mode: Mode, pace: Pace) {
        if !pace.modes || self.modes.get(name) == Some(&mode) {
            return;
        }
        self.modes.insert(name, mode);
        if name == "mode" {
            // Its data modes sound the same and stay.
            let now = status.mode.as_ref().and_then(|m| m.like);
            if now != Some(for_radio(mode)) {
                rig.set_mode(for_radio(mode));
            }
            return;
        }
        let fits = |c: &str| like(c) == Some(for_radio(mode));
        match kind(status, name).and_then(|k| value_for(k, fits, f64::NAN)) {
            Some(value) if value.is_finite() => self.once(rig, status, name, value),
            _ => _ = self.missing.insert(name),
        }
    }

    /// Turns the radio towards the goal, as far as it is not there yet.
    pub fn work(&mut self, rig: &Rig, status: &Status, goal: &Goal, pace: Pace) {
        if !status.settled {
            return;
        }
        if self.holds() && self.shape != goal.shape() {
            // It goes on from what it was.
            return self.leave(rig, status);
        }
        if self.before.is_none() {
            // Otherwise it would not be known what to put back.
            if !self.knows(status) {
                return;
            }
            self.before = Some(Before {
                hz: status.frequency,
                mode: status.mode.as_ref().map(|m| m.name.clone()),
                values: status.values.clone(),
            });
            (self.shape, self.refused) = (goal.shape(), None);
            self.missing.clear();
            self.forget();
        }
        if goal.satellite {
            self.once(rig, status, "satellite", 1.0);
        }
        if let Some((hz, mode)) = goal.main {
            self.mode(rig, status, "mode", mode, pace);
            let theirs = self.turned.is_some_and(|t| t.elapsed() < THEIRS);
            let refused = self.refused.is_some_and(|r| (r - hz).abs() < REFUSED);
            if !theirs && !refused {
                self.put(rig, status, "a", hz, pace);
            }
        }
        if let Some((hz, mode)) = goal.sub {
            let name = if has(status, "sub_mode") {
                "sub_mode"
            } else {
                "b_mode"
            };
            self.mode(rig, status, name, mode, pace);
            self.put(rig, status, "sub", hz, pace);
        }
        if let Some((hz, mode)) = goal.second {
            self.mode(rig, status, "b_mode", mode, pace);
            self.put(rig, status, "b", hz, pace);
        }
        if let Some(hz) = goal.beside {
            self.reach_beside(rig, status, hz, pace);
        }
        if goal.split {
            self.once(rig, status, "split", 1.0);
        }
        match goal.tone {
            Some(tone) => {
                let fits = |c: &str| {
                    let number = c.trim_end_matches("Hz").trim().parse::<f64>();
                    number.is_ok_and(|n| (n - tone).abs() < 0.05)
                };
                match kind(status, "tone_hz").and_then(|k| value_for(k, fits, tone)) {
                    Some(value) => self.once(rig, status, "tone_hz", value),
                    None => _ = self.missing.insert("tone_hz"),
                }
                self.once(rig, status, "tone", 1.0);
            }
            None if self.sent.contains_key("tone") => self.once(rig, status, "tone", 0.0),
            None => {}
        }
    }

    /// The send frequency as a distance from the second frequency, or from the main one.
    fn reach_beside(&mut self, rig: &Rig, status: &Status, hz: f64, pace: Pace) {
        let farthest = match kind(status, "xit_offset") {
            Some(Kind::Level { low, high, .. }) => high.min(-low),
            _ => {
                self.missing.insert("xit_offset");
                return;
            }
        };
        let base = match self.shape[4] {
            true => {
                let there = self.sent.get("b").map(|s| s.0);
                let there = there.filter(|b| (hz - b).abs() < farthest);
                let base = there.unwrap_or(hz);
                self.once(rig, status, "b", base);
                base
            }
            false => match self.sent.get("a") {
                Some(main) => main.0,
                None => return,
            },
        };
        let far = hz - base;
        if far.abs() > farthest {
            self.missing.insert("xit_range");
            return;
        }
        self.missing.remove("xit_range");
        self.put(rig, status, "xit_offset", far.round(), pace);
        self.once(rig, status, "xit", 1.0);
    }

    /// How far somebody has turned the main knob since the last look, in Hz.
    fn turned_by(&mut self, status: &Status) -> Option<f64> {
        let hz = status.frequency.filter(|_| status.settled)?;
        let told = self.sent.get("a")?.0;
        let Some(before) = self.seen.replace(hz) else {
            // This is its answer, even if it has rounded.
            self.refused = ((hz - told).abs() > REFUSED).then_some(told);
            return None;
        };
        if before == hz {
            return None;
        }
        self.turned = Some(Instant::now());
        Some(hz - before)
    }

    /// The same for a radio on which nobody is meant to turn the knob.
    pub(super) fn look(&mut self, status: &Status) {
        let _ = self.turned_by(status);
        self.turned = None;
    }

    /// Puts everything back that was changed.
    pub fn leave(&mut self, rig: &Rig, status: &Status) {
        // The order matters: many things mean something else in the satellite mode.
        const BACK: [&str; 10] = [
            "satellite",
            "xit",
            "xit_offset",
            "tone",
            "tone_hz",
            "b_mode",
            "b",
            "sub_mode",
            "sub",
            "split",
        ];
        let Some(before) = self.before.take() else {
            return;
        };
        for name in BACK.into_iter().filter(|n| self.sent.contains_key(n)) {
            let switch = kind(status, name) == Some(&Kind::Switch);
            let was = before.values.get(name).copied();
            if let Some(value) = was.or(switch.then_some(0.0)) {
                let _ = rig.set(name, value);
            }
        }
        if let Some(mode) = before.mode.filter(|_| self.modes.contains_key("mode")) {
            rig.set_mode_named(&mode);
        }
        if let Some(hz) = before.hz.filter(|_| self.sent.contains_key("a")) {
            rig.set_frequency(hz);
        }
        self.forget();
        (self.turned, self.refused) = (None, None);
    }

    /// Why the satellite cannot be reached with it.
    fn trouble(&self) -> Option<&'static str> {
        if self.refused.is_some() {
            return Some("The radio does not take the frequency. It may not have this band");
        }
        let lacks = |name| self.missing.contains(name);
        [
            ("sub", "This radio has no sub band that the app can tune"),
            (
                "b",
                "This radio has no second frequency that the app can tune",
            ),
            (
                "split",
                "This radio has no split that the app can switch on",
            ),
            ("xit_offset", "This radio has no XIT that the app can set"),
            ("xit_range", "The send frequency is too far away for XIT"),
        ]
        .into_iter()
        .find_map(|(name, why)| lacks(name).then_some(why))
    }

    /// What the person has to set, because the radio does not let the app do it.
    fn by_hand(&self, goal: &Goal) -> Vec<String> {
        let mut all = Vec::new();
        let up = goal.second.or(goal.sub);
        if let Some((_, mode)) = up.filter(|_| self.missing.contains("b_mode")) {
            all.push(format!("set {} yourself", mode.label()));
        }
        let tone = ["tone", "tone_hz"].iter().any(|n| self.missing.contains(n));
        if let Some(tone) = goal.tone.filter(|_| tone) {
            all.push(format!("set the tone {tone:.1} yourself"));
        }
        all
    }
}

/// What is sent as soon as the radio is on the send frequency.
enum Waits {
    Key { sound: bool },
    Morse(String),
}

/// A frequency and the mode on it.
type Spot = (f64, Option<String>);

/// A radio with one frequency that is somewhere else while it sends.
#[derive(Default)]
struct Swap {
    /// Where it has to go for that, while a satellite is there.
    up: Option<(f64, Mode)>,
    /// It is there, since when, and where it was.
    there: Option<(Instant, Option<Spot>)>,
}

/// Sending the tone that switches a satellite on.
struct Arming {
    tone: f64,
    since: Instant,
    on_air: Option<Instant>,
}

#[derive(Default)]
pub struct Work {
    pub hand: Hand,
    goal: Goal,
    swap: Swap,
    waits: RefCell<Option<Waits>>,
    arming: Option<Arming>,
    /// The satellite uses the radio now.
    pub(super) with: bool,
    /// Somebody wants to know what suits the radio, as soon as it has told what it can do.
    suggests: bool,
    /// Why nothing may be sent now.
    closed: Option<&'static str>,
    said: Option<&'static str>,
}

impl Transceiver {
    /// The smallest step in Hz that such a radio takes, and whether it can be tuned while it sends.
    pub(super) fn abilities(address: Option<&Address>) -> (f64, bool) {
        match address {
            Some(Address::Radio { radio, .. }) => {
                let fine = ["Icom", "Kenwood", "Elecraft", "FlexRadio"];
                let five = radio.protocol == Protocol::Five;
                let fine = fine.contains(&radio.maker.as_str()) && !five;
                (if fine { 1.0 } else { 10.0 }, !five)
            }
            Some(Address::Icom { .. }) => (1.0, true),
            _ => (10.0, true),
        }
    }
}

impl Station {
    /// Whether a transceiver is tuned for a satellite now.
    pub fn is_radio_with_satellite(&self) -> bool {
        self.transceiver.work.with || self.sat.tuning.second.is_with_satellite()
    }

    /// Where the send frequency goes: a radio that receives on its main frequency can only send there by changing it.
    pub fn way_up(&self) -> &'static str {
        match (self.option(DOWNLINK), self.option(UPLINK)) {
            (MAIN, MAIN) => SWAPS,
            (_, up) => up,
        }
    }

    fn way_down(&self) -> &'static str {
        self.option(DOWNLINK)
    }

    /// Whether the satellite decides about the main frequency of the radio at the moment.
    pub(super) fn is_tuned_by_satellite(&self) -> bool {
        self.transceiver.work.hand.holds_main() || self.transceiver.work.swap.there.is_some()
    }

    /// What the satellite asks from the transceiver, if it is above the horizon and somebody works with it.
    pub(super) fn link_in_use(&self) -> Option<Link> {
        let up = self.sky.is_up(self.tracked, now());
        self.sat_link().filter(|_| up && self.radio_has_links())
    }

    pub(super) fn pace(&self, address: Option<&Address>) -> Pace {
        let (least, every) = self.tuning_pace(Transceiver::abilities(address).0);
        Pace {
            least,
            every,
            modes: self.is_on(MODES),
        }
    }

    /// The goal of the transceiver, and where it has to be while it sends if it has only one frequency.
    fn goal(&self, link: &Link, status: &Status) -> (Goal, Option<(f64, Mode)>) {
        let (down, up) = self.at_transceiver(link);
        let own = !self.is_on(second::SWITCH);
        let up = up.filter(|_| own).map(|hz| (hz.round(), link.up_mode()));
        let down = (down.round(), link.down_mode);
        let mut goal = Goal::default();
        match self.way_down() {
            APP => {}
            MAIN => goal.main = Some(down),
            SECOND => goal.second = Some(down),
            _ => goal.sub = Some(down),
        }
        let Some(up) = up else {
            return (goal, None);
        };
        let mut way = self.way_up();
        let one_band = (up.0 - down.0).abs() < ONE_BAND;
        // In one band the sub band does not help, but split does.
        if way == SUB && one_band && self.way_down() == MAIN && tells(status, "b") {
            way = SECOND;
        }
        match way {
            MAIN => goal.main = Some(up),
            SECOND => goal.second = Some(up),
            SUB => goal.sub = Some(up),
            XIT => goal.beside = Some(up.0),
            _ => {}
        }
        let both = self.way_down() != APP && [SECOND, SUB].contains(&way);
        goal.satellite = (both || way == SUB)
            && !one_band
            && self.is_on(SATELLITE_MODE)
            && tells(status, "satellite");
        goal.split = way == SECOND && !goal.satellite
            || way == XIT && tells(status, "b") && tells(status, "split");
        goal.tone = self.tone_now(link).filter(|_| way != SHOWN);
        (goal, (way == SWAPS).then_some(up))
    }

    /// The tone for the radio that sends.
    pub(super) fn tone_now(&self, link: &Link) -> Option<f64> {
        let arming = self.transceiver.work.arming.as_ref().map(|a| a.tone);
        arming.or(link.tone().filter(|_| self.is_on(TONES)))
    }

    /// Runs all the time while the transceiver is connected.
    pub(super) fn follow_satellite_links(&mut self) {
        let connected = self.transceiver.status.connection == Connection::Connected;
        // Of several radios it is the active one that goes along with a satellite.
        if !connected || !self.garage.is_active() {
            let work = &mut self.transceiver.work;
            work.hand.lose();
            work.swap.there = None;
            *work.waits.borrow_mut() = None;
            return;
        }
        self.at(At::On(Screen::Satellites), |s| {
            let status = s.transceiver.status.clone();
            if s.transceiver.work.suggests && s.transceiver.work.hand.knows(&status) {
                s.suggest_ways();
            }
            s.follow_knob();
            s.follow_arming();
            let link = s.link_in_use();
            s.tune_for(link);
        });
    }

    /// The main knob of the radio moves both links.
    fn follow_knob(&mut self) {
        let work = &mut self.transceiver.work;
        let status = &self.transceiver.status;
        if work.goal.main.is_none()
            || work.swap.there.is_some()
            || status.sending
            || !work.hand.holds()
        {
            return;
        }
        let turned = work.hand.turned_by(status);
        if self.way_down() != MAIN {
            return;
        }
        if let Some(by) = turned {
            self.move_downlink(by);
        }
        // Another mode was chosen there. The one for sending goes along.
        let there = self
            .transceiver
            .there()
            .filter(|_| self.transceiver.status.settled);
        let told = self.transceiver.work.hand.modes.get("mode").copied();
        if let (Some(mode), Some(told)) = (there.and_then(|t| t.mode), told)
            && mode != told
            && self.transceiver.work.hand.seen.is_some()
        {
            self.transceiver.work.hand.modes.insert("mode", mode);
            self.set_downlink_mode(mode);
        }
    }

    fn tune_for(&mut self, link: Option<Link>) {
        let closed = self.why_closed(link.as_ref());
        let status = self.transceiver.status.clone();
        let Some(((address, ..), _)) = &self.transceiver.rig else {
            return;
        };
        let (_, tunes) = Transceiver::abilities(Some(address));
        let pace = self.pace(Some(address));
        let still = self.stands_still(tunes);
        let goal = link.map(|l| self.goal(&l, &status));
        let sends = status.sending || status.keyed || self.is_over();
        let mode_too = self.is_on(MODES);
        let transceiver = &mut self.transceiver;
        let (Some((_, rig)), work) = (&transceiver.rig, &mut transceiver.work) else {
            return;
        };
        (work.with, work.closed) = (goal.is_some(), closed);
        let (goal, up) = goal.unzip();
        work.swap.up = up.flatten();
        let waits = work.waits.get_mut();
        if let Some(Waits::Key { .. }) = waits
            && transceiver.now.is_none()
        {
            // It was let go before it began.
            *waits = None;
        }
        // A radio with one frequency first has to go there.
        if let (true, Some((hz, mode))) = (waits.is_some(), work.swap.up) {
            let Some((since, _)) = work.swap.there else {
                let was = status
                    .frequency
                    .map(|hz| (hz, status.mode.as_ref().map(|m| m.name.clone())));
                work.swap.there = Some((Instant::now(), was));
                if mode_too && status.mode.as_ref().and_then(|m| m.like) != Some(for_radio(mode)) {
                    rig.set_mode(for_radio(mode));
                }
                rig.set_frequency(hz);
                work.goal = goal.unwrap_or_default();
                return;
            };
            let there = status.frequency.is_some_and(|f| (f - hz).abs() <= THERE);
            let now = status.mode.as_ref().and_then(|m| m.like);
            let as_meant = !mode_too || now.is_none_or(|m| m == for_radio(mode));
            // The status is older than the order right after it.
            let asked = since.elapsed() > Duration::from_millis(60);
            if asked && status.settled && there && as_meant {
                let done = match waits.take() {
                    Some(Waits::Key { sound }) => rig.key(true, sound),
                    Some(Waits::Morse(text)) => rig.send_morse(&text),
                    None => Ok(()),
                };
                work.swap.there = work.swap.there.take().map(|t| (Instant::now(), t.1));
                if let Err(e) = done {
                    transceiver.now = None;
                    self.say(e);
                }
            } else if since.elapsed().as_secs_f64() > PATIENCE {
                *waits = None;
                transceiver.now = None;
                self.say("The radio did not go to the send frequency, so nothing was sent");
            }
            return;
        }
        if let Some((since, was)) = &work.swap.there {
            if sends || since.elapsed() < Duration::from_millis(600) {
                return;
            }
            let was = was.clone();
            work.swap.there = None;
            // The hand brings it back to the receive frequency. Otherwise it goes to where it was.
            work.hand.sent.remove("a");
            work.hand.modes.remove("mode");
            work.hand.seen = None;
            let received = goal.as_ref().is_some_and(|g| g.main.is_some());
            if let Some((hz, mode)) = was.filter(|_| !received && !work.hand.holds_main()) {
                if let Some(mode) = mode.filter(|_| mode_too) {
                    rig.set_mode_named(&mode);
                }
                rig.set_frequency(hz);
            }
        }
        if sends && still {
            return;
        }
        match goal {
            Some(goal) => {
                work.hand.work(rig, &status, &goal, pace);
                work.goal = goal;
            }
            None => {
                work.hand.leave(rig, &status);
                work.goal = Goal::default();
            }
        }
        let trouble = work.hand.trouble().filter(|_| work.with);
        if trouble != work.said {
            work.said = trouble;
            if let Some(why) = trouble {
                self.say(format!("The satellite cannot be followed: {why}"));
            }
        }
    }

    /// Why the radio must not be keyed now: it receives the satellite, and would send on that frequency.
    fn why_closed(&self, link: Option<&Link>) -> Option<&'static str> {
        let link = link?;
        let receives = self.way_down() == MAIN;
        if self.is_on(second::SWITCH) {
            return receives.then_some("The radio for the way up sends. Key that one");
        }
        if link.up.is_none() {
            let swaps = self.way_up() == SWAPS;
            return (receives || swaps)
                .then_some("This satellite does not listen to what you hear here");
        }
        if !receives {
            return None;
        }
        match self.option(UPLINK) {
            SHOWN => Some(
                "The radio is on the receive frequency. Choose where the send frequency goes, in Radio follows",
            ),
            _ => self.transceiver.work.hand.trouble(),
        }
    }

    /// Before the radio is keyed. `None` if a satellite does not matter for it.
    pub(super) fn key_for_satellite(&self, sound: bool) -> Option<Result<(), String>> {
        let work = &self.transceiver.work;
        if let Some(why) = work.closed {
            return Some(Err(why.into()));
        }
        work.swap.up?;
        if sound && self.option(KEYING) == VOX {
            return Some(Err(
                "With VOX nobody knows when the radio sends. Choose another way of keying for a satellite".into(),
            ));
        }
        *work.waits.borrow_mut() = Some(Waits::Key { sound });
        Some(Ok(()))
    }

    /// The same for a text in Morse code.
    pub(super) fn morse_for_satellite(&self, text: &str) -> Option<Result<(), String>> {
        let work = &self.transceiver.work;
        if let Some(why) = work.closed {
            return Some(Err(why.into()));
        }
        if work.swap.up.is_none() || self.transceiver.status.morse_left > 0 {
            return None;
        }
        if !self.transceiver.status.portrait.morse {
            return Some(Err(
                "This transceiver cannot send Morse code by itself".into()
            ));
        }
        let mut waits = work.waits.borrow_mut();
        match &mut *waits {
            Some(Waits::Morse(before)) => before.push_str(text),
            waits => *waits = Some(Waits::Morse(text.into())),
        }
        Some(Ok(()))
    }

    /// Whatever waits for the send frequency is not sent any more.
    pub(super) fn forget_waiting(&mut self) {
        let work = &mut self.transceiver.work;
        *work.waits.get_mut() = None;
        work.arming = None;
    }

    // The tone that switches a satellite on

    /// Sends it for two seconds, or says what is in the way.
    pub fn arm_satellite(&mut self) -> Result<(), String> {
        let link = self.seen_at(At::On(Screen::Satellites), Self::sat_link);
        let channel = link.and_then(|l| l.channel).filter(|c| c.arm > 0.0);
        let Some(channel) = channel else {
            return Err("This satellite needs no tone to switch it on".into());
        };
        let tone = channel.arm;
        let by_hand = format!("Set {tone:.1} Hz on your radio and key it for two seconds");
        let own = !self.is_on(second::SWITCH);
        match own {
            true => self.can_send_over(),
            false => self.can_key_second(),
        }
        .map_err(|e| format!("{e}. Or: {by_hand}"))?;
        let (work, status) = match own {
            true => (self.transceiver.work.with, &self.transceiver.status),
            false => (
                self.sat.tuning.second.is_with_satellite(),
                &self.sat.tuning.second.status,
            ),
        };
        if !tells(status, "tone_hz") {
            return Err(format!(
                "The app cannot set a tone on this radio. {by_hand}"
            ));
        }
        if !work || own && self.option(UPLINK) == SHOWN {
            return Err(
                "First the satellite has to be up, and your radio has to get the send frequency. Choose that in Radio follows".into(),
            );
        }
        self.transceiver.work.arming = Some(Arming {
            tone,
            since: Instant::now(),
            on_air: None,
        });
        Ok(())
    }

    pub fn is_arming(&self) -> bool {
        self.transceiver.work.arming.is_some()
    }

    fn follow_arming(&mut self) {
        if !self.is_on(second::SWITCH) {
            let status = self.transceiver.status.clone();
            self.arm_with(&status, Self::key_over);
        }
    }

    /// Goes on with it, on the radio that sends.
    pub(super) fn arm_with(
        &mut self,
        status: &Status,
        key: fn(&mut Station, bool) -> Result<(), String>,
    ) {
        let Some(arming) = &mut self.transceiver.work.arming else {
            return;
        };
        let (tone, late) = (
            arming.tone,
            arming.since.elapsed().as_secs_f64() > ARMS_WITHIN,
        );
        match arming.on_air {
            Some(since) if status.keyed && since.elapsed().as_secs_f64() < ARMING => return,
            Some(_) => {
                let _ = key(self, false);
                self.transceiver.work.arming = None;
                return self.say(format!(
                    "Sent {tone:.1} Hz. The satellite should listen now"
                ));
            }
            None if status.keyed => {
                arming.on_air = Some(Instant::now());
                return;
            }
            None if late => {
                let _ = key(self, false);
                self.transceiver.work.arming = None;
                return self.say("The radio does not transmit");
            }
            None => {}
        }
        let set = match kind(status, "tone_hz") {
            Some(Kind::Choice(all)) => {
                let now = status
                    .values
                    .get("tone_hz")
                    .and_then(|v| all.get(*v as usize));
                now.is_some_and(|n| n.contains(&format!("{tone:.1}")))
            }
            _ => status
                .values
                .get("tone_hz")
                .is_some_and(|v| (v - tone).abs() < 0.06),
        };
        let on = status.values.get("tone").is_none_or(|v| *v > 0.0);
        if set && on && status.settled && !self.asks_to_send() {
            let arming = self.transceiver.work.arming.take();
            let done = key(self, true);
            // Being keyed ends whatever was before, so it is put back only now.
            self.transceiver.work.arming = arming.filter(|_| done.is_ok());
            self.or_say(done);
        }
    }

    /// The radio was asked to transmit and has not begun.
    fn asks_to_send(&self) -> bool {
        self.transceiver.now.is_some() || self.sat.tuning.second.is_asked_to_send()
    }

    // In words

    /// What the radio is told now, in one line. `None` if there is nothing to say.
    pub fn radio_words(&self) -> Option<String> {
        self.seen_at(At::On(Screen::Satellites), Self::words_of_links)
    }

    fn words_of_links(&self) -> Option<String> {
        let mhz = |hz: f64| format!("{:.4} MHz", hz / 1e6);
        let link = self.sat_link();
        let (on, other) = (self.is_on(SWITCH), self.is_on(second::SWITCH));
        if !self.radio_has_links() && !other {
            return None;
        }
        let name = SATELLITES[self.tracked].name;
        if !on && !other {
            return Some("The transceiver is not connected".into());
        }
        let connected = |s: &Status| s.connection == Connection::Connected;
        if on && !connected(&self.transceiver.status) {
            return Some(format!("Transceiver: {}", self.transceiver_words()));
        }
        if other && !connected(&self.sat.tuning.second.status) {
            return Some(format!("Radio for the way up: {}", self.second_words()));
        }
        let Some(link) = link else {
            return Some(format!(
                "Tune to a signal of {name}, then the radio follows"
            ));
        };
        if !self.sky.is_up(self.tracked, now()) {
            return Some(format!("The radio follows as soon as {name} rises"));
        }
        let work = &self.transceiver.work;
        if let Some(why) = work
            .hand
            .trouble()
            .or(self.sat.tuning.second.hand.trouble())
        {
            return Some(why.into());
        }
        let place = |way: &str| match way {
            MAIN => "A",
            SECOND => "B",
            _ => "the sub band",
        };
        let (down, up) = self.at_transceiver(&link);
        let mut parts = Vec::new();
        if on && self.way_down() != APP {
            let mode = link.down_mode.label();
            parts.push(format!(
                "Down {} {mode} on {}",
                mhz(down),
                place(self.way_down())
            ));
        }
        if let Some(up) = up {
            let mode = link.up_mode().label();
            let way = match (&work.goal, self.way_up()) {
                _ if other => "on the second radio".to_string(),
                (goal, SUB) if goal.sub.is_none() && goal.second.is_some() => "on B".into(),
                (_, SWAPS) => "on A while sending".into(),
                (_, XIT) => "with XIT".into(),
                (_, SHOWN) => "not sent to the radio".into(),
                (_, way) => format!("on {}", place(way)),
            };
            let word = if parts.is_empty() { "Up" } else { "up" };
            parts.push(format!("{word} {} {mode} {way}", mhz(up)));
            let tone = self
                .tone_now(&link)
                .filter(|_| other || self.way_up() != SHOWN);
            parts.extend(tone.map(|t| format!("tone {t:.1}")));
        } else if !parts.is_empty() {
            parts.push("nothing to send on here".into());
        }
        let hand = if other {
            &self.sat.tuning.second.hand
        } else {
            &work.hand
        };
        let goal = if other {
            &self.sat.tuning.second.goal
        } else {
            &work.goal
        };
        parts.extend(hand.by_hand(goal));
        match parts.is_empty() {
            true => Some("Nothing to send on here".into()),
            false => Some(parts.join(", ")),
        }
    }

    pub fn radio_answers(&self) -> bool {
        self.transceiver.status.connection == Connection::Connected
    }

    /// Chooses where both frequencies go from what the radio can do.
    pub fn suggest_ways(&mut self) {
        if !self.radio_answers() {
            return self.say("Connect the transceiver first");
        }
        let work = &mut self.transceiver.work;
        work.suggests = !work.hand.knows(&self.transceiver.status);
        if work.suggests {
            return;
        }
        let status = &self.transceiver.status;
        let full = tells(status, "satellite") && (tells(status, "sub") || tells(status, "b"));
        let receives = self.at(At::On(Screen::Satellites), |s| s.receiver().is_some());
        let status = &self.transceiver.status;
        let (down, up) = match () {
            _ if self.is_on(second::SWITCH) => (MAIN, SHOWN),
            _ if full && tells(status, "sub") => (MAIN, SUB),
            _ if full => (MAIN, SECOND),
            _ if receives => (APP, MAIN),
            _ if tells(status, "b") && tells(status, "split") => (MAIN, SECOND),
            _ => (MAIN, SWAPS),
        };
        self.set_option(DOWNLINK, down);
        self.set_option(UPLINK, up);
        self.unsaved = true;
    }
}
