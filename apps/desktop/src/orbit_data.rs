// SPDX-License-Identifier: MPL-2.0

//! Loads the orbital elements of satellites and keeps them for the time without internet.
//!
//! They come from CelesTrak, whose rules (https://celestrak.org/usage-policy.php) this follows: only what is needed, as
//! compressed CSV, not again within two hours, and no more requests after an error. Nothing about the user is sent.
//!
//! CelesTrak does not answer every connection. Then they come from the database of SatNOGS (https://db.satnogs.org), as TLE.
//!
//! People can add addresses with whole lists. The same rules hold for all of them, for each computer that is asked. What
//! was asked when, and what came of it, is in a file of its own, so that a new start of the app forgets nothing.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use perfect_sdr_orbit::{Orbit, Source};
use perfect_sdr_orbit_data as data;
use serde_json::{Value, json};

pub use data::{REFUSED, keep};

use crate::config;
use crate::orbit::{MOON, SUN};
use crate::sat::shelf;

/// What the two usual sources are called.
pub const FIRST: &str = "CelesTrak";
pub const SECOND: &str = "SatNOGS";
const FIRST_ADDRESS: &str = "https://celestrak.org/NORAD/elements/gp.php";
const SECOND_ADDRESS: &str = "https://db.satnogs.org/api/tle/";
const HOUR: f64 = 3600.0;
/// How long a source is left alone after an error.
const PAUSE: f64 = 2.0 * HOUR;
/// The same if nobody answered at all, for others than CelesTrak. Often this device was just without internet.
const SHORT_PAUSE: f64 = 300.0;
const LOG: &str = "sources.json";
/// Files of addresses that are not in the list any more are kept for a day, in case they come back.
const DAY: f64 = 24.0 * HOUR;

pub fn folder() -> Option<PathBuf> {
    Some(config::folder()?.join(data::FOLDER))
}

/// The newest orbit of a satellite that is on this device, and when the internet was last asked for it, in seconds since
/// 1970.
pub fn kept(number: u64) -> Option<(Orbit, f64)> {
    match number {
        SUN => return Some((Orbit::sun(), 0.0)),
        MOON => return Some((Orbit::moon(), 0.0)),
        _ => {}
    }
    shelf::newest(&folder()?, number)
}

/// Finds a satellite in a table of CelesTrak or in the three lines of a TLE.
pub fn pick(text: &str, number: u64) -> Option<Source> {
    let mut all = Orbit::from_text(text).into_iter();
    all.find(|s| s.orbit.number == number)
}

/// The lines of a TLE in an answer of SatNOGS, which is empty for a satellite it does not know.
fn lines(answer: &str) -> Option<String> {
    let all: Value = serde_json::from_str(answer).ok()?;
    let line = |name: &str| all.get(0)?.get(name)?.as_str();
    let name = line("tle0")?;
    let name = name.strip_prefix("0 ").unwrap_or(name);
    Some(format!("{name}\n{}\n{}", line("tle1")?, line("tle2")?))
}

/// The computer that an address leads to, with its port.
pub fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |a| a.1);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    rest[..end].rsplit('@').next().unwrap_or_default()
}

/// How long a source has nothing newer after a download, in seconds.
fn least(address: &str) -> f64 {
    match host(address).ends_with("amsat.org") {
        // They write new files twice a day and ask not to come more often.
        true => 10.0 * HOUR,
        false => 2.0 * HOUR,
    }
}

/// Where the list of an address is kept.
pub fn file_of(folder: &Path, address: &str) -> PathBuf {
    // FNV-1a, which stays the same in every version of the app.
    let mix = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    let hash = address.bytes().fold(0xcbf2_9ce4_8422_2325, mix);
    folder.join(format!("list-{hash:016x}.txt"))
}

/// What came of asking a source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fetch {
    /// When something arrived last, in seconds since 1970; 0 for never.
    pub time: f64,
    /// When it was asked last.
    pub tried: f64,
    /// Satellites in the last answer.
    pub count: usize,
    pub problem: Option<String>,
    /// How long it is left alone after the problem.
    pause: f64,
    host: String,
}

/// What was asked when.
#[derive(Clone, Debug, Default)]
pub struct Log {
    /// By address; the two usual sources by their names.
    pub sources: BTreeMap<String, Fetch>,
    /// Satellites that no source had, and when that was.
    pub missing: BTreeMap<u64, f64>,
}

