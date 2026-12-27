// SPDX-License-Identifier: MPL-2.0

//! Online logbooks: which contacts go where, when, and what was confirmed there.
//!
//! Talking to the services is the work of `perfect-sdr-upload`, in a thread for each of them. Which contacts still wait
//! is seen from the logbook itself, so nothing is lost without a connection. How to get into the services is in a file
//! of its own on this device, see `docs/online-logs.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use perfect_sdr_logbook::Contact as Entry;
use perfect_sdr_upload::{
    self as upload, Account, Answer, Confirmed, Halt, Item as Upload, Places, Service, State, Web,
};
use serde_json::{Value, json};

use crate::config;
use crate::dialogs::Item;
use crate::orbit_data::agent;
use crate::station::*;
use crate::sync::ago;

/// The page of the settings.
pub const PAGE: &str = "Online logs";
/// The service that the page shows.
pub const WHICH: &str = "Online log";

/// The switches that send new contacts, in the order of [`Service::ALL`].
const SEND: [&str; 7] = [
    "Send new contacts to LoTW",
    "Send new contacts to eQSL",
    "Send new contacts to QRZ",
    "Send new contacts to Club Log",
    "Send new contacts to HRDLog",
    "Send new contacts to Wavelog",
    "Send new contacts to HamQTH",
];
/// The switches that fetch confirmations. The last ones do not exist.
const FETCH: [&str; 7] = [
    "Fetch confirmations from LoTW",
    "Fetch confirmations from eQSL",
    "Fetch confirmations from QRZ",
    "Fetch matches from Club Log",
    "",
    "Fetch confirmations from Wavelog",
    "",
];

/// All switches. They are off at the start.
pub fn switches() -> impl Iterator<Item = &'static str> {
    SEND.into_iter()
        .chain(FETCH)
        .filter(|name| !name.is_empty())
}

pub const SECRETS: [&str; 7] = [
    "LoTW password",
    "eQSL password",
    "QRZ API key",
    "Club Log API key",
    "HRDLog upload code",
    "Wavelog API key",
    "HamQTH API key",
];

/// The other fields: user, place and station of [`Account`], and what stands in them as long as they are empty.
type Field = Option<(&'static str, &'static str)>;
const FIELDS: [[Field; 3]; 7] = [
    [
        Some(("LoTW user name", "")),
        Some(("TQSL program", "")),
        Some(("TQSL station location", "")),
    ],
    [
        Some(("eQSL user name", "")),
        None,
        Some(("eQSL QTH nickname", "")),
    ],
    [None; 3],
    [None; 3],
    [None; 3],
    [
        None,
        Some(("Wavelog address", "https://log.example.org")),
        Some(("Wavelog station ID", "1")),
    ],
    [None; 3],
];

/// Those of all services. They belong to one own callsign, so they are not among the usual settings.
pub fn texts() -> impl Iterator<Item = &'static str> {
    let others = FIELDS.into_iter().flatten().flatten().map(|f| f.0);
    SECRETS.into_iter().chain(others)
}

/// The rows of the page that say how it goes.
const CONTACTS: &str = "Contacts to send";
const CONFIRMATIONS: &str = "Confirmations";
const EVERYTHING: &str = "From the beginning";
const PROBLEM: &str = "How it goes";

pub const ABOUT: &[(&str, &str)] = &[
    (WHICH, "Each needs an account that you have made there."),
    (
        "LoTW user name",
        "Of the LoTW website. Empty means your callsign.",
    ),
    (
        "LoTW password",
        "Of the LoTW website, only to fetch confirmations.",
    ),
    (
        "TQSL program",
        "Only if the app does not find it by itself.",
    ),
    ("TQSL station location", "As you have named it in TQSL."),
    ("eQSL user name", "Empty means your callsign."),
    (
        "eQSL QTH nickname",
        "Only if you have several places at eQSL.",
    ),
    ("QRZ API key", "On QRZ.com in the settings of your logbook."),
    (
        "Club Log API key",
        "Made in the settings of Club Log. Begins with cl_.",
    ),
    ("HRDLog upload code", "HRDLog has sent it to you by mail."),
    (
        "Wavelog address",
        "Of your own server, with Wavelog or Cloudlog.",
    ),
    ("Wavelog API key", "It needs the right to read and write."),
    (
        "Wavelog station ID",
        "The number of the station location there.",
    ),
    (
        "HamQTH API key",
        "On HamQTH.com, with the right to change your log.",
    ),
    (EVERYTHING, "Useful after you have imported old contacts."),
];

