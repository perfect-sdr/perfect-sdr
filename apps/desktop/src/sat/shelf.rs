// SPDX-License-Identifier: MPL-2.0

//! All orbital elements that are on this device: those loaded for each satellite, those of whole lists from the internet,
//! and those of own files. Of each satellite the newest ones count, wherever they come from.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::UNIX_EPOCH;

use perfect_sdr_orbit::{Orbit, Source};
use serde_json::Value;

use crate::orbit_data;

/// Files with other endings are left alone.
const ENDINGS: [&str; 4] = ["txt", "tle", "csv", "json"];
/// More files are not read, in case somebody chooses a folder with everything in it.
const FILES: usize = 300;
const LARGEST: u64 = 20 << 20;

/// The elements of one satellite.
#[derive(Clone, Debug)]
pub struct Element {
    pub number: u64,
    pub name: String,
    pub epoch: f64,
    pub stationary: bool,
    /// The lines as they arrived.
    pub text: String,
    /// Such as CelesTrak, or the name of a file.
    pub source: Rc<str>,
    /// When they were loaded, or when the file was written, in seconds since 1970.
    pub time: f64,
}

/// What a thread has read of one satellite.
pub struct Found {
    number: u64,
    name: String,
    epoch: f64,
    stationary: bool,
    text: String,
}

/// A file with elements, an own one or that of an address.
pub struct Part {
    /// What people see as the source.
    pub label: String,
    pub path: PathBuf,
    /// Whether it is a file of the person.
    pub own: bool,
    pub time: f64,
    pub count: usize,
    /// Those that are newer than in the parts before.
    found: Vec<Found>,
    /// Why nothing was read.
    pub problem: Option<String>,
}

#[derive(Default)]
struct Shelf {
    /// The newest elements of files and addresses, and when an address had any for this satellite.
    lists: HashMap<u64, Element>,
    online: HashMap<u64, f64>,
    /// Those that came with the list of all satellites.
    database: HashMap<u64, Element>,
    /// What is in use for each satellite the app knows.
    used: HashMap<u64, Element>,
}

thread_local! {
    static SHELF: RefCell<Shelf> = RefCell::default();
}

/// Reads elements in all forms that are known: TLE, a table, or the same as JSON.
pub fn read(text: &str) -> Vec<Source> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    match text.starts_with('[') {
        true => table(text).map_or(Vec::new(), |t| Orbit::from_text(&t)),
        false => Orbit::from_text(text),
    }
}

/// A list in JSON as a table.
fn table(text: &str) -> Option<String> {
    const COLUMNS: [&str; 14] = [
        "OBJECT_NAME",
        "OBJECT_ID",
        "EPOCH",
        "MEAN_MOTION",
        "ECCENTRICITY",
        "INCLINATION",
        "RA_OF_ASC_NODE",
        "ARG_OF_PERICENTER",
        "MEAN_ANOMALY",
        "NORAD_CAT_ID",
        "REV_AT_EPOCH",
        "BSTAR",
        "MEAN_MOTION_DOT",
        "MEAN_MOTION_DDOT",
    ];
    let all: Vec<Value> = serde_json::from_str(text).ok()?;
    let mut table = COLUMNS.join(",");
    for one in all {
        let cell = |name: &&str| {
            // AMSAT also has the name that hams use.
            let own = (*name == "OBJECT_NAME").then(|| &one["AMSAT_NAME"]);
            let value = own.filter(|o| o.is_string()).unwrap_or(&one[*name]);
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                _ => String::new(),
            };
            let text = text.replace(|c: char| c == '"' || c.is_control(), " ");
            match text.contains(',') {
                true => format!("\"{text}\""),
                false => text,
            }
        };
        table.push('\n');
        table.push_str(&COLUMNS.iter().map(cell).collect::<Vec<_>>().join(","));
    }
    Some(table)
}

/// The files with elements in a folder.
pub fn files(folder: &Path) -> Vec<PathBuf> {
    let known = |path: &PathBuf| {
        let ending = path.extension().unwrap_or_default().to_string_lossy();
        ENDINGS.contains(&ending.to_lowercase().as_str()) && path.is_file()
    };
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut all: Vec<PathBuf> = all.map(|f| f.path()).filter(known).collect();
    all.sort();
    all.truncate(FILES);
    all
}

