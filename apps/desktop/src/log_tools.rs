// SPDX-License-Identifier: MPL-2.0

//! What the logbook can do besides writing contacts down: contests, files for contests and activities, changes to many
//! contacts, labels, whole backups, and contacts that come from other programs. `log_window.rs` shows it.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use perfect_sdr_logbook::contest::{Again, Session, padded, receive, send};
use perfect_sdr_logbook::link::{Listener, News, PORTS, Packet, Place as Port};
use perfect_sdr_logbook::{
    Activity, Backup, Contact as Entry, Fields, Filter, Known, Restore, Stats, activity, adif,
    cabrillo, fields, is_call, label, new_id, sheet, write_safely,
};
use perfect_sdr_orbit::Location;

use crate::files::{self, Folder};
use crate::forward::{self, Forward};
use crate::kml;
use crate::log_import::Arrived;
use crate::print;
use crate::records::{Ask, plural, today};
use crate::station::*;
use crate::tablet::quick_log::usual_report;

// Texts

pub const FIND: &str = "Find a field";
pub const VALUE: &str = "Value of the field";
pub const NEW_FIELD: &str = "Name of a new field";
pub const CHANGED: &str = "Field to change";
pub const CHANGED_TO: &str = "New value";
pub const CONTEST: &str = "Contest name";
pub const EXCHANGE: &str = "Exchange sent";
pub const SINCE: &str = "Contest since";
pub const HEARD: &str = "Contest line";
pub const CLUB: &str = "Contest club";
pub const SCORE: &str = "Claimed score";
pub const OPERATOR: &str = "Name in contest logs";
pub const LISTEN_ON: &str = "Ports for contacts";
pub const GROUP: &str = "Group address for contacts";
pub const PRINTER: &str = "Printer for cards";
pub const USED: &str = "Labels already used";
/// When the last backup was made by itself.
const LAST_BACKUP: &str = "Last backup";

/// They are for one moment only and are empty after a start.
pub const TYPED: [&str; 7] = [FIND, VALUE, NEW_FIELD, CHANGED, CHANGED_TO, HEARD, SCORE];

/// The other texts, with what is there at the start.
pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    let ports = PORTS.map(|p| p.to_string()).join(" ");
    let others = [
        CONTEST,
        SINCE,
        CLUB,
        OPERATOR,
        GROUP,
        PRINTER,
        USED,
        LAST_BACKUP,
    ];
    let empty = TYPED.into_iter().chain(others).chain(forward::TEXTS);
    empty
        .map(|name| (name, String::new()))
        .chain([(EXCHANGE, "#".into()), (LISTEN_ON, ports)])
}

// Options and switches

pub const AGAIN: &str = "Same station counts again";
pub const BY_ITSELF: &str = "Automatic backup";
pub const SHEET: &str = "Label sheet";
/// The contest is running: the lines above the logbook are read as callsign and exchange.
pub const RUNS: &str = "Contest";
pub const LISTENS: &str = "Contacts from other programs";
pub const OPEN: &str = "Also from other computers";

/// A phone has no other programs of this kind, so there it is always about other computers.
const ALONE: bool = cfg!(any(target_os = "ios", target_os = "android"));

pub fn options() -> impl Iterator<Item = (&'static str, &'static str)> {
    let first = |c: (&'static str, &'static [&'static str])| (c.0, c.1[0]);
    let some = [
        (AGAIN, Again::Band.label()),
        (BY_ITSELF, "Off"),
        (SHEET, label::SHEETS[0].name),
    ];
    some.into_iter()
        .chain(forward::OPTIONS)
        .chain(cabrillo::CATEGORIES.into_iter().map(first))
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    Some(match name {
        AGAIN => Again::ALL.map(Again::label).to_vec(),
        BY_ITSELF => vec!["Off", "Daily", "Weekly"],
        SHEET => label::SHEETS.map(|s| s.name).to_vec(),
        name if forward::entries(name).is_some() => return forward::entries(name),
        name => cabrillo::CATEGORIES
            .iter()
            .find(|c| c.0 == name)?
            .1
            .to_vec(),
    })
}

/// What a file can be made for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Form {
    Adif,
    Xml,
    /// A table for a spreadsheet.
    Table,
    Cabrillo,
    /// For Google Earth and other maps.
    Kml,
    GeoJson,
    For(Activity),
}

impl Form {
    pub const ALL: [Form; 9] = [
        Form::Adif,
        Form::Xml,
        Form::Table,
        Form::Cabrillo,
        Form::Kml,
        Form::GeoJson,
        Form::For(Activity::Pota),
        Form::For(Activity::Sota),
        Form::For(Activity::Wwff),
    ];

    pub fn label(self) -> &'static str {
        match self {
            Form::Adif => "ADIF",
            Form::Xml => "ADIF as XML",
            Form::Table => "Table (CSV)",
            Form::Cabrillo => "Cabrillo",
            Form::Kml => "Map (KML)",
            Form::GeoJson => "Map (GeoJSON)",
            Form::For(activity) => activity.label(),
        }
    }
}

/// The parts of the window for all this.
pub const TABS: [&str; 12] = [
    "Statistics",
    "All fields",
    "Change several",
    "Contest log",
    "Files",
    "Other programs",
    "Columns",
    "Views and filter",
    "Import",
    "New contacts",
    "Logbooks",
    "Cards and labels",
];

/// Where the files are among [`TABS`], and the import, which is chosen inside the files.
pub const FILES: usize = 4;
pub const IMPORT: usize = 8;

pub type Cached<K, T> = RefCell<Option<(K, Rc<T>)>>;

/// So many backups that were made by themselves are kept.
const KEPT: usize = 14;
const AUTOMATIC: &str = "Automatic backup ";

/// A program that sent something since the start.
#[derive(Clone, PartialEq, Debug)]
pub struct Program {
    pub name: String,
    /// When it was heard last, in seconds since 1970.
    pub heard: f64,
    pub contacts: usize,
    /// Names in its packets that nobody here has a place for.
    pub unknown: Vec<String>,
}

/// Contacts as they were before the last change of many. Those without fields were not there.
struct Before {
    what: String,
    contacts: Vec<(String, Option<Fields>)>,
}

