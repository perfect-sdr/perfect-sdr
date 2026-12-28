// SPDX-License-Identifier: MPL-2.0

//! Every satellite that sends something, and the favorites among them.
//!
//! Names, frequencies and first orbits come from the database of SatNOGS (https://db.satnogs.org, CC BY-SA 4.0). They are
//! loaded all at once when their list is shown, on a computer with the Satellites screen, and kept for a week. Nothing about
//! the user is sent.
//!
//! Each favorite is one line of the settings, `set.Satellite NUMBER`, so that it also reaches the other devices: what the
//! satellite is called and sends on, or [`OUT`]. What people have changed in a satellite is in the same line, see
//! [`crate::sat::lists`].

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, UNIX_EPOCH};

use perfect_sdr_orbit::Orbit;
use serde_json::{Value, json};

use crate::orbit::{self, BUILT_IN, Channel, SATELLITES, Satellite};
use crate::orbit_data::{agent, folder, keep};
use crate::sat::lists;
use crate::sat::shelf::{self, Element};
use crate::station::Station;

/// The field with the name to look for.
pub const FIND: &str = "Find a satellite";
pub(crate) const KEY: &str = "Satellite ";
/// Says that a satellite is not in the list, although its group is.
pub(crate) const OUT: &str = "out";
const SOURCE: &str = "https://db.satnogs.org/api";
const FILE: &str = "satellites.json";
/// The numbers of those that have come down.
const GONE: &str = "gone.json";
const WEEK: Duration = Duration::from_secs(7 * 86_400);
/// Seconds until it is tried again.
const PAUSE: f64 = 600.0;
/// More frequencies than this are not of use to anybody.
const CHANNELS: usize = 12;

/// A satellite of the database.
#[derive(Clone, Debug)]
pub struct Entry {
    pub number: u64,
    pub name: String,
    /// Other names it has.
    pub others: String,
    /// What it sends on, as it is kept in the settings.
    pub(crate) line: Value,
    /// Name and lines of its orbit.
    pub(crate) tle: Option<[String; 3]>,
    /// The date of that orbit, in seconds since 1970.
    pub epoch: Option<f64>,
    /// It is up there and sends in the amateur service, as far as the database knows.
    pub works: bool,
    /// What the database says about it, or nothing if it was not asked.
    pub state: String,
    /// Its page on the internet, if it has one.
    pub site: String,
    /// It stands still over the equator.
    pub fixed: bool,
    pub sends: bool,
    pub pictures: bool,
    pub weather: bool,
    /// What it is found by.
    words: [String; 3],
}

/// Something that another thread brings, once.
type Awaited<T> = Receiver<Result<T, String>>;

/// The list of the database.
struct Loaded {
    all: Vec<Entry>,
    gone: HashSet<u64>,
    time: f64,
}

#[derive(Default)]
pub struct Catalog {
    all: Vec<Arc<Entry>>,
    /// When it was loaded, in seconds since 1970.
    time: f64,
    /// When that was last tried.
    tried: f64,
    coming: Option<Awaited<Loaded>>,
    pub problem: Option<String>,
    /// Satellites in own files and lists that are not in the database.
    own: Vec<Arc<Entry>>,
    /// Numbers of those that have come down.
    pub gone: HashSet<u64>,
}

/// Which satellites of the whole list are shown.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Only {
    #[default]
    All,
    /// One can send to it.
    Talk,
    Pictures,
    Weather,
    Fixed,
    /// Works, for radio amateurs.
    Working,
}

impl Entry {
    pub(crate) fn new(
        number: u64,
        name: String,
        others: String,
        line: Value,
        tle: Option<[String; 3]>,
    ) -> Self {
        let channels = line["channels"].as_array().map_or(&[][..], Vec::as_slice);
        let sends = channels.iter().any(|c| c["up"].is_string());
        let pictures = channels.iter().any(|c| {
            let named = c["name"].as_str().is_some_and(|n| n.contains("SSTV"));
            c["mode"] == "SSTV" || named
        });
        let weather = line["weather"] == true;
        let orbit = tle.as_ref().and_then(|[n, a, b]| Orbit::from_tle(n, a, b));
        let words = [plain(&name), plain(&others), number.to_string()];
        Self {
            number,
            name,
            others,
            line,
            tle,
            fixed: orbit.as_ref().is_some_and(|o| o.stationary),
            epoch: orbit.map(|o| o.epoch),
            works: false,
            state: String::new(),
            site: String::new(),
            sends,
            pictures,
            weather,
            words,
        }
    }

