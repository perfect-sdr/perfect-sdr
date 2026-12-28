// SPDX-License-Identifier: MPL-2.0

//! The country file on this device and newer ones from its owner, callsigns that the person knows better, and the list of
//! all countries.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use perfect_sdr_entity::{
    Countries, Entity, Exception, Kind, Marks, Roster, Status, day_in, day_words,
};
use serde_json::{Value, json};

use crate::awards::{COUNTRY_FILE, Log, folder};
use crate::lookup::is_call;
use crate::members::{Note, Question, ask};
use crate::orbit_data::keep;
use crate::station::{Screen, Station, date_at, now};

const ADDRESS: &str = "https://www.country-files.com/bigcty/cty.csv";
/// The one that was used before.
const FORMER_FILE: &str = "cty-before.csv";
/// Callsigns that are somewhere else than their letters say.
pub const OWN_FILE: &str = "calls.toml";

/// How often the country file is renewed by itself.
pub const RENEW: &str = "Renew the country file";
pub const RENEWALS: &[&str] = &["Off", "At every start", "Daily", "Weekly", "Monthly"];
/// Names of the notes about files, see `members.rs`.
const FILE_NOTE: &str = "Country file";
const CHOSEN_NOTE: &str = "Chosen country file";
const DAY: f64 = 86_400.0;

/// What to look for in the list of countries.
pub const FIND: &str = "Find countries";
pub const SHOWN: &str = "Countries shown";
pub const SHOWN_CHOICES: &[&str] = &[
    "Active",
    "Deleted",
    "All",
    "Not worked",
    "Not confirmed",
    "Confirmed",
];
pub const ORDER: &str = "Countries by";
pub const ORDERS: &[&str] = &[
    "Name",
    "Prefix",
    "Number",
    "CQ zone",
    "ITU zone",
    "Continent",
    "First day",
    "Last day",
    "Most wanted",
];

/// The fields of the form for a callsign of one's own list.
pub const CALL: &str = "Special callsign";
pub const COUNTRY: &str = "Special country";
pub const FROM: &str = "Special from";
pub const TO: &str = "Special to";
pub const CQ: &str = "Special CQ zone";
pub const ITU: &str = "Special ITU zone";
pub const ISLAND: &str = "Special island";
pub const MANAGER: &str = "Special QSL manager";
/// What to look for among them.
pub const FIND_OWN: &str = "Find special callsigns";
/// Each field with what it is called and an example.
pub const FORM: [(&str, &str, &str); 8] = [
    (CALL, "Callsign", "Q1ABC"),
    (COUNTRY, "Country", "Name, prefix or number"),
    (FROM, "From", "2026-01-01"),
    (TO, "To", "2026-01-31"),
    (CQ, "CQ zone", "Of the country"),
    (ITU, "ITU zone", "Of the country"),
    (ISLAND, "IOTA", "AS-001"),
    (MANAGER, "QSL manager", "Q2ABC"),
];
/// Nothing of this is kept.
pub const TYPED: [&str; 10] = [
    CALL, COUNTRY, FROM, TO, CQ, ITU, ISLAND, MANAGER, FIND, FIND_OWN,
];

pub const HELP: &[(&str, &str)] = &[
    (
        SHOWN,
        "All countries and islands of the DXCC list of ARRL, with prefixes, zones and dates, and what you have of them. A full box is confirmed, a frame is worked. Deleted ones do not exist any more; contacts from their time still count.",
    ),
    (
        RENEW,
        "The country file tells where a callsign is. Rare stations are added to it every few days. The app asks country-files.com for a newer one as often as you choose here; nothing about you is sent.",
    ),
    (
        CALL,
        "Callsigns that are somewhere else than their letters say, for a time or for good. They win over the country file, in the logbook, for spots and in FT8. Leave the days empty if it is for good. A country that you typed for a contact counts for the same callsign too, without being here.",
    ),
    (COUNTRY, FIELDS_HELP),
    (FROM, FIELDS_HELP),
    (TO, FIELDS_HELP),
    (CQ, FIELDS_HELP),
    (ITU, FIELDS_HELP),
    (ISLAND, FIELDS_HELP),
    (MANAGER, FIELDS_HELP),
    (
        FIND,
        "A name or a part of it, a prefix, a DXCC number, or a callsign to see where it is.",
    ),
    (
        FIND_OWN,
        "A part of a callsign, a country, an island or a QSL manager.",
    ),
];

/// The rest of the form in one text, because each field is short.
pub const FIELDS_HELP: &str = "Leave empty what you do not know. Days look like 2026-01-31. The island is a number of IOTA such as AS-001. The QSL manager is whoever answers cards for the station.";

pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    TYPED.into_iter().map(|name| (name, String::new()))
}

/// What the narrow part beside the list shows.
pub const PART: &str = "Countries part";
pub const PARTS: &[&str] = &["Country", "Special callsigns", "Lists"];

