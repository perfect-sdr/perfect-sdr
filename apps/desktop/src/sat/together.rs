// SPDX-License-Identifier: MPL-2.0

//! Other stations, and when they see a satellite at the same time.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use perfect_sdr_cluster::Spot;
use perfect_sdr_orbit::{Location, Orbit, Window, mutual};
use serde_json::{Value, json};

use super::maps::scene::place_words;
use super::{Part, View};
use crate::dialogs::Item;
use crate::files::{self, Folder};
use crate::orbit::SATELLITES;
use crate::records::Contact;
use crate::station::{Screen, Station, now};
use crate::words::t;

/// The stations, as JSON.
pub const LIST: &str = "Other stations";
pub const SHOWN: &str = "Other stations on the map";
/// Where another one is typed.
pub const NAME: &str = "Name of the station";
pub const PLACE: &str = "Place of the station";
pub const FIELDS: [&str; 2] = [NAME, PLACE];
pub const WHICH: &str = "Satellites with others";
pub const FOLLOWED: &str = "The followed one";
pub const EVERY: &str = "All in the list";
pub const DAYS: &str = "Days ahead with others";
pub const LOWEST: &str = "Lowest elevation with others";

/// More would not fit beside each other, and nobody meets with so many.
const MOST: usize = 50;
const DAY: f64 = 86_400.0;
/// Seconds after which the table is made again.
const FRESH: f64 = 600.0;

pub const PART: Part = Part {
    help: &[
        (
            LIST,
            "Stations of friends, with their grid locator or their latitude and longitude. The ticked ones are on the map, and the table shows when a satellite is in view of all of them and of you at the same time. They stay in your settings.",
        ),
        (NAME, "A callsign or any other name."),
        (
            PLACE,
            "A grid locator such as JO40, or latitude and longitude such as 50.45, 9.10. Left empty, the place of a callsign is taken from the logbook, from a spot or from its country.",
        ),
        (
            SHOWN,
            "Draws the ticked stations as small squares on the maps of the Satellites screen.",
        ),
        (
            WHICH,
            "Looks for the followed satellite only, or for all satellites in the list.",
        ),
        (
            DAYS,
            "How far ahead times with the others are looked for. Orbits change, so times more than a week ahead can be minutes off.",
        ),
        (
            LOWEST,
            "The satellite has to be at least this high for every one of the stations.",
        ),
    ],
    options: &[(WHICH, FOLLOWED), (DAYS, "3 days"), (LOWEST, "0°")],
    switches: &[(SHOWN, true)],
    texts: &[(LIST, "[]"), (NAME, ""), (PLACE, "")],
    typed: &[NAME, PLACE],
    entries: |name| match name {
        WHICH => Some(vec![FOLLOWED, EVERY]),
        DAYS => Some(vec![
            "1 day", "2 days", "3 days", "7 days", "14 days", "30 days", "99 days",
        ]),
        LOWEST => Some(vec!["0°", "3°", "5°", "10°", "15°", "20°", "30°"]),
        _ => None,
    },
    settings: || {
        vec![
            ("With other stations", Item::Heading),
            (
                LIST,
                Item::State(Station::stations_words, |_| {
                    Some(("Open", |s| s.show_sat(View::Together)))
                }),
            ),
            (SHOWN, Item::Check),
            (WHICH, Item::Options),
            (DAYS, Item::Options),
            (LOWEST, Item::Options),
        ]
    },
    functions: &[
        (
            "Copy the times with others",
            "Satellites",
            LIST,
            Station::copy_together,
        ),
        (
            "Save the times with others",
            "Satellites",
            LIST,
            Station::save_together,
        ),
        (
            "Add the chosen contact as a station",
            "Satellites",
            LIST,
            Station::add_station_of_contact,
        ),
    ],
    follow: Station::follow_mutual,
};

/// Another station.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Other {
    pub name: String,
    /// As it was typed: a locator, or latitude and longitude.
    pub place: String,
    pub on: bool,
}

