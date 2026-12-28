// SPDX-License-Identifier: MPL-2.0

//! The satellites the app knows, where they are and when they pass. The mathematics is in `perfect_sdr_orbit`, the
//! orbital elements come from [`crate::orbit_data`].

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Index;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use perfect_sdr_orbit::{Location, Orbit, Position, View, passes};

use crate::orbit_data::{self, Download, Log, Wish};
use crate::station::Mode;

const EARTH: f64 = 6371.0;
const HOUR: f64 = 3600.0;
/// Orbits further from the date of their elements than this are doubtful.
pub const OLD: f64 = 14.0 * 24.0 * HOUR;
const DAY: f64 = 24.0 * HOUR;
/// The passes of so many orbits for a day are calculated in an instant. For more the window does not wait.
const FEW: usize = 16;
/// Passes that somebody chose, further away than those that are calculated all the time.
const KEPT: usize = 50;

/// Something a satellite sends on.
#[derive(Clone, PartialEq, Debug)]
pub struct Channel {
    pub name: &'static str,
    /// In MHz, the middle for a transponder.
    pub down: f64,
    /// Width of a transponder in kHz, 0 for a single signal.
    pub width: f64,
    pub up: &'static str,
    pub mode: &'static str,
    /// A transponder that does not turn the band around.
    pub straight: bool,
    /// How one sends, or nothing if that follows from [`Self::mode`].
    pub send_mode: &'static str,
    /// The CTCSS tone in Hz that opens a repeater, and one that switches it on before. 0 without.
    pub tone: f64,
    pub arm: f64,
    /// What somebody wrote about it.
    pub comment: &'static str,
}

pub struct Satellite {
    pub name: &'static str,
    /// Its number in the catalog.
    pub number: u64,
    /// The switch for the list it belongs to.
    pub list: &'static str,
    pub channels: &'static [Channel],
    /// A person has added it, see [`crate::catalog`].
    pub added: bool,
}

/// The list that an added satellite belongs to.
pub fn group(weather: bool) -> &'static str {
    if weather { WEATHER } else { AMATEUR }
}

impl Channel {
    pub fn receive_mode(&self) -> Mode {
        match self.mode {
            "USB" | "BPSK" => Mode::Usb,
            "LSB" => Mode::Lsb,
            "AM" => Mode::Am,
            "WFM" => Mode::Wfm,
            "CW" => Mode::Cw,
            _ => Mode::Nfm,
        }
    }

    /// The tones a repeater wants, such as "tone 67 Hz, arm with 74.4 Hz".
    pub fn tones(&self) -> Option<String> {
        let tone = (self.tone > 0.0).then(|| format!("tone {} Hz", self.tone));
        let arm = (self.arm > 0.0).then(|| format!("arm with {} Hz", self.arm));
        let all: Vec<String> = tone.into_iter().chain(arm).collect();
        (!all.is_empty()).then(|| all.join(", "))
    }

    /// What was given with the tones behind it, if there are any.
    pub fn with_tones(&self, about: String) -> String {
        match self.tones() {
            Some(tones) => format!("{about}, {tones}"),
            None => about,
        }
    }
}

/// What a signal is good for. Each has a page of its own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Purpose {
    Picture,
    /// One sends on one frequency and is heard on another one.
    Repeater,
    Transponder,
    Weather,
    Beacon,
    Voice,
    Data,
}

impl Purpose {
    pub fn label(self) -> &'static str {
        match self {
            Purpose::Picture => "Pictures",
            Purpose::Repeater => "Repeater",
            Purpose::Transponder => "Transponder",
            Purpose::Weather => "Weather picture",
            Purpose::Beacon => "Beacon",
            Purpose::Voice => "Voice",
            Purpose::Data => "Data",
        }
    }

    /// Whether one can talk through it.
    pub fn talks(self) -> bool {
        matches!(self, Purpose::Repeater | Purpose::Transponder)
    }
}

impl Channel {
    pub fn sends(&self) -> bool {
        self.up.parse::<f64>().is_ok()
    }

    pub fn purpose(&self) -> Purpose {
        let name = self.name.to_uppercase();
        match self.mode {
            _ if self.width > 0.0 => Purpose::Transponder,
            _ if self.mode == "SSTV" || name.contains("SSTV") => Purpose::Picture,
            "LRPT" | "APT" | "HRPT" | "AHRPT" => Purpose::Weather,
            "CW" => Purpose::Beacon,
            _ if ["APRS", "TLM", "TELEMETRY", "BEACON"]
                .iter()
                .any(|d| name.contains(d)) =>
            {
                Purpose::Data
            }
            "NFM" | "USB" | "LSB" | "AM" if self.sends() => Purpose::Repeater,
            "NFM" | "USB" | "LSB" | "AM" | "WFM" => Purpose::Voice,
            _ => Purpose::Data,
        }
    }
}

impl Satellite {
    /// Whether one can send to it.
    pub fn sends(&self) -> bool {
        self.channels.iter().any(Channel::sends)
    }