    /// The same satellite with what a person has changed in it.
    pub(crate) fn changed(&self, line: Value) -> Self {
        let (name, others) = (self.name.clone(), self.others.clone());
        Self {
            works: self.works,
            state: self.state.clone(),
            site: self.site.clone(),
            fixed: self.fixed,
            ..Self::new(self.number, name, others, line, self.tle.clone())
        }
    }

    /// How many frequencies it has.
    pub fn frequencies(&self) -> usize {
        self.line["channels"].as_array().map_or(0, Vec::len)
    }

    /// Its bands in MHz, for the list.
    pub fn bands(&self) -> String {
        let mut all: Vec<u64> = Vec::new();
        for channel in self.line["channels"].as_array().into_iter().flatten() {
            let mhz = channel["down"].as_f64().unwrap_or_default() as u64;
            if !all.contains(&mhz) {
                all.push(mhz);
            }
        }
        all.truncate(3);
        if all.is_empty() {
            return "no signal".into();
        }
        let all: Vec<String> = all.iter().map(u64::to_string).collect();
        format!("{} MHz", all.join(", "))
    }

    /// What one can do with it, and where, below its name.
    pub fn about(&self) -> String {
        let place = if self.fixed { ", fixed" } else { "" };
        format!("{}{place}, {}", ways(self.sends), self.bands())
    }

    fn is_one_of(&self, only: Only) -> bool {
        match only {
            Only::All => true,
            Only::Talk => self.sends,
            Only::Pictures => self.pictures,
            Only::Weather => self.weather,
            Only::Fixed => self.fixed,
            Only::Working => self.works,
        }
    }

    fn rank(&self, text: &str) -> Option<u8> {
        let [name, others, number] = &self.words;
        Some(match () {
            _ if name == text || number == text => 0,
            _ if name.starts_with(text) => 1,
            _ if others.starts_with(text) => 2,
            _ if name.contains(text) || others.contains(text) => 3,
            _ => return None,
        })
    }

    fn to_json(&self) -> Value {
        json!({
            "number": self.number, "name": self.name, "others": self.others, "line": self.line, "tle": self.tle,
            "works": self.works, "state": self.state, "site": self.site,
        })
    }

    fn from_json(it: &Value) -> Option<Self> {
        let text = |v: &Value| Some(v.as_str()?.to_string());
        let tle = |v: &Value| Some([text(&v[0])?, text(&v[1])?, text(&v[2])?]);
        Some(Self {
            // Older versions did not keep it. Then the list is loaded again.
            works: it["works"].as_bool()?,
            state: text(&it["state"])?,
            site: text(&it["site"])?,
            ..Self::new(
                it["number"].as_u64()?,
                text(&it["name"])?,
                text(&it["others"])?,
                it["line"].clone(),
                tle(&it["tle"]),
            )
        })
    }
}

impl Catalog {
    pub fn is_loading(&self) -> bool {
        self.coming.is_some()
    }

    /// Whether nothing was loaded yet.
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// A satellite as the database has it.
    pub fn entry(&self, number: u64) -> Option<&Arc<Entry>> {
        self.all.iter().find(|e| e.number == number)
    }

    /// As if these had just been loaded.
    #[cfg(test)]
    pub fn fill(&mut self, all: Vec<Entry>) {
        self.all = all.into_iter().map(Arc::new).collect();
        self.time = crate::station::now();
    }
}

/// Those that fit what was typed; the ones that begin with it first.
pub(crate) fn find<'a>(
    all: impl Iterator<Item = &'a Arc<Entry>>,
    text: &str,
    only: Only,
) -> Vec<Arc<Entry>> {
    let text = plain(text);
    let fits = all.filter(|e| e.is_one_of(only));
    let mut found: Vec<(u8, &Arc<Entry>)> =
        fits.filter_map(|e| Some((e.rank(&text)?, e))).collect();
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1.clone()).collect()
}

/// What hams call it: whether one can only listen or also send.
pub fn ways(sends: bool) -> &'static str {
    if sends { "RX+TX" } else { "RX" }
}

/// Letters and digits only: "AO 91", "ao-91" and "AO91" are the same.
fn plain(text: &str) -> String {
    let all = text.chars().filter(|c| c.is_alphanumeric());
    all.flat_map(char::to_uppercase).collect()
}

fn start<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Awaited<T> {
    let (sender, result) = channel();
    std::thread::spawn(move || {
        // Nobody waits for it any more if the app was closed.
        let _ = sender.send(job());
    });
    result
}

/// What has arrived, or nothing yet.
fn arrived<T>(awaited: &Awaited<T>) -> Option<Result<T, String>> {
    match awaited.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err("the download broke off".into())),
    }
}