pub const HELP: &[(&str, &str)] = &[
    (
        "Online logs",
        "Sends your contacts to LoTW, eQSL, QRZ, Club Log, HRDLog, Wavelog and HamQTH, and fetches what was confirmed.",
    ),
    (
        WHICH,
        "The service you set up below. You can use several at the same time. Each of your own callsigns has its own access.",
    ),
    (
        "LoTW user name",
        "The name for the website of the Logbook of the World, mostly your callsign. It is needed only for confirmations.",
    ),
    (
        "LoTW password",
        "The password of the LoTW website, not that of your certificate. It stays on this device.",
    ),
    (
        "TQSL program",
        "LoTW takes only signed contacts. The free program TQSL of the ARRL signs and sends them. Type its path if the app does not find it.",
    ),
    (
        "TQSL station location",
        "The name of the station location in TQSL that fits this callsign. If there is only one, the app takes it.",
    ),
    (
        "eQSL user name",
        "The name of your eQSL account, if it is not the callsign.",
    ),
    (
        "eQSL password",
        "The password of your eQSL account. It stays on this device.",
    ),
    (
        "eQSL QTH nickname",
        "The short name of the place at eQSL, if this callsign has several there.",
    ),
    (
        "QRZ API key",
        "The key of your logbook at QRZ.com. Their logbook lets other programs in only with a subscription.",
    ),
    (
        "Club Log API key",
        "Make it in the settings of Club Log on the page API. It works for the callsigns of your account there.",
    ),
    (
        "HRDLog upload code",
        "The code that HRDLog.net has sent you when you made your account.",
    ),
    (
        "Wavelog address",
        "The address of your server with Wavelog or Cloudlog, as you open it in the browser.",
    ),
    (
        "Wavelog API key",
        "Make it in your Wavelog or Cloudlog under API keys, for reading and writing.",
    ),
    (
        "Wavelog station ID",
        "The number of the station location. It stands in the address when you edit the location in Wavelog.",
    ),
    (
        "HamQTH API key",
        "Make it on HamQTH.com in your settings, with the right to change your log.",
    ),
    (
        "Send new contacts to LoTW",
        "Signs and sends new contacts with TQSL, at most every 10 minutes. Contacts from before stay here until you press Send all.",
    ),
    (
        "Send new contacts to eQSL",
        "Sends each new contact, without the name, the place and your notes. Contacts from before stay here until you press Send all.",
    ),
    (
        "Send new contacts to QRZ",
        "Sends each new contact, without the name, the place and your notes. What you correct later is corrected there too.",
    ),
    (
        "Send new contacts to Club Log",
        "Sends each new contact, without the name, the place and your notes. What you correct later is corrected there too.",
    ),
    (
        "Send new contacts to HRDLog",
        "Sends each new contact, without the name, the place and your notes. What you correct later is corrected there too.",
    ),
    (
        "Send new contacts to Wavelog",
        "Sends each new contact with everything in it to your own server.",
    ),
    (
        "Send new contacts to HamQTH",
        "Sends each new contact, without the name, the place and your notes. What you correct later is corrected there too.",
    ),
    (
        "Fetch confirmations from LoTW",
        "Looks once a day which contacts LoTW has confirmed, and notes it in the logbook.",
    ),
    (
        "Fetch confirmations from eQSL",
        "Looks once a day which cards have come to your eQSL inbox, and notes it in the logbook.",
    ),
    (
        "Fetch confirmations from QRZ",
        "Looks once a day which contacts QRZ has confirmed, and notes it in the logbook.",
    ),
    (
        "Fetch matches from Club Log",
        "Looks once a day which contacts are in the log of the other station too, and notes it in the logbook.",
    ),
    (
        "Fetch confirmations from Wavelog",
        "Looks once a day which contacts Wavelog knows as confirmed by LoTW, eQSL or a paper card.",
    ),
    (
        CONTACTS,
        "How many contacts of this callsign are not there yet. Without a connection they wait. Send all sends those from before too.",
    ),
    (
        CONFIRMATIONS,
        "How many contacts of this callsign are confirmed there. Fetch now asks for what is new.",
    ),
    (
        EVERYTHING,
        "Asks for all confirmations again, not only for the new ones, for example after you have imported old contacts.",
    ),
    (
        PROBLEM,
        "After an error the app waits. If the access is refused it stops completely, because some services lock out who keeps asking.",
    ),
    (
        "Send to all online logs",
        "Sends all contacts that are missing at the services you have set up.",
    ),
    (
        "Fetch from all online logs",
        "Asks the services you have set up which contacts were confirmed.",
    ),
];

const DAY: f64 = 86_400.0;
/// So long before the switch was turned on a contact can have begun and still be a new one.
const JUST_NOW: f64 = 600.0;
/// Signing starts a program, and LoTW works in batches anyway.
const LOTW_EVERY: f64 = 600.0;
/// Contacts that are given to a thread at once. What became of them is saved about every two seconds.
const LOAD: usize = 1000;
/// How many minutes to wait after the first, the second... error in a row.
const PAUSES: [f64; 5] = [1.0, 2.0, 5.0, 15.0, 60.0];

fn at(service: Service) -> usize {
    service as usize
}

fn named(label: &str) -> Service {
    let mut all = Service::ALL.into_iter();
    all.find(|s| s.label() == label).unwrap_or(Service::Lotw)
}

pub fn labels() -> Vec<&'static str> {
    Service::ALL.map(Service::label).to_vec()
}

/// What the page shows for one service.
pub fn items(way: &str) -> Vec<(&'static str, Item)> {
    let service = named(way);
    let mut items = vec![
        (WHICH, Item::Options),
        ("Access for", Item::State(Station::access_words, |_| None)),
    ];
    let [user, place, station] = FIELDS[at(service)].map(|f| f.map(|(n, e)| (n, Item::Text(e))));
    items.extend(place.filter(|_| service != Service::Lotw));
    items.extend(user);
    items.push((SECRETS[at(service)], Item::Text("")));
    items.extend(station.filter(|_| service.can_send()));
    if service == Service::Lotw && service.can_send() {
        items.push(("TQSL program", Item::Text("")));
    }
    if service.can_send() {
        items.push((SEND[at(service)], Item::Check));
        items.push((
            CONTACTS,
            Item::State(Station::unsent_words, Station::unsent_deed),
        ));
    }
    if service.can_confirm() {
        items.push((FETCH[at(service)], Item::Check));
        items.push((
            CONFIRMATIONS,
            Item::State(Station::confirmed_words, |s| {
                s.can_fetch()
                    .then_some(("Fetch now", |s| s.press_fetch(false)))
            }),
        ));
        items.push((
            EVERYTHING,
            Item::State(
                |_| String::new(),
                |s| {
                    s.can_fetch()
                        .then_some(("Fetch all again", |s| s.press_fetch(true)))
                },
            ),
        ));
    }
    items.push((
        PROBLEM,
        Item::State(Station::online_words, Station::online_deed),
    ));
    items
}

/// What is said below the page.
pub fn note(way: &str) -> &'static str {
    match named(way) {
        Service::Lotw if !Service::Lotw.can_send() => {
            "LoTW takes only contacts that were signed by the program TQSL, which runs only on computers. Here you can fetch \
             what was confirmed."
        }
        Service::Lotw => {
            "Install TQSL from the ARRL and set up your certificate in it first. The app starts it to sign and send."
        }
        Service::Wavelog => "Your server gets the whole contact, also the name and your notes.",
        Service::HamQth => {
            "HamQTH gets call, time, band, mode, reports and locators. The access stays on this device."
        }
        _ => {
            "The service gets call, time, band, mode, reports and locators, but not the name, the address and your notes. \
             The access stays on this device."
        }
    }
}

/// Why nothing is asked at the moment.
#[derive(Clone, Default, Debug, PartialEq)]
struct Pause {
    /// Empty if all is well.
    why: String,
    /// When to try again, in seconds since 1970. Without it only the person can go on.
    until: Option<f64>,
    /// The service has said how long, so nobody may cut it short.
    ordered: bool,
    tries: usize,
}

