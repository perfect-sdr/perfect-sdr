// SPDX-License-Identifier: MPL-2.0

//! Online logbooks: which contacts go where, when, and what was confirmed there.
//!
//! Talking to the services is the work of `perfect-sdr-upload`, in a thread for each of them. Which contacts still wait
//! is seen from the logbook itself, so nothing is lost without a connection. How to get into the services is in a file
//! of its own on this device, see `docs/online-logs.md`. What the screen with the lists needs is in `lists.rs`, and
//! what only some services can do in `extras.rs`.

pub mod extras;
pub mod lists;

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
use crate::records::FileWish;
use crate::station::*;
use crate::sync::ago;

/// The page of the settings.
pub const PAGE: &str = "Online logs";
/// The service that the page shows.
pub const WHICH: &str = "Online log";

const COUNT: usize = Service::ALL.len();

/// The switches that send new contacts, in the order of [`Service::ALL`].
const SEND: [&str; COUNT] = [
    "Send new contacts to LoTW",
    "Send new contacts to eQSL",
    "Send new contacts to QRZ",
    "Send new contacts to Club Log",
    "Send new contacts to HRDLog",
    "Send new contacts to Wavelog",
    "Send new contacts to HamQTH",
    "Send new contacts to QRZCQ",
];
/// The switches that fetch confirmations. An empty one does not exist.
const FETCH: [&str; COUNT] = [
    "Fetch confirmations from LoTW",
    "Fetch confirmations from eQSL",
    "Fetch confirmations from QRZ",
    "Fetch matches from Club Log",
    "",
    "Fetch confirmations from Wavelog",
    "",
    "",
];
/// The switches that show others on which frequency one is.
const AIR: [&str; COUNT] = [
    "",
    "",
    "",
    "",
    "Show where I am on HRDLog",
    "Show where I am on Wavelog",
    "Show where I am on HamQTH",
    "",
];
/// The switches for trying things out.
const TEST: [&str; COUNT] = [
    "",
    "Use the test account of eQSL",
    "",
    "",
    "Use the test account of HRDLog",
    "",
    "",
    "",
];

/// All switches. They are off at the start.
pub fn switches() -> impl Iterator<Item = &'static str> {
    SEND.into_iter()
        .chain(FETCH)
        .chain(AIR)
        .chain(TEST)
        .filter(|name| !name.is_empty())
}

const SECRETS: [&str; COUNT] = [
    "LoTW password",
    "eQSL password",
    "QRZ API key",
    "Club Log API key",
    "HRDLog upload code",
    "Wavelog API key",
    "HamQTH API key",
    "QRZCQ API key",
];
const CERTIFICATE: &str = "TQSL certificate password";

/// The fields whose text is never shown.
pub fn secrets() -> impl Iterator<Item = &'static str> {
    SECRETS.into_iter().chain([CERTIFICATE])
}

/// The other fields: user, place, station, certificate and message of [`Account`], and what stands in them as long as
/// they are empty.
type Field = Option<(&'static str, &'static str)>;
const FIELDS: [[Field; 5]; COUNT] = [
    [
        Some(("LoTW user name", "")),
        Some((TQSL, "")),
        Some(("TQSL station location", "")),
        Some((CERTIFICATE, "")),
        None,
    ],
    [
        Some(("eQSL user name", "")),
        None,
        Some(("eQSL QTH nickname", "")),
        None,
        Some(("eQSL message", "TNX QSO 73")),
    ],
    [None; 5],
    [Some(("Club Log account", "")), None, None, None, None],
    [Some(("HRDLog user name", "")), None, None, None, None],
    [
        None,
        Some(("Wavelog address", "https://log.example.org")),
        Some(("Wavelog station ID", "1")),
        None,
        None,
    ],
    [None; 5],
    [Some(("QRZCQ user name", "")), None, None, None, None],
];
const TQSL: &str = "TQSL program";
/// From which day on confirmations are fetched once more.
pub const SINCE: &str = "Fetch since";