pub fn options() -> [(&'static str, &'static str); 4] {
    [
        (PART, PARTS[0]),
        (RENEW, RENEWALS[0]),
        (SHOWN, SHOWN_CHOICES[0]),
        (ORDER, ORDERS[0]),
    ]
}

/// The answers of a list, if it is one of this file.
pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    let all = match name {
        RENEW => RENEWALS,
        SHOWN => SHOWN_CHOICES,
        ORDER => ORDERS,
        PART => PARTS,
        _ => return None,
    };
    Some(all.to_vec())
}

/// What the server answered: nothing if the file is the same, or the text and its age.
type Loading = Receiver<Result<Option<(String, String)>, String>>;

type Prefixes = Rc<HashMap<u16, Rc<str>>>;

/// What is read once and then kept.
#[derive(Default)]
pub struct Data {
    /// The file with the callsigns of the person, but without what was typed for contacts.
    pub file: RefCell<Option<Rc<Countries>>>,
    /// What is wrong with the file of the person.
    wrong: RefCell<Option<String>>,
    /// By the number of the entity, with the version of the file.
    prefixes: RefCell<Option<(String, Prefixes)>>,
    loading: Option<Loading>,
    /// The person did not ask for the download that runs.
    by_itself: bool,
    /// Whether this start of the app was used for a renewal, and when one failed.
    began: bool,
    failed: Option<f64>,
    /// Which special callsign is being changed.
    pub changing: Option<usize>,
    /// The file as it was before the last change.
    former: Option<Vec<Exception>>,
    /// The list as it was drawn last.
    lines: RefCell<Option<(Chosen, Rc<Vec<CountryLine>>)>>,
    /// The country that is open beside the list.
    pub open: Option<u16>,
}

/// What the list of countries was made of.
struct Chosen {
    find: String,
    shown: &'static str,
    order: &'static str,
    log: Rc<Log>,
    countries: Rc<Countries>,
    /// When the list of the most wanted ones came.
    wanted: f64,
}

impl Chosen {
    fn is_same(&self, other: &Self) -> bool {
        (&self.find, self.shown, self.order, self.wanted)
            == (&other.find, other.shown, other.order, other.wanted)
            && Rc::ptr_eq(&self.log, &other.log)
            && Rc::ptr_eq(&self.countries, &other.countries)
    }
}

/// A line of the list of countries.
#[derive(Clone, Debug, PartialEq)]
pub struct CountryLine {
    pub entity: Entity,
    pub deleted: bool,
    /// All its prefixes with spaces between.
    pub prefixes: Rc<str>,
    pub marks: Marks,
    /// The bands with the best that was reached there.
    pub bands: Vec<(&'static str, Status)>,
    /// The place among those that most people still look for.
    pub most_wanted: Option<u16>,
}

fn version_words(version: &str) -> String {
    match version.len() {
        8 => format!("Of {}-{}-{}", &version[..4], &version[4..6], &version[6..]),
        _ => "Built in".into(),
    }
}

/// The version of a country file on this device, without reading all of it.
fn version_of(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut all = text.match_indices("=VER");
    all.find_map(|(at, _)| {
        let version = text.get(at + 4..at + 12)?;
        let good = version.bytes().all(|b| b.is_ascii_digit());
        good.then(|| version.to_string())
    })
}

/// Puts a new file in the place of the one in use, which becomes the one before.
fn take_new(folder: &Path, text: &str) -> Result<(), String> {
    let (used, former) = (folder.join(COUNTRY_FILE), folder.join(FORMER_FILE));
    if used.exists() {
        std::fs::rename(&used, &former).map_err(|e| e.to_string())?;
    } else if former.exists() {
        // The one that came with the app was in use.
        std::fs::remove_file(&former).map_err(|e| e.to_string())?;
    }
    keep(folder, COUNTRY_FILE, text)
}

/// Lets the file in use and the one before change places. A file that is not there stands for the one of the app.
fn swap(folder: &Path) -> Result<(), String> {
    let (used, former) = (folder.join(COUNTRY_FILE), folder.join(FORMER_FILE));
    let between = folder.join("cty.csv.between");
    let go = |from: &PathBuf, to: &PathBuf| match from.exists() {
        true => std::fs::rename(from, to),
        false => Ok(()),
    };
    go(&used, &between)
        .and_then(|()| go(&former, &used))
        .and_then(|()| go(&between, &former))
        .map_err(|e| e.to_string())
}

/// The page about a country in Wikipedia. The search there goes to the article of that name if there is one.
pub fn wikipedia(name: &str) -> String {
    // What the country file writes in its own way.
    let known = [
        ("Fed. Rep. of Germany", "Germany"),
        ("Germany (before 1973)", "Germany"),
        (
            "Sov Mil Order of Malta",
            "Sovereign Military Order of Malta",
        ),
        ("DPR of Korea", "North Korea"),
        ("Republic of Korea", "South Korea"),
        ("Republic of Kosovo", "Kosovo"),
        ("Republic of South Sudan", "South Sudan"),
        ("Dem. Rep. of the Congo", "Democratic Republic of the Congo"),
        ("Timor - Leste", "Timor-Leste"),
        ("Georgia", "Georgia (country)"),
        ("United Nations HQ", "Headquarters of the United Nations"),
        ("ITU HQ", "International Telecommunication Union"),
        ("Comoros (before 1975)", "Comoros"),
        ("Palestine (before 1968)", "Mandatory Palestine"),
        ("People's Dem. Rep. of Yemen", "South Yemen"),
        ("German Democratic Republic", "East Germany"),
        ("UK Base Areas on Cyprus", "Akrotiri and Dhekelia"),
        ("Saar", "Saar Protectorate"),
        ("Canal Zone", "Panama Canal Zone"),
        ("Damao, Diu", "Daman and Diu"),
    ];
    let found = known.iter().find(|k| k.0 == name);
    let name = found.map_or(name.to_string(), |k| k.1.into());
    let name = name.replace(" & ", " and ").replace("St. ", "Saint ");
    let plain = |b: u8| match b {
        b' ' => "+".into(),
        b if b.is_ascii_alphanumeric() || b"-_.".contains(&b) => char::from(b).to_string(),
        b => format!("%{b:02X}"),
    };
    let name: String = name.bytes().map(plain).collect();
    format!("https://en.wikipedia.org/wiki/Special:Search?go=Go&search={name}")
}

impl Station {
    // The file

