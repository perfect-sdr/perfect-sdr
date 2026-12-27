// SPDX-License-Identifier: MPL-2.0

//! What of the world is in the logbook: countries, awards, and what a contact with somebody would be worth.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use perfect_sdr_entity::{
    Award, BANDS, Class, Countries, Filter, Known, List, Proofs, Qso, SATELLITE, Score, Standing,
    Status, Tally, Way, Worked, band_name, built_in,
};
use perfect_sdr_logbook::band_of;
use serde_json::{Value, json};

use crate::lookup::{Facts, fetch};
use crate::orbit_data::keep;
use crate::own::made_as;
use crate::station::Station;

/// The award that is open.
pub const AWARD: &str = "Award";
pub const BAND: &str = "Award band";
pub const MODE: &str = "Award mode";
/// Which lines of the award are shown.
pub const SHOWN: &str = "Award lines";
pub const ALL: &str = "All";
pub const MISSING: &str = "Missing";
pub const SHOWN_CHOICES: &[&str] = &[ALL, MISSING, "Worked", "Confirmed"];

/// The newest country file, if the person has loaded one.
pub const COUNTRY_FILE: &str = "cty.csv";
/// More lines than anybody reads.
const MOST_LINES: usize = 500;

/// Where own awards, the country file and the lists are. It is made if it is not there.
pub fn folder() -> Option<PathBuf> {
    let folder = crate::config::folder()?.join("awards");
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

fn kept_name(list: List) -> String {
    format!("{}.tsv", list.label().to_lowercase())
}

/// The bands that can be chosen.
pub fn bands() -> Vec<&'static str> {
    let ends = |all| std::iter::once(all);
    ends(ALL).chain(BANDS).chain(ends(SATELLITE)).collect()
}

pub fn modes() -> Vec<&'static str> {
    let kinds = Class::ALL.map(Class::label);
    std::iter::once(ALL).chain(kinds).collect()
}

/// The contacts of one own callsign, or of all, ready to be counted.
pub struct Log {
    /// The callsign that chose the contacts.
    only: Option<&'static str>,
    pub contacts: Vec<Qso>,
    pub worked: Worked,
    /// What counted as confirmed.
    proofs: Proofs,
    /// What was counted already, by award.
    counted: RefCell<HashMap<(String, Filter), Rc<Tally>>>,
}

type Names = Rc<BTreeMap<String, Known>>;

/// What is read once and then kept.
#[derive(Default)]
pub struct Awards {
    countries: RefCell<Option<Rc<Countries>>>,
    log: RefCell<Option<Rc<Log>>>,
    /// The awards, and what is wrong with files of the person.
    all: RefCell<Option<Rc<(Vec<Award>, Vec<String>)>>>,
    names: RefCell<HashMap<List, Option<Names>>>,
    loading: Option<(List, Receiver<Result<usize, String>>)>,
}

impl Awards {
    /// The logbook has changed.
    pub fn forget(&mut self) {
        self.log.take();
    }

    pub fn forget_countries(&mut self) {
        self.countries.take();
        self.log.take();
    }
}

/// One line of an award.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub key: String,
    pub name: String,
    pub status: Status,
    /// How it stands on each band of the tally, and with which contact.
    pub cells: Vec<Option<(Status, String)>>,
}

/// The number of a score in words, such as "31 of 100".
pub fn score_words(score: &Score) -> String {
    match score.need {
        Some(need) => format!("{} of {need}", score.confirmed),
        None => score.worked.to_string(),
    }
}

/// Loads a list of its owner and keeps what is needed of it.
fn load(list: List, url: &str, folder: &std::path::Path) -> Result<usize, String> {
    // They have up to 25 MB.
    let (status, text) = fetch(url, None, Duration::from_secs(300))?;
    if status != 200 {
        return Err(format!("it answered with error {status}"));
    }
    let all = list.read(&text)?;
    keep(folder, &kept_name(list), &List::write(&all))?;
    Ok(all.len())
}

impl Station {
    /// The countries of the world with their prefixes and zones.
    pub fn countries(&self) -> Rc<Countries> {
        let mut kept = self.awards.countries.borrow_mut();
        let read = || {
            let usual = Countries::default();
            let newer = folder().and_then(|f| std::fs::read_to_string(f.join(COUNTRY_FILE)).ok());
            let newer = newer.and_then(|text| Countries::read(&text).ok());
            // An update of the app can have a newer one than the person loaded.
            let newer = newer.filter(|n| n.version() > usual.version());
            Rc::new(newer.unwrap_or(usual))
        };
        kept.get_or_insert_with(read).clone()
    }

