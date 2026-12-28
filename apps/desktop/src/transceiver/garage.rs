// SPDX-License-Identifier: MPL-2.0

//! The radios that are saved, of which several can be connected at once.
//!
//! One of them is the active one. Its settings are the switches, options and texts everything else in the app reads, and
//! it is `Station::transceiver`. The others wait here with theirs, and stay connected. [`Station::with_transceiver`]
//! makes another one active for a moment: both change places, so whatever works with the transceiver works with each.
//!
//! Which radio is keyed is never a matter of chance. Everything that transmits works with the active radio, or with the
//! one that was named, and each has its own [`send::ALLOWED`], which is off after every start.

use std::sync::Arc;
use std::time::{Duration, Instant};

use perfect_sdr_rig::{Definition, Kind, Progress, RadioMode, Rig, Search, Tuning};
use serde_json::{Map, Value, json};

use super::panel::Run;
use super::send::{ALLOWED, LEVEL, SOUND, SOUND_NAME};
use super::setup::{self, CABLE, CIV, KEY_PORT, KEYING, LAN, MODEL, NO_MODEL, PORT, SPEED};
use super::*;
use crate::config::Config;
use crate::dialogs::Item;
use crate::outgoing::Way;
use crate::themes::keep;

/// Under this name they are in the settings file, all together and without their passwords.
pub const SAVED: &str = "Saved transceivers";
/// How many there can be. Nobody has more on one table, and each needs a thread.
const MOST: usize = 12;

pub const NAME: &str = "Name of the radio";
/// What is typed to find a model in the list.
pub const FIND: &str = "Find a model";

pub const AT_START: &str = "Connect at start";
pub const IN_FRONT: &str = "Only while the app is in front";
pub const ASK_OFF: &str = "Ask to switch the radio off";
pub const FULL: &str = "Start in full screen";

pub const ROUND: &str = "Time between two looks";
const ROUNDS: &[&str] = &["100 ms", "200 ms", "300 ms", "400 ms", "500 ms", "1000 ms"];
pub const PATIENCE: &str = "Time for an answer";
const PATIENCES: &[&str] = &[
    AS_NEEDED, "300 ms", "500 ms", "1000 ms", "2000 ms", "3000 ms",
];
pub const FLOW: &str = "Flow control";
pub const RTS_WIRE: &str = "RTS wire";
pub const DTR_WIRE: &str = "DTR wire";
const AS_NEEDED: &str = "As the radio needs it";
const WIRES: &[&str] = &[AS_NEEDED, "On", "Off"];
pub const S_OFFSET: &str = "S meter offset, dB";
pub const S_SCALE: &str = "S meter scale, %";

/// What this radio does together with others.
pub const ROLE: &str = "Together with other radios";
pub const ALONE: &str = "By itself";
pub const LEADS: &str = "Leads";
pub const FOLLOWS_IT: &str = "Follows";
const ROLES: &[&str] = &[ALONE, LEADS, FOLLOWS_IT];
pub const WHAT: &str = "What it follows";
const ALL: &str = "Frequency and mode";
const FREQUENCY: &str = "Frequency";
const MODE: &str = "Mode";
const WHATS: &[&str] = &[ALL, FREQUENCY, MODE];
pub const SHIFT: &str = "Distance in Hz";
pub const BACK: &str = "The leader follows too";

/// The settings each radio has for itself. A new one of this kind only has to be named here.
const OPTIONS: [&str; 13] = [
    WAY,
    FOLLOW,
    beside::UPLINK,
    MODEL,
    SPEED,
    KEYING,
    ROUND,
    PATIENCE,
    FLOW,
    RTS_WIRE,
    DTR_WIRE,
    ROLE,
    WHAT,
];
const TEXTS: [&str; 12] = [
    NAME, ADDRESS, USER, PASSWORD, PORT, CIV, KEY_PORT, SOUND, SOUND_NAME, S_OFFSET, S_SCALE, SHIFT,
];
/// All of them are off for a new radio.
const SWITCHES: [&str; 8] = [
    SWITCH,
    ALLOWED,
    beside::SPECTRUM,
    beside::SUB_SPECTRUM,
    AT_START,
    IN_FRONT,
    ASK_OFF,
    BACK,
];
/// Not in the file: the first two begin in the same way each time, and passwords have another place.
const NOT_KEPT: [&str; 3] = [SWITCH, ALLOWED, PASSWORD];

/// What this file adds to the switches, options and texts of the app.
pub fn switches() -> impl Iterator<Item = &'static str> {
    [AT_START, IN_FRONT, ASK_OFF, BACK, FULL].into_iter()
}

pub const OWN_OPTIONS: [(&str, &str); 7] = [
    (ROUND, "200 ms"),
    (PATIENCE, AS_NEEDED),
    (FLOW, AS_NEEDED),
    (RTS_WIRE, AS_NEEDED),
    (DTR_WIRE, AS_NEEDED),
    (ROLE, ALONE),
    (WHAT, ALL),
];
pub const OWN_TEXTS: [&str; 5] = [NAME, FIND, S_OFFSET, S_SCALE, SHIFT];

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    Some(
        match name {
            ROUND => ROUNDS,
            PATIENCE => PATIENCES,
            FLOW | RTS_WIRE | DTR_WIRE => WIRES,
            ROLE => ROLES,
            WHAT => WHATS,
            _ => return None,
        }
        .to_vec(),
    )
}

/// The first part of what can be set for a radio beside how it is reached.
pub fn options(way: &str) -> Vec<(&'static str, Item)> {
    let mut all = vec![
        (AT_START, Item::Check),
        (ASK_OFF, Item::Check),
        (ROUND, Item::Options),
        (IN_FRONT, Item::Check),
    ];
    if [CABLE, LAN].contains(&way) {
        all.push((PATIENCE, Item::Options));
    }
    if way == CABLE {
        all.extend([FLOW, RTS_WIRE, DTR_WIRE].map(|name| (name, Item::Options)));
    }
    all.extend([(S_OFFSET, Item::Text("0")), (S_SCALE, Item::Text("100"))]);
    all
}

/// The window opens as large as the screen if that was chosen, whatever it was when the app was closed.
pub fn open_full(config: &mut Config) {
    if config.set.get(FULL).is_some_and(|v| v == "true")
        && let Some(main) = &mut config.main
    {
        main.full = true;
    }
}