    fn country_file(&self) -> Rc<Countries> {
        let mut kept = self.awards.country_data.file.borrow_mut();
        let read = || {
            let usual = Countries::default();
            let folder = folder();
            let text = |name: &str| std::fs::read_to_string(folder.as_ref()?.join(name)).ok();
            let newer = text(COUNTRY_FILE).and_then(|text| Countries::read(&text).ok());
            // An update of the app can have a newer one than the person loaded, unless an older one was wanted.
            let chosen = self.note_of(CHOSEN_NOTE).modified;
            let newer = newer.filter(|n| {
                n.version() > usual.version() || !chosen.is_empty() && n.version() == chosen
            });
            let mut all = newer.unwrap_or(usual);
            let own = Exception::read_all(&text(OWN_FILE).unwrap_or_default());
            let mut wrong = self.awards.country_data.wrong.borrow_mut();
            *wrong = own.as_ref().err().cloned();
            all.set_own(own.unwrap_or_default());
            Rc::new(all)
        };
        kept.get_or_insert_with(read).clone()
    }

    /// The country file with the callsigns of the person, and the countries that were typed for contacts.
    pub fn read_countries(&self) -> Rc<Countries> {
        let file = self.country_file();
        let entries: Vec<_> = self
            .contacts
            .iter()
            .filter_map(|c| {
                let entry = self.entry(&c.id)?;
                let number = entry.get("DXCC").trim().parse::<u16>().ok()?;
                let day = entry.get("QSO_DATE").trim().parse().unwrap_or(0);
                let time = entry.get("TIME_ON").to_string();
                Some((day, time, entry.get("CALL").to_string(), number))
            })
            .collect();
        let mut entries = entries;
        entries.sort();
        let typed = file.typed_in(entries.iter().map(|e| (e.2.as_str(), e.0, e.3)));
        if typed.is_empty() {
            return file;
        }
        let mut all = (*file).clone();
        all.set_typed(typed);
        Rc::new(all)
    }

    pub fn is_loading_countries(&self) -> bool {
        self.awards.country_data.loading.is_some()
    }

    pub fn country_file_words(&self) -> String {
        match self.is_loading_countries() {
            true => "Loading".into(),
            false => version_words(self.countries().version()),
        }
    }

    /// The date of the file that was used before, if there is one.
    pub fn former_country_file(&self) -> Option<String> {
        let folder = folder()?;
        let version = version_of(&folder.join(FORMER_FILE));
        let own = || folder.join(COUNTRY_FILE).exists().then(String::new);
        version.or_else(own).map(|v| version_words(&v))
    }

    /// Goes back to the file that was used before. Doing it twice changes nothing.
    pub fn use_former_countries(&mut self) {
        let done = folder()
            .ok_or("there is no home folder".to_string())
            .and_then(|folder| {
                if self.former_country_file().is_none() {
                    return Err("there is no other one".into());
                }
                swap(&folder)?;
                let modified = version_of(&folder.join(COUNTRY_FILE)).unwrap_or_default();
                self.set_note(
                    CHOSEN_NOTE,
                    Note {
                        modified,
                        asked: now(),
                    },
                )
            });
        self.awards.forget_countries();
        match done {
            Ok(()) => self.say(format!("Country file: {}", self.country_file_words())),
            Err(e) => self.complain("callbook", format!("The country file stays: {e}")),
        }
    }