impl Log {
    pub fn load(folder: &Path) -> Self {
        let text = std::fs::read_to_string(folder.join(LOG)).unwrap_or_default();
        let all: Value = serde_json::from_str(&text).unwrap_or_default();
        let sources = all["sources"].as_object().into_iter().flatten();
        let sources = sources.map(|(name, it)| {
            let number = |key: &str| it[key].as_f64().unwrap_or_default();
            let fetch = Fetch {
                time: number("time"),
                tried: number("tried"),
                count: it["count"].as_u64().unwrap_or_default() as usize,
                problem: it["problem"].as_str().map(String::from),
                pause: number("pause"),
                host: it["host"].as_str().unwrap_or_default().into(),
            };
            (name.clone(), fetch)
        });
        let missing = all["missing"].as_object().into_iter().flatten();
        Self {
            sources: sources.collect(),
            missing: missing
                .filter_map(|(n, t)| Some((n.parse().ok()?, t.as_f64()?)))
                .collect(),
        }
    }

    fn save(&self, folder: &Path) -> Result<(), String> {
        let sources: serde_json::Map<String, Value> = self
            .sources
            .iter()
            .map(|(name, f)| {
                let fetch = json!({
                    "time": f.time, "tried": f.tried, "count": f.count, "problem": f.problem, "pause": f.pause,
                    "host": f.host,
                });
                (name.clone(), fetch)
            })
            .collect();
        let missing = self.missing.iter().map(|(n, t)| (n.to_string(), json!(t)));
        let missing: serde_json::Map<String, Value> = missing.collect();
        let all = json!({"sources": sources, "missing": missing});
        keep(folder, LOG, &all.to_string())
    }

    /// Whether the computer behind an address must be left alone because of an error.
    pub fn is_paused(&self, address: &str, now: f64) -> bool {
        let host = host(address);
        let waits = |f: &Fetch| f.problem.is_some() && (0.0..f.pause).contains(&(now - f.tried));
        self.sources.values().any(|f| f.host == host && waits(f))
    }

    /// Whether there can be something newer at an address.
    pub fn is_due(&self, address: &str, now: f64) -> bool {
        let time = self.sources.get(address).map_or(0.0, |f| f.time);
        !(0.0..least(address)).contains(&(now - time)) && !self.is_paused(address, now)
    }

    /// Notes what came of asking an address.
    fn note(&mut self, name: &str, address: &str, now: f64, result: &Result<usize, Failure>) {
        let fetch = self.sources.entry(name.into()).or_default();
        fetch.tried = now;
        fetch.host = host(address).into();
        match result {
            Ok(count) => (fetch.time, fetch.count, fetch.problem) = (now, *count, None),
            Err(e) => {
                fetch.problem = Some(e.reason.clone());
                fetch.pause = match e.answered || name == FIRST {
                    true => PAUSE,
                    false => SHORT_PAUSE,
                };
            }
        }
    }
}

/// What is to be loaded.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    pub folder: PathBuf,
    /// The addresses of the two usual sources, if they may be asked.
    pub first: Option<String>,
    pub second: Option<String>,
    /// Addresses with whole lists.
    pub lists: Vec<String>,
    /// All addresses that are in the list, also those that are not used at the moment.
    pub known: Vec<String>,
    /// The satellites by number.
    pub numbers: Vec<u64>,
}

impl Wish {
    /// From the two usual sources.
    pub fn usual(first: bool, second: bool) -> Self {
        Self {
            first: first.then(|| FIRST_ADDRESS.into()),
            second: second.then(|| SECOND_ADDRESS.into()),
            ..Default::default()
        }
    }

    fn is_empty(&self) -> bool {
        self.lists.is_empty() && self.numbers.is_empty()
    }
}

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub problems: Vec<String>,
    /// Satellites that no source has.
    pub missing: Vec<u64>,
    /// CelesTrak wants to be left alone.
    pub refused: bool,
}

/// Orbits being loaded in a thread of their own.
pub struct Download(Receiver<Outcome>);

impl Download {
    /// Nothing if there is nothing to load.
    pub fn start(wish: Wish) -> Option<Self> {
        if wish.is_empty() {
            return None;
        }
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let done = load(&wish, crate::station::now());
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send(done);
        });
        Some(Self(result))
    }

    /// The result, once.
    pub fn finished(&self) -> Option<Outcome> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Outcome {
                problems: vec!["the download broke off".into()],
                ..Default::default()
            }),
        }
    }
}

/// What asks other computers for files. It says which program it is and nothing else.
pub fn agent() -> ureq::Agent {
    data::agent(env!("CARGO_PKG_VERSION"), proxy())
}