    /// Whether it is the sun or the moon, which need no orbit data and send nothing.
    pub fn is_body(&self) -> bool {
        self.list == BODIES
    }

    pub fn weather(&self) -> bool {
        self.list == WEATHER
    }

    /// The channel this frequency in MHz belongs to. A beacon beside or inside a transponder goes first.
    pub fn channel_at(&self, mhz: f64) -> Option<usize> {
        let near = |c: &Channel| (c.down - mhz).abs() * 1e3 <= (c.width / 2.0).max(3.0);
        let all = self.channels.iter().enumerate().filter(|(_, c)| near(c));
        all.min_by(|a, b| a.1.width.total_cmp(&b.1.width))
            .map(|(i, _)| i)
    }

    /// Where to send, in MHz at the satellite, to be heard on this frequency in MHz.
    pub fn send_for(&self, mhz: f64) -> Option<f64> {
        let channel = &self.channels[self.channel_at(mhz)?];
        let up: f64 = channel.up.parse().ok()?;
        let beside = if channel.width > 0.0 {
            mhz - channel.down
        } else {
            0.0
        };
        Some(if channel.straight {
            up + beside
        } else {
            up - beside
        })
    }
}

const AMATEUR: &str = "List of amateur satellites";
const WEATHER: &str = "List of weather satellites";
const STATIONS: &str = "List of space stations";
pub const CUBESATS: &str = "List of CubeSats";
pub const BODIES: &str = "List of sun and moon";
/// Their numbers, as in [`Orbit::sun`] and [`Orbit::moon`].
pub const SUN: u64 = 10;
pub const MOON: u64 = 301;
pub const QO100: &str = "QO-100";

const fn channel(
    name: &'static str,
    down: f64,
    width: f64,
    up: &'static str,
    mode: &'static str,
) -> Channel {
    Channel {
        name,
        down,
        width,
        up,
        mode,
        straight: false,
        send_mode: "",
        tone: 0.0,
        arm: 0.0,
        comment: "",
    }
}

/// The same with the tones that a repeater wants.
const fn toned(channel: Channel, tone: f64, arm: f64) -> Channel {
    Channel {
        tone,
        arm,
        ..channel
    }
}

thread_local! {
    static KNOWN: RefCell<Vec<&'static Satellite>> = RefCell::new(BUILT_IN.iter().collect());
}

/// The satellites that came with the app, and behind them those that were added. None is ever taken out while the app
/// runs, so a position stays right; one that a person has changed takes the place of the old one. Only the thread of the
/// window uses them.
pub struct Satellites;

pub static SATELLITES: Satellites = Satellites;

impl Satellites {
    pub fn len(&self) -> usize {
        KNOWN.with_borrow(Vec::len)
    }

    pub fn iter(&self) -> std::vec::IntoIter<&'static Satellite> {
        KNOWN.with_borrow(Vec::clone).into_iter()
    }

    pub fn learn(&self, satellite: Satellite) {
        KNOWN.with_borrow_mut(|k| k.push(Box::leak(Box::new(satellite))));
    }

    /// Gives a satellite other channels, and an added one another name. What still shows the old ones can go on with
    /// them: they stay in the memory, which is little, because a person made each of the changes.
    pub fn change(&self, index: usize, name: Option<&str>, channels: Vec<Channel>) {
        let old = &self[index];
        let same = |s: &&Satellite| s.number != old.number && Some(s.name) == name;
        let name = match name.filter(|n| old.added && !n.trim().is_empty()) {
            Some(name) if self.iter().any(|s| same(&s)) => {
                crate::themes::keep(&format!("{name} ({})", old.number))
            }
            Some(name) => crate::themes::keep(name),
            None => old.name,
        };
        if old.channels == channels && old.name == name {
            return;
        }
        let new = Satellite {
            name,
            number: old.number,
            list: old.list,
            channels: Box::leak(channels.into_boxed_slice()),
            added: old.added,
        };
        KNOWN.with_borrow_mut(|k| k[index] = Box::leak(Box::new(new)));
    }

    /// The position of the satellite with this number in the catalog.
    pub fn place(&self, number: u64) -> Option<usize> {
        KNOWN.with_borrow(|k| k.iter().position(|s| s.number == number))
    }
}

impl Index<usize> for Satellites {
    type Output = Satellite;

    fn index(&self, index: usize) -> &Satellite {
        KNOWN.with_borrow(|k| k[index])
    }
}