    /// Loads the newest country file.
    pub fn renew_countries(&mut self) {
        self.load_countries(false);
    }

    fn load_countries(&mut self, by_itself: bool) {
        if self.is_loading_countries() {
            return;
        }
        let url = match &self.lookup.server {
            Some(server) => format!("{server}/cty.csv"),
            None => ADDRESS.into(),
        };
        // Whoever presses the button after going back to an older file wants the newest one, and nothing can be the
        // same if there is no file. By itself a file that was turned down does not come back.
        let went_back = self.note_of(CHOSEN_NOTE).asked > 0.0;
        let has_it = folder().is_some_and(|f| f.join(COUNTRY_FILE).exists());
        let modified = match went_back && by_itself || has_it && !went_back {
            true => self.note_of(FILE_NOTE).modified,
            false => String::new(),
        };
        let (sender, file) = channel();
        std::thread::spawn(move || {
            let question = Question {
                url,
                modified,
                account: None,
            };
            let answer = ask(&question).and_then(|answer| {
                let Some((bytes, modified)) = answer else {
                    return Ok(None);
                };
                let text = String::from_utf8_lossy(&bytes).replace('\r', "");
                // It must be good before it takes the place of the other one.
                Countries::read(&text).map(|_| Some((text, modified)))
            });
            let _ = sender.send(answer);
        });
        let data = &mut self.awards.country_data;
        (data.loading, data.by_itself, data.began) = (Some(file), by_itself, true);
    }

    /// Whether it is time to renew the file by itself.
    fn countries_are_due(&self) -> bool {
        let data = &self.awards.country_data;
        let asked = self.note_of(FILE_NOTE).asked;
        let after = match self.option(RENEW) {
            "At every start" if !data.began => 0.0,
            "Daily" => DAY,
            "Weekly" => 7.0 * DAY,
            "Monthly" => 30.0 * DAY,
            _ => return false,
        };
        let now = now();
        now - asked > after
            && data.loading.is_none()
            && data.failed.is_none_or(|f| now - f > DAY / 4.0)
    }

    pub fn take_country_file(&mut self) -> bool {
        if self.countries_are_due() {
            self.load_countries(true);
        }
        let data = &mut self.awards.country_data;
        let Some(result) = &data.loading else {
            return false;
        };
        let result = match result.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("the download broke off".into()),
            Ok(result) => result,
        };
        data.loading = None;
        let by_itself = data.by_itself;
        let done = result.and_then(|answer| {
            let folder = folder().ok_or("there is no home folder")?;
            let mut note = self.note_of(FILE_NOTE);
            note.asked = now();
            let is_new = match answer {
                Some((text, modified)) => {
                    note.modified = modified;
                    let version = Countries::read(&text)?.version().to_string();
                    let other = version != self.countries().version();
                    if other {
                        take_new(&folder, &text)?;
                        self.set_note(CHOSEN_NOTE, Note::default())?;
                    }
                    other
                }
                None => false,
            };
            self.set_note(FILE_NOTE, note)?;
            Ok(is_new)
        });
        self.awards.country_data.failed = done.is_err().then(now);
        match done {
            Ok(true) => {
                self.awards.forget_countries();
                self.say(format!(
                    "The country file is new. {}",
                    self.country_file_words()
                ));
            }
            Ok(false) if by_itself => {}
            Ok(false) => self.say("This is the newest country file already"),
            Err(e) => self.complain("callbook", format!("The country file was not loaded: {e}")),
        }
        true
    }

    // Callsigns that the person knows better

    /// The special callsigns, each with its place in the file, for what is being looked for.
    pub fn special_calls(&self) -> Vec<(usize, Exception)> {
        let find = self.text(FIND_OWN).trim().to_uppercase();
        let countries = self.countries();
        let fits = |e: &&(usize, Exception)| {
            let name = countries.known(e.1.dxcc).map_or("", |c| c.name.as_str());
            [&e.1.call, &e.1.iota, &e.1.manager]
                .iter()
                .any(|t| t.to_uppercase().contains(&find))
                || name.to_uppercase().contains(&find)
        };
        let all: Vec<_> = countries.own().iter().cloned().enumerate().collect();
        all.iter().filter(fits).cloned().collect()
    }

    /// What is wrong with the file, or how many there are.
    pub fn special_words(&self) -> String {
        let count = self.countries().own().len();
        match &*self.awards.country_data.wrong.borrow() {
            Some(wrong) => format!("{OWN_FILE}: {wrong}"),
            None => format!("{count} special callsigns"),
        }
    }

    fn keep_special(&mut self, all: Vec<Exception>) -> Result<(), String> {
        self.countries();
        if let Some(wrong) = &*self.awards.country_data.wrong.borrow() {
            // Writing it again would lose what somebody typed there.
            return Err(format!("Correct the file {OWN_FILE} first: {wrong}"));
        }
        let folder = folder().ok_or("there is no home folder")?;
        let former = self.countries().own().to_vec();
        keep(&folder, OWN_FILE, &Exception::write_all(&all))?;
        self.awards.country_data.former = Some(former);
        self.awards.forget_countries();
        Ok(())
    }