impl Pause {
    fn after(halt: Halt, before: &Self) -> Self {
        match halt {
            Halt::Stop(why) => Self {
                why,
                ..Self::default()
            },
            Halt::Later(why, wait) => {
                let usual = PAUSES[before.tries.min(PAUSES.len() - 1)] * 60.0;
                Self {
                    why,
                    until: Some(now() + wait.map_or(usual, |w| w.as_secs_f64())),
                    ordered: wait.is_some(),
                    tries: before.tries + 1,
                }
            }
        }
    }

    fn is_over(&self) -> bool {
        self.why.is_empty() || self.until.is_some_and(|until| now() >= until)
    }

    fn is_stop(&self) -> bool {
        !self.why.is_empty() && self.until.is_none()
    }

    /// The person wants to try again.
    fn end(&mut self) {
        if !self.ordered {
            *self = Self::default();
        }
    }
}

/// The access to a service with one own callsign, and how far it is.
#[derive(Clone)]
struct Access {
    service: Service,
    account: Account,
    /// Since when new contacts are sent, in seconds since 1970.
    since: Option<f64>,
    /// Older ones that the person wants to send.
    asked: BTreeSet<String>,
    /// What the service did not want: the sum of the contact and the reason.
    refused: BTreeMap<String, (String, String)>,
    /// Where to go on fetching.
    fetched_to: String,
    fetched_at: Option<f64>,
    sending: Pause,
    fetching: Pause,
    /// The person waits for the confirmations. True means all of them.
    wants: Option<bool>,
    sent_at: f64,
    /// What the last fetching has brought: new ones, and those that are not in the logbook.
    brought: Option<(usize, usize)>,
}

impl Access {
    fn new(service: Service, account: Account) -> Self {
        Self {
            service,
            account,
            since: None,
            asked: BTreeSet::new(),
            refused: BTreeMap::new(),
            fetched_to: String::new(),
            fetched_at: None,
            sending: Pause::default(),
            fetching: Pause::default(),
            wants: None,
            sent_at: 0.0,
            brought: None,
        }
    }

    fn is(&self, service: Service, call: &str) -> bool {
        self.service == service && self.account.call == call
    }

    fn read(all: &Value) -> Option<Self> {
        let text = |name: &str| all[name].as_str().unwrap_or_default().to_string();
        let mut services = Service::ALL.into_iter();
        let service = services.find(|s| s.label() == all["service"])?;
        let account = Account {
            call: text("callsign"),
            user: text("user"),
            secret: text("secret"),
            place: text("place"),
            station: text("station"),
        };
        let pause = |name: &str| {
            let pause = &all[name];
            Pause {
                why: pause["why"].as_str().unwrap_or_default().into(),
                until: pause["until"].as_f64(),
                ordered: pause["ordered"] == true,
                tries: 0,
            }
        };
        let asked = all["asked"].as_array().into_iter().flatten();
        let refused = all["refused"].as_object().into_iter().flatten();
        let refused = refused.filter_map(|(id, r)| {
            let part = |i: usize| Some(r[i].as_str()?.to_string());
            Some((id.clone(), (part(0)?, part(1)?)))
        });
        Some(Self {
            since: all["since"].as_f64(),
            asked: asked.filter_map(|id| Some(id.as_str()?.into())).collect(),
            refused: refused.collect(),
            fetched_to: text("fetched_to"),
            fetched_at: all["fetched_at"].as_f64(),
            sending: pause("sending"),
            fetching: pause("fetching"),
            ..Self::new(service, account)
        })
    }

    fn write(&self) -> Value {
        let a = &self.account;
        let pause = |p: &Pause| json!({"why": p.why, "until": p.until, "ordered": p.ordered});
        let refused = self.refused.iter();
        let refused: serde_json::Map<_, _> = refused
            .map(|(id, (sum, why))| (id.clone(), json!([sum, why])))
            .collect();
        json!({
            "service": self.service.label(), "callsign": a.call, "user": a.user, "secret": a.secret, "place": a.place,
            "station": a.station, "since": self.since, "asked": self.asked, "refused": refused,
            "fetched_to": self.fetched_to, "fetched_at": self.fetched_at,
            "sending": pause(&self.sending), "fetching": pause(&self.fetching),
        })
    }
}

fn path() -> Option<PathBuf> {
    Some(config::folder()?.join("online-logs.json"))
}

fn load(path: &Path) -> Vec<Access> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let all: Value = serde_json::from_str(&text).unwrap_or_default();
    all.as_array()
        .into_iter()
        .flatten()
        .filter_map(Access::read)
        .collect()
}

/// What matters of a contact, so that not every look needs the whole logbook.
struct Row {
    id: String,
    call: String,
    /// When it began, in seconds since 1970.
    at: f64,
    states: [State; 7],
    confirmed: [bool; 7],
    sum: String,
}

/// What a thread tells.
enum News {
    Told(String, Answer),
    Sent(Result<(), Halt>),
    Fetched(Result<Confirmed, Halt>),
}

