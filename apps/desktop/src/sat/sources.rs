// SPDX-License-Identifier: MPL-2.0

//! Where the orbits come from: own files and addresses beside the usual ones, their age, and the elements themselves.
//!
//! What is on this device is in [`super::shelf`], what loads it in [`crate::orbit_data`], what it looks like in
//! [`super::source_page`].

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use perfect_sdr_orbit::Kepler;

use super::Part;
use super::shelf::{self, Element};
use crate::dialogs::Item;
use crate::files::{self, Folder};
use crate::orbit::SATELLITES;
use crate::orbit_data::{self, Wish, host};
use crate::records::{Ask, FileWish, plural};
use crate::station::{Station, date, now};

/// The page of the settings.
pub const PAGE: &str = "Orbit sources";
pub const CELESTRAK: &str = "Orbits from CelesTrak";
pub const SATNOGS: &str = "Orbits from SatNOGS";
/// All own addresses, with a space between them. Those that are not used begin with [`UNUSED`].
pub const ADDRESSES: &str = "Orbit addresses";
/// Where another one is typed.
pub const NEW: &str = "New orbit address";
pub const FOLDER: &str = "Folder for orbit files";
/// How old the elements of a satellite must be, so that it can go.
pub const OLDER: &str = "Remove when older than";
/// Lines of the page without a control of the same name.
pub const LOADED: &str = "Last download";
pub const LISTS: &str = "Own orbit addresses";
pub const FILES: &str = "Own orbit files";
pub const OLD: &str = "Satellites to remove";
pub const EVERY: &str = "List of all satellites";
pub const USED: &str = "Elements in use";
/// The heading above the elements.
pub const ELEMENTS: &str = "Orbital elements";

const UNUSED: &str = "off:";
const DAYS: [&str; 5] = ["14 days", "30 days", "60 days", "90 days", "180 days"];
const DAY: f64 = 86_400.0;
/// Nothing stays up below this height, in km.
const DOWN: f64 = 100.0;

/// Whole lists that can be added with a click.
pub const READY: [(&str, &str); 7] = [
    (
        "AMSAT",
        "https://orbdata.amsat.org/gpdata/AMSAT-GeneralPerturbations.json",
    ),
    (
        "CelesTrak, amateur",
        "https://celestrak.org/NORAD/elements/gp.php?GROUP=amateur&FORMAT=csv",
    ),
    (
        "CelesTrak, weather",
        "https://celestrak.org/NORAD/elements/gp.php?GROUP=weather&FORMAT=csv",
    ),
    (
        "CelesTrak, stations",
        "https://celestrak.org/NORAD/elements/gp.php?GROUP=stations&FORMAT=csv",
    ),
    (
        "CelesTrak, visual",
        "https://celestrak.org/NORAD/elements/gp.php?GROUP=visual&FORMAT=csv",
    ),
    (
        "CelesTrak, goes",
        "https://celestrak.org/NORAD/elements/gp.php?GROUP=goes&FORMAT=csv",
    ),
    (
        "CelesTrak, active",
        "https://celestrak.org/NORAD/elements/gp.php?GROUP=active&FORMAT=csv",
    ),
];