/// Frequencies of the transponders: AMSAT, https://www.amsat.org/live-linear-satellites-2/, February 2026.
pub static BUILT_IN: [Satellite; 14] = [
    Satellite {
        name: "ISS",
        number: 25544,
        list: STATIONS,
        channels: &[
            channel("Voice", 145.8, 0.0, "None", "NFM"),
            channel("APRS", 145.825, 0.0, "145.825", "NFM"),
            toned(channel("Repeater", 437.8, 0.0, "145.990", "NFM"), 67.0, 0.0),
            channel("SSTV", 145.8, 0.0, "None", "NFM"),
        ],
        added: false,
    },
    Satellite {
        name: QO100,
        number: 43700,
        list: AMATEUR,
        channels: &[
            Channel {
                straight: true,
                ..channel("Transponder", 10489.75, 500.0, "2400.250", "USB")
            },
            channel("Beacon", 10489.5, 0.0, "None", "CW"),
        ],
        added: false,
    },
    Satellite {
        name: "SO-50",
        number: 27607,
        list: AMATEUR,
        channels: &[toned(
            channel("Repeater", 436.795, 0.0, "145.850", "NFM"),
            67.0,
            74.4,
        )],
        added: false,
    },
    Satellite {
        name: "RS-44",
        number: 44909,
        list: AMATEUR,
        channels: &[
            channel("Transponder", 435.64, 60.0, "145.965", "USB"),
            channel("Beacon", 435.605, 0.0, "None", "CW"),
        ],
        added: false,
    },
    Satellite {
        name: "AO-7",
        number: 7530,
        list: AMATEUR,
        channels: &[
            channel("Transponder", 145.95, 50.0, "432.150", "USB"),
            channel("Beacon", 145.9775, 0.0, "None", "CW"),
        ],
        added: false,
    },
    Satellite {
        name: "FO-29",
        number: 24278,
        list: AMATEUR,
        channels: &[
            channel("Transponder", 435.85, 100.0, "145.950", "USB"),
            channel("Beacon", 435.795, 0.0, "None", "CW"),
        ],
        added: false,
    },
    Satellite {
        name: "Meteor-M2 4",
        number: 59051,
        list: WEATHER,
        channels: &[channel("Weather picture", 137.9, 0.0, "None", "LRPT")],
        added: false,
    },
    Satellite {
        name: "Meteor-M2 3",
        number: 57166,
        list: WEATHER,
        channels: &[channel("Weather picture", 137.9, 0.0, "None", "LRPT")],
        added: false,
    },
    Satellite {
        name: "AO-73",
        number: 39444,
        list: CUBESATS,
        channels: &[
            channel("Transponder", 145.96, 20.0, "435.140", "USB"),
            channel("Telemetry", 145.935, 0.0, "None", "BPSK"),
        ],
        added: false,
    },
    Satellite {
        name: "AO-91",
        number: 43017,
        list: CUBESATS,
        channels: &[toned(
            channel("Repeater", 145.96, 0.0, "435.250", "NFM"),
            67.0,
            0.0,
        )],
        added: false,
    },
    Satellite {
        name: "JO-97",
        number: 43803,
        list: CUBESATS,
        channels: &[
            channel("Transponder", 145.865, 20.0, "435.110", "USB"),
            channel("Telemetry", 145.84, 0.0, "None", "BPSK"),
        ],
        added: false,
    },
    Satellite {
        name: "SONATE-2",
        number: 59112,
        list: CUBESATS,
        channels: &[
            channel("SSTV", 145.88, 0.0, "None", "NFM"),
            channel("APRS", 145.825, 0.0, "145.825", "NFM"),
            channel("Beacon", 145.84, 0.0, "None", "CW"),
        ],
        added: false,
    },
    Satellite {
        name: "Sun",
        number: SUN,
        list: BODIES,
        channels: &[],
        added: false,
    },
    Satellite {
        name: "Moon",
        number: MOON,
        list: BODIES,
        channels: &[],
        added: false,
    },
];

/// One pass over the station. Times are in seconds since 1970.
#[derive(Clone, Copy)]
pub struct Pass {
    /// Stays the same when the passes are calculated again.
    pub number: usize,
    /// Position in [`SATELLITES`].
    pub satellite: usize,
    pub rise: f64,
    pub set: f64,
    /// When it is highest, and how high that is in degrees.
    pub top: f64,
    pub highest: f64,
    /// Where it rises, where it is highest and where it sets, clockwise from north.
    pub azimuths: [f64; 3],
}

impl Pass {
    pub fn new(number: usize, satellite: usize, pass: perfect_sdr_orbit::Pass) -> Self {
        Self {
            number,
            satellite,
            rise: pass.rise,
            set: pass.set,
            top: pass.top,
            highest: pass.highest,
            azimuths: pass.azimuths,
        }
    }

    /// Whether both are the same pass, perhaps calculated from other orbit data.
    pub fn is_same(&self, other: &Pass) -> bool {
        self.satellite == other.satellite && self.rise < other.set && other.rise < self.set
    }

    pub fn satellite(&self) -> &'static Satellite {
        &SATELLITES[self.satellite]
    }
}

/// What is known about a satellite's place in the sky for the next days.
pub enum Outlook<'a> {
    NoData,
    NoLocation,
    /// It stands still, in view or not.
    Fixed(bool),
    Pass(&'a Pass),
    /// It does not come by within ten days.
    Never,
}

