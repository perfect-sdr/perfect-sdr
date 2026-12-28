// SPDX-License-Identifier: MPL-2.0

//! Which shortwave stations are on the air, from the schedules that Eike Bierwirth collects for everybody on eibispace.de.
//! What the files say is read in `perfect_sdr_propagation::schedule`.
//!
//! The file of a season is loaded once somebody looks at the list, and renewed every week from then on. It is the same
//! for everybody and says nothing about the user.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver as Answer, TryRecvError, channel};
use std::time::UNIX_EPOCH;

use perfect_sdr_propagation::distance;
use perfect_sdr_propagation::schedule::{self, Entry, Mark, Season, Way};

use crate::choice::At;
use crate::propagation::VIEW;
use crate::scope::Flag;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;
use crate::words::raw;
use crate::{config, orbit_data};

pub const ON_SCOPE: &str = "Shortwave stations on the waterfall";
pub const ON_NOW: &str = "Only stations on the air now";
pub const HERE: &str = "Only stations on my frequency";
pub const BAND: &str = "Broadcast band";
pub const LANGUAGE: &str = "Broadcast language";
pub const ORDER: &str = "Broadcast order";
pub const FIND: &str = "Find broadcasts";
/// The part with a window of its own, and the entry in the menus.
pub const TITLE: &str = "Shortwave stations";

const ALL: &str = "All";
const OTHER: &str = "Other frequencies";
pub const ORDERS: [&str; 3] = ["Frequency", "Time", "Station"];
/// The choices of [`LANGUAGE`]. The others can be typed into the search.
const LANGUAGES: [&str; 34] = [
    ALL,
    "Amharic",
    "Arabic",
    "Bengali",
    "Burmese",
    "Cantonese",
    "Dari",
    "Dutch",
    "English",
    "French",
    "German",
    "Greek",
    "Hausa",
    "Hindi",
    "Indonesian",
    "Italian",
    "Japanese",
    "Khmer",
    "Korean",
    "Mandarin",
    "Norwegian",
    "Pashto",
    "Persian",
    "Portuguese",
    "Romanian",
    "Russian",
    "Somali",
    "Spanish",
    "Swahili",
    "Thai",
    "Tibetan",
    "Turkish",
    "Urdu",
    "Vietnamese",
];

const WEEK: f64 = 7.0 * 86400.0;
/// Somebody who asks for a new file by hand gets one after this time.
const FRESH: f64 = 3600.0;
/// After a failure the server is left alone for this long.
const PAUSE: f64 = 900.0;
/// A station belongs to the frequency of the receiver up to this distance, half of what is between two of them.
const NEAR: f64 = 2.5e3;
/// Above this, nobody in the schedules sends.
const SHORTWAVE: f64 = 30e6;
/// So many names are given to the waterfall.
const FLAGS: usize = 200;

pub const HELP: &[(&str, &str)] = &[
    (
        TITLE,
        "Which stations send on shortwave, when, in which language and from where, from the schedules of EiBi. Press a line to listen there. Times are UTC.",
    ),
    (
        ON_SCOPE,
        "Writes the names of the stations that send now at their frequencies on the waterfall. Press one to listen there. The names come with the list of shortwave stations, which is loaded when it is opened for the first time.",
    ),
    (
        ON_NOW,
        "Leaves out who is silent at this minute. Stations do not always keep to their schedule.",
    ),
    (
        HERE,
        "Follows the receiver of the Listen screen and shows who sends where it listens.",
    ),
    (
        BAND,
        "The bands of the broadcasters. Other frequencies are ships, aircraft, weather, time signals and stations between the bands.",
    ),
    (
        LANGUAGE,
        "Only programs in this language. For a language that is not here type its name into the search.",
    ),
    (
        ORDER,
        "What the list is sorted by. Time is when a program begins, in UTC.",
    ),
];

/// The choices of an option of the list.
pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    Some(match name {
        BAND => {
            let bands = schedule::BANDS.iter().map(|band| band.0);
            [ALL].into_iter().chain(bands).chain([OTHER]).collect()
        }
        LANGUAGE => LANGUAGES.to_vec(),
        ORDER => ORDERS.to_vec(),
        _ => return None,
    })
}