/// The settings of one radio, in the order of the lists above.
#[derive(Clone, PartialEq, Debug)]
struct Settings {
    options: [&'static str; OPTIONS.len()],
    texts: [String; TEXTS.len()],
    on: [bool; SWITCHES.len()],
    /// How loud the sound for it is.
    level: f32,
}

fn place(all: &[&str], name: &str) -> usize {
    all.iter().position(|n| *n == name).unwrap_or(0)
}

impl Settings {
    fn option(&self, name: &str) -> &'static str {
        self.options[place(&OPTIONS, name)]
    }

    fn text(&self, name: &str) -> &str {
        &self.texts[place(&TEXTS, name)]
    }

    fn is_on(&self, name: &str) -> bool {
        self.on[place(&SWITCHES, name)]
    }

    /// What differs from a new radio, for the file.
    fn written(&self, new: &Self) -> Map<String, Value> {
        let mut all = Map::new();
        for (i, name) in OPTIONS.iter().enumerate() {
            if self.options[i] != new.options[i] {
                all.insert(name.to_string(), self.options[i].into());
            }
        }
        for (i, name) in TEXTS.iter().enumerate() {
            let text = self.texts[i].trim();
            if text != new.texts[i] {
                all.insert(name.to_string(), text.into());
            }
        }
        for (i, name) in SWITCHES.iter().enumerate() {
            if self.on[i] {
                all.insert(name.to_string(), true.into());
            }
        }
        if self.level != new.level {
            all.insert(LEVEL.into(), self.level.into());
        }
        all.retain(|name, _| !NOT_KEPT.contains(&name.as_str()));
        all
    }

    /// Reads that again. What is wrong in it is left out.
    fn read(new: &Self, get: impl Fn(&str) -> Option<String>) -> Self {
        let mut all = new.clone();
        for (i, name) in OPTIONS.iter().enumerate() {
            let Some(value) = get(name) else { continue };
            // The file of an own model may be gone only for now.
            if *name == MODEL {
                all.options[i] = keep(&value);
            } else if let Some(entry) = Station::entries(name).into_iter().find(|e| *e == value) {
                all.options[i] = entry;
            }
        }
        for (i, name) in TEXTS.iter().enumerate() {
            if let Some(text) = get(name).filter(|_| !NOT_KEPT.contains(name)) {
                all.texts[i] = text;
            }
        }
        for (i, name) in SWITCHES.iter().enumerate() {
            all.on[i] = !NOT_KEPT.contains(name) && get(name).is_some_and(|v| v == "true");
        }
        let level = get(LEVEL).and_then(|l| l.parse().ok());
        all.level = level
            .filter(|l| (0.0..=100.0).contains(l))
            .unwrap_or(new.level);
        all
    }

    /// What it is called while nobody has given it a name.
    fn usual_name(&self) -> String {
        let (way, model) = (self.option(WAY), self.option(MODEL));
        match [CABLE, LAN, setup::PRETEND].contains(&way) {
            true if model == NO_MODEL => "New radio".into(),
            true => model.into(),
            false => way.into(),
        }
    }
}

/// A radio that is saved. While it is the active one its place here holds what belongs to nobody.
struct Saved {
    /// Stays the same whatever happens to the others.
    id: u32,
    settings: Settings,
    transceiver: Transceiver,
    pair: Pair,
}

/// All that are saved, and what goes on between them.
#[derive(Default)]
pub struct Garage {
    all: Vec<Saved>,
    /// Whose settings and connection are in their usual places now. Only for a moment that is another one than the
    /// active radio, which the person sees.
    now: u32,
    active: u32,
    /// The one the others follow.
    lead: Option<u32>,
    /// The maker whose models are listed.
    pub maker: Option<&'static str>,
    /// Looking for the port of a radio.
    search: Option<(u32, Search)>,
    pub progress: Option<Progress>,
    /// To be removed if the person says so once more.
    pub removing: Option<u32>,
    /// To be disconnected, but the person is asked whether to switch it off as well.
    pub leaving: Option<u32>,
    /// It was told to switch itself off. The connection ends when it has heard that.
    off: Option<(u32, Instant)>,
    /// Whether nobody looks at the app.
    pub behind: bool,
}

/// A radio in a few words, for lists.
pub struct Shown {
    pub id: u32,
    pub name: String,
    pub is_active: bool,
    /// The switch that connects it.
    pub is_on: bool,
    pub light: Light,
    pub about: String,
    pub frequency: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Light {
    Off,
    Waiting,
    Connected,
    Sending,
}

impl Light {
    pub fn words(self) -> &'static str {
        match self {
            Self::Off => "not connected",
            Self::Waiting => "waiting",
            Self::Connected => "connected",
            Self::Sending => "sending",
        }
    }
}

// Two radios that go together

/// Where a radio is, for another one that goes along.
#[derive(Clone, PartialEq, Debug)]
struct Spot {
    hz: f64,
    mode: Option<RadioMode>,
}

/// How one follows the leader.
#[derive(Clone, PartialEq, Debug)]
struct Bond {
    frequency: bool,
    mode: bool,
    /// Added to the frequency of the leader, in Hz.
    shift: f64,
    back: bool,
}

/// What has to be done so that both are together again.
#[derive(Clone, PartialEq, Debug)]
enum Move {
    Nothing,
    Follower(Option<f64>, Option<RadioMode>),
    Leader(Option<f64>, Option<RadioMode>),
}

/// Notices which of the two was changed. Only a change moves the other one, so they cannot chase each other.
#[derive(Default)]
struct Pair {
    bond: Option<Bond>,
    leader: Option<Spot>,
    follower: Option<Spot>,
    /// They were asked for something. What they say next is the answer, even if they have rounded.
    leader_asked: bool,
    follower_asked: bool,
}

