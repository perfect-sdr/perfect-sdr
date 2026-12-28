// SPDX-License-Identifier: MPL-2.0

//! Which band maps there are, what each of them shows, and going from spot to spot. How they look is in `map.rs`.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use gpui::{Bounds, Pixels, point};
use perfect_sdr_cluster::{BANDS, Filter, Kind, Source as From, Spot, band_at};
use perfect_sdr_rig::Connection;
use serde_json::{Value, json};

use crate::choice::At;
use crate::records::Contact;
use crate::station::*;
use crate::tablet::quick_log;
use crate::windows::Module;

use super::{AGE, AGES, BAND, SET, Worked};

/// The band maps with what each of them shows, as a text that can be kept.
pub const MAPS: &str = "Band maps";
/// How many of them stand beside each other if there is room.
pub const BESIDE: &str = "Band maps side by side";
/// Shows who is in the logbook since a few hours.
pub const OWN: &str = "My contacts on the band map";
/// More maps cannot be made.
pub const MOST: usize = 10;

/// The same as in the list of spots.
pub const AS_LIST: &str = "As the list";
/// Follows the receiver of the Listen screen.
pub const FIRST: &str = "As received";
/// Follows another receiver, or the second frequency of the transceiver.
pub const SECOND: &str = "Second receiver";
const NO_LIMIT: &str = "No limit";
/// For how long the maps show a spot.
const HOW_OLD: [(&str, f64); 11] = [
    ("5 min", 300.0),
    ("10 min", 600.0),
    ("15 min", 900.0),
    ("20 min", 1200.0),
    ("25 min", 1500.0),
    ("30 min", 1800.0),
    ("45 min", 2700.0),
    ("1 h", 3600.0),
    ("90 min", 5400.0),
    ("2 h", 7200.0),
    (NO_LIMIT, f64::INFINITY),
];
/// So long a contact stays on the maps, in seconds.
const LOGGED: f64 = 12.0 * 3600.0;
/// Nobody expects a station to be there still after this time, in seconds.
const THERE: f64 = 3600.0;
/// The least part of a band that a map shows, in Hz.
const LEAST: f64 = 5e3;

pub const HELP: &[(&str, &str)] = &[
    (
        MAPS,
        "Up to ten maps, each with a band, a filter and an age of its own. Plus adds one, and the button with the sliders changes or removes it. (R) behind a band means that the map follows the receiver, (R2) that it follows the second one.",
    ),
    (
        BESIDE,
        "How many band maps stand beside each other. In a narrow window there are fewer; the names above the maps show the others.",
    ),
    (
        OWN,
        "Whom you have logged in the last 12 hours stays on the band maps, also if nobody spotted the station.",
    ),
    (
        "Next spot",
        "Tunes to the next station that is on the band map, up or down the band.",
    ),
    (
        "Next new spot",
        "Tunes to the next station on the band map that would be new for your logbook, up or down the band.",
    ),
    (
        "Callsign here",
        "Writes the callsign that was spotted where the receiver stands into the line of the logbook. Something you typed there stays.",
    ),
];

/// What one of the maps shows.
#[derive(Clone, PartialEq, Debug)]
pub struct BandMap {
    /// A band, or what it follows.
    pub band: &'static str,
    /// The title of a filter, or [`AS_LIST`].
    pub filter: String,
    pub age: &'static str,
    /// The part of the band that is shown, from and to in Hz. It only counts on the band it is in.
    pub part: Option<(f64, f64)>,
}

impl Default for BandMap {
    fn default() -> Self {
        Self {
            band: AS_LIST,
            filter: AS_LIST.into(),
            age: AS_LIST,
            part: None,
        }
    }
}