fn load(url: &str) -> Result<String, String> {
    let answer = agent().get(url).call();
    let mut answer = answer.map_err(|e| format!("SatNOGS: {e}"))?;
    let text = answer.body_mut().read_to_string();
    text.map_err(|e| format!("SatNOGS: {e}"))
}

/// The satellites that are up there and send, out of the answers of the database: satellites, transmitters and orbits.
fn entries([satellites, transmitters, orbits]: &[String; 3]) -> Option<Vec<Entry>> {
    let read = |text: &str| serde_json::from_str::<Vec<Value>>(text).ok();
    let mut sends: HashMap<u64, Vec<Value>> = HashMap::new();
    for t in read(transmitters)? {
        if let Some(number) = t["norad_cat_id"].as_u64() {
            sends.entry(number).or_default().push(t);
        }
    }
    let mut tles: HashMap<u64, [String; 3]> = HashMap::new();
    for t in read(orbits)? {
        let line = |key: &str| t[key].as_str().unwrap_or_default().to_string();
        if let Some(number) = t["norad_cat_id"].as_u64() {
            let name = line("tle0").trim_start_matches("0 ").to_string();
            tles.insert(number, [name, line("tle1"), line("tle2")]);
        }
    }
    let mut all: Vec<Entry> = Vec::new();
    for s in read(satellites)? {
        let Some(number) = s["norad_cat_id"].as_u64() else {
            continue;
        };
        let text = |key: &str| s[key].as_str().unwrap_or_default().trim().to_string();
        let gone = s["status"] == "re-entered" || s["status"] == "launch failed";
        // Numbers that the database made up have no orbit.
        if gone || (90_000..100_000).contains(&number) || text("name").is_empty() {
            continue;
        }
        let (mut name, mut others) = (text("name"), text("names").replace(['\r', '\n'], ", "));
        // The database has some under a name that hams use rather.
        let known = BUILT_IN.iter().find(|s| s.number == number);
        if let Some(known) = known.filter(|k| k.name != name) {
            let other = std::mem::replace(&mut name, known.name.into());
            others = match others.is_empty() {
                true => other,
                false => format!("{other}, {others}"),
            };
        }
        // What the app knows by itself was looked through by a person.
        let transmitters = sends.get(&number).map_or(&[][..], Vec::as_slice);
        let line = match known {
            Some(known) => line_of(known),
            None => described(&name, transmitters),
        };
        if line["channels"].as_array().is_some_and(|c| !c.is_empty()) {
            let (state, site) = (text("status"), text("website"));
            let amateur = |t: &Value| works(t) && t["service"] == "Amateur";
            // Of many the database does not say what service they belong to.
            let amateur = transmitters.iter().any(amateur) || known.is_some_and(|k| !k.weather());
            all.push(Entry {
                works: amateur && state != "future",
                state,
                site,
                ..Entry::new(number, name, others, line, tles.remove(&number))
            });
        }
    }
    // Those that only have a number for a name go last.
    let place = |e: &Entry| {
        (
            e.name.starts_with(|c: char| c.is_ascii_digit()),
            e.words[0].clone(),
        )
    };
    all.sort_by_cached_key(place);
    Some(all)
}

/// The satellites that are not up there any more, out of the first answer.
fn come_down(satellites: &str) -> HashSet<u64> {
    let all: Vec<Value> = serde_json::from_str(satellites).unwrap_or_default();
    let gone = all.iter().filter(|s| s["status"] == "re-entered");
    gone.filter_map(|s| s["norad_cat_id"].as_u64()).collect()
}

/// What was kept if it is not old, otherwise that of the database. With `again` always that of the database.
fn load_all(source: &str, folder: &Path, again: bool) -> Result<Loaded, String> {
    let path = folder.join(FILE);
    let kept = || {
        let all: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
        let gone = std::fs::read_to_string(folder.join(GONE)).unwrap_or_default();
        let time = path.metadata().ok()?.modified().ok()?;
        let age = time.elapsed().unwrap_or_default();
        let loaded = Loaded {
            all: all.iter().filter_map(Entry::from_json).collect(),
            gone: serde_json::from_str(&gone).unwrap_or_default(),
            time: time.duration_since(UNIX_EPOCH).ok()?.as_secs_f64(),
        };
        (!loaded.all.is_empty()).then_some((loaded, age))
    };
    let old = match kept() {
        Some((loaded, age)) if age < WEEK && !again => return Ok(loaded),
        old => old.filter(|_| !again),
    };
    let fresh = || {
        let ask = |what: &str| load(&format!("{source}/{what}/?format=json"));
        let answers = [ask("satellites")?, ask("transmitters")?, ask("tle")?];
        let all = entries(&answers).ok_or("SatNOGS sent something else than satellites")?;
        let gone = come_down(&answers[0]);
        let lines: Vec<Value> = all.iter().map(Entry::to_json).collect();
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        keep(folder, GONE, &json!(gone).to_string())?;
        keep(folder, FILE, &Value::from(lines).to_string())?;
        Ok(Loaded {
            all,
            gone,
            time: crate::station::now(),
        })
    };
    // An old list is better than none.
    fresh().or_else(|e: String| old.map(|o| o.0).ok_or(e))
}

