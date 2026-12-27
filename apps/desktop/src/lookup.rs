// SPDX-License-Identifier: MPL-2.0

//! Who is behind a callsign: the country file on this device, and a callbook on the internet.
//!
//! Only the callsign is sent there, together with the key of the person. What comes back is kept until the app is
//! closed; into the logbook goes only what somebody worked.

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use perfect_sdr_entity::{Countries, HamQth, Person, Standing, Way, read_hamqth, read_qrz, way};
use perfect_sdr_logbook::Contact as Entry;
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

use crate::orbit_data::{agent, keep};
use crate::station::Station;

pub const PAGE: &str = "Callbook";
/// Which callbook to ask.
pub const WAY: &str = "Callbook service";
pub const HAMQTH: &str = "HamQTH";
pub const QRZ: &str = "QRZ.com";
pub const OFF: &str = "Only the country file";
pub const WAYS: &[&str] = &[HAMQTH, QRZ, OFF];
pub const KEY: &str = "HamQTH key";
pub const USER: &str = "QRZ user";
pub const PASSWORD: &str = "QRZ password";
/// Looks up a callsign that is typed for a contact, and completes the contact.
pub const ITSELF: &str = "Look up while logging";
/// The callsign to look up on the Awards screen.
pub const FIND: &str = "Look up";

const HAMQTH_SERVER: &str = "https://www.hamqth.com";
const QRZ_SERVER: &str = "https://xmldata.qrz.com";
const COUNTRY_FILE: &str = "https://www.country-files.com/bigcty/cty.csv";

/// How long to wait for one answer.
const PATIENT: Duration = Duration::from_secs(20);
/// How long nobody has typed before a callsign counts as complete.
const PAUSE: Duration = Duration::from_millis(700);
/// Between two callsigns when the whole logbook is completed. These servers are run by few people.
const GENTLE: Duration = Duration::from_millis(1500);
/// After this many problems in a row nobody asks any more by itself.
const PATIENCE: u32 = 3;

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

/// Where to ask, and what opens it.
#[derive(Clone, PartialEq)]
enum Service {
    HamQth { key: String },
    Qrz { user: String, password: String },
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq)]
enum Trouble {
    /// The key or password is wrong, so asking again is no use.
    Refused(String),
    Other(String),
}

/// The answer, and the key of QRZ for the next question.
struct Reply {
    person: Result<Option<Person>, Trouble>,
    session: Option<String>,
}

/// A text as part of an address.
fn escape(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.~".contains(&b);
    text.bytes()
        .map(|b| match plain(b) {
            true => char::from(b).to_string(),
            false => format!("%{b:02X}"),
        })
        .collect()
}

/// Asks for a text. The address of an error could have a password in it, so only the kind of error is told.
pub fn fetch(url: &str, key: Option<&str>, patience: Duration) -> Result<(u16, String), String> {
    let mut question = agent().get(url);
    if let Some(key) = key {
        question = question.header("Authorization", format!("Bearer {key}"));
    }
    let answer = question
        .config()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(patience))
        .build()
        .call();
    let other = |e: ureq::Error| match e {
        ureq::Error::Timeout(_) => "it does not answer".into(),
        ureq::Error::HostNotFound => "it cannot be found, are you online?".into(),
        ureq::Error::Io(e) => e.to_string(),
        _ => "the connection failed".to_string(),
    };
    let mut answer = answer.map_err(other)?;
    let status = answer.status().as_u16();
    let body = answer.body_mut().with_config().limit(100_000_000);
    let text = body.read_to_string().map_err(other)?;
    Ok((status, text))
}