/// The text of a file that can have elements in it.
pub fn text_of(path: &Path) -> Result<String, String> {
    let size = path.metadata().map_err(|e| e.to_string())?.len();
    if size > LARGEST {
        return Err("The file is too large".into());
    }
    // Old programs write names in other ways than UTF-8. The elements themselves are plain.
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads the own files and those of the addresses, given with their labels. This can take a moment.
pub fn gather(own: &Path, addresses: &[(String, PathBuf)]) -> Vec<Part> {
    let label = |path: &PathBuf| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into()
    };
    let mut parts: Vec<(String, PathBuf, bool)> = Vec::new();
    for (label, path) in addresses {
        // One that was never loaded has none.
        if path.is_file() {
            parts.push((label.clone(), path.clone(), false));
        }
    }
    parts.extend(files(own).into_iter().map(|p| (label(&p), p, true)));
    let mut newest: HashMap<u64, f64> = HashMap::new();
    let all = parts.into_iter().map(|(label, path, own)| {
        let changed = path.metadata().and_then(|m| m.modified()).ok();
        let time = changed.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        let (sources, mut problem) = match text_of(&path) {
            Ok(text) => (read(&text), None),
            Err(e) => (Vec::new(), Some(e)),
        };
        if sources.is_empty() && problem.is_none() {
            problem = Some("There is no orbit data in it".into());
        }
        let numbers: HashSet<u64> = sources.iter().map(|s| s.orbit.number).collect();
        let mut found = Vec::new();
        for Source { orbit, text } in sources {
            let before = newest.entry(orbit.number).or_insert(f64::NEG_INFINITY);
            // An address also tells that it has this satellite, if it has nothing newer.
            if orbit.epoch > *before || !own {
                *before = before.max(orbit.epoch);
                found.push(Found {
                    number: orbit.number,
                    epoch: orbit.epoch,
                    stationary: orbit.stationary,
                    name: orbit.name,
                    text,
                });
            }
        }
        Part {
            label,
            path,
            own,
            time: time.map_or(0.0, |t| t.as_secs_f64()),
            count: numbers.len(),
            found,
            problem,
        }
    });
    all.collect()
}

/// Uses what was read instead of what was there before.
pub fn put(parts: &mut [Part]) {
    let mut lists: HashMap<u64, Element> = HashMap::new();
    let mut online: HashMap<u64, f64> = HashMap::new();
    for part in parts {
        let source: Rc<str> = part.label.as_str().into();
        for one in std::mem::take(&mut part.found) {
            if !part.own {
                let time = online.entry(one.number).or_default();
                *time = time.max(part.time);
            }
            if lists.get(&one.number).is_none_or(|e| e.epoch < one.epoch) {
                lists.insert(
                    one.number,
                    Element {
                        number: one.number,
                        name: one.name,
                        epoch: one.epoch,
                        stationary: one.stationary,
                        text: one.text,
                        source: source.clone(),
                        time: part.time,
                    },
                );
            }
        }
    }
    SHELF.with_borrow_mut(|s| (s.lists, s.online) = (lists, online));
}

/// Takes the elements that came with the list of all satellites, loaded at that time.
pub fn put_database(lines: impl Iterator<Item = [String; 3]>, time: f64) {
    let source: Rc<str> = "SatNOGS".into();
    let element = |[name, first, second]: [String; 3]| {
        let orbit = Orbit::from_tle(&name, &first, &second)?;
        let element = Element {
            number: orbit.number,
            epoch: orbit.epoch,
            stationary: orbit.stationary,
            text: format!("{name}\n{first}\n{second}"),
            name,
            source: source.clone(),
            time,
        };
        Some((orbit.number, element))
    };
    let all = lines.filter_map(element).collect();
    SHELF.with_borrow_mut(|s| s.database = all);
}

/// Every satellite in the files and at the addresses.
pub fn lists() -> Vec<Element> {
    SHELF.with_borrow(|s| s.lists.values().cloned().collect())
}

/// Finds the newest elements of a satellite, and when somebody on the internet was last asked for them.
pub fn newest(folder: &Path, number: u64) -> Option<(Orbit, f64)> {
    let loaded = loaded(folder, number);
    SHELF.with_borrow_mut(|s| {
        let time = [
            loaded.as_ref().map(|e| e.time),
            s.database.get(&number).map(|e| e.time),
            s.online.get(&number).copied(),
        ];
        let time = time.into_iter().flatten().fold(0.0, f64::max);
        let all = [s.database.get(&number), s.lists.get(&number)];
        let all = all.into_iter().flatten().cloned().chain(loaded);
        let best = all.max_by(|a, b| a.epoch.total_cmp(&b.epoch));
        let orbit = best
            .as_ref()
            .and_then(|b| read(&b.text).into_iter().find(|o| o.orbit.number == number));
        match best {
            Some(best) => _ = s.used.insert(number, best),
            None => _ = s.used.remove(&number),
        }
        Some((orbit?.orbit, time))
    })
}

