// SPDX-License-Identifier: MPL-2.0

//! Recordings at a remote station: what it records by itself, its files, and its disk.
//!
//! The station is asked over a line of its own by a thread, see `office.rs` in `crates/remote`, so that nothing here waits
//! for the network. A file is fetched by one more thread and played from this device then.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, Div, SharedString, div, px, rgb};
use perfect_sdr_engine::Access;
use perfect_sdr_orbit::Location;
use perfect_sdr_remote::{About, Office, Plan, PlanChannel, When};
use serde_json::{Value, json};

use crate::orbit::{SATELLITES, Satellite};
use crate::phone::kit::two_lines;
use crate::phone::log::day_words;
use crate::phone::tape::date_words;
use crate::playback::{size_text, title};
use crate::records::Ask;
use crate::remote::station_of;
use crate::screen::mhz;
use crate::station::*;
use crate::stations::station_title;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// Whether silence is left out, for the plans of a station.
pub const KEPT: &str = "Record at the station";
/// The page in the search and in the help.
pub const PAGE: &str = "Recordings at a station";
pub const EVERYTHING: &str = "Everything";
pub const ONLY_SIGNALS: &str = "Only when somebody talks";
pub const KEPT_CHOICES: &[&str] = &[EVERYTHING, ONLY_SIGNALS];
/// The folder of what was fetched, in that of the own recordings.
pub const FETCHED: &str = "From stations";
/// So often the station is asked how it is, while the page is open.
const PAUSE: Duration = Duration::from_millis(1500);
/// The line stays open this long after nobody looks any more, so that an answer still arrives.
const LINGERS: Duration = Duration::from_secs(20);
/// The most space of all recordings at the station, in GB. 0 is no limit.
const LIMITS: [u64; 5] = [0, 5, 20, 50, 200];
const GB: u64 = 1_000_000_000;

enum Job {
    /// What is said when it worked, with the question.
    Ask(&'static str, &'static str, Value),
    End,
}

enum News {
    /// Name of the station, how it is, and its files.
    Told(String, Value, Vec<Value>),
    Done(Result<String, String>),
    /// The line is not open.
    Away(String),
}

struct Line {
    jobs: Sender<Job>,
    news: Receiver<News>,
}

impl Drop for Line {
    fn drop(&mut self) {
        let _ = self.jobs.send(Job::End);
    }
}

/// A file on its way here.
struct Fetch {
    station: String,
    name: String,
    /// Bytes that are here, and all.
    state: Receiver<Result<(u64, u64), String>>,
    there: (u64, u64),
    stop: Arc<AtomicBool>,
    /// Is played once it is here.
    plays: bool,
}

#[derive(Default)]
pub struct Away {
    /// The station whose recordings are shown. Nothing is this device.
    pub place: Option<String>,
    /// Whether the satellites are shown, and which one is open.
    satellites: Option<Option<usize>>,
    /// Which of its radios new plans are for. Empty is the first one.
    radio: String,
    line: Option<(String, Line)>,
    /// What each station has said last.
    told: HashMap<String, (Value, Vec<Value>)>,
    names: BTreeMap<String, String>,
    /// Why nothing is heard from the chosen one.
    problem: Option<String>,
    /// When the line was needed last.
    used: Option<Instant>,
    fetch: Option<Fetch>,
    /// How the last wish of another program went.
    last: Option<Result<String, String>>,
}

/// "2026-12-24 04:05 UTC, 145.8000 MHz NFM" for the file of a station.
pub fn name_of(file: &str) -> String {
    title(file.rsplit_once('.').map_or(file, |n| n.0))
}

fn about(access: &Access) -> About {
    About {
        name: access.name.clone(),
        version: crate::VERSION.into(),
        ..Default::default()
    }
}

fn open(address: &str, access: &Access) -> Result<Office, String> {
    let way = access.way.as_ref().map(|w| &*w.0);
    Office::open(address, &access.password, about(access), way).map_err(|e| e.to_string())
}

fn everything(office: &mut Office) -> Result<News, String> {
    let told = office.ask("overview", Value::Null)?;
    let mut files = Vec::new();
    loop {
        let mut some = office.ask("files", json!({"from": files.len()}))?;
        let all = some["all"].as_u64().unwrap_or(0) as usize;
        let some = some["files"].as_array_mut().map(std::mem::take);
        let some = some.unwrap_or_default();
        let is_last = some.is_empty();
        files.extend(some);
        if is_last || files.len() >= all {
            return Ok(News::Told(office.about.name.clone(), told, files));
        }
    }
}

/// What is said about a plan that was added.
fn added(answer: &Value) -> Option<String> {
    let conflicts = answer["conflicts"].as_array().filter(|c| !c.is_empty())?;
    let names: Vec<&str> = conflicts.iter().filter_map(Value::as_str).collect();
    Some(format!(
        "Planned, but the radio cannot record it at the same time as {}",
        names.join(", ")
    ))
}