impl Pair {
    fn step(&mut self, bond: Bond, leader: Spot, follower: Spot) -> Move {
        let new = self.leader.is_none() || self.bond.as_ref() != Some(&bond);
        let old_leader = self.leader.replace(leader.clone());
        let old_follower = self.follower.replace(follower.clone());
        let leader_answers = std::mem::take(&mut self.leader_asked);
        let follower_answers = std::mem::take(&mut self.follower_asked);
        self.bond = Some(bond.clone());
        let hz = |old: &Option<Spot>, from: &Spot, to: &Spot, shift: f64| {
            let moved = new || old.as_ref().is_some_and(|o| o.hz != from.hz);
            Some(from.hz + shift).filter(|hz| bond.frequency && moved && *hz != to.hz && *hz >= 1e3)
        };
        let mode = |old: &Option<Spot>, from: &Spot, to: &Spot| {
            let moved = new || old.as_ref().is_some_and(|o| o.mode != from.mode);
            let wanted = from.mode.clone().filter(|_| bond.mode && moved);
            wanted.filter(|m| to.mode.as_ref().is_none_or(|t| t.name != m.name))
        };
        if new || (old_leader.as_ref() != Some(&leader) && !leader_answers) {
            let to = (
                hz(&old_leader, &leader, &follower, bond.shift),
                mode(&old_leader, &leader, &follower),
            );
            if to != (None, None) {
                self.follower_asked = true;
                return Move::Follower(to.0, to.1);
            }
        } else if bond.back && old_follower.as_ref() != Some(&follower) && !follower_answers {
            let to = (
                hz(&old_follower, &follower, &leader, -bond.shift),
                mode(&old_follower, &follower, &leader),
            );
            if to != (None, None) {
                self.leader_asked = true;
                return Move::Leader(to.0, to.1);
            }
        }
        Move::Nothing
    }
}

/// A number as people write it, with a point or a comma. Nothing is `usual`.
fn number(text: &str, usual: f64) -> Result<f64, String> {
    let text = text.trim().replace(',', ".").replace(' ', "");
    // Some keyboards write a longer minus.
    let text = text.replace('\u{2212}', "-");
    match text.is_empty() {
        true => Ok(usual),
        false => text
            .parse()
            .ok()
            .filter(|n: &f64| n.is_finite())
            .ok_or(format!("\"{text}\" is no number")),
    }
}

/// `200 ms`; anything else is nothing.
fn time(text: &str) -> Option<Duration> {
    let digits = text.strip_suffix(" ms")?;
    Some(Duration::from_millis(digits.parse().ok()?))
}

fn wire(text: &str) -> Option<bool> {
    match text {
        "On" => Some(true),
        "Off" => Some(false),
        _ => None,
    }
}

impl Transceiver {
    fn spot(&self) -> Option<Spot> {
        Some(Spot {
            hz: self.status.frequency?,
            mode: self.status.mode.clone(),
        })
    }

    fn is_settled(&self) -> bool {
        let status = &self.status;
        status.connection == Connection::Connected && status.settled && !status.sending
    }

    /// Goes to the place of another radio, in the mode that comes closest.
    fn go_along(&self, hz: Option<f64>, mode: Option<RadioMode>) {
        let Some((_, rig)) = &self.rig else { return };
        if let Some(mode) = mode {
            let same = |m: &&String| m.eq_ignore_ascii_case(&mode.name);
            let like = self.status.mode.as_ref().and_then(|m| m.like);
            match (self.status.portrait.modes.iter().find(same), mode.like) {
                (Some(name), _) => rig.set_mode_named(name),
                (None, Some(other)) if like != Some(other) => rig.set_mode(other),
                _ => {}
            }
        }
        if let Some(hz) = hz {
            rig.set_frequency(hz);
        }
    }
}

impl Garage {
    /// The number of the radio in its usual place.
    pub fn number(&self) -> u32 {
        self.now
    }

    /// Whether the radio in its usual place is the one the person sees.
    pub fn is_active(&self) -> bool {
        self.now == self.active
    }

    fn place(&self, id: u32) -> Option<usize> {
        self.all.iter().position(|r| r.id == id)
    }

    /// Says goodbye to all radios that wait here, at the same time.
    pub fn close(&mut self) {
        self.search = None;
        let rigs: Vec<Rig> = (self.all.iter_mut())
            .filter_map(|r| Some(r.transceiver.rig.take()?.1))
            .collect();
        std::thread::scope(|s| {
            for rig in rigs {
                s.spawn(move || rig.close());
            }
        });
    }
}

// Which is which

impl Station {
    fn new_radio(&self) -> Settings {
        let usual = |name| self.defaults.option(name).unwrap_or_default();
        Settings {
            options: OPTIONS.map(usual),
            texts: TEXTS.map(|_| String::new()),
            on: [false; SWITCHES.len()],
            level: 50.0,
        }
    }

    /// The settings in their usual places.
    fn settings_now(&self) -> Settings {
        Settings {
            options: OPTIONS.map(|name| self.option(name)),
            texts: TEXTS.map(|name| self.text(name).to_string()),
            on: SWITCHES.map(|name| self.is_on(name)),
            level: self.value(Slider::Radio),
        }
    }

    /// Puts a radio where the active one is, and what was there into its place here.
    fn exchange(&mut self, id: u32) {
        let Some(place) = self.garage.place(id) else {
            return;
        };
        let radio = &mut self.garage.all[place];
        let there = &mut radio.settings;
        for (name, value) in OPTIONS.into_iter().zip(&mut there.options) {
            std::mem::swap(self.options.entry(name).or_default(), value);
        }
        for (name, value) in TEXTS.into_iter().zip(&mut there.texts) {
            std::mem::swap(self.texts.entry(name).or_default(), value);
        }
        for (name, on) in SWITCHES.into_iter().zip(&mut there.on) {
            let was = match on {
                true => !self.on.insert(name),
                false => self.on.remove(name),
            };
            *on = was;
        }
        std::mem::swap(&mut self.transceiver, &mut radio.transceiver);
        let mut level = there.level;
        self.swap_value(Slider::Radio, &mut level);
        self.garage.all[place].settings.level = level;
    }

    fn bring(&mut self, id: u32) {
        let now = self.garage.now;
        if id != now && self.garage.place(id).is_some() {
            self.exchange(now);
            self.exchange(id);
            self.garage.now = id;
        }
    }

    /// Reads one setting of a radio, wherever it is.
    fn of_radio<'a>(&'a self, radio: &'a Saved, name: &str) -> &'a str {
        let (is_here, option) = (radio.id == self.garage.now, OPTIONS.contains(&name));
        match (is_here, option) {
            (true, true) => self.option(name),
            (true, false) => self.text(name),
            (false, true) => radio.settings.option(name),
            (false, false) => radio.settings.text(name),
        }
    }

    fn is_on_of(&self, radio: &Saved, name: &str) -> bool {
        match radio.id == self.garage.now {
            true => self.is_on(name),
            false => radio.settings.is_on(name),
        }
    }