/// The one the system names, if any.
fn proxy() -> Option<ureq::Proxy> {
    // Tests reach only this computer, or each run would bother the servers of others.
    #[cfg(test)]
    return data::nowhere();
    #[cfg(not(test))]
    ureq::Proxy::try_from_env()
}

/// Why there is no answer.
#[derive(Debug)]
struct Failure {
    reason: String,
    /// Somebody was there and did not want to.
    answered: bool,
    /// The answer was 404: there is no such thing, or not any more.
    unknown: bool,
    refused: bool,
}

fn ask(agent: &ureq::Agent, url: &str) -> Result<String, Failure> {
    let answer = agent
        .get(url)
        .config()
        .timeout_connect(Some(Duration::from_secs(6)))
        .build()
        .call();
    let status = |e: &ureq::Error| match e {
        ureq::Error::StatusCode(code) => Some(*code),
        _ => None,
    };
    let text = answer.and_then(|mut a| a.body_mut().read_to_string());
    text.map_err(|e| Failure {
        answered: status(&e).is_some(),
        unknown: status(&e) == Some(404),
        refused: status(&e) == Some(403),
        reason: match status(&e) {
            Some(403) => "The server refuses the download".into(),
            Some(404) => "There is nothing at this address".into(),
            _ => e.to_string(),
        },
    })
}

/// Loads the lists and then, one after the other, the satellites that were in none of them. What arrived is kept, also if
/// something fails later. After an error of the first source the rest comes from the second one.
fn load(wish: &Wish, now: f64) -> Outcome {
    let agent = agent();
    let folder = &wish.folder;
    let mut outcome = Outcome::default();
    if let Err(e) = std::fs::create_dir_all(folder) {
        outcome.problems.push(e.to_string());
        return outcome;
    }
    let mut log = Log::load(folder);
    forget(&mut log, wish, now);
    let mut there = HashSet::new();
    for address in &wish.lists {
        if !log.is_due(address, now) {
            continue;
        }
        let result = ask(&agent, address).and_then(|text| {
            let found: HashSet<u64> = shelf::read(&text).iter().map(|s| s.orbit.number).collect();
            let failed = |reason: String| Failure {
                reason,
                answered: true,
                unknown: false,
                refused: false,
            };
            if found.is_empty() {
                return Err(failed("There is no orbit data in the answer".into()));
            }
            let path = file_of(folder, address);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            keep(folder, &name, &text).map_err(failed)?;
            let count = found.len();
            there.extend(found);
            Ok(count)
        });
        log.note(address, address, now, &result);
        if let Err(e) = result {
            let place = host(address);
            log::info!(target: "satellites", "{place}: {}", e.reason);
            outcome.refused |= e.refused && place == host(FIRST_ADDRESS);
            outcome.problems.push(format!("{place}: {}", e.reason));
        }
    }
    let numbers: Vec<u64> = wish
        .numbers
        .iter()
        .copied()
        .filter(|n| !there.contains(n))
        .collect();
    load_each(&agent, wish, &numbers, &mut log, now, &mut outcome);
    for number in there {
        log.missing.remove(&number);
    }
    if let Err(e) = log.save(folder) {
        outcome.problems.push(e);
    }
    outcome
}

/// Loads single satellites from the two usual sources.
fn load_each(
    agent: &ureq::Agent,
    wish: &Wish,
    numbers: &[u64],
    log: &mut Log,
    now: f64,
    outcome: &mut Outcome,
) {
    let usable = |address: &Option<String>| {
        let address = address.clone()?;
        (!log.is_paused(&address, now)).then_some(address)
    };
    let (mut first, mut second) = (usable(&wish.first), usable(&wish.second));
    let (mut counts, mut problem) = ([0; 2], None);
    for number in numbers {
        let mut answer = None;
        if let Some(address) = &first {
            match ask(agent, &format!("{address}?CATNR={number}&FORMAT=csv")) {
                Ok(text) => answer = Some((0, text)),
                // This satellite is not in the catalog any more; the others may be.
                Err(e) if e.unknown => answer = Some((0, String::new())),
                Err(e) => {
                    log::info!(target: "satellites", "CelesTrak: {}. Asking SatNOGS", e.reason);
                    outcome.refused |= e.refused;
                    problem = Some(match e.refused {
                        true => REFUSED.to_string(),
                        false => format!("CelesTrak: {}", e.reason),
                    });
                    log.note(FIRST, address, now, &Err(e));
                    first = None;
                }
            }
        }
        if answer.is_none()
            && let Some(address) = &second
        {
            match ask(
                agent,
                &format!("{address}?norad_cat_id={number}&format=json"),
            ) {
                Ok(text) => answer = Some((1, lines(&text).unwrap_or_default())),
                Err(e) => {
                    // What is wrong with the first source says more.
                    problem.get_or_insert(format!("SatNOGS: {}", e.reason));
                    log.note(SECOND, address, now, &Err(e));
                    second = None;
                }
            }
        }
        let Some((source, text)) = answer else {
            let paused = || "The sources are left alone for a while after an error".to_string();
            outcome.problems.push(problem.unwrap_or_else(paused));
            break;
        };
        counts[source] += 1;
        if pick(&text, *number).is_none() {
            outcome.missing.push(*number);
            log.missing.insert(*number, now);
            continue;
        }
        log.missing.remove(number);
        if let Err(e) = keep(&wish.folder, &format!("{number}.csv"), &text) {
            outcome.problems.push(e);
            break;
        }
    }
    for (name, address, count) in [(FIRST, &first, counts[0]), (SECOND, &second, counts[1])] {
        if let Some(address) = address
            && count > 0
        {
            log.note(name, address, now, &Ok(count));
        }
    }
}