    /// Adds a special callsign, or puts it in the place of another one.
    pub fn put_special(&mut self, at: Option<usize>, new: Exception) -> Result<(), String> {
        new.check()?;
        if new.dxcc > 0 && self.countries().known(new.dxcc).is_none() {
            return Err(format!("There is no country with the number {}", new.dxcc));
        }
        let mut all = self.countries().own().to_vec();
        match at.and_then(|at| all.get_mut(at)) {
            Some(old) => *old = new,
            None => all.push(new),
        }
        self.keep_special(all)
    }

    pub fn delete_special(&mut self, at: usize) -> Result<(), String> {
        let mut all = self.countries().own().to_vec();
        if at >= all.len() {
            return Err("This callsign is gone already".into());
        }
        all.remove(at);
        self.keep_special(all)?;
        self.clear_special();
        Ok(())
    }

    /// Switches one of them on or off, or all of them.
    pub fn activate_special(&mut self, at: Option<usize>, on: bool) -> Result<(), String> {
        let mut all = self.countries().own().to_vec();
        for (i, e) in all.iter_mut().enumerate() {
            if at.is_none_or(|at| at == i) {
                e.active = on;
            }
        }
        self.keep_special(all)
    }

    pub fn can_undo_special(&self) -> bool {
        self.awards.country_data.former.is_some()
    }

    /// Takes back the last change. Doing it twice changes nothing.
    pub fn undo_special(&mut self) {
        if let Some(former) = self.awards.country_data.former.take() {
            let done = self.keep_special(former);
            self.clear_special();
            self.or_say(done);
        }
    }

    /// Reads the file again, after somebody has changed or replaced it.
    pub fn read_special_again(&mut self) {
        self.awards.forget_countries();
        self.clear_special();
        self.say(self.special_words());
    }

    /// What is known about a callsign from the lists of this file, with a name for each: the days of the country and
    /// what the person noted.
    pub fn country_facts(&self, call: &str) -> Vec<(&'static str, String)> {
        let countries = self.countries();
        let day = date_at(now()).replace('-', "").parse().unwrap_or(0);
        let place = countries.find_on(call, day);
        let mut all = Vec::new();
        if let Some(entity) = place.map(|p| p.entity) {
            for (name, day) in [
                ("Counts since", entity.start),
                ("Counted until", entity.end),
            ] {
                all.extend(day.map(|d| (name, day_words(d))));
            }
        }
        if let Some(own) = countries.exception(call, day) {
            let days = match (own.from, own.to) {
                (0, 0) => "For good".to_string(),
                (from, to) => format!("{} – {}", day_words(from), day_words(to)),
            };
            all.push(("Special callsign", days));
            for (name, text) in [("Island", &own.iota), ("QSL manager", &own.manager)] {
                if !text.is_empty() {
                    all.push((name, text.clone()));
                }
            }
        }
        all
    }

    /// The number of a country by its number, its prefix, its name or a callsign from there.
    pub fn country_named(&self, text: &str) -> Result<u16, String> {
        let text = text.trim();
        let countries = self.countries();
        if let Ok(number) = text.parse::<u16>() {
            let known = number == 0 || countries.known(number).is_some();
            return known
                .then_some(number)
                .ok_or(format!("There is no country with the number {number}"));
        }
        let all = || countries.entities().iter().chain(countries.deleted());
        let prefix = all().find(|e| e.prefix.eq_ignore_ascii_case(text));
        let name = || all().find(|e| e.name.eq_ignore_ascii_case(text));
        let part = || {
            let text = text.to_lowercase();
            let mut some = all().filter(|e| e.name.to_lowercase().contains(&text));
            let first = some.next().filter(|_| text.len() > 2);
            first.filter(|_| some.next().is_none())
        };
        let found = prefix.or_else(name).or_else(part).map(|e| e.number);
        found
            // Letters such as Atlantis begin like a callsign too.
            .or_else(|| {
                let call = Some(text).filter(|t| crate::lookup::is_call(t))?;
                countries.find(call).map(|p| p.entity.number)
            })
            .ok_or(format!("There is no country \"{text}\""))
    }