    fn transceiver_of<'a>(&'a self, radio: &'a Saved) -> &'a Transceiver {
        match radio.id == self.garage.now {
            true => &self.transceiver,
            false => &radio.transceiver,
        }
    }

    /// The names of all radios, each different from the others.
    fn radio_names(&self) -> Vec<(u32, String)> {
        let mut all: Vec<(u32, String)> = Vec::new();
        for radio in &self.garage.all {
            let own = self.of_radio(radio, NAME).trim();
            let name = match own.is_empty() {
                false => own.to_string(),
                true if radio.id == self.garage.now => self.settings_now().usual_name(),
                true => radio.settings.usual_name(),
            };
            let is_free = |n: &str| all.iter().all(|a| !a.1.eq_ignore_ascii_case(n));
            let more = (2..).map(|n| format!("{name} {n}"));
            let free = std::iter::once(name.clone())
                .chain(more)
                .find(|n| is_free(n));
            all.push((radio.id, free.unwrap_or(name)));
        }
        all
    }

    fn radio_called(&self, name: &str) -> Result<u32, String> {
        let wanted = name.trim();
        let names = self.radio_names();
        let found = names.iter().find(|n| n.1.eq_ignore_ascii_case(wanted));
        found.map(|n| n.0).ok_or_else(|| {
            let names = self.transceivers().join(", ");
            format!("There is no radio \"{name}\". Possible: {names}")
        })
    }

    /// The names of the saved radios.
    pub fn transceivers(&self) -> Vec<String> {
        self.radio_names().into_iter().map(|n| n.1).collect()
    }

    /// The name of the active one.
    pub fn transceiver_name(&self) -> String {
        let id = self.garage.active;
        let found = self.radio_names().into_iter().find(|n| n.0 == id);
        found.map(|n| n.1).unwrap_or_default()
    }

    /// A saved radio by its name, connected or not.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "for what needs a radio by its name")
    )]
    pub fn transceiver_called(&self, name: &str) -> Option<&Transceiver> {
        let place = self.garage.place(self.radio_called(name).ok()?)?;
        Some(self.transceiver_of(&self.garage.all[place]))
    }

    /// Makes this radio the active one for what is done here, with its settings. Who uses the app sees nothing of it.
    pub fn with_transceiver<T>(
        &mut self,
        name: &str,
        run: impl FnOnce(&mut Self) -> T,
    ) -> Result<T, String> {
        let id = self.radio_called(name)?;
        Ok(self.with_radio(id, run))
    }

    pub fn with_radio<T>(&mut self, id: u32, run: impl FnOnce(&mut Self) -> T) -> T {
        let (before, active) = (self.garage.now, self.garage.active);
        self.bring(id);
        let result = run(self);
        // Another one may have been chosen meanwhile, or this one removed.
        let back = match self.garage.active == active && self.garage.place(before).is_some() {
            true => before,
            false => self.garage.active,
        };
        self.bring(back);
        result
    }

    /// All of them, for lists.
    pub fn radios_shown(&self) -> Vec<Shown> {
        let names = self.radio_names();
        let all = self.garage.all.iter().zip(names);
        all.map(|(radio, (id, name))| {
            let (there, is_on) = (self.transceiver_of(radio), self.is_on_of(radio, SWITCH));
            let status = &there.status;
            let light = match &status.connection {
                _ if !is_on => Light::Off,
                Connection::Connected if status.sending || status.keyed => Light::Sending,
                Connection::Connected => Light::Connected,
                _ => Light::Waiting,
            };
            let (way, model) = (self.of_radio(radio, WAY), self.of_radio(radio, MODEL));
            let mut about = Vec::new();
            if [CABLE, LAN, setup::PRETEND].contains(&way) && !name.contains(model) {
                about.push(model.to_string());
            }
            if way != name {
                about.push(way.to_string());
            }
            if way == CABLE {
                let port = self.of_radio(radio, PORT).trim();
                about.extend(Some(port.to_string()).filter(|p| !p.is_empty()));
            }
            match self.of_radio(radio, ROLE) {
                LEADS => about.push("leads".into()),
                FOLLOWS_IT => about.push("follows".into()),
                _ => {}
            }
            Shown {
                id,
                name,
                is_active: id == self.garage.active,
                is_on,
                light,
                about: about.join(", "),
                frequency: status.frequency.filter(|_| is_on),
            }
        })
        .collect()
    }
}

// The list

impl Station {
    /// Reads the saved radios at the start. A file of an earlier version has only one, with its settings among all the
    /// others.
    pub fn open_garage(&mut self) {
        let new = self.new_radio();
        let set = &self.config.set;
        let kept = set
            .get(SAVED)
            .and_then(|text| serde_json::from_str(text).ok());
        let kept: Value = kept.unwrap_or_default();
        let mut all: Vec<Saved> = Vec::new();
        for radio in kept["radios"].as_array().into_iter().flatten().take(MOST) {
            let id = radio["id"].as_u64().and_then(|id| u32::try_from(id).ok());
            let Some(id) = id.filter(|id| all.iter().all(|r| r.id != *id)) else {
                continue;
            };
            let settings = Settings::read(&new, |name| match &radio["set"][name] {
                Value::Null => None,
                Value::String(text) => Some(text.clone()),
                other => Some(other.to_string()),
            });
            all.push(Saved::new(id, settings));
        }
        if all.is_empty() {
            let mut settings = Settings::read(&new, |name| set.get(name).cloned());
            // It was connected again if it was connected when the app was closed.
            let was_on = set.get(SWITCH).is_some_and(|v| v == "true");
            settings.on[place(&SWITCHES, AT_START)] |= was_on;
            all.push(Saved::new(1, settings));
        }
        for radio in &mut all {
            let settings = &mut radio.settings;
            settings.on[place(&SWITCHES, SWITCH)] = settings.is_on(AT_START);
        }
        let active = kept["active"].as_u64().unwrap_or(0) as u32;
        let active = all
            .iter()
            .find(|r| r.id == active)
            .map_or(all[0].id, |r| r.id);
        self.garage = Garage {
            all,
            now: active,
            active,
            ..Default::default()
        };
        // Its place here gets what nobody needs.
        self.exchange(active);
    }