pub const PART: Part = Part {
    help: &[
        (
            CELESTRAK,
            "The usual source. It is asked only for the satellites in your list, not again within two hours, and is left alone for two hours after an error.",
        ),
        (
            SATNOGS,
            "Helps when CelesTrak does not answer. The names and frequencies of all satellites come from there too.",
        ),
        (
            LOADED,
            "When each source sent something last, and what went wrong since then. Every satellite uses the newest elements, whichever source or file they come from.",
        ),
        (
            LISTS,
            "Lists of orbital elements on the internet, as TLE, CSV or JSON. They are loaded together with the other orbit data. Satellites that the app did not know are then under All satellites.",
        ),
        (
            NEW,
            "An address that begins with http:// or https:// and leads to a file with orbital elements as TLE, CSV or JSON. It must not need a password.",
        ),
        (
            FILES,
            "Orbital elements from anywhere: all files in this folder that end in txt, tle, csv or json are read. Add file copies a file into it. Satellites that the app did not know are then under All satellites.",
        ),
        (
            FOLDER,
            "The folder with your own files of orbital elements. Empty means the folder Orbits in the app's folder in Documents.",
        ),
        (
            OLDER,
            "Satellites whose orbital elements are older than this are offered to be removed. New ones come every few days at least, as long as a satellite is up.",
        ),
        (
            OLD,
            "Favorites that have come down or whose orbital elements are old. Removing them takes them out of your list. They can be added again under All satellites.",
        ),
        (
            EVERY,
            "The names and frequencies of all satellites. The list is loaded again by itself after a week.",
        ),
        (
            USED,
            "What the orbit of the followed satellite is worked out from: the newest elements of all sources and files.",
        ),
        (
            ELEMENTS,
            "The numbers that describe an orbit at one moment, the epoch. Everything about passes and Doppler is worked out from them. The further away the epoch, the less exact it is.",
        ),
    ],
    options: &[(OLDER, "30 days")],
    switches: &[(CELESTRAK, true), (SATNOGS, true)],
    texts: &[(ADDRESSES, ""), (NEW, ""), (FOLDER, "")],
    typed: &[NEW],
    entries: |name| (name == OLDER).then(|| DAYS.to_vec()),
    settings: || {
        vec![(
            PAGE,
            Item::State(Station::sources_words, |_| {
                Some(("Open", Station::open_sources))
            }),
        )]
    },
    functions: &[
        ("Add a file with orbits", PAGE, FILES, |s| {
            s.file_wish = Some(FileWish::OrbitFile)
        }),
        ("Paste orbits", PAGE, FILES, |s| {
            s.file_wish = Some(FileWish::OrbitText)
        }),
        ("Choose the folder for orbit files", PAGE, FOLDER, |s| {
            s.file_wish = Some(FileWish::OrbitFolder)
        }),
        (
            "Open the folder for orbit files",
            PAGE,
            FOLDER,
            Station::open_orbit_folder,
        ),
        (
            "Read the orbit files again",
            PAGE,
            FILES,
            Station::reload_orbit_files,
        ),
        ("Add an address with orbits", PAGE, NEW, |s| {
            s.open_sources();
            s.edit(NEW);
        }),
        ("Remove old satellites", PAGE, OLD, Station::ask_remove_old),
        (
            "Load the list of all satellites again",
            PAGE,
            EVERY,
            Station::reload_catalog,
        ),
        (
            "Show the orbital elements",
            PAGE,
            ELEMENTS,
            Station::open_elements,
        ),
    ],
    follow: |s, now| s.follow_sources(now),
};

/// What is said about the settings, below their names.
pub const ABOUT: &[(&str, &str)] = &[
    (
        CELESTRAK,
        "The usual source, asked only for your satellites.",
    ),
    (SATNOGS, "Helps when CelesTrak does not answer."),
    (
        LISTS,
        "Whole lists as TLE, CSV or JSON. The newest elements count.",
    ),
    (
        FILES,
        "The app reads all txt, tle, csv and json files in this folder.",
    ),
    (OLDER, "Counts from the day the elements were made for."),
    (OLD, "Favorites that came down or have old orbit data."),
];

/// Lines of the page.
pub fn items() -> Vec<(&'static str, Item)> {
    vec![
        ("From the internet", Item::Heading),
        ("Orbit data", Item::Options),
        (CELESTRAK, Item::Check),
        (SATNOGS, Item::Check),
        (LOADED, Item::Own(Station::loaded_list)),
        (LISTS, Item::Own(Station::address_list)),
        ("From files", Item::Heading),
        (FILES, Item::Own(Station::orbit_files)),
        ("Clean up", Item::Heading),
        (OLDER, Item::Options),
        (OLD, Item::Own(Station::old_list)),
        ("Followed satellite", Item::Heading),
        (USED, Item::Own(|s, cx| s.sat_elements(s.tracked, cx))),
        ("All satellites", Item::Heading),
        (
            EVERY,
            Item::State(Station::list_words, |_| {
                Some(("Load again", Station::reload_catalog))
            }),
        ),
    ]
}

/// What was read from an own file or an address, for the page.
#[derive(Clone, Debug)]
pub struct Read {
    pub label: String,
    pub path: PathBuf,
    pub own: bool,
    pub time: f64,
    pub count: usize,
    pub problem: Option<String>,
}

impl Read {
    fn new(part: &shelf::Part) -> Self {
        Self {
            label: part.label.clone(),
            path: part.path.clone(),
            own: part.own,
            time: part.time,
            count: part.count,
            problem: part.problem.clone(),
        }
    }
}