#[derive(Default)]
pub struct LogTools {
    pub recap: crate::recap::Recap,
    pub tab: usize,
    /// The files show the backups and not what is written for others.
    pub backup: bool,
    /// One part was asked for by its name, so the window shows that part without the row of all the others.
    pub alone: bool,
    /// Goes up with every change of the logbook.
    pub revision: u64,
    found: Cached<(u64, String, u64), Vec<bool>>,
    pub viewed: Cached<(u64, String, u64), Vec<bool>>,
    pub sorted: Cached<(u64, String, Vec<usize>), Vec<usize>>,
    pub widths: Cached<(u64, Vec<String>, Vec<usize>), Vec<(String, f32)>>,
    /// Ids of the contacts that something is done with together.
    pub chosen: BTreeSet<String>,
    /// Every touch chooses one more.
    pub choosing: bool,
    /// The line of the table that has to be in sight.
    pub follow: Option<usize>,
    /// The sound that is recorded because a contact is being written.
    pub sound: crate::log_sound::Keeping,
    /// The part of the details that is open, and the group of fields in the form.
    pub detail: usize,
    pub group: Option<&'static str>,
    /// Own fields that are in the form.
    pub own_fields: Vec<&'static str>,
    /// What came with a file and is not in the logbook yet.
    pub arrived: Option<Arrived>,
    stats: Cached<(u64, Vec<usize>), Stats>,
    contest: Cached<(u64, String), Vec<Entry>>,
    /// Name of the field that is being changed.
    pub field: Option<String>,
    before: Option<Before>,
    links: Vec<Listener>,
    listens_on: Option<Vec<Port>>,
    /// When they are to be opened, as the ports may not be free yet.
    links_at: u64,
    /// Why some of the ports do not work.
    pub link_problem: String,
    news: Arc<Mutex<Vec<(SocketAddr, Packet)>>>,
    pub programs: Vec<Program>,
    /// Contacts that another program deleted. Some do so just before they send the same one with changes.
    gone: HashMap<String, Fields>,
    /// Ids that another program uses for contacts that were here under another id.
    same: HashMap<String, String>,
    pub forward: Forward,
    printers: Arc<Mutex<Vec<String>>>,
}

impl LogTools {
    pub fn printers(&self) -> Vec<String> {
        let printers = self.printers.lock();
        printers.unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn listens_at(&self, port: u16) -> bool {
        self.links.iter().any(|l| l.address.port() == port)
    }

    pub fn can_undo(&self) -> Option<&str> {
        self.before.as_ref().map(|b| b.what.as_str())
    }
}

pub fn cached<K: PartialEq, T>(cache: &Cached<K, T>, key: K, make: impl FnOnce() -> T) -> Rc<T> {
    let mut cache = cache.borrow_mut();
    if let Some((_, value)) = cache.as_ref().filter(|c| c.0 == key) {
        return value.clone();
    }
    let value = Rc::new(make());
    *cache = Some((key, value.clone()));
    value
}

/// The name of a field by that of ADIF or by what the app calls it.
pub fn field_named(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Which field?".into());
    }
    let same = |f: &&fields::Field| {
        f.name.eq_ignore_ascii_case(text) || f.label.eq_ignore_ascii_case(text)
    };
    match fields::fields().iter().find(same) {
        Some(field) => Ok(field.name.into()),
        None => fields::own_name(text),
    }
}

/// Sets a field, and those that belong to it.
pub fn set_field(entry: &mut Entry, name: &str, value: &str) -> Result<(), String> {
    let value = fields::check(name, value)?;
    let mhz = || value.parse::<f64>().ok().map(|m| m * 1e6);
    match name {
        "CALL" | "QSO_DATE" if value.is_empty() => {
            return Err(format!("{} cannot be empty", fields::label(name)));
        }
        "MODE" => entry.set_mode(&value),
        "SUBMODE" if !value.is_empty() => entry.set_mode(&value),
        "SAT_NAME" => entry.set_satellite(&value),
        "FREQ" => match mhz() {
            Some(hz) if !entry.is_satellite() => entry.set_frequency(hz),
            hz => entry.set_sent_frequency(hz),
        },
        _ => entry.set(name, &value),
    }
    Ok(())
}

impl Station {
    pub(crate) fn entries_at(&self, shown: impl IntoIterator<Item = usize>) -> Vec<Entry> {
        let ids = shown.into_iter().filter_map(|i| self.contacts.get(i));
        ids.filter_map(|c| self.entry(&c.id)).collect()
    }

    pub fn open_log_tools(&mut self, tab: usize) {
        if tab == 0 && self.dialog != Some(Dialog::Log) {
            self.log.recap = Default::default();
            self.scroll_up("Statistics");
        }
        self.log.tab = tab;
        self.dialog = Some(Dialog::Log);
        self.look_for_printers();
    }

    /// Opens one part by its name, as the menus do. Whoever asks for the files gets the files and nothing else: a page
    /// of the logbook, and on the phone the window without the row of the other parts.
    pub fn open_log_tab(&mut self, name: &str) {
        let tab = TABS.iter().position(|t| *t == name).unwrap_or(0);
        if !self.phone.on {
            return self.show_log_tool(tab);
        }
        self.log.alone = true;
        self.open_log_tools(tab);
    }

    // Finding

    /// Which contacts what is typed into the search finds.
    pub fn found_contacts(&self) -> Rc<Vec<bool>> {
        let text = self.text("Search").trim().to_string();
        // The last hours are other ones after a while.
        let moment = if text.contains("last:") {
            (now() / 600.0) as u64
        } else {
            0
        };
        let key = (self.log.revision, text, moment);
        cached(&self.log.found, key, || self.find(self.text("Search")))
    }

    pub fn find(&self, text: &str) -> Vec<bool> {
        let filter = Filter::read(text);
        // The newest are first.
        let mut left = filter.newest.unwrap_or(usize::MAX);
        let mut seen = std::collections::HashSet::new();
        let mut is_first = |c: &crate::records::Contact| {
            let entry = self.entry(&c.id);
            let value = entry.and_then(|e| filter.value_of_each(&e));
            value.is_some_and(|v| seen.insert(v))
        };
        let fits = |c: &crate::records::Contact| {
            let fits = left > 0
                && filter.fits(&c.words, || self.entry(&c.id))
                && (!filter.is_each() || is_first(c));
            left -= usize::from(fits);
            fits
        };
        self.contacts.iter().map(fits).collect()
    }