impl BandMap {
    fn read(value: &Value) -> Self {
        let text = |name: &str| value[name].as_str();
        let one_of = |all: Vec<&'static str>, name: &str| {
            let chosen = text(name).and_then(|t| all.into_iter().find(|a| *a == t));
            chosen.unwrap_or(AS_LIST)
        };
        let filter = text("filter").filter(|t| !t.trim().is_empty());
        let part = value["from"].as_f64().zip(value["to"].as_f64());
        Self {
            band: one_of(bands(), "band"),
            filter: filter.unwrap_or(AS_LIST).into(),
            age: one_of(ages(), "age"),
            part: part.filter(|(low, high)| low < high),
        }
    }

    fn write(&self) -> Value {
        let mut value = json!({"band": self.band, "filter": self.filter, "age": self.age});
        if let Some((low, high)) = self.part {
            (value["from"], value["to"]) = (json!(low.round()), json!(high.round()));
        }
        value
    }
}

/// Reads what was kept. There is always at least one map, and what makes no sense is as usual.
fn read(text: &str) -> Vec<BandMap> {
    let all = serde_json::from_str::<Vec<Value>>(text).unwrap_or_default();
    let mut maps: Vec<_> = all.iter().take(MOST).map(BandMap::read).collect();
    if maps.is_empty() {
        maps.push(BandMap::default());
    }
    maps
}

fn write(maps: &[BandMap]) -> String {
    Value::from(maps.iter().map(BandMap::write).collect::<Vec<_>>()).to_string()
}

/// What can be chosen for the band of a map.
pub fn bands() -> Vec<&'static str> {
    let follows = [AS_LIST, FIRST, SECOND];
    follows
        .into_iter()
        .chain(BANDS.iter().map(|b| b.name))
        .collect()
}

pub fn ages() -> Vec<&'static str> {
    let all = HOW_OLD.iter().map(|a| a.0);
    std::iter::once(AS_LIST).chain(all).collect()
}

pub fn filters() -> Vec<&'static str> {
    let all = Station::filter_names().into_iter();
    std::iter::once(AS_LIST).chain(all).collect()
}

/// A part of the scale that is being chosen, as frequencies.
#[derive(Clone, Copy)]
pub(super) struct Pull {
    pub map: usize,
    pub from: f64,
    pub to: f64,
    /// A finger, whose touch is no click.
    pub finger: bool,
}

#[derive(Default)]
pub struct Maps {
    /// The map in front. Those behind it stand beside it.
    pub front: usize,
    /// The map whose settings are open.
    pub open: Option<usize>,
    /// Where each map was drawn last.
    pub(super) places: [Rc<Cell<Bounds<Pixels>>>; MOST],
    pub(super) pull: Option<Pull>,
    /// What was read, and the text it came from.
    read: RefCell<(String, Rc<Vec<BandMap>>)>,
    /// Where the receiver stood after a step to a spot that it does not reach, and the frequency of that spot.
    stepped: Option<(Option<f64>, f64)>,
}

#[cfg(test)]
impl Maps {
    /// Where the map in front is.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.places[self.front.min(MOST - 1)].get()
    }

    pub fn bounds_of(&self, map: usize) -> Bounds<Pixels> {
        self.places[map].get()
    }
}

/// What a spot has to be like for a map.
struct Sieve {
    /// The filters are those of the list, so what a spot is worth counts too.
    list: bool,
    all: Vec<Filter>,
    most: usize,
}

/// The seconds of a date and a time such as `2026-12-24 185913`.
fn moment(contact: &Contact) -> Option<f64> {
    let (date, time) = contact.moment.split_once(' ')?;
    let part = |text: &str, from: usize, to: usize| text.get(from..to)?.parse::<f64>().ok();
    let (year, month, day) = (part(date, 0, 4)?, part(date, 5, 7)?, part(date, 8, 10)?);
    let (hours, minutes) = (part(time, 0, 2)?, part(time, 2, 4)?);
    // Years that start in March put the leap day at the end.
    let (year, month) = match month > 2.0 {
        true => (year, month - 3.0),
        false => (year - 1.0, month + 9.0),
    };
    let leaps = (year / 4.0).floor() - (year / 100.0).floor() + (year / 400.0).floor();
    let days = 365.0 * year + leaps + ((153.0 * month + 2.0) / 5.0).floor() + day - 719_469.0;
    let seconds = part(time, 4, 6).unwrap_or(0.0);
    Some(days * 86_400.0 + hours * 3600.0 + minutes * 60.0 + seconds)
}

