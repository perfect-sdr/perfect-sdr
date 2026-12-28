// SPDX-License-Identifier: MPL-2.0

//! Radios that people everywhere share through SpyServer and KiwiSDR, and the public lists of them.
//!
//! The lists are loaded when somebody opens the page, not before. Nothing is sent to the radios until one is chosen:
//! their owners do not want programs that try them all. What a radio is good for is therefore worked out from the
//! lists, see `aims.rs`.

pub mod aims;
mod kiwis;

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use perfect_sdr_engine::spyserver;
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

use crate::logbook::distance;
use crate::orbit_data::agent;
use crate::station::*;
use crate::tablet::Sheet;
use crate::words::raw;
use aims::{Aim, Flyby};

/// The field for what is looked for.
pub const FIND: &str = "Find a public radio";
const SOURCE: &str = "https://airspy.com/directory/status.json";
/// Where a radio for shortwave begins, in the 40 m band.
const SHORTWAVE: f64 = 7.1e6;
/// The places change all the time, but nobody needs them by the second.
const FRESH: Duration = Duration::from_secs(120);
pub const ABOUT: &str = "People everywhere share these radios with SpyServer and KiwiSDR. Some do not answer. The lists \
    come from airspy.com and rx.linkfanel.net, and the owner of a radio sees your internet address when you connect.";
/// As many are shown; who wants others can look for them.
pub const MOST: usize = 40;
/// What owners leave in the form when they fill in nothing.
const NOTHING: [&str; 3] = ["no description", "anonymous", "none"];

/// A radio in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    pub address: String,
    /// What the owner wrote about it, or what it is.
    pub name: String,
    /// The place in words, if the owner wrote it down.
    pub town: String,
    pub antenna: String,
    pub kind: String,
    /// In Hz.
    pub range: (f64, f64),
    /// Where it is tuned to at the moment, in Hz.
    pub center: f64,
    /// How much of the band it sends at once, in Hz.
    pub width: f64,
    /// Whether whoever is connected may tune it.
    pub can_tune: bool,
    pub place: Option<Location>,
    pub taken: u64,
    pub places: u64,
    /// How long one may listen; 0 is without a limit.
    pub minutes: u64,
    /// There is a limit, but the list does not say which.
    pub is_limited: bool,
    /// How far the signals on shortwave rise above the noise there, in dB, as the radio measures it.
    pub quality: Option<f64>,
    /// Whether the list has reached it from the internet. Those that it has not hardly ever answer.
    pub is_open: bool,
    /// What a converter in front of it takes off the frequencies of QO-100, in Hz.
    pub converter: Option<f64>,
}