    /// What the search does not understand.
    pub fn search_problem(&self) -> Option<String> {
        let problem = Filter::read(self.text("Search")).problem()?;
        Some(format!("Nothing is known about {problem}"))
    }

    /// About the contacts in the list.
    pub fn log_stats(&self) -> Rc<Stats> {
        let shown = self.contacts_shown();
        let key = (self.log.revision, shown.clone());
        cached(&self.log.stats, key, || Stats::of(&self.entries_at(shown)))
    }

    // Fields

    /// Chooses a field of the selected contact to change it.
    pub fn choose_log_field(&mut self, name: &str) {
        let id = self.contacts.get(self.contact).map(|c| c.id.clone());
        let entry = id.and_then(|id| self.entry(&id)).unwrap_or_default();
        self.texts.insert(VALUE, entry.get(name).into());
        self.log.field = Some(name.into());
        self.edit(VALUE);
    }

    pub fn add_own_field(&mut self) {
        match field_named(self.text(NEW_FIELD)) {
            Ok(name) => {
                self.texts.insert(NEW_FIELD, String::new());
                self.choose_log_field(&name);
            }
            Err(e) => self.say(e),
        }
    }

    pub fn save_log_field(&mut self) {
        let Some(name) = self.log.field.clone() else {
            return;
        };
        let value = self.text(VALUE).to_string();
        let id = self.contacts.get(self.contact).map(|c| c.id.clone());
        let result = id.ok_or("There is no contact yet".to_string());
        let result = result.and_then(|id| {
            let mut entry = self.entry(&id).ok_or("The contact is gone")?;
            set_field(&mut entry, &name, &value)?;
            self.save_entry(&id, entry)?;
            Ok(format!("{} is saved", fields::label(&name)))
        });
        if self.tell(result) {
            self.log.field = None;
            self.editing = None;
        }
    }

    // Many at once

    pub fn ask_change_many(&mut self) {
        let ids = self.log_ids();
        let value = self.text(CHANGED_TO).trim().to_string();
        let checked = field_named(self.text(CHANGED)).and_then(|name| {
            let value = fields::check(&name, &value)?;
            match ids.is_empty() {
                true => Err("There is no contact in the list".into()),
                false => Ok((name, value)),
            }
        });
        match checked {
            Ok((name, value)) => self.ask(Ask::ChangeMany(ids, name, value)),
            Err(e) => _ = self.tell(Err(e)),
        }
    }

    pub fn ask_delete_many(&mut self) {
        match self.log_ids() {
            ids if ids.is_empty() => self.say("There is no contact in the list"),
            ids => self.ask(Ask::DeleteMany(ids)),
        }
    }

    pub fn change_many(
        &mut self,
        ids: &[String],
        name: &str,
        value: &str,
    ) -> Result<String, String> {
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for id in ids {
            let Some(old) = self.entry(id) else { continue };
            let mut entry = old.clone();
            let wrong = |e| format!("{}: {e}. Nothing was changed", old.get("CALL"));
            set_field(&mut entry, name, value).map_err(wrong)?;
            if entry != old {
                entry.compare_with(&old);
                before.push((id.clone(), Some(old.fields)));
                after.push((id.clone(), entry));
            }
        }
        let count = plural(after.len(), "contact");
        self.save_entries(after)?;
        let what = format!("{} in {count}", fields::label(name));
        if !before.is_empty() {
            self.log.before = Some(Before {
                what: what.clone(),
                contacts: before,
            });
        }
        Ok(format!("{what} changed"))
    }

    /// Changes each of these contacts, with one step back for all of them.
    pub fn fill_many(
        &mut self,
        ids: &[String],
        what: &str,
        mut fill: impl FnMut(&str, &mut Entry),
    ) -> Result<String, String> {
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for id in ids {
            let Some(old) = self.entry(id) else { continue };
            let mut entry = old.clone();
            fill(id, &mut entry);
            if entry != old {
                entry.compare_with(&old);
                before.push((id.clone(), Some(old.fields)));
                after.push((id.clone(), entry));
            }
        }
        if after.is_empty() {
            return Err("Nothing is missing there".into());
        }
        let words = format!("{what} in {}", plural(after.len(), "contact"));
        self.save_entries(after)?;
        self.note_before(words.clone(), before);
        Ok(format!("{words} changed"))
    }

    /// Notes how contacts were before, for one step back. Those without fields were not there.
    pub fn note_before(&mut self, what: String, contacts: Vec<(String, Option<Fields>)>) {
        self.log.before = Some(Before { what, contacts });
    }

    pub fn delete_many(&mut self, ids: &[String]) -> Result<String, String> {
        let before = |id: &String| Some((id.clone(), Some(self.entry(id)?.fields)));
        let contacts: Vec<_> = ids.iter().filter_map(before).collect();
        self.change_store(|s| s.delete(ids))?;
        let count = plural(contacts.len(), "contact");
        self.log.before = Some(Before {
            what: format!("{count} deleted"),
            contacts,
        });
        Ok(format!("{count} deleted"))
    }

    /// Takes the last change of many contacts back.
    pub fn undo_many(&mut self) -> Result<String, String> {
        let before = self.log.before.take().ok_or("There is nothing to undo")?;
        let (mut there, mut gone) = (Vec::new(), Vec::new());
        for (id, fields) in before.contacts {
            match fields {
                Some(fields) => there.push((id, fields)),
                None => gone.push(id),
            }
        }
        self.change_store(|s| {
            s.put(there)?;
            s.delete(&gone)
        })?;
        Ok(format!("Undone: {}", before.what))
    }

    // Contests

    fn again(&self) -> Again {
        let chosen = self.option(AGAIN);
        let all = Again::ALL.into_iter();
        all.into_iter()
            .find(|a| a.label() == chosen)
            .unwrap_or(Again::Band)
    }

