// SPDX-License-Identifier: MPL-2.0

//! Who is behind a callsign: the logbook, callbooks on the internet and on this device, and the country file.
//!
//! Several of them can be used at once. The first one in the order of the person that knows something wins, and the
//! country file is always the last. Only the callsign is sent, together with the key of the person, and only to the
//! callbooks that the person has switched on. What comes back is kept until the app is closed; into the logbook goes only
//! what somebody worked.

mod ask;
mod card;
mod complete;
mod offline;
mod picture;
mod table;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use perfect_sdr_entity::{
    About, How, Kind, Members, Person, Standing, Standings, Way, base_call, grid_place, way,
};
use perfect_sdr_logbook::Contact as Entry;
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

use crate::dialogs::Item;
use crate::station::Station;
use ask::{Access, Reply, Trouble};

pub use ask::{Source, fetch};
pub use complete::HOW;
#[cfg(test)]
pub use offline::zip_of;
pub use picture::{ALWAYS as PICTURES, Picture};

pub const PAGE: &str = "Callbook";
/// The callbooks that are used, in their order.
pub const ORDER: &str = "Callbooks";
/// The only callbook that could be used up to version 0.55. It still says which one, until there is an order.
pub const WAY: &str = "Callbook service";
pub const HAMQTH: &str = "HamQTH";
pub const QRZ: &str = "QRZ.com";
pub const OFF: &str = "Only the country file";
pub const WAYS: &[&str] = &[HAMQTH, QRZ, OFF];
/// The callbook whose account and state are below the list in the settings.
pub const OPEN: &str = "Callbook shown";
pub const KEY: &str = "HamQTH key";
pub const USER: &str = "QRZ user";
pub const PASSWORD: &str = "QRZ password";
pub const QRZCQ_USER: &str = "QRZCQ user";
pub const HAMCALL_USER: &str = "HamCall user";
pub const QRZCQ_PASSWORD: &str = "QRZCQ password";
pub const HAMCALL_PASSWORD: &str = "HamCall password";
/// Looks up a callsign that is typed for a contact, and completes the contact.
pub const ITSELF: &str = "Look up while logging";
/// Takes over what was noted the last time.
pub const COMMENT: &str = "Comment from the last contact";
/// The callsign to look up.
pub const FIND: &str = "Look up";
/// A callsign to see what every callbook answers.
pub const TEST: &str = "Test callsign";
/// The card beside lists.
pub const BESIDE: &str = "Lookup card beside lists";
/// An order without any callbook.
const NONE: &str = "None";

/// How long nobody has typed before a callsign counts as complete.
const PAUSE: Duration = Duration::from_millis(700);
/// After this many problems in a row nobody asks a callbook any more by itself.
const PATIENCE: u32 = 3;

pub fn switches() -> impl Iterator<Item = &'static str> {
    [COMMENT, PICTURES, BESIDE].into_iter()
}

/// The texts of the settings page, and those that are only typed to look something up.
pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    [
        ORDER,
        QRZCQ_USER,
        QRZCQ_PASSWORD,
        HAMCALL_USER,
        HAMCALL_PASSWORD,
        TEST,
    ]
    .into_iter()
    .map(|t| (t, String::new()))
}

pub fn options() -> [(&'static str, &'static str); 2] {
    [(OPEN, HAMQTH), (HOW, complete::EMPTY)]
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    match name {
        OPEN => Some(Source::ALL.map(Source::label).into()),
        HOW => Some(vec![complete::EMPTY, complete::ALL]),
        _ => None,
    }
}

pub const NOTE: &str = "The first callbook in the list that knows something wins, and the next ones fill in what is missing. Only the callsign \
     you look up is sent, with your key or account, and only to the callbooks that are on. Keys and passwords stay on this \
     device.";

/// What is on the page of the settings, above the country file and the awards.
pub fn settings() -> Vec<(&'static str, Item)> {
    use Item::*;
    vec![
        (ORDER, Callbooks),
        ("Test the callbooks", CallbookTest),
        ("While logging", Heading),
        (ITSELF, Check),
        (COMMENT, Check),
        ("Card", Heading),
        (PICTURES, Check),
        (BESIDE, Check),
        ("Contacts that are in the logbook", Heading),
        (HOW, Options),
        (
            "Complete the logbook",
            State(Station::completing_words, |s| {
                Some(match s.is_completing() {
                    true => ("Stop", Station::complete_logbook),
                    false => ("Start", Station::complete_logbook),
                })
            }),
        ),
    ]
}

/// Whether this can be a whole callsign, so that no server is asked for every letter.
pub fn is_call(text: &str) -> bool {
    let text = text.trim();
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '/';
    let longest = text.split('/').map(str::len).max().unwrap_or(0);
    let main = text.split('/').find(|p| p.len() == longest).unwrap_or("");
    let digit = main.rfind(|c: char| c.is_ascii_digit());
    text.len() <= 20
        && text.chars().all(allowed)
        && main.len() >= 3
        && digit.is_some_and(|d| d + 1 < main.len())
        && main.contains(|c: char| c.is_ascii_alphabetic())
}

/// Callbooks that are asked about one callsign at the same time.
struct Asking {
    call: String,
    reply: Receiver<(Access, Reply)>,
    left: Vec<Source>,
    /// Somebody wants to see the answers word by word.
    test: bool,
}

/// How it goes with a callbook.
#[derive(Default)]
struct State {
    session: Option<String>,
    refused: Option<Access>,
    trouble: Option<String>,
    failed: u32,
    answered: bool,
}

/// What a callbook answered in the test.
#[derive(Clone)]
pub struct Tested {
    pub source: Source,
    /// Whether it knows the callsign, or what is wrong.
    pub words: String,
    pub raw: String,
}