/// What somebody wrote, without control characters, pictures and the marks of web pages.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('<') {
        plain.push_str(before);
        rest = match after.split_once('>') {
            Some((mark, after)) if mark.len() < 40 => {
                plain.push(' ');
                after
            }
            _ => after,
        };
    }
    plain.push_str(rest);
    let is_picture =
        |c: char| !c.is_alphanumeric() && c > '\u{2027}' || ('\u{1f000}'..'\u{20000}').contains(&c);
    let plain: String = plain
        .chars()
        .map(|c| {
            if c.is_control() || is_picture(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words = plain
        .split_whitespace()
        .filter(|w| !(w.starts_with("&#") && w.ends_with(';')));
    let plain = words.collect::<Vec<_>>().join(" ");
    let plain = plain.trim_matches(|c: char| "|,#*=~\"\\".contains(c) || c.is_whitespace());
    match NOTHING.contains(&plain.to_lowercase().as_str()) {
        true => String::new(),
        false => plain.chars().take(160).collect(),
    }
}

impl Shared {
    fn read(server: &Value) -> Option<Self> {
        // Whoever wrote it may have written anything.
        let text = |key: &str| plain(server[key].as_str().unwrap_or_default());
        let hz = |key: &str| server[key].as_f64().filter(|n| *n >= 0.0);
        let host = text("streamingHost");
        let port = server["streamingPort"]
            .as_u64()
            .filter(|p| (1..65_536).contains(p))?;
        let allowed = |c: char| c.is_ascii_alphanumeric() || ".-:".contains(c);
        if host.is_empty() || !host.chars().all(allowed) || server["online"] == false {
            return None;
        }
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host
        };
        let kind = match server["deviceType"].as_str() {
            Some("AirspyHF+") => "Airspy HF+".to_string(),
            Some("AirspyOne") => "Airspy".to_string(),
            _ => text("deviceType"),
        };
        let part = |key: &str| server["antennaLocation"][key].as_f64();
        let place = match (part("lat"), part("long")) {
            (Some(latitude), Some(longitude))
                if latitude.abs() <= 90.0
                    && longitude.abs() <= 180.0
                    && (latitude, longitude) != (0.0, 0.0) =>
            {
                Some(Location {
                    latitude,
                    longitude,
                    height: 0.0,
                })
            }
            _ => None,
        };
        let name = [text("generalDescription"), text("ownerName"), kind.clone()];
        let antenna = text("antennaType");
        let converter = aims::converter(&format!("{} {antenna}", name[0]));
        Some(Self {
            address: format!("{}{host}:{port}", spyserver::SCHEME),
            name: name.into_iter().find(|n| !n.is_empty())?,
            town: String::new(),
            antenna,
            kind,
            range: (hz("minimumFrequency")?, hz("maximumFrequency")?),
            center: hz("currentCenterFrequency")?,
            width: hz("maximumStreamedBandwidth").unwrap_or(0.0),
            can_tune: server["fullControlAllowed"] == true,
            place,
            taken: server["currentClientCount"].as_u64().unwrap_or(0),
            places: server["maxClients"].as_u64().unwrap_or(0),
            minutes: server["maxSessionDuration"].as_u64().unwrap_or(0),
            is_limited: false,
            quality: None,
            is_open: server["registered"] != false,
            converter,
        })
    }

    pub fn free(&self) -> u64 {
        self.places.saturating_sub(self.taken)
    }

    /// In km from the station.
    fn distance(&self, home: Option<Location>) -> Option<f64> {
        distance(&self.place?.grid(), home?)
    }

    /// Everything that helps to choose, each with its name.
    pub fn facts(&self, home: Option<Location>, now: f64) -> Vec<(&'static str, String)> {
        let mut facts = Vec::new();
        let mut place = Vec::new();
        if !self.town.is_empty() {
            place.push(raw(&self.town).to_string());
        }
        match (self.distance(home), self.place) {
            (Some(km), _) => place.push(format!("{} away", crate::units::exactly(km))),
            (None, Some(at)) => place.push(at.grid()[..4].to_string()),
            _ => {}
        }
        if !place.is_empty() {
            facts.push(("Place", place.join(", ")));
        }
        if !self.antenna.is_empty() {
            facts.push(("Antenna", raw(&self.antenna).to_string()));
        }
        facts.push(("Receiver", self.kind.clone()));
        let mhz = |hz: f64| (hz / 1e4).round() / 100.0;
        let range = format!("{} to {} MHz", mhz(self.range.0), mhz(self.range.1));
        facts.push(("Range", range));
        if self.width > 0.0 {
            let width = match self.width {
                hz if hz >= 1e6 => format!("{} MHz", (hz / 1e5).round() / 10.0),
                hz => format!("{:.0} kHz", hz / 1e3),
            };
            facts.push(("At once", width));
        }
        if let Some(db) = self.quality {
            let words = match db {
                db if db >= 30.0 => "Very good",
                db if db >= 20.0 => "Good",
                db if db >= 12.0 => "Fair",
                _ => "Weak",
            };
            facts.push(("Reception", format!("{words}, {db:.0} dB")));
        }
        if let Some(at) = self.place {
            let light = match aims::is_day(at, now) {
                true => "Daylight",
                false => "Dark",
            };
            facts.push(("There now", light.into()));
        }
        let free = match self.free() {
            0 => "all places taken".into(),
            free => format!("{free} of {} are free", self.places),
        };
        facts.push(("Places", free));
        let limit = match (self.minutes, self.is_limited) {
            (0, false) => "No limit".into(),
            (0, true) => "Limited by the owner".into(),
            (minutes, _) => format!("up to {minutes} min"),
        };
        facts.push(("Listening time", limit));
        facts
    }

    /// Whether it fits all words. A number is a frequency in MHz.
    fn fits(&self, wanted: &str) -> bool {
        let grid = self.place.map(|p| p.grid()).unwrap_or_default();
        let all = format!(
            "{} {} {} {} {grid} {}",
            self.name, self.town, self.antenna, self.kind, self.address
        );
        let all = all.to_lowercase();
        wanted.to_lowercase().split_whitespace().all(|word| {
            let number = word.replace(',', ".").parse::<f64>().ok();
            number.is_some_and(|n| (self.range.0..=self.range.1).contains(&(n * 1e6)))
                || word == "mhz"
                || (number.is_none() && all.contains(word))
        })
    }
}

fn read(text: &str) -> Option<Vec<Shared>> {
    let list: Value = serde_json::from_str(text).ok()?;
    let mut all: Vec<Shared> = Vec::new();
    for radio in list["servers"].as_array()?.iter().filter_map(Shared::read) {
        if all.iter().all(|r| r.address != radio.address) {
            all.push(radio);
        }
    }
    Some(all)
}

fn ask(source: &str, read: fn(&str) -> Option<Vec<Shared>>) -> Result<Vec<Shared>, String> {
    let problem = |e: ureq::Error| match e {
        ureq::Error::StatusCode(code) => format!("The list of radios answers with error {code}"),
        _ => "The list of radios does not answer. It needs the internet".to_string(),
    };
    let mut answer = agent().get(source).call().map_err(problem)?;
    let text = answer.body_mut().read_to_string().map_err(problem)?;
    read(&text).ok_or("The list of radios has changed and cannot be read".into())
}

/// Both lists. One is enough, the other may be out of order.
fn ask_all() -> Result<Vec<Shared>, String> {
    let kiwis = std::thread::spawn(|| ask(kiwis::SOURCE, kiwis::read));
    let servers = ask(SOURCE, read);
    let kiwis = kiwis
        .join()
        .unwrap_or_else(|_| Err("The list of radios broke off".into()));
    match (servers, kiwis) {
        (Ok(servers), Ok(kiwis)) => Ok([servers, kiwis].concat()),
        (Ok(all), Err(_)) | (Err(_), Ok(all)) => Ok(all),
        (Err(problem), Err(_)) => Err(problem),
    }
}

/// How most stations on this frequency are heard.
fn usual_mode(hz: f64) -> Mode {
    match hz / 1e6 {
        mhz if mhz < 1.8 => Mode::Am,
        mhz if (87.5..108.0).contains(&mhz) => Mode::Wfm,
        mhz if (108.0..137.0).contains(&mhz) => Mode::Am,
        mhz if mhz >= 26.9 => Mode::Nfm,
        mhz if mhz >= 10.0 => Mode::Usb,
        _ => Mode::Lsb,
    }
}

#[derive(Default)]
pub struct Directory {
    /// Whether the list is open on a phone, which has no sheets.
    pub open: bool,
    coming: Option<Receiver<Result<Vec<Shared>, String>>>,
    loaded: Option<Instant>,
    pub all: Vec<Shared>,
    pub problem: Option<String>,
    /// What somebody wants to hear.
    pub aim: Aim,
    /// The near ones first, instead of the best ones.
    pub by_distance: bool,
    /// The address that was chosen for this, until it is connected.
    then: Option<(String, Aim)>,
    /// The next good pass of a weather satellite over each radio, by address.
    pub flybys: HashMap<String, Flyby>,
    flying: Option<Receiver<HashMap<String, Flyby>>>,
    /// When they were worked out, and from how many radios and orbits.
    flown: Option<(Instant, usize, usize)>,
    /// Where the radios stand that were connected, by address.
    stands: HashMap<String, Location>,
}

impl Directory {
    pub fn is_loading(&self) -> bool {
        self.coming.is_some()
    }

    #[cfg(test)]
    pub fn fill(&mut self, text: &str) {
        (self.all, self.loaded) = (read(text).unwrap(), Some(Instant::now()));
    }

    #[cfg(test)]
    pub fn fill_kiwis(&mut self, text: &str) {
        self.all.extend(kiwis::read(text).unwrap());
    }
}

impl Station {
    /// Loads the list if there is none or an old one.
    pub fn load_shared(&mut self) {
        let is_fresh = self.directory.loaded.is_some_and(|t| t.elapsed() < FRESH);
        if self.directory.is_loading() || is_fresh {
            return;
        }
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(ask_all());
        });
        self.directory.coming = Some(result);
        self.directory.problem = None;
    }

    /// Opens the list, wherever the app is.
    pub fn show_shared(&mut self) {
        self.dialog = Some(Dialog::Radios);
        self.tablet.wanted = Some(Sheet::SharedRadios);
        self.directory.open = !self.tablet.on;
        self.load_shared();
    }

    /// Takes the list when it is there.
    pub fn follow_directory(&mut self) {
        self.follow_flybys();
        let Some(coming) = &self.directory.coming else {
            return;
        };
        let result = match coming.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The list of radios broke off".into()),
        };
        self.directory.coming = None;
        match result {
            Ok(all) => (self.directory.all, self.directory.loaded) = (all, Some(Instant::now())),
            Err(problem) => self.directory.problem = Some(problem),
        }
    }

    /// The radios that fit what is looked for and what somebody wants to hear, the best ones first.
    pub fn shared_radios(&self, wanted: &str, aim: Aim) -> Vec<&Shared> {
        let (home, now) = (self.location(), now());
        let mut all: Vec<_> = self
            .directory
            .all
            .iter()
            .filter(|r| r.fits(wanted) && aim.suits(r))
            .collect();
        all.sort_by_cached_key(|r| {
            let km = r.distance(home);
            let far = km.map_or(i64::MAX, |km| km as i64);
            let worth = match self.directory.by_distance {
                true => 0,
                false => aim.worth(r, km, self.directory.flybys.get(&r.address), now),
            };
            // One that is full or does not answer is no help, however good it is.
            (
                !r.is_open,
                r.free() == 0,
                -worth,
                far,
                r.name.to_lowercase(),
            )
        });
        all
    }

    /// What is said above the list.
    pub fn directory_words(&self) -> String {
        let all = self.directory.all.len();
        let found = self
            .shared_radios(self.text(FIND), self.directory.aim)
            .len();
        match &self.directory.problem {
            _ if self.directory.is_loading() && all == 0 => "Loading the list".into(),
            Some(problem) => problem.clone(),
            None if found > MOST => format!("{found} radios, the first {MOST} are shown"),
            None if found == 1 => "1 radio".into(),
            None => format!("{found} radios"),
        }
    }

    /// Connects a radio of the list. One that was never used begins where it is tuned to, because there is something to
    /// hear with its antenna.
    pub fn connect_shared(&mut self, address: &str) {
        let is_known = (0..ADDRESSES.len())
            .any(|d| crate::config::is_same(self.address(d), address))
            || self
                .config
                .used
                .iter()
                .any(|u| crate::config::is_same(&u.0, address));
        let radio = self.directory.all.iter().find(|r| r.address == address);
        let center = radio.map(|r| r.center).filter(|_| !is_known);
        self.connect_listed(address);
        if let (Some(center), Some(device)) = (center, self.shared_device(address))
            && self.radio(device).is_some()
        {
            self.tune_radio(device, center);
            self.set_mode(usual_mode(center));
        }
    }

    /// Connects a radio of the list to hear something with it. When it answers, the app goes to the right screen and
    /// the right frequency, see [`Station::follow_aim`].
    pub fn connect_shared_for(&mut self, address: &str, aim: Aim) {
        if aim == Aim::All {
            return self.connect_shared(address);
        }
        self.connect_listed(address);
        if self
            .shared_device(address)
            .is_some_and(|d| self.radio(d).is_some())
        {
            self.directory.then = Some((address.into(), aim));
        }
    }

    fn connect_listed(&mut self, address: &str) {
        self.directory.then = None;
        // Four radios are the most. Then the one that was tried before makes room, which its owner likes too.
        let real = |d: &usize| self.radio(*d).is_some();
        if self.shared_device(address).is_none_or(|d| !real(&d))
            && (0..ADDRESSES.len()).all(|d| real(&d))
        {
            let tried = (0..ADDRESSES.len()).find(|d| self.place_of_shared(*d).is_some());
            if let Some(device) = tried {
                self.disconnect(device);
            }
        }
        let radio = self.directory.all.iter().find(|r| r.address == address);
        if let Some(place) = radio.and_then(|r| r.place) {
            self.directory.stands.insert(address.into(), place);
        }
        self.connect_again(address);
    }

    fn shared_device(&self, address: &str) -> Option<usize> {
        (0..ADDRESSES.len()).find(|d| crate::config::is_same(self.address(*d), address))
    }

    /// What is known about a radio, with what matters most for what somebody wants to hear at the beginning.
    pub fn shared_facts(&self, radio: &Shared) -> Vec<(&'static str, String)> {
        let (now, aim) = (now(), self.directory.aim);
        let mut facts = Vec::new();
        if aim == Aim::Weather {
            let words = match self.directory.flybys.get(&radio.address) {
                Some(flyby) => flyby.words(now),
                None if self.directory.flying.is_some() => "Working it out".into(),
                None => "No good one within a day".into(),
            };
            facts.push(("Next pass", words));
        } else if let Some(start) = aim.start(radio, now) {
            facts.push(("Begins at", start.words()));
        }
        if !radio.is_open {
            facts.push(("Answers", "Probably not, its router lets nobody in".into()));
        }
        facts.extend(radio.facts(self.location(), now));
        facts
    }

    /// Where a public radio stands, if it was chosen from the list.
    pub fn place_of_shared(&self, device: usize) -> Option<Location> {
        self.directory.stands.get(self.address(device)).copied()
    }

    /// The owner of a radio may let it receive only a part of what it could, and some radios are only for shortwave. That is
    /// known once it is connected.
    /// Receivers outside of it go into its middle, or to the 40 m band.
    pub fn stay_with_owner(&mut self, device: usize) {
        let Some(radio) = self.radio(device) else {
            return;
        };
        let Some((low, high)) = radio.range() else {
            return;
        };
        let is_shared = radio.is_shared();
        let is_shortwave = low < SHORTWAVE && high > SHORTWAVE && high < 70e6;
        if !is_shared && !is_shortwave {
            return;
        }
        let place = match is_shortwave {
            true => SHORTWAVE,
            false => ((low + high) / 2e3).round() * 1e3,
        };
        let mut moved = false;
        for rx in &mut self.receivers {
            if rx.device == device && !(low..=high).contains(&rx.received()) {
                rx.frequency = place;
                rx.mode = usual_mode(rx.frequency);
                rx.width = rx.mode.width();
                moved = true;
            }
        }
        if moved {
            let who = match is_shared {
                true => "The owner of this radio lets it receive",
                false => "This radio receives",
            };
            self.say(format!("{who} {:.3} to {:.3} MHz", low / 1e6, high / 1e6));
            self.sync();
        }
    }

    pub fn shared_json(&self, wanted: &str, aim: Aim, most: usize) -> Value {
        let (home, now) = (self.location(), now());
        let found = self.shared_radios(wanted, aim);
        let radios: Vec<Value> = found
            .iter()
            .take(most)
            .map(|r| {
                json!({
                    "address": r.address,
                    "name": r.name,
                    "town": r.town,
                    "answers": r.is_open,
                    "receiver": r.kind,
                    "width_hz": r.width,
                    "above_noise_db": r.quality,
                    "begins_at": aim.start(r, now).map(|s| s.words()),
                    "next_pass": self.directory.flybys.get(&r.address).map(|f| f.words(now)),
                    "antenna": r.antenna,
                    "range_hz": [r.range.0, r.range.1],
                    "tuned_to_hz": r.center,
                    "can_be_tuned": r.can_tune,
                    "grid": r.place.map(|p| p.grid()),
                    "distance_km": r.distance(home).map(f64::round),
                    "free_places": r.free(),
                    "places": r.places,
                    "minutes_allowed": (r.minutes > 0).then_some(r.minutes),
                })
            })
            .collect();
        json!({
            "loading": self.directory.is_loading(),
            "problem": self.directory.problem,
            "for": aim.label(),
            "about": aim.about(),
            "found": found.len(),
            "radios": radios,
        })
    }
}