/// What the list was made for.
#[derive(PartialEq)]
struct Asked {
    band: &'static str,
    language: &'static str,
    order: &'static str,
    find: String,
    near: Option<i64>,
    /// The minute, if only those on the air count.
    minute: Option<i64>,
}

/// The schedule of this season.
pub struct Broadcasts {
    pub entries: Vec<Entry>,
    /// Whether each of them is on the air in this minute.
    on: Vec<bool>,
    minute: i64,
    /// The season of the file, and when it was loaded.
    file: Option<(Season, f64)>,
    download: Option<Answer<Result<(), String>>>,
    /// When a download failed last, and why.
    failed: Option<(f64, String)>,
    /// Where the files are, asked one after the other.
    pub servers: Vec<String>,
    list: Option<(Asked, Rc<Vec<usize>>)>,
}

impl Broadcasts {
    /// Starts with what was kept from the last time.
    pub fn new() -> Self {
        // The certificate of the site is often out of date, and what comes is checked in any case.
        let servers = match cfg!(test) {
            // Tests that need one start their own.
            true => vec!["http://127.0.0.1:9/".into()],
            false => ["https", "http"]
                .map(|way| format!("{way}://{}", schedule::HOME))
                .to_vec(),
        };
        let mut new = Self {
            entries: Vec::new(),
            on: Vec::new(),
            minute: 0,
            file: None,
            download: None,
            failed: None,
            servers,
            list: None,
        };
        new.read(now());
        new
    }

    /// Reads the newest file there is. Until that of a new season is out, the old one is better than nothing.
    fn read(&mut self, now: f64) {
        let seasons = [Season::at(now), Season::at(now - 190.0 * 86400.0)];
        let found = folder().and_then(|folder| {
            seasons
                .into_iter()
                .find_map(|s| Some((s, kept(&folder, s)?)))
        });
        let Some((season, (text, time))) = found else {
            return;
        };
        self.entries = schedule::read_text(&text);
        self.file = Some((season, time));
        self.list = None;
        self.minute = 0;
        self.keep_time(now);
    }

    /// Finds out who is on the air, once a minute. Returns whether that has changed.
    fn keep_time(&mut self, now: f64) -> bool {
        let minute = (now / 60.0).floor() as i64;
        if self.minute == minute {
            return false;
        }
        self.minute = minute;
        self.on = self.entries.iter().map(|entry| entry.is_on(now)).collect();
        true
    }

    pub fn is_on(&self, i: usize) -> bool {
        self.on.get(i).copied().unwrap_or(false)
    }

    pub fn is_loading(&self) -> bool {
        self.download.is_some()
    }

    /// Whether the file is of another season or older than this.
    fn is_due(&self, now: f64, age: f64) -> bool {
        !self.file.is_some_and(|(season, time)| {
            season == Season::at(now) && (0.0..age).contains(&(now - time))
        })
    }

    fn load(&mut self, now: f64) {
        if self.download.is_some() {
            return;
        }
        let (sender, answer) = channel();
        let folder = folder().ok_or_else(|| "there is no home folder".to_string());
        let (servers, season) = (self.servers.clone(), Season::at(now));
        std::thread::spawn(move || {
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send(folder.and_then(|folder| load(&servers, &folder, season)));
        });
        self.download = Some(answer);
    }

    /// Takes what a download brought. Returns what went wrong.
    fn finish(&mut self, now: f64) -> Option<Result<(), String>> {
        let result = match self.download.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("the download broke off".into()),
        };
        self.download = None;
        self.failed = result.as_ref().err().map(|e| (now, e.clone()));
        if result.is_ok() {
            self.read(now);
        }
        Some(result)
    }
}

fn folder() -> Option<PathBuf> {
    Some(config::folder()?.join("propagation"))
}

fn kept(folder: &Path, season: Season) -> Option<(String, f64)> {
    let path = folder.join(season.file());
    let text = std::fs::read_to_string(&path).ok()?;
    let changed = path.metadata().ok()?.modified().ok()?;
    Some((text, changed.duration_since(UNIX_EPOCH).ok()?.as_secs_f64()))
}