    /// The contacts that the logbook shows for the callsign in use, and what was worked with them.
    pub fn award_log(&self) -> Rc<Log> {
        let (only, proofs) = (self.only_logged_as(), self.proofs());
        if let Some(log) = self.awards.log.borrow().as_ref()
            && log.only == only
            && log.proofs == proofs
        {
            return log.clone();
        }
        let first = self.first_callsign();
        let countries = self.countries();
        let shown = self.contacts.iter();
        let shown = shown.filter(|c| only.is_none_or(|only| made_as(c, &first) == only));
        let contacts: Vec<Qso> = shown
            .filter_map(|c| Some(Qso::new(&c.id, self.entry(&c.id)?, &countries)))
            .collect();
        let worked = Worked::with(&contacts, proofs);
        let log = Rc::new(Log {
            only,
            contacts,
            worked,
            proofs,
            counted: RefCell::default(),
        });
        *self.awards.log.borrow_mut() = Some(log.clone());
        log
    }

    /// What a contact with a callsign on this frequency in Hz and in this mode would be worth: whether its country, the
    /// country on the band, and so on are new, worked or confirmed. It only reads, and is fast enough for every line of
    /// a list while it is drawn. A mode that is not known, such as "", leaves the kind of mode out.
    pub fn standing(&self, call: &str, frequency: f64, mode: &str) -> Standing {
        let log = self.award_log();
        let on = band_of(frequency).and_then(band_name);
        log.worked
            .standing(&self.countries(), call, on, Class::of(mode))
    }

    // Awards

    /// All awards, and what is wrong with own files.
    pub fn awards(&self) -> Rc<(Vec<Award>, Vec<String>)> {
        let read = || {
            let (mut all, mut wrong) = (built_in(), Vec::new());
            let files = folder().and_then(|f| std::fs::read_dir(f).ok());
            let files = files.into_iter().flatten().flatten().map(|f| f.path());
            let mut files: Vec<PathBuf> = files
                .filter(|p| p.extension().is_some_and(|e| e == "toml"))
                .collect();
            files.sort();
            for path in files {
                let id = path.file_stem().unwrap_or_default().to_string_lossy();
                let text = std::fs::read_to_string(&path).map_err(|e| e.to_string());
                match text.and_then(|t| Award::read(&id, &t)) {
                    // One with the name of a built-in award takes its place.
                    Ok(new) => match all.iter_mut().find(|a| a.id == new.id) {
                        Some(old) => *old = new,
                        None => all.push(new),
                    },
                    Err(e) => wrong.push(format!("{id}.toml: {e}")),
                }
            }
            Rc::new((all, wrong))
        };
        let mut kept = self.awards.all.borrow_mut();
        kept.get_or_insert_with(read).clone()
    }

    /// Reads the own award files again.
    pub fn renew_awards(&mut self) -> String {
        self.awards.all.take();
        self.awards.forget();
        self.own_awards_words()
    }

    pub fn award(&self, id: &str) -> Option<Award> {
        let all = self.awards();
        let same = |a: &&Award| a.id == id || a.short.eq_ignore_ascii_case(id);
        all.0.iter().find(same).cloned()
    }

    /// The award that is open on the screen.
    pub fn open_award(&self) -> Option<Award> {
        self.award(self.text(AWARD))
    }

    pub fn award_filter(&self) -> Filter {
        Filter {
            band: band_name(self.option(BAND)),
            class: Class::named(self.option(MODE)),
        }
    }

    pub fn tally(&self, award: &Award, filter: Filter) -> Rc<Tally> {
        let log = self.award_log();
        let key = (award.id.clone(), filter);
        if let Some(tally) = log.counted.borrow().get(&key) {
            return tally.clone();
        }
        let names = award.list.and_then(|l| self.names_of(l));
        let countries = self.countries();
        let tally = Rc::new(award.count(&log.contacts, filter, &countries, names.as_deref()));
        log.counted.borrow_mut().insert(key, tally.clone());
        tally
    }