/// Reads a locator, or latitude and longitude.
pub fn place(text: &str) -> Option<Location> {
    let text = text.trim();
    Location::from_grid(text).or_else(|| Location::read(text))
}

impl Other {
    fn read(value: &Value) -> Option<Self> {
        let text = |name: &str| value[name].as_str().map(str::to_string);
        Some(Self {
            name: text("name")?,
            place: text("place")?,
            on: value["on"].as_bool().unwrap_or(false),
        })
    }

    fn write(&self) -> Value {
        json!({"name": self.name, "place": self.place, "on": self.on})
    }

    pub fn location(&self) -> Option<Location> {
        place(&self.place)
    }
}

fn read_stations(text: &str) -> Vec<Other> {
    let all: Value = serde_json::from_str(text).unwrap_or_default();
    let all = all.as_array().into_iter().flatten();
    all.filter_map(Other::read).collect()
}

/// A time in which everybody sees a satellite.
#[derive(Clone, Debug)]
pub struct Common {
    pub satellite: usize,
    pub from: f64,
    pub to: f64,
    /// The moment in which the station with the lowest view of it has the highest.
    pub best: f64,
    /// Azimuth and elevation at that moment, the own station first.
    pub views: Vec<(f64, f64)>,
}

/// What a table was made from.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    /// The satellites and the ages of their orbits.
    orbits: Vec<(usize, u64)>,
    /// The own place is the first.
    places: Vec<Location>,
    days: &'static str,
    lowest: &'static str,
}

/// A table that is being made.
struct Work {
    key: Key,
    from: f64,
    done: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    result: Receiver<Vec<Common>>,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Together {
    /// The station that is being changed.
    pub changing: Option<usize>,
    work: Option<Work>,
    made: Option<(Key, f64)>,
    pub found: Vec<Common>,
    /// Another program asked for the table at this time.
    asked: f64,
}

/// The best moment of a window and how everybody sees the satellite then.
fn best(orbit: &Orbit, places: &[Location], window: Window) -> (f64, Vec<(f64, f64)>) {
    let views = |time: f64| -> Vec<(f64, f64)> {
        let at = orbit.at(time);
        let views = places
            .iter()
            .filter_map(|p| Some(at.as_ref()?.seen_from(p)));
        views.map(|v| (v.azimuth, v.elevation)).collect()
    };
    let lowest = |time: f64| {
        let views = views(time).into_iter().map(|v| v.1);
        views.fold(f64::INFINITY, f64::min)
    };
    let highest = |from: f64, to: f64, steps: usize| {
        let times = (0..=steps).map(|i| from + (to - from) * i as f64 / steps as f64);
        let times = times.map(|t| (t, lowest(t)));
        times
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(from, |t| t.0)
    };
    let step = (window.to - window.from) / 20.0;
    let near = highest(window.from, window.to, 20);
    let best = highest(
        (near - step).max(window.from),
        (near + step).min(window.to),
        10,
    );
    (best, views(best))
}

fn look(
    orbits: &[(usize, Orbit)],
    places: &[Location],
    (from, to): (f64, f64),
    lowest: f64,
    done: &AtomicUsize,
    stop: &AtomicBool,
) -> Vec<Common> {
    let mut found = Vec::new();
    for (satellite, orbit) in orbits {
        if stop.load(Ordering::Relaxed) {
            return Vec::new();
        }
        for window in mutual(orbit, places, from, to, lowest) {
            let (best, views) = best(orbit, places, window);
            found.push(Common {
                satellite: *satellite,
                from: window.from,
                to: window.to,
                best,
                views,
            });
        }
        done.fetch_add(1, Ordering::Relaxed);
    }
    found.sort_by(|a, b| a.from.total_cmp(&b.from));
    found
}

/// The number in front of a choice such as "3 days".
fn number(choice: &str) -> f64 {
    let digits = choice.trim_end_matches(|c: char| !c.is_ascii_digit());
    digits.parse().unwrap_or(0.0)
}

impl Station {
    pub fn other_stations(&self) -> Vec<Other> {
        read_stations(self.text(LIST))
    }