/// What the files were read for. If it is different now, they are read again.
#[derive(Clone, PartialEq, Default)]
struct State {
    addresses: String,
    folder: String,
    usual: [bool; 2],
    loads: usize,
    again: usize,
}

#[derive(Default)]
pub struct Sources {
    /// The own files and the lists of the addresses.
    pub parts: Vec<Read>,
    reading: Option<Receiver<Vec<shelf::Part>>>,
    state: Option<State>,
    /// Counts how often the files were changed or shall be read again.
    again: usize,
    /// An address was added, which is loaded as soon as nothing else is.
    asks: bool,
    /// Says what was found after the files are read again.
    tell: bool,
    /// The address that is being changed in the field for a new one.
    pub changing: Option<String>,
    /// The sheet with the orbit data also shows the elements.
    pub elements: bool,
}

/// An own address.
#[derive(Clone, PartialEq, Debug)]
pub struct Address {
    pub address: String,
    pub on: bool,
}

/// What an address is called: a short name if it is known, otherwise the computer it leads to.
pub fn label(address: &str) -> String {
    let known = READY.iter().find(|r| r.1 == address);
    let group = || {
        let rest = address.split_once("GROUP=")?.1;
        let group = rest.split('&').next()?.to_lowercase();
        (host(address) == "celestrak.org").then(|| format!("CelesTrak, {group}"))
    };
    known
        .map(|r| r.0.into())
        .or_else(group)
        .unwrap_or_else(|| host(address).into())
}

/// An address as it is asked, or what is wrong with it.
fn checked(typed: &str) -> Result<String, String> {
    let typed = typed.trim();
    let (scheme, rest) = typed
        .split_once("://")
        .ok_or("An address begins with http:// or https://")?;
    let scheme = scheme.to_lowercase();
    if !["http", "https"].contains(&scheme.as_str()) {
        return Err("An address begins with http:// or https://".into());
    }
    let wrong = |c: char| c.is_whitespace() || c.is_control();
    if host(typed).is_empty() || rest.contains(wrong) {
        return Err("This is no address of a file".into());
    }
    let place = host(typed).to_lowercase();
    let place = place.strip_prefix("www.").unwrap_or(&place);
    if ["celestrak.org", "celestrak.com"].contains(&place) {
        // Old ways to ask are errors there, and too many errors lock this connection out.
        let path = rest.find('/').map_or("", |i| &rest[i..]);
        let parts = path.split('&').map(|part| {
            let (before, name) = part.rsplit_once('?').map_or(("", part), |(b, n)| (b, n));
            match name.to_uppercase().starts_with("FORMAT=") {
                true if before.is_empty() => "FORMAT=csv".into(),
                true => format!("{before}?FORMAT=csv"),
                false => part.to_string(),
            }
        });
        let mut path = parts.collect::<Vec<String>>().join("&");
        if path.contains("gp.php?") && !path.contains("FORMAT=") {
            path.push_str("&FORMAT=csv");
        }
        return Ok(format!("https://celestrak.org{path}"));
    }
    Ok(format!("{scheme}://{rest}"))
}

/// How long ago something was, in words.
pub fn how_long(seconds: f64) -> String {
    match seconds.max(0.0) {
        s if s < 7200.0 => plural((s / 60.0) as usize, "minute"),
        s if s < 2.0 * DAY => plural((s / 3600.0) as usize, "hour"),
        s => plural((s / DAY) as usize, "day"),
    }
}

/// The names of these satellites, for a question.
pub fn names(numbers: &[u64]) -> String {
    let all = SATELLITES.iter().filter(|s| numbers.contains(&s.number));
    all.map(|s| s.name).collect::<Vec<_>>().join(", ")
}

impl Station {
    // Age and source, for everything that shows satellites

    /// Where the orbit of a satellite comes from, such as CelesTrak or the name of a file.
    pub fn orbit_source(&self, satellite: usize) -> String {
        let it = &SATELLITES[satellite];
        if it.is_body() {
            return "Calculated".into();
        }
        match (shelf::source(it.number), self.sky.orbit(satellite)) {
            (_, None) => String::new(),
            (Some(source), _) => source.to_string(),
            (None, Some(_)) => orbit_data::SECOND.into(),
        }
    }