impl Station {
    // Which maps there are

    pub fn band_maps(&self) -> Rc<Vec<BandMap>> {
        let text = self.text(MAPS);
        let mut read_last = self.cluster.maps.read.borrow_mut();
        if read_last.0 != text || read_last.1.is_empty() {
            *read_last = (text.into(), Rc::new(read(text)));
        }
        read_last.1.clone()
    }

    fn keep_maps(&mut self, maps: &[BandMap]) {
        self.texts.insert(MAPS, write(maps));
        self.unsaved = true;
    }

    /// The map in front, which is always one that exists.
    pub fn front_map(&self) -> usize {
        self.cluster.maps.front.min(self.band_maps().len() - 1)
    }

    pub fn change_map(&mut self, map: usize, change: impl FnOnce(&mut BandMap)) {
        let mut maps = (*self.band_maps()).clone();
        if let Some(one) = maps.get_mut(map) {
            change(one);
            self.keep_maps(&maps);
        }
    }

    /// Adds a map and opens what can be chosen for it. Returns its position.
    pub fn add_map(&mut self) -> Option<usize> {
        let mut maps = (*self.band_maps()).clone();
        if maps.len() >= MOST {
            self.say(format!("There are {MOST} band maps already"));
            return None;
        }
        maps.push(BandMap {
            band: FIRST,
            ..BandMap::default()
        });
        self.keep_maps(&maps);
        let map = maps.len() - 1;
        (self.cluster.maps.front, self.cluster.maps.open) = (map, Some(map));
        Some(map)
    }

    /// The last one stays.
    pub fn remove_map(&mut self, map: usize) -> Result<(), String> {
        let mut maps = (*self.band_maps()).clone();
        if maps.len() < 2 {
            return Err("One band map always stays".into());
        }
        if map >= maps.len() {
            return Err(format!("There is no band map {}", map + 1));
        }
        maps.remove(map);
        self.keep_maps(&maps);
        // The maps behind it have other numbers now, and so have their windows.
        let windows = &mut self.config.windows;
        windows.remove(&Module::BandMap(map).key());
        for later in map + 1..=maps.len() {
            if let Some(place) = windows.remove(&Module::BandMap(later).key()) {
                windows.insert(Module::BandMap(later - 1).key(), place);
            }
        }
        let shown = &mut self.cluster.maps;
        shown.open = None;
        if shown.front >= map {
            shown.front = shown.front.saturating_sub(1);
        }
        Ok(())
    }

    /// The maps that have no window of their own, those that are shown first.
    pub fn maps_here(&self, room: usize) -> Vec<usize> {
        let count = self.band_maps().len();
        let here: Vec<_> = (0..count)
            .filter(|m| !self.is_out(Module::BandMap(*m)))
            .collect();
        let room = room.clamp(1, here.len().max(1));
        let front = here.iter().position(|m| *m >= self.front_map());
        let first = front
            .unwrap_or(here.len())
            .min(here.len().saturating_sub(room));
        here[first..].iter().take(room).copied().collect()
    }

    // What a map shows

    /// The frequencies of the transceiver: where it receives, its second one, and whether it sends on that.
    pub fn rig_places(&self) -> Option<(f64, Option<f64>, bool)> {
        let status = &self.transceiver.status;
        if status.connection != Connection::Connected {
            return None;
        }
        let value = |name: &str| status.values.get(name).copied();
        let second = value("b").filter(|hz| *hz > 0.0);
        Some((status.frequency?, second, value("split") > Some(0.0)))
    }