fn ask_hamqth(server: &str, key: &str, call: &str) -> Result<Option<Person>, Trouble> {
    let url = format!("{server}/api/v2/callbook/{}?app=perfect-sdr", escape(call));
    let (status, text) = fetch(&url, Some(key), PATIENT).map_err(Trouble::Other)?;
    match status {
        404 => Ok(None),
        401 | 403 => Err(Trouble::Refused(
            "HamQTH does not accept the key. Make a new one there.".into(),
        )),
        200 => match read_hamqth(&text) {
            Some(HamQth::Person(person)) => Ok(Some(*person)),
            _ => Err(Trouble::Other("the answer makes no sense".into())),
        },
        429 => Err(Trouble::Other("it was asked too often".into())),
        n => Err(Trouble::Other(format!("it answered with error {n}"))),
    }
}

/// One question to QRZ: a sign-in or a callsign.
fn ask_qrz(url: &str) -> Result<perfect_sdr_entity::Qrz, Trouble> {
    let (status, text) = fetch(url, None, PATIENT).map_err(Trouble::Other)?;
    read_qrz(&text).ok_or(Trouble::Other(match status {
        200 => "the answer makes no sense".into(),
        n => format!("it answered with error {n}"),
    }))
}

fn look_up_qrz(
    server: &str,
    (user, password): (&str, &str),
    call: &str,
    session: &mut Option<String>,
) -> Result<Option<Person>, Trouble> {
    let program = concat!("perfect-sdr-", env!("CARGO_PKG_VERSION"));
    // A key that was kept can have ended meanwhile; then one new sign-in is fair.
    for _ in 0..2 {
        let known = session.is_some();
        if session.is_none() {
            let (user, password) = (escape(user), escape(password));
            let url = format!(
                "{server}/xml/current/?username={user};password={password};agent={program}"
            );
            let answer = ask_qrz(&url)?;
            *session = answer.key;
            if session.is_none() {
                let why = answer.error.unwrap_or("no key".into());
                return Err(Trouble::Refused(format!("QRZ.com says: {why}")));
            }
        }
        let key = session.clone().unwrap_or_default();
        let url = format!("{server}/xml/current/?s={key};callsign={}", escape(call));
        let answer = ask_qrz(&url)?;
        if let Some(person) = answer.person {
            return Ok(Some(person));
        }
        let error = answer.error.unwrap_or_default();
        if error.to_lowercase().starts_with("not found") {
            return Ok(None);
        }
        if answer.key.is_some() {
            return Err(Trouble::Other(format!("QRZ.com says: {error}")));
        }
        *session = None;
        if !known {
            return Err(Trouble::Refused(format!("QRZ.com says: {error}")));
        }
    }
    Err(Trouble::Other("the sign-in does not last".into()))
}

fn ask(server: &str, service: &Service, call: &str, mut session: Option<String>) -> Reply {
    let person = match service {
        Service::HamQth { key } => ask_hamqth(server, key, call),
        Service::Qrz { user, password } => {
            look_up_qrz(server, (user, password), call, &mut session)
        }
    };
    Reply { person, session }
}

struct Asking {
    call: String,
    service: Service,
    reply: Receiver<Reply>,
}

/// Completing contacts that are in the logbook since before there was a callbook.
#[derive(Default)]
struct Round {
    left: VecDeque<String>,
    all: usize,
    found: usize,
}