    /// Seconds since the moment the elements of a satellite were made for. The sun and the moon have none.
    pub fn orbit_age(&self, satellite: usize) -> Option<f64> {
        if SATELLITES[satellite].is_body() {
            return None;
        }
        Some(now() - self.sky.orbit(satellite)?.epoch)
    }

    /// The same in words, or nothing.
    pub fn orbit_age_words(&self, satellite: usize) -> String {
        self.orbit_age(satellite).map_or(String::new(), how_long)
    }

    /// Whether the elements of a satellite are too old to trust.
    pub fn has_old_orbit(&self, satellite: usize) -> bool {
        self.sky.epoch(satellite, now()).is_some_and(|e| e.1)
    }

    /// Says that the elements of a satellite are old, if they are.
    pub fn orbit_warning(&self, satellite: usize) -> Option<String> {
        let age = self.orbit_age_words(satellite);
        self.has_old_orbit(satellite)
            .then(|| format!("The orbit data is {age} old. Passes and Doppler can be wrong."))
    }

    /// Favorites, and the followed satellite, whose elements are too old to trust.
    pub fn old_orbits(&self) -> Vec<usize> {
        let mut all = self.satellites_wanted();
        if !all.contains(&self.tracked) {
            all.push(self.tracked);
        }
        all.retain(|i| self.has_old_orbit(*i));
        all
    }

    /// The elements in use for a satellite and the numbers in them.
    pub fn elements(&self, satellite: usize) -> Option<(Element, Kepler)> {
        let kepler = self.sky.orbit(satellite)?.kepler?;
        Some((shelf::used(SATELLITES[satellite].number)?, kepler))
    }

    /// Shows the numbers behind the orbit of the followed satellite.
    pub fn open_elements(&mut self) {
        self.show_sat(super::View::Details);
    }

    pub fn copy_elements(&mut self, satellite: usize) {
        match shelf::used(SATELLITES[satellite].number) {
            Some(element) => self.copy = Some(element.text),
            None => self.say("There is no orbit data yet"),
        }
    }

    // What the thread has read

    fn follow_sources(&mut self, now: f64) {
        let state = |s: &State| {
            s.addresses == self.text(ADDRESSES)
                && s.folder == self.text(FOLDER)
                && s.usual == [self.is_on(CELESTRAK), self.is_on(SATNOGS)]
                && (s.loads, s.again) == (self.sky.loads, self.sat.sources.again)
        };
        if self.sat.sources.reading.is_none() && !self.sat.sources.state.as_ref().is_some_and(state)
        {
            self.read_orbits();
        }
        if self.sat.sources.asks && !self.sky.is_loading() {
            self.sat.sources.asks = false;
            // Only what is due is asked.
            self.sky.load_all(now, &[]);
        }
        let Some(done) = self.sat.sources.reading.as_ref().map(Receiver::try_recv) else {
            return;
        };
        let mut parts = match done {
            Ok(parts) => parts,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => Vec::new(),
        };
        self.sat.sources.reading = None;
        shelf::put(&mut parts);
        self.sat.sources.parts = parts.iter().map(Read::new).collect();
        self.sky.renew();
        self.sky.ready = true;
        self.list_own_satellites();
        if std::mem::take(&mut self.sat.sources.tell) {
            let own = self.sat.sources.parts.iter().filter(|p| p.own);
            let (files, count) = own.fold((0, 0), |(f, c), p| (f + 1, c + p.count));
            self.say(match files {
                0 => "There are no files with orbits in the folder".into(),
                n => format!("{} with {}", plural(n, "file"), plural(count, "satellite")),
            });
        }
    }