/// The orbits of all satellites, seen from the station.
pub struct Sky {
    /// In the order of [`SATELLITES`], with the time each was loaded.
    orbits: Vec<Option<(Arc<Orbit>, f64)>>,
    home: Option<Location>,
    /// In the order they rise.
    passes: Vec<Pass>,
    count: usize,
    /// Those that somebody chose although they are not in the list, and do not come soon.
    kept: Vec<Pass>,
    /// How many seconds ahead the passes are wanted, and whether that is more than before.
    reach: f64,
    wider: bool,
    /// What a thread is calculating.
    work: Option<Receiver<Found>>,
    calculated: f64,
    download: Option<Download>,
    /// When a download was last tried.
    tried: f64,
    /// When the source said that it was asked too often.
    refused: f64,
    /// Those whose orbit came from [`Self::give`].
    given: HashSet<usize>,
    /// Where new orbits come from, without the satellites.
    pub sources: Wish,
    pub log: Log,
    /// Grows with every download that has ended.
    pub loads: usize,
    /// All files were read, so it is known which satellites need new orbits.
    pub ready: bool,
}

/// Passes with the position of their satellite.
type Found = Vec<(usize, perfect_sdr_orbit::Pass)>;

/// All passes until then, and of a satellite without any the first one within ten days.
fn find_passes(orbits: &[(usize, Arc<Orbit>)], home: &Location, from: f64, to: f64) -> Found {
    let mut all = Vec::new();
    for (satellite, orbit) in orbits {
        let mut found = passes(orbit, home, from, to);
        if found.is_empty() {
            found = passes(orbit, home, from, from + 10.0 * DAY);
            found.truncate(1);
        }
        all.extend(found.into_iter().map(|p| (*satellite, p)));
    }
    all
}

impl Sky {
    /// Starts with what was kept from the last time.
    pub fn new() -> Self {
        let mut sky = Self::with(SATELLITES.iter().map(|s| orbit_data::kept(s.number)));
        sky.sources = Wish::usual(true, true);
        sky.sources.folder = orbit_data::folder().unwrap_or_default();
        sky.log = Log::load(&sky.sources.folder);
        sky
    }

    fn with(orbits: impl Iterator<Item = Option<(Orbit, f64)>>) -> Self {
        Self {
            orbits: orbits.map(|o| o.map(|o| (Arc::new(o.0), o.1))).collect(),
            home: None,
            passes: Vec::new(),
            count: 0,
            kept: Vec::new(),
            reach: DAY,
            wider: false,
            work: None,
            calculated: 0.0,
            download: None,
            tried: 0.0,
            refused: 0.0,
            given: HashSet::new(),
            sources: Wish::default(),
            log: Log::default(),
            loads: 0,
            ready: false,
        }
    }

    /// Makes room for satellites that were added.
    pub fn grow(&mut self) {
        let new = SATELLITES.iter().skip(self.orbits.len());
        let before = self.orbits.len();
        let new = new.map(|s| orbit_data::kept(s.number));
        self.orbits
            .extend(new.map(|o| o.map(|o| (Arc::new(o.0), o.1))));
        if self.orbits.len() > before {
            self.calculated = 0.0;
        }
    }

    /// Takes an orbit from elsewhere, loaded at that time, unless there is a newer one.
    pub fn give(&mut self, satellite: usize, orbit: Orbit, time: f64) {
        if self.orbits[satellite]
            .as_ref()
            .is_none_or(|o| o.0.epoch < orbit.epoch)
        {
            self.orbits[satellite] = Some((Arc::new(orbit), time));
            self.given.insert(satellite);
            self.calculated = 0.0;
        }
    }

    /// Looks for the newest orbits on this device, after something has changed there.
    pub fn renew(&mut self) {
        for (i, satellite) in SATELLITES.iter().enumerate().take(self.orbits.len()) {
            let kept = orbit_data::kept(satellite.number).map(|o| (Arc::new(o.0), o.1));
            let old = self.orbits[i].as_ref().filter(|_| self.given.contains(&i));
            if let Some(old) = old
                && kept.as_ref().is_none_or(|k| k.0.epoch < old.0.epoch)
            {
                continue;
            }
            self.given.remove(&i);
            self.orbits[i] = kept;
        }
        self.calculated = 0.0;
    }