/// Deletes what came from addresses that are not in the list any more.
fn forget(log: &mut Log, wish: &Wish, now: f64) {
    log.sources.retain(|name, fetch| {
        let gone = name.contains("://")
            && !wish.known.contains(name)
            && !(0.0..DAY).contains(&(now - fetch.tried));
        if gone {
            let _ = std::fs::remove_file(file_of(&wish.folder, name));
        }
        !gone
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::web;

    const TABLE: &str = "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,\
        ARG_OF_PERICENTER,MEAN_ANOMALY,EPHEMERIS_TYPE,CLASSIFICATION_TYPE,NORAD_CAT_ID,ELEMENT_SET_NO,REV_AT_EPOCH,\
        BSTAR,MEAN_MOTION_DOT,MEAN_MOTION_DDOT\r\n\
        ISS (ZARYA),1998-067A,2026-12-23T06:03:40.942080,15.49963127,.0006709,51.6325,84.3206,158.3556,201.7718,0,U,\
        25544,999,60106,.92815E-4,.4839E-4,0\r\n";
    const NOW: f64 = 1_798_070_400.0;

    fn wish(name: &str, first: &str, second: &str, numbers: &[u64]) -> Wish {
        let id = std::process::id();
        let folder = std::env::temp_dir().join(format!("perfect-sdr-orbits-{name}-{id}"));
        Wish {
            folder,
            first: Some(format!("{first}/gp.php")),
            second: Some(format!("{second}/tle/")),
            numbers: numbers.into(),
            ..Default::default()
        }
    }

    /// The first line of each request.
    fn asked(thread: std::thread::JoinHandle<Vec<String>>) -> Vec<String> {
        let line = |r: String| r.lines().next().unwrap().to_string();
        thread.join().unwrap().into_iter().map(line).collect()
    }

    fn orbit(folder: &Path, number: u64) -> Option<Orbit> {
        shelf::newest(folder, number).map(|o| o.0)
    }

    #[test]
    fn keeps_what_arrives_and_stops_after_an_error() {
        let (address, thread) = web(vec![
            ("404 Not Found", ""),
            ("200 OK", "No GP data found"),
            ("200 OK", TABLE),
        ]);
        let nobody = "http://127.0.0.1:1";
        let mut wish = wish("first", &address, nobody, &[1, 2, 25544]);
        let _ = std::fs::remove_dir_all(&wish.folder);
        let outcome = load(&wish, NOW);
        assert_eq!((outcome.missing, outcome.problems.len()), (vec![1, 2], 0));
        assert_eq!(
            asked(thread)[2],
            "GET /gp.php?CATNR=25544&FORMAT=csv HTTP/1.1"
        );
        assert_eq!(orbit(&wish.folder, 25544).unwrap().name, "ISS (ZARYA)");
        assert_eq!(&*shelf::source(25544).unwrap(), FIRST);
        let log = Log::load(&wish.folder);
        assert_eq!(
            (log.sources[FIRST].count, log.sources[FIRST].time),
            (3, NOW)
        );
        assert_eq!(log.missing.keys().copied().collect::<Vec<_>>(), [1, 2]);

        // The second satellite is not asked for, and the kept orbit stays.
        let (address, thread) = web(vec![("403 Forbidden", "blocked")]);
        wish.first = Some(format!("{address}/gp.php"));
        wish.numbers = vec![25544, 7530];
        let outcome = load(&wish, NOW + 1.0);
        assert!(outcome.refused);
        assert_eq!(outcome.problems, [REFUSED]);
        assert_eq!(asked(thread).len(), 1);
        assert!(orbit(&wish.folder, 25544).is_some() && orbit(&wish.folder, 7530).is_none());
        std::fs::remove_dir_all(&wish.folder).unwrap();
    }

    #[test]
    fn the_second_source_helps_when_the_first_fails() {
        const ANSWER: &str = r#"[{"tle0":"0 ISS (ZARYA)",
            "tle1":"1 25544U 98067A   26357.25255720  .00004839  00000-0  92815-4 0  9994",
            "tle2":"2 25544  51.6325  84.3206 0006709 158.3556 201.7718 15.49963127601068"}]"#;
        let (first, thread_first) = web(vec![("500 Internal Server Error", "")]);
        let (second, thread) = web(vec![
            ("200 OK", ANSWER),
            ("200 OK", "[]"),
            ("200 OK", ANSWER),
        ]);
        let mut wish = wish("second", &first, &second, &[25544, 7]);
        let _ = std::fs::remove_dir_all(&wish.folder);
        let outcome = load(&wish, NOW);
        assert_eq!((outcome.missing, outcome.problems.len()), (vec![7], 0));
        let found = orbit(&wish.folder, 25544).unwrap();
        assert_eq!((found.number, found.name.as_str()), (25544, "ISS (ZARYA)"));
        assert_eq!(&*shelf::source(25544).unwrap(), SECOND);
        // The first source is left alone for two hours, also after a new start.
        wish.numbers = vec![25544];
        assert_eq!(load(&wish, NOW + 7000.0), Outcome::default());
        let log = Log::load(&wish.folder);
        assert!(log.is_paused(&first, NOW + 7000.0) && !log.is_paused(&first, NOW + 7300.0));
        assert!(!log.is_paused(&second, NOW + 7000.0));
        assert_eq!(asked(thread_first).len(), 1);
        assert_eq!(
            asked(thread)[0],
            "GET /tle/?norad_cat_id=25544&format=json HTTP/1.1"
        );
        std::fs::remove_dir_all(&wish.folder).unwrap();
    }

    #[test]
    fn loads_lists_first_and_not_too_often() {
        let (lists, thread) = web(vec![("200 OK", TABLE), ("404 Not Found", "")]);
        let mut wish = wish(
            "lists",
            "http://127.0.0.1:1",
            "http://127.0.0.1:1",
            &[25544],
        );
        let _ = std::fs::remove_dir_all(&wish.folder);
        let all: Vec<String> = ["a", "b", "c"].map(|n| format!("{lists}/{n}")).into();
        (wish.lists, wish.known) = (all.clone(), all.clone());
        // The satellite is in the list, so nobody is asked for it alone. The third list is on the same computer as the
        // second one, which failed.
        let outcome = load(&wish, NOW);
        assert_eq!(outcome.problems.len(), 1, "{outcome:?}");
        assert!(outcome.problems[0].ends_with("There is nothing at this address"));
        assert_eq!(asked(thread).len(), 2);
        let log = Log::load(&wish.folder);
        assert_eq!((log.sources[&all[0]].count, log.sources.len()), (1, 2));
        assert!(!log.is_due(&all[0], NOW + 7100.0) && log.is_due(&all[0], NOW + 7300.0));
        assert!(load(&wish, NOW + 60.0).missing.is_empty());

        // What is not in the list any more is deleted after a day.
        let file = file_of(&wish.folder, &all[0]);
        (wish.lists, wish.known, wish.numbers) = Default::default();
        load(&wish, NOW + 3600.0);
        assert!(file.exists());
        load(&wish, NOW + 90_000.0);
        assert!(!file.exists());
        let log = Log::load(&wish.folder);
        assert!(log.sources.keys().all(|name| !name.contains("://")));
        std::fs::remove_dir_all(&wish.folder).unwrap();
    }

    #[test]
    fn knows_the_computer_of_an_address() {
        assert_eq!(host("https://celestrak.org/NORAD/x?y"), "celestrak.org");
        assert_eq!(host("http://a:b@127.0.0.1:80"), "127.0.0.1:80");
        let twice = "https://orbdata.amsat.org/gpdata/x.json";
        let mut log = Log::default();
        log.note(twice, twice, NOW, &Ok(3));
        assert!(!log.is_due(twice, NOW + 9.0 * HOUR) && log.is_due(twice, NOW + 11.0 * HOUR));
    }
}