/// Whether a transmitter is on the air.
fn works(transmitter: &Value) -> bool {
    transmitter["alive"] == true && transmitter["status"] == "active"
}

/// What a satellite sends on, from its transmitters in the database, as it is kept in the settings.
fn described(name: &str, transmitters: &[Value]) -> Value {
    let mut channels: Vec<(u8, Value)> = Vec::new();
    let mut weather = false;
    for t in transmitters.iter().filter(|t| works(t)) {
        let mhz = |key: &str| t[key].as_f64().map(|hz| hz / 1e6);
        let Some(low) = mhz("downlink_low") else {
            continue;
        };
        let high = mhz("downlink_high").unwrap_or(low).max(low);
        let up = mhz("uplink_low").map(|u| (u + mhz("uplink_high").unwrap_or(u).max(u)) / 2.0);
        let wide = high > low && up.is_some();
        let mode = match t["mode"].as_str().unwrap_or_default() {
            _ if wide => "USB",
            "FM" | "FMN" | "" | "UNKNOWN" => "NFM",
            "SSB" | "LSB" | "USB" => "USB",
            other => other,
        };
        weather |= t["service"] == "Meteorological";
        let called = t["description"].as_str().unwrap_or_default().trim();
        let mut channel = json!({
            "name": if called.is_empty() { mode } else { called },
            "down": (low + high) / 2.0,
            "width": if wide { (high - low) * 1e3 } else { 0.0 },
            "up": up.map(|u| format!("{u:.4}")),
            "mode": mode,
            "straight": wide && t["invert"] != true,
        });
        let send = match t["uplink_mode"].as_str().unwrap_or_default() {
            "FM" | "FMN" => "NFM",
            known @ ("USB" | "LSB" | "CW" | "AM") => known,
            _ => "",
        };
        if up.is_some() && !send.is_empty() && send != mode {
            channel["send_mode"] = send.into();
        }
        let same = |c: &(u8, Value)| {
            ["down", "up", "mode"]
                .iter()
                .all(|k| c.1[*k] == channel[*k])
        };
        if !channels.iter().any(same) {
            // What one can talk through goes first, what no radio of a ham receives last.
            let rank = match mode {
                _ if low > 3_000.0 => 4,
                _ if up.is_some() => 0,
                "SSTV" | "LRPT" | "APT" => 1,
                "CW" | "USB" => 2,
                _ => 3,
            };
            channels.push((rank, channel));
        }
    }
    channels.sort_by_key(|c| c.0);
    channels.truncate(CHANNELS);
    let channels: Vec<Value> = channels.into_iter().map(|c| c.1).collect();
    json!({"name": name, "weather": weather, "channels": channels})
}

/// The same for a satellite that is known already.
pub(crate) fn line_of(satellite: &Satellite) -> Value {
    let channels: Vec<Value> = satellite.channels.iter().map(line_of_channel).collect();
    json!({"name": satellite.name, "weather": satellite.weather(), "channels": channels})
}

pub(crate) fn line_of_channel(c: &Channel) -> Value {
    let up = c.sends().then_some(c.up);
    let mut line = json!({
        "name": c.name, "down": c.down, "width": c.width, "up": up, "mode": c.mode, "straight": c.straight,
    });
    // Older versions read the rest too, so only what is there is written.
    for (key, value) in [
        ("send_mode", json!(c.send_mode)),
        ("tone", json!(c.tone)),
        ("arm", json!(c.arm)),
        ("comment", json!(c.comment)),
    ] {
        if value != json!("") && value != json!(0.0) {
            line[key] = value;
        }
    }
    line
}

/// The same text is kept only once.
fn forever(text: &str) -> &'static str {
    crate::themes::keep(text)
}