    pub fn stations_ticked(&self) -> Vec<Other> {
        let all = self.other_stations().into_iter();
        all.filter(|s| s.on && s.location().is_some()).collect()
    }

    fn keep_stations(&mut self, all: &[Other]) {
        let all: Value = all.iter().map(Other::write).collect();
        self.texts.insert(LIST, all.to_string());
        self.unsaved = true;
    }

    fn stations_words(&self) -> String {
        match (self.other_stations().len(), self.stations_ticked().len()) {
            (0, _) => "None yet".into(),
            (all, on) => format!("{all}, {on} of them ticked"),
        }
    }

    /// Adds a station, or changes the one at this place of the list. Without a place it is looked up by the callsign.
    /// The answer is what a person should know about it.
    pub fn put_station(
        &mut self,
        at: Option<usize>,
        name: &str,
        typed: &str,
    ) -> Result<String, String> {
        let (name, typed) = (name.trim(), typed.trim());
        if name.is_empty() && typed.is_empty() {
            return Err("Type a callsign or a place first".into());
        }
        let mut all = self.other_stations();
        let is_same = |s: &Other| s.name.eq_ignore_ascii_case(name) && !name.is_empty();
        let at = at.or_else(|| all.iter().position(is_same));
        let (place, note) = match typed {
            "" => self
                .place_of_call(name)
                .ok_or_else(|| format!("Nobody knows where {name} is. Type a locator too"))?,
            _ if place(typed).is_some() => (typed.to_string(), String::new()),
            _ => {
                return Err(format!(
                    "\"{typed}\" is no place such as JO40 or 50.45, 9.10"
                ));
            }
        };
        let station = Other {
            name: if name.is_empty() { &place } else { name }.into(),
            place,
            on: at.and_then(|i| all.get(i)).is_none_or(|s| s.on),
        };
        let words = match note.is_empty() {
            true => format!("{} is on the list of stations", station.name),
            false => format!("{} is on the list of stations, {note}", station.name),
        };
        match at.filter(|i| *i < all.len()) {
            Some(i) => all[i] = station,
            None if all.len() >= MOST => return Err(format!("{MOST} stations are the most")),
            None => all.push(station),
        }
        self.keep_stations(&all);
        Ok(words)
    }

    /// Where a callsign is, and how that is known if it is not exact.
    fn place_of_call(&self, call: &str) -> Option<(String, String)> {
        let call = perfect_sdr_logbook::capitals(call);
        if call.is_empty() {
            return None;
        }
        let known = |grid: &&str| Location::from_grid(grid).is_some();
        // The newest contacts are the first.
        let logged = self.contacts.iter().filter(|c| c.call == call);
        let logged = logged.map(|c| c.grid.as_str()).find(known);
        let spots = self.cluster.spots.iter().filter(|s| s.call == call);
        let spotted = spots.map(|s| s.place.as_str()).find(known);
        if let Some(grid) = logged.or(spotted) {
            return Some((grid.to_uppercase(), String::new()));
        }
        let countries = self.countries();
        let country = countries.find(&call)?;
        let place = format!("{:.2}, {:.2}", country.latitude, country.longitude);
        Some((place, "in the middle of its country".into()))
    }

    /// Callsigns of the logbook and of the spots that begin with what is typed as a name.
    pub fn stations_like_typed(&self) -> Vec<String> {
        let typed = perfect_sdr_logbook::capitals(self.text(NAME).trim());
        if typed.len() < 2 || self.sat.together.changing.is_some() {
            return Vec::new();
        }
        let logged = self.contacts.iter().map(|c| &c.call);
        let all = logged.chain(self.cluster.spots.iter().map(|s| &s.call));
        let mut found: Vec<String> = Vec::new();
        for call in all.filter(|c| c.starts_with(&typed)) {
            if found.len() == 6 {
                break;
            }
            if !found.contains(call) {
                found.push(call.clone());
            }
        }
        found
    }

    pub fn tick_station(&mut self, index: usize) {
        let mut all = self.other_stations();
        if let Some(station) = all.get_mut(index) {
            station.on = !station.on;
            self.keep_stations(&all);
        }
    }