    /// The frequency of the receiver of the Listen screen.
    pub(super) fn tuned_hz(&self) -> Option<f64> {
        self.seen_at(At::On(Screen::Receive), |s| Some(s.on_air(s.receiver()?)))
    }

    /// The frequency of the next receiver, or the second one of the transceiver.
    pub fn second_hz(&self) -> Option<f64> {
        let next = self.selected_on(Screen::Receive) + 1;
        let other = self.receivers.get(next % self.receivers.len().max(1));
        let other = other.filter(|_| self.receivers.len() > 1);
        other
            .map(|r| self.on_air(r))
            .or_else(|| self.rig_places()?.1)
    }

    /// The position of the band of a map in [`BANDS`], and the mark for what it follows.
    fn band_and_mark(&self, map: &BandMap) -> (usize, &'static str) {
        let named = |name: &str| BANDS.iter().position(|b| b.name == name);
        let usual = || named("20 m").unwrap_or(0);
        let received = || self.received_band().unwrap_or_else(usual);
        match map.band {
            AS_LIST => match named(self.option(BAND)) {
                Some(band) => (band, ""),
                None => (received(), " (R)"),
            },
            FIRST => (received(), " (R)"),
            SECOND => {
                let band = self.second_hz().and_then(band_at);
                (band.unwrap_or_else(received), " (R2)")
            }
            name => (named(name).unwrap_or_else(usual), ""),
        }
    }

    pub fn band_of_map(&self, map: usize) -> usize {
        let maps = self.band_maps();
        self.band_and_mark(maps.get(map).unwrap_or(&maps[0])).0
    }

    /// Such as `40 m`, with (R) behind it if the map follows the receiver.
    pub fn map_title(&self, map: usize) -> String {
        let maps = self.band_maps();
        let (band, mark) = self.band_and_mark(maps.get(map).unwrap_or(&maps[0]));
        format!("{}{mark}", BANDS[band].name)
    }

    /// The part of the band on a map, from and to in Hz.
    pub fn part_of_map(&self, map: usize) -> (f64, f64) {
        let band = &BANDS[self.band_of_map(map)];
        let part = self.band_maps().get(map).and_then(|m| m.part);
        let inside = |p: &(f64, f64)| p.0 >= band.low && p.1 <= band.high;
        part.filter(inside).unwrap_or((band.low, band.high))
    }

    /// Shows this part, or the whole band.
    pub fn show_part(&mut self, map: usize, part: Option<(f64, f64)>) {
        let band = &BANDS[self.band_of_map(map)];
        let (least, most) = (band.low, band.high);
        let part = part.and_then(|(a, b)| {
            let (low, high) = (a.min(b), a.max(b));
            let span = (high - low).clamp(LEAST.min(most - least), most - least);
            let low = ((low + high - span) / 2.0).clamp(least, most - span);
            (span < most - least).then_some((low, low + span))
        });
        self.change_map(map, |m| m.part = part);
    }

    /// Shows less or more of the band. This place stays where it is, 0 at the lower end and 1 at the upper one.
    pub fn zoom_one(&mut self, map: usize, place: f64, factor: f64) {
        let band = &BANDS[self.band_of_map(map)];
        let (least, most) = (band.low, band.high);
        let (low, high) = self.part_of_map(map);
        let span = ((high - low) * factor).clamp(LEAST.min(most - least), most - least);
        let still = low + (high - low) * place;
        let low = (still - span * place).clamp(least, most - span);
        self.show_part(map, Some((low, low + span)));
    }

    /// The same for the map in front.
    #[cfg(test)]
    pub fn zoom_map(&mut self, place: f64, factor: f64) {
        self.zoom_one(self.front_map(), place, factor);
    }

    /// Moves the shown part by a share of its size.
    pub fn pan_map(&mut self, map: usize, share: f64) {
        let band = &BANDS[self.band_of_map(map)];
        let (low, high) = self.part_of_map(map);
        let span = high - low;
        let low = (low + span * share).clamp(band.low, (band.high - span).max(band.low));
        self.show_part(map, Some((low, low + span)));
    }