/// What the callbooks together know about somebody, and which of them knew something.
pub struct Found {
    pub person: Rc<Person>,
    pub sources: Vec<Source>,
}

/// What was put together, as long as nothing changes that it is made of.
#[derive(Default)]
struct Kept {
    version: u64,
    order: Vec<Source>,
    comment: bool,
    log: Option<Rc<crate::awards::Log>>,
    all: HashMap<String, Option<Rc<Found>>>,
}

/// What was asked and what came back.
#[derive(Default)]
pub struct Callbook {
    /// By callsign. Nobody for one that is not in the callbook.
    kept: HashMap<String, BTreeMap<Source, Option<Rc<Person>>>>,
    found: RefCell<Kept>,
    /// Goes up with every answer.
    version: u64,
    states: BTreeMap<Source, State>,
    asking: Option<Asking>,
    /// What was asked last by a person or an assistant.
    wanted: Option<String>,
    /// Callsigns that somebody looked up while nothing is looked up by itself.
    asked_for: HashSet<String>,
    /// What stands in the form or the line, and since when.
    typed: Option<(String, Instant)>,
    /// What was written into the fields of the form, for which callsign and after which answer.
    filled: Vec<(&'static str, String)>,
    filled_for: (String, u64),
    /// Contacts that were logged before the answer came.
    waiting: Vec<(String, String)>,
    round: Option<complete::Round>,
    pub test: Option<(String, Vec<Tested>)>,
    loading: Option<offline::Loading>,
    pictures: Vec<(String, Picture)>,
    /// The answer of the test that is open.
    raw_of: Option<Source>,
    /// Everything that somebody writes about themselves is shown.
    all_about: bool,
    /// The secrets that the person wants to see.
    pub seen: HashSet<&'static str>,
    /// The callsign that is open on the card.
    pub shown: Option<String>,
    /// Stands for the servers in tests.
    pub server: Option<String>,
}

impl Callbook {
    pub fn version(&self) -> u64 {
        self.version
    }

    /// What a callbook said does not hold any more.
    fn forget(&mut self, source: Source) {
        for answers in self.kept.values_mut() {
            answers.remove(&source);
        }
        self.states.remove(&source);
        self.version += 1;
    }
}

/// What is known about a callsign without asking anybody.
pub struct Facts {
    pub call: String,
    /// The country or the part of it that some awards count, such as Sicily.
    pub country: String,
    pub prefix: String,
    pub dxcc: Option<u16>,
    pub continent: String,
    pub cq: Option<u8>,
    pub itu: Option<u8>,
    pub way: Option<Way>,
    /// Where it is, north and east.
    pub place: Option<(f64, f64)>,
    /// Whether that is the station itself, and not only the middle of its country.
    pub exact: bool,
    pub person: Option<Rc<Person>>,
    pub sources: Vec<Source>,
    pub standing: Standing,
    /// The same for zones, grid, state and the others.
    pub standings: Standings,
    pub members: Members,
    /// The ids of the contacts with it, newest first.
    pub earlier: Vec<String>,
    /// Why there is nothing from the callbook.
    pub words: String,
}

impl Station {
    // Which callbooks, and in which order

    /// The callbooks that are switched on. The first one to know something wins.
    pub fn sources(&self) -> Vec<Source> {
        match self.text(ORDER).trim() {
            "" => match self.option(WAY) {
                HAMQTH => vec![Source::Logbook, Source::HamQth],
                QRZ => vec![Source::Logbook, Source::Qrz],
                _ => vec![Source::Logbook],
            },
            text => {
                let mut all: Vec<Source> = Vec::new();
                for source in text.split(',').filter_map(Source::named) {
                    if !all.contains(&source) {
                        all.push(source);
                    }
                }
                all
            }
        }
    }

    fn set_sources(&mut self, all: &[Source]) {
        let names: Vec<_> = all.iter().map(|s| s.label()).collect();
        let text = match names.is_empty() {
            true => NONE.into(),
            false => names.join(", "),
        };
        self.texts.insert(ORDER, text);
        self.unsaved = true;
    }

    /// Those that are on in their order, and then the others.
    pub fn sources_listed(&self) -> Vec<(Source, bool)> {
        let on = self.sources();
        let others = Source::ALL.into_iter().filter(|s| !on.contains(s));
        let on = on.iter().map(|s| (*s, true));
        on.chain(others.map(|s| (s, false))).collect()
    }

    pub fn switch_source(&mut self, source: Source) {
        let mut all = self.sources();
        match all.iter().position(|s| *s == source) {
            Some(at) => _ = all.remove(at),
            None => all.push(source),
        }
        self.set_sources(&all);
        // Then what it needs is in sight.
        if all.contains(&source) {
            self.options.insert(OPEN, source.label());
        }
    }

    /// Moves a callbook by one place, up or down.
    pub fn move_source(&mut self, source: Source, up: bool) {
        let mut all = self.sources();
        let Some(at) = all.iter().position(|s| *s == source) else {
            return;
        };
        let to = if up { at.wrapping_sub(1) } else { at + 1 };
        if to < all.len() {
            all.swap(at, to);
            self.set_sources(&all);
        }
    }

    /// Names of callbooks as another program writes them.
    pub fn order_sources(&mut self, names: &str) -> Result<(), String> {
        let names = names.split(',').map(str::trim).filter(|n| !n.is_empty());
        let mut all = Vec::new();
        for name in names.filter(|n| !n.eq_ignore_ascii_case(NONE)) {
            let known = || Source::ALL.map(Source::label).join(", ");
            let source = Source::named(name);
            let source = source.ok_or_else(|| format!("{name} is not one of {}", known()))?;
            if !all.contains(&source) {
                all.push(source);
            }
        }
        self.set_sources(&all);
        Ok(())
    }

    pub fn open_source(&self) -> Source {
        Source::named(self.option(OPEN)).unwrap_or(Source::HamQth)
    }