    /// The special callsign that stands in the form.
    fn typed_special(&self) -> Result<Exception, String> {
        let text = |name: &str| self.text(name).trim().to_string();
        let day = |name: &str| {
            day_in(self.text(name))
                .ok_or(format!("\"{}\" is no day such as 2026-01-31", text(name)))
        };
        let zone = |name: &str| match text(name) {
            t if t.is_empty() => Ok(None),
            t => t
                .parse()
                .map(Some)
                .map_err(|_| format!("\"{t}\" is no zone")),
        };
        if text(COUNTRY).is_empty() {
            return Err("Enter a country, or 0 for none".into());
        }
        let changing = self.awards.country_data.changing;
        let countries = self.countries();
        let before = changing.and_then(|at| countries.own().get(at));
        Ok(Exception {
            call: text(CALL).to_uppercase(),
            dxcc: self.country_named(&text(COUNTRY))?,
            from: day(FROM)?,
            to: day(TO)?,
            cq: zone(CQ)?,
            itu: zone(ITU)?,
            iota: text(ISLAND).to_uppercase(),
            manager: text(MANAGER),
            active: before.is_none_or(|b| b.active),
        })
    }

    /// Saves what stands in the form.
    pub fn save_special(&mut self) {
        let new = self.typed_special();
        let done = new.and_then(|new| {
            let words = format!("{} is saved", new.call);
            self.put_special(self.awards.country_data.changing, new)?;
            self.clear_special();
            Ok(words)
        });
        self.tell(done);
    }

    /// Puts one of them into the form.
    pub fn change_special(&mut self, at: usize) {
        let countries = self.countries();
        let Some(e) = countries.own().get(at) else {
            return;
        };
        let zone = |z: Option<u8>| z.map_or(String::new(), |z| z.to_string());
        let country = countries.known(e.dxcc);
        for (name, text) in [
            (CALL, e.call.clone()),
            (COUNTRY, country.map_or("0".into(), |c| c.name.clone())),
            (FROM, day_words(e.from)),
            (TO, day_words(e.to)),
            (CQ, zone(e.cq)),
            (ITU, zone(e.itu)),
            (ISLAND, e.iota.clone()),
            (MANAGER, e.manager.clone()),
        ] {
            self.texts.insert(name, text);
        }
        self.awards.country_data.changing = Some(at);
    }

    /// Empties the form.
    pub fn clear_special(&mut self) {
        for (name, ..) in FORM {
            self.texts.insert(name, String::new());
        }
        self.awards.country_data.changing = None;
        self.editing = None;
    }

    // The list of countries

    /// Opens the view of all countries with one of its [`PARTS`].
    pub fn show_countries(&mut self, part: usize) {
        self.show(Screen::Awards);
        self.close_lookup();
        self.options.insert(PART, PARTS[part]);
        // The switch of the screen with the awards, see `awards.rs`.
        self.options.insert("Awards view", "Countries");
        if self.phone.on {
            self.open_countries(part);
        }
    }

    fn prefix_words(&self) -> Prefixes {
        let countries = self.countries();
        let mut kept = self.awards.country_data.prefixes.borrow_mut();
        if let Some((_, all)) = kept.as_ref().filter(|k| k.0 == countries.version()) {
            return all.clone();
        }
        let all = countries.prefixes().into_iter();
        let all = Rc::new(all.map(|(n, p)| (n, p.join(" ").into())).collect());
        *kept = Some((countries.version().into(), Rc::clone(&all)));
        all
    }

    /// The countries that fit what is chosen and looked for, in the chosen order.
    pub fn country_lines(&self) -> Rc<Vec<CountryLine>> {
        let chosen = Chosen {
            find: self.text(FIND).into(),
            shown: self.option(SHOWN),
            order: self.option(ORDER),
            log: self.award_log(),
            countries: self.countries(),
            wanted: self.note_of(Roster::ClubLog.label()).asked,
        };
        let mut kept = self.awards.country_data.lines.borrow_mut();
        if let Some((_, lines)) = kept.as_ref().filter(|k| k.0.is_same(&chosen)) {
            return lines.clone();
        }
        let lines = self.countries_like(&chosen.find, chosen.shown, chosen.order);
        let lines = Rc::new(lines);
        *kept = Some((chosen, lines.clone()));
        lines
    }

    /// The country that is open beside the list: the one that was touched, or the only one that was found.
    pub fn open_country(&self) -> Option<CountryLine> {
        if let Some(number) = self.awards.country_data.open {
            let all = self.countries_like(&number.to_string(), "All", ORDERS[0]);
            return all.into_iter().find(|l| l.entity.number == number);
        }
        let lines = self.country_lines();
        (lines.len() == 1).then(|| lines[0].clone())
    }

    /// Opens a country beside the list, or closes it if it was open.
    pub fn choose_country(&mut self, number: u16) {
        let open = &mut self.awards.country_data.open;
        *open = (*open != Some(number)).then_some(number);
        self.options.insert(PART, PARTS[0]);
    }