    /// Notes them in the settings.
    pub fn note_garage(&mut self) {
        let new = self.new_radio();
        let radios = self.garage.all.iter().map(|radio| {
            let settings = match radio.id == self.garage.now {
                true => self.settings_now(),
                false => radio.settings.clone(),
            };
            json!({"id": radio.id, "set": settings.written(&new)})
        });
        let radios: Vec<Value> = radios.collect();
        let text = json!({"active": self.garage.active, "radios": radios}).to_string();
        self.config.set.insert(SAVED.into(), text);
    }

    /// The passwords of all radios by their number, for the file only this user may read.
    pub fn radio_passwords(&self) -> std::collections::BTreeMap<String, String> {
        let all = self.garage.all.iter();
        all.map(|r| (r.id.to_string(), self.of_radio(r, PASSWORD).to_string()))
            .filter(|(_, password)| !password.is_empty())
            .collect()
    }

    /// `single` is the one an earlier version knew.
    pub fn take_radio_passwords(
        &mut self,
        all: &std::collections::BTreeMap<String, String>,
        single: &str,
    ) {
        let now = self.garage.now;
        for radio in &mut self.garage.all {
            let known = all.get(&radio.id.to_string()).cloned();
            let password = match radio.id == now {
                true => known.unwrap_or_else(|| single.to_string()),
                false => known.unwrap_or_default(),
            };
            match radio.id == now {
                true => _ = self.texts.insert(PASSWORD, password),
                false => radio.settings.texts[place(&TEXTS, PASSWORD)] = password,
            }
        }
    }

    /// What of the radios that are not active must not be in a log.
    pub fn private_of_radios(&self) -> Vec<(String, &'static str)> {
        let mut all = Vec::new();
        for radio in &self.garage.all {
            let mut add = |name: &str, instead| {
                all.push((self.of_radio(radio, name).trim().to_string(), instead));
            };
            add(PASSWORD, "(secret)");
            add(USER, "(user)");
            add(ADDRESS, "(transceiver)");
            add(SOUND, "(sound device)");
            add(SOUND_NAME, "(sound device)");
        }
        all
    }

    /// Makes it the active one, as a click on its tab does. What the other one was sending ends.
    pub fn choose_transceiver(&mut self, id: u32) {
        if self.garage.place(id).is_none() || id == self.garage.active {
            return;
        }
        // Whatever was going to send would otherwise go on with the other radio.
        if self.is_on(ALLOWED) {
            if self.outgoing_way() == Way::Radio && self.is_outgoing() {
                self.stop_outgoing();
            }
            if self.is_ft8_sending() {
                self.stop_ft8();
            }
        }
        if self.is_over() || self.transceiver.status.keyed {
            self.stop_over();
        }
        let is_own = |f: &'static str| TEXTS.contains(&f) || f == FIND;
        if self.editing.is_some_and(is_own) {
            self.editing = None;
        }
        self.garage.active = id;
        self.garage.maker = None;
        self.texts.insert(FIND, String::new());
        self.bring(id);
        self.unsaved = true;
    }

    fn add_settings(&mut self, settings: Settings) -> Result<(), String> {
        if self.garage.all.len() >= MOST {
            return Err(format!("There can be up to {MOST} radios"));
        }
        let id = self.garage.all.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        self.garage.all.push(Saved::new(id, settings));
        self.choose_transceiver(id);
        Ok(())
    }

    /// Adds a radio that has to be set up, and makes it the active one.
    pub fn add_transceiver(&mut self, name: &str) -> Result<(), String> {
        if !name.trim().is_empty() && self.radio_called(name).is_ok() {
            return Err(format!("There is a radio called {name} already"));
        }
        let mut settings = self.new_radio();
        settings.texts[place(&TEXTS, NAME)] = name.trim().into();
        settings.options[place(&OPTIONS, WAY)] = setup::ways()[0];
        self.add_settings(settings)
    }

    /// Another one with the same settings. It is not connected, because both would want the same port.
    pub fn copy_transceiver(&mut self) -> Result<(), String> {
        let mut settings = self.settings_now();
        for name in [
            SWITCH,
            ALLOWED,
            AT_START,
            beside::SPECTRUM,
            beside::SUB_SPECTRUM,
        ] {
            settings.on[place(&SWITCHES, name)] = false;
        }
        settings.options[place(&OPTIONS, ROLE)] = ALONE;
        self.add_settings(settings)
    }

    /// Forgets a radio with everything that was set for it. The last one becomes a new one.
    pub fn remove_transceiver(&mut self, id: u32) {
        let Some(place) = self.garage.place(id) else {
            return;
        };
        self.garage.removing = None;
        self.with_radio(id, |s| {
            s.stop_over();
            s.on.remove(SWITCH);
            for spectrum in beside::SPECTRA {
                s.on.remove(spectrum);
            }
            s.follow_beside();
            s.transceiver = Transceiver::default();
        });
        if self.garage.all.len() == 1 {
            let next = Saved::new(id + 1, self.new_radio());
            self.garage.all.push(next);
        }
        if self.garage.active == id {
            let next = if place == 0 { 1 } else { place - 1 };
            self.choose_transceiver(self.garage.all[next].id);
        }
        self.garage.all.retain(|r| r.id != id);
        self.unsaved = true;
    }

    /// Connects this radio or ends it, whether it is the active one or not.
    pub fn connect_radio(&mut self, id: u32, on: bool) {
        self.with_radio(id, |s| {
            if s.is_on(SWITCH) == on {
                return;
            }
            let can =
                |c: &perfect_sdr_rig::Control| c.name == "power_off" && c.kind == Kind::Action;
            let status = &s.transceiver.status;
            let asks = !on
                && s.is_on(ASK_OFF)
                && status.connection == Connection::Connected
                && status.portrait.controls.iter().any(can);
            match asks {
                true => s.garage.leaving = Some(id),
                false => s.toggle(SWITCH),
            }
        });
        if self.garage.leaving == Some(id) {
            self.choose_transceiver(id);
            self.show(Screen::Rig);
        }
    }

    /// The button beside the name of the screen.
    pub fn press_connect(&mut self) {
        self.connect_radio(self.garage.active, !self.is_on(SWITCH));
    }