#[cfg(test)]
pub const LIST: &str = r#"{"servers": [
    {"streamingHost": "192.0.2.1", "streamingPort": 5555, "online": true, "ownerName": "anonymous",
     "ownerEmail": "somebody@example.com", "generalDescription": "no description", "antennaType": "",
     "deviceType": "AirspyHF+", "minimumFrequency": 500, "maximumFrequency": 260000000,
     "currentCenterFrequency": 7100000, "maximumStreamedBandwidth": 660000, "fullControlAllowed": true, "currentClientCount": 1, "maxClients": 1,
     "maxSessionDuration": 0, "antennaLocation": {"lat": 48.8, "long": 2.3}},
    {"streamingHost": "192.0.2.2", "streamingPort": 5556, "online": true, "ownerName": "Q1ABC",
     "generalDescription": "Discone\non the roof", "antennaType": "Discone", "deviceType": "RTL-SDR",
     "minimumFrequency": 24000000, "maximumFrequency": 1800000000, "currentCenterFrequency": 145500000, "maximumStreamedBandwidth": 2000000,
     "fullControlAllowed": true, "currentClientCount": 0, "maxClients": 3, "maxSessionDuration": 30,
     "antennaLocation": {"lat": 41.0, "long": 29.0}},
    {"streamingHost": "192.0.2.3", "streamingPort": 5555, "online": true, "ownerName": "Q2ABC",
     "generalDescription": "", "antennaType": "", "deviceType": "AirspyOne", "minimumFrequency": 99900000,
     "maximumFrequency": 107900000, "currentCenterFrequency": 103900000, "maximumStreamedBandwidth": 8000000, "fullControlAllowed": false,
     "currentClientCount": 0, "maxClients": 50, "maxSessionDuration": 0, "antennaLocation": {"lat": 0, "long": 0}},
    {"streamingHost": "192.0.2.4", "streamingPort": 5555, "online": false},
    {"streamingHost": "a b/../", "streamingPort": 5555, "online": true}]}"#;