    /// Everything about a country, with a name for each.
    pub fn about_country(&self, line: &CountryLine) -> Vec<(&'static str, String)> {
        let e = &line.entity;
        let degrees = |value: f64, [plus, minus]: [&str; 2]| {
            let side = if value < 0.0 { minus } else { plus };
            format!("{:.1}\u{b0} {side}", value.abs())
        };
        let mut all = vec![
            (
                "Status",
                if line.deleted { "Deleted" } else { "Active" }.into(),
            ),
            ("DXCC number", e.number.to_string()),
            ("Prefix", e.prefix.clone()),
            ("Continent", e.continent.clone()),
            ("CQ zone", e.cq.to_string()),
            ("ITU zone", e.itu.to_string()),
            (
                "Place",
                format!(
                    "{} {}",
                    degrees(e.latitude, ["N", "S"]),
                    degrees(e.longitude, ["E", "W"])
                ),
            ),
        ];
        all.extend(self.sun_there((e.latitude, e.longitude)));
        for (name, day) in [("First day", e.start), ("Last day", e.end)] {
            all.extend(day.map(|d| (name, day_words(d))));
        }
        all.extend(line.most_wanted.map(|w| ("Most wanted", w.to_string())));
        let best = match line.marks.ever {
            Status::New => "Not worked",
            other => other.label(),
        };
        all.push(("In your logbook", best.into()));
        all
    }

    /// A special callsign in words: its country, its days and what else is noted.
    pub fn special_about(&self, e: &Exception) -> String {
        let countries = self.countries();
        let country = countries.known(e.dxcc).map(|c| c.name.clone());
        let mut all = vec![country.unwrap_or("No country".into())];
        match (e.from, e.to) {
            (0, 0) => {}
            (from, 0) => all.push(format!("from {}", day_words(from))),
            (0, to) => all.push(format!("until {}", day_words(to))),
            (from, to) => all.push(format!("{} – {}", day_words(from), day_words(to))),
        }
        all.push(e.iota.clone());
        if !e.manager.is_empty() {
            all.push(format!("QSL through {}", e.manager));
        }
        all.retain(|w| !w.is_empty());
        all.join(", ")
    }