    /// Reads all files in a thread.
    fn read_orbits(&mut self) {
        let addresses = self.orbit_addresses();
        let used: Vec<String> = addresses
            .iter()
            .filter(|a| a.on)
            .map(|a| a.address.clone())
            .collect();
        let usual = [self.is_on(CELESTRAK), self.is_on(SATNOGS)];
        self.sat.sources.state = Some(State {
            addresses: self.text(ADDRESSES).into(),
            folder: self.text(FOLDER).into(),
            usual,
            loads: self.sky.loads,
            again: self.sat.sources.again,
        });
        let folder = orbit_data::folder().unwrap_or_default();
        let lists: Vec<_> = used
            .iter()
            .map(|a| (label(a), orbit_data::file_of(&folder, a)))
            .collect();
        self.sky.sources = Wish {
            folder,
            lists: used,
            known: addresses.into_iter().map(|a| a.address).collect(),
            ..Wish::usual(usual[0], usual[1])
        };
        let own = self.orbit_folder();
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(shelf::gather(&own, &lists));
        });
        self.sat.sources.reading = Some(result);
    }

    pub fn is_reading_orbits(&self) -> bool {
        self.sat.sources.reading.is_some()
    }

    // Addresses

    pub fn orbit_addresses(&self) -> Vec<Address> {
        let mut all: Vec<Address> = Vec::new();
        for word in self.text(ADDRESSES).split_whitespace() {
            let (address, on) = match word.strip_prefix(UNUSED) {
                Some(address) => (address, false),
                None => (word, true),
            };
            if let Ok(address) = checked(address)
                && all.iter().all(|a| a.address != address)
            {
                all.push(Address { address, on });
            }
        }
        all
    }

    fn set_orbit_addresses(&mut self, all: &[Address]) {
        let word = |a: &Address| match a.on {
            true => a.address.clone(),
            false => format!("{UNUSED}{}", a.address),
        };
        let text = all.iter().map(word).collect::<Vec<_>>().join(" ");
        self.texts.insert(ADDRESSES, text);
        self.unsaved = true;
    }

    /// Adds an address, or puts it in the place of another one, and loads it.
    pub fn add_orbit_address(
        &mut self,
        typed: &str,
        instead: Option<&str>,
    ) -> Result<String, String> {
        let address = checked(typed)?;
        let mut all = self.orbit_addresses();
        let place = instead.and_then(|old| all.iter().position(|a| a.address == old));
        let same = all.iter().position(|a| a.address == address);
        if same.is_some() && same != place {
            return Err("This address is in the list already".into());
        }
        let new = Address { address, on: true };
        let name = label(&new.address);
        match place {
            Some(place) => all[place] = new,
            None => all.push(new),
        }
        self.set_orbit_addresses(&all);
        self.sat.sources.asks = true;
        Ok(format!("{name} is in the list"))
    }

    /// The same with what was typed.
    pub fn add_typed_orbit_address(&mut self) {
        let typed = self.text(NEW).to_string();
        let old = self.sat.sources.changing.clone();
        let result = self.add_orbit_address(&typed, old.as_deref());
        if self.tell(result) {
            self.sat.sources.changing = None;
            self.texts.insert(NEW, String::new());
        }
    }

    pub fn change_orbit_address(&mut self, address: &str) {
        self.texts.insert(NEW, address.into());
        self.sat.sources.changing = Some(address.into());
        self.edit(NEW);
    }

    pub fn remove_orbit_address(&mut self, address: &str) -> Result<String, String> {
        let mut all = self.orbit_addresses();
        let count = all.len();
        all.retain(|a| a.address != address);
        if all.len() == count {
            return Err("There is no such address in the list".into());
        }
        if self.sat.sources.changing.as_deref() == Some(address) {
            self.sat.sources.changing = None;
            self.texts.insert(NEW, String::new());
        }
        self.set_orbit_addresses(&all);
        Ok(format!("{} is out of the list", label(address)))
    }

    pub fn use_orbit_address(&mut self, address: &str, on: bool) -> Result<(), String> {
        let mut all = self.orbit_addresses();
        let it = all.iter_mut().find(|a| a.address == address);
        it.ok_or("There is no such address in the list")?.on = on;
        self.set_orbit_addresses(&all);
        self.sat.sources.asks |= on;
        Ok(())
    }

    // Files

    /// Where the own files are.
    pub fn orbit_folder(&self) -> PathBuf {
        match self.text(FOLDER).trim() {
            "" => files::folder(Folder::Documents)
                .unwrap_or_default()
                .join("Orbits"),
            path => path.into(),
        }
    }

    pub fn use_orbit_folder(&mut self, path: &Path) {
        self.texts
            .insert(FOLDER, path.to_string_lossy().into_owned());
        self.unsaved = true;
        self.sat.sources.tell = true;
    }

    pub fn open_orbit_folder(&mut self) {
        let folder = self.orbit_folder();
        match std::fs::create_dir_all(&folder) {
            Ok(()) => self.transceiver.open_folder = Some(folder),
            Err(e) => self.say(format!("{}: {e}", folder.display())),
        }
    }

    pub fn reload_orbit_files(&mut self) {
        self.sat.sources.again += 1;
        self.sat.sources.tell = true;
    }

    /// Copies a file into the folder, so that it is read from now on.
    pub fn add_orbit_file(&mut self, path: &Path) -> Result<String, String> {
        let text = shelf::text_of(path)?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let ending = path.extension().unwrap_or_default().to_string_lossy();
        let ending = match ending.to_lowercase().as_str() {
            known @ ("tle" | "csv" | "json") => known.to_string(),
            _ => "txt".into(),
        };
        self.keep_orbits(&text, &name, &ending)
    }

    /// Keeps elements that somebody has pasted as a file.
    pub fn add_orbit_text(&mut self, text: &str) -> Result<String, String> {
        self.keep_orbits(text, &format!("Pasted {}", date()), "txt")
    }

    fn keep_orbits(&mut self, text: &str, name: &str, ending: &str) -> Result<String, String> {
        let found = shelf::read(text);
        if found.is_empty() {
            return Err(
                "There are no orbital elements in it. They come as TLE, CSV or JSON".into(),
            );
        }
        let folder = self.orbit_folder();
        let failed = |e: std::io::Error| format!("{}: {e}", folder.display());
        std::fs::create_dir_all(&folder).map_err(failed)?;
        let same = |path: &PathBuf| shelf::text_of(path).is_ok_and(|t| t == text);
        if shelf::files(&folder).iter().any(same) {
            self.sat.sources.again += 1;
            return Err("This is in the folder already".into());
        }
        let path = files::free(&folder, &files::clean(name), ending);
        std::fs::write(&path, text).map_err(failed)?;
        self.sat.sources.again += 1;
        let mut numbers: Vec<u64> = found.iter().map(|s| s.orbit.number).collect();
        numbers.sort_unstable();
        numbers.dedup();
        let count = plural(numbers.len(), "satellite");
        let new = numbers
            .iter()
            .filter(|n| SATELLITES.iter().all(|s| s.number != **n));
        Ok(match new.count() {
            0 => format!("{count} read"),
            _ => format!("{count} read. New ones are under All satellites"),
        })
    }

    pub fn remove_orbit_file(&mut self, path: &Path) -> Result<String, String> {
        // Only what is shown can be deleted.
        let known = self
            .sat
            .sources
            .parts
            .iter()
            .any(|p| p.own && p.path == path);
        if !known {
            return Err("There is no such file in the folder".into());
        }
        std::fs::remove_file(path).map_err(|e| e.to_string())?;
        self.sat.sources.again += 1;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Ok(format!("{name} is deleted"))
    }

    // Old ones

    /// The favorites that can go, and why.
    pub fn old_satellites(&self) -> Vec<(usize, String)> {
        let now = now();
        let days = self.option(OLDER).split(' ').next().unwrap_or_default();
        let days: f64 = days.parse().unwrap_or(30.0);
        let why = |i: usize| {
            let satellite = &SATELLITES[i];
            if satellite.is_body() || !self.has_satellite(i) {
                return None;
            }
            if self.catalog.gone.contains(&satellite.number) {
                return Some("It has come down".to_string());
            }
            let Some(orbit) = self.sky.orbit(i) else {
                let missing = self.sky.log.missing.contains_key(&satellite.number);
                return missing.then(|| "No source has orbit data of it".into());
            };
            let falls = orbit.kepler.is_some_and(|k| k.motion > 11.0);
            if falls && orbit.at(now).is_none_or(|p| p.height < DOWN) {
                return Some("It has come down".into());
            }
            let age = now - orbit.epoch;
            (age > days * DAY).then(|| format!("Orbit data {} old", how_long(age)))
        };
        let all = (0..SATELLITES.len()).filter_map(|i| Some((i, why(i)?)));
        all.collect()
    }

    /// Without new downloads all satellites look old one day.
    pub fn was_loaded_lately(&self) -> bool {
        let now = now();
        let lately = |time: f64| (0.0..7.0 * DAY).contains(&(now - time));
        self.sky.log.sources.values().any(|f| lately(f.time))
    }

    /// Asks before it takes them out.
    pub fn ask_remove_old(&mut self) {
        let old = self.old_satellites();
        match old.is_empty() {
            true => self.say("There are no old satellites in your list"),
            false => self.ask(Ask::RemoveSatellites(
                old.iter().map(|o| SATELLITES[o.0].number).collect(),
            )),
        }
    }

    pub fn remove_satellites(&mut self, numbers: &[u64]) -> Result<String, String> {
        let mut gone = 0;
        for i in 0..SATELLITES.len() {
            let number = SATELLITES[i].number;
            if numbers.contains(&number) && self.has_satellite(i) {
                self.star(i);
                gone += 1;
                if let Some(folder) = orbit_data::folder() {
                    let _ = std::fs::remove_file(folder.join(format!("{number}.csv")));
                }
            }
        }
        self.sky.renew();
        match gone {
            0 => Err("These satellites are not in your list".into()),
            n => Ok(format!("{} removed from your list", plural(n, "satellite"))),
        }
    }

    // In words

    pub fn open_sources(&mut self) {
        self.tablet.sheet = None;
        self.open_settings(PAGE);
    }

    /// Date and time as on the Satellites screen.
    pub fn orbit_time(&self, time: f64) -> String {
        format!(
            "{} {} {}",
            self.sat_date(time),
            self.sat_minute(time),
            self.sat_zone()
        )
    }

    /// When a source sent something last. The name is an address or one of the two usual ones.
    pub fn loaded_words(&self, name: &str) -> String {
        match self.sky.log.sources.get(name) {
            Some(f) if f.time > 0.0 => {
                format!(
                    "{}, {}",
                    plural(f.count, "satellite"),
                    self.orbit_time(f.time)
                )
            }
            _ => "Not loaded yet".into(),
        }
    }

    /// The last download of all, for a single line.
    pub fn last_download(&self) -> String {
        let times = self.sky.log.sources.values().map(|f| f.time);
        match times.fold(0.0, f64::max) {
            0.0 => "Nothing was loaded yet".into(),
            time => format!("Loaded {}", self.orbit_time(time)),
        }
    }

    /// Everything that went wrong with the sources in use, with the name of each.
    pub fn source_problems(&self) -> Vec<(String, String)> {
        let sources = &self.sky.sources;
        let usual = [
            (orbit_data::FIRST, sources.first.is_some()),
            (orbit_data::SECOND, sources.second.is_some()),
        ];
        let usual = usual.into_iter().filter(|u| u.1).map(|u| u.0.to_string());
        let all = usual.chain(sources.lists.iter().cloned());
        all.filter_map(|name| {
            let problem = self.sky.log.sources.get(&name)?.problem.clone()?;
            let label = match name.contains("://") {
                true => label(&name),
                false => name,
            };
            Some((label, problem))
        })
        .collect()
    }

    fn sources_words(&self) -> String {
        let lists = self.orbit_addresses().len();
        let files = self.sat.sources.parts.iter().filter(|p| p.own).count();
        format!(
            "{}, {}",
            plural(lists, "own list"),
            plural(files, "own file")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_addresses() {
        assert_eq!(checked(" HTTP://a.b/c.txt ").unwrap(), "http://a.b/c.txt");
        for wrong in [
            "",
            "a.b/c.txt",
            "ftp://a.b/c",
            "https://",
            "http://a b/c",
            "file:///etc/passwd",
        ] {
            assert!(checked(wrong).is_err(), "{wrong}");
        }
        // Old ways to ask CelesTrak.
        for old in [
            "http://www.celestrak.com/NORAD/elements/gp.php?GROUP=goes&FORMAT=tle",
            "https://celestrak.org/NORAD/elements/gp.php?GROUP=goes&format=JSON",
            "celestrak.org/NORAD/elements/gp.php?GROUP=goes"
                .replace("cel", "http://cel")
                .as_str(),
        ] {
            assert_eq!(checked(old).unwrap(), READY[5].1);
        }
        for (name, address) in READY {
            assert_eq!(
                (checked(address).unwrap().as_str(), label(address)),
                (address, name.into())
            );
        }
        assert_eq!(label("http://example.org:81/x.txt"), "example.org:81");
        assert_eq!(
            label("https://celestrak.org/NORAD/elements/gp.php?GROUP=science&FORMAT=csv"),
            "CelesTrak, science"
        );
    }

    #[test]
    fn tells_how_long_ago_it_was() {
        assert_eq!(how_long(-5.0), "0 minutes");
        assert_eq!(how_long(7300.0), "2 hours");
        assert_eq!(how_long(20.4 * DAY), "20 days");
    }
}