    /// The name ADIF has for the contest, also if only what people call it was typed.
    pub fn contest_id(&self) -> String {
        let typed = self.text(CONTEST).trim();
        let same = |c: &&(&'static str, &'static str)| {
            c.0.eq_ignore_ascii_case(typed) || c.1.eq_ignore_ascii_case(typed)
        };
        let known = fields::contests().iter().find(same);
        known.map_or(typed.to_uppercase(), |c| c.0.into())
    }

    /// Contests whose name has this in it.
    pub fn likely_contests(&self) -> Vec<(&'static str, &'static str)> {
        let typed = self.text(CONTEST).trim().to_uppercase();
        if typed.len() < 2 {
            return Vec::new();
        }
        let fits = |c: &&(&str, &str)| {
            typed
                .split_whitespace()
                .all(|w| c.0.contains(w) || c.1.to_uppercase().contains(w))
        };
        let all = fields::contests().iter().filter(fits).copied();
        let all: Vec<_> = all.take(9).collect();
        match all.iter().any(|c| c.0 == typed) {
            true => Vec::new(),
            false => all,
        }
    }

    fn contest_since(&self) -> i64 {
        let mut entry = Entry::default();
        let text = self.text(SINCE).trim();
        let (date, time) = text.split_once(' ').unwrap_or((text, "00:00"));
        let set = entry
            .set_date(date)
            .and_then(|()| entry.set_time(time.trim()));
        set.ok().and_then(|()| entry.began()).unwrap_or(i64::MIN)
    }

    fn contest_entries(&self) -> Rc<Vec<Entry>> {
        let id = self.contest_id();
        cached(&self.log.contest, (self.log.revision, id.clone()), || {
            let all = self.entries_at(0..self.contacts.len());
            all.into_iter()
                .filter(|e| e.get("CONTEST_ID") == id)
                .collect()
        })
    }

    /// Runs something with the contacts of the contest.
    pub fn in_contest<T>(&self, run: impl FnOnce(&Session) -> T) -> T {
        let entries = self.contest_entries();
        let (id, since) = (self.contest_id(), self.contest_since());
        run(&Session::new(entries.iter(), &id, since, self.again()))
    }

    pub fn start_contest(&mut self) -> Result<String, String> {
        let id = self.contest_id();
        if id.is_empty() {
            return Err("Type the name of the contest first".into());
        }
        if self.text("Callsign").trim().is_empty() {
            return Err("Enter your callsign first".into());
        }
        self.texts.insert(CONTEST, id.clone());
        if self.text(SINCE).trim().is_empty() {
            self.texts
                .insert(SINCE, format!("{} {}", date(), &clock()[..5]));
        }
        self.on.insert(RUNS);
        self.unsaved = true;
        Ok(format!(
            "{id} is running. Type a callsign and what you hear"
        ))
    }

    pub fn stop_contest(&mut self) -> Result<String, String> {
        self.on.remove(RUNS);
        self.texts.insert(SINCE, String::new());
        self.unsaved = true;
        Ok("The contest is over. Its contacts stay in the logbook".into())
    }

    /// Whether this line is a contact of the contest that runs.
    pub fn is_contest_line(&self, line: &str) -> bool {
        self.is_on(RUNS) && line.split_whitespace().next().is_some_and(is_call)
    }

    /// What is sent to the next one, such as `59 007`.
    pub fn next_exchange(&self) -> String {
        let number = padded(self.in_contest(|s| s.next_number()));
        self.text(EXCHANGE).to_uppercase().replace('#', &number)
    }

    /// Why a contact with this station would not count.
    pub fn worked_already(&self, line: &str) -> Option<String> {
        let call = line.split_whitespace().next().filter(|c| is_call(c))?;
        let (hz, mode) = self.quick_place().ok()?;
        let mut entry = Entry::default();
        entry.set_frequency(hz);
        entry.set_mode(&mode);
        let (band, mode) = (entry.band(), entry.mode_group());
        self.in_contest(|s| {
            let earlier = s.earlier(call, &band, mode)?;
            let (time, band) = (earlier.time(), earlier.band());
            Some(format!("Worked already at {time} on {band}"))
        })
    }

    /// Saves `Q1ABC 59 023`, or corrects the contact with this id.
    pub fn log_in_contest(
        &mut self,
        line: &str,
        fixing: Option<&str>,
    ) -> Result<(String, String), String> {
        if !self.is_on(RUNS) {
            return Err("No contest is running".into());
        }
        let (call, heard) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        if !is_call(call) {
            return Err(format!("\"{call}\" is no callsign"));
        }
        let call = call.to_uppercase();
        let old = fixing.and_then(|id| self.entry(id));
        let twice = match old {
            Some(_) => None,
            None => self.worked_already(line),
        };
        let mut entry = match old {
            Some(entry) => entry,
            None => {
                let (hz, mode) = self.quick_place()?;
                let mut entry = self.new_entry(&call);
                entry.set_frequency(hz);
                entry.set_mode(&mode);
                entry.set("CONTEST_ID", &self.contest_id());
                entry.set("RST_SENT", usual_report(entry.mode()));
                let next = self.in_contest(|s| s.next_number());
                send(&mut entry, self.text(EXCHANGE), next);
                entry
            }
        };
        entry.set("CALL", &call);
        let report = usual_report(entry.mode());
        entry.set("RST_RCVD", report);
        receive(&mut entry, heard);
        let sent = entry.get("STX_STRING").to_string();
        let id = fixing.map_or_else(new_id, String::from);
        self.save_entry(&id, entry)?;
        let words = match twice {
            Some(twice) => format!("{call} is saved. {twice}"),
            None => format!("{call} is saved, sent {sent}"),
        };
        Ok((id, words))
    }

    pub fn add_contest_line(&mut self) {
        let line = self.text(HEARD).to_string();
        let result = self.log_in_contest(&line, None);
        if self.tell(result.map(|r| r.1)) {
            self.texts.insert(HEARD, String::new());
        }
        self.edit(HEARD);
    }

    // Files