/// What was asked and what came back.
#[derive(Default)]
pub struct Callbook {
    /// By callsign. Nobody for one that is not in the callbook.
    kept: HashMap<String, Option<Rc<Person>>>,
    asking: Option<Asking>,
    /// What was asked last by a person or an assistant.
    wanted: Option<String>,
    /// What stands in the form or the line, and since when.
    typed: Option<(String, Instant)>,
    /// What was written into the fields of the form for which callsign.
    filled: Vec<(&'static str, String)>,
    filled_for: String,
    /// Contacts that were logged before the answer came.
    waiting: Vec<(String, String)>,
    round: Option<Round>,
    last: Option<Instant>,
    session: Option<String>,
    refused: Option<Service>,
    trouble: Option<String>,
    failed: u32,
    /// The country file while it is loaded.
    file: Option<Receiver<Result<String, String>>>,
    /// The callsign that is open on the Awards screen instead of an award.
    pub shown: Option<String>,
    /// Stands for the servers in tests.
    pub server: Option<String>,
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
    /// Whether the way leads to the station itself, and not only to the middle of its country.
    pub exact: bool,
    pub person: Option<Rc<Person>>,
    pub standing: Standing,
    /// The ids of the contacts with it, newest first.
    pub earlier: Vec<String>,
    /// Why there is nothing from the callbook.
    pub words: String,
}

impl Station {
    /// The callbook that can be asked, or what is missing for it.
    fn service(&self) -> Result<Service, &'static str> {
        let text = |name: &str| self.text(name).trim().to_string();
        match self.option(WAY) {
            HAMQTH => match text(KEY) {
                key if key.is_empty() => Err("Enter your free HamQTH key in Settings, Callbook."),
                key => Ok(Service::HamQth { key }),
            },
            QRZ => match (text(USER), self.text(PASSWORD).to_string()) {
                (user, password) if user.is_empty() || password.is_empty() => {
                    Err("Enter your QRZ.com user and password in Settings, Callbook.")
                }
                (user, password) => Ok(Service::Qrz { user, password }),
            },
            _ => Err(""),
        }
    }

    /// Somebody wants to know this callsign now.
    pub fn look_up(&mut self, call: &str) -> Result<(), String> {
        let call = call.trim().to_uppercase();
        if !is_call(&call) {
            return Err(format!("{call} is no callsign"));
        }
        self.texts.insert(FIND, call.clone());
        self.lookup.shown = Some(call.clone());
        self.lookup.failed = 0;
        // Once more, if it did not work before.
        self.lookup.refused = None;
        if self.service().is_ok() && !self.lookup.kept.contains_key(&call) {
            self.lookup.wanted = Some(call);
        }
        Ok(())
    }

    /// The person has typed a callsign on the Awards screen.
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

    /// Begins a contact with the callsign that was looked up.
    pub fn log_looked_up(&mut self) {
        if let Some(call) = self.lookup.shown.clone() {
            self.start_contact();
            self.texts.insert("Call", call);
        }
    }

    /// Opens the page of somebody in the callbook.
    pub fn open_person(&mut self) {
        let call = self.lookup.shown.clone().unwrap_or_default();
        if let Some(person) = self.facts_of(&call).person
            && person.page.starts_with("https://")
        {
            self.shared.open = Some(person.page.clone());
        }
    }

    /// The callsign of the contact that is being typed.
    fn typed_call(&self) -> Option<String> {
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
        self.shared.open = Some(format!("https://www.qrz.com/db/{}", escape(call)));
    }

    /// Whether somebody waits for an answer about this callsign.
    pub fn is_asking(&self, call: &str) -> bool {
        let asked = self.lookup.asking.as_ref().map(|a| &a.call);
        [asked, self.lookup.wanted.as_ref()].contains(&Some(&call.to_string()))
    }

    /// Runs a few times a second.
    pub fn follow_callbook(&mut self) -> bool {
        let changed = self.take_reply() | self.take_country_file();
        self.note_typed();
        if self.lookup.asking.is_none()
            && let Ok(service) = self.service()
            && self.lookup.refused.as_ref() != Some(&service)
            && let Some(call) = self.next_call()
        {
            self.ask_callbook(service, call);
            return true;
        }
        changed
    }

    fn note_typed(&mut self) {
        let typed = self.typed_call();
        if self.lookup.typed.as_ref().map(|t| &t.0) != typed.as_ref() {
            self.lookup.typed = typed.clone().map(|call| (call, Instant::now()));
        }
        // What was found for another callsign does not belong here. What somebody typed stays.
        if !self.lookup.filled.is_empty() && typed.as_deref() != Some(&self.lookup.filled_for) {
            for (field, text) in std::mem::take(&mut self.lookup.filled) {
                if self.changing.is_none() && self.text(field) == text {
                    self.texts.insert(field, String::new());
                }
            }
        }
        if let Some(call) = typed
            && self.lookup.filled_for != call
            && let Some(Some(person)) = self.lookup.kept.get(&call).cloned()
        {
            self.fill_form(&call, &person);
        }
    }