    /// What opens a callbook, or what is missing for it.
    fn source_access(&self, source: Source) -> Result<Access, &'static str> {
        let (user, secret) = source.fields();
        let text = |name: Option<&'static str>| name.map_or("", |n| self.text(n).trim());
        let access = Access {
            source,
            user: text(user).into(),
            // A password may begin with a space.
            secret: secret.map_or("", |n| self.text(n)).into(),
            file: offline::path(source),
        };
        let lacks =
            user.is_some() && access.user.is_empty() || secret.is_some() && text(secret).is_empty();
        match source {
            Source::HamQth if lacks => Err("Enter your free HamQTH key in Settings, Callbook."),
            Source::Qrz if lacks => {
                Err("Enter your QRZ.com user and password in Settings, Callbook.")
            }
            Source::Qrzcq if lacks => {
                Err("Enter your QRZCQ user and password in Settings, Callbook.")
            }
            Source::HamCall if lacks => {
                Err("Enter your HamCall.net user and password in Settings, Callbook.")
            }
            Source::HamQth => Ok(Access {
                secret: access.secret.trim().into(),
                ..access
            }),
            Source::Canada | Source::Usa if !offline::is_there(source) => {
                Err("Load the list in Settings, Callbook.")
            }
            Source::Own if !offline::is_there(source) => {
                Err("Choose your callbook file in Settings, Callbook.")
            }
            _ => Ok(access),
        }
    }

    /// The callbooks that can be asked now, without the logbook.
    fn accesses(&self) -> Vec<Access> {
        let all = self.sources().into_iter();
        let all = all.filter(|s| *s != Source::Logbook);
        all.filter_map(|s| self.source_access(s).ok()).collect()
    }