    fn cabrillo(&self) -> Result<String, String> {
        let text = |name| self.text(name).trim().to_string();
        self.in_contest(|session| {
            let mut head = vec![
                ("CALLSIGN", text("Callsign").to_uppercase()),
                ("CONTEST", self.contest_id()),
            ];
            head.extend(cabrillo::CATEGORIES.map(|c| (c.0, self.option(c.0).to_string())));
            let mut operators: Vec<&str> = session
                .contacts()
                .iter()
                .map(|c| c.get("OPERATOR"))
                .filter(|o| !o.is_empty())
                .collect();
            operators.sort_unstable();
            operators.dedup();
            let grid = text("Grid locator");
            head.extend([
                ("CLAIMED-SCORE", text(SCORE)),
                ("CLUB", text(CLUB)),
                ("NAME", text(OPERATOR)),
                ("OPERATORS", operators.join(" ")),
                ("GRID-LOCATOR", grid.chars().take(6).collect()),
                (
                    "CREATED-BY",
                    format!("Perfect SDR {}", env!("CARGO_PKG_VERSION")),
                ),
            ]);
            cabrillo::write(session.contacts().iter().copied(), &head)
        })
    }

    /// Contacts with a place, as maps outside of the app want them.
    pub fn contact_marks(&self, shown: &[usize]) -> Vec<kml::Mark> {
        let point = |place: Location| (place.latitude, place.longitude);
        let mark = |i: &usize| {
            let c = &self.contacts[*i];
            Some(kml::Mark {
                name: c.call.clone(),
                about: vec![
                    format!("{} {} UTC", c.date, c.time),
                    format!("{} {}", c.band, c.mode),
                    c.grid.clone(),
                ],
                at: point(Location::from_grid(&c.grid)?),
                from: self.home_of(c).map(point),
                time: (c.time.len() == 5).then(|| format!("{}T{}:00Z", c.date, c.time)),
            })
        };
        shown.iter().filter_map(mark).collect()
    }

    /// Opens the selected contact in the program for maps of this computer, such as Google Earth.
    pub fn show_in_map_program(&mut self) {
        let shown = [self.contact];
        let marks = match self.contacts.get(self.contact) {
            Some(_) => self.contact_marks(&shown),
            None => return self.say("Select a contact first"),
        };
        if marks.is_empty() {
            return self.say("This contact has no grid locator");
        }
        match kml::write(&marks[0].name, &marks) {
            Ok(path) => self.propagation.map_file = Some(path),
            Err(e) => self.say(e),
        }
    }

    /// Writes contacts for others into new files in the documents folder. For a contest it is that which is chosen.
    pub fn write_files(
        &mut self,
        form: Form,
        shown: &[usize],
    ) -> Result<(String, Vec<PathBuf>), String> {
        // Oldest first, as other programs write them.
        let entries = || self.entries_at(shown.iter().rev().copied());
        let created = format!("{} {}", today(), clock().replace(':', ""));
        let version = env!("CARGO_PKG_VERSION");
        let own = self.text("Callsign").trim().to_uppercase();
        let named = |ending: &str| (format!("Logbook {}", date()), ending.to_string());
        let files: Vec<((String, String), String)> = match form {
            Form::Adif => vec![(named("adi"), adif::export(&entries(), version, &created))],
            Form::Xml => vec![(
                named("adx"),
                adif::export_xml(&entries(), version, &created),
            )],
            Form::Table => vec![(named("csv"), sheet::write(&entries()))],
            Form::Cabrillo => {
                let name = format!("{own} {} {}", self.contest_id(), date());
                vec![((name, "log".into()), self.cabrillo()?)]
            }
            Form::Kml | Form::GeoJson => {
                let marks = self.contact_marks(shown);
                if marks.is_empty() {
                    return Err("None of these contacts has a grid locator".into());
                }
                match form {
                    Form::Kml => vec![(named("kml"), kml::kml("Perfect SDR", &marks))],
                    _ => vec![(named("geojson"), kml::geojson(&marks))],
                }
            }
            Form::For(_) if own.is_empty() => return Err("Enter your callsign first".into()),
            Form::For(activity) => {
                let files = activity::files(activity, &entries(), &own, version, &created)?;
                let split = |f: activity::File| {
                    let (name, ending) = f.name.rsplit_once('.').unwrap_or((&f.name, "txt"));
                    ((name.to_string(), ending.to_string()), f.text)
                };
                files.into_iter().map(split).collect()
            }
        };
        let folder = files::folder(Folder::Documents)?;
        let mut paths = Vec::new();
        for ((name, ending), text) in files {
            let path = files::free(&folder, &files::clean(&name), &ending);
            write_safely(&path, text.as_bytes())
                .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
            paths.push(path);
        }
        let words = match paths.as_slice() {
            [one] => format!("Saved in {}", one.display()),
            some => format!(
                "{} saved in {}",
                plural(some.len(), "file"),
                folder.display()
            ),
        };
        Ok((words, paths))
    }

    pub fn save_files(&mut self, form: Form) {
        let ids: BTreeSet<String> = self.log_ids().into_iter().collect();
        let mut places = self.contacts_shown();
        places.retain(|i| ids.contains(&self.contacts[*i].id));
        let result = self.write_files(form, &places);
        self.tell(result.map(|r| r.0));
    }

    /// Writes everything into one file, from which it can be brought back.
    pub fn whole_backup(&mut self, name: &str) -> Result<(String, PathBuf), String> {
        let folder = files::folder(Folder::Documents)?;
        let time = clock()[..5].replace(':', "");
        let path = files::free(&folder, &format!("{name} {} {time}", date()), "jsonl");
        self.backup_to(&path)?;
        let count = plural(self.store()?.all().count(), "contact");
        Ok((format!("{count} saved in {}", path.display()), path))
    }