    /// Follows the location and the time. `every` is the age in seconds at which the orbits of the `wanted` satellites
    /// are loaded again. Returns what went wrong with it.
    pub fn follow(
        &mut self,
        now: f64,
        home: Option<Location>,
        wanted: &[usize],
        every: Option<f64>,
    ) -> Option<Result<(), String>> {
        let outcome = self.download.as_ref().and_then(Download::finished);
        let news = outcome.map(|outcome| {
            self.download = None;
            self.loads += 1;
            if outcome.refused {
                self.refused = now;
            }
            self.log = Log::load(&self.sources.folder);
            self.renew();
            // One that is in a file of the person is no problem.
            let missing = SATELLITES
                .iter()
                .zip(&self.orbits)
                .filter(|(s, o)| o.is_none() && outcome.missing.contains(&s.number));
            let missing: Vec<String> = missing.map(|(s, _)| s.number.to_string()).collect();
            match outcome.problems.into_iter().next() {
                Some(problem) => Err(problem),
                None if missing.is_empty() => Ok(()),
                None => Err(format!(
                    "there is none for catalog number {}",
                    missing.join(", ")
                )),
            }
        });
        // After a failure the source is left alone for a while.
        if let Some(every) = every
            && self.ready
            && !(0.0..2.0 * HOUR).contains(&(now - self.tried))
            && (wanted.iter().any(|s| self.age(*s, now) > every)
                || self.lists_due(now).any(|l| self.list_age(l, now) > every))
        {
            self.load_all(now, wanted);
        }
        match self.work.as_ref().map(Receiver::try_recv) {
            Some(Ok(found)) => {
                self.work = None;
                self.take(found);
            }
            Some(Err(TryRecvError::Disconnected)) => self.work = None,
            _ => {}
        }
        let old = !(0.0..600.0).contains(&(now - self.calculated));
        let new = news.is_some() || home != self.home || self.calculated == 0.0;
        if new || old || self.wider {
            self.home = home;
            self.calculate(now, new);
        }
        news
    }

    /// Seconds since the orbit of a satellite was loaded.
    pub fn age(&self, satellite: usize, now: f64) -> f64 {
        if SATELLITES[satellite].is_body() {
            return 0.0;
        }
        let loaded = self.orbits[satellite].as_ref().map(|o| o.1);
        // Somebody who did not have it will not have it a minute later.
        let missing = self.log.missing.get(&SATELLITES[satellite].number);
        let ages = [loaded, missing.copied()]
            .into_iter()
            .flatten()
            .map(|t| now - t);
        // A file from the future says nothing about its age.
        ages.filter(|age| *age >= 0.0).fold(f64::INFINITY, f64::min)
    }

    /// Addresses that can have something newer by now.
    fn lists_due(&self, now: f64) -> impl Iterator<Item = &String> {
        let lists = self.sources.lists.iter();
        lists.filter(move |l| self.log.is_due(l, now))
    }

    fn list_age(&self, address: &str, now: f64) -> f64 {
        let fetch = self.log.sources.get(address);
        let age = fetch.map_or(f64::INFINITY, |f| now - f.time);
        if age < 0.0 { f64::INFINITY } else { age }
    }

    /// Loads the orbits that can be newer by now; there are new ones every two hours at most. Returns whether there
    /// were any.
    pub fn load(&mut self, now: f64, wanted: &[usize]) -> bool {
        self.start(now, wanted, Vec::new())
    }

    /// The same, and the lists that people have added.
    pub fn load_all(&mut self, now: f64, wanted: &[usize]) -> bool {
        let lists = self.lists_due(now).cloned().collect();
        self.start(now, wanted, lists)
    }

    fn start(&mut self, now: f64, wanted: &[usize], lists: Vec<String>) -> bool {
        if self.download.is_some() {
            return true;
        }
        let sources = &self.sources;
        // While CelesTrak refuses, the second source is not asked for everything instead.
        let asks = !self.is_refused(now) && (sources.first.is_some() || sources.second.is_some());
        let due = wanted
            .iter()
            .filter(|s| asks && self.age(**s, now) > 2.0 * HOUR);
        let wish = Wish {
            numbers: due.map(|s| SATELLITES[*s].number).collect(),
            lists,
            ..sources.clone()
        };
        self.download = Download::start(wish);
        if self.download.is_some() {
            self.tried = now;
        }
        self.download.is_some()
    }

    /// Whether the source must be left alone.
    pub fn is_refused(&self, now: f64) -> bool {
        (0.0..2.0 * HOUR).contains(&(now - self.refused))
    }

    pub fn is_loading(&self) -> bool {
        self.download.is_some()
    }

    pub fn home(&self) -> Option<Location> {
        self.home
    }

    /// The date of a satellite's elements, and whether they are too old to trust.
    pub fn epoch(&self, satellite: usize, now: f64) -> Option<(f64, bool)> {
        if SATELLITES[satellite].is_body() {
            return Some((now, false));
        }
        let (orbit, _) = self.orbits[satellite].as_ref()?;
        Some((orbit.epoch, (now - orbit.epoch).abs() > OLD))
    }

    /// How far ahead the passes are wanted. More than a day is calculated beside the window.
    pub fn look_ahead(&mut self, seconds: f64) {
        let reach = seconds.max(DAY);
        self.wider |= reach > self.reach;
        self.reach = reach;
    }