    pub fn remove_station(&mut self, index: usize) {
        let mut all = self.other_stations();
        if index < all.len() {
            all.remove(index);
            self.keep_stations(&all);
        }
        self.leave_station_form();
    }

    /// Puts a station into the fields.
    pub fn change_station(&mut self, index: usize) {
        if let Some(station) = self.other_stations().get(index) {
            self.texts.insert(NAME, station.name.clone());
            self.texts.insert(PLACE, station.place.clone());
            self.sat.together.changing = Some(index);
        }
    }

    pub fn leave_station_form(&mut self) {
        self.sat.together.changing = None;
        for field in FIELDS {
            self.texts.insert(field, String::new());
        }
        if self.editing.is_some_and(|e| FIELDS.contains(&e)) {
            self.editing = None;
        }
    }

    pub fn add_typed_station(&mut self) {
        let (name, place) = (self.text(NAME).to_string(), self.text(PLACE).to_string());
        let done = self.put_station(self.sat.together.changing, &name, &place);
        if self.tell(done) {
            self.leave_station_form();
        }
    }

    pub fn add_station_of(&mut self, contact: &Contact) {
        let done = self.put_station(None, &contact.call, &contact.grid);
        self.tell(done);
    }

    pub fn add_station_of_contact(&mut self) {
        match self.contacts.get(self.contact).cloned() {
            Some(contact) => self.add_station_of(&contact),
            None => self.say("Choose a contact in the logbook first"),
        }
    }

    pub fn add_station_of_spot(&mut self, spot: &Spot) {
        // Of a park only the name is known, of others the locator.
        let grid = Location::from_grid(&spot.place).map_or("", |_| spot.place.as_str());
        let done = self.put_station(None, &spot.call, grid);
        self.tell(done);
    }

    // The table

    fn together_key(&self) -> Option<Key> {
        let home = self.sky.home()?;
        let others = self.stations_ticked();
        if others.is_empty() {
            return None;
        }
        let satellites = match self.option(WHICH) {
            EVERY => self.satellites_wanted(),
            _ => vec![self.tracked],
        };
        let orbits = satellites
            .into_iter()
            .filter_map(|i| Some((i, self.sky.orbit(i)?.epoch.to_bits())));
        Some(Key {
            orbits: orbits.collect(),
            places: std::iter::once(home)
                .chain(others.iter().filter_map(Other::location))
                .collect(),
            days: self.option(DAYS),
            lowest: self.option(LOWEST),
        })
    }