    /// The answer to whether the radio is to be switched off when it is disconnected.
    pub fn leave_radio(&mut self, switch_off: bool) {
        let Some(id) = self.garage.leaving.take() else {
            return;
        };
        self.with_radio(id, |s| {
            if switch_off {
                match s.set_transceiver_control("power_off", 1.0) {
                    Ok(()) => return s.garage.off = Some((id, Instant::now())),
                    Err(e) => s.say(e),
                }
            }
            if s.is_on(SWITCH) {
                s.toggle(SWITCH);
            }
        });
    }
}

impl Saved {
    fn new(id: u32, settings: Settings) -> Self {
        Self {
            id,
            settings,
            transceiver: Transceiver::default(),
            pair: Pair::default(),
        }
    }
}

// What goes on all the time

impl Station {
    /// The page with the saved radios.
    pub fn open_connections(&mut self) {
        self.show(Screen::Rig);
        self.set_option(PAGE, "Connections");
    }

    /// Keeps the radios connected that are not the active one, and brings together what goes together.
    pub(super) fn follow_garage(&mut self) {
        let now = self.garage.now;
        let is_used = |r: &&Saved| {
            let there = &r.transceiver;
            r.id != now
                && (r.settings.is_on(SWITCH) || there.rig.is_some() || there.missing.is_some())
        };
        let others = self.garage.all.iter().filter(is_used).map(|r| r.id);
        for id in others.collect::<Vec<_>>() {
            self.with_radio(id, Self::follow_this_transceiver);
        }
        if let Some((id, since)) = self.garage.off {
            let heard = self.with_radio(id, |s| s.transceiver.status.settled);
            let waited = since.elapsed();
            if waited > Duration::from_millis(1500) || heard && waited > Duration::from_millis(500)
            {
                self.garage.off = None;
                self.with_radio(id, |s| {
                    if s.is_on(SWITCH) {
                        s.toggle(SWITCH);
                    }
                });
            }
        }
        self.follow_leader();
        self.follow_search();
    }

    fn set_role(&mut self, id: u32, role: &'static str) {
        self.with_radio(id, |s| _ = s.options.insert(ROLE, role));
    }

    /// Only one can lead. The one that was told to do so last does.
    fn find_leader(&mut self) -> Option<u32> {
        let leads = |r: &&Saved| self.of_radio(r, ROLE) == LEADS;
        let all: Vec<u32> = self.garage.all.iter().filter(leads).map(|r| r.id).collect();
        let new = all.iter().find(|id| self.garage.lead != Some(**id));
        let lead = new.or(all.first()).copied();
        for id in all.into_iter().filter(|id| Some(*id) != lead) {
            self.set_role(id, FOLLOWS_IT);
        }
        self.garage.lead = lead;
        lead
    }

    fn bond_of(&self, radio: &Saved) -> Option<Bond> {
        let what = self.of_radio(radio, WHAT);
        Some(Bond {
            frequency: what != MODE,
            mode: what != FREQUENCY,
            // Half a number is typed right now, or it is none.
            shift: number(self.of_radio(radio, SHIFT), 0.0)
                .ok()
                .filter(|_| self.editing != Some(SHIFT))?,
            back: self.is_on_of(radio, BACK),
        })
    }

    /// Where this radio is, unless that is about to change.
    fn ready_spot(&self, radio: &Saved) -> Option<Spot> {
        let there = self.transceiver_of(radio);
        // A satellite decides about it then.
        let moves = there.work.with;
        there.spot().filter(|_| there.is_settled() && !moves)
    }

    fn follow_leader(&mut self) {
        let lead = self.find_leader().and_then(|id| self.garage.place(id));
        let leader = lead.and_then(|place| self.ready_spot(&self.garage.all[place]));
        for i in 0..self.garage.all.len() {
            let radio = &self.garage.all[i];
            let follows = Some(i) != lead && self.of_radio(radio, ROLE) == FOLLOWS_IT;
            let there = self.transceiver_of(radio);
            let connected = there.status.connection == Connection::Connected;
            if !follows || lead.is_none() || !connected {
                self.garage.all[i].pair = Pair::default();
                continue;
            }
            let (Some(leader), Some(follower), Some(bond)) =
                (leader.clone(), self.ready_spot(radio), self.bond_of(radio))
            else {
                continue;
            };
            match self.garage.all[i].pair.step(bond, leader, follower) {
                Move::Nothing => {}
                Move::Follower(hz, mode) => {
                    self.transceiver_of(&self.garage.all[i]).go_along(hz, mode);
                }
                Move::Leader(hz, mode) => {
                    if let Some(lead) = lead {
                        let lead = &self.garage.all[lead];
                        self.transceiver_of(lead).go_along(hz, mode);
                    }
                    // The others look at the leader again when it is there.
                    return;
                }
            }
        }
    }

    /// How the active radio is spoken to, or what is wrong in the settings for that.
    pub(super) fn tuning(&self) -> Result<Tuning, String> {
        let own = self.option(WAY) == CABLE;
        let wire = |name| wire(self.option(name)).filter(|_| own);
        let scale = number(self.text(S_SCALE), 100.0)?;
        if !(1.0..=1000.0).contains(&scale) {
            return Err("The scale of the S meter must be 1 to 1000 %".into());
        }
        Ok(Tuning {
            poll: time(self.option(ROUND)).unwrap_or(Tuning::default().poll),
            answer: time(self.option(PATIENCE)),
            pause: None,
            flow: wire(FLOW),
            rts: wire(RTS_WIRE),
            dtr: wire(DTR_WIRE),
            signal_scale: scale / 100.0,
            signal_offset: number(self.text(S_OFFSET), 0.0)?,
        })
    }

    /// Whether nobody needs to know now how the radio stands.
    pub(super) fn may_rest(&self) -> bool {
        self.garage.behind
            && self.is_on(IN_FRONT)
            && !self.is_over()
            && !self.transceiver.status.sending
    }
}

// Finding the port of a radio

impl Station {
    /// Tries all serial ports with the chosen model.
    pub fn find_transceiver(&mut self) -> Result<(), String> {
        let model = setup::model(self.option(MODEL));
        let model: Arc<Definition> = model.ok_or("Choose the model of your radio first")?;
        let id = self.garage.now;
        // What another radio uses cannot be opened, and must not be disturbed.
        let used: Vec<String> = (self.garage.all.iter())
            .filter(|r| r.id != id && self.is_on_of(r, SWITCH) && self.of_radio(r, WAY) == CABLE)
            .map(|r| self.of_radio(r, PORT).trim().to_string())
            .collect();
        let ports = setup::ports().into_iter().map(|p| p.0);
        let ports: Vec<String> = ports.filter(|p| !used.contains(p)).collect();
        if ports.is_empty() {
            return Err(
                "There is no free serial port. Plug in the cable of the radio and install its driver".into(),
            );
        }
        if self.is_on(SWITCH) {
            self.toggle(SWITCH);
            self.transceiver.close();
        }
        let search = Search::start(model, ports);
        self.garage.progress = Some(search.progress());
        self.garage.search = Some((id, search));
        Ok(())
    }