/// The channels that a line of the settings describes.
pub(crate) fn channels_of(line: &Value) -> Option<Vec<Channel>> {
    let channel = |c: &Value| {
        let down = c["down"].as_f64().filter(|d| (0.01..1e6).contains(d))?;
        Some(Channel {
            name: forever(c["name"].as_str()?),
            down,
            width: c["width"].as_f64().unwrap_or(0.0).max(0.0),
            up: forever(c["up"].as_str().unwrap_or("None")),
            mode: forever(c["mode"].as_str()?),
            straight: c["straight"] == true,
            send_mode: forever(c["send_mode"].as_str().unwrap_or_default()),
            tone: c["tone"].as_f64().unwrap_or(0.0).clamp(0.0, 300.0),
            arm: c["arm"].as_f64().unwrap_or(0.0).clamp(0.0, 300.0),
            comment: forever(c["comment"].as_str().unwrap_or_default()),
        })
    };
    let all = line["channels"].as_array()?;
    Some(all.iter().filter_map(channel).collect())
}

/// The satellite that a line of the settings describes. There are few, and they stay until the app ends.
pub(crate) fn satellite(number: u64, line: &str) -> Option<Satellite> {
    let line: Value = serde_json::from_str(line).ok()?;
    let name = line["name"].as_str().filter(|n| !n.trim().is_empty())?;
    // Two of the same name could not be told apart.
    let name = match SATELLITES.iter().any(|s| s.name == name) {
        true => format!("{name} ({number})"),
        false => name.to_string(),
    };
    Some(Satellite {
        name: forever(&name),
        number,
        list: orbit::group(line["weather"] == true),
        channels: Box::leak(channels_of(&line)?.into_boxed_slice()),
        added: true,
    })
}

/// A satellite of which only the orbit is known, as it is kept in the settings.
fn own_line(element: &Element) -> Value {
    let name = match element.name.trim() {
        "" => element.number.to_string(),
        name => name.to_string(),
    };
    json!({"name": name, "weather": false, "channels": []})
}

impl Station {
    /// Whether a line of the settings is about a satellite or a group of them.
    pub fn is_satellite_line(name: &str) -> bool {
        let number = |n: &str| n.parse::<u64>().is_ok();
        lists::is_group(name) || name.strip_prefix(KEY).is_some_and(number)
    }

    /// Whether a satellite is in the list: it was added, or its group is switched on and it was not taken out.
    pub fn has_satellite(&self, index: usize) -> bool {
        let satellite = &SATELLITES[index];
        let by_group = !satellite.added && self.is_on(satellite.list);
        match self.config.set.get(&format!("{KEY}{}", satellite.number)) {
            // This is asked all the time, so the line is not taken apart. Inside of a text the marks would look different.
            Some(line) if line == OUT || line.contains(lists::NO_FAVORITE) => false,
            Some(line) if line.contains(lists::BY_GROUP) => by_group,
            Some(_) => true,
            None => by_group,
        }
    }

    /// Loads all satellites, if they are not there.
    pub fn load_catalog(&mut self) {
        let now = crate::station::now();
        // After a failure the source is left alone for a while.
        let early = (0.0..PAUSE).contains(&(now - self.catalog.tried));
        if !self.catalog.all.is_empty() || self.catalog.is_loading() || early {
            return;
        }
        self.fetch_catalog(false);
    }

    fn fetch_catalog(&mut self, again: bool) {
        self.catalog.tried = crate::station::now();
        self.catalog.problem = None;
        let folder = folder();
        self.catalog.coming = Some(start(move || {
            load_all(SOURCE, &folder.ok_or("there is no home folder")?, again)
        }));
    }

    /// Loads all satellites from the database again, whatever is kept.
    pub fn reload_catalog(&mut self) {
        let now = crate::station::now();
        let early = |time: f64| (0.0..PAUSE).contains(&(now - time));
        if self.catalog.is_loading() {
            return self.say("The list of all satellites is loading");
        }
        if early(self.catalog.time) || early(self.catalog.tried) {
            return self.say("The list was asked for less than ten minutes ago");
        }
        self.fetch_catalog(true);
        self.say("Loading the list of all satellites");
    }

    /// How large the list is and when it was loaded.
    pub fn list_words(&self) -> String {
        match () {
            _ if self.catalog.is_loading() => "Loading".into(),
            _ if self.catalog.all.is_empty() => "Not loaded yet".into(),
            _ => format!(
                "{} satellites, {}",
                self.catalog.all.len(),
                self.orbit_time(self.catalog.time)
            ),
        }
    }