    /// Writes name and grid into the form, as far as they are empty.
    fn fill_form(&mut self, call: &str, person: &Person) {
        self.lookup.filled_for = call.into();
        if self.changing.is_some() || !self.is_on(ITSELF) || self.text("Call").trim().is_empty() {
            return;
        }
        let mut entry = Entry::default();
        entry.set("CALL", call);
        person.complete(&mut entry);
        for (field, name) in [("Name", "NAME"), ("Grid", "GRIDSQUARE")] {
            let text = entry.get(name).to_string();
            if self.text(field).is_empty() && !text.is_empty() && self.editing != Some(field) {
                self.texts.insert(field, text.clone());
                self.lookup.filled.push((field, text));
            }
        }
    }

    fn next_call(&mut self) -> Option<String> {
        if let Some(call) = self.lookup.wanted.take() {
            return Some(call);
        }
        if self.lookup.failed >= PATIENCE {
            return None;
        }
        let known = |lookup: &Callbook, call: &String| lookup.kept.contains_key(call);
        if self.is_on(ITSELF) {
            if let Some((call, since)) = &self.lookup.typed
                && since.elapsed() >= PAUSE
                && !known(&self.lookup, call)
            {
                return Some(call.clone());
            }
            if let Some((call, _)) = self.lookup.waiting.first() {
                return Some(call.clone());
            }
        }
        let rested = self.lookup.last.is_none_or(|t| t.elapsed() >= GENTLE);
        let round = self.lookup.round.as_mut().filter(|_| rested)?;
        let next = round.left.pop_front();
        if next.is_none() {
            let (all, found) = (round.all, round.found);
            self.lookup.round = None;
            self.say(format!("{found} of {all} callsigns are in the callbook"));
        }
        next
    }

    fn ask_callbook(&mut self, service: Service, call: String) {
        // Another callbook, or another person who asks it.
        let session = self.lookup.session.take();
        let server = self.lookup.server.clone().unwrap_or_else(|| {
            let usual = match service {
                Service::HamQth { .. } => HAMQTH_SERVER,
                Service::Qrz { .. } => QRZ_SERVER,
            };
            usual.into()
        });
        let (sender, reply) = channel();
        let (asked, to) = (call.clone(), service.clone());
        std::thread::spawn(move || {
            let _ = sender.send(ask(&server, &to, &asked, session));
        });
        self.lookup.last = Some(Instant::now());
        self.lookup.asking = Some(Asking {
            call,
            service,
            reply,
        });
    }