/// Loads the file of a season from the first server that has it.
fn load(servers: &[String], folder: &Path, season: Season) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let agent = orbit_data::agent();
    let mut problem = String::new();
    for server in servers {
        let answer = agent
            .get(format!("{server}{}", season.file()))
            .call()
            .and_then(|mut answer| answer.body_mut().read_to_vec());
        // The file is Latin-1, in which every byte is a letter.
        let text = answer.map(|bytes| bytes.into_iter().map(char::from).collect::<String>());
        problem = match text {
            Ok(text) if !schedule::read_text(&text).is_empty() => {
                orbit_data::keep(folder, &season.file(), &text)?;
                return Ok(());
            }
            Ok(_) => "the answer makes no sense".into(),
            Err(e) => e.to_string(),
        };
    }
    Err(problem)
}

pub fn mode_of(entry: &Entry) -> Mode {
    match entry.way {
        Way::Am => Mode::Am,
        Way::Usb => Mode::Usb,
        Way::Lsb => Mode::Lsb,
        Way::Morse => Mode::Cw,
    }
}

impl Station {
    /// Whether the list can be seen, in its screen or in a window of its own.
    fn shows_broadcasts(&self) -> bool {
        let chosen = self.phone.on || self.option(VIEW) == "Broadcast";
        self.is_out(Module::Schedule) || self.screen == Screen::Propagation && chosen
    }

    /// Whether names of stations could be on a waterfall now.
    fn names_broadcasts(&self) -> bool {
        self.is_on(ON_SCOPE) && self.receivers.iter().any(|rx| self.on_air(rx) < SHORTWAVE)
    }

    /// Keeps the schedule up to date while somebody looks at it, and knows who is on the air.
    pub fn follow_broadcasts(&mut self) {
        if !self.ticks.is_multiple_of(20) {
            return;
        }
        let now = now();
        match self.broadcasts.finish(now) {
            Some(Ok(())) => self.say("The shortwave stations are up to date"),
            Some(Err(e)) => {
                log::warn!(target: "broadcast", "{e}");
                self.say(format!("Shortwave stations: {e}"));
            }
            None => {}
        }
        self.broadcasts.keep_time(now);
        // Who has never opened the list does not need the file.
        let wanted = self.shows_broadcasts()
            || !self.broadcasts.entries.is_empty() && self.names_broadcasts();
        let rests = self
            .broadcasts
            .failed
            .as_ref()
            .is_some_and(|(time, _)| (0.0..PAUSE).contains(&(now - time)));
        let may = self.option("Propagation data") == "By itself" && !rests;
        if wanted && may && self.broadcasts.is_due(now, WEEK) {
            self.broadcasts.load(now);
        }
    }

    /// Loads the schedule again if somebody has a use for it.
    pub fn update_broadcasts(&mut self) {
        let used = self.shows_broadcasts() || !self.broadcasts.entries.is_empty();
        if used && self.broadcasts.is_due(now(), FRESH) {
            self.broadcasts.load(now());
        }
    }

    /// Shows the list: beside the Listen screen where there can be a window, otherwise as a view of Propagation.
    pub fn open_broadcasts(&mut self) {
        if self.phone.on {
            return self.open_broadcast_page();
        }
        if desk() && self.screen != Screen::Propagation && !self.is_out(Module::Schedule) {
            return self.take_out(Module::Schedule);
        }
        self.show(Screen::Propagation);
        self.set_option(VIEW, "Broadcast");
    }