/// The parts of an account in the order of [`FIELDS`].
fn parts(a: &mut Account) -> [&mut String; 5] {
    [
        &mut a.user,
        &mut a.place,
        &mut a.station,
        &mut a.certificate,
        &mut a.message,
    ]
}

/// Those of all services. They belong to one own callsign, so they are not among the usual settings.
pub fn texts() -> impl Iterator<Item = &'static str> {
    let others = FIELDS.into_iter().flatten().flatten().map(|f| f.0);
    SECRETS.into_iter().chain(others).chain([SINCE])
}

/// The rows of the page that say how it goes.
const CONTACTS: &str = "Contacts to send";
const CONFIRMATIONS: &str = "Confirmations";
const EVERYTHING: &str = "From the beginning";
const PROBLEM: &str = "How it goes";
const FIND: &str = "Find TQSL";
const LOCATIONS: &str = "Locations in TQSL";
const FROM_DAY: &str = "From that day";
const ON_AIR: &str = "On the air";
const LISTS: &str = "Lists and history";
const WEBSITE: &str = "Website";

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
    (CERTIFICATE, "Only if your certificate has one."),
    (
        LOCATIONS,
        "Without a choice the locator of the contact decides.",
    ),
    (FIND, "Shows a window to choose the program."),
    (
        "eQSL message",
        "For contacts without a message of their own.",
    ),
    ("Club Log account", "Only if it is of another callsign."),
    ("HRDLog user name", "Empty means your callsign."),
    (
        "QRZCQ API key",
        "On QRZCQ.com in the settings of your account.",
    ),
    ("QRZCQ user name", "Empty means your callsign."),
    (
        "Use the test account of eQSL",
        "Nothing goes into your own account.",
    ),
    (
        "Use the test account of HRDLog",
        "Nothing goes into your own account.",
    ),
    (SINCE, "A day, such as 2026-01-31."),
    (
        LISTS,
        "What waits, was refused, is missing here or was deleted.",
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
        "The name of a station location in TQSL. Leave it empty and the app takes the one that fits the callsign and the locator of each contact.",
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
        "Sign in to Club Log, open Settings and then API, and make a token without test mode. It is shown only once. Your password is not needed.",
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
        CERTIFICATE,
        "If your certificate in TQSL has a password, TQSL would ask for it each time. TQSL takes it only in a way that other users of this computer can see while it runs.",
    ),
    (
        LOCATIONS,
        "The station locations that TQSL has. Next chooses one for all contacts of this callsign, or none, so that each contact finds the one with its own locator.",
    ),
    (
        FIND,
        "Where the program TQSL is on this computer. The app looks at the usual places by itself.",
    ),
    (
        "eQSL message",
        "Stands on your eQSL cards if the contact has no message of its own. Up to 240 letters.",
    ),
    (
        "Club Log account",
        "The callsign that your Club Log account belongs to, if it is not the one these contacts were made with.",
    ),
    (
        "HRDLog user name",
        "The callsign of your account at HRDLog, if it is another one.",
    ),
    (
        "QRZCQ API key",
        "The key of your QRZCQ account. Sign in at QRZCQ.com and look for it in the settings of your account.",
    ),
    (
        "QRZCQ user name",
        "Your main callsign at QRZCQ, if you sign in there with another one.",
    ),
    (
        "Send new contacts to QRZCQ",
        "Sends new contacts, at most once a minute as QRZCQ wants it, without the name, the place and your notes.",
    ),
    (
        "Use the test account of eQSL",
        "Sends to an account that is open to everybody, to see whether it works. Your contacts do not count as sent. Only what you send by hand goes there.",
    ),
    (
        "Use the test account of HRDLog",
        "Sends to an account that is open to everybody, to see whether it works. Your contacts do not count as sent. Only what you send by hand goes there.",
    ),
    (
        "Show where I am on HRDLog",
        "While a transceiver is connected, HRDLog shows everybody its frequency and mode.",
    ),
    (
        "Show where I am on Wavelog",
        "While a transceiver is connected, your Wavelog or Cloudlog shows its frequency and mode.",
    ),
    (
        "Show where I am on HamQTH",
        "While a transceiver is connected, HamQTH shows everybody its frequency and mode. Turn on the rig status in your settings there first.",
    ),
    (
        ON_AIR,
        "What the others see at the moment. It comes from the transceiver in Settings, Transceiver.",
    ),
    (
        SINCE,
        "Fetches all confirmations from this day on once more. Write it as 2026-01-31.",
    ),
    (
        FROM_DAY,
        "Asks for the confirmations from the day above on, also for those that were fetched before.",
    ),
    (
        LISTS,
        "Which contacts are not there yet, which were refused and why, which are only there and not in your logbook, and what was done when.",
    ),
    (WEBSITE, "Opens the page of the service in your browser."),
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
/// They ask for no more than one request in a minute.
const QRZCQ_EVERY: f64 = 60.0;
/// Before more than so many contacts go out with one press, the person is asked.
const MANY: usize = 1000;
/// Contacts that are given to a thread at once. What became of them is saved about every two seconds.
const LOAD: usize = 1000;
/// How much of the history is kept.
const KEPT: usize = 200;
/// How many contacts that are only at the service are kept.
const MOST_LOOSE: usize = 5000;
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
    let fields = FIELDS[at(service)].map(|f| f.map(|(n, e)| (n, Item::Text(e))));
    let [user, place, station, certificate, message] = fields;
    let is_lotw = service == Service::Lotw;
    items.extend(place.filter(|_| !is_lotw));
    items.extend(user);
    items.push((SECRETS[at(service)], Item::Text("")));
    if service.can_send() {
        items.extend([station, certificate, message].into_iter().flatten());
    }
    if is_lotw && service.can_send() {
        items.extend([
            (
                LOCATIONS,
                Item::State(Station::location_words, |s| {
                    (!s.tqsl_locations().is_empty()).then_some(("Next", Station::next_location))
                }),
            ),
            (TQSL, Item::Text("")),
            (
                FIND,
                Item::State(Station::tqsl_words, |_| {
                    Some(("Choose", |s| s.file_wish = Some(FileWish::Tqsl)))
                }),
            ),
        ]);
    }
    if service.has_test_account() {
        items.push((TEST[at(service)], Item::Check));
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
                    .then_some(("Fetch now", |s| s.press_fetch(Want::New)))
            }),
        ));
        items.push((
            EVERYTHING,
            Item::State(
                |_| String::new(),
                |s| {
                    s.can_fetch()
                        .then_some(("Fetch all again", |s| s.press_fetch(Want::All)))
                },
            ),
        ));
        // Wavelog always tells all.
        if service != Service::Wavelog {
            items.extend([
                (SINCE, Item::Text("2026-01-31")),
                (
                    FROM_DAY,
                    Item::State(
                        |_| String::new(),
                        |s| {
                            s.can_fetch()
                                .then_some(("Fetch", Station::press_fetch_since))
                        },
                    ),
                ),
            ]);
        }
    }
    if service.shows_on_air() {
        items.push((AIR[at(service)], Item::Check));
        items.push((ON_AIR, Item::State(Station::on_air_words, |_| None)));
    }
    items.push((
        LISTS,
        Item::State(
            |_| String::new(),
            |_| Some(("Open", |s| s.show(Screen::Online))),
        ),
    ));
    if !service.website().is_empty() {
        items.push((
            WEBSITE,
            Item::State(
                |_| String::new(),
                |_| Some(("Open", Station::open_online_website)),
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

/// What the person waits for.
#[derive(Clone, PartialEq, Debug)]
pub enum Want {
    /// Confirmations since the last time.
    New,
    All,
    /// From a day such as `2026-01-31` on.
    Since(String),
    /// Everything that the service has, to compare it with the logbook.
    Log,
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
    wants: Option<Want>,
    sent_at: f64,
    /// What the last fetching has brought: new ones, and those that are not in the logbook.
    brought: Option<(usize, usize)>,
    /// What was done when, the newest first.
    history: Vec<(f64, String)>,
    /// Contacts that were sent and deleted here afterwards.
    gone: BTreeMap<String, Entry>,
    /// Those of them that are to be deleted there too.
    removing: BTreeSet<String>,
    /// What the service has and the logbook has not.
    loose: Vec<Loose>,
    /// All that TQSL has said the last time.
    words: String,
}

/// A contact that is only at the service, and why it fits none here.
#[derive(Clone, PartialEq, Debug)]
struct Loose {
    contact: Entry,
    why: String,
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
            history: Vec::new(),
            gone: BTreeMap::new(),
            removing: BTreeSet::new(),
            loose: Vec::new(),
            words: String::new(),
        }
    }

    fn note(&mut self, words: String) {
        self.history.insert(0, (now(), words));
        self.history.truncate(KEPT);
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
            certificate: text("certificate"),
            message: text("message"),
            test: false,
        };
        let entry = |fields: &Value| {
            let fields = serde_json::from_value(fields.clone()).ok()?;
            Some(Entry { fields })
        };
        let history = all["history"].as_array().into_iter().flatten();
        let history = history.filter_map(|h| Some((h[0].as_f64()?, h[1].as_str()?.into())));
        let gone = all["gone"].as_object().into_iter().flatten();
        let gone = gone.filter_map(|(id, f)| Some((id.clone(), entry(f)?)));
        let loose = all["loose"].as_array().into_iter().flatten();
        let loose = loose.filter_map(|l| {
            Some(Loose {
                contact: entry(&l[0])?,
                why: l[1].as_str()?.into(),
            })
        });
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
            history: history.collect(),
            gone: gone.collect(),
            loose: loose.collect(),
            words: text("words"),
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
        let gone = self
            .gone
            .iter()
            .map(|(id, c)| (id.clone(), json!(c.fields)));
        let gone: serde_json::Map<_, _> = gone.collect();
        let loose = self.loose.iter().map(|l| json!([l.contact.fields, l.why]));
        let loose: Vec<Value> = loose.collect();
        json!({
            "service": self.service.label(), "callsign": a.call, "user": a.user, "secret": a.secret, "place": a.place,
            "station": a.station, "since": self.since, "asked": self.asked, "refused": refused,
            "certificate": a.certificate, "message": a.message, "history": self.history,
            "gone": gone, "loose": loose, "words": self.words, "fetched_to": self.fetched_to, "fetched_at": self.fetched_at,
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
    /// In the logbook that is open, and no report of a listener. The others are not sent.
    here: bool,
    call: String,
    /// When it began, in seconds since 1970.
    at: f64,
    states: [State; COUNT],
    confirmed: [bool; COUNT],
    sum: String,
    /// What is needed to delete it at the services after it is gone here. Only if it was sent.
    brief: Option<Box<Entry>>,
}

/// What a thread tells.
enum News {
    Told(String, Answer),
    /// With what TQSL has said.
    Sent(Result<(), Halt>, String),
    Fetched(Result<Confirmed, Halt>),
    /// All contacts of the service.
    Compared(Result<Vec<Entry>, Halt>),
    /// They are signed and in this file.
    Signed(Result<String, Halt>, PathBuf),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Send,
    Fetch,
    Compare,
    Remove,
    Sign,
}

impl Kind {
    fn is_fetching(self) -> bool {
        matches!(self, Self::Fetch | Self::Compare)
    }
}

struct Job {
    kind: Kind,
    /// With the account for trying things out, so nothing counts as sent.
    test: bool,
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
    seen: Option<(u64, String)>,
    unsaved: bool,
    /// What was fetched last, to save it as a file.
    fetched: Option<(Service, Vec<Entry>)>,
    air: extras::Air,
    pub card: extras::Card,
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
        let own = self
            .rows
            .iter()
            .filter(|r| r.here && r.call == access.account.call);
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
                    (&a.certificate, "(secret)"),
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
    let _ = tell.send(News::Sent(end, web.words()));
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
        let mut account = Account {
            call: call.into(),
            secret: self.text(SECRETS[at(service)]).trim().into(),
            ..Account::default()
        };
        for (part, field) in parts(&mut account).into_iter().zip(FIELDS[at(service)]) {
            if let Some((name, _)) = field {
                *part = self.text(name).trim().into();
            }
        }
        account
    }

    /// Puts the access for the callsign in use into the fields.
    fn show_access(&mut self) {
        let call = self.call_in_use();
        for service in Service::ALL {
            let account = self.online.get(service, &call).map(|a| a.account.clone());
            let mut account = account.unwrap_or_default();
            let secret = std::mem::take(&mut account.secret);
            self.texts.insert(SECRETS[at(service)], secret);
            for (field, text) in FIELDS[at(service)].into_iter().zip(parts(&mut account)) {
                if let Some((name, _)) = field {
                    self.texts.insert(name, std::mem::take(text));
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
            online.air.forget(service);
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

    fn is_test(&self, service: Service) -> bool {
        service.has_test_account() && self.is_on(TEST[at(service)])
    }

    /// The access as it is used.
    fn whole_account(&self, access: &Access) -> Account {
        Account {
            test: self.is_test(access.service),
            ..access.account.clone()
        }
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
        self.follow_on_air();
        self.follow_card();
        if let Err(e) = self.online.save() {
            self.complain("online", format!("The online logs could not be saved: {e}"));
        }
    }

    /// Looks through the logbook after something in it has changed.
    pub fn count_contacts(&mut self) {
        // Contacts without a callsign of their own were made with the first one, which may come or change later.
        let first = self.first_callsign();
        let state = Some((self.records.changes, first.clone()));
        if self.online.seen == state {
            return;
        }
        self.online.seen = state;
        let before = std::mem::take(&mut self.online.rows);
        // Most people do not use this.
        if self.online.all.is_empty() {
            self.online.seen = None;
            return;
        }
        let row = |(id, entry): (&str, Entry)| Row {
            id: id.into(),
            here: self.is_here(&entry.fields) && !entry.is_listened(),
            call: made_as(&entry, &first),
            at: upload::minutes(&entry).map_or(0.0, |m| m as f64 * 60.0),
            states: Service::ALL.map(|s| upload::state(s, &entry)),
            confirmed: Service::ALL.map(|s| upload::is_confirmed(s, &entry)),
            sum: upload::sum(&entry),
            brief: lists::brief(&entry),
        };
        self.online.rows = self.records.entries().map(row).collect();
        let online = &mut self.online;
        let there: BTreeSet<&str> = online.rows.iter().map(|r| r.id.as_str()).collect();
        for access in &mut online.all {
            let before = access.asked.len() + access.refused.len();
            access.asked.retain(|id| there.contains(id.as_str()));
            access.refused.retain(|id, _| there.contains(id.as_str()));
            online.unsaved |= before != access.asked.len() + access.refused.len();
        }
        self.online.note_gone(&before);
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
                // The account for trying things out gets only what was sent by hand.
                let ids = ids.filter(|r| !account.test || access.asked.contains(&r.id));
                let ids: Vec<String> = ids.map(|r| r.id.clone()).take(LOAD).collect();
                let asked = ids.iter().any(|id| access.asked.contains(id));
                let passed = now() - access.sent_at;
                let soon = match service {
                    Service::Lotw => !asked && passed < LOTW_EVERY,
                    Service::Qrzcq => passed < QRZCQ_EVERY,
                    _ => false,
                };
                if !ids.is_empty() && !soon {
                    self.online.all[i].sent_at = now();
                    return self.start_sending(service, account, &ids);
                }
                if !access.removing.is_empty() && !account.test {
                    return self.start_removing(i, account);
                }
            }
            let old = access.fetched_at.is_none_or(|t| now() - t >= DAY);
            let daily = old && self.is_on(FETCH[at(service)]);
            let wanted = access.wants.is_some() || daily;
            if wanted
                && !account.test
                && access.fetching.is_over()
                && account.can_confirm(service).is_ok()
            {
                let since = match &access.wants {
                    Some(Want::Log) => return self.start_comparing(service, account),
                    Some(Want::All) => String::new(),
                    // eQSL writes it with hours and minutes.
                    Some(Want::Since(day)) if service == Service::Eqsl => {
                        day.replace('-', "") + "0000"
                    }
                    Some(Want::Since(day)) => day.clone(),
                    _ => access.fetched_to.clone(),
                };
                return self.start_fetching(service, account, since);
            }
        }
    }

    fn web(&self) -> Web {
        let name = concat!("perfect-sdr/", env!("CARGO_PKG_VERSION"));
        let mut web = match &self.online.places {
            Some(places) => Web::new(&agent(), name, places.clone()).in_a_hurry(),
            None => Web::new(&agent(), name, Places::default()),
        };
        web.home = config::home();
        web
    }

    fn uploads(&self, ids: impl IntoIterator<Item = String>) -> Vec<Upload> {
        let one = |id: String| {
            let contact = self.entry(&id)?;
            Some(Upload { id, contact })
        };
        ids.into_iter().filter_map(one).collect()
    }

    /// Starts a thread for one service. `run` gets the contacts and may go on while the flag is up.
    fn start_job(
        &mut self,
        kind: Kind,
        service: Service,
        account: Account,
        items: Vec<Upload>,
        run: impl FnOnce(Web, Account, Arc<Vec<Upload>>, Sender<News>, Arc<AtomicBool>) + Send + 'static,
    ) {
        let items = Arc::new(items);
        let (tell, news) = channel();
        let wanted = Arc::new(AtomicBool::new(true));
        let (call, test) = (account.call.clone(), account.test);
        let (web, mine, goes_on) = (self.web(), items.clone(), wanted.clone());
        std::thread::spawn(move || run(web, account, mine, tell, goes_on));
        self.online.jobs.push(Job {
            kind,
            test,
            service,
            call,
            news,
            wanted,
            items,
            done: 0,
            sent: 0,
        });
    }

    fn start_sending(&mut self, service: Service, account: Account, ids: &[String]) {
        let items = self.uploads(ids.iter().cloned());
        self.start_job(
            Kind::Send,
            service,
            account,
            items,
            move |web, account, items, tell, wanted| {
                send(web, service, account, items, tell, wanted)
            },
        );
    }

    fn start_fetching(&mut self, service: Service, account: Account, since: String) {
        self.start_job(
            Kind::Fetch,
            service,
            account,
            Vec::new(),
            move |web, account, _, tell, _| {
                let found = upload::confirmations(&web, service, &account, &since, now());
                let _ = tell.send(News::Fetched(found));
            },
        );
    }

    fn start_comparing(&mut self, service: Service, account: Account) {
        self.start_job(
            Kind::Compare,
            service,
            account,
            Vec::new(),
            move |web, account, _, tell, _| {
                let found = upload::whole_log(&web, service, &account, now());
                let _ = tell.send(News::Compared(found));
            },
        );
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
                        if job.kind == Kind::Remove {
                            job.sent += self.note_removed(service, &call, &id, answer);
                            continue;
                        }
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
                        if job.test {
                            continue;
                        }
                        // It can have been changed or deleted meanwhile.
                        let entry = changed.remove(&id).or_else(|| self.entry(&id));
                        if let Some(mut entry) = entry {
                            upload::note_sent(service, &mut entry, sent, &number, &today);
                            changed.insert(id, entry);
                        }
                    }
                    Ok(News::Sent(end, words)) => {
                        if let Some(access) = self.online.get_mut(service, &call)
                            && !words.trim().is_empty()
                        {
                            access.words = words;
                        }
                        break Some(end);
                    }
                    Ok(News::Fetched(Ok(found))) => {
                        fetched.push((service, call.clone(), found, false));
                        break Some(Ok(()));
                    }
                    Ok(News::Compared(Ok(contacts))) => {
                        let next = String::new();
                        fetched.push((service, call.clone(), Confirmed { contacts, next }, true));
                        break Some(Ok(()));
                    }
                    Ok(News::Compared(Err(halt))) => break Some(Err(halt)),
                    Ok(News::Signed(result, file)) => {
                        said.push(self.note_signed(&call, result, &file));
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
                        let what = count(job.sent, "contact");
                        let name = service.label();
                        let words = match (job.kind, job.test) {
                            (Kind::Remove, _) => format!("{what} deleted at {name}"),
                            (_, true) => format!("{what} sent to the test account of {name}"),
                            _ => format!("{what} sent to {name}"),
                        };
                        self.note_online(service, &call, &words);
                        said.push(words);
                    }
                    let refused = job.done - job.sent.min(job.done);
                    if job.kind == Kind::Send && refused > 0 {
                        let words = format!("{} known or refused", count(refused, "contact"));
                        self.note_online(service, &call, &words);
                    }
                    let end = self.end_online_job(service, &call, job.kind.is_fetching(), end);
                    if let Some(why) = &end {
                        self.note_online(service, &call, why);
                    }
                    said.extend(end);
                }
            }
        }
        for (service, call, found, is_all) in fetched {
            let words = self.note_confirmed(service, &call, found, is_all, &mut changed, &today);
            self.note_online(service, &call, &words);
            said.push(words);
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
            let word = match job.kind {
                Kind::Remove => "Deleting",
                _ => "Sending",
            };
            return format!("{word}, {} of {}", job.done, job.items.len());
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
            s.press_send_all();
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
        if job.is_some_and(|j| j.kind.is_fetching()) {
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

    fn press_fetch(&mut self, want: Want) {
        let (service, call) = (self.shown_service().0, self.call_in_use());
        if let Err(e) = self.fetch_online(service, &call, want) {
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

    /// Sends all contacts of an own callsign that the service does not have.
    pub fn send_online(&mut self, service: Service, call: &str) -> Result<usize, String> {
        self.online_access(service, call)?;
        let online = &self.online;
        let access = online.get(service, call).ok_or("It is gone")?;
        let ids = online.open(access).map(|r| r.id.clone()).collect();
        self.queue_online(service, call, ids)
    }

    /// Sends these contacts, each with the access for the own callsign it was made with. Tells how many of them are not
    /// there yet.
    pub fn send_these(&mut self, service: Service, ids: &[String]) -> Result<usize, String> {
        self.note_access();
        self.count_contacts();
        let wanted: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
        let first = self.first_callsign();
        let mut calls: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for id in &wanted {
            let entry = self.entry(id);
            let entry = entry.ok_or(format!("There is no contact with the id \"{id}\""))?;
            let ids = calls.entry(made_as(&entry, &first)).or_default();
            ids.insert(id.to_string());
        }
        // Not one half of them, and then an error.
        for call in calls.keys() {
            self.online_access(service, call)?;
        }
        let (mut sent, mut unwanted) = (0, 0);
        for (call, ids) in calls {
            let online = &self.online;
            let access = online.get(service, &call).ok_or("It is gone")?;
            let mine = online.rows.iter().filter(|r| ids.contains(&r.id));
            let is_unwanted = |r: &&Row| r.states[at(service)] == State::Unwanted;
            unwanted += mine.filter(is_unwanted).count();
            let open = online.open(access).filter(|r| ids.contains(&r.id));
            let open: BTreeSet<String> = open.map(|r| r.id.clone()).collect();
            if !open.is_empty() {
                sent += self.queue_online(service, &call, open)?;
            }
        }
        match (sent, unwanted) {
            (0, 0) => Err(format!("{} has them already", service.label())),
            (0, _) => Err(format!("They are not meant for {}", service.label())),
            _ => Ok(sent),
        }
    }

    fn queue_online(
        &mut self,
        service: Service,
        call: &str,
        ids: BTreeSet<String>,
    ) -> Result<usize, String> {
        let access = self.online.get(service, call).ok_or("It is gone")?;
        self.whole_account(access).can_send(service)?;
        if access.sending.ordered && !access.sending.is_over() {
            return Err(access.sending.why.clone());
        }
        let access = self.online_access(service, call)?;
        access.sending.end();
        access.refused.retain(|id, _| !ids.contains(id));
        let count = ids.len();
        access.asked.extend(ids);
        self.online.unsaved = true;
        self.follow_online_logs();
        Ok(count)
    }

    pub fn fetch_online(&mut self, service: Service, call: &str, want: Want) -> Result<(), String> {
        if self.is_test(service) {
            return Err("The test account knows nothing about your contacts".into());
        }
        let access = self.online_access(service, call)?;
        match want {
            Want::Log if service.can_give() => {}
            Want::Log => {
                return Err(format!(
                    "{} does not give its contacts back",
                    service.label()
                ));
            }
            _ => access.account.can_confirm(service)?,
        }
        if access.fetching.ordered && !access.fetching.is_over() {
            return Err(access.fetching.why.clone());
        }
        access.fetching.end();
        access.wants = Some(want);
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

    /// Sending, fetching, showing where one is on the air, and the account for trying things out.
    pub fn switch_online(&mut self, service: Service, wanted: [Option<bool>; 4]) {
        let names = [SEND, FETCH, AIR, TEST].map(|names| names[at(service)]);
        for (name, wanted) in names.into_iter().zip(wanted) {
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

    /// Whether any online log is set up.
    pub fn has_online_log(&self) -> bool {
        !self.online.all.is_empty()
    }

    /// Sends the contacts that are chosen in the logbook to every service that is set up.
    pub fn send_chosen(&mut self) {
        let ids = self.chosen_contacts();
        if ids.is_empty() {
            return self.say("Choose a contact first");
        }
        self.note_access();
        let is_set_up = |s: &Service| self.online.all.iter().any(|a| a.service == *s);
        let services = Service::ALL.into_iter().filter(|s| s.can_send());
        let services: Vec<Service> = services.filter(is_set_up).collect();
        if services.is_empty() {
            self.say("Set up an online log first");
            return self.open_settings(PAGE);
        }
        let (mut names, mut error) = (Vec::new(), String::new());
        for service in services {
            match self.send_these(service, &ids) {
                Ok(_) => names.push(service.label()),
                Err(e) => error = e,
            }
        }
        self.say(match names.is_empty() {
            true => error,
            false => format!(
                "Sending {} to {}",
                count(ids.len(), "contact"),
                names.join(", ")
            ),
        });
    }

    pub fn send_everywhere(&mut self) {
        self.everywhere(|s, service, call| match service.can_send() {
            true => s.send_online(service, call).map(|_| ()),
            false => Ok(()),
        });
    }

    pub fn fetch_everywhere(&mut self) {
        self.everywhere(|s, service, call| match service.can_confirm() {
            true => s.fetch_online(service, call, Want::New),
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
                "working": job.map(|j| match j.kind {
                    Kind::Fetch | Kind::Compare => json!("fetching"),
                    Kind::Sign => json!("signing"),
                    Kind::Remove => json!({"deleted": j.done, "of": j.items.len()}),
                    Kind::Send => json!({"sent": j.done, "of": j.items.len()}),
                }),
                "deleted_here_but_there": a.gone.len(),
                "only_there": a.loose.len(),
                "test_account": account.test,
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
                    "on_air": s.shows_on_air().then(|| self.is_on(AIR[at(s)])),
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
            .chain(AIR)
            .chain(TEST)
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