struct Job {
    service: Service,
    call: String,
    news: Receiver<News>,
    wanted: Arc<AtomicBool>,
    /// The contacts as they are sent.
    items: Arc<Vec<Upload>>,
    done: usize,
    sent: usize,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.wanted.store(false, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct OnlineLogs {
    all: Vec<Access>,
    /// The own callsign whose access is in the fields.
    shown: Option<String>,
    jobs: Vec<Job>,
    rows: Vec<Row>,
    /// The state of the logbook that the rows were made from.
    seen: Option<u64>,
    unsaved: bool,
    /// Where the services are, if not at the usual places. For tests.
    pub places: Option<Places>,
}

impl OnlineLogs {
    fn get(&self, service: Service, call: &str) -> Option<&Access> {
        self.all.iter().find(|a| a.is(service, call))
    }

    fn get_mut(&mut self, service: Service, call: &str) -> Option<&mut Access> {
        self.all.iter_mut().find(|a| a.is(service, call))
    }

    fn job(&self, service: Service, call: &str) -> Option<&Job> {
        let mut jobs = self.jobs.iter();
        jobs.find(|j| j.service == service && j.call == call)
    }

    /// The contacts that are not at the service, or not as they are now.
    fn open<'a>(&'a self, access: &'a Access) -> impl Iterator<Item = &'a Row> {
        let service = at(access.service);
        let own = self.rows.iter().filter(|r| r.call == access.account.call);
        own.filter(move |r| matches!(r.states[service], State::Missing | State::Changed))
    }

    /// Those of them that are sent as soon as it is possible.
    fn waiting<'a>(&'a self, access: &'a Access) -> impl Iterator<Item = &'a Row> {
        let service = at(access.service);
        self.open(access).filter(move |r| {
            let refused = access.refused.get(&r.id).is_some_and(|x| x.0 == r.sum);
            let new = access
                .since
                .is_some_and(|since| r.at >= since || r.states[service] == State::Changed);
            !refused && (new || access.asked.contains(&r.id))
        })
    }

    /// What must not be in the log, and what stands there instead.
    pub fn private(&self) -> Vec<(&str, &'static str)> {
        let parts = self.all.iter().map(|a| &a.account);
        parts
            .flat_map(|a| {
                [
                    (a.secret.as_str(), "(secret)"),
                    (&a.user, "(user)"),
                    (&a.station, "(place)"),
                ]
            })
            .collect()
    }

    fn save(&mut self) -> Result<(), String> {
        if !std::mem::take(&mut self.unsaved) {
            return Ok(());
        }
        let all: Vec<Value> = self.all.iter().map(Access::write).collect();
        let path = path().ok_or("there is no home folder")?;
        config::write_private(&path, &json!(all).to_string()).map_err(|e| e.to_string())
    }
}

/// The work of a thread for sending.
fn send(
    web: Web,
    service: Service,
    account: Account,
    items: Arc<Vec<Upload>>,
    tell: Sender<News>,
    wanted: Arc<AtomicBool>,
) {
    let mut each = |id: &str, answer| {
        tell.send(News::Told(id.into(), answer)).is_ok() && wanted.load(Ordering::Relaxed)
    };
    let end = upload::upload(&web, service, &account, &items, &mut each);
    let _ = tell.send(News::Sent(end));
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

impl Station {
    /// Reads the access to the services, at the start.
    pub fn load_online_logs(&mut self) {
        for name in texts() {
            self.texts.insert(name, String::new());
        }
        self.online.all = path().map(|p| load(&p)).unwrap_or_default();
        self.show_access();
    }

    fn call_in_use(&self) -> String {
        self.text("Callsign").trim().to_uppercase()
    }

    /// The access that is in the fields.
    fn typed_access(&self, service: Service, call: &str) -> Account {
        let field = |f: Field| f.map_or(String::new(), |f| self.text(f.0).trim().into());
        let [user, place, station] = FIELDS[at(service)].map(field);
        Account {
            call: call.into(),
            user,
            secret: self.text(SECRETS[at(service)]).trim().into(),
            place,
            station,
        }
    }

    /// Puts the access for the callsign in use into the fields.
    fn show_access(&mut self) {
        let call = self.call_in_use();
        for service in Service::ALL {
            let account = self.online.get(service, &call).map(|a| a.account.clone());
            let account = account.unwrap_or_default();
            self.texts.insert(SECRETS[at(service)], account.secret);
            let texts = [account.user, account.place, account.station];
            for (field, text) in FIELDS[at(service)].into_iter().zip(texts) {
                if let Some((name, _)) = field {
                    self.texts.insert(name, text);
                }
            }
        }
        self.online.shown = Some(call);
    }

    /// Changes the access to a service. An empty one is forgotten.
    fn set_access(&mut self, service: Service, account: Account) {
        let empty = Account {
            call: account.call.clone(),
            ..Account::default()
        };
        let online = &mut self.online;
        match online.get(service, &account.call) {
            Some(old) if old.account == account => return,
            None if account == empty => return,
            _ => {}
        }
        // What was on its way went with the old one.
        online
            .jobs
            .retain(|j| j.service != service || j.call != account.call);
        if account == empty {
            online.all.retain(|a| !a.is(service, &account.call));
        } else if let Some(access) = online.get_mut(service, &account.call) {
            access.account = account;
            access.refused.clear();
            (access.sending, access.fetching) = Default::default();
        } else {
            online.all.push(Access::new(service, account));
        }
        online.unsaved = true;
    }

    /// Takes over what was typed, and what belongs to another callsign.
    fn note_access(&mut self) {
        let is_mine = |name: &str| name == "Callsign" || texts().any(|t| t == name);
        // Not with half a password or half a callsign.
        if self.editing.is_some_and(is_mine) {
            return;
        }
        let call = self.call_in_use();
        let shown = self.online.shown.clone().unwrap_or_default();
        // What was typed before there was a callsign is for the first one.
        let owner = if shown.is_empty() { &call } else { &shown };
        for service in Service::ALL {
            let account = self.typed_access(service, owner);
            let nothing = account == self.typed_access_of_nobody(owner);
            if !owner.is_empty() && !(shown.is_empty() && nothing) {
                self.set_access(service, account);
            }
        }
        if shown != call {
            self.show_access();
        }
    }

    fn typed_access_of_nobody(&self, call: &str) -> Account {
        Account {
            call: call.into(),
            ..Account::default()
        }
    }

    /// The access with what the app can find out by itself.
    fn whole_account(&self, access: &Access) -> Account {
        let mut account = access.account.clone();
        if access.service == Service::Lotw && account.station.is_empty() {
            let all = config::home().map(|h| upload::locations(&h));
            let mut fits = all.unwrap_or_default().into_iter();
            let mut fits = fits.by_ref().filter(|l| l.call == account.call);
            // With two of them the person has to choose.
            if let (Some(one), None) = (fits.next(), fits.next()) {
                account.station = one.name;
            }
        }
        account
    }

    /// Runs every two seconds: saves what became of the contacts, and starts what is to be done.
    pub fn follow_online_logs(&mut self) {
        self.note_access();
        self.hear_online_logs();
        self.count_contacts();
        for i in 0..self.online.all.len() {
            let access = &self.online.all[i];
            let on = self.is_on(SEND[at(access.service)]);
            let ready = on && self.whole_account(access).can_send(access.service).is_ok();
            let access = &mut self.online.all[i];
            let since = match (ready, access.since) {
                (true, None) => Some(now() - JUST_NOW),
                (true, since) => since,
                // A program that is gone for a moment does not make old contacts of the new ones.
                (false, since) => since.filter(|_| on),
            };
            if access.since != since {
                access.since = since;
                self.online.unsaved = true;
            }
        }
        for service in Service::ALL {
            if self.online.jobs.iter().all(|j| j.service != service) {
                self.start_online_job(service);
            }
        }
        if let Err(e) = self.online.save() {
            self.complain("online", format!("The online logs could not be saved: {e}"));
        }
    }

    /// Looks through the logbook after something in it has changed.
    fn count_contacts(&mut self) {
        let state = self.records.changes;
        if self.online.seen == Some(state) {
            return;
        }
        self.online.seen = Some(state);
        self.online.rows.clear();
        // Most people do not use this.
        if self.online.all.is_empty() {
            self.online.seen = None;
            return;
        }
        let first = self.first_callsign();
        let row = |(id, entry): (&str, Entry)| Row {
            id: id.into(),
            call: made_as(&entry, &first),
            at: upload::minutes(&entry).map_or(0.0, |m| m as f64 * 60.0),
            states: Service::ALL.map(|s| upload::state(s, &entry)),
            confirmed: Service::ALL.map(|s| upload::is_confirmed(s, &entry)),
            sum: upload::sum(&entry),
        };
        self.online.rows = self.records.entries().map(row).collect();
        let there: BTreeSet<&str> = self.online.rows.iter().map(|r| r.id.as_str()).collect();
        for access in &mut self.online.all {
            let before = access.asked.len() + access.refused.len();
            access.asked.retain(|id| there.contains(id.as_str()));
            access.refused.retain(|id, _| there.contains(id.as_str()));
            self.online.unsaved |= before != access.asked.len() + access.refused.len();
        }
    }

    fn start_online_job(&mut self, service: Service) {
        for i in 0..self.online.all.len() {
            let access = &self.online.all[i];
            if access.service != service {
                continue;
            }
            let account = self.whole_account(access);
            if access.sending.is_over() && account.can_send(service).is_ok() {
                // While the person is changing one it is not finished.
                let changing = self.changing.as_deref();
                let waiting = self.online.waiting(access);
                let ids = waiting.filter(|r| Some(r.id.as_str()) != changing);
                let ids: Vec<String> = ids.map(|r| r.id.clone()).take(LOAD).collect();
                let asked = ids.iter().any(|id| access.asked.contains(id));
                let soon = service == Service::Lotw && now() - access.sent_at < LOTW_EVERY;
                if !ids.is_empty() && (asked || !soon) {
                    self.online.all[i].sent_at = now();
                    return self.start_sending(service, account, &ids);
                }
            }
            let old = access.fetched_at.is_none_or(|t| now() - t >= DAY);
            let daily = old && self.is_on(FETCH[at(service)]);
            let wanted = access.wants.is_some() || daily;
            if wanted && access.fetching.is_over() && account.can_confirm(service).is_ok() {
                let since = match access.wants {
                    Some(true) => String::new(),
                    _ => access.fetched_to.clone(),
                };
                return self.start_fetching(service, account, since);
            }
        }
    }

    fn web(&self) -> Web {
        let name = concat!("perfect-sdr/", env!("CARGO_PKG_VERSION"));
        match &self.online.places {
            Some(places) => Web::new(&agent(), name, places.clone()).in_a_hurry(),
            None => Web::new(&agent(), name, Places::default()),
        }
    }

    fn start_sending(&mut self, service: Service, account: Account, ids: &[String]) {
        let item = |id: &String| {
            Some(Upload {
                id: id.clone(),
                contact: self.entry(id)?,
            })
        };
        let items: Arc<Vec<Upload>> = Arc::new(ids.iter().filter_map(item).collect());
        let (tell, news) = channel();
        let wanted = Arc::new(AtomicBool::new(true));
        let call = account.call.clone();
        let (web, mine, goes_on) = (self.web(), items.clone(), wanted.clone());
        std::thread::spawn(move || send(web, service, account, mine, tell, goes_on));
        self.online.jobs.push(Job {
            service,
            call,
            news,
            wanted,
            items,
            done: 0,
            sent: 0,
        });
    }

    fn start_fetching(&mut self, service: Service, account: Account, since: String) {
        let (tell, news) = channel();
        let (web, call) = (self.web(), account.call.clone());
        std::thread::spawn(move || {
            let found = upload::confirmations(&web, service, &account, &since, now());
            let _ = tell.send(News::Fetched(found));
        });
        self.online.jobs.push(Job {
            service,
            call,
            news,
            wanted: Arc::default(),
            items: Arc::default(),
            done: 0,
            sent: 0,
        });
    }

    /// Takes over what the threads have found out.
    fn hear_online_logs(&mut self) {
        let today = date().replace('-', "");
        let mut changed: HashMap<String, Entry> = HashMap::new();
        let mut said = Vec::new();
        let mut fetched = Vec::new();
        for mut job in std::mem::take(&mut self.online.jobs) {
            let (service, call) = (job.service, job.call.clone());
            let end = loop {
                match job.news.try_recv() {
                    Ok(News::Told(id, answer)) => {
                        job.done += 1;
                        job.sent += usize::from(answer != Answer::Known);
                        let item = job.items.iter().find(|i| i.id == id);
                        let Some(sent) = item.map(|i| &i.contact) else {
                            continue;
                        };
                        let Some(access) = self.online.get_mut(service, &call) else {
                            continue;
                        };
                        access.asked.remove(&id);
                        access.refused.remove(&id);
                        self.online.unsaved = true;
                        let number = match answer {
                            Answer::Sent(number) => number,
                            Answer::Known => String::new(),
                            Answer::Refused(why) => {
                                job.sent -= 1;
                                let reason = (upload::sum(sent), why);
                                if let Some(access) = self.online.get_mut(service, &call) {
                                    access.refused.insert(id, reason);
                                }
                                continue;
                            }
                        };
                        // It can have been changed or deleted meanwhile.
                        let entry = changed.remove(&id).or_else(|| self.entry(&id));
                        if let Some(mut entry) = entry {
                            upload::note_sent(service, &mut entry, sent, &number, &today);
                            changed.insert(id, entry);
                        }
                    }
                    Ok(News::Sent(end)) => break Some(end),
                    Ok(News::Fetched(Ok(found))) => {
                        fetched.push((service, call.clone(), found));
                        break Some(Ok(()));
                    }
                    Ok(News::Fetched(Err(halt))) => break Some(Err(halt)),
                    Err(TryRecvError::Empty) => break None,
                    Err(TryRecvError::Disconnected) => {
                        let why = format!("{} broke off", service.label());
                        break Some(Err(Halt::Later(why, None)));
                    }
                }
            };
            match end {
                None => self.online.jobs.push(job),
                Some(end) => {
                    if job.sent > 0 {
                        let sent = count(job.sent, "contact");
                        said.push(format!("{sent} sent to {}", service.label()));
                    }
                    let fetching = job.items.is_empty();
                    said.extend(self.end_online_job(service, &call, fetching, end));
                }
            }
        }
        for (service, call, found) in fetched {
            said.push(self.note_confirmed(service, &call, found, &mut changed, &today));
        }
        // One that came damaged from elsewhere must not keep the others from being saved.
        changed.retain(|_, entry| entry.check().is_ok());
        if !changed.is_empty()
            && let Err(e) = self.save_entries(changed.into_iter().collect())
        {
            // Otherwise the same contacts would go out again at once.
            for access in &mut self.online.all {
                access.sending = Pause::after(Halt::Later(e.clone(), None), &access.sending);
                access.fetched_at = None;
                access.fetched_to.clear();
            }
            said.push(e);
        }
        if let Some(last) = said.last() {
            self.say(last.clone());
        }
    }

    /// Notes how a thread has ended, and gives back what is new to the person.
    fn end_online_job(
        &mut self,
        service: Service,
        call: &str,
        fetching: bool,
        end: Result<(), Halt>,
    ) -> Option<String> {
        let access = self.online.get_mut(service, call)?;
        let before = match fetching {
            true => &access.fetching,
            false => &access.sending,
        };
        let known = before.why.clone();
        let pause = match end {
            Ok(()) => Pause::default(),
            Err(halt) => Pause::after(halt, before),
        };
        if fetching {
            access.wants = None;
        }
        // With one key for both, a refusal counts for both. LoTW sends through another program.
        let one_key = service != Service::Lotw && (pause.is_stop() || pause.ordered);
        let too_old = service == Service::Wavelog && fetching;
        if fetching || one_key {
            access.fetching = pause.clone();
        }
        if !fetching || one_key && !too_old {
            access.sending = pause.clone();
        }
        self.online.unsaved = true;
        let why = pause.why;
        (!why.is_empty() && why != known).then(|| {
            log::warn!(target: "online", "{why}");
            why
        })
    }

    /// Notes in the contacts what was confirmed.
    fn note_confirmed(
        &mut self,
        service: Service,
        call: &str,
        found: Confirmed,
        changed: &mut HashMap<String, Entry>,
        today: &str,
    ) -> String {
        let first = self.first_callsign();
        let own = |e: &(&str, Entry)| made_as(&e.1, &first) == call;
        let entries: Vec<(&str, Entry)> = self.records.entries().filter(own).collect();
        let index = upload::Index::new(entries.iter().map(|(id, e)| (*id, e)));
        let by_id: HashMap<&str, &Entry> = entries.iter().map(|(id, e)| (*id, e)).collect();
        let mut new = BTreeSet::new();
        let mut unknown = 0;
        for report in &found.contacts {
            let Some(id) = index.find(report) else {
                unknown += 1;
                continue;
            };
            let mut entry = match changed.get(id) {
                Some(entry) => entry.clone(),
                None => by_id[id].clone(),
            };
            if upload::confirm(service, &mut entry, report, today) {
                new.insert(id.to_string());
                changed.insert(id.into(), entry);
            }
        }
        if let Some(access) = self.online.get_mut(service, call) {
            access.fetched_to = found.next;
            access.fetched_at = Some(now());
            access.brought = Some((new.len(), unknown));
            self.online.unsaved = true;
        }
        let new = count(new.len(), "new confirmation");
        format!("{new} from {}", service.label())
    }

    // The page of the settings

    /// The service on the page, with its access for the callsign in use.
    fn shown_service(&self) -> (Service, Option<&Access>) {
        let service = named(self.option(WHICH));
        (service, self.online.get(service, &self.call_in_use()))
    }

    fn access_words(&self) -> String {
        match self.call_in_use() {
            call if call.is_empty() => "Enter your callsign in Callsign and place first".into(),
            call => call,
        }
    }

    fn unsent_words(&self) -> String {
        let (service, access) = self.shown_service();
        let Some(access) = access else {
            return "Fill in the fields above first".into();
        };
        if let Err(why) = self.whole_account(access).can_send(service) {
            return why;
        }
        let job = self.online.job(service, &access.account.call);
        if let Some(job) = job.filter(|j| !j.items.is_empty()) {
            return format!("Sending, {} of {}", job.done, job.items.len());
        }
        let open = self.online.open(access).count();
        let waiting = self.online.waiting(access).count();
        let mut words = match (open, waiting) {
            (0, _) => "Everything is there".to_string(),
            (open, 0) => format!("{} not there yet", count(open, "contact")),
            (_, waiting) => format!("{} waiting", count(waiting, "contact")),
        };
        if let Some((_, why)) = access.refused.values().next() {
            words += &format!(", {} refused: {why}", access.refused.len());
        }
        words
    }

    fn unsent_deed(&self) -> Option<crate::dialogs::Deed> {
        let (service, access) = self.shown_service();
        let access = access?;
        let ready = self.whole_account(access).can_send(service).is_ok();
        let open = self.online.open(access).next().is_some();
        let busy = self.online.job(service, &access.account.call).is_some();
        (ready && open && !busy).then_some(("Send all", |s| {
            let (service, call) = (s.shown_service().0, s.call_in_use());
            let result = s.send_online(service, &call, None);
            if let Err(e) = result {
                s.say(e);
            }
        }))
    }

    fn can_fetch(&self) -> bool {
        let (service, access) = self.shown_service();
        access.is_some_and(|a| {
            a.account.can_confirm(service).is_ok()
                && self.online.job(service, &a.account.call).is_none()
        })
    }

    fn confirmed_words(&self) -> String {
        let (service, access) = self.shown_service();
        let Some(access) = access else {
            return "Fill in the fields above first".into();
        };
        if let Err(why) = access.account.can_confirm(service) {
            return why;
        }
        let call = &access.account.call;
        let job = self.online.job(service, call);
        if job.is_some_and(|j| j.items.is_empty()) {
            return "Fetching".into();
        }
        let own = self.online.rows.iter().filter(|r| r.call == *call);
        let confirmed = own.filter(|r| r.confirmed[at(service)]).count();
        let mut words = match access.fetched_at {
            Some(time) => format!("{confirmed} confirmed, fetched {}", ago(now() - time)),
            None => format!("{confirmed} confirmed, not fetched yet"),
        };
        if let Some((_, unknown @ 1..)) = access.brought {
            words += &format!(", {unknown} not in your logbook");
        }
        words
    }

    fn press_fetch(&mut self, all: bool) {
        let (service, call) = (self.shown_service().0, self.call_in_use());
        if let Err(e) = self.fetch_online(service, &call, all) {
            self.say(e);
        }
    }

    fn online_words(&self) -> String {
        let Some(access) = self.shown_service().1 else {
            return "Not set up".into();
        };
        let mut pauses = [&access.sending, &access.fetching].into_iter();
        let Some(pause) = pauses.find(|p| !p.why.is_empty()) else {
            return "No problem".into();
        };
        match pause.until {
            Some(until) if until > now() => {
                let minutes = ((until - now()) / 60.0).ceil();
                format!("{}. Tries again in {minutes} min", pause.why)
            }
            Some(_) => pause.why.clone(),
            None => format!("{}. Nothing is sent until you try again", pause.why),
        }
    }

    fn online_deed(&self) -> Option<crate::dialogs::Deed> {
        let access = self.shown_service().1?;
        let is_open = |p: &Pause| !p.why.is_empty() && !p.ordered;
        (is_open(&access.sending) || is_open(&access.fetching)).then_some(("Try again", |s| {
            let (service, call) = (s.shown_service().0, s.call_in_use());
            if let Err(e) = s.retry_online(service, &call) {
                s.say(e);
            }
        }))
    }

    /// In two words for the list of settings.
    pub fn online_short(&self) -> String {
        let call = self.call_in_use();
        let own: Vec<&Access> = self
            .online
            .all
            .iter()
            .filter(|a| a.account.call == call)
            .collect();
        let stopped = own
            .iter()
            .any(|a| a.sending.is_stop() || a.fetching.is_stop());
        match own.len() {
            0 => "Off".into(),
            _ if stopped => "Problem".into(),
            n => format!("{n} set up"),
        }
    }

    // What the buttons, the search and other programs do

    fn online_access(&mut self, service: Service, call: &str) -> Result<&mut Access, String> {
        // Something may have been typed a moment ago.
        self.note_access();
        self.count_contacts();
        let access = self.online.get_mut(service, call);
        access.ok_or_else(|| match call {
            "" => "Enter your callsign in Callsign and place first".into(),
            call => format!("{} is not set up for {call}", service.label()),
        })
    }

    /// Sends all contacts that the service does not have, or only one.
    pub fn send_online(
        &mut self,
        service: Service,
        call: &str,
        only: Option<&str>,
    ) -> Result<usize, String> {
        self.online_access(service, call)?;
        let online = &self.online;
        let access = online.get(service, call).ok_or("It is gone")?;
        self.whole_account(access).can_send(service)?;
        if access.sending.ordered && !access.sending.is_over() {
            return Err(access.sending.why.clone());
        }
        let open = online.open(access).map(|r| r.id.clone());
        let ids: BTreeSet<String> = match only {
            None => open.collect(),
            Some(id) => {
                let row = online.rows.iter().find(|r| r.id == id);
                let row = row.ok_or(format!("There is no contact with the id \"{id}\""))?;
                if row.call != call {
                    return Err(format!(
                        "This contact was made as {}, not as {call}",
                        row.call
                    ));
                }
                open.filter(|o| o == id).collect()
            }
        };
        let access = self.online_access(service, call)?;
        access.sending.end();
        access.refused.retain(|id, _| !ids.contains(id));
        let count = ids.len();
        access.asked.extend(ids);
        self.online.unsaved = true;
        self.follow_online_logs();
        Ok(count)
    }

    pub fn fetch_online(&mut self, service: Service, call: &str, all: bool) -> Result<(), String> {
        let access = self.online_access(service, call)?;
        access.account.can_confirm(service)?;
        if access.fetching.ordered && !access.fetching.is_over() {
            return Err(access.fetching.why.clone());
        }
        access.fetching.end();
        access.wants = Some(all);
        self.follow_online_logs();
        Ok(())
    }

    /// Goes on after an error.
    pub fn retry_online(&mut self, service: Service, call: &str) -> Result<(), String> {
        let access = self.online_access(service, call)?;
        access.sending.end();
        access.fetching.end();
        self.online.unsaved = true;
        self.follow_online_logs();
        Ok(())
    }

    /// Changes the access from elsewhere than the fields.
    pub fn set_up_online(
        &mut self,
        service: Service,
        call: &str,
        change: impl FnOnce(&mut Account),
    ) -> Result<(), String> {
        if !perfect_sdr_logbook::is_call(call) {
            return Err(format!("\"{call}\" is no callsign"));
        }
        self.note_access();
        let old = self.online.get(service, call).map(|a| a.account.clone());
        let mut account = old.unwrap_or(Account {
            call: call.into(),
            ..Account::default()
        });
        change(&mut account);
        self.set_access(service, account);
        self.show_access();
        self.follow_online_logs();
        Ok(())
    }

    pub fn forget_online(&mut self, service: Service, call: &str) -> Result<(), String> {
        self.online_access(service, call)?;
        let empty = self.typed_access_of_nobody(call);
        self.set_access(service, empty);
        self.show_access();
        self.follow_online_logs();
        Ok(())
    }

    pub fn switch_online(&mut self, service: Service, send: Option<bool>, fetch: Option<bool>) {
        for (name, wanted) in [(SEND[at(service)], send), (FETCH[at(service)], fetch)] {
            if let Some(wanted) = wanted.filter(|w| !name.is_empty() && *w != self.is_on(name)) {
                match wanted {
                    true => self.on.insert(name),
                    false => self.on.remove(name),
                };
                self.unsaved = true;
            }
        }
    }

    /// Everything that is set up, for the callsign in use.
    fn everywhere(&mut self, run: impl Fn(&mut Self, Service, &str) -> Result<(), String>) {
        let call = self.call_in_use();
        self.note_access();
        let own = self.online.all.iter().filter(|a| a.account.call == call);
        let services: Vec<Service> = own.map(|a| a.service).collect();
        if services.is_empty() {
            self.say("Set up an online log first");
            return self.open_settings(PAGE);
        }
        let errors = services
            .into_iter()
            .filter_map(|s| run(self, s, &call).err());
        let errors: Vec<String> = errors.collect();
        self.say(match errors.first() {
            Some(e) => e.clone(),
            None => "The online logs are asked".into(),
        });
    }

    pub fn send_everywhere(&mut self) {
        self.everywhere(|s, service, call| match service.can_send() {
            true => s.send_online(service, call, None).map(|_| ()),
            false => Ok(()),
        });
    }

    pub fn fetch_everywhere(&mut self) {
        self.everywhere(|s, service, call| match service.can_confirm() {
            true => s.fetch_online(service, call, false),
            false => Ok(()),
        });
    }

    /// For other programs. It never contains a password or a key.
    pub fn online_state(&self) -> Value {
        let one = |a: &Access| {
            let service = a.service;
            let account = self.whole_account(a);
            let job = self.online.job(service, &account.call);
            let pause = |p: &Pause| {
                (!p.why.is_empty()).then(|| {
                    let wait = p.until.map(|u| (u - now()).max(0.0).round());
                    json!({"problem": p.why, "tries_again_in_s": wait})
                })
            };
            let own = self.online.rows.iter();
            let own = own.filter(|r| r.call == account.call && r.confirmed[at(service)]);
            let refused: Vec<Value> = a
                .refused
                .iter()
                .map(|(id, (_, why))| json!({"id": id, "why": why}))
                .collect();
            json!({
                "service": service.label(),
                "own_callsign": account.call,
                "user": account.user, "place": account.place, "station": account.station,
                "secret_set": !account.secret.is_empty(),
                "can_send": account.can_send(service).err().map_or(json!(true), Value::from),
                "can_fetch": account.can_confirm(service).err().map_or(json!(true), Value::from),
                "contacts": {
                    "not_there": self.online.open(a).count(),
                    "waiting": self.online.waiting(a).count(),
                    "refused": refused,
                    "confirmed": own.count(),
                },
                "working": job.map(|j| match j.items.is_empty() {
                    true => json!("fetching"),
                    false => json!({"sent": j.done, "of": j.items.len()}),
                }),
                "sending": pause(&a.sending),
                "fetching": pause(&a.fetching),
                "fetched_s_ago": a.fetched_at.map(|t| (now() - t).round()),
                "fetched_new": a.brought.map(|b| b.0),
                "fetched_not_in_logbook": a.brought.map(|b| b.1),
            })
        };
        let services: Vec<Value> = Service::ALL
            .into_iter()
            .map(|s| {
                json!({
                    "service": s.label(),
                    "send_new": self.is_on(SEND[at(s)]),
                    "fetch_daily": s.can_confirm().then(|| self.is_on(FETCH[at(s)])),
                })
            })
            .collect();
        let all: Vec<Value> = self.online.all.iter().map(one).collect();
        json!({"services": services, "set_up": all})
    }
}

/// The own callsign of a contact.
fn made_as(entry: &Entry, first: &str) -> String {
    match entry.get("STATION_CALLSIGN").trim() {
        "" => first.into(),
        own => own.to_uppercase(),
    }
}

/// Finds the service that is meant by a name in small or capital letters.
pub fn service(name: &str) -> Option<Service> {
    let clean = |text: &str| -> String {
        let text = text.chars().filter(|c| c.is_ascii_alphanumeric());
        text.collect::<String>().to_lowercase()
    };
    let name = match clean(name).as_str() {
        "cloudlog" => "wavelog".into(),
        "qrzcom" => "qrz".into(),
        "eqslcc" => "eqsl".into(),
        name => name.to_string(),
    };
    Service::ALL.into_iter().find(|s| clean(s.label()) == name)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn every_setting_is_explained() {
        for way in labels() {
            for (name, item) in items(way) {
                let help = HELP.iter().find(|h| h.0 == name);
                assert!(help.is_some() || name == "Access for", "{name}");
                if let Item::Text(_) = item {
                    assert!(texts().any(|t| t == name), "{name}");
                }
            }
        }
        for (name, words) in ABOUT {
            let there = labels()
                .into_iter()
                .any(|w| items(w).iter().any(|i| i.0 == *name));
            assert!(there, "{name}");
            assert!(words.ends_with('.') && words.len() < 80, "{words}");
        }
        for (name, service) in SEND
            .into_iter()
            .chain(FETCH)
            .zip(Service::ALL.into_iter().cycle())
        {
            assert!(name.is_empty() || name.ends_with(service.label()), "{name}");
        }
    }

    #[test]
    fn an_access_is_read_as_it_was_written() {
        let account = Account {
            call: "Q1ABC".into(),
            secret: "key \"1\"".into(),
            ..Account::default()
        };
        let mut access = Access::new(Service::ClubLog, account);
        access.asked.insert("a".into());
        access.refused.insert("b".into(), ("1".into(), "no".into()));
        access.since = Some(5.0);
        access.fetching = Pause::after(Halt::Stop("Wrong key".into()), &Pause::default());
        let read = Access::read(&access.write()).unwrap();
        assert_eq!(read.write(), access.write());
        assert!(read.fetching.is_stop() && read.sending.is_over());
        assert!(Access::read(&json!({"service": "Nobody"})).is_none());
    }

    #[test]
    fn waits_longer_after_each_error() {
        let mut pause = Pause::default();
        let mut waits = Vec::new();
        for _ in 0..7 {
            pause = Pause::after(Halt::Later("x".into(), None), &pause);
            waits.push(((pause.until.unwrap() - now()) / 60.0).round());
        }
        assert_eq!(waits, [1.0, 2.0, 5.0, 15.0, 60.0, 60.0, 60.0]);
        pause.end();
        assert!(pause.is_over());
        // What a service has ordered counts.
        let wait = Some(Duration::from_secs(300));
        let mut pause = Pause::after(Halt::Later("x".into(), wait), &pause);
        pause.end();
        assert!(!pause.is_over());
    }

    #[test]
    fn knows_the_services_by_name() {
        assert_eq!(service("club log"), Some(Service::ClubLog));
        assert_eq!(service("Cloudlog"), Some(Service::Wavelog));
        assert_eq!(service("eQSL.cc"), Some(Service::Eqsl));
        assert_eq!(service("x"), None);
    }
}