    fn take_reply(&mut self) -> bool {
        let Some(asking) = &self.lookup.asking else {
            return false;
        };
        let reply = match asking.reply.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Reply {
                person: Err(Trouble::Other("the lookup broke off".into())),
                session: None,
            },
            Ok(reply) => reply,
        };
        let Some(Asking { call, service, .. }) = self.lookup.asking.take() else {
            return false;
        };
        // The settings changed meanwhile.
        if self.service().ok().as_ref() == Some(&service) {
            self.lookup.session = reply.session;
        }
        match reply.person {
            Ok(person) => {
                self.lookup.failed = 0;
                self.lookup.trouble = None;
                let person = person.map(Rc::new);
                if let Some(round) = &mut self.lookup.round {
                    round.found += usize::from(person.is_some());
                }
                self.lookup.kept.insert(call.clone(), person.clone());
                self.complete_waiting(&call, person.as_deref());
            }
            Err(trouble) => {
                self.lookup.failed += 1;
                let text = match trouble {
                    Trouble::Refused(text) => {
                        self.lookup.refused = Some(service);
                        self.lookup.round = None;
                        text
                    }
                    Trouble::Other(text) => format!("The callbook: {text}"),
                };
                log::warn!(target: "callbook", "{text}");
                self.lookup.trouble = Some(text);
                if self.lookup.failed >= PATIENCE {
                    self.lookup.round = None;
                }
                // They stay as they are; the whole logbook can be completed later.
                self.lookup.waiting.retain(|w| w.0 != call);
            }
        }
        true
    }

    /// Completes the contacts with this callsign for which somebody waits.
    fn complete_waiting(&mut self, call: &str, person: Option<&Person>) {
        let waiting = std::mem::take(&mut self.lookup.waiting);
        let (now, later): (Vec<_>, Vec<_>) = waiting.into_iter().partition(|w| w.0 == call);
        self.lookup.waiting = later;
        let mut ids: Vec<String> = now.into_iter().map(|w| w.1).collect();
        if self.lookup.round.is_some() {
            let lacking = self.contacts.iter().filter(|c| c.call == call);
            ids.extend(lacking.map(|c| c.id.clone()));
        }
        let Some(person) = person else { return };
        let mut done = Vec::new();
        for id in ids {
            // Somebody is correcting it right now.
            if self.changing.as_ref() == Some(&id) {
                continue;
            }
            if let Some(before) = self.entry(&id) {
                let mut entry = before.clone();
                person.complete(&mut entry);
                if entry != before {
                    done.push((id, entry));
                }
            }
        }
        if !done.is_empty()
            && let Err(e) = self.save_entries(done)
        {
            self.complain("callbook", e);
        }
    }

    /// Adds what the callbook knows to a new contact, now or once the answer is there.
    pub fn complete_entry(&mut self, id: &str, entry: &mut Entry) {
        if !self.is_on(ITSELF) || self.service().is_err() || self.entry(id).is_some() {
            return;
        }
        let call = entry.get("CALL").trim().to_uppercase();
        match self.lookup.kept.get(&call) {
            Some(Some(person)) => person.complete(entry),
            Some(None) => {}
            None if is_call(&call) => self.lookup.waiting.push((call, id.into())),
            None => {}
        }
    }

    /// Whether the contacts of the whole logbook are being completed.
    pub fn is_completing(&self) -> bool {
        self.lookup.round.is_some()
    }

    /// Begins to complete all contacts without name or grid, or stops it.
    pub fn complete_logbook(&mut self) {
        if self.lookup.round.take().is_some() {
            return self.say("Stopped");
        }
        if let Err(e) = self.service() {
            let text = match e {
                "" => "Choose a callbook first",
                e => e,
            };
            return self.say(text);
        }
        let mut seen = HashSet::new();
        let lacking = self.contacts.iter().filter(|c| {
            (c.name.is_empty() || c.grid.is_empty())
                && is_call(&c.call)
                && !matches!(self.lookup.kept.get(&c.call), Some(None))
                && seen.insert(&c.call)
        });
        let left: VecDeque<String> = lacking.map(|c| c.call.clone()).collect();
        if left.is_empty() {
            return self.say("Every contact has a name and a grid already");
        }
        self.lookup.failed = 0;
        self.lookup.refused = None;
        self.lookup.round = Some(Round {
            all: left.len(),
            left,
            found: 0,
        });
    }

    /// Asks about these contacts, for what is empty in them.
    pub fn complete_these(&mut self, ids: &[String]) {
        if let Err(e) = self.service() {
            return self.say(match e {
                "" => "Choose a callbook in the settings first",
                e => e,
            });
        }
        let mut seen = HashSet::new();
        let calls = ids.iter().filter_map(|id| self.contact_by_id(id));
        let calls = calls.map(|c| c.call.clone()).filter(|c| is_call(c));
        let calls: Vec<String> = calls.filter(|c| seen.insert(c.clone())).collect();
        let known = |c: &String| self.lookup.kept.contains_key(c);
        let (known, left): (Vec<String>, Vec<String>) = calls.into_iter().partition(known);
        self.lookup.failed = 0;
        self.lookup.refused = None;
        self.lookup.round = Some(Round {
            all: known.len() + left.len(),
            found: 0,
            left: left.into(),
        });
        for call in known {
            let person = self.lookup.kept.get(&call).cloned().flatten();
            if let Some(round) = &mut self.lookup.round {
                round.found += usize::from(person.is_some());
            }
            self.complete_waiting(&call, person.as_deref());
        }
    }

    pub fn completing_words(&self) -> String {
        match &self.lookup.round {
            Some(r) => format!("{} of {} callsigns", r.all - r.left.len(), r.all),
            None => String::new(),
        }
    }

    /// How it stands with the callbook, for the settings.
    pub fn callbook_words(&self) -> String {
        match (self.service(), &self.lookup.trouble) {
            (Err(""), _) => "Off, nothing is sent".into(),
            (Err(_), _) => match self.option(WAY) {
                HAMQTH => "Needs your key".into(),
                _ => "Needs user and password".into(),
            },
            (Ok(_), Some(trouble)) => trouble.clone(),
            (Ok(_), None) => match self.lookup.kept.is_empty() {
                true => "Not asked yet".into(),
                false => "Works".into(),
            },
        }
    }

    /// Tries the callbook with the own callsign.
    pub fn try_callbook(&mut self) {
        let own = self.text("Callsign").trim().to_uppercase();
        self.lookup.kept.remove(&own);
        match self.service() {
            Err(e) => self.say(if e.is_empty() {
                "The callbook is off"
            } else {
                e
            }),
            Ok(_) => {
                if let Err(e) = self.look_up(&own) {
                    self.say(match own.is_empty() {
                        true => "Enter your callsign on the page Station first".into(),
                        false => e,
                    });
                }
            }
        }
    }

    /// Everything about a callsign that is known right now.
    pub fn facts_of(&self, call: &str) -> Facts {
        let call = call.trim().to_uppercase();
        let countries = self.countries();
        let place = countries.find(&call);
        let person = self.lookup.kept.get(&call).cloned().flatten();
        let of_person = person.as_deref().filter(|p| p.call == call);
        let grid = of_person.and_then(|p| Location::from_grid(&p.grid));
        let exact = grid
            .map(|l| (l.latitude, l.longitude))
            .or(of_person.and_then(|p| p.place));
        let there = exact.or(place.map(|p| (p.latitude, p.longitude)));
        let home = self.sky.home().map(|h| (h.latitude, h.longitude));
        let (hz, mode) = self
            .receiver()
            .map_or((0.0, ""), |rx| (self.on_air(rx), rx.mode.label()));
        let words = match self.service() {
            _ if person.is_some() => String::new(),
            Err(e) => e.into(),
            Ok(_) if self.is_asking(&call) => format!("Asking {}", self.option(WAY)),
            Ok(_) if self.lookup.kept.contains_key(&call) => {
                format!("{} does not know this callsign.", self.option(WAY))
            }
            Ok(_) => self.lookup.trouble.clone().unwrap_or_default(),
        };
        let usual = place.map(|p| p.part.unwrap_or(p.entity));
        Facts {
            country: usual.map_or(String::new(), |e| e.name.clone()),
            prefix: usual.map_or(String::new(), |e| e.prefix.clone()),
            dxcc: place.map(|p| p.entity.number),
            continent: place.map_or(String::new(), |p| p.continent.into()),
            cq: of_person.and_then(|p| p.cq).or(place.map(|p| p.cq)),
            itu: of_person.and_then(|p| p.itu).or(place.map(|p| p.itu)),
            way: home.zip(there).map(|(home, there)| way(home, there)),
            exact: exact.is_some(),
            standing: self.standing(&call, hz, mode),
            earlier: self
                .contacts
                .iter()
                .filter(|c| c.call == call)
                .map(|c| c.id.clone())
                .collect(),
            person,
            words,
            call,
        }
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

    /// The tool `lookup`.
    pub fn lookup_state(&self, call: &str) -> Value {
        let f = self.facts_of(call);
        let person = f.person.as_ref().map(|p| {
            json!({
                "callsign": p.call, "name": p.name, "city": p.city, "country": p.country, "grid": p.grid,
                "state": p.state, "county": p.county, "iota": p.iota, "dok": p.dok, "qsl_via": p.manager,
                "lotw": p.lotw, "eqsl": p.eqsl, "bureau": p.bureau, "page": p.page,
                "source": self.option(WAY),
            })
        });
        let s = f.standing;
        json!({
            "callsign": f.call, "country": f.country, "prefix": f.prefix, "dxcc": f.dxcc,
            "continent": f.continent, "cq_zone": f.cq, "itu_zone": f.itu,
            "distance_km": f.way.map(|w| w.km.round()),
            "bearing": f.way.map(|w| w.bearing.round()),
            "long_way_km": f.way.map(|w| w.long().km.round()),
            "long_way_bearing": f.way.map(|w| w.long().bearing.round()),
            "place_is_exact": f.exact,
            "person": person,
            "asking": self.is_asking(&f.call),
            "note": f.words,
            "standing": {
                "country": s.country.label(), "country_on_band": s.band.label(),
                "country_in_mode": s.mode.label(), "country_on_band_and_mode": s.slot.label(),
                "cq_zone": s.zone.label(), "callsign": s.call.label(),
                "callsign_on_band_and_mode": s.call_slot.label(),
            },
            "contacts": f.earlier,
        })
    }

    // The country file

    pub fn country_file_words(&self) -> String {
        if self.lookup.file.is_some() {
            return "Loading".into();
        }
        let countries = self.countries();
        let v = countries.version();
        match v.len() {
            8 => format!("Of {}-{}-{}", &v[..4], &v[4..6], &v[6..]),
            _ => "Built in".into(),
        }
    }

    /// Loads the newest country file.
    pub fn renew_countries(&mut self) {
        if self.lookup.file.is_some() {
            return;
        }
        let url = match &self.lookup.server {
            Some(server) => format!("{server}/cty.csv"),
            None => COUNTRY_FILE.into(),
        };
        let (sender, file) = channel();
        std::thread::spawn(move || {
            let text = fetch(&url, None, Duration::from_secs(120));
            let text = text.and_then(|(status, text)| match status {
                200 => Ok(text.replace('\r', "")),
                n => Err(format!("it answered with error {n}")),
            });
            // It must be good before it takes the place of the other one.
            let _ = sender.send(text.and_then(|t| Countries::read(&t).map(|_| t)));
        });
        self.lookup.file = Some(file);
    }

    fn take_country_file(&mut self) -> bool {
        let Some(result) = &self.lookup.file else {
            return false;
        };
        let result = match result.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("the download broke off".into()),
            Ok(result) => result,
        };
        self.lookup.file = None;
        let done = result.and_then(|text| {
            let folder = crate::awards::folder().ok_or("there is no home folder")?;
            keep(&folder, crate::awards::COUNTRY_FILE, &text)?;
            self.awards.forget_countries();
            Ok(())
        });
        match done {
            Ok(()) => self.say(format!(
                "The country file is new. {}",
                self.country_file_words()
            )),
            Err(e) => self.complain("callbook", format!("The country file was not loaded: {e}")),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::web;

    const PERSON: &str =
        r#"{"callsign":"DL0XYZ","nick":"Eva","qth":"Teststadt","location":{"grid":"JO40"}}"#;
    const NO_SESSION: &str =
        "<QRZDatabase><Session><Error>Session Timeout</Error></Session></QRZDatabase>";
    const SIGNED_IN: &str = "<QRZDatabase><Session><Key>k1</Key></Session></QRZDatabase>";
    const FOUND: &str = "<QRZDatabase><Callsign><call>DL0XYZ</call><fname>Eva</fname></Callsign>\
        <Session><Key>k1</Key></Session></QRZDatabase>";
    const NOT_FOUND: &str =
        "<QRZDatabase><Session><Key>k1</Key><Error>Not found: Q1</Error></Session></QRZDatabase>";
    const WRONG: &str =
        "<QRZDatabase><Session><Error>Username/password incorrect</Error></Session></QRZDatabase>";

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

    #[test]
    fn asks_hamqth() {
        let key = Service::HamQth {
            key: "hqk_1".into(),
        };
        let answer = |status, body| {
            let (server, asked) = web(vec![(status, body)]);
            let reply = ask(&server, &key, "DL0XYZ/P", None).person;
            (reply, asked.join().unwrap().remove(0))
        };
        let (reply, asked) = answer("200 OK", PERSON);
        assert_eq!(reply.unwrap().unwrap().name, "Eva");
        assert!(asked.starts_with("GET /api/v2/callbook/DL0XYZ%2FP?app=perfect-sdr "));
        assert!(
            asked
                .to_lowercase()
                .contains("authorization: bearer hqk_1\r\n")
        );
        assert_eq!(answer("404 Not Found", "{}").0, Ok(None));
        assert!(matches!(
            answer("401 Unauthorized", "{}").0,
            Err(Trouble::Refused(_))
        ));
        for (status, body) in [
            ("200 OK", "<html>"),
            ("429 Too Many Requests", ""),
            ("500 Internal Server Error", ""),
        ] {
            assert!(
                matches!(answer(status, body).0, Err(Trouble::Other(_))),
                "{status}"
            );
        }
        let nobody = ask("http://127.0.0.1:1", &key, "DL0XYZ", None).person;
        assert!(matches!(nobody, Err(Trouble::Other(_))));
    }

    #[test]
    fn signs_in_at_qrz_only_when_needed() {
        let service = Service::Qrz {
            user: "q1abc".into(),
            password: "a;b&c".into(),
        };
        let run = |answers: Vec<&'static str>, session: Option<&str>| {
            let (server, asked) = web(answers.into_iter().map(|a| ("200 OK", a)).collect());
            let reply = ask(&server, &service, "DL0XYZ", session.map(String::from));
            let asked = asked.join().unwrap();
            let first = |t: String| t.lines().next().unwrap().to_string();
            (reply, asked.into_iter().map(first).collect::<Vec<_>>())
        };
        let (reply, asked) = run(vec![SIGNED_IN, FOUND], None);
        assert_eq!(reply.person.unwrap().unwrap().name, "Eva");
        assert_eq!(reply.session.as_deref(), Some("k1"));
        assert!(asked[0].contains("username=q1abc;password=a%3Bb%26c;agent=perfect-sdr-"));
        assert!(asked[1].contains("?s=k1;callsign=DL0XYZ "));
        // With a key that is still good, and with one that has ended.
        assert!(run(vec![FOUND], Some("k1")).0.person.unwrap().is_some());
        let (reply, asked) = run(vec![NO_SESSION, SIGNED_IN, FOUND], Some("old"));
        assert!(reply.person.unwrap().is_some());
        assert_eq!(asked.len(), 3);
        assert_eq!(run(vec![NOT_FOUND], Some("k1")).0.person, Ok(None));
        let (reply, _) = run(vec![WRONG], None);
        assert!(matches!(reply.person, Err(Trouble::Refused(t)) if t.contains("incorrect")));
        let (reply, _) = run(vec!["<html>"], Some("k1"));
        assert!(matches!(reply.person, Err(Trouble::Other(_))));
    }
}