    /// The lines of an award: what was worked, and what is missing.
    pub fn award_lines(&self, award: &Award, tally: &Tally, shown: &str) -> Vec<Line> {
        let names = award.list.and_then(|l| self.names_of(l));
        let countries = self.countries();
        let name = |key: &str| award.name_of(key, &countries, names.as_deref());
        let mut lines: Vec<Line> = Vec::new();
        if shown != MISSING {
            for (key, cells) in &tally.items {
                let status = tally.status(key);
                let fits = match shown {
                    "Worked" => status == Status::Worked,
                    "Confirmed" => status == Status::Confirmed,
                    _ => true,
                };
                if fits {
                    let cell = |b: &&str| cells.get(*b).map(|c| (c.status, c.contact.clone()));
                    lines.push(Line {
                        key: key.clone(),
                        name: name(key),
                        status,
                        cells: tally.bands.iter().map(cell).collect(),
                    });
                }
            }
        }
        if matches!(shown, ALL | MISSING) {
            lines.extend(tally.missing.iter().map(|key| Line {
                key: key.clone(),
                name: name(key),
                status: Status::New,
                cells: vec![None; tally.bands.len()],
            }));
        }
        // Numbers of countries say nothing to anybody, and 10 comes after 9.
        let by_name = award.items.is_empty() && lines.iter().all(|l| !l.name.is_empty());
        lines.sort_by_cached_key(|l| match (by_name, l.key.parse::<u32>()) {
            (true, _) => (0, l.name.clone()),
            (false, Ok(number)) => (number, String::new()),
            (false, Err(_)) => (0, l.key.clone()),
        });
        lines
    }

    /// What stands beside the bar of an award.
    pub fn award_words(&self, award: &Award, tally: &Tally) -> String {
        let Some(first) = tally.scores.first() else {
            return String::new();
        };
        if award.each_band {
            let done = tally.scores.iter().filter(|s| s.is_done()).count();
            return format!("{done} of {} bands", tally.scores.len());
        }
        match (first.band, award.confirm.is_empty()) {
            ("", _) => score_words(first),
            (band, _) => format!("{} on {band}", score_words(first)),
        }
    }

    /// How far an award is, from 0 to 1.
    pub fn award_part(&self, award: &Award, tally: &Tally) -> f32 {
        // A collection without an end is not on the way to anything.
        let aims = tally.scores.iter().filter(|s| s.need.is_some());
        let parts = aims.map(Score::part);
        match award.each_band {
            true => parts.sum::<f32>() / tally.scores.len().max(1) as f32,
            false => parts.fold(0.0, f32::max),
        }
    }

    /// Shows the contact of a line in the logbook.
    pub fn show_award_contact(&mut self, id: &str) {
        if let Some(at) = self.contacts.iter().position(|c| c.id == id) {
            self.contact = at;
            self.show(crate::station::Screen::Logbook);
        }
    }

    /// The words and what they mean for each fact about a callsign that is known.
    pub fn fact_words(&self, f: &Facts) -> Vec<(&'static str, String)> {
        let mut all = Vec::new();
        let mut add = |name, text: String| {
            if !text.is_empty() {
                all.push((name, text));
            }
        };
        let number = |n: Option<u8>| n.map_or(String::new(), |n| n.to_string());
        if f.country.is_empty() {
            add("Country", "No country in the list has it".into());
        } else {
            add("Country", format!("{}, {}", f.country, f.prefix));
        }
        add("Continent", f.continent.clone());
        add("CQ zone", number(f.cq));
        add("ITU zone", number(f.itu));
        if let Some(way) = f.way {
            let about = if f.exact { "" } else { "About " };
            let words = |w: Way| format!("{:.0} km, {:.0}\u{b0}", w.km, w.bearing);
            add("Way", format!("{about}{}", words(way)));
            add("Long way", format!("{about}{}", words(way.long())));
        }
        if let Some(p) = f.person.as_deref() {
            let yes = |known: Option<bool>| match known {
                Some(true) => "Yes".to_string(),
                Some(false) => "No".into(),
                None => String::new(),
            };
            add("Grid of the station", p.grid.clone());
            add("State", p.state.clone());
            add("County", p.county.clone());
            add("DOK", p.dok.clone());
            add("Island", p.iota.clone());
            add("QSL through", p.manager.clone());
            add("LoTW", yes(p.lotw));
            add("eQSL", yes(p.eqsl));
            add("Bureau", yes(p.bureau));
        }
        all
    }