    /// Puts the satellites of own files and lists beside those of the database, so that they are found like them.
    pub fn list_own_satellites(&mut self) {
        let known: HashSet<u64> = match self.catalog.all.is_empty() {
            // Then those that came with the app are the list.
            true => SATELLITES.iter().map(|s| s.number).collect(),
            false => self.catalog.all.iter().map(|e| e.number).collect(),
        };
        let mut own = shelf::lists();
        own.retain(|e| !known.contains(&e.number));
        own.sort_by_cached_key(|e| (plain(&e.name), e.number));
        let entry = |e: Element| {
            let mut entry = Entry::new(e.number, e.name.clone(), String::new(), own_line(&e), None);
            entry.fixed = e.stationary;
            Arc::new(entry)
        };
        self.catalog.own = own.into_iter().map(entry).collect();
    }

    /// The position of a satellite that is in an own file or list or known already, by its number in the catalog.
    pub fn learn_orbit(&mut self, number: u64) -> Option<usize> {
        let find = || SATELLITES.iter().position(|s| s.number == number);
        if find().is_none() {
            let line = own_line(&shelf::listed(number)?);
            SATELLITES.learn(satellite(number, &line.to_string())?);
            self.sat.lists.came_as(number, line);
            self.sky.grow();
        }
        find()
    }

    /// The position of a satellite of the whole list, which is known to the app from then on.
    pub(crate) fn known(&mut self, entry: &Entry) -> Option<usize> {
        if SATELLITES.place(entry.number).is_none() {
            SATELLITES.learn(satellite(entry.number, &entry.line.to_string())?);
            self.sat.lists.came_as(entry.number, entry.line.clone());
            self.sky.grow();
        }
        let index = SATELLITES.place(entry.number)?;
        // Its orbit is there at once; a newer one is loaded behind it.
        if let Some([name, first, second]) = &entry.tle
            && let Some(orbit) = Orbit::from_tle(name, first, second)
        {
            self.sky.give(index, orbit, self.catalog.time);
        }
        Some(index)
    }

    /// Follows a satellite of the whole list, whether it is a favorite or not.
    pub fn open_entry(&mut self, entry: &Entry) {
        if let Some(index) = self.known(entry) {
            self.track(index);
            self.sky.load(crate::station::now(), &[index]);
        }
    }

    /// Makes a satellite of the whole list a favorite or takes it out.
    pub fn star_entry(&mut self, entry: &Entry) {
        if let Some(index) = self.known(entry) {
            self.star(index);
        }
    }

    pub fn is_favorite(&self, number: u64) -> bool {
        SATELLITES
            .place(number)
            .is_some_and(|i| self.has_satellite(i))
    }

    pub fn star(&mut self, index: usize) {
        let satellite = &SATELLITES[index];
        let on = !self.has_satellite(index);
        self.set_favorite(index, on);
        if on {
            self.sky.load(crate::station::now(), &[index]);
        }
        self.say(match on {
            true => format!("{} is a favorite", satellite.name),
            false => format!("{} is no favorite any more", satellite.name),
        });
    }

    /// Takes over what the other thread has loaded.
    pub fn follow_catalog(&mut self) {
        if let Some(result) = self.catalog.coming.as_ref().and_then(arrived) {
            self.catalog.coming = None;
            match result {
                Ok(Loaded { all, gone, time }) => {
                    shelf::put_database(all.iter().filter_map(|e| e.tle.clone()), time);
                    self.catalog.all = all.into_iter().map(Arc::new).collect();
                    self.catalog.gone = gone;
                    self.catalog.time = time;
                    self.sky.renew();
                    self.list_own_satellites();
                    self.catalog_came();
                }
                Err(e) => {
                    log::warn!(target: "satellites", "The list of all satellites: {e}");
                    if !self.catalog.all.is_empty() {
                        return self.say(format!("The list of all satellites: {e}"));
                    }
                    self.catalog.problem = Some(e);
                }
            }
        }
    }

    /// What is said above the list if it shows so many.
    pub fn catalog_note(&self, found: usize) -> String {
        match () {
            _ if self.catalog.is_loading() => {
                "Loading all satellites. These came with the app.".into()
            }
            _ if let Some(problem) = &self.catalog.problem => {
                format!("Only those that came with the app are here. {problem}.")
            }
            _ if found == 0 => "No satellite fits.".into(),
            _ => format!("{found} satellites, from SatNOGS DB (CC BY-SA 4.0)"),
        }
    }