    fn sieve(&self, map: usize) -> Sieve {
        let maps = self.band_maps();
        let map = maps.get(map).unwrap_or(&maps[0]);
        let of_list = || AGES.iter().find(|a| a.0 == self.option(AGE)).map(|a| a.1);
        let own = HOW_OLD.iter().find(|a| a.0 == map.age).map(|a| a.1);
        let list = map.filter == AS_LIST;
        let title = if list { self.option(SET) } else { &map.filter };
        let mut named = self.named_filter(title);
        let most = named.most.unwrap_or(usize::MAX);
        named.age = own.or(named.age);
        let all = match list {
            true => {
                let mut quick = self.spot_filter();
                quick.age = own.or(quick.age);
                vec![quick, named]
            }
            false => {
                named.age = named.age.or_else(of_list);
                vec![named]
            }
        };
        Sieve { list, all, most }
    }

    fn passes(&self, sieve: &Sieve, spot: &Spot, now: f64) -> bool {
        if sieve.list {
            return self.is_shown(spot, &sieve.all.iter().collect::<Vec<_>>(), now);
        }
        let old = |f: &Filter| f.age.is_some_and(|a| now - spot.time > a);
        if sieve.all.iter().any(old) {
            return false;
        }
        let facts = self.facts(spot);
        sieve.all.iter().all(|f| f.fits(spot, &facts, now))
    }

    /// The contacts of the last hours in a part of a band, if they are wanted.
    pub(super) fn logged_spots(&self, (low, high): (f64, f64), now: f64) -> Vec<Spot> {
        if !self.is_on(OWN) {
            return Vec::new();
        }
        let first = now - LOGGED;
        let recent = self.contacts.iter();
        // The newest are first. One without a date is somewhere among them.
        let recent = recent.map(|c| (c, moment(c)));
        let recent = recent.take_while(|(_, time)| time.is_none_or(|t| t >= first));
        recent
            .filter_map(|(contact, time)| {
                let frequency = contact.mhz.trim().parse::<f64>().ok()? * 1e6;
                (low..=high).contains(&frequency).then(|| Spot {
                    call: contact.call.clone(),
                    frequency,
                    mode: contact.mode.clone(),
                    time: time.unwrap_or(now),
                    source: From::Own,
                    grid: contact.grid.clone(),
                    ..Spot::default()
                })
            })
            .collect()
    }