/// What was loaded for one satellite alone.
fn loaded(folder: &Path, number: u64) -> Option<Element> {
    let path = folder.join(format!("{number}.csv"));
    let text = std::fs::read_to_string(&path).ok()?;
    let changed = path.metadata().ok()?.modified().ok()?;
    let found = orbit_data::pick(&text, number)?;
    // CelesTrak sends a table, SatNOGS lines.
    let source = match text.contains("NORAD_CAT_ID") {
        true => orbit_data::FIRST,
        false => orbit_data::SECOND,
    };
    Some(Element {
        number,
        epoch: found.orbit.epoch,
        stationary: found.orbit.stationary,
        name: found.orbit.name,
        text: found.text,
        source: source.into(),
        time: changed.duration_since(UNIX_EPOCH).ok()?.as_secs_f64(),
    })
}

/// The elements in use for a satellite that the app knows.
pub fn used(number: u64) -> Option<Element> {
    SHELF.with_borrow(|s| s.used.get(&number).cloned())
}

/// Where they come from.
pub fn source(number: u64) -> Option<Rc<str>> {
    SHELF.with_borrow(|s| Some(s.used.get(&number)?.source.clone()))
}

/// What a satellite is called in the files, and whether it stands still.
pub fn listed(number: u64) -> Option<Element> {
    SHELF.with_borrow(|s| s.lists.get(&number).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLDER: &str = "ISS\n1 25544U 98067A   26357.25255720  .00004839  00000-0  92815-4 0  9994\n\
        2 25544  51.6325  84.3206 0006709 158.3556 201.7718 15.49963127601068\n";

    fn json(number: u64, day: u32) -> String {
        format!(
            r#"[{{"AMSAT_NAME": "Test, one", "OBJECT_NAME": "X", "EPOCH": "2026-12-{day}T03:20:26.942688",
            "MEAN_MOTION": 14.5, "ECCENTRICITY": "0.001", "INCLINATION": 97.5, "RA_OF_ASC_NODE": 1,
            "ARG_OF_PERICENTER": 2, "MEAN_ANOMALY": 3, "NORAD_CAT_ID": {number}, "BSTAR": 1e-05,
            "MEAN_MOTION_DOT": 1.5e-06, "MEAN_MOTION_DDOT": 0}}]"#
        )
    }

    #[test]
    fn reads_json_as_amsat_sends_it() {
        let all = read(&json(100_500, 26));
        assert_eq!(all.len(), 1);
        let orbit = &all[0].orbit;
        assert_eq!((orbit.number, orbit.name.as_str()), (100_500, "Test, one"));
        assert_eq!(orbit.kepler.unwrap().drag, 1e-5);
        assert!(read("[1, 2").is_empty() && read("[1, {}]").is_empty());
    }

    #[test]
    fn the_newest_elements_count_wherever_they_are() {
        let folder = std::env::temp_dir().join(format!("perfect-sdr-shelf-{}", std::process::id()));
        let own = folder.join("own");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&own).unwrap();
        let web = folder.join("web.txt");
        std::fs::write(&web, json(25_544, 26)).unwrap();
        std::fs::write(own.join("Old.TLE"), OLDER).unwrap();
        std::fs::write(own.join("empty.txt"), "nothing").unwrap();
        std::fs::write(own.join("notes.md"), OLDER).unwrap();
        std::fs::write(folder.join("25544.csv"), OLDER).unwrap();

        let never = folder.join("never");
        let addresses = [("A page".to_string(), web), ("Never".into(), never)];
        let mut parts = gather(&own, &addresses);
        let labels: Vec<_> = parts.iter().map(|p| (p.label.as_str(), p.count)).collect();
        assert_eq!(labels, [("A page", 1), ("Old.TLE", 1), ("empty.txt", 0)]);
        assert!(parts[2].problem.is_some());
        put(&mut parts);
        let (orbit, asked) = newest(&folder, 25_544).unwrap();
        assert!(asked > 0.0);
        assert_eq!(orbit.name, "Test, one");
        assert_eq!(&*source(25_544).unwrap(), "A page");

        // Without the address the others are left, and both say the same.
        put(&mut gather(&own, &[]));
        assert_eq!(newest(&folder, 25_544).unwrap().0.name, "ISS");
        std::fs::remove_file(folder.join("25544.csv")).unwrap();
        // A file says nothing about when the internet was asked.
        assert_eq!(newest(&folder, 25_544).unwrap().1, 0.0);
        assert_eq!(&*source(25_544).unwrap(), "Old.TLE");
        put(&mut []);
        assert!(newest(&folder, 25_544).is_none() && used(25_544).is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