    /// The stations that fit the filters, as positions in the schedule.
    pub fn shown_broadcasts(&mut self) -> Rc<Vec<usize>> {
        let near = self.is_on(HERE).then(|| {
            self.seen_at(At::On(Screen::Receive), |s| {
                s.receiver().map_or(0, |rx| s.on_air(rx).round() as i64)
            })
        });
        let asked = Asked {
            band: self.option(BAND),
            language: self.option(LANGUAGE),
            order: self.option(ORDER),
            find: self.text(FIND).trim().to_lowercase(),
            near,
            minute: self.is_on(ON_NOW).then_some(self.broadcasts.minute),
        };
        if let Some((_, list)) = self
            .broadcasts
            .list
            .as_ref()
            .filter(|(old, _)| *old == asked)
        {
            return list.clone();
        }
        let all = &self.broadcasts.entries;
        let fits = |i: &usize| {
            let entry = &all[*i];
            let hz = entry.khz * 1e3;
            if asked.minute.is_some() && !self.broadcasts.is_on(*i)
                || asked
                    .near
                    .is_some_and(|near| (near as f64 - hz).abs() > NEAR)
            {
                return false;
            }
            let of_band = match asked.band {
                ALL => true,
                OTHER => schedule::band(entry.khz).is_none(),
                band => schedule::band(entry.khz) == Some(band),
            };
            if !of_band
                || asked.language != ALL
                    && !entry.languages().split(", ").any(|l| l == asked.language)
            {
                return false;
            }
            asked.find.is_empty() || {
                let texts = [
                    entry.station.clone(),
                    entry.languages(),
                    entry.country_name().into(),
                    entry.site().0,
                    entry.khz.to_string(),
                ];
                texts
                    .iter()
                    .any(|text| text.to_lowercase().contains(&asked.find))
            }
        };
        let mut list: Vec<usize> = (0..all.len()).filter(fits).collect();
        // They are sorted by frequency already, and stay so among equals.
        match asked.order {
            "Time" => list.sort_by_key(|i| all[*i].start),
            "Station" => list.sort_by_cached_key(|i| all[*i].station.to_lowercase()),
            _ => {}
        }
        let list = Rc::new(list);
        self.broadcasts.list = Some((asked, list.clone()));
        list
    }

    /// Why the list is empty.
    pub fn why_no_broadcasts(&self) -> String {
        let all = &self.broadcasts;
        match (&all.failed, all.entries.is_empty()) {
            _ if all.is_loading() && all.entries.is_empty() => "Loading the schedule".into(),
            (Some((_, why)), true) => format!("The schedule could not be loaded: {why}"),
            (None, true) => {
                "There is no schedule yet. Press Update to load it from the internet.".into()
            }
            _ if self.is_on(HERE) => "Nobody is known on the frequency of the receiver.".into(),
            _ => "No station fits the search and what is chosen.".into(),
        }
    }

    /// Season and age of the file, and where it comes from.
    pub fn broadcast_source(&self) -> String {
        match self.broadcasts.file {
            Some((season, time)) => {
                format!(
                    "EiBi {}, loaded {}",
                    season.name(),
                    crate::sync::ago(now() - time).to_lowercase()
                )
            }
            None => "EiBi, not loaded yet".into(),
        }
    }

    /// Where the station sends from, and how far that is.
    pub fn broadcast_way(&self, entry: &Entry) -> (String, Option<f64>) {
        let (site, place) = entry.site();
        let far = self
            .home_point()
            .zip(place)
            .map(|(home, place)| distance(home, place));
        (site, far)
    }

    /// What there is to say about a line besides its times, and whether it can be heard now.
    pub fn broadcast_state(&self, i: usize) -> (&'static str, bool) {
        let entry = &self.broadcasts.entries[i];
        let reached = self.seen_at(At::On(Screen::Receive), |s| {
            s.current().is_none() || s.can_reach(s.at_radio(entry.khz * 1e3))
        });
        match (reached, entry.mark, self.broadcasts.is_on(i)) {
            (false, ..) => ("Out of reach", false),
            (_, Mark::Alternative, _) => ("Rarely used", false),
            (_, Mark::Special, _) => ("Holidays only", false),
            (_, Mark::Unsure, true) => ("Perhaps on now", true),
            (_, _, true) => ("On now", true),
            _ => ("Silent", false),
        }
    }

    /// Whether any receiver gets there.
    fn can_reach(&self, hz: f64) -> bool {
        self.reaches(hz)
            || self
                .receivers
                .iter()
                .any(|rx| self.receiver_reaches(rx, hz))
    }

    fn receiver_reaches(&self, rx: &Receiver, hz: f64) -> bool {
        let range = self.radio(rx.device).and_then(|r| r.range());
        range.is_none_or(|(low, high)| (low..=high).contains(&hz))
    }