    /// `new` if the passes that are there are wrong and not only a few minutes old.
    fn calculate(&mut self, now: f64, new: bool) {
        self.calculated = now;
        self.wider = false;
        self.work = None;
        let Some(home) = self.home else {
            self.passes.clear();
            return;
        };
        let orbits = self.orbits.iter().enumerate();
        let orbits: Vec<_> = orbits
            .filter_map(|(i, o)| Some((i, o.as_ref()?.0.clone())))
            .collect();
        let (few, far) = (orbits.len() <= FEW, self.reach > DAY);
        if few && (new || !far) {
            self.take(find_passes(&orbits, &home, now, now + DAY));
        }
        if far || !few {
            let (sender, answer) = std::sync::mpsc::channel();
            let until = now + self.reach;
            std::thread::spawn(move || {
                let _ = sender.send(find_passes(&orbits, &home, now, until));
            });
            self.work = Some(answer);
        }
    }

    /// These are the passes from now on. One that was there before keeps its number.
    fn take(&mut self, found: Found) {
        let old = std::mem::take(&mut self.passes);
        for (satellite, pass) in found {
            let mut pass = Pass::new(self.count, satellite, pass);
            let mut known = old.iter().chain(&self.kept);
            // A number is only for one, also if two overlap with what was calculated before.
            let free = |p: &&Pass| self.passes.iter().all(|q| q.number != p.number);
            match known.find(|p| p.is_same(&pass) && free(p)) {
                Some(known) => pass.number = known.number,
                None => self.count += 1,
            }
            self.passes.push(pass);
        }
        let passes = &self.passes;
        self.kept.retain(|k| !passes.iter().any(|p| p.is_same(k)));
        self.passes.sort_by(|a, b| a.rise.total_cmp(&b.rise));
    }

    /// Gives a pass that was calculated elsewhere a number, so that it can be chosen like the others, also if it is weeks
    /// away.
    pub fn keep(&mut self, pass: &Pass) -> usize {
        let mut known = self.passes.iter().chain(&self.kept);
        if let Some(known) = known.find(|p| p.is_same(pass)) {
            return known.number;
        }
        let number = self.count;
        self.count += 1;
        if self.kept.len() >= KEPT {
            self.kept.remove(0);
        }
        self.kept.push(Pass { number, ..*pass });
        number
    }

    /// Moves the passes, so that the first one rises in ten minutes.
    #[cfg(test)]
    pub fn hurry(&mut self, now: f64) {
        // The sun and the moon can have risen hours ago.
        let passes = self.passes.iter().filter(|p| !p.satellite().is_body());
        let first = passes.map(|p| p.rise).fold(f64::INFINITY, f64::min);
        for pass in &mut self.passes {
            pass.rise += now + 600.0 - first;
            pass.top += now + 600.0 - first;
            pass.set += now + 600.0 - first;
        }
    }

    /// The passes that are running or come within a day, or as far as [`Self::look_ahead`] says, and at least one of each satellite if there is one.
    pub fn passes(&self, now: f64) -> impl Iterator<Item = &Pass> {
        self.passes.iter().filter(move |p| p.set > now)
    }

    pub fn pass(&self, number: usize) -> Option<&Pass> {
        let mut all = self.passes.iter().chain(&self.kept);
        all.find(|p| p.number == number)
    }

    pub fn outlook(&self, satellite: usize, now: f64) -> Outlook<'_> {
        let Some((orbit, _)) = &self.orbits[satellite] else {
            return Outlook::NoData;
        };
        if self.home.is_none() {
            return Outlook::NoLocation;
        }
        if orbit.stationary {
            return Outlook::Fixed(self.is_up(satellite, now));
        }
        self.passes(now)
            .find(|p| p.satellite == satellite)
            .map_or(Outlook::Never, Outlook::Pass)
    }

    /// The orbit itself, for longer calculations.
    pub fn orbit(&self, satellite: usize) -> Option<&Orbit> {
        Some(&self.orbits.get(satellite)?.as_ref()?.0)
    }

    /// The same for a thread.
    pub fn shared_orbit(&self, satellite: usize) -> Option<Arc<Orbit>> {
        Some(self.orbits.get(satellite)?.as_ref()?.0.clone())
    }

    pub fn at(&self, satellite: usize, time: f64) -> Option<Position> {
        self.orbits[satellite].as_ref()?.0.at(time)
    }

    /// How it is seen from the station.
    pub fn view(&self, satellite: usize, time: f64) -> Option<View> {
        Some(self.at(satellite, time)?.seen_from(self.home.as_ref()?))
    }

    pub fn is_up(&self, satellite: usize, time: f64) -> bool {
        self.view(satellite, time)
            .is_some_and(|v| v.elevation > 0.0)
    }

    pub fn elevation(&self, satellite: usize, time: f64) -> f64 {
        self.view(satellite, time)
            .map_or(0.0, |v| v.elevation.max(0.0))
    }

    /// The way over the ground, cut where it leaves the map.
    pub fn ground(&self, satellite: usize, from: f64, to: f64) -> Vec<Vec<(f32, f32)>> {
        // Long ways belong to satellites that are far away and slow.
        let step = ((to - from) / 400.0).max(40.0);
        let steps = ((to - from) / step).max(0.0) as usize;
        cut((0..=steps).filter_map(|i| {
            let p = self.at(satellite, from + i as f64 * step)?;
            Some(spot(p.latitude, p.longitude))
        }))
    }

    /// The parts of an orbit before and after now that the map shows, in seconds or as long as they usually are. A
    /// satellite that stands still has none.
    pub fn track(
        &self,
        satellite: usize,
        now: f64,
        before: Option<f64>,
        after: Option<f64>,
    ) -> [Vec<Vec<(f32, f32)>>; 2] {
        match &self.orbits[satellite] {
            Some((orbit, _)) if !orbit.stationary => {
                // More turns of one that needs a day would only lie above each other.
                let turn = orbit.period.min(12.0 * HOUR);
                let (before, after) = (before.unwrap_or(turn * 0.45), after.unwrap_or(turn * 1.5));
                [
                    self.ground(satellite, now - before, now),
                    self.ground(satellite, now, now + after),
                ]
            }
            _ => Default::default(),
        }
    }
}