impl Line {
    fn open(address: String, access: Access) -> Self {
        let (jobs, inbox) = channel();
        let (out, news) = channel();
        std::thread::spawn(move || {
            let mut office: Option<Office> = None;
            let mut waiting: Option<Job> = None;
            loop {
                if office.is_none() {
                    match open(&address, &access) {
                        Ok(new) => office = Some(new),
                        Err(why) => {
                            if let Some(Job::Ask(..)) = waiting.take() {
                                let _ = out.send(News::Done(Err(why.clone())));
                            }
                            if out.send(News::Away(why)).is_err() {
                                return;
                            }
                        }
                    }
                }
                let Some(line) = &mut office else {
                    match inbox.recv_timeout(PAUSE * 2) {
                        Ok(Job::End) | Err(RecvTimeoutError::Disconnected) => return,
                        Ok(job) => waiting = Some(job),
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    continue;
                };
                if let Some(Job::Ask(said, what, with)) = waiting.take() {
                    let answer = line.ask(what, with);
                    let answer = answer.map(|a| added(&a).unwrap_or(said.into()));
                    if out.send(News::Done(answer)).is_err() {
                        return;
                    }
                }
                match everything(line) {
                    Ok(told) => {
                        if out.send(told).is_err() {
                            return;
                        }
                    }
                    Err(why) => {
                        office = None;
                        let _ = out.send(News::Away(why));
                    }
                }
                match inbox.recv_timeout(PAUSE) {
                    Ok(Job::End) | Err(RecvTimeoutError::Disconnected) => return,
                    Ok(job) => waiting = Some(job),
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
        });
        Self { jobs, news }
    }
}

impl Station {
    /// The stations that can be asked, with their names.
    pub fn places(&self) -> Vec<(String, String)> {
        let known = self.known_stations().into_iter().filter(|k| k.is_saved);
        let name = |known: crate::remote_page::Known| {
            let told = self.away.names.get(&known.address);
            let told = told.map(|name| station_title(name, &known.address));
            (known.address, told.unwrap_or(known.name))
        };
        known.map(name).collect()
    }

    /// Shows the recordings of a station, or those of this device.
    pub fn choose_station_place(&mut self, place: Option<String>) {
        if self.away.place != place {
            self.away.radio.clear();
            self.away.problem = None;
        }
        self.away.place = place;
        self.follow_away(true);
    }

    /// Opens the recordings of the first station, or the page where one is added.
    pub fn show_away(&mut self) {
        if self.away.place.is_none() {
            let Some(first) = self.places().into_iter().next() else {
                self.say("Add a remote station first");
                return self.show_remote();
            };
            self.choose_station_place(Some(first.0));
        }
        self.show_recordings();
    }

    pub fn told(&self) -> Option<&(Value, Vec<Value>)> {
        self.away.told.get(self.away.place.as_ref()?)
    }

    /// What a station has said last to its owner.
    pub fn told_by(&self, station: &str) -> Option<&Value> {
        self.away.told.get(station).map(|t| &t.0)
    }

    fn away_name(&self) -> String {
        let place = self.away.place.clone().unwrap_or_default();
        let known = self.places().into_iter().find(|p| p.0 == place);
        known.map_or(place, |p| p.1)
    }

    /// Keeps the line to the chosen station while somebody looks, and a moment longer. Runs with every refresh.
    pub fn follow_away(&mut self, looks: bool) {
        self.follow_fetch();
        if looks {
            self.away.used = Some(Instant::now());
        } else if self.away.used.is_none_or(|used| used.elapsed() > LINGERS) {
            self.away.line = None;
            return;
        }
        let is_known = |place: &String| self.distant.passwords.contains_key(place);
        if self.away.place.as_ref().is_some_and(|p| !is_known(p)) {
            self.away.place = None;
        }
        if self.away.line.as_ref().map(|l| &l.0) != self.away.place.as_ref() {
            self.away.line = self.away.place.clone().map(|place| {
                let access = self.station_access(&place);
                (place.clone(), Line::open(place, access))
            });
        }
        let Some((place, line)) = &self.away.line else {
            return;
        };
        let place = place.clone();
        let news: Vec<News> = line.news.try_iter().collect();
        for news in news {
            match news {
                News::Told(name, told, files) => {
                    self.away.names.insert(place.clone(), name);
                    self.away.told.insert(place.clone(), (told, files));
                    self.away.problem = None;
                }
                News::Done(result) => {
                    self.away.last = Some(result.clone());
                    self.tell(result);
                }
                News::Away(why) => self.away.problem = Some(why),
            }
        }
    }

    pub fn away_problem(&self) -> Option<&str> {
        self.away.problem.as_deref()
    }

    /// Before another program asks something new.
    pub fn forget_last(&mut self) {
        self.away.last = None;
    }

    pub fn ask_away(&mut self, said: &'static str, what: &'static str, with: Value) {
        self.follow_away(true);
        if let Some((_, line)) = &self.away.line {
            let _ = line.jobs.send(Job::Ask(said, what, with));
        }
    }

    /// Frequencies in MHz, with spaces between them.
    pub fn typed_frequencies(text: &str) -> Result<Vec<f64>, String> {
        let words = text.split([' ', ';']).map(|w| w.trim_matches(','));
        let words = words.filter(|w| !w.is_empty());
        let numbers: Option<Vec<f64>> = words
            .map(|w| Some((w.replace(',', ".").parse::<f64>().ok()? * 1e6).round()))
            .collect();
        numbers
            .filter(|n| !n.is_empty())
            .ok_or("The frequency is no number in MHz".into())
    }

    /// Plans something at the chosen station.
    pub fn add_away(
        &mut self,
        frequencies: &[f64],
        mode: Mode,
        when: When,
        record: &str,
        only_signals: bool,
    ) -> Result<String, String> {
        let channel = |frequency: &f64| PlanChannel {
            frequency: *frequency,
            mode: mode.demodulation(),
            squelch_db: None,
        };
        let plan = Plan {
            id: 0,
            name: String::new(),
            radio: self.away.radio.clone(),
            channels: frequencies.iter().map(channel).collect(),
            only_signals,
            sound: record != "Spectrum",
            raw: record != "Sound",
            when,
            over: 0.0,
        };
        plan.check()?;
        self.ask_away("The station will record it", "add", plan.json());
        Ok(format!("Asking {}", self.away_name()))
    }

    /// Has the station record a satellite each time it passes.
    pub fn add_passes(
        &mut self,
        satellite: &Satellite,
        channel: usize,
        lowest: f64,
    ) -> Result<String, String> {
        let home = Location::from_grid(self.text("Grid locator"));
        let home = home.ok_or("Enter your grid locator in the settings first")?;
        let channel = satellite.channels.get(channel);
        let channel = channel.ok_or("This satellite has no such signal")?;
        // Pictures of weather satellites are too wide for the sound.
        let raw = satellite.weather();
        let plan = Plan {
            id: 0,
            name: satellite.name.into(),
            radio: self.away.radio.clone(),
            channels: vec![PlanChannel {
                frequency: (channel.down * 1e6).round(),
                mode: channel.receive_mode().demodulation(),
                squelch_db: None,
            }],
            only_signals: false,
            sound: !raw,
            raw,
            when: When::Passes {
                satellite: satellite.number,
                place: [home.latitude, home.longitude, home.height],
                lowest,
                coming: Vec::new(),
            },
            over: 0.0,
        };
        plan.check()?;
        let mut with = plan.json();
        // For a station without internet.
        if let Some(newest) = crate::sat::shelf::used(satellite.number) {
            with["orbit"] = json!(newest.text);
        }
        self.ask_away("The station records every pass", "add", with);
        Ok(format!("Asking {}", self.away_name()))
    }

    /// The plan of the chosen station for a signal of a satellite.
    fn passes_plan(&self, satellite: &Satellite, mhz: f64) -> Option<u64> {
        let plans = self.told()?.0["plans"].as_array()?;
        let is_it = |p: &&Value| {
            p["when"]["satellite"] == satellite.number
                && p["channels"][0]["frequency"].as_f64() == Some((mhz * 1e6).round())
        };
        plans.iter().find(is_it)?["id"].as_u64()
    }

    /// The satellites to choose from, and the signals of the open one.
    fn satellite_choice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.away.satellites?;
        let chip = |id: (&'static str, usize), label: SharedString, on: bool| {
            button(id, label, on).flex_none().h(px(tap(32.0)))
        };
        let recorded = |s: &Satellite| {
            let mut all = s.channels.iter();
            all.any(|c| self.passes_plan(s, c.down).is_some())
        };
        // One that stands still has no passes.
        let all = SATELLITES.iter().enumerate();
        let all = all.filter(|(_, s)| s.name != crate::orbit::QO100 && !s.channels.is_empty());
        let names: Vec<_> = all
            .map(|(i, s)| {
                let next = if open == Some(i) { None } else { Some(i) };
                chip(("away satellite", i), raw(s.name), open == Some(i))
                    .when(recorded(s), |d| {
                        d.child(icon("rec", 14.0, hue().transmit_text))
                    })
                    .on_click(Self::act(cx, move |s| s.away.satellites = Some(next)))
            })
            .collect();
        let line = || row().flex_wrap().gap(px(6.0));
        let signals = open.map(|i| {
            let satellite: &'static Satellite = &SATELLITES[i];
            let mut told: Vec<f64> = Vec::new();
            let mut chips = Vec::new();
            for (n, channel) in satellite.channels.iter().enumerate() {
                // Several uses of one frequency are one signal here.
                if told.contains(&channel.down) {
                    continue;
                }
                told.push(channel.down);
                let plan = self.passes_plan(satellite, channel.down);
                let label = format!("{:.4} {}", channel.down, channel.name);
                chips.push(
                    chip(("away signal", n), label.into(), plan.is_some()).on_click(Self::act(
                        cx,
                        move |s| match plan {
                            Some(id) => {
                                s.ask_away("The plan is deleted", "remove", json!({"id": id}))
                            }
                            None => {
                                let lowest = s.lowest_pass();
                                let result = s.add_passes(satellite, n, lowest);
                                s.tell(result);
                            }
                        },
                    )),
                );
            }
            line().children(chips)
        });
        Some(
            column()
                .pb(px(8.0))
                .gap(px(8.0))
                .child(self.label("Record every pass", PASSES, cx))
                .child(line().children(names))
                .children(signals)
                .into_any_element(),
        )
    }

    /// Has the station record what is heard now, until somebody ends it.
    pub fn record_away_now(&mut self) {
        let Some((frequency, mode)) = self.receiver().map(|r| (self.on_air(r), r.mode)) else {
            return self.say("There is no receiver");
        };
        let when = When::Now {
            since: now(),
            minutes: 0,
        };
        let result = self.add_away(&[frequency.round()], mode, when, "Sound", false);
        self.tell(result);
    }

    pub fn delete_away(&mut self, name: &str) -> Result<String, String> {
        self.ask_away(
            "The recording is deleted at the station",
            "delete",
            json!({"names": [name]}),
        );
        Ok(format!("Asking {}", self.away_name()))
    }

    /// Where a file of the chosen station is on this device, once it was fetched.
    fn fetched(&self, name: &str) -> PathBuf {
        let folder = self.recordings_folder().join(FETCHED);
        // The name comes from outside, so nothing of it may lead out of the folder.
        let name: String = name
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':') {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        folder.join(name)
    }

    /// Fetches a file, and plays it when it is here.
    pub fn fetch_away(&mut self, name: &str, plays: bool) -> Result<String, String> {
        let path = self.fetched(name);
        if path.exists() {
            return match plays {
                true => self.open_recording(&path).map(|_| String::new()),
                false => Ok("It is on this device already".into()),
            };
        }
        if self.away.fetch.is_some() {
            return Err("Another recording is on its way. Wait for it or cancel it".into());
        }
        let place = self.away.place.clone().ok_or("No station is chosen")?;
        let access = self.station_access(&place);
        let (sender, state) = channel();
        let stop = Arc::<AtomicBool>::default();
        let (address, file, stopped) = (place.clone(), name.to_string(), stop.clone());
        std::thread::spawn(move || {
            let fetch = || -> Result<(), String> {
                let mut office = open(&address, &access)?;
                office.fetch(&file, &path, |there, all| {
                    !stopped.load(Relaxed) && sender.send(Ok((there, all))).is_ok()
                })
            };
            if let Err(why) = fetch() {
                let _ = sender.send(Err(why));
            }
        });
        self.away.fetch = Some(Fetch {
            station: place,
            name: name.into(),
            state,
            there: (0, 0),
            stop,
            plays,
        });
        Ok(String::new())
    }

    fn follow_fetch(&mut self) {
        let Some(fetch) = &mut self.away.fetch else {
            return;
        };
        let mut failed = None;
        for state in fetch.state.try_iter() {
            match state {
                Ok(there) => fetch.there = there,
                Err(why) => failed = Some(why),
            }
        }
        if let Some(why) = failed {
            let was_stopped = fetch.stop.load(Relaxed);
            self.away.fetch = None;
            if !was_stopped {
                self.away.last = Some(Err(why.clone()));
                self.say(why);
            }
            return;
        }
        let (name, plays) = (fetch.name.clone(), fetch.plays);
        // The whole file gets its name only at the end.
        if fetch.there.1 > 0 && fetch.there.0 == fetch.there.1 && self.fetched(&name).exists() {
            self.away.fetch = None;
            let path = self.fetched(&name);
            self.away.last = Some(Ok("The recording is on this device".into()));
            match plays {
                true => self.try_recording(&path),
                false => self.say("The recording is on this device"),
            }
        }
    }

    fn stop_fetch(&mut self) {
        if let Some(fetch) = &self.away.fetch {
            // What is here already is used when it is fetched again.
            fetch.stop.store(true, Relaxed);
        }
    }

    // The screen

    /// This device and the stations, to choose whose recordings are meant. Nothing if there is no station.
    pub fn place_choice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let places = self.places();
        if places.is_empty() {
            return None;
        }
        let own = (None, "This device".to_string());
        let all = std::iter::once(own).chain(places.into_iter().map(|(a, n)| (Some(a), n)));
        let chips = all.enumerate().map(|(i, (place, name))| {
            let on = self.away.place == place;
            let shown = match place.is_some() {
                true => raw(&name),
                false => name.into(),
            };
            button(("recordings of", i), shown, on)
                .flex_none()
                .h(px(tap(34.0)))
                .on_click(Self::act(cx, move |s| {
                    s.choose_station_place(place.clone())
                }))
        });
        let chips: Vec<_> = chips.collect();
        Some(row().flex_wrap().gap(px(6.0)).children(chips))
    }

    /// Which radio of the station a plan is for, and whether silence is left out.
    pub fn away_choices(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.away.place.as_ref()?;
        let kept = KEPT_CHOICES.iter().enumerate().map(|(i, choice)| {
            button(("kept", i), *choice, self.option(KEPT) == *choice)
                .flex_none()
                .h(px(tap(34.0)))
                .on_click(Self::act(cx, move |s| s.set_option(KEPT, choice)))
        });
        let kept: Vec<_> = kept.collect();
        let radios = self.told().and_then(|t| t.0["radios"].as_array());
        let radios = radios.filter(|r| r.len() > 1).cloned().unwrap_or_default();
        let radios = radios.into_iter().enumerate().map(|(i, radio)| {
            let id = radio["id"].as_str().unwrap_or_default().to_string();
            let name = radio["name"].as_str().unwrap_or_default().to_string();
            let name = crate::together::told_radio(&perfect_sdr_engine::RadioName {
                id: id.clone(),
                name,
            });
            let name = name.0;
            let on = self.away.radio == id || self.away.radio.is_empty() && i == 0;
            button(("away radio", i), raw(&name), on)
                .flex_none()
                .h(px(tap(34.0)))
                .on_click(Self::act(cx, move |s| s.away.radio = id.clone()))
        });
        let radios: Vec<_> = radios.collect();
        let line = || row().flex_wrap().gap(px(6.0));
        Some(
            column()
                .gap(px(8.0))
                .when(!radios.is_empty(), |d| d.child(line().children(radios)))
                .child(line().children(kept)),
        )
    }

    fn away_line(id: impl Into<gpui::ElementId>) -> gpui::Stateful<Div> {
        row()
            .id(id)
            .flex_none()
            .w_full()
            .min_h(px(tap(46.0)))
            .py(px(4.0))
            // Not below the bar for scrolling.
            .pr(px(10.0))
            .gap(px(8.0))
            .border_b_1()
            .border_color(rgb(hue().line))
    }

    /// What is said below the fields of a plan for a station.
    pub fn away_remark(&self) -> Option<String> {
        self.away.place.as_ref()?;
        Some(format!(
            "It is {} UTC. The station records it by itself, also while this app is closed. Several frequencies go with spaces between them.",
            &clock()[..5]
        ))
    }

    /// A small button of a line. `about` is what it belongs to, for screen readers.
    fn away_deed(
        id: (&'static str, usize),
        label: &'static str,
        about: &str,
    ) -> gpui::Stateful<Div> {
        button(id, label, false)
            .flex_none()
            .named(format!("{label}, {about}"))
    }

    fn plan_line(&self, i: usize, plan: &Value, cx: &mut Context<Self>) -> AnyElement {
        let id = plan["id"].as_u64().unwrap_or(0);
        let channels = plan["channels"].as_array().into_iter().flatten();
        let what: Vec<String> = channels
            .map(|c| {
                let hz = c["frequency"].as_f64().unwrap_or(0.0);
                format!("{} {}", mhz(hz), c["mode"].as_str().unwrap_or_default())
            })
            .collect();
        let mut what = what.join(", ");
        let is_passes = plan["when"]["kind"] == "passes";
        if is_passes {
            what = format!("{}, {what}", plan["name"].as_str().unwrap_or_default());
        }
        let running = &plan["running"];
        let problem = running["problem"].as_str();
        let about = match (running.is_object(), problem) {
            (_, Some(problem)) => problem.to_string(),
            (true, _) => {
                let growing = running["growing"].as_array().map_or(0, Vec::len);
                let files = growing as u64 + running["files"].as_u64().unwrap_or(0);
                match (files, plan["only_signals"].as_bool()) {
                    (0, Some(true)) => "Waits for a signal".into(),
                    (0, _) => "Begins".into(),
                    (1, _) => "Recording now, 1 file".into(),
                    _ => format!("Recording now, {files} files"),
                }
            }
            _ if plan["problem"].is_string() => {
                plan["problem"].as_str().unwrap_or_default().to_string()
            }
            _ => {
                let start = plan["next"].as_f64().unwrap_or(0.0);
                let repeat = match plan["when"]["kind"].as_str() {
                    Some("daily") => ", daily",
                    Some("weekly") => ", weekly",
                    Some("passes") => ", every pass",
                    _ => "",
                };
                let end = plan["end"].as_f64().unwrap_or(start);
                let minutes = ((end - start) / 60.0).ceil() as u64;
                let day = date_words(&date_at(start), now());
                let time = clock_at(start);
                format!("{day} {} UTC, {minutes} min{repeat}", &time[..5])
            }
        };
        let is_running = running.is_object();
        let color = match (is_running, problem.is_some()) {
            (true, false) => hue().transmit_text,
            _ => hue().text_faint,
        };
        Self::away_line(("away plan", i))
            .child(icon("rec", 19.0, color))
            .child(two_lines(what.clone(), about))
            .children(is_running.then(|| {
                Self::away_deed(("end away", i), "Stop", &what).on_click(Self::act(cx, move |s| {
                    s.ask_away("The recording is over", "stop", json!({"id": id}))
                }))
            }))
            .children((!is_running || plan["when"]["kind"] != "now").then(|| {
                Self::away_deed(("remove away", i), "Delete", &what)
                    .on_click(Self::act(cx, move |s| {
                        s.ask_away("The plan is deleted", "remove", json!({"id": id}))
                    }))
            }))
            .into_any_element()
    }

    fn file_line(&self, i: usize, file: &Value, cx: &mut Context<Self>) -> AnyElement {
        let name = file["name"].as_str().unwrap_or_default().to_string();
        let size = size_text(file["bytes"].as_u64().unwrap_or(0));
        let grows = file["grows"].as_bool().unwrap_or(false);
        let marked = file["marked"].as_bool().unwrap_or(false);
        let path = self.fetched(&name);
        let words = name_of(&name);
        // The day stands above the line.
        let told = words.split_once(" UTC, ").and_then(|(when, what)| {
            let (_, time) = when.split_once(' ')?;
            Some((what.replace(" MHz", ""), format!("{time}, {size}")))
        });
        let (short, size) = told.unwrap_or((words, size));
        let is_here = path.exists();
        let on = self.player.path.as_ref() == Some(&path);
        let fetch = self.away.fetch.as_ref().filter(|f| f.name == name);
        let about = match fetch {
            Some(f) if f.there.1 > 0 => {
                format!("{size}, {} % is here", f.there.0 * 100 / f.there.1)
            }
            Some(_) => format!("{size}, on its way"),
            None if grows => format!("{size}, recorded now"),
            None if is_here => format!("{size}, on this device"),
            None => size,
        };
        let main = match fetch {
            Some(_) => Self::away_deed(("cancel fetch", i), "Cancel", &short)
                .on_click(Self::act(cx, Self::stop_fetch)),
            None if on => Self::away_deed(("close away", i), "Close", &short)
                .on_click(Self::act(cx, Self::close_recording)),
            None => {
                let name = name.clone();
                Self::away_deed(("play away", i), "Play", &short).on_click(Self::act(
                    cx,
                    move |s| {
                        if let Err(why) = s.fetch_away(&name, true) {
                            s.say(why);
                        }
                    },
                ))
            }
        };
        let (mark, gone, get) = (name.clone(), name.clone(), name);
        let picture = |id: &'static str, picture: &'static str, color: u32, says: String| {
            row()
                .id((id, i))
                .flex_none()
                .justify_center()
                .size(px(tap(32.0)))
                .cursor_pointer()
                .child(icon(picture, 17.0, color))
                .named(says)
        };
        let star = picture(
            "mark away",
            "star",
            if marked { hue().mark } else { hue().text_faint },
            format!("Keep, {short}"),
        )
        .pressed(marked)
        .on_click(Self::act(cx, move |s| {
            let with = json!({"names": [mark], "on": !marked});
            let said = match marked {
                true => "It may be deleted for new ones",
                false => "It is never deleted by itself",
            };
            s.ask_away(said, "mark", with);
        }));
        let get = (fetch.is_none() && !is_here).then(|| {
            picture(
                "get away",
                "in",
                hue().text_soft,
                format!("Download, {short}"),
            )
            .on_click(Self::act(cx, move |s| {
                if let Err(why) = s.fetch_away(&get, false) {
                    s.say(why);
                }
            }))
        });
        let trash = picture(
            "delete away",
            "trash",
            hue().text_soft,
            format!("Delete, {short}"),
        )
        .on_click(Self::act(cx, move |s| s.ask(Ask::DeleteAway(gone.clone()))));
        Self::away_line(("away file", i))
            .child(two_lines(short.clone(), about))
            .when(!grows, |d| {
                d.child(main).children(get).child(star).child(trash)
            })
            .into_any_element()
    }

    /// Everything about the recordings of the chosen station. Nothing while this device is chosen.
    pub fn away_lines(&self, cx: &mut Context<Self>) -> Option<Vec<AnyElement>> {
        self.away.place.as_ref()?;
        let head = |text: String| dim(text).pt(px(tight(12.0))).pb(px(3.0)).into_any_element();
        let warning = |text: String| {
            div()
                .py(px(6.0))
                .text_color(rgb(hue().transmit_text))
                .child(text)
                .into_any_element()
        };
        let mut lines: Vec<AnyElement> = Vec::new();
        if let Some(problem) = &self.away.problem {
            lines.push(warning(problem.clone()));
        }
        let Some((told, files)) = self.told() else {
            if self.away.problem.is_none() {
                lines.push(dim("Asking the station").py(px(8.0)).into_any_element());
            }
            return Some(lines);
        };
        if told["power_is_weak"] == true {
            lines.push(warning(perfect_sdr_station::power::WEAK.into()));
        }
        if told["clock_is_wrong"] == true {
            lines.push(warning(
                "The clock of the station is wrong. Plans wait until it has the time from the internet".into(),
            ));
        }
        if let Some(full) = told["full"].as_str() {
            lines.push(warning(format!("Nothing is recorded: {full}")));
        }
        if told["disk_is_away"] == true {
            lines.push(warning(
                "The chosen disk is not plugged in. Recordings go to the station itself".into(),
            ));
        }
        lines.push(
            row()
                .flex_wrap()
                .py(px(8.0))
                .gap(px(8.0))
                .child(
                    button("record away", "Record what I hear", MAIN)
                        .h(px(tap(34.0)))
                        .on_click(Self::act(cx, Self::record_away_now)),
                )
                .child(
                    button("plan away", "Plan a recording", false)
                        .h(px(tap(34.0)))
                        .on_click(Self::act(cx, |s| match s.phone.on {
                            true => s.plan_recording(),
                            false => s.show_schedule(),
                        })),
                )
                .child(
                    button("passes away", "Satellites", self.away.satellites.is_some())
                        .h(px(tap(34.0)))
                        .on_click(Self::act(cx, |s| {
                            s.away.satellites = match s.away.satellites {
                                Some(_) => None,
                                None => Some(None),
                            }
                        })),
                )
                .into_any_element(),
        );
        lines.extend(self.satellite_choice(cx));
        let plans = told["plans"].as_array().into_iter().flatten();
        for (i, plan) in plans.enumerate() {
            lines.push(self.plan_line(i, plan, cx));
        }
        let mut last = String::new();
        for (i, file) in files.iter().enumerate() {
            let day = date_at(file["time"].as_f64().unwrap_or(0.0));
            if day != last {
                lines.push(head(day_words(&day, now())));
                last = day;
            }
            lines.push(self.file_line(i, file, cx));
        }
        if files.is_empty() {
            lines.push(
                dim("The station has no recordings yet.")
                    .py(px(8.0))
                    .into_any_element(),
            );
        }
        lines.push(head("Space at the station".into()));
        lines.extend(self.space_lines(told, cx));
        let missed: Vec<&Value> = (told["history"].as_array().into_iter().flatten())
            .filter(|h| h["problem"].is_string())
            .take(5)
            .collect();
        if !missed.is_empty() {
            lines.push(head("Went wrong".into()));
        }
        for (i, over) in missed.into_iter().enumerate() {
            let start = over["start"].as_f64().unwrap_or(0.0);
            let when = format!(
                "{} {} UTC",
                day_words(&date_at(start), now()),
                &clock_at(start)[..5]
            );
            let why = over["problem"].as_str().unwrap_or_default().to_string();
            let name = raw(over["name"].as_str().unwrap_or_default());
            lines.push(
                Self::away_line(("away over", i))
                    .child(two_lines(name, why))
                    .child(dim(when).flex_none())
                    .into_any_element(),
            );
        }
        Some(lines)
    }

    /// Which disk, how much of it, and what happens when it is full.
    fn space_lines(&self, told: &Value, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut lines = Vec::new();
        let set = |with: Value| {
            move |s: &mut Self| s.ask_away("The station has changed it", "settings", with.clone())
        };
        let disks = told["disks"].as_array().cloned().unwrap_or_default();
        // What has no space anyway is no disk for recordings, such as the one with the system on some computers.
        let fits = |d: &&Value| d["chosen"] == true || d["free"].as_u64().unwrap_or(0) > GB / 10;
        let disks: Vec<&Value> = disks.iter().filter(fits).collect();
        let several = disks.len() > 1;
        for (i, disk) in disks.into_iter().enumerate() {
            let chosen = disk["chosen"] == true;
            let name = match disk["name"].as_str() {
                None | Some("") => SharedString::from("The station itself"),
                Some(name) => raw(name),
            };
            let size = |key: &str| disk[key].as_u64().map_or("?".into(), size_text);
            let used = match chosen {
                true => format!(
                    ", {} of recordings",
                    size_text(told["used"].as_u64().unwrap_or(0))
                ),
                false => String::new(),
            };
            let about = format!("{} of {} free{used}", size("free"), size("size"));
            let folder = disk["folder"].clone();
            lines.push(
                Self::away_line(("away disk", i))
                    .child(two_lines(name.clone(), about))
                    .children((several && !chosen).then(|| {
                        Self::away_deed(("use disk", i), "Use this", &name)
                            .on_click(Self::act(cx, set(json!({"folder": folder}))))
                    }))
                    .children((several && chosen).then(|| icon("check", 18.0, hue().text_strong)))
                    .into_any_element(),
            );
        }
        let limit = told["limit"].as_u64().unwrap_or(0);
        let limits = LIMITS.map(|gb| {
            let label = match gb {
                0 => "No limit".to_string(),
                _ => format!("{gb} GB"),
            };
            button(("limit", gb as usize), label, limit == gb * GB)
                .on_click(Self::act(cx, set(json!({"limit": gb * GB}))))
        });
        let oldest = told["delete_oldest"] == true;
        let full = [("Stop", false), ("Delete the oldest", true)].map(|(label, on)| {
            button(SharedString::from(label), label, oldest == on)
                .on_click(Self::act(cx, set(json!({"delete_oldest": on}))))
        });
        let choice = |label: &'static str,
                      name: &'static str,
                      buttons: Vec<gpui::Stateful<Div>>,
                      cx: &mut Context<Self>| {
            column()
                .py(px(6.0))
                .gap(px(6.0))
                .child(self.label(label, name, cx))
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(buttons.into_iter().map(|b| b.flex_none().h(px(tap(32.0))))),
                )
                .into_any_element()
        };
        lines.push(choice(
            "Most space for recordings",
            LIMIT,
            limits.into(),
            cx,
        ));
        lines.push(choice("When it is full", FULL, full.into(), cx));
        lines
    }

    /// For other programs. What was asked is done a moment later, `last` says how it went.
    pub fn away_command(&mut self, given: &Value) -> Result<Value, String> {
        let action = given["action"].as_str();
        if let Some(station) = given["station"].as_str() {
            let places = self.places();
            let is_it = |p: &&(String, String)| {
                p.1.eq_ignore_ascii_case(station) || p.0 == station_of(station)
            };
            let place = places.iter().find(is_it).ok_or(
                "This station is not known. remote_stations lists them; it needs its password first",
            )?;
            self.choose_station_place(Some(place.0.clone()));
        }
        if self.away.place.is_none() {
            let first = self.places().into_iter().next();
            self.choose_station_place(Some(first.ok_or("No remote station is known")?.0));
        }
        self.follow_away(true);
        let id = || given["id"].as_u64().ok_or("This needs the id of a plan");
        let file = || {
            given["file"]
                .as_str()
                .ok_or("This needs the name of a file")
        };
        if action.is_some_and(|a| a != "list") {
            self.away.last = None;
        }
        match action {
            None | Some("list") => {}
            Some("record") if !given["satellite"].is_null() => {
                let wanted = &given["satellite"];
                let is_it = |s: &&'static Satellite| match wanted.as_str() {
                    Some(name) => s.name.eq_ignore_ascii_case(name.trim()),
                    None => wanted.as_u64() == Some(s.number),
                };
                let satellite = SATELLITES.iter().find(is_it);
                let satellite = satellite.ok_or("The app does not know this satellite")?;
                let hz = given["frequencies_hz"][0].as_f64();
                let is_near = |mhz: f64| hz.is_none_or(|hz| (mhz * 1e6 - hz).abs() < 5e3);
                let channel = satellite.channels.iter().position(|c| is_near(c.down));
                let channel = channel.ok_or("This satellite has no such signal")?;
                let lowest = given["lowest_pass"].as_f64();
                let lowest = lowest.unwrap_or_else(|| self.lowest_pass());
                self.add_passes(satellite, channel, lowest)?;
            }
            Some("record") => {
                let heard = self.receiver().map(|r| (self.on_air(r), r.mode));
                let all = given["frequencies_hz"].as_array().cloned();
                let all: Vec<f64> = match all.filter(|a| !a.is_empty()) {
                    Some(all) => all.iter().filter_map(Value::as_f64).collect(),
                    None => vec![heard.ok_or("There is no receiver")?.0.round()],
                };
                let mode = match given["mode"].as_str() {
                    Some(name) => (Mode::ALL.into_iter())
                        .find(|m| m.label().eq_ignore_ascii_case(name))
                        .ok_or("This mode is not known")?,
                    None => heard.ok_or("There is no receiver, so mode is needed")?.1,
                };
                let minutes = given["minutes"].as_u64().unwrap_or(0);
                let minutes = u32::try_from(minutes).unwrap_or(u32::MAX);
                let when = match (given["date"].as_str(), given["time"].as_str()) {
                    (None, None) => When::Now {
                        since: now(),
                        minutes,
                    },
                    (day, time) => {
                        let time = time.ok_or("A plan needs the time")?;
                        let today = date_at(now());
                        crate::schedule::away_time(
                            day.unwrap_or(&today),
                            time,
                            if minutes == 0 { 60 } else { minutes },
                            given["repeat"].as_str().unwrap_or("Once"),
                        )?
                    }
                };
                let only = given["only_signals"].as_bool().unwrap_or(false);
                let record = given["record"].as_str().unwrap_or("Sound");
                if let Some(radio) = given["radio"].as_str() {
                    self.away.radio = radio.into();
                }
                self.add_away(&all, mode, when, record, only)?;
            }
            Some("stop") => self.ask_away("The recording is over", "stop", json!({"id": id()?})),
            Some("remove") => self.ask_away("The plan is deleted", "remove", json!({"id": id()?})),
            Some("delete") => {
                self.delete_away(file()?)?;
            }
            Some("keep") => {
                let with = json!({"names": [file()?], "on": given["on"].as_bool().unwrap_or(true)});
                self.ask_away("The station has changed it", "mark", with);
            }
            Some("fetch") => {
                self.fetch_away(file()?, false)?;
            }
            Some("play") => {
                self.fetch_away(file()?, true)?;
            }
            Some("settings") => {
                let mut with = json!({});
                if let Some(gb) = given["limit_gb"].as_f64() {
                    with["limit"] = json!((gb.max(0.0) * GB as f64) as u64);
                }
                for name in ["delete_oldest", "folder"] {
                    if !given[name].is_null() {
                        with[name] = given[name].clone();
                    }
                }
                self.ask_away("The station has changed it", "settings", with);
            }
            Some(_) => {
                return Err(
                    "action is list, record, stop, remove, delete, keep, fetch, play or settings"
                        .into(),
                );
            }
        }
        let mut told = self.told().cloned();
        if let Some(told) = &mut told {
            crate::public_page::hide_listeners(&mut told.0["station"]);
        }
        // A code is as good as a password.
        let users = told
            .as_mut()
            .and_then(|t| t.0["station"]["users"].as_array_mut());
        for user in users.into_iter().flatten() {
            if let Some(user) = user.as_object_mut() {
                user.remove("code");
            }
        }
        let last = self.away.last.as_ref().map(|l| match l {
            Ok(said) => json!({"done": said}),
            Err(why) => json!({"failed": why}),
        });
        let on_its_way = (self.away.fetch.as_ref()).map(
            |f| json!({"file": f.name, "station": f.station, "bytes": f.there.0, "of": f.there.1}),
        );
        Ok(json!({
            "station": self.away_name(),
            "address": self.away.place,
            "loading": told.is_none() && self.away.problem.is_none(),
            "problem": self.away.problem,
            "now": told.as_ref().map(|t| &t.0),
            "files": told.as_ref().map(|t| &t.1),
            "fetching": on_its_way,
            "last": last,
        }))
    }
}

/// What the info buttons beside them explain.
pub const LIMIT: &str = "Most space at the station";
pub const FULL: &str = "When the station is full";
pub const PASSES: &str = "Passes at the station";