    /// The satellites that fit; without the internet those that came with the app.
    pub fn all_satellites(&self, text: &str, only: Only) -> Vec<Arc<Entry>> {
        if !self.catalog.all.is_empty() {
            let own = self.sat.lists.changed();
            let all = self.catalog.all.iter();
            let all = all.map(|e| own.get(&e.number).unwrap_or(e));
            // Those that the database lacks.
            let more = own.values();
            let more = more.filter(|o| self.catalog.entry(o.number).is_none());
            let files = self.catalog.own.iter();
            let files = files.filter(|e| !own.contains_key(&e.number));
            return find(all.chain(more).chain(files), text, only);
        }
        let kept = (0..SATELLITES.len()).filter(|i| !self.is_deleted(*i));
        let known = kept.map(|i| {
            let s = &SATELLITES[i];
            let mut entry = Entry::new(s.number, s.name.into(), String::new(), line_of(s), None);
            entry.fixed = s.name == "QO-100";
            Arc::new(entry)
        });
        let known: Vec<_> = known.collect();
        let more = self.catalog.own.iter();
        let more = more.filter(|e| SATELLITES.place(e.number).is_none());
        find(known.iter().chain(more), text, only)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::station::Screen;
    use crate::test::{Device, Running};

    const NAMES: &str = r#"[
        {"norad_cat_id": 7530, "name": "OSCAR 7", "names": "AMSAT-OSCAR 7", "status": "in orbit"},
        {"norad_cat_id": 424242, "name": "FO-99", "names": "NEXUS\r\nFUJI 9", "status": "in orbit"},
        {"norad_cat_id": 1, "name": "AO-0", "names": "", "status": "re-entered"},
        {"norad_cat_id": 99001, "name": "AO-X", "names": "", "status": "in orbit"},
        {"norad_cat_id": null, "name": "AO-Y", "names": "", "status": "in orbit"},
        {"norad_cat_id": 78, "name": "Silent", "names": "", "status": "in orbit"},
        {"norad_cat_id": 77, "name": "LAO-7B", "names": "", "status": "in orbit"}
    ]"#;
    const SENDS: &str = r#"[
        {"norad_cat_id": 424242, "description": "Telemetry", "alive": true, "status": "active",
         "downlink_low": 145900000, "downlink_high": null, "uplink_low": null, "mode": "BPSK", "invert": false},
        {"norad_cat_id": 424242, "description": "Off", "alive": false, "status": "inactive", "downlink_low": 1},
        {"norad_cat_id": 424242, "description": "Transponder", "alive": true, "status": "active",
         "downlink_low": 145950000, "downlink_high": 145970000, "uplink_low": 435130000, "uplink_high": 435150000,
         "mode": null, "uplink_mode": "LSB", "invert": true, "service": "Amateur"},
        {"norad_cat_id": 77, "description": "", "alive": true, "status": "active", "downlink_low": 145800000,
         "mode": "SSTV"}
    ]"#;
    const ORBITS: &str = r#"[{"norad_cat_id": 77, "tle0": "0 LAO-7B",
        "tle1": "1 43700U 18090A   26357.28890353  .00000160  00000-0  00000+0 0  9999",
        "tle2": "2 43700   0.0156 324.9935 0002578 351.2843 265.3598  1.00270353 29573"}]"#;

    pub fn all() -> Vec<Entry> {
        entries(&[NAMES, SENDS, ORBITS].map(String::from)).unwrap()
    }

    #[test]
    fn finds_a_satellite_however_it_is_typed() {
        let catalog = Catalog {
            all: all().into_iter().map(Arc::new).collect(),
            ..Default::default()
        };
        let names = |text: &str, only: Only| -> Vec<String> {
            let found = find(catalog.all.iter(), text, only).into_iter();
            found.map(|e| e.name.clone()).collect()
        };
        assert_eq!(names("", Only::All), ["AO-7", "FO-99", "LAO-7B"]);
        assert_eq!(names("ao 7", Only::All), ["AO-7", "LAO-7B"]);
        assert_eq!(names("oscar 7", Only::All), ["AO-7"]);
        assert_eq!(names("fuji", Only::All), ["FO-99"]);
        assert_eq!(names("424242", Only::All), ["FO-99"]);
        assert_eq!(names("", Only::Talk), ["AO-7", "FO-99"]);
        assert_eq!(names("", Only::Pictures), ["LAO-7B"]);
        assert_eq!(names("", Only::Fixed), ["LAO-7B"]);
        assert!(names("", Only::Weather).is_empty());
        assert_eq!(names("", Only::Working), ["AO-7", "FO-99"]);
    }

    #[test]
    fn loads_the_list_again_when_somebody_wants_it() {
        let folder = std::env::temp_dir().join(format!("perfect-sdr-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let nobody = "http://127.0.0.1:1";
        assert!(load_all(nobody, &folder, false).is_err());
        let answers = || vec![("200 OK", NAMES), ("200 OK", SENDS), ("200 OK", ORBITS)];
        let (address, _) = crate::test::web(answers());
        let first = load_all(&address, &folder, false).unwrap();
        assert_eq!((first.all.len(), first.gone), (3, HashSet::from([1])));
        // What is kept is enough, unless somebody wants a new one.
        let kept = load_all(nobody, &folder, false).unwrap();
        assert_eq!((kept.all.len(), kept.gone), (3, HashSet::from([1])));
        assert!(load_all(nobody, &folder, true).is_err());
        let (address, asked) = crate::test::web(answers());
        assert_eq!(load_all(&address, &folder, true).unwrap().all.len(), 3);
        assert_eq!(asked.join().unwrap().len(), 3);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn keeps_what_it_has_read() {
        for entry in all() {
            let again = Entry::from_json(&entry.to_json()).unwrap();
            assert_eq!(again.to_json(), entry.to_json());
            assert_eq!(again.fixed, entry.fixed);
        }
        assert!(entries(&["", "", ""].map(String::from)).is_none());
    }

    #[test]
    fn reads_what_a_satellite_sends_on() {
        let entry = all().remove(1);
        let made = satellite(424_242, &entry.line.to_string()).unwrap();
        let names: Vec<_> = made.channels.iter().map(|c| c.name).collect();
        assert_eq!(names, ["Transponder", "Telemetry"]);
        let send = made.send_for(145.965).unwrap();
        assert!((send - 435.135).abs() < 1e-6, "{send}");
        assert!(satellite(1, "{}").is_none() && satellite(1, "out").is_none());
        // The app knows an AO-7 already.
        let line = json!({"name": "AO-7", "channels": []}).to_string();
        assert_eq!(satellite(5, &line).unwrap().name, "AO-7 (5)");
    }

    #[gpui::test]
    fn a_satellite_becomes_a_favorite(cx: &mut gpui::TestAppContext) {
        let mut app = Running::start(cx, Device::Computer);
        app.fill();
        app.look(|s| {
            let before = s.satellites_wanted().len();
            for entry in all() {
                s.open_entry(&entry);
                assert_eq!(SATELLITES[s.tracked].number, entry.number);
            }
            assert_eq!(s.satellites_wanted().len(), before);
            let index = s.tracked;
            s.star(index);
            assert_eq!(s.satellites_wanted().len(), before + 1);
            assert!(s.is_favorite(77));
            s.star(index);
            assert!(!s.is_favorite(77));

            // One that came with the app.
            for on in [false, true] {
                let iss = SATELLITES.iter().position(|s| s.name == "ISS").unwrap();
                s.star(iss);
                assert_eq!(s.has_satellite(iss), on);
            }
            assert_eq!(s.satellites_wanted().len(), before);
        });
        app.wait(0.2);
    }

    #[gpui::test]
    fn phones_and_tablets_have_every_satellite(cx: &mut gpui::TestAppContext) {
        for device in [
            Device::Iphone,
            Device::IphoneOnItsSide,
            Device::Ipad,
            Device::IpadUpright,
        ] {
            let mut app = Running::start(cx, device);
            app.fill();
            app.look(|s| {
                // As if they had just been loaded.
                s.catalog.all = all().into_iter().map(Arc::new).collect();
                s.look_for_satellite();
                s.texts.insert(FIND, "fuji".into());
            });
            app.wait(0.2);
            app.look(|s| s.texts.insert(FIND, String::new()));
            // Whatever is in the list or beside it.
            app.press(29, |s| s.look_for_satellite());
            app.look(|s| {
                let entry = s.all_satellites("FO-99", Only::Talk).remove(0);
                if !s.is_favorite(entry.number) {
                    s.star_entry(&entry);
                }
                s.open_entry(&entry);
                assert_eq!(SATELLITES[s.tracked].number, 424_242, "{device:?}");
                assert!(s.satellites_wanted().contains(&s.tracked), "{device:?}");
            });
            app.wait(0.2);
        }
    }

    #[gpui::test]
    fn every_kind_of_signal_has_a_page(cx: &mut gpui::TestAppContext) {
        let mut app = Running::start(cx, Device::Computer);
        app.fill();
        let count = SATELLITES.len();
        for index in 0..count {
            for channel in 0..SATELLITES[index].channels.len() {
                app.look(|s| {
                    s.show(Screen::Satellites);
                    s.track(index);
                    s.listen_to_channel(&SATELLITES[index].channels[channel]);
                    assert!(s.signal_shown().is_some());
                });
                app.wait(0.1);
                app.look(|s| {
                    assert!(s.leave_signal());
                    assert!(s.signal_shown().is_none());
                });
            }
        }
    }
}