    /// Takes the table that is ready, and begins another one if it is wanted and the old one is out of date.
    fn follow_mutual(&mut self, now: f64) {
        if let Some(work) = &self.sat.together.work {
            match work.result.try_recv() {
                Ok(found) => {
                    self.sat.together.made = Some((work.key.clone(), work.from));
                    self.sat.together.found = found;
                    self.sat.together.work = None;
                }
                Err(TryRecvError::Disconnected) => self.sat.together.work = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let seen = self.screen == Screen::Satellites && self.sat.view == View::Together;
        if (seen || now - self.sat.together.asked < 60.0) && self.ticks.is_multiple_of(4) {
            self.look_together();
        }
    }

    /// Whether the times are right for what is chosen now.
    fn is_together_new(&self, key: &Key, from: f64) -> bool {
        let made = self.sat.together.made.as_ref();
        made.is_some_and(|m| m.0 == *key && (0.0..FRESH).contains(&(from - m.1)))
    }

    fn look_together(&mut self) {
        let time = self.sky_time();
        let Some(key) = self.together_key() else {
            self.sat.together.work = None;
            self.sat.together.made = None;
            self.sat.together.found.clear();
            return;
        };
        if self.is_together_new(&key, time) {
            self.sat.together.work = None;
            return;
        }
        // With a fast clock a table may be old when it is ready. The next one follows.
        let working = self.sat.together.work.as_ref();
        if working.is_some_and(|w| w.key == key && (time - w.from).abs() < DAY) {
            return;
        }
        let orbits = key.orbits.iter();
        let orbits: Vec<_> = orbits
            .filter_map(|(i, _)| Some((*i, self.sky.orbit(*i)?.clone())))
            .collect();
        let places = key.places.clone();
        let lowest = number(key.lowest);
        let window = (time, time + number(key.days) * DAY);
        let (sender, result) = channel();
        let work = Work {
            key,
            from: time,
            done: Arc::default(),
            stop: Arc::default(),
            result,
        };
        let (done, stop) = (work.done.clone(), work.stop.clone());
        std::thread::spawn(move || {
            let found = look(&orbits, &places, window, lowest, &done, &stop);
            let _ = sender.send(found);
        });
        self.sat.together.work = Some(work);
    }

    /// Another program wants the table; it can take a moment.
    pub fn ask_together(&mut self) {
        self.sat.together.asked = now();
        self.look_together();
    }

    /// How many of the satellites are done, while the table is being made.
    pub fn together_progress(&self) -> Option<(usize, usize)> {
        let work = self.sat.together.work.as_ref()?;
        Some((work.done.load(Ordering::Relaxed), work.key.orbits.len()))
    }

    /// Those that are not over yet. While others are looked for, the old ones are not shown.
    pub fn together_now(&self) -> &[Common] {
        let key = self.together_key();
        let made = self.sat.together.made.as_ref();
        if made.map(|m| &m.0) != key.as_ref() {
            return &[];
        }
        let time = self.sky_time();
        let found = &self.sat.together.found;
        // Sorted by their beginning, a few in front can be over.
        &found[found.iter().take_while(|c| c.to < time).count()..]
    }

    /// Why there is nothing in the table.
    pub fn together_note(&self) -> String {
        if self.sky.home().is_none() {
            return "Enter the grid locator of your station first".into();
        }
        if self.other_stations().is_empty() {
            return "Add a station to see when a satellite is in view of both of you".into();
        }
        if self.stations_ticked().is_empty() {
            return "Tick at least one station".into();
        }
        if self
            .together_key()
            .is_some_and(|k| k.orbits.is_empty() && !self.sky.is_loading())
        {
            return "No orbit data yet".into();
        }
        match self.together_progress() {
            Some((done, all)) if all > 1 => format!("Calculating, {done} of {all} satellites"),
            Some(_) => "Calculating".into(),
            None => format!(
                "No satellite is in view of all of you within {}",
                t(self.option(DAYS))
            ),
        }
    }

    /// The own callsign, or what stands for it.
    pub fn own_name(&self) -> String {
        match self.text("Callsign").trim() {
            "" => t("My station").to_string(),
            call => call.into(),
        }
    }

    /// The table as text that looks right in every program with letters of the same width.
    pub fn together_text(&self) -> Result<String, String> {
        let found = self.together_now();
        if found.is_empty() {
            return Err(self.together_note());
        }
        let names: Vec<String> = std::iter::once(self.own_name())
            .chain(self.stations_ticked().into_iter().map(|s| s.name))
            .collect();
        let place = |l: &Location| {
            let height = match l.height {
                0.0 => String::new(),
                h => format!(", {h:.0} m"),
            };
            format!(
                "{}, {}{height}",
                l.grid(),
                place_words(l.latitude, l.longitude)
            )
        };
        let places = self.together_key().map_or(Vec::new(), |k| k.places);
        let mut text = format!("{}\n\n", t("Satellites in view of all stations"));
        for (name, location) in names.iter().zip(&places) {
            text += &format!("{name}: {}\n", place(location));
        }
        let head = [
            t("Satellite").to_string(),
            t("Date").to_string(),
            t("From").to_string(),
            t("To").to_string(),
            t("Length").to_string(),
            t("Best").to_string(),
        ];
        let mut lines: Vec<Vec<String>> = vec![head.into_iter().chain(names).collect()];
        lines.extend(found.iter().map(|c| {
            let cells = [
                SATELLITES[c.satellite].name.to_string(),
                self.sat_date(c.from),
                self.sat_minute(c.from),
                self.sat_minute(c.to),
                length(c.to - c.from),
                self.sat_minute(c.best),
            ];
            let views = c.views.iter().map(|v| format!("{:.0}°", v.1));
            cells.into_iter().chain(views).collect()
        }));
        let count = |cell: &String| cell.chars().count();
        let wide: Vec<usize> = (0..lines[0].len())
            .map(|i| lines.iter().map(|l| count(&l[i])).max().unwrap_or(0))
            .collect();
        text += &format!(
            "\n{} {}, {} {}\n\n",
            t("Times in"),
            t(self.sat_zone()),
            t("at least"),
            self.option(LOWEST)
        );
        for line in lines {
            let cells = line.iter().zip(&wide);
            let cells: Vec<String> = cells.map(|(cell, wide)| format!("{cell:<wide$}")).collect();
            text += cells.join("  ").trim_end();
            text.push('\n');
        }
        Ok(text)
    }

    pub fn copy_together(&mut self) {
        match self.together_text() {
            Ok(text) => self.copy = Some(text),
            Err(e) => self.say(e),
        }
    }

    pub fn save_together(&mut self) {
        let done = self.together_text().and_then(|text| {
            let folder = files::folder(Folder::Documents)?;
            std::fs::create_dir_all(&folder)
                .map_err(|e| format!("Cannot write {}: {e}", folder.display()))?;
            let names = self.stations_ticked().into_iter().map(|s| s.name);
            let names: Vec<_> = names.take(4).collect();
            let name = files::clean(&format!(
                "{} {} {}",
                t("Satellites with"),
                names.join(" "),
                self.sat_date(self.sky_time())
            ));
            let path = files::free(&folder, &name, "txt");
            perfect_sdr_logbook::write_safely(&path, text.as_bytes())
                .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
            Ok(format!("Saved as {}", path.display()))
        });
        self.tell(done);
    }

    /// Shows the sky at the best moment of one of the times.
    pub fn show_common(&mut self, common: &Common) {
        self.track(common.satellite);
        self.show_sat(View::Map);
        self.set_sky_time(common.best);
        if self.sky_speed() != 0.0 {
            self.set_sky_speed(0.0);
        }
    }
}

/// Such as "12 min", or "3 h 05" for the moon.
pub fn length(seconds: f64) -> String {
    match (seconds / 60.0).round() as u64 {
        0 => "< 1 min".into(),
        m if m >= 2880 => format!("{} d", m / 1440),
        m if m >= 60 => format!("{} h {:02}", m / 60, m % 60),
        m => format!("{m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_places() {
        assert!(place("JO40").is_some() && place(" 50.45, 9.10 ").is_some());
        assert!(place("").is_none() && place("nowhere").is_none());
        let other = read_stations(r#"[{"name": "Q1ABC", "place": "JO62"}, 3]"#);
        assert!(other.len() == 1 && !other[0].on && other[0].location().is_some());
        assert!(read_stations("not JSON").is_empty());
    }

    #[test]
    fn writes_lengths() {
        let words = [20.0, 720.0, 11_100.0, 260_000.0].map(length);
        assert_eq!(words, ["< 1 min", "12 min", "3 h 05", "3 d"]);
        assert_eq!([number("14 days"), number("5°")], [14.0, 5.0]);
    }

    #[test]
    fn the_best_moment_is_good_for_everybody() {
        let orbit = Orbit::moon();
        let places = [place("JO40").unwrap(), place("FN20").unwrap()];
        let from = 1_798_115_696.0;
        let done = AtomicUsize::new(0);
        let span = (from, from + 3.0 * DAY);
        let all = look(
            &[(7, orbit)],
            &places,
            span,
            0.0,
            &done,
            &AtomicBool::new(false),
        );
        assert!(!all.is_empty() && done.into_inner() == 1);
        for common in all {
            assert!((common.from..=common.to).contains(&common.best));
            assert!(common.views.len() == 2 && common.views.iter().all(|v| v.1 > -0.5));
        }
    }
}