    pub fn is_finding(&self) -> bool {
        self.garage.search.is_some()
    }

    pub fn stop_finding(&mut self) {
        if self.garage.search.take().is_some() {
            self.garage.progress = None;
        }
    }

    fn follow_search(&mut self) {
        let Some((id, search)) = &self.garage.search else {
            return;
        };
        let (id, progress) = (*id, search.progress());
        let (found, ended) = (progress.found.clone(), progress.ended);
        self.garage.progress = Some(progress);
        if !ended {
            return;
        }
        self.garage.search = None;
        let Some(found) = found else {
            return self.say("No radio has answered. Is it switched on, and is the model right?");
        };
        self.with_radio(id, |s| {
            match found.baud {
                Some(baud) => {
                    s.options.insert(WAY, CABLE);
                    s.texts.insert(PORT, found.port.clone());
                    let baud = baud.to_string();
                    let speed = setup::SPEEDS.iter().find(|s| **s == baud);
                    s.options.insert(SPEED, speed.unwrap_or(&setup::SPEEDS[0]));
                }
                None => {
                    s.options.insert(WAY, LAN);
                    s.texts.insert(ADDRESS, found.port.clone());
                }
            }
            s.options.insert(MODEL, keep(&found.radio.title()));
            let civ = found.civ.map(|a| format!("{a:02X}"));
            s.texts.insert(CIV, civ.unwrap_or_default());
        });
        self.unsaved = true;
        self.say(format!("Found: {} at {}", found.radio.title(), found.port));
    }

    /// What the search does or has found, in words.
    pub fn finding_words(&self) -> Option<String> {
        let now = self.garage.progress.as_ref()?;
        Some(match (&now.found, now.ended) {
            (Some(found), _) => {
                let speed = found.baud.map_or(String::new(), |b| format!(", {b} baud"));
                format!("Found: {} at {}{speed}", found.radio.title(), found.port)
            }
            (None, true) => "No radio has answered".into(),
            (None, false) => {
                let speed = now.baud.map_or(String::new(), |b| format!(", {b} baud"));
                let count = format!("{} of {}", now.done + 1, now.all.max(1));
                format!("Trying {}{speed} ({count})", now.port)
            }
        })
    }
}

// For Ctrl+K and other programs