    /// Whether there is somebody to ask, or what is missing for it.
    fn callbook_ready(&self) -> Result<(), &'static str> {
        let all = self.sources().into_iter();
        let mut all = all.filter(|s| *s != Source::Logbook).peekable();
        if all.peek().is_none() {
            return Err("");
        }
        let states: Vec<_> = all.map(|s| self.source_access(s)).collect();
        match states.iter().any(Result::is_ok) {
            true => Ok(()),
            false => Err(states
                .iter()
                .find_map(|s| s.as_ref().err())
                .copied()
                .unwrap_or("")),
        }
    }

    /// Who has not said yet what they know about a callsign.
    fn missing(&self, call: &str) -> Vec<Access> {
        let kept = self.lookup.kept.get(call);
        let open = |a: &Access| {
            let state = self.lookup.states.get(&a.source);
            a.source.fits(call)
                && !kept.is_some_and(|k| k.contains_key(&a.source))
                && !state.is_some_and(|s| s.refused.as_ref() == Some(a) || s.failed >= PATIENCE)
        };
        self.accesses().into_iter().filter(open).collect()
    }

    // What somebody wants to know

    /// Somebody wants to know this callsign now.
    pub fn look_up(&mut self, call: &str) -> Result<(), String> {
        let call = call.trim().to_uppercase();
        if !is_call(&call) {
            return Err(format!("{call} is no callsign"));
        }
        self.texts.insert(FIND, call.clone());
        self.lookup.shown = Some(call.clone());
        self.ask_for(call);
        Ok(())
    }

    fn ask_for(&mut self, call: String) {
        // Once more, if it did not work before.
        for state in self.lookup.states.values_mut() {
            state.failed = 0;
            state.refused = None;
        }
        if !self.missing(&call).is_empty() {
            self.lookup.wanted = Some(call);
        }
    }

    /// Asks everybody again about the callsign on the card.
    pub fn look_up_again(&mut self) {
        if let Some(call) = self.lookup.shown.clone() {
            self.lookup.kept.remove(&call);
            self.lookup.version += 1;
            self.ask_for(call);
        }
    }

    /// The person has typed a callsign on the card.
    pub fn look_up_typed(&mut self) {
        let call = self.text(FIND).to_string();
        if call.trim().is_empty() {
            return self.close_lookup();
        }
        match self.look_up(&call) {
            Ok(()) if self.phone.on => self.show_person(),
            Ok(()) => {}
            Err(e) => self.say(e),
        }
    }

    pub fn close_lookup(&mut self) {
        self.lookup.shown = None;
        self.texts.insert(FIND, String::new());
    }

    /// Looks somebody up and shows the card, whatever screen is open.
    pub fn look_up_here(&mut self, call: &str) {
        match self.look_up(call) {
            Ok(()) => self.show_card(),
            Err(e) => self.say(e),
        }
    }

    /// For a click in a list: fills the card beside it, if there is one. Nothing opens over the list.
    pub fn look_up_beside(&mut self, call: &str) {
        if self.is_on(BESIDE) && is_call(call) {
            let _ = self.look_up(call);
        }
    }

    /// Opens the card on the present screen, with the callsign that is being typed for a contact.
    pub fn open_look_up(&mut self) {
        match self.typed_call() {
            Some(_) => self.look_up_entry(),
            None => {
                self.show_card();
                self.edit(FIND);
            }
        }
    }

    /// Looks up the callsign of the contact that is being typed, also if nothing is looked up by itself, and fills in
    /// what is found.
    pub fn look_up_entry(&mut self) {
        let Some(call) = self.typed_call() else {
            return self.say("Type a callsign first");
        };
        self.look_up_for_contact(&call);
    }

    /// The same for one callsign of several in a line. What is found also goes into the contact.
    pub fn look_up_for_contact(&mut self, call: &str) {
        self.lookup.asked_for.insert(call.trim().to_uppercase());
        self.look_up_here(call);
    }

    /// Begins a contact with the callsign that was looked up.
    pub fn log_looked_up(&mut self) {
        if let Some(call) = self.lookup.shown.clone() {
            self.start_contact();
            match self.tablet.on {
                true => self
                    .texts
                    .insert(crate::tablet::quick_log::LINE, format!("{call} ")),
                false => self.texts.insert("Call", call),
            };
        }
    }

    /// Opens the window to tell the DX cluster about the callsign that was looked up.
    pub fn spot_looked_up(&mut self) {
        let Some(call) = self.lookup.shown.clone() else {
            return;
        };
        self.texts.insert(crate::cluster::CALL, call);
        self.open_send_spot();
    }

    /// Turns the antenna to the station that was looked up.
    pub fn turn_to_looked_up(&mut self) {
        let call = self.lookup.shown.clone().unwrap_or_default();
        let done = match self.facts_of(&call).place {
            Some((latitude, longitude)) => self.turn_antenna_to(&Location {
                latitude,
                longitude,
                height: 0.0,
            }),
            None => Err(format!("Nobody knows where {call} is")),
        };
        match done {
            Ok(()) => self.say(format!("The antenna turns to {call}")),
            Err(e) => self.say(e),
        }
    }

    /// Opens a page about the callsign on the card in the browser. That works before anybody has answered.
    pub fn open_page_of(&mut self, which: usize) {
        let call = self.lookup.shown.clone().unwrap_or_default();
        if let Some((_, address)) = self.pages_of(&call).get(which) {
            self.shared.open = Some(address.clone());
        }
    }

    /// Pages about a callsign: that of the callbook that knew it first, and others.
    pub fn pages_of(&self, call: &str) -> Vec<(&'static str, String)> {
        let bare = base_call(call).to_uppercase();
        if !is_call(&bare) {
            return Vec::new();
        }
        let mut all = vec![
            ("QRZ.com", format!("https://www.qrz.com/db/{bare}")),
            ("HamQTH", format!("https://www.hamqth.com/{bare}")),
            ("Club Log", format!("https://clublog.org/logsearch/{bare}")),
        ];
        // The one that the person uses comes first.
        let first = self.accesses().first().map(|a| a.source);
        if first == Some(Source::HamQth) {
            all.swap(0, 1);
        }
        for (source, address) in [
            (Source::Qrzcq, format!("https://www.qrzcq.com/call/{bare}")),
            (Source::HamCall, format!("https://hamcall.net/call/{bare}")),
            (Source::Callook, format!("https://callook.info/{bare}")),
        ] {
            if self.sources().contains(&source) && source.fits(call) {
                all.push((source.label(), address));
            }
        }
        all
    }

    /// Opens a link that somebody wrote into a callbook. Only pages and mail.
    pub fn open_person_link(&mut self, link: &str) {
        if ["https://", "http://", "mailto:"]
            .iter()
            .any(|s| link.starts_with(s))
        {
            self.shared.open = Some(link.into());
        }
    }

    /// The callsign of the contact that is being typed.
    pub fn typed_call(&self) -> Option<String> {
        let form = self.text("Call").trim();
        let call = match form.is_empty() {
            false => form.to_uppercase(),
            true => {
                let line = self.text(crate::tablet::quick_log::LINE);
                let words = line.split([' ', ',']);
                words.map(str::to_uppercase).find(|w| is_call(w))?
            }
        };
        is_call(&call).then_some(call)
    }

    /// Shows somebody at QRZ.com in the browser.
    pub fn open_qrz_page(&mut self, call: &str) {
        self.shared.open = Some(format!("https://www.qrz.com/db/{}", ask::escape(call)));
    }

    /// Whether somebody waits for an answer about this callsign.
    pub fn is_asking(&self, call: &str) -> bool {
        let asked = self.lookup.asking.as_ref().map(|a| &a.call);
        [asked, self.lookup.wanted.as_ref()].contains(&Some(&call.to_string()))
    }

    // Asking

    /// Runs a few times a second.
    pub fn follow_callbook(&mut self) -> bool {
        let changed = self.take_replies()
            | self.take_country_file()
            | self.follow_callbook_files()
            | self.follow_station_pictures();
        self.note_typed();
        if self.lookup.asking.is_none()
            && let Some((call, accesses)) = self.next_call()
        {
            self.ask_callbooks(accesses, call, false);
            return true;
        }
        changed
    }

    /// Whether this callsign is looked up for a contact.
    fn may_complete(&self, call: &str) -> bool {
        self.is_on(ITSELF) || self.lookup.asked_for.contains(call)
    }

    fn note_typed(&mut self) {
        let typed = self.typed_call();
        if self.lookup.typed.as_ref().map(|t| &t.0) != typed.as_ref() {
            self.lookup.typed = typed.clone().map(|call| (call, Instant::now()));
        }
        // What was found for another callsign does not belong here. What somebody typed stays.
        if !self.lookup.filled.is_empty() && typed.as_deref() != Some(&self.lookup.filled_for.0) {
            for (field, text) in std::mem::take(&mut self.lookup.filled) {
                if self.changing.is_none() && self.text(field) == text {
                    self.texts.insert(field, String::new());
                }
            }
        }
        let version = self.lookup.version;
        if let Some(call) = typed
            && self.lookup.filled_for != (call.clone(), version)
            && let Some(found) = self.found_person(&call)
        {
            self.lookup.filled_for = (call.clone(), version);
            self.fill_form(&call, &found.person);
        }
    }

    /// Writes name, grid and comment into the form, as far as they are empty.
    fn fill_form(&mut self, call: &str, person: &Person) {
        if self.changing.is_some()
            || !self.may_complete(call)
            || self.text("Call").trim().is_empty()
        {
            return;
        }
        let mut entry = Entry::default();
        entry.set("CALL", call);
        person.complete(&mut entry);
        for (field, name) in [
            ("Name", "NAME"),
            ("Grid", "GRIDSQUARE"),
            (crate::digital::contact::QTH, "QTH"),
            (crate::digital::contact::STATE, "STATE"),
            ("Comment", "COMMENT"),
        ] {
            let text = entry.get(name).to_string();
            // What somebody took out again stays out.
            let done = self.lookup.filled.iter().any(|f| f.0 == field);
            if self.text(field).is_empty()
                && !text.is_empty()
                && !done
                && self.editing != Some(field)
            {
                self.texts.insert(field, text.clone());
                self.lookup.filled.push((field, text));
            }
        }
    }

    fn next_call(&mut self) -> Option<(String, Vec<Access>)> {
        let who = |s: &Self, call: String| {
            let missing = s.missing(&call);
            (!missing.is_empty()).then_some((call, missing))
        };
        if let Some(call) = self.lookup.wanted.take() {
            let next = who(self, call);
            if next.is_some() {
                return next;
            }
        }
        if let Some((call, since)) = &self.lookup.typed
            && self.may_complete(call)
            && since.elapsed() >= PAUSE
        {
            let next = who(self, call.clone());
            if next.is_some() {
                return next;
            }
        }
        while let Some((call, _)) = self.lookup.waiting.first() {
            let call = call.clone();
            let next = who(self, call.clone());
            if next.is_some() {
                return next;
            }
            self.complete_waiting(&call);
        }
        self.next_of_round()
    }

    fn ask_callbooks(&mut self, accesses: Vec<Access>, call: String, test: bool) {
        let (sender, reply) = channel();
        let left = accesses.iter().map(|a| a.source).collect();
        for access in accesses {
            // A session belongs to one user.
            let state = self.lookup.states.entry(access.source).or_default();
            let session = state.session.take();
            let (sender, call) = (sender.clone(), call.clone());
            let server = self.lookup.server.clone();
            std::thread::spawn(move || {
                let reply = ask::ask(server.as_deref(), &access, &call, session);
                let _ = sender.send((access, reply));
            });
        }
        self.lookup.asking = Some(Asking {
            call,
            reply,
            left,
            test,
        });
    }

    fn take_replies(&mut self) -> bool {
        let mut changed = false;
        while let Some(asking) = &mut self.lookup.asking {
            let (access, reply) = match asking.reply.try_recv() {
                Err(TryRecvError::Empty) => return changed,
                Err(TryRecvError::Disconnected) => {
                    // A thread that broke off counts as an error of its callbook.
                    for source in std::mem::take(&mut asking.left) {
                        let state = self.lookup.states.entry(source).or_default();
                        state.failed += 1;
                        state.trouble = Some("The callbook: the lookup broke off".into());
                    }
                    self.end_asking();
                    return true;
                }
                Ok(reply) => reply,
            };
            changed = true;
            asking.left.retain(|s| *s != access.source);
            let (call, test, last) = (asking.call.clone(), asking.test, asking.left.is_empty());
            if test {
                self.note_test(&access, &reply);
            }
            self.take_reply(&call, access, reply);
            if last {
                self.end_asking();
            }
        }
        changed
    }

    fn take_reply(&mut self, call: &str, access: Access, reply: Reply) {
        let source = access.source;
        // The settings can have changed meanwhile.
        let same = self.source_access(source).as_ref() == Ok(&access);
        let state = self.lookup.states.entry(source).or_default();
        if same {
            state.session = reply.session;
        }
        match reply.person {
            Ok(person) => {
                (state.failed, state.trouble, state.answered) = (0, None, true);
                let answers = self.lookup.kept.entry(call.into()).or_default();
                answers.insert(source, person.map(Rc::new));
                self.lookup.version += 1;
            }
            Err(trouble) => {
                state.failed += 1;
                let text = match trouble {
                    Trouble::Refused(text) => {
                        state.refused = Some(access);
                        text
                    }
                    Trouble::Other(text) => format!("{}: {text}", source.label()),
                };
                log::warn!(target: "callbook", "{text}");
                state.trouble = Some(text);
            }
        }
    }

    /// All callbooks have said something about the callsign.
    fn end_asking(&mut self) {
        let Some(asking) = self.lookup.asking.take() else {
            return;
        };
        let answered = self.lookup.kept.contains_key(&asking.call);
        match answered {
            true => self.complete_waiting(&asking.call),
            // They stay as they are; the whole logbook can be completed later.
            false => self.lookup.waiting.retain(|w| w.0 != asking.call),
        }
        self.end_of_round_call(&asking.call);
    }

    // Putting it together

    /// What is known about a callsign, from all callbooks and the logbook together.
    pub fn found_person(&self, call: &str) -> Option<Rc<Found>> {
        let log = self.award_log();
        let order = self.sources();
        let comment = self.is_on(COMMENT);
        {
            let mut kept = self.lookup.found.borrow_mut();
            let same = kept.version == self.lookup.version
                && kept.order == order
                && kept.comment == comment
                && kept.log.as_ref().is_some_and(|l| Rc::ptr_eq(l, &log));
            if !same {
                *kept = Kept {
                    version: self.lookup.version,
                    order: order.clone(),
                    comment,
                    log: Some(log),
                    all: HashMap::new(),
                };
            }
            if let Some(found) = kept.all.get(call) {
                return found.clone();
            }
        }
        let found = self.put_together(call, &order).map(Rc::new);
        let mut kept = self.lookup.found.borrow_mut();
        kept.all.insert(call.into(), found.clone());
        found
    }

    /// What the callbooks say, without the logbook.
    pub fn in_callbooks(&self, call: &str) -> Option<Rc<Person>> {
        let mut order = self.sources();
        order.retain(|s| *s != Source::Logbook);
        Some(self.put_together(&call.to_uppercase(), &order)?.person)
    }

    fn put_together(&self, call: &str, order: &[Source]) -> Option<Found> {
        let answers = self.lookup.kept.get(call);
        let mut all = Person::default();
        let mut sources = Vec::new();
        for source in order {
            let before = all.clone();
            match source {
                Source::Logbook => {
                    // The newest contact first; what it does not say an older one may.
                    let earlier = self.contacts.iter().filter(|c| c.call == call);
                    for entry in earlier.take(20).filter_map(|c| self.entry(&c.id)) {
                        all.fill_from(&Person::from_contact(&entry));
                    }
                }
                source => {
                    let person = answers.and_then(|a| a.get(source)?.as_deref());
                    // Another one than was asked for is the same person at home.
                    if let Some(person) = person {
                        all.fill_from(person);
                    }
                }
            }
            if all != before {
                sources.push(*source);
            }
        }
        if sources.is_empty() {
            return None;
        }
        if !self.is_on(COMMENT) {
            all.comment.clear();
        }
        // The country file is always the last. The names in it are those of all other contacts.
        let countries = self.countries();
        let place = countries.find(&all.call);
        all.dxcc = all.dxcc.or(place.map(|p| p.entity.number));
        if let Some(entity) = all.dxcc.and_then(|n| countries.known(n)) {
            all.country = entity.name.clone();
        }
        if all.continent.is_empty()
            && let Some(place) = place.filter(|p| Some(p.entity.number) == all.dxcc)
        {
            all.continent = place.continent.into();
        }
        Some(Found {
            person: Rc::new(all),
            sources,
        })
    }

    /// The state and the county of a station, if a callbook was asked for it before. Fast enough for thousands of
    /// spots, so older contacts are not searched.
    pub fn state_and_county(&self, call: &str) -> (String, String) {
        if !self.was_looked_up(call) {
            return Default::default();
        }
        let person = self.in_callbooks(call);
        person.map_or_else(Default::default, |p| (p.state.clone(), p.county.clone()))
    }

    pub fn was_looked_up(&self, call: &str) -> bool {
        self.lookup.kept.contains_key(call)
    }

    /// Everything about a callsign that is known right now.
    pub fn facts_of(&self, call: &str) -> Facts {
        let call = call.trim().to_uppercase();
        let countries = self.countries();
        let place = countries.find(&call);
        let found = self.found_person(&call);
        let person = found.as_ref().map(|f| f.person.clone());
        let of_person = person.as_deref().filter(|p| p.call == call);
        let exact = of_person.and_then(|p| p.place.or(grid_place(&p.grid)));
        let there = exact.or(place.map(|p| (p.latitude, p.longitude)));
        let home = self.sky.home().map(|h| (h.latitude, h.longitude));
        let (hz, mode) = self.receiver().map_or((0.0, String::new()), |rx| {
            (self.on_air(rx), self.logged_mode(rx))
        });
        let usual = place.map(|p| p.part.unwrap_or(p.entity));
        let text = |what: fn(&Person) -> &String| of_person.map_or("", |p| what(p).as_str());
        let island = text(|p| &p.iota);
        let about = About {
            grid: text(|p| &p.grid),
            state: text(|p| &p.state),
            county: text(|p| &p.county),
            reference: (!island.is_empty()).then_some((Kind::Iota, island)),
        };
        Facts {
            country: usual.map_or(String::new(), |e| e.name.clone()),
            prefix: usual.map_or(String::new(), |e| e.prefix.clone()),
            dxcc: place.map(|p| p.entity.number),
            continent: place.map_or(String::new(), |p| p.continent.into()),
            cq: of_person.and_then(|p| p.cq).or(place.map(|p| p.cq)),
            itu: of_person.and_then(|p| p.itu).or(place.map(|p| p.itu)),
            way: home.zip(there).map(|(home, there)| way(home, there)),
            place: there,
            exact: exact.is_some(),
            standing: self.standing(&call, hz, &mode),
            standings: self.standings(&call, hz, &mode, &about),
            members: self.member_of(&call),
            earlier: self
                .contacts
                .iter()
                .filter(|c| c.call == call)
                .map(|c| c.id.clone())
                .collect(),
            sources: found.map_or(Vec::new(), |f| f.sources.clone()),
            words: self.asking_words(&call),
            person,
            call,
        }
    }

    /// Who is being asked, or why there is no answer.
    fn asking_words(&self, call: &str) -> String {
        if self.is_asking(call) {
            let asked = self.lookup.asking.as_ref().filter(|a| a.call == call);
            let left = asked.map_or(Vec::new(), |a| a.left.clone());
            let names: Vec<_> = left.iter().map(|s| s.label()).collect();
            return format!("Asking {}", names.join(", ")).trim().into();
        }
        if let Err(e) = self.callbook_ready() {
            return e.into();
        }
        let answers = self.lookup.kept.get(call);
        let known = |s: Source| answers.is_some_and(|a| a.get(&s).is_some_and(Option::is_some));
        let accesses = self.accesses();
        if accesses.iter().any(|a| known(a.source)) {
            return String::new();
        }
        let trouble = accesses.iter().find_map(|a| {
            let state = self.lookup.states.get(&a.source)?;
            state.trouble.clone()
        });
        if let Some(trouble) = trouble {
            return trouble;
        }
        let asked: Vec<_> = accesses
            .iter()
            .filter(|a| answers.is_some_and(|all| all.contains_key(&a.source)))
            .map(|a| a.source.label())
            .collect();
        match asked.is_empty() {
            true => String::new(),
            false => format!("{} does not know this callsign.", asked.join(", ")),
        }
    }

    /// Where a station is, if a callbook was asked and says it.
    pub fn place_in_callbook(&self, call: &str) -> Option<Location> {
        let found = self.found_person(call)?;
        let person = Some(&found.person).filter(|p| p.call == call)?;
        let place = person.place.or(grid_place(&person.grid));
        place.map(|(latitude, longitude)| Location {
            latitude,
            longitude,
            height: 0.0,
        })
    }

    /// Who is calling, in one line for the place where contacts are typed: name, country, and whether it is a new one.
    pub fn who_words(&self, call: &str) -> String {
        if !is_call(call) {
            return String::new();
        }
        let facts = self.facts_of(call);
        // The name of somebody from before stands there already.
        let known = |id: &String| self.contact_by_id(id).is_some_and(|c| !c.name.is_empty());
        let person = facts
            .person
            .as_ref()
            .filter(|_| !facts.earlier.iter().any(known));
        let name = person.map_or(String::new(), |p| p.name.clone());
        let worth = self.worth_words(&facts.standing).to_string();
        crate::phone::log::joined([name, facts.country, worth])
    }

    // The settings and the test

    /// How it stands with one callbook.
    pub fn callbook_state(&self, source: Source) -> String {
        if source.is_file() {
            return self.callbook_file_words(source);
        }
        if source == Source::Logbook {
            return crate::records::plural(self.contacts.len(), "contact");
        }
        if self.source_access(source).is_err() {
            return match source {
                Source::HamQth => "Needs your key".into(),
                _ => "Needs user and password".into(),
            };
        }
        let state = self.lookup.states.get(&source);
        match state {
            Some(state) if state.trouble.is_some() => state.trouble.clone().unwrap_or_default(),
            Some(state) if state.answered => "Works".into(),
            _ => "Not asked yet".into(),
        }
    }

    /// How it stands with the callbooks, in a few words.
    pub fn callbook_words(&self) -> String {
        let all = self.sources();
        let all: Vec<_> = all
            .into_iter()
            .filter(|s| *s != Source::Logbook)
            .map(|s| format!("{}: {}", s.label(), self.callbook_state(s)))
            .collect();
        match all.is_empty() {
            true => "Off, nothing is sent".into(),
            false => all.join(", "),
        }
    }

    /// Asks every callbook that is on about the callsign in the test field, or the own one.
    pub fn try_callbook(&mut self) {
        let typed = match self.text(TEST).trim() {
            "" => self.text("Callsign"),
            typed => typed,
        };
        let call = typed.trim().to_uppercase();
        if let Err(e) = self.test_callbooks(&call) {
            self.say(match call.is_empty() {
                true => "Enter your callsign on the page Station first".into(),
                false => e,
            });
        }
    }

    pub fn test_callbooks(&mut self, call: &str) -> Result<(), String> {
        let call = call.trim().to_uppercase();
        if !is_call(&call) {
            return Err(format!("{call} is no callsign"));
        }
        if self.lookup.asking.is_some() {
            return Err("Wait for the answer to the last question".into());
        }
        let mut accesses = Vec::new();
        let mut answers = Vec::new();
        for source in self.sources() {
            let words = match self.source_access(source) {
                _ if source == Source::Logbook => {
                    let count = self.contacts.iter().filter(|c| c.call == call).count();
                    crate::records::plural(count, "contact")
                }
                Err(e) => e.into(),
                Ok(_) if !source.fits(&call) => "Has no callsigns of this country".into(),
                Ok(access) => {
                    accesses.push(access);
                    "Asking".into()
                }
            };
            answers.push(Tested {
                source,
                words,
                raw: String::new(),
            });
        }
        self.lookup.test = Some((call.clone(), answers));
        for access in &accesses {
            if let Some(kept) = self.lookup.kept.get_mut(&call) {
                kept.remove(&access.source);
            }
        }
        if !accesses.is_empty() {
            self.ask_callbooks(accesses, call, true);
        }
        Ok(())
    }

    fn note_test(&mut self, access: &Access, reply: &Reply) {
        let words = match &reply.person {
            Ok(Some(person)) => {
                crate::phone::log::joined([person.call.clone(), person.name.clone()])
            }
            Ok(None) => "Does not know this callsign".into(),
            Err(Trouble::Refused(e) | Trouble::Other(e)) => e.clone(),
        };
        let all = self.lookup.test.iter_mut().flat_map(|t| &mut t.1);
        if let Some(tested) = all.into_iter().find(|t| t.source == access.source) {
            (tested.words, tested.raw) = (words, reply.raw.clone());
        }
    }

    /// Shows or hides what was typed into a secret field.
    pub fn show_secret(&mut self, name: &'static str) {
        if !self.lookup.seen.remove(name) {
            self.lookup.seen.insert(name);
        }
    }

    // For other programs

    /// The tool `lookup`.
    pub fn lookup_state(&self, call: &str) -> Value {
        let f = self.facts_of(call);
        let labels = |all: &[Source]| all.iter().map(|s| s.label()).collect::<Vec<_>>().join(", ");
        let person = f.person.as_ref().map(|p| {
            json!({
                "callsign": p.call, "name": p.name, "city": p.city, "country": p.country, "grid": p.grid,
                "latitude": p.place.map(|p| p.0), "longitude": p.place.map(|p| p.1),
                "state": p.state, "county": p.county, "arrl_section": p.arrl_section(), "iota": p.iota, "dok": p.dok,
                "qsl_via": p.manager, "qsl_note": p.qsl_note,
                "lotw": p.lotw, "eqsl": p.eqsl, "bureau": p.bureau, "direct": p.direct, "page": p.page,
                "address": p.mail.lines(), "email": p.email, "web": p.web, "picture": p.picture,
                "born": p.born, "silent_key": p.silent, "license_class": p.class, "licensed": p.licensed,
                "license_expires": p.expires, "previous_callsign": p.previous, "clubs": p.clubs,
                "ten_ten": p.ten_ten, "skcc": p.skcc, "fists": p.fists, "equipment": p.rig, "about": p.about,
                "last_comment": p.comment, "source": labels(&f.sources),
            })
        });
        let s = f.standing;
        let marks: serde_json::Map<String, Value> = f
            .standings
            .known()
            .map(|(thing, m)| {
                let name = thing.label().to_lowercase().replace(' ', "_");
                let marks = json!({
                    "ever": m.ever.label(), "on_band": m.band.label(), "in_mode": m.mode.label(),
                    "on_band_and_mode": m.slot.label(),
                });
                (name, marks)
            })
            .collect();
        let places = |kind, key: &str| {
            let all = self.worked_places(kind, key).into_iter();
            all.map(|(band, class, status)| {
                json!({"band": band, "mode": class.label(), "status": status.label()})
            })
            .collect::<Vec<_>>()
        };
        json!({
            "callsign": f.call, "country": f.country, "prefix": f.prefix, "dxcc": f.dxcc,
            "continent": f.continent, "cq_zone": f.cq, "itu_zone": f.itu,
            "distance_km": f.way.map(|w| w.km.round()),
            "bearing": f.way.map(|w| w.bearing.round()),
            "long_way_km": f.way.map(|w| w.long().km.round()),
            "long_way_bearing": f.way.map(|w| w.long().bearing.round()),
            "place": f.place.map(|p| json!({"latitude": p.0, "longitude": p.1})),
            "place_is_exact": f.exact,
            "person": person,
            "member_of": self.member_json(&f.call),
            "asking": self.is_asking(&f.call),
            "note": f.words,
            "standing": {
                "country": s.country.label(), "country_on_band": s.band.label(),
                "country_in_mode": s.mode.label(), "country_on_band_and_mode": s.slot.label(),
                "cq_zone": s.zone.label(), "callsign": s.call.label(),
                "callsign_on_band_and_mode": s.call_slot.label(),
            },
            "standing_of": marks,
            "callsign_worked": places(Kind::Call, &f.call),
            "country_worked": f.dxcc.map(|n| places(Kind::Entity, &n.to_string())),
            "pages": self.pages_of(&f.call).into_iter()
                .map(|(name, address)| json!({"name": name, "address": address})).collect::<Vec<_>>(),
            "contacts": f.earlier,
        })
    }

    /// The callbooks with their state, and what the test has brought.
    pub fn callbooks_json(&self) -> Value {
        let listed = self.sources_listed().into_iter();
        let all: Vec<Value> = listed
            .map(|(source, on)| {
                json!({
                    "name": source.label(), "on": on, "state": self.callbook_state(source),
                    "about": source.about(), "sends_the_callsign": source.is_online(),
                })
            })
            .collect();
        let test = self.lookup.test.as_ref().map(|(call, answers)| {
            let answers: Vec<Value> = answers
                .iter()
                .map(|t| json!({"callbook": t.source.label(), "result": t.words, "answer": t.raw}))
                .collect();
            json!({"callsign": call, "answers": answers})
        });
        json!({
            "callbooks": all,
            "last": "Country file",
            "completing": self.is_completing(),
            "progress": self.completing_words(),
            "callbook": self.callbook_words(),
            "test": test,
        })
    }

    /// The tool `lookup`, with everything it can do.
    pub fn lookup_command(
        &mut self,
        given: &serde_json::Map<String, Value>,
    ) -> Result<Value, String> {
        let text = |name: &str| match given.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(t)) => Ok(Some(t.clone())),
            Some(_) => Err(format!("{name} has to be a text")),
        };
        let truth = |name: &str| match given.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(format!("{name} has to be true or false")),
        };
        let mut done = false;
        if let Some(order) = text("callbooks")? {
            self.order_sources(&order)?;
            done = true;
        }
        if let Some(name) = text("load")? {
            let source = Source::named(&name).ok_or(format!("{name} is no callbook"))?;
            self.load_callbook(source)?;
            done = true;
        }
        if let Some(path) = text("callbook_file")? {
            self.use_callbook_file(std::path::Path::new(&path))?;
            done = true;
        }
        let how = match text("fields")?.as_deref() {
            None | Some("empty") => How::Empty,
            Some("all") => How::All,
            Some(other) => return Err(format!("fields is empty or all, not {other}")),
        };
        match given.get("complete") {
            None | Some(Value::Null) => {}
            Some(Value::Array(ids)) => {
                let ids: Option<Vec<String>> =
                    ids.iter().map(|id| Some(id.as_str()?.into())).collect();
                let ids = ids.ok_or("complete has to be a list of contact ids")?;
                self.complete_with(&ids, how)?;
                done = true;
            }
            Some(_) => return Err("complete has to be a list of contact ids".into()),
        }
        if let Some(on) = truth("complete_logbook")? {
            if on != self.is_completing() {
                self.complete_logbook_with(how);
            }
            done = true;
        }
        if let Some(call) = text("test")? {
            self.test_callbooks(&call)?;
            done = true;
        }
        let Some(call) = text("callsign")? else {
            // Without anything it tells which callbooks there are.
            let asked = truth("list")? == Some(true);
            return match done || asked {
                true => Ok(self.callbooks_json()),
                false => Err("lookup needs a callsign".into()),
            };
        };
        self.look_up(&call)?;
        if truth("again")? == Some(true) {
            self.look_up_again();
        }
        if truth("show")? == Some(true) {
            self.show_card();
        }
        Ok(self.lookup_state(&call))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_a_whole_callsign() {
        for call in ["DL1ABC", "g4a", "OE/DL1ABC/P", "9A1A", "3D2/K1ABC"] {
            assert!(is_call(call), "{call}");
        }
        for text in [
            "",
            "DL",
            "DL1",
            "1234",
            "ABC",
            "DL1 ABC",
            "\u{e4}1abc",
            "/",
            "DL1ABC?x=1",
        ] {
            assert!(!is_call(text), "{text}");
        }
    }
}