    /// What a contact with a callsign would bring, in words. Empty if it brings nothing new.
    pub fn worth_words(&self, s: &Standing) -> &'static str {
        match s {
            _ if s.entity.is_none() => "",
            s if s.country == Status::New => "New country",
            s if s.zone == Status::New => "New zone",
            s if s.band == Status::New => "New country on this band",
            s if s.mode == Status::New => "New country in this mode",
            s if s.country == Status::Worked => "Country not confirmed yet",
            _ => "",
        }
    }

    pub fn own_awards_words(&self) -> String {
        let all = self.awards();
        match all.1.first() {
            Some(wrong) => wrong.clone(),
            None => format!("{} awards", all.0.len()),
        }
    }

    // Names of islands, parks and summits

    pub fn names_of(&self, list: List) -> Option<Names> {
        let mut all = self.awards.names.borrow_mut();
        let read = || {
            let text = std::fs::read_to_string(folder()?.join(kept_name(list))).ok()?;
            Some(Rc::new(List::read_kept(&text)))
        };
        all.entry(list).or_insert_with(read).clone()
    }

    pub fn is_loading_names(&self) -> Option<List> {
        self.awards.loading.as_ref().map(|l| l.0)
    }

    /// Loads the names of a program from its owner.
    pub fn load_names(&mut self, list: List) -> Result<(), String> {
        if self.awards.loading.is_some() {
            return Err("Another list is being loaded".into());
        }
        let folder = folder().ok_or("there is no home folder")?;
        let url = match &self.lookup.server {
            Some(server) => format!("{server}/{}", list.label()),
            None => list.address().into(),
        };
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(load(list, &url, &folder));
        });
        self.awards.loading = Some((list, result));
        Ok(())
    }

    pub fn follow_awards(&mut self) -> bool {
        let Some((list, result)) = &self.awards.loading else {
            return false;
        };
        let list = *list;
        let result = match result.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("the download broke off".into()),
            Ok(result) => result,
        };
        self.awards.loading = None;
        self.awards.names.borrow_mut().remove(&list);
        // The points of summits are in it.
        self.awards.forget();
        match result {
            Ok(count) => self.say(format!("{count} names of {} are here", list.label())),
            Err(e) => self.complain(
                "awards",
                format!("The list of {} was not loaded: {e}", list.label()),
            ),
        }
        true
    }

    // The tool

    fn award_json(&self, award: &Award, filter: Filter) -> Value {
        let tally = self.tally(award, filter);
        let scores: Vec<Value> = tally
            .scores
            .iter()
            .map(|s| json!({"band": s.band, "worked": s.worked, "confirmed": s.confirmed, "need": s.need}))
            .collect();
        json!({
            "id": award.id, "name": award.name, "short": award.short, "scores": scores,
            "reached": tally.is_done(award), "missing": tally.missing.len(),
        })
    }

    pub fn awards_state(&self, filter: Filter) -> Value {
        let all = self.awards();
        let list = |l: List| {
            json!({"name": l.label(), "entries": self.names_of(l).map(|n| n.len()),
                "loading": self.is_loading_names() == Some(l)})
        };
        json!({
            "awards": all.0.iter().map(|a| self.award_json(a, filter)).collect::<Vec<_>>(),
            "problems": all.1,
            "own_award_files": folder(),
            "lists": List::ALL.map(list),
            "country_file": self.country_file_words(),
        })
    }

    pub fn award_state(&self, award: &Award, filter: Filter, shown: &str) -> Value {
        let tally = self.tally(award, filter);
        let lines = self.award_lines(award, &tally, shown);
        let all: Vec<Value> = lines
            .iter()
            .take(MOST_LINES)
            .map(|l| {
                let bands = tally.bands.iter().zip(&l.cells);
                let bands: serde_json::Map<String, Value> = bands
                    .filter_map(|(b, c)| {
                        let (status, contact) = c.as_ref()?;
                        let cell = json!({"status": status.label(), "contact": contact});
                        Some((b.to_string(), cell))
                    })
                    .collect();
                json!({"key": l.key, "name": l.name, "status": l.status.label(), "bands": bands})
            })
            .collect();
        let mut state = self.award_json(award, filter);
        state["about"] = json!(award.about);
        state["rules"] = json!(award.link);
        state["lines"] = json!(all);
        state["lines_in_all"] = json!(lines.len());
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::web;

    #[test]
    fn keeps_only_what_is_needed_of_a_list() {
        let folder = std::env::temp_dir().join(perfect_sdr_logbook::new_id());
        std::fs::create_dir_all(&folder).unwrap();
        let csv = "\"reference\",\"name\",\"active\"\n\"US-0001\",\"Some, Park\",\"1\"\n";
        let (server, _) = web(vec![
            ("200 OK", csv),
            ("200 OK", "<html>"),
            ("404 Not Found", ""),
        ]);
        assert_eq!(load(List::Pota, &server, &folder), Ok(1));
        assert!(load(List::Pota, &server, &folder).is_err());
        assert!(load(List::Pota, &server, &folder).is_err());
        // What was there stays.
        let kept = std::fs::read_to_string(folder.join("pota.tsv")).unwrap();
        assert_eq!(List::read_kept(&kept)["US-0001"].name, "Some, Park");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