    fn backup_to(&self, path: &Path) -> Result<(), String> {
        let text = self
            .store()?
            .backup(&format!("{} {}", date(), &clock()[..5]));
        write_safely(path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))
    }

    /// Brings contacts back. An ADIF file is imported, which also leaves out what is there.
    pub fn restore_file(&mut self, path: &Path, how: Restore) -> Result<String, String> {
        let file = self.read_file(path)?;
        let backup = match Backup::read(&file) {
            Ok(backup) => backup,
            Err(_) if how == Restore::Missing && adif::read(&file).is_ok() => {
                return self.import(&file);
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        // Whatever is lost by it is in a file.
        let kept = match how {
            Restore::Exactly if self.store()?.all().next().is_some() => {
                Some(self.whole_backup("Logbook before restoring")?.1)
            }
            _ => None,
        };
        let known = Known::new(self.store()?.all());
        let is_there = |fields: &Fields| {
            let entry = Entry {
                fields: fields.clone(),
            };
            known.find(&entry, 0).is_some()
        };
        let done = self.change_store(|s| s.restore(backup, how, is_there))?;
        let mut words = format!("{} brought back", plural(done.added, "contact"));
        for (count, what) in [
            (done.changed, "as before again"),
            (done.deleted, "newer ones deleted"),
            (done.same, "there already"),
        ] {
            if count > 0 {
                words += &format!(", {count} {what}");
            }
        }
        if let Some(kept) = kept {
            words += &format!(". How it was: {}", kept.display());
        }
        Ok(words)
    }

    /// Makes the backup of today or of this week, if that is wanted.
    fn follow_backup(&mut self) {
        let days = match self.option(BY_ITSELF) {
            "Daily" => 1,
            "Weekly" => 7,
            _ => return,
        };
        let day = (now() / 86_400.0) as i64;
        let last = self
            .text(LAST_BACKUP)
            .parse::<i64>()
            .unwrap_or(i64::MIN / 2);
        let empty = self.store().is_ok_and(|s| s.all().next().is_none());
        if empty || (0..days).contains(&(day - last)) {
            return;
        }
        // Also if it fails, or the same error would come every few seconds.
        self.texts.insert(LAST_BACKUP, day.to_string());
        self.unsaved = true;
        let result = files::folder(Folder::Documents).and_then(|folder| {
            let path = folder.join(format!("{AUTOMATIC}{}.jsonl", date()));
            self.backup_to(&path)?;
            tidy_backups(&folder);
            Ok(())
        });
        if let Err(e) = result {
            self.tell(Err(format!("No backup was made: {e}")));
        }
    }

    // Labels and printing

    /// Labels for the contacts whose cards are to be made, as a PDF file, in the order a bureau wants.
    pub fn print_labels(&mut self, cx: &mut gpui::Context<Self>) -> Result<String, String> {
        let contacts = self.waiting_cards()?;
        let entries: Vec<Entry> = contacts.iter().filter_map(|c| self.entry(&c.id)).collect();
        let chosen = self.option(SHEET);
        let sheet = label::SHEETS.iter().find(|s| s.name == chosen);
        let sheet = sheet.unwrap_or(&label::SHEETS[0]);
        let used = match self.text(USED).trim() {
            "" => 0,
            text => text
                .parse::<usize>()
                .ok()
                .filter(|n| *n < sheet.count())
                .ok_or(format!(
                    "The labels already used must be a number below {}",
                    sheet.count()
                ))?,
        };
        let labels = label::sort(&entries, sheet.lines());
        let own = self.text("Callsign").trim().to_uppercase();
        let file = print::labels(sheet, used, &labels, &entries, &own);
        let name = format!("QSL labels {} {}", date(), clock_at(now()).replace(':', ""));
        let path = files::folder(Folder::Documents)?.join(format!("{name}.pdf"));
        write_safely(&path, &file).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        self.texts.insert(USED, String::new());
        let printed = self.print_file(&path, cx)?;
        Ok(format!(
            "{} in {}{printed}",
            plural(labels.len(), "label"),
            path.display()
        ))
    }

    /// Sends a PDF file to the chosen printer, or shows it if there is none.
    pub fn print_file(
        &mut self,
        path: &Path,
        cx: &mut gpui::Context<Self>,
    ) -> Result<&'static str, String> {
        let printer = self.text(PRINTER).trim().to_string();
        if printer.is_empty() || !print::PRINTS {
            files::show(path, cx);
            return Ok("");
        }
        print::send(path, &printer)?;
        Ok(". It is with the printer")
    }

    /// Asks the system for its printers, which can take a moment.
    pub fn look_for_printers(&self) {
        let found = self.log.printers.clone();
        if print::PRINTS && !cfg!(test) {
            std::thread::spawn(move || {
                let printers = print::printers();
                *found.lock().unwrap_or_else(PoisonError::into_inner) = printers;
            });
        }
    }

    // Other programs

    fn wanted_ports(&self) -> Result<Vec<Port>, String> {
        if !self.is_on(LISTENS) {
            return Ok(Vec::new());
        }
        let group = match self.text(GROUP).trim() {
            "" => None,
            text => Some(text.parse::<Ipv4Addr>().map_err(|_| {
                format!("\"{text}\" is no address of a group. Write it like this: 224.0.0.73")
            })?),
        };
        let at = match self.text(forward::LISTEN_AT).trim() {
            _ if !ALONE && !self.is_on(OPEN) => Ipv4Addr::LOCALHOST,
            "" => Ipv4Addr::UNSPECIFIED,
            text => text.parse::<Ipv4Addr>().map_err(|_| {
                format!("{text} is no address of this computer. Write it like this: 192.168.1.5")
            })?,
        };
        let words = self.text(LISTEN_ON).split([' ', ',', ';']);
        let mut ports = Vec::new();
        for word in words.filter(|w| !w.is_empty()) {
            let port = word.parse::<u16>().ok().filter(|p| *p > 0);
            let port = port.ok_or(format!(
                "\"{word}\" is no port. Write them like this: 2237 2333"
            ))?;
            let place = Port { port, at, group };
            if !ports.contains(&place) {
                ports.push(place);
            }
        }
        Ok(ports)
    }

    fn follow_links(&mut self) {
        // Not after every letter that is typed.
        if ![LISTEN_ON, GROUP, forward::LISTEN_AT]
            .map(Some)
            .contains(&self.editing)
        {
            let wanted = self.wanted_ports();
            let (wanted, problem) = match wanted {
                Ok(wanted) => (wanted, String::new()),
                Err(e) => (Vec::new(), e),
            };
            let changed = self.log.listens_on.as_ref() != Some(&wanted);
            if changed {
                // The ones before need a moment to let go of their ports.
                self.log.links_at = match self.log.links.is_empty() {
                    true => self.ticks,
                    false => self.ticks + 20,
                };
                self.log.links.clear();
                self.log.listens_on = Some(wanted.clone());
            }
            if self.ticks >= self.log.links_at {
                let mut problems = vec![problem];
                for place in &wanted {
                    if let Some(link) = self
                        .log
                        .links
                        .iter()
                        .find(|l| l.address.port() == place.port)
                    {
                        problems.extend(link.problem());
                        continue;
                    }
                    let news = self.log.news.clone();
                    let tell = move |from, packet| {
                        let mut news = news.lock().unwrap_or_else(PoisonError::into_inner);
                        // The app reads them many times a second. If it does not, something else is wrong.
                        if news.len() < 10_000 {
                            news.push((from, packet));
                        }
                    };
                    match Listener::start(place, tell) {
                        Ok(link) => {
                            problems.extend(link.problem());
                            self.log.links.push(link);
                        }
                        Err(e) => {
                            problems.push(e);
                            // The other program may be closed some time.
                            self.log.links_at = self.ticks + 80;
                        }
                    }
                }
                problems.retain(|p| !p.is_empty());
                self.log.link_problem = problems.join(". ");
            }
        }
        // What was changed here goes to all, before something new comes from one of them.
        self.forward_contacts(None);
        let news = {
            let mut news = self.log.news.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *news)
        };
        for (from, packet) in news {
            let program = packet.program.clone();
            self.hear_program(packet);
            self.forward_contacts(Some((from, &program)));
        }
        self.follow_awaited_grids();
    }

    pub fn link_words(&self) -> String {
        if !self.is_on(LISTENS) {
            return "Off".into();
        }
        let ports = self.log.links.iter().map(|l| l.address.port().to_string());
        let ports: Vec<_> = ports.collect();
        let listens = match ports.len() {
            0 => String::new(),
            1 => format!("Listens on port {}", ports[0]),
            _ => format!("Listens on the ports {}", ports.join(", ")),
        };
        let words = [listens, self.log.link_problem.clone()];
        let words: Vec<_> = words.into_iter().filter(|w| !w.is_empty()).collect();
        words.join(". ")
    }

    pub fn hear_program(&mut self, packet: Packet) {
        let mut count = 0;
        for news in packet.news {
            let result = match news {
                News::Heard => continue,
                News::Logged(id, entry) => self.take_contact(id, entry),
                News::Replaced(id, entry) => self.take_contact(Some(id), entry),
                News::Deleted(id) => self.drop_contact(&id),
            };
            match result {
                Ok(Some(words)) => {
                    count += 1;
                    self.say(format!("{}: {words}", packet.program));
                }
                Ok(None) => {}
                Err(e) => _ = self.tell(Err(format!("{}: {e}", packet.program))),
            }
        }
        let unknown = packet.unknown;
        let name: String = packet.program.chars().take(40).collect();
        let programs = &mut self.log.programs;
        match programs.iter().position(|p| p.name == name) {
            Some(place) => {
                programs[place].heard = now();
                programs[place].contacts += count;
                let known = &mut programs[place].unknown;
                for name in unknown {
                    // There must be an end to these, too.
                    if known.len() < 40 && !known.contains(&name) {
                        known.push(name);
                    }
                }
            }
            // Names come from the network, so there must be an end to them.
            None if programs.len() < 20 => programs.push(Program {
                name,
                heard: now(),
                contacts: count,
                unknown,
            }),
            None => {}
        }
    }

    fn take_contact(
        &mut self,
        id: Option<String>,
        mut new: Entry,
    ) -> Result<Option<String>, String> {
        let call = new.get("CALL").to_string();
        let named = id.map(|id| match self.log.same.get(&id) {
            Some(same) => same.clone(),
            None => self.id_of_received(id),
        });
        if let Some(id) = &named {
            let before = self.entry(id);
            let known = before.is_some();
            if let Some(before) = before.or_else(|| {
                let fields = self.log.gone.remove(id)?;
                Some(Entry { fields })
            }) {
                // What was added here stays.
                let mut entry = before.clone();
                forward::take_over(&mut entry, new);
                if known && entry == before {
                    return Ok(None);
                }
                entry.compare_with(&before);
                self.save_entries(vec![(id.clone(), entry)])?;
                return Ok(Some(format!("{call} is changed")));
            }
        }
        // Several programs may tell of the same contact, or a person wrote it down as well.
        let same = Known::new(self.store()?.all().filter(|(_, f)| self.is_here(f)))
            .find(&new, 2)
            .map(String::from);
        if let Some(same) = same {
            if let Some(id) = named {
                self.log.same.insert(id, same.clone());
            }
            let before = self.entry(&same).ok_or("The contact is gone")?;
            let mut entry = before.clone();
            for (name, text) in new.fields {
                entry.fields.entry(name).or_insert(text);
            }
            if entry == before {
                return Ok(None);
            }
            entry.compare_with(&before);
            self.save_entries(vec![(same, entry)])?;
            return Ok(Some(format!("{call} is complete now")));
        }
        let id = named.unwrap_or_else(new_id);
        self.complete_received(&id, &mut new);
        self.fill_new(&mut new);
        self.save_entries(vec![(id, new)])?;
        Ok(Some(format!("{call} is in the logbook")))
    }

    fn drop_contact(&mut self, id: &str) -> Result<Option<String>, String> {
        // Only what came from there. A contact that was here before stays.
        let Some(entry) = self.entry(id) else {
            return Ok(None);
        };
        self.change_store(|s| s.delete(&[id.to_string()]))?;
        let words = format!("{} is deleted", entry.get("CALL"));
        self.log.gone.insert(id.into(), entry.fields);
        Ok(Some(words))
    }

    /// Runs often.
    pub fn follow_log_tools(&mut self) {
        if self.ticks.is_multiple_of(4) {
            self.follow_links();
        }
        if self.ticks.is_multiple_of(400) {
            self.follow_backup();
        }
    }
}