    fn take_broadcast(&mut self, entry: &Entry) {
        let (hz, mode) = (entry.khz * 1e3, mode_of(entry));
        let arrives = self.at_radio(hz);
        if self.receiver().is_some() && !self.reaches(arrives) {
            let other = self
                .receivers
                .iter()
                .position(|rx| self.receiver_reaches(rx, arrives));
            if let Some(index) = other {
                self.choose_receiver(index);
            }
        }
        let name = format!("{} on {} kHz", raw(&entry.station), entry.khz);
        if self.receiver().is_none() {
            return self.say(format!("{name}. No radio is connected"));
        }
        if !self.reaches(arrives) {
            return self.say(format!("{name}. This radio does not reach it"));
        }
        self.jump_with(hz, mode);
        self.say(format!("{name}, {}", mode.label()));
    }

    /// Tunes the receiver of the Listen screen to a line of the schedule, whichever screen is open.
    pub fn hear_broadcast(&mut self, i: usize) {
        if let Some(entry) = self.broadcasts.entries.get(i).cloned() {
            self.at(At::On(Screen::Receive), |s| s.take_broadcast(&entry));
        }
    }

    /// Stations that send now in this part of what a radio receives, one name for each frequency.
    pub fn broadcast_flags(&self, center: f64, span: f64) -> Vec<Flag> {
        let (low, high) = (center - span / 2.0, center + span / 2.0);
        if low >= SHORTWAVE || !self.is_on(ON_SCOPE) {
            return Vec::new();
        }
        let all = &self.broadcasts.entries;
        // They are sorted by frequency.
        let first = all.partition_point(|entry| entry.khz * 1e3 < low);
        let inside = (first..all.len()).take_while(|i| all[*i].khz * 1e3 <= high);
        let mut flags: Vec<Flag> = Vec::new();
        for i in inside.filter(|i| self.broadcasts.is_on(*i)) {
            let hz = all[i].khz * 1e3;
            if flags.last().is_some_and(|last| last.on_air == hz) {
                continue;
            }
            if flags.len() == FLAGS {
                break;
            }
            let call = all[i].station.clone().into();
            flags.push(Flag {
                hz: self.at_radio(hz),
                on_air: hz,
                call,
                color: hue().text_soft,
            });
        }
        flags
    }

    /// Tunes to a name that was pressed on the waterfall: a station of the schedule, or a spot.
    pub fn take_name(&mut self, device: usize, name: &str, on_air: f64) {
        let mut all = self.broadcasts.entries.iter().enumerate();
        let same = all
            .find(|(i, e)| e.khz * 1e3 == on_air && e.station == name && self.broadcasts.is_on(*i));
        match same.map(|(_, entry)| entry.clone()) {
            Some(entry) => {
                let _ = self.select_radio(device);
                self.take_broadcast(&entry);
            }
            None => self.take_flag(device, name, on_air),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Gives each connection one of these answers.
    fn server(
        answers: Vec<(&'static str, Vec<u8>)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/dx/", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                let length = body.len();
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                stream
                    .write_all(&[head.as_bytes(), &body].concat())
                    .unwrap();
                asked.push(
                    String::from_utf8(request)
                        .unwrap()
                        .lines()
                        .next()
                        .unwrap()
                        .to_string(),
                );
            }
            asked
        });
        (address, thread)
    }

    #[test]
    fn asks_the_next_server_and_keeps_only_a_schedule() {
        let folder =
            std::env::temp_dir().join(format!("perfect-sdr-broadcast-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let season = Season {
            summer: false,
            year: 2026,
        };
        let file = b"9500;0000-2400;;B;R\xe1dio Teste;P;B;;1;;\r\n".to_vec();
        let (first, first_asked) = server(vec![
            ("404 Not Found", Vec::new()),
            ("200 OK", b"<html></html>".to_vec()),
        ]);
        let (second, second_asked) = server(vec![("200 OK", file)]);
        assert!(load(std::slice::from_ref(&first), &folder, season).is_err());
        assert!(kept(&folder, season).is_none());
        load(&[first, second], &folder, season).unwrap();
        assert_eq!(first_asked.join().unwrap().len(), 2);
        assert_eq!(
            second_asked.join().unwrap(),
            ["GET /dx/sked-b26.csv HTTP/1.1"]
        );
        let (text, _) = kept(&folder, season).unwrap();
        assert_eq!(schedule::read_text(&text)[0].station, "R\u{e1}dio Teste");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn every_language_to_choose_is_in_the_codes() {
        for name in &LANGUAGES[1..] {
            assert!(schedule::is_language(name), "{name}");
        }
    }
}