/// The map: one unit is one degree, 180° west and the north pole are at 0, 0.
pub fn spot(latitude: f64, longitude: f64) -> (f32, f32) {
    ((longitude + 180.0) as f32, (90.0 - latitude) as f32)
}

pub fn cut(points: impl Iterator<Item = (f32, f32)>) -> Vec<Vec<(f32, f32)>> {
    let mut parts: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
    let mut last = None;
    for p in points {
        if last.is_some_and(|x: f32| (p.0 - x).abs() > 180.0) {
            parts.push(Vec::new());
        }
        last = Some(p.0);
        parts.last_mut().expect("at least one part").push(p);
    }
    parts
}

/// The area from which the satellite can be heard.
pub fn footprint(at: &Position) -> Vec<Vec<(f32, f32)>> {
    let radius = (EARTH / (EARTH + at.height)).acos();
    let center = at.latitude.to_radians();
    cut((0..=72).map(|i| {
        let way = (i as f64 * 5.0).to_radians();
        let latitude =
            (center.sin() * radius.cos() + center.cos() * radius.sin() * way.cos()).asin();
        let turn = (way.sin() * radius.sin() * center.cos())
            .atan2(radius.cos() - center.sin() * latitude.sin());
        let longitude = (at.longitude + turn.to_degrees() + 180.0).rem_euclid(360.0) - 180.0;
        spot(latitude.to_degrees(), longitude)
    }))
}

/// The dark half of the earth at a time in seconds since 1970.
pub fn night(time: f64) -> Vec<(f32, f32)> {
    let (tilt, sun) = perfect_sdr_propagation::sun::place(time);
    let edge = if tilt < 0.0 { 0.0 } else { 180.0 };
    let tilt = if tilt.abs() < 0.6 {
        0.6f64.copysign(tilt)
    } else {
        tilt
    }
    .to_radians();
    let mut points = vec![(0.0, edge)];
    points.extend((0..=90).map(|i| {
        let x = i as f64 * 4.0;
        let border = (-(x - 180.0 - sun).to_radians().cos() / tilt.tan())
            .atan()
            .to_degrees();
        (x as f32, (90.0 - border) as f32)
    }));
    points.push((360.0, edge));
    points
}

/// Position in a sky plot: the middle is straight up, the edge at `radius` is the horizon.
pub fn sky(at: &View, radius: f64, center: f64) -> (f32, f32) {
    let r = radius * (90.0 - at.elevation.max(0.0)) / 90.0;
    let (sin, cos) = at.azimuth.to_radians().sin_cos();
    ((center + r * sin) as f32, (center - r * cos) as f32)
}