/// Deletes the oldest backups that were made by themselves.
fn tidy_backups(folder: &Path) {
    let Ok(files) = std::fs::read_dir(folder) else {
        return;
    };
    let mut names: Vec<String> = files
        .flatten()
        .filter_map(|f| f.file_name().into_string().ok())
        .filter(|name| {
            let day = name.strip_prefix(AUTOMATIC);
            let day = day.and_then(|n| n.strip_suffix(".jsonl"));
            day.is_some_and(|d| d.len() == 10 && d.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
        })
        .collect();
    names.sort_unstable();
    let old = names.len().saturating_sub(KEPT);
    for name in &names[..old] {
        if let Err(e) = std::fs::remove_file(folder.join(name)) {
            log::warn!(target: "files", "Cannot delete an old backup: {e}");
        }
    }
}

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        "Logbook tools",
        "Statistics, every field of a contact, changes to many contacts, contests, files for others and contacts from other programs.",
    ),
    (
        "Search the logbook",
        "Words are looked for in callsign, name, grid, satellite and comment. With a colon you look into a field: band:20m,40m, mode:cw, date:2026-12, date>=2026-05, call:DL*, name:, is:confirmed, pota:*. Nothing after the colon finds contacts where it is empty, a star those where it is not. each:country leaves the latest contact for each country, each:country,band for each country on each band. A minus in front means the opposite.",
    ),
    (
        "Statistics",
        "About the contacts in the list. Search for some first, such as year:2026, to count only those.",
    ),
    (
        "All fields",
        "Every field that logbooks know, for the chosen contact. Touch one to change it. You can also add fields of your own; they are kept in ADIF files too.",
    ),
    (
        NEW_FIELD,
        "Letters, digits and spaces, such as Club number.",
    ),
    (
        "Change several",
        "Sets one field in all contacts that are in the list now. Search for the right ones first. The last change can be undone.",
    ),
    (
        "Contest log",
        "Choose the contest and what you send, # is the running number. While it runs, type a callsign and what you hear above the logbook or here, such as Q1ABC 59 023.",
    ),
    (
        RUNS,
        "The line above the logbook is read as callsign, report and exchange. Each contact gets the next number.",
    ),
    (
        EXCHANGE,
        "What you send after the report. # is the running number, so # DOK sends 007 DOK.",
    ),
    (
        AGAIN,
        "When a second contact with the same station still counts. The rules of the contest say so.",
    ),
    (
        SINCE,
        "Contacts before this time belong to an earlier contest. Date and time in UTC.",
    ),
    (
        "Contest file",
        "Cabrillo is the form in which contests want logs. Look into the rules which categories there are, and send the file as they say.",
    ),
    (
        "Files for others",
        "Files are written into the documents folder. POTA, WWFF and SOTA take the contacts in the list that have your reference in them, one file for each park; summits are in one file.",
    ),
    (
        BY_ITSELF,
        "Writes the whole logbook into the documents folder once a day or once a week, while the app is open. The last 14 files are kept.",
    ),
    (
        "Bring back a backup",
        "Bring back what is missing adds contacts that are not there now and changes nothing else. Make it as it was also undoes changes and deletes newer contacts; the present state is saved in a file before.",
    ),
    (
        SHEET,
        "Labels for printed cards, sorted by country and callsign as a QSL bureau wants them. A station gets one label for several contacts.",
    ),
    (
        USED,
        "So many labels of the first sheet are left free, because they are gone.",
    ),
    (
        PRINTER,
        "Cards and labels go to this printer. Without one the PDF file is opened, and you print from there.",
    ),
    (
        LISTENS,
        "WSJT-X, JTDX, JTAlert, MSHV and N1MM send each contact when you log it there. With this switch it is in this logbook a moment later. In WSJT-X set the UDP server to 127.0.0.1 and the port 2237.",
    ),
    (
        OPEN,
        "Also takes contacts from programs on other computers in your network. Everybody in that network could then add contacts.",
    ),
    (
        LISTEN_ON,
        "2237 is that of WSJT-X, 2333 the one for ADIF, 12060 that of N1MM. Only one program can listen on a port.",
    ),
    (
        GROUP,
        "Only needed if several programs listen to WSJT-X at the same time. Type the same address here and there, such as 224.0.0.73.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_fields_by_both_names() {
        assert_eq!(field_named("operator").unwrap(), "OPERATOR");
        assert_eq!(field_named(" cqz ").unwrap(), "CQZ");
        let label = fields::label("TX_PWR");
        assert_eq!(field_named(&label).unwrap(), "TX_PWR");
        assert_eq!(field_named("Club number").unwrap(), "CLUB_NUMBER");
        assert!(field_named("").is_err());
    }

    #[test]
    fn sets_what_belongs_together() {
        let mut entry = Entry::default();
        set_field(&mut entry, "MODE", "USB").unwrap();
        assert_eq!((entry.get("MODE"), entry.get("SUBMODE")), ("SSB", "USB"));
        set_field(&mut entry, "FREQ", "14.2").unwrap();
        assert_eq!(entry.get("BAND"), "20m");
        set_field(&mut entry, "SAT_NAME", "QO-100").unwrap();
        assert_eq!(entry.get("PROP_MODE"), "SAT");
        set_field(&mut entry, "FREQ", "2400.1").unwrap();
        assert_eq!(entry.get("BAND"), "13cm");
        assert!(set_field(&mut entry, "CALL", "").is_err());
        assert!(set_field(&mut entry, "CQZ", "north").is_err());
    }

    #[test]
    fn everything_has_a_name_of_its_own() {
        let mut names: Vec<&str> = texts().map(|t| t.0).collect();
        names.extend(options().map(|o| o.0));
        names.extend([RUNS, LISTENS, OPEN]);
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
        for (name, value) in options() {
            assert!(entries(name).unwrap().contains(&value), "{name}");
        }
    }

    #[test]
    fn keeps_only_the_latest_backups() {
        let folder = std::env::temp_dir().join(format!("perfect-sdr-{}", new_id()));
        std::fs::create_dir_all(&folder).unwrap();
        for day in 1..=20 {
            std::fs::write(
                folder.join(format!("{AUTOMATIC}2026-12-{day:02}.jsonl")),
                "",
            )
            .unwrap();
        }
        for other in ["Automatic backup of mine.jsonl", "Logbook 2020-01-01.adi"] {
            std::fs::write(folder.join(other), "").unwrap();
        }
        tidy_backups(&folder);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), KEPT + 2);
        assert!(!folder.join(format!("{AUTOMATIC}2026-12-06.jsonl")).exists());
        assert!(folder.join(format!("{AUTOMATIC}2026-12-07.jsonl")).exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