    pub fn countries_like(&self, find: &str, shown: &str, order: &str) -> Vec<CountryLine> {
        let countries = self.countries();
        let prefixes = self.prefix_words();
        let log = self.award_log();
        let find = find.trim().to_uppercase();
        let here = is_call(&find).then(|| countries.find(&find)).flatten();
        let here = here.map(|p| p.entity.number);
        let found = |e: &Entity| match here {
            Some(number) => e.number == number,
            None if find.is_empty() => true,
            None => {
                let prefixes = prefixes.get(&e.number).map_or("", |p| &**p);
                e.number.to_string() == find
                    || e.prefix.starts_with(&find)
                    || prefixes.split(' ').any(|p| p == find)
                    || find.len() > 1 && e.name.to_uppercase().contains(&find)
            }
        };
        let current = countries.entities().iter().map(|e| (e, false));
        let deleted = countries.deleted().iter().map(|e| (e, true));
        let mut all: Vec<CountryLine> = current
            .chain(deleted)
            .filter(|(e, deleted)| {
                found(e)
                    && match shown {
                        "All" => true,
                        "Deleted" => *deleted,
                        // Somebody who types a callsign wants to see it, whatever is chosen.
                        _ => !deleted || here.is_some(),
                    }
            })
            .map(|(e, deleted)| {
                let key = e.number.to_string();
                let mut bands: Vec<(&'static str, Status)> = Vec::new();
                for (band, _, status) in log.worked.places(Kind::Entity, &key) {
                    match bands.iter_mut().find(|b| b.0 == band) {
                        Some(known) => known.1 = known.1.max(status),
                        None => bands.push((band, status)),
                    }
                }
                CountryLine {
                    deleted,
                    prefixes: prefixes.get(&e.number).cloned().unwrap_or_default(),
                    marks: log.worked.marks(Kind::Entity, &key, None, None),
                    bands,
                    most_wanted: self.most_wanted(e.number),
                    entity: e.clone(),
                }
            })
            .filter(|line| match shown {
                "Not worked" => line.marks.ever == Status::New,
                "Not confirmed" => line.marks.ever != Status::Confirmed,
                "Confirmed" => line.marks.ever == Status::Confirmed,
                _ => true,
            })
            .collect();
        all.sort_by(|a, b| {
            let (x, y) = (&a.entity, &b.entity);
            let first = match order {
                "Prefix" => x.prefix.cmp(&y.prefix),
                "Number" => x.number.cmp(&y.number),
                "CQ zone" => x.cq.cmp(&y.cq),
                "ITU zone" => x.itu.cmp(&y.itu),
                "Continent" => x.continent.cmp(&y.continent),
                "First day" => x.start.cmp(&y.start),
                "Last day" => x.end.cmp(&y.end),
                "Most wanted" => a
                    .most_wanted
                    .unwrap_or(u16::MAX)
                    .cmp(&b.most_wanted.unwrap_or(u16::MAX)),
                _ => std::cmp::Ordering::Equal,
            };
            first.then_with(|| x.name.cmp(&y.name))
        });
        all
    }

    // The tools

    pub fn country_json(&self, line: &CountryLine) -> Value {
        let e = &line.entity;
        let day = |d: Option<u32>| d.map(day_words);
        let bands = line.bands.iter();
        let bands: serde_json::Map<String, Value> = bands
            .map(|(b, s)| (b.to_string(), s.label().into()))
            .collect();
        json!({
            "dxcc": e.number, "name": e.name, "prefix": e.prefix, "deleted": line.deleted,
            "continent": e.continent, "cq_zone": e.cq, "itu_zone": e.itu,
            "latitude": e.latitude, "longitude": e.longitude,
            "start": day(e.start), "end": day(e.end), "prefixes": &*line.prefixes,
            "status": line.marks.ever.label(), "bands": bands, "most_wanted": line.most_wanted,
            "page": wikipedia(&e.name),
        })
    }

    pub fn special_json(&self) -> Value {
        let one = |(at, e): (usize, &Exception)| {
            json!({
                "id": at, "callsign": e.call, "dxcc": e.dxcc,
                "from": day_words(e.from), "to": day_words(e.to), "cq_zone": e.cq, "itu_zone": e.itu,
                "iota": e.iota, "qsl_manager": e.manager, "active": e.active,
            })
        };
        let countries = self.countries();
        let all: Vec<Value> = countries.own().iter().enumerate().map(one).collect();
        json!({
            "special_callsigns": all, "note": self.special_words(),
            "country_file": self.country_file_words(), "country_file_before": self.former_country_file(),
            "country_file_renewal": self.option(RENEW),
        })
    }

    /// Changes the special callsigns as an assistant asks for it.
    pub fn special_command(&mut self, given: &Value) -> Result<(), String> {
        let text = |name: &str| match &given[name] {
            Value::String(t) => t.trim().to_string(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        let at = given["id"].as_u64().map(|id| id as usize);
        if at.is_some_and(|at| at >= self.countries().own().len()) {
            return Err("There is no special callsign with this id".into());
        }
        match text("action").as_str() {
            "delete" => return self.delete_special(at.ok_or("delete needs an id")?),
            "activate" => return self.activate_special(at, true),
            "deactivate" => return self.activate_special(at, false),
            "" | "save" => {}
            other => {
                return Err(format!(
                    "There is no action \"{other}\". Possible: save, delete, activate, deactivate"
                ));
            }
        }
        let day = |name: &str| day_in(&text(name)).ok_or(format!("{name} is no day"));
        let zone = |name: &str| match text(name) {
            t if t.is_empty() => Ok(None),
            t => t
                .parse()
                .map(Some)
                .map_err(|_| format!("{name} is no zone")),
        };
        if text("dxcc").is_empty() {
            return Err("A special callsign needs dxcc: the number, prefix or name".into());
        }
        let new = Exception {
            call: text("callsign").to_uppercase(),
            dxcc: self.country_named(&text("dxcc"))?,
            from: day("from")?,
            to: day("to")?,
            cq: zone("cq_zone")?,
            itu: zone("itu_zone")?,
            iota: text("iota").to_uppercase(),
            manager: text("qsl_manager"),
            active: given["active"].as_bool().unwrap_or(true),
        };
        self.put_special(at, new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(version: &str) -> String {
        format!("VE,Canada,1,NA,5,9,44.35,78.75,5.0,VE =VER{version};")
    }

    #[test]
    fn the_file_before_comes_back() {
        let folder = std::env::temp_dir().join(perfect_sdr_logbook::new_id());
        std::fs::create_dir_all(&folder).unwrap();
        let both =
            || [COUNTRY_FILE, FORMER_FILE].map(|n| version_of(&folder.join(n)).unwrap_or_default());
        take_new(&folder, &file("20260101")).unwrap();
        assert_eq!(both(), ["20260101", ""]);
        // Back to the one that came with the app, and forward again.
        swap(&folder).unwrap();
        assert_eq!(both(), ["", "20260101"]);
        swap(&folder).unwrap();
        take_new(&folder, &file("20260201")).unwrap();
        assert_eq!(both(), ["20260201", "20260101"]);
        swap(&folder).unwrap();
        assert_eq!(both(), ["20260101", "20260201"]);
        swap(&folder).unwrap();
        swap(&folder).unwrap();
        take_new(&folder, &file("20260301")).unwrap();
        assert_eq!(both(), ["20260301", "20260101"]);
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(version_words("20261224"), "Of 2026-12-24");
    }

    #[test]
    fn every_country_has_a_page() {
        let end = |name| wikipedia(name).rsplit('=').next().unwrap().to_string();
        assert_eq!(end("Fed. Rep. of Germany"), "Germany");
        assert_eq!(end("St. Lucia"), "Saint+Lucia");
        assert_eq!(end("Cote d'Ivoire"), "Cote+d%27Ivoire");
        let all = Countries::default();
        for e in all.entities().iter().chain(all.deleted()) {
            assert!(!wikipedia(&e.name).contains(' '), "{}", e.name);
        }
    }
}