#[cfg(test)]
pub const KIWIS: &str = r#"// Made up for tests
var kiwisdr_com =
[
    {"status": "active", "offline": "no", "freq_offset": "0.000", "bands": "0-30000000", "ant_connected": "1", "name": "0-30 MHz SDR | <b>Q3ABC</b> 📻", "sdr_hw": "KiwiSDR 2 ⏳ Limits", "users": "1", "users_max": "8", "ext_api": "4", "gps": "(52.52, 13.40)", "loc": "Berlin, Germany", "antenna": "Wire of 40 m", "snr": "40,38", "url": "http://192.0.2.10:8073"},
    {"status": "active", "offline": "no", "freq_offset": "0.000", "bands": "0-30000000", "ant_connected": "1", "name": "", "sdr_hw": "KiwiSDR 1", "users": "3", "users_max": "4", "ext_api": "2", "gps": "(0, 0)", "loc": "Somewhere", "antenna": "", "snr": "-1,-1", "url": "http://q3abc.example.com"},
    {"status": "active", "offline": "no", "freq_offset": "0.000", "bands": "0-30000000", "ant_connected": "1", "name": "No programs", "users": "0", "users_max": "4", "ext_api": "0", "url": "http://192.0.2.11:8073"},
    {"status": "active", "offline": "no", "freq_offset": "45066.565", "bands": "0-30000000", "ant_connected": "1", "name": "Converter", "users": "0", "users_max": "4", "ext_api": "4", "url": "http://192.0.2.12:8073"},
]
;"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let all = read(LIST).unwrap();
        let names: Vec<&str> = all.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Airspy HF+", "Discone on the roof", "Q2ABC"]);
        assert_eq!(all[1].address, "sdr://192.0.2.2:5556");
        let facts = |i: usize, home| {
            let facts: Vec<String> = all[i]
                .facts(home, 1_798_459_200.0)
                .into_iter()
                .map(|(name, value)| format!("{name}: {}", value.replace('\u{2060}', "")))
                .collect();
            facts.join("; ")
        };
        assert_eq!(
            facts(0, None),
            "Place: JN18; Receiver: Airspy HF+; Range: 0 to 260 MHz; At once: 660 kHz; There now: Daylight; \
             Places: all places taken; Listening time: No limit"
        );
        let home = Location::from_grid("KN41");
        let about = facts(1, home);
        assert!(about.contains(" km away; Antenna: Discone; "), "{about}");
        assert!(
            about.ends_with("Places: 3 of 3 are free; Listening time: up to 30 min"),
            "{about}"
        );
        assert_eq!(
            facts(2, home),
            "Receiver: Airspy; Range: 99.9 to 107.9 MHz; At once: 8 MHz; Places: 50 of 50 are free; \
             Listening time: No limit"
        );
        assert!(read("<html>").is_none());
        assert_eq!(read(r#"{"servers": []}"#), Some(Vec::new()));
    }

    #[test]
    fn leaves_out_pictures_and_marks() {
        assert_eq!(
            plain(
                "\u{1f1f3}\u{1f1f1} \u{25ba} PB8W | <b>Aktif</b> D\u{f6}ngü 60\u{b4} &#128077; |"
            ),
            "PB8W | Aktif Döngü 60´"
        );
        assert_eq!(plain("a < b"), "a b");
        assert_eq!(plain("###Q1ABC \"new\"###"), "Q1ABC \"new");
        assert_eq!(plain("No description"), "");
    }

    #[test]
    fn finds_words_and_frequencies() {
        let all = read(LIST).unwrap();
        let found = |text: &str| -> Vec<usize> { (0..3).filter(|i| all[*i].fits(text)).collect() };
        assert_eq!(found(""), [0, 1, 2]);
        assert_eq!(found("7.1"), [0]);
        assert_eq!(found("145,5 MHz"), [0, 1]);
        assert_eq!(found("hf+"), [0]);
        assert_eq!(found("ROOF 435"), [1]);
        assert_eq!(found("kn"), [1]);
        assert_eq!(found("roof 5"), [0; 0]);
    }

    #[test]
    fn chooses_the_usual_mode() {
        let modes = [0.8e6, 7.1e6, 14.2e6, 27.2e6, 100e6, 120e6, 145.5e6].map(usual_mode);
        use Mode::*;
        assert!(modes == [Am, Lsb, Usb, Nfm, Wfm, Am, Nfm]);
    }
}