    /// Who is on a map, the newest first, each callsign once.
    pub(super) fn spots_on_a_map<'a>(
        &'a self,
        map: usize,
        logged: &'a [Spot],
        now: f64,
    ) -> Vec<&'a Spot> {
        let (low, high) = self.part_of_map(map);
        let sieve = self.sieve(map);
        let mut calls = HashSet::new();
        let near = |s: &&Spot| (low..=high).contains(&s.frequency);
        let spotted = self.cluster.spots.iter().filter(near);
        let spotted = spotted.filter(|s| self.passes(&sieve, s, now));
        let once = spotted.filter(|s| calls.insert(s.call.as_str()));
        let mut all: Vec<&Spot> = once.take(sieve.most).collect();
        all.extend(logged.iter().filter(|s| calls.insert(s.call.as_str())));
        all
    }

    #[cfg(test)]
    pub fn calls_on_map(&self, map: usize) -> Vec<String> {
        let now = now();
        let logged = self.logged_spots(self.part_of_map(map), now);
        let all = self.spots_on_a_map(map, &logged, now).into_iter();
        all.map(|s| s.call.clone()).collect()
    }

    // From spot to spot

    /// The map that shows the band of the receiver, or the one in front.
    fn map_for_steps(&self) -> usize {
        let front = self.front_map();
        let Some(band) = self.received_band() else {
            return front;
        };
        let shows = |map: &usize| self.band_of_map(*map) == band;
        let all = std::iter::once(front).chain(0..self.band_maps().len());
        all.into_iter().find(shows).unwrap_or(front)
    }

    /// Tunes to the next spot on the band, or to the next that would be new for the logbook.
    pub fn step_spot(&mut self, up: bool, new: bool) {
        let map = self.map_for_steps();
        let band = self.received_band();
        let band = &BANDS[band.unwrap_or_else(|| self.band_of_map(map))];
        let tuned = self.tuned_hz();
        let edge = if up {
            band.low - 100.0
        } else {
            band.high + 100.0
        };
        let from = match self.cluster.maps.stepped {
            Some((stood, hz)) if stood == tuned && (band.low..=band.high).contains(&hz) => hz,
            _ => tuned.unwrap_or(edge),
        };
        let (now, sieve) = (now(), self.sieve(map));
        let fits = |s: &Spot| {
            (band.low..=band.high).contains(&s.frequency)
                && self.passes(&sieve, s, now)
                && (!new || self.worked(s) <= Worked::New)
        };
        let Some(spot) = self.cluster.spots.next(from, up, fits).cloned() else {
            let way = if up { "above" } else { "below" };
            let what = if new { "new spot" } else { "spot" };
            return self.say(format!("No {what} {way} on {}", band.name));
        };
        self.hear_spot(&spot);
        let stands = self.tuned_hz();
        let there = stands.is_some_and(|hz| (hz - spot.frequency).abs() < 20.0);
        self.cluster.maps.stepped = (!there).then_some((stands, spot.frequency));
    }

    /// Takes the keys that go from spot to spot. Returns whether it was one of them.
    pub fn spot_key(&mut self, key: &gpui::Keystroke) -> bool {
        let held = &key.modifiers;
        let screens = [Screen::Spots, Screen::Receive];
        let up = match key.key.as_str() {
            "up" => true,
            "down" => false,
            _ => return false,
        };
        let ours = held.alt && !held.control && !held.platform && screens.contains(&self.place());
        if ours {
            self.step_spot(up, held.shift);
        }
        ours
    }

    /// Who was spotted where the receiver of the Listen screen stands: within 200 Hz, or 1 kHz for voices. In FT8 many
    /// are on one frequency, so nobody is meant there.
    pub fn spot_here(&self) -> Option<&Spot> {
        let hz = self.tuned_hz()?;
        let now = now();
        let apart = |s: &Spot| (s.frequency - hz).abs();
        let near = |s: &&Spot| {
            let within = match s.kind() {
                Some(Kind::Ft) => return false,
                Some(Kind::Voice) | None => 1000.0,
                _ => 200.0,
            };
            apart(s) <= within && now - s.time <= THERE
        };
        let sure = |a: &&Spot, b: &&Spot| {
            let sure = a.doubtful.cmp(&b.doubtful);
            sure.then(apart(a).total_cmp(&apart(b)))
        };
        self.cluster.spots.iter().filter(near).min_by(sure)
    }

    /// Whether the line of the logbook begins with this callsign already.
    pub(super) fn is_in_line(&self, call: &str) -> bool {
        let field = if self.tablet.on {
            quick_log::LINE
        } else {
            "Call"
        };
        let first = self.text(field).split_whitespace().next();
        first.is_some_and(|w| w.eq_ignore_ascii_case(call))
    }

    /// Writes the callsign of the spot at the tuned frequency into the line of the logbook.
    pub fn take_here(&mut self) -> Result<String, String> {
        let spot = self.spot_here().cloned();
        let spot = spot.ok_or("Nobody was spotted on this frequency")?;
        self.at(At::On(Screen::Receive), |s| s.fill_log(&spot));
        match self.is_in_line(&spot.call) {
            true => Ok(format!("{} is in the log line", spot.call)),
            false => Err("Something else is in the log line already".into()),
        }
    }

    // Choosing a part of the scale

    /// The frequency at this height of a map.
    pub(super) fn hz_on_map(&self, map: usize, y: Pixels) -> f64 {
        let bounds = self.cluster.maps.places[map].get();
        let height = f32::from(bounds.size.height).max(1.0);
        let place = f64::from(f32::from(y - bounds.origin.y) / height).clamp(0.0, 1.0);
        let (low, high) = self.part_of_map(map);
        low + (high - low) * place
    }

    pub(super) fn begin_pull(&mut self, map: usize, y: Pixels, finger: bool) {
        let from = self.hz_on_map(map, y);
        self.cluster.maps.pull = Some(Pull {
            map,
            from,
            to: from,
            finger,
        });
        self.hold_map(map);
    }

    pub fn pull_map(&mut self, map: usize, y: Pixels) {
        let to = self.hz_on_map(map, y);
        if let Some(pull) = self.cluster.maps.pull.as_mut() {
            pull.to = to;
        }
    }

    /// The part that is being chosen on a map. A hand is never quite still, so a small one is none.
    pub(super) fn pulled_part(&self, map: usize) -> Option<(f64, f64)> {
        let pull = self.cluster.maps.pull.filter(|p| p.map == map)?;
        let (low, high) = self.part_of_map(map);
        let height = f64::from(f32::from(self.cluster.maps.places[map].get().size.height));
        let pixels = (pull.to - pull.from).abs() / (high - low) * height;
        (pixels > 8.0).then(|| (pull.from.min(pull.to), pull.from.max(pull.to)))
    }

    pub fn drop_map(&mut self) {
        let Some(pull) = self.cluster.maps.pull else {
            return;
        };
        let part = self.pulled_part(pull.map);
        self.cluster.maps.pull = None;
        match part {
            Some(part) => self.show_part(pull.map, Some(part)),
            None if pull.finger => self.tune_on_map(pull.from),
            None => {}
        }
    }

    /// Two fingers on a map make its part smaller or larger. Returns whether they were on one.
    pub fn pinch_map(&mut self, place: gpui::Point<Pixels>, factor: f64) -> bool {
        if self.screen != Screen::Spots {
            return false;
        }
        let room = self.maps_side_by_side();
        let on = |map: &usize| {
            let bounds = self.cluster.maps.places[*map].get();
            bounds.contains(&point(place.x, place.y))
        };
        let Some(map) = self.maps_here(room).into_iter().find(on) else {
            return false;
        };
        let (low, high) = self.part_of_map(map);
        let still = (self.hz_on_map(map, place.y) - low) / (high - low);
        self.zoom_one(map, still, 1.0 / factor);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_are_kept_and_read_tolerantly() {
        let maps = vec![
            BandMap::default(),
            BandMap {
                band: "40 m",
                filter: "My \"own\"; filter".into(),
                age: NO_LIMIT,
                part: Some((7.0e6, 7.05e6)),
            },
            BandMap {
                band: SECOND,
                ..BandMap::default()
            },
        ];
        assert_eq!(read(&write(&maps)), maps);
        assert_eq!(read(""), [BandMap::default()]);
        assert_eq!(read("{\"band\": 7}"), [BandMap::default()]);
        let wrong = r#"[{"band": "41 m", "age": 5, "from": 9, "to": 3}, "x", {"band": "20 m"}]"#;
        let read_back = read(wrong);
        assert_eq!(read_back[..2], [BandMap::default(), BandMap::default()]);
        assert_eq!(read_back[2].band, "20 m");
        let many = format!("[{}]", ["{}"; 30].join(","));
        assert_eq!(read(&many).len(), MOST);
    }

    #[test]
    fn a_contact_has_a_time() {
        let at = |text: &str| {
            let contact = Contact {
                moment: text.into(),
                ..Contact::default()
            };
            moment(&contact)
        };
        assert_eq!(at("1970-01-01 000000"), Some(0.0));
        assert_eq!(at("2000-02-29 0000"), Some(951_782_400.0));
        assert_eq!(at("2026-12-24 004557"), Some(1_798_073_157.0));
        assert_eq!(at("soon"), None);
    }
}