impl Station {
    pub fn garage_functions(&self) -> Vec<(String, &'static str, Run)> {
        let mut all: Vec<(String, &'static str, Run)> = Vec::new();
        for (id, name) in self.radio_names() {
            let run = move |s: &mut Self| s.choose_transceiver(id);
            all.push((format!("Radio: {name}"), "Saved radios", Box::new(run)));
        }
        let page = Self::open_connections;
        let deeds: [(&str, &str, Run); 6] = [
            ("Saved radios", "Saved radios", Box::new(page)),
            (
                "Add a radio",
                "Saved radios",
                Box::new(move |s| {
                    page(s);
                    let done = s.add_transceiver("");
                    s.or_say(done);
                }),
            ),
            (
                "Copy this radio",
                "Saved radios",
                Box::new(move |s| {
                    page(s);
                    let done = s.copy_transceiver();
                    s.or_say(done);
                }),
            ),
            (
                "Remove this radio",
                "Saved radios",
                Box::new(move |s| {
                    page(s);
                    s.garage.removing = Some(s.garage.active);
                }),
            ),
            (
                "Find my radio",
                "Find my radio",
                Box::new(move |s| {
                    page(s);
                    let done = s.find_transceiver();
                    s.or_say(done);
                }),
            ),
            (
                "Choose the model of the radio",
                MODEL,
                Box::new(move |s| {
                    page(s);
                    if ![CABLE, LAN, setup::PRETEND].contains(&s.option(WAY)) {
                        s.set_option(WAY, setup::ways()[0]);
                    }
                    s.edit(FIND);
                }),
            ),
        ];
        all.extend(deeds.map(|(name, help, run)| (name.to_string(), help, run)));
        all
    }

    pub fn garage_state(&self) -> Value {
        let radios = self.radios_shown().into_iter();
        let radios = radios.zip(&self.garage.all).map(|(shown, radio)| {
            json!({
                "name": shown.name, "active": shown.is_active, "on": shown.is_on,
                "connected": matches!(shown.light, Light::Connected | Light::Sending),
                "transmitting": shown.light == Light::Sending,
                "way": self.of_radio(radio, WAY),
                "model": Some(self.of_radio(radio, MODEL)).filter(|m| *m != NO_MODEL),
                "frequency_hz": shown.frequency,
                "together": self.of_radio(radio, ROLE),
            })
        });
        radios.collect::<Vec<_>>().into()
    }

    /// What of the tool `transceiver` is about the list of radios. Nothing for everything else.
    pub(super) fn garage_command(&mut self, wish: &Wish) -> Option<Result<Value, String>> {
        let name = wish.radio.as_deref();
        let missing = || Err("radio is missing".to_string());
        let done = match wish.action.as_deref()? {
            "list_radios" => Ok(()),
            "add_radio" => self.add_transceiver(name.unwrap_or_default()),
            "copy_radio" => match name {
                None => self.copy_transceiver(),
                Some(name) => self.radio_called(name).and_then(|id| {
                    self.choose_transceiver(id);
                    self.copy_transceiver()
                }),
            },
            "choose_radio" => match name {
                Some(name) => self
                    .radio_called(name)
                    .map(|id| self.choose_transceiver(id)),
                None => missing(),
            },
            "remove_radio" => match name {
                Some(name) => self
                    .radio_called(name)
                    .map(|id| self.remove_transceiver(id)),
                None => missing(),
            },
            "find_radio" => {
                let id = name.map_or(Ok(self.garage.active), |n| self.radio_called(n));
                // Asking again tells how far it is.
                match self.is_finding() {
                    true => Ok(()),
                    false => id.and_then(|id| self.with_radio(id, Self::find_transceiver)),
                }
            }
            "stop" if name.is_none() => {
                // Whoever wants silence means all of them.
                let ids: Vec<u32> = self.garage.all.iter().map(|r| r.id).collect();
                for id in ids {
                    self.with_radio(id, Self::stop_over);
                }
                return None;
            }
            _ => return None,
        };
        Some(done.map(|()| {
            json!({
                "radios": self.garage_state(),
                "finding": self.finding_words(),
                "tried": self.garage.progress.as_ref().map(|p| {
                    p.tried.iter().map(|t| json!({"port": t.port, "why": t.why})).collect::<Vec<_>>()
                }),
            })
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(hz: f64, mode: &str) -> Spot {
        Spot {
            hz,
            mode: Some(RadioMode {
                name: mode.into(),
                like: None,
            }),
        }
    }

    fn bond(shift: f64, back: bool) -> Bond {
        Bond {
            frequency: true,
            mode: true,
            shift,
            back,
        }
    }

    fn mode(name: &str) -> Option<RadioMode> {
        spot(0.0, name).mode
    }

    #[test]
    fn one_goes_where_the_other_is() {
        let mut pair = Pair::default();
        let mut step = |leader, follower| pair.step(bond(100.0, false), leader, follower);
        // At once when they come together.
        let first = step(spot(7e6, "CW"), spot(14e6, "USB"));
        assert_eq!(first, Move::Follower(Some(7_000_100.0), mode("CW")));
        // It can only do full ten Hz, and is left alone with that.
        let there = spot(7_000_110.0, "CW");
        assert_eq!(step(spot(7e6, "CW"), there.clone()), Move::Nothing);
        assert_eq!(step(spot(7e6, "CW"), there.clone()), Move::Nothing);
        let next = step(spot(7.1e6, "CW"), there);
        assert_eq!(next, Move::Follower(Some(7_100_100.0), None));
        // Somebody tunes the one that follows. It stays until the leader is tuned again.
        assert_eq!(step(spot(7.1e6, "CW"), spot(7.2e6, "CW")), Move::Nothing);
        assert_eq!(step(spot(7.1e6, "CW"), spot(7.3e6, "CW")), Move::Nothing);
        let next = step(spot(7.1e6, "LSB"), spot(7.3e6, "CW"));
        assert_eq!(next, Move::Follower(None, mode("LSB")));
    }

    #[test]
    fn both_ways_do_not_chase_each_other() {
        let mut pair = Pair::default();
        let mut step = |leader, follower| pair.step(bond(-1000.0, true), leader, follower);
        let (a, b) = (spot(7e6, "CW"), spot(6.999e6, "CW"));
        assert_eq!(step(a.clone(), b), Move::Nothing);
        let b = spot(6.9995e6, "CW");
        assert_eq!(
            step(a, b.clone()),
            Move::Leader(Some(7.0005e6), None),
            "the follower was tuned"
        );
        // The leader rounds. That is an answer and moves nobody.
        for _ in 0..3 {
            assert_eq!(step(spot(7.0006e6, "CW"), b.clone()), Move::Nothing);
        }
        let next = step(spot(7.1e6, "CW"), b);
        assert_eq!(next, Move::Follower(Some(7.099e6), None));
    }

    #[test]
    fn only_what_is_wanted_follows() {
        let only = |frequency, mode| Bond {
            frequency,
            mode,
            ..bond(0.0, false)
        };
        let (a, b) = (spot(7e6, "CW"), spot(14e6, "USB"));
        let first = Pair::default().step(only(true, false), a.clone(), b.clone());
        assert_eq!(first, Move::Follower(Some(7e6), None));
        let first = Pair::default().step(only(false, true), a.clone(), b.clone());
        assert_eq!(first, Move::Follower(None, mode("CW")));
        // Below zero there is nothing.
        let far = Bond {
            mode: false,
            ..bond(-8e6, false)
        };
        assert_eq!(Pair::default().step(far, a, b), Move::Nothing);
    }

    #[test]
    fn reads_numbers_and_times() {
        assert_eq!(number(" ", 7.0), Ok(7.0));
        assert_eq!(number("-1,5", 0.0), Ok(-1.5));
        assert_eq!(number("116 000 000", 0.0), Ok(116e6));
        assert_eq!(number("\u{2212}3", 0.0), Ok(-3.0));
        for wrong in ["many", "NaN", "inf", "1e999"] {
            assert!(number(wrong, 0.0).is_err(), "{wrong}");
        }
        assert_eq!(time("200 ms"), Some(Duration::from_millis(200)));
        assert_eq!(time(AS_NEEDED), None);
        assert!(ROUNDS.iter().all(|r| time(r).is_some()));
    }

    #[test]
    fn settings_come_back_without_what_is_secret() {
        let new = Settings {
            options: OPTIONS.map(|name| {
                let own = OWN_OPTIONS.iter().find(|o| o.0 == name);
                own.map_or("", |o| o.1)
            }),
            texts: TEXTS.map(|_| String::new()),
            on: [false; SWITCHES.len()],
            level: 50.0,
        };
        let mut all = new.clone();
        all.options[place(&OPTIONS, ROUND)] = "500 ms";
        all.options[place(&OPTIONS, MODEL)] = "A radio of my own";
        all.texts[place(&TEXTS, NAME)] = "Upstairs".into();
        all.on[place(&SWITCHES, AT_START)] = true;
        all.level = 20.0;
        let kept = all.clone();
        all.texts[place(&TEXTS, PASSWORD)] = "secret".into();
        all.on[place(&SWITCHES, ALLOWED)] = true;
        all.on[place(&SWITCHES, SWITCH)] = true;
        let written = all.written(&new);
        assert_eq!(written.len(), 5, "{written:?}");
        let get = |name: &str| {
            let value = written.get(name)?;
            Some(value.as_str().map_or(value.to_string(), str::to_string))
        };
        assert_eq!(Settings::read(&new, get), kept);
        // A file somebody has written into.
        let wrong = |name: &str| match name {
            MODEL => None,
            SWITCH | ALLOWED => Some("true".to_string()),
            _ => Some("nonsense".into()),
        };
        let read = Settings::read(&new, wrong);
        assert_eq!(
            (read.options, read.on, read.level),
            (new.options, new.on, 50.0)
        );
        assert_eq!(read.text(PASSWORD), "");
    }
}