pub fn compass(azimuth: f64) -> &'static str {
    ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][(azimuth / 45.0).round() as usize % 8]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 24 December 2026, 00:00 UTC.
    const START: f64 = 1_798_070_400.0;

    /// Orbits of the ISS and QO-100 from December 2026; nothing is known of the others.
    fn sky() -> Sky {
        let iss = Orbit::from_tle(
            "ISS",
            "1 25544U 98067A   26357.25255720  .00004839  00000-0  92815-4 0  9994",
            "2 25544  51.6325  84.3206 0006709 158.3556 201.7718 15.49963127601068",
        );
        let qo_100 = Orbit::from_tle(
            "QO-100",
            "1 43700U 18090A   26357.28890353  .00000160  00000-0  00000+0 0  9999",
            "2 43700   0.0156 324.9935 0002578 351.2843 265.3598  1.00270353 29573",
        );
        let known = [iss, qo_100].map(|o| Some((o.expect("a valid TLE"), START)));
        let rest = (2..SATELLITES.len()).map(|_| None);
        Sky::with(known.into_iter().chain(rest))
    }

    #[test]
    fn numbers_of_passes_stay_when_time_goes_on() {
        let mut sky = sky();
        let home = Location::from_grid("JO40");
        assert!(matches!(sky.outlook(2, START), Outlook::NoData));
        assert!(matches!(sky.outlook(0, START), Outlook::NoLocation));
        assert!(sky.follow(START, home, &[], None).is_none());
        let before: Vec<(usize, f64)> = sky.passes(START).map(|p| (p.number, p.set)).collect();
        assert!(before.len() > 4, "{before:?}");

        // In the middle of the second pass the first is over and the others have the same numbers.
        let later = before[1].1 - 200.0;
        sky.follow(later, home, &[], None);
        assert!(sky.pass(before[0].0).is_none());
        for (number, set) in &before[1..] {
            assert!((sky.pass(*number).unwrap().set - set).abs() < 0.2);
        }
        let Outlook::Pass(next) = sky.outlook(0, later) else {
            panic!("no pass");
        };
        assert_eq!(next.number, before[1].0);
        assert!(next.rise < later && sky.is_up(0, later));
    }

    #[test]
    fn looks_days_ahead_beside_the_window() {
        let mut sky = sky();
        let home = Location::from_grid("JO40");
        sky.follow(START, home, &[], None);
        let day: Vec<(usize, f64)> = sky.passes(START).map(|p| (p.number, p.rise)).collect();
        sky.look_ahead(96.0 * HOUR);
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !sky.passes(START).any(|p| p.rise > START + 90.0 * HOUR) {
            assert!(std::time::Instant::now() < limit);
            std::thread::sleep(std::time::Duration::from_millis(5));
            sky.follow(START + 1.0, home, &[], None);
        }
        for (number, rise) in &day {
            assert!((sky.pass(*number).unwrap().rise - rise).abs() < 0.2);
        }
        assert!(sky.passes(START).filter(|p| p.satellite == 0).count() > 20);

        // One that is weeks away can be chosen, and keeps its number when it comes.
        let far = passes(
            sky.orbit(0).unwrap(),
            &home.unwrap(),
            START + 20.0 * DAY,
            START + 21.0 * DAY,
        );
        let far = Pass::new(usize::MAX, 0, far[0]);
        let number = sky.keep(&far);
        assert_eq!(
            (sky.keep(&far), sky.pass(number).unwrap().rise),
            (number, far.rise)
        );
        assert!(sky.passes(START).all(|p| p.number != number));
        sky.look_ahead(0.0);
        sky.follow(START + 20.0 * DAY, home, &[], None);
        assert!(sky.passes(far.rise).any(|p| p.number == number));
        // One that is known has a number already.
        let first = *sky.passes(far.rise).next().unwrap();
        assert_eq!(sky.keep(&Pass { number: 0, ..first }), first.number);
    }

    #[test]
    fn a_satellite_that_stands_still_is_always_or_never_in_view() {
        let mut sky = sky();
        for (grid, seen) in [("JO40", true), ("DM04", false)] {
            sky.follow(START, Location::from_grid(grid), &[], None);
            assert!(matches!(sky.outlook(1, START), Outlook::Fixed(up) if up == seen));
            assert!(sky.passes(START).all(|p| p.satellite == 0));
        }
        assert!(sky.track(1, START, None, None).iter().all(Vec::is_empty));
        assert!(!sky.track(0, START, None, None)[0].is_empty());
    }

    #[test]
    fn finds_the_channel_of_a_frequency() {
        let named = |satellite: &str, mhz| {
            let s = SATELLITES.iter().find(|s| s.name == satellite).unwrap();
            s.channel_at(mhz).map(|i| s.channels[i].name)
        };
        assert_eq!(named("RS-44", 435.612), Some("Transponder"));
        assert_eq!(named("RS-44", 435.605), Some("Beacon"));
        assert_eq!(named("RS-44", 435.7), None);
        assert_eq!(named("QO-100", 10489.9), Some("Transponder"));
        assert_eq!(named("ISS", 145.802), Some("Voice"));
        assert_eq!(named("ISS", 100.0), None);

        let send = |satellite: &str, mhz| {
            let s = SATELLITES.iter().find(|s| s.name == satellite).unwrap();
            s.send_for(mhz).map(|f| (f * 1e4).round() / 1e4)
        };
        // Most transponders turn the band around.
        assert_eq!(send("RS-44", 435.65), Some(145.955));
        assert_eq!(send("QO-100", 10489.8), Some(2400.3));
        assert_eq!(send("SO-50", 436.795), Some(145.85));
        assert_eq!(send("RS-44", 435.605), None);
    }

    #[test]
    fn night_is_dark_at_midnight() {
        // Noon in Greenwich on 21 June 2026: light at the north pole, dark in the south.
        let summer = night(1_782_043_200.0);
        assert_eq!(summer[0].1, 180.0);
        // The border is furthest north at 180° and furthest south at 0°, where it is noon.
        assert!(
            summer[1].1 < 90.0 && summer[46].1 > 90.0,
            "{:?} {:?}",
            summer[1],
            summer[46]
        );
    }
}
