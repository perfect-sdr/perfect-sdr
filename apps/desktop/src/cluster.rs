// SPDX-License-Identifier: MPL-2.0

//! Who is on the air where: collects the spots of a DX cluster, POTA and PSK Reporter, rings for wanted stations and
//! tunes to them. What the services send is read in the crate `perfect_sdr_cluster`.
//!
//! Nothing is asked or connected before somebody turns it on, because a cluster gets the callsign, and PSK Reporter the
//! callsign or the first four letters of the locator.

pub mod alarms;
pub mod console;
pub mod deeds;
pub mod facts;
pub mod filters;
pub mod list;
pub mod mail;
pub mod map;
pub mod maps;
pub mod nodes;
pub mod overview;
pub mod parts;
pub mod standing;
pub mod ways;
pub mod world;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver as Answer, TryRecvError, channel};

use gpui::{Context, Div, Stateful};
use perfect_sdr_cluster::text::Kept;
use perfect_sdr_cluster::{
    BANDS, Bulletin, Filter, Kind, Level, Login, Node, Pattern, Program, Region, Rule, Rules, Rung,
    Source as From, Spot, Spots, State, Thing, Wants, band_at, ready, set_region, text, web,
};
use perfect_sdr_entity::{Standing, Status};
use perfect_sdr_orbit::Location;

use crate::choice::At;
use crate::orbit_data;
use crate::ribbon::{Action::*, Entry};
use crate::scope::Flag;
use crate::screen::mhz;
use crate::station::*;
use crate::tablet::quick_log;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;
use crate::{config, themes};

pub const SWITCH: &str = "DX cluster";
pub const SKIMMERS: &str = "Skimmer spots";
pub const POTA: &str = "POTA spots";
pub const ON_SCOPE: &str = "Spots on the waterfall";
pub const REPORTER: &str = "PSK Reporter";
pub const WEB: &str = "Web cluster";
pub const WWFF: &str = "WWFF spots";
/// HamQTH wants these words to stand wherever its spots are shown.
pub const HAMQTH: &str = "Data provided by HamQTH.com";
/// The named filter of the list, and the band plan by which the mode is guessed.
pub const SET: &str = "Spot filter";
pub const PLAN: &str = "Band plan region";
pub const BAND: &str = "Spot band";
pub const MODE: &str = "Spot mode";
pub const PROGRAM: &str = "Spot activity";
pub const SOURCE: &str = "Spot source";
pub const AGE: &str = "Spot age";
pub const WORTH: &str = "Spot worth";
pub const COUNTRIES: &str = "Alarm for new countries";
pub const TURN: &str = "Turn the antenna to a spot";
pub const ADDRESS: &str = "Cluster address";
pub const COMMANDS: &str = "Cluster commands";
pub const ALARM: &str = "Spot alarm";
pub const FIND: &str = "Find spots";
/// For a spot of one's own, and a command for the node.
pub const CALL: &str = "Spotted callsign";
pub const COMMENT: &str = "Spot comment";
pub const LINE: &str = "Cluster line";

/// Where new users connect to. These nodes are open to everybody and also have the spots of the Reverse Beacon Network.
pub const NODES: [(&str, &str); 4] = [
    ("Germany", "dx.da0bcc.de:7300"),
    ("England", "dxspider.co.uk:7300"),
    ("England 2", "dxc.hamserve.uk:7300"),
    ("Spain", "dxfun.com:8000"),
];

const ALL: &str = "All";
const RECEIVED: &str = "As received";
const OFF: &str = "Off";
const AROUND: &str = "Heard around me";
const WHO: &str = "Who hears me";
const KINDS: [(&str, Kind); 5] = [
    ("CW", Kind::Morse),
    ("Voice", Kind::Voice),
    ("FT8, FT4", Kind::Ft),
    ("Other data", Kind::Data),
    ("SSTV", Kind::Sstv),
];
const WORTHS: [(&str, Worked); 3] = [
    ("New countries", Worked::Country),
    ("New countries, bands, modes", Worked::Mode),
    ("Not in the log", Worked::New),
];
pub const AGES: [(&str, f64); 12] = [
    ("5 min", 300.0),
    ("10 min", 600.0),
    ("15 min", 900.0),
    ("20 min", 1200.0),
    ("30 min", 1800.0),
    ("45 min", 2700.0),
    ("1 h", 3600.0),
    ("90 min", 5400.0),
    ("2 h", 7200.0),
    ("6 h", 21_600.0),
    ("12 h", 43_200.0),
    ("1 day", 86_400.0),
];

/// So many spots have a name on the waterfall.
const FLAGS: usize = 200;

pub const HELP: &[(&str, &str)] = &[
    (
        "DX spots tab",
        "Who is on the air where. Other stations and automatic receivers report whom they hear. Press a line to listen there; the callsign goes into the logbook line.",
    ),
    (
        SWITCH,
        "Stays connected to a node of the worldwide DX cluster, where people tell each other whom they hear. The node gets your callsign to sign in, and others can see that you are connected.",
    ),
    (
        SKIMMERS,
        "Asks the node also for what the automatic receivers of the Reverse Beacon Network hear. That is a lot, mostly Morse code and FT8. Not every node has them.",
    ),
    (
        POTA,
        "Stations in parks, from Parks on the Air. Asked every two minutes; nothing about you is sent.",
    ),
    (
        REPORTER,
        "Heard around me shows what receivers near you hear, mostly FT8. It sends the first four letters of your locator. Who hears me shows where your own signal arrives and sends your callsign. Asked every five minutes.",
    ),
    (
        WEB,
        "The DX cluster of HamQTH.com, read over the web. For networks that let no cluster through. Asked every minute; nothing about you is sent.",
    ),
    (
        WWFF,
        "Stations in nature reserves, from World Wide Flora and Fauna. Asked every minute; nothing about you is sent.",
    ),
    (
        SET,
        "A named filter: a part of the spectrum, a kind of mode or one of your own. The other filters count as well.",
    ),
    (
        PLAN,
        "Which band plan tells the mode of a spot whose comment does not say it. Region 1 is Europe, Africa and the Middle East, 2 the Americas, 3 the rest of Asia and the Pacific.",
    ),
    (
        ON_SCOPE,
        "Writes the callsigns at their frequencies on the waterfall. Press one to listen there. The filters of the DX spots screen count here too.",
    ),
    (
        BAND,
        "Only spots on this band. As received means the band the receiver of the Listen screen is on.",
    ),
    (
        MODE,
        "Only spots in these modes. If nobody said the mode, it is guessed from the frequency.",
    ),
    (
        PROGRAM,
        "Only stations in a park, on a summit or on an island. The reference is found in the comments of the cluster too.",
    ),
    (SOURCE, "Only what came from there."),
    (
        AGE,
        "Older spots are left out. Most stations move on after a while.",
    ),
    (
        WORTH,
        "Only what would be new for your logbook: a country you never worked, also one that is new on the band or in the mode, or every station you never worked.",
    ),
    (
        COUNTRIES,
        "Tells you when a station of a country is spotted that is not in your logbook yet. Once in half an hour for a country. It needs at least one contact in the logbook.",
    ),
    (
        TURN,
        "Turns the antenna to the station: to its locator if it is known, otherwise to the middle of its country. The rotator has to be connected.",
    ),
    (
        FIND,
        "A part of a callsign, a country, a comment, a reference or a place.",
    ),
    (
        ALARM,
        "Tells you when one of these is spotted. Separate them with commas. A star stands for anything: 3Y* means all callsigns that begin with 3Y. References such as DE-0001 work too. Rings once in half an hour for a station and band.",
    ),
    (
        ADDRESS,
        "Name or address of the node, with the port behind a colon. Any DX Spider, CC Cluster or AR-Cluster node without a password works.",
    ),
    (
        COMMANDS,
        "Sent to the node after signing in, separated by semicolons, for example set/dx/filter not by_zone 3.",
    ),
    (
        LINE,
        "One command for the node, such as sh/dx 20 or help. The answer is shown above.",
    ),
    (
        "Send a spot",
        "Tells everybody on the cluster about a station you hear, with your callsign, on the frequency of the receiver of the Listen screen. Only for real stations.",
    ),
    (CALL, "The station you hear."),
    (
        COMMENT,
        "A few words for the others, up to 30 letters, such as the mode or where to call.",
    ),
    (
        "Band map",
        "One band from its lower to its upper end with everybody who was spotted. Press a callsign or any place to listen there, turn the wheel to see less of the band.",
    ),
    (
        "Spots",
        "The newest first. The last column says what a contact would bring: New country, New band or New mode for the country, New for a station you never worked, Worked if it was on another band or in another mode, and In log.",
    ),
    (
        WHO,
        "Stations that received your signal in the last minutes, from PSK Reporter.",
    ),
    (
        "Clear spots",
        "Empties the list. New spots come in as before.",
    ),
];

/// What can be chosen for an option of this screen.
pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    let all = |more: Vec<&'static str>| [vec![ALL], more].concat();
    Some(match name {
        REPORTER => vec![OFF, AROUND, WHO],
        BAND => [vec![ALL, RECEIVED], BANDS.iter().map(|b| b.name).collect()].concat(),
        MODE => all(KINDS.map(|k| k.0).to_vec()),
        PROGRAM => all(Program::ALL.map(Program::label).to_vec()),
        SOURCE => all(From::ALL.map(From::label).to_vec()),
        WORTH => all(WORTHS.map(|w| w.0).to_vec()),
        SET => Station::filter_names(),
        AGE => AGES.map(|a| a.0).to_vec(),
        console::VIEW => console::VIEWS.to_vec(),
        maps::BESIDE => vec!["1", "2", "3"],
        PLAN => Region::ALL.map(Region::label).to_vec(),
        _ => {
            let own = alarms::entries(name).or_else(|| nodes::entries(name));
            return own
                .or_else(|| ways::entries(name))
                .or_else(|| list::entries(name));
        }
    })
}

/// What a contact with a station would bring to the logbook, the best first.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Worked {
    /// Nobody of this country was worked before.
    Country,
    /// Not on this band.
    Band,
    /// Not in this kind of mode.
    Mode,
    /// Only this station is new.
    New,
    /// On another band or in another mode.
    Elsewhere,
    Here,
}

impl Worked {
    pub fn of(is: &Standing) -> Self {
        let known = is.entity.is_some();
        match () {
            _ if is.call_slot != Status::New => Worked::Here,
            _ if known && is.country == Status::New => Worked::Country,
            _ if known && is.band == Status::New => Worked::Band,
            _ if known && is.mode == Status::New => Worked::Mode,
            _ if is.call == Status::New => Worked::New,
            _ => Worked::Elsewhere,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Worked::Country => "New country",
            Worked::Band => "New band",
            Worked::Mode => "New mode",
            Worked::New => "New",
            Worked::Elsewhere => "Worked",
            Worked::Here => "In log",
        }
    }

    /// What is new stands out.
    pub fn color(self) -> u32 {
        match self {
            Worked::Country => hue().rare,
            Worked::Band | Worked::Mode => hue().wanted,
            Worked::New => hue().text_strong,
            Worked::Elsewhere => hue().text_soft,
            Worked::Here => hue().text_faint,
        }
    }
}

/// A question to a service, and when it may be asked again.
#[derive(Default)]
struct Question {
    answer: Option<Answer<Result<String, String>>>,
    next: f64,
    /// Whether the last answer was one.
    problem: Option<String>,
    /// When it answered last.
    heard: Option<f64>,
    /// What was asked for last.
    kind: &'static str,
}

impl Question {
    fn ask(&mut self, address: String, now: f64, every: f64) {
        let (sender, answer) = channel();
        std::thread::spawn(move || {
            let text = orbit_data::agent()
                .get(address)
                .call()
                .and_then(|mut a| a.body_mut().read_to_string());
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send(text.map_err(|e| e.to_string()));
        });
        self.answer = Some(answer);
        self.next = now + every;
    }

    /// The answer, once.
    fn answered(&mut self) -> Option<Result<String, String>> {
        let result = match self.answer.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("the question broke off".into()),
        };
        self.answer = None;
        Some(result)
    }
}

/// Where services are asked. Tests have their own.
pub struct Servers {
    pub pota: String,
    pub reporter: String,
    pub web: String,
    pub wwff: String,
    /// The newest list of nodes.
    pub nodes: String,
}

impl Default for Servers {
    fn default() -> Self {
        // Tests reach only this computer.
        let of = |server: &str| match cfg!(test) {
            true => "http://127.0.0.1:1".into(),
            false => server.into(),
        };
        Self {
            pota: of(web::POTA),
            reporter: of(web::REPORTER),
            web: of(web::HAMQTH),
            wwff: of(web::WWFF),
            nodes: of(nodes::NEWEST),
        }
    }
}

/// So many announcements and reports about the sun are kept.
const BULLETINS: usize = 500;
/// How often the spots are written into a file, in seconds.
const WRITTEN: f64 = 300.0;

#[derive(Default)]
pub struct Cluster {
    /// The chosen node first, then the others that are connected too.
    pub nodes: Vec<Node>,
    pub spots: Spots,
    /// The newest first.
    pub bulletins: VecDeque<Bulletin>,
    /// Own filters, alarms and nodes.
    pub kept: Kept,
    pub rules: Rules,
    facts: facts::Known,
    pota: Question,
    reporter: Question,
    web: Question,
    wwff: Question,
    pub servers: Servers,
    /// What a spot has written into the line of the logbook.
    filled: String,
    pub maps: maps::Maps,
    pub console: console::Console,
    pub overview: overview::Overview,
    pub list: list::List,
    pub alerts: alarms::Alerts,
    pub book: nodes::Book,
    /// Whether the files were read, and when the spots were written the last time.
    read: bool,
    written: (f64, u64),
    /// Every alarm so far. On the screen another message can take its place at once.
    #[cfg(test)]
    pub rung: Vec<String>,
}

/// The file with own filters, alarms and nodes.
fn kept_file() -> Option<PathBuf> {
    Some(config::folder()?.join("spots.toml"))
}

/// The file with the spots of the last day.
fn spots_file() -> Option<PathBuf> {
    Some(config::folder()?.join("spots.jsonl"))
}

thread_local! {
    /// The names of the own filters, for the list of an option, which does not know the app.
    static OWN_FILTERS: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// How a spot is listened to.
pub fn mode_for(spot: &Spot) -> Mode {
    let hz = spot.frequency;
    match spot.mode.as_str() {
        "CW" => Mode::Cw,
        "LSB" => Mode::Lsb,
        "USB" => Mode::Usb,
        "FM" => Mode::Nfm,
        "AM" => Mode::Am,
        // Digital modes are upper sideband on every band.
        _ if spot.kind() != Some(Kind::Voice) => Mode::Usb,
        _ if hz >= 10e6 || (5.2e6..5.5e6).contains(&hz) => Mode::Usb,
        _ => Mode::Lsb,
    }
}

/// What a spot says about a station: the reference, where it is and what was said.
fn about(spot: &Spot) -> String {
    let mut parts: Vec<String> = Vec::new();
    // Most who name a park do it in the comment.
    let named = |r: &String| spot.comment.to_uppercase().contains(r.as_str());
    let reference = spot.reference.as_ref().filter(|r| !named(&r.1));
    parts.extend(reference.map(|(program, name)| format!("{} {name}", program.label())));
    let texts = [&spot.place, &spot.grid, &spot.comment].into_iter();
    parts.extend(texts.filter(|t| !t.is_empty()).cloned());
    let level = spot.level.map(|l| format!("{l} dB"));
    parts.extend(level.filter(|l| !spot.comment.contains(l.as_str())));
    parts.join(", ")
}

/// How long ago something was, as short as possible.
pub fn age(seconds: f64) -> String {
    match seconds {
        s if s < 60.0 => "Now".into(),
        s if s < 5400.0 => format!("{:.0} min", (s / 60.0).floor()),
        s => format!("{:.0} h", s / 3600.0),
    }
}

/// The functions of the band maps, for Ctrl+K.
fn maps_entries() -> Vec<Entry> {
    vec![
        ("Band map", "scale", "Band map", Do(Station::open_map_page)),
        (
            "Next spot",
            "after",
            "Next spot",
            Do(|s| s.step_spot(true, false)),
        ),
        (
            "Previous spot",
            "before",
            "Next spot",
            Do(|s| s.step_spot(false, false)),
        ),
        (
            "Next new spot",
            "fwd",
            "Next new spot",
            Do(|s| s.step_spot(true, true)),
        ),
        (
            "Previous new spot",
            "back",
            "Next new spot",
            Do(|s| s.step_spot(false, true)),
        ),
        (
            "Callsign here into the log line",
            "log",
            "Callsign here",
            Do(|s| {
                let done = s.take_here();
                s.say(done.unwrap_or_else(|e| e));
            }),
        ),
        (
            "Add a band map",
            "plus",
            maps::MAPS,
            Do(|s| _ = s.add_map()),
        ),
        ("My contacts", "log", maps::OWN, Switch(maps::OWN)),
        (
            "Who hears me",
            "tx",
            overview::HEARD,
            Switch(overview::HEARD),
        ),
    ]
}

impl Station {
    /// Collects what came in, and asks again when it is time.
    pub fn follow_cluster(&mut self) {
        if !self.ticks.is_multiple_of(10) {
            return;
        }
        let now = now();
        self.know_kept();
        self.follow_alerts(now);
        self.follow_book(now);
        if let Some(region) = Region::ALL
            .into_iter()
            .find(|r| r.label() == self.option(PLAN))
        {
            set_region(region);
        }
        self.follow_nodes();
        let (mut arrived, mut earlier) = (Vec::new(), Vec::new());
        let skimmers = self.is_on(SKIMMERS);
        for node in &self.cluster.nodes {
            // Some nodes send them without being asked.
            let wanted = |s: &Spot| skimmers || s.source != From::Skimmer || node.is_beacons();
            arrived.extend(node.take_spots().into_iter().filter(wanted));
            earlier.extend(node.take_first().into_iter().filter(wanted));
            for bulletin in node.take_bulletins() {
                let all = &mut self.cluster.bulletins;
                if !all.contains(&bulletin) {
                    let place = all.partition_point(|b| b.time > bulletin.time);
                    all.insert(place, bulletin);
                    all.truncate(BULLETINS);
                }
            }
        }
        arrived.extend(self.follow_pota(now));
        arrived.extend(self.follow_reporter(now));
        arrived.extend(self.follow_spot_lists(now));
        self.follow_deeds();
        // They were there before we came, so nobody has to be called.
        for spot in earlier {
            self.cluster.spots.add(spot, now);
        }
        self.choose_rules();
        let mut news: Vec<(Spot, Rung)> = Vec::new();
        for spot in arrived {
            let (call, hz) = (spot.call.clone(), spot.frequency);
            if !self.cluster.spots.add(spot, now) {
                continue;
            }
            // The list knows more than the single report.
            let Some(spot) = self.cluster.spots.get(&call, hz).cloned() else {
                continue;
            };
            let facts = self.facts_for_alarm(&spot);
            let filters = self.filters();
            let rung = self.cluster.rules.rings(&spot, &facts, &filters, now);
            news.extend(rung.into_iter().map(|r| (spot.clone(), r)));
        }
        self.cluster.spots.forget(now);
        self.ring(news);
        let (at, version) = self.cluster.written;
        if now - at > WRITTEN && version != self.cluster.spots.version() {
            self.write_spots();
        }
    }

    /// Whoever changes something needs what is there already.
    fn know_kept(&mut self) {
        if !self.cluster.read {
            self.read_kept();
        }
    }

    /// Reads the own filters, alarms and nodes, and the spots from before the last start.
    fn read_kept(&mut self) {
        self.cluster.read = true;
        let read = |file: Option<PathBuf>| std::fs::read_to_string(file?).ok();
        if let Some(text) = read(kept_file()) {
            let (kept, wrong) = text::read(&text);
            self.cluster.kept = kept;
            if !wrong.is_empty() {
                self.say(format!("Filters and alarms: {}", wrong.join(". ")));
            }
        }
        let now = now();
        if let Some(text) = read(spots_file()) {
            self.cluster.spots = Spots::read(&text, now);
        }
        self.cluster.written = (now, self.cluster.spots.version());
    }

    /// Writes the own filters, alarms and nodes after a change.
    pub fn write_kept(&mut self) {
        let mut kept = self.cluster.kept.clone();
        // One that was only just added.
        kept.nodes.retain(|n| !n.address.is_empty());
        let text = text::write(&kept);
        let done = kept_file().map(|f| config::write_private(&f, &text));
        if let Some(Err(e)) = done {
            self.say(format!("The filters and alarms could not be saved: {e}"));
        }
    }

    /// Writes the spots, so that they are there after a restart.
    pub fn write_spots(&mut self) {
        if !self.cluster.read {
            return;
        }
        self.cluster.written = (now(), self.cluster.spots.version());
        if let Some(file) = spots_file() {
            // Without the file only the spots are missing after the next start.
            let _ = config::write_private(&file, &self.cluster.spots.write());
        }
    }

    /// The ready filters and the own ones.
    pub fn filters(&self) -> Vec<Filter> {
        let own = self.cluster.kept.filters.iter().cloned();
        ready().into_iter().chain(own).collect()
    }

    /// The names for the list of filters.
    pub fn filter_names() -> Vec<&'static str> {
        let own = OWN_FILTERS.with_borrow(Clone::clone);
        let ready = ready().into_iter().map(|f| themes::keep(&f.title));
        ready.chain(own).collect()
    }

    /// The alarms: the two on the screen, then the own ones.
    fn choose_rules(&mut self) {
        let watched = Pattern::read(self.text(ALARM)).unwrap_or_default();
        let country = Wants::default().with(Thing::Country, Level::Ever);
        let mut all = vec![
            Rule {
                title: "Tell me about".into(),
                calls: watched,
                ways: self.quick_ways(),
                ..Rule::default()
            },
            Rule {
                title: "New countries".into(),
                on: self.is_on(COUNTRIES),
                wants: country,
                ways: self.quick_ways(),
                ..Rule::default()
            },
        ];
        all.extend(self.cluster.kept.rules.iter().cloned());
        if self.cluster.rules.all != all {
            self.cluster.rules.all = all;
        }
        let own = self.cluster.kept.filters.iter();
        let names: Vec<_> = own.map(|f| themes::keep(&f.title)).collect();
        OWN_FILTERS.set(names);
    }

    /// What is asked of the nodes: the chosen one first.
    fn logins(&self) -> Vec<Login> {
        let call = self.text("Callsign").trim().to_uppercase();
        if !self.is_on(SWITCH) || call.is_empty() {
            return Vec::new();
        }
        self.wanted_nodes(&call)
            .into_iter()
            .map(|mut login| {
                // Tests reach only this computer.
                if cfg!(test) && !login.address.starts_with("127.0.0.1") {
                    login.address = "127.0.0.1:1".into();
                }
                login
            })
            .collect()
    }

    fn follow_nodes(&mut self) {
        // Not with every letter that is typed.
        if self.editing.is_some() && self.is_on(SWITCH) && !self.cluster.nodes.is_empty() {
            return;
        }
        let logins = self.logins();
        let mut old = std::mem::take(&mut self.cluster.nodes);
        let first = old.first().map(|n| n.login().address.clone());
        for login in logins {
            let same = |n: &Node| n.login().same_connection(&login);
            let node = match old.iter().position(same) {
                Some(place) => old.swap_remove(place),
                None => Node::start(login.clone()),
            };
            if node.skimmers() != login.skimmers {
                node.set_skimmers(login.skimmers);
            }
            self.cluster.nodes.push(node);
        }
        let now_first = self.cluster.nodes.first().map(|n| &n.login().address);
        if self.is_on(alarms::CLEAR)
            && first.is_some()
            && now_first.is_some_and(|a| first.as_ref() != Some(a))
        {
            self.cluster.spots.clear();
        }
    }

    fn follow_pota(&mut self, now: f64) -> Vec<Spot> {
        let wanted = self.is_on(POTA);
        let pota = &mut self.cluster.pota;
        if wanted && pota.answer.is_none() && now >= pota.next {
            pota.ask(
                web::pota_address(&self.cluster.servers.pota),
                now,
                web::POTA_EVERY,
            );
        }
        let Some(answer) = pota.answered() else {
            return Vec::new();
        };
        let read =
            answer.and_then(|a| web::read_pota(&a).ok_or("the answer makes no sense".into()));
        (pota.problem, pota.heard) = match &read {
            Ok(_) => (None, Some(now)),
            Err(e) => (Some(e.clone()), pota.heard),
        };
        read.unwrap_or_default()
    }

    fn follow_reporter(&mut self, now: f64) -> Vec<Spot> {
        let kind = self.option(REPORTER);
        let server = &self.cluster.servers.reporter;
        let address = match kind {
            AROUND => web::heard_around(server, self.text("Grid locator")),
            WHO => web::who_heard(server, self.text("Callsign")),
            _ => None,
        };
        let reporter = &mut self.cluster.reporter;
        if let Some(address) = address.filter(|_| reporter.answer.is_none() && now >= reporter.next)
        {
            reporter.kind = kind;
            reporter.ask(address, now, web::REPORTER_EVERY);
        }
        let Some(answer) = reporter.answered() else {
            return Vec::new();
        };
        let read =
            answer.and_then(|a| web::read_reports(&a).ok_or("the answer makes no sense".into()));
        match read {
            Ok(reports) => {
                (reporter.problem, reporter.heard) = (None, Some(now));
                if reporter.kind == AROUND {
                    return reports.into_iter().map(Spot::from).collect();
                }
                self.cluster.spots.heard_by = reports;
            }
            Err(e) => reporter.problem = Some(e),
        }
        Vec::new()
    }

    /// The lists that are read over the web, of which every answer has all spots.
    fn follow_spot_lists(&mut self, now: f64) -> Vec<Spot> {
        let mut all = Vec::new();
        for name in [WEB, WWFF] {
            let wanted = self.is_on(name);
            let cluster = &mut self.cluster;
            let (address, every) = match name {
                WEB => (web::hamqth_address(&cluster.servers.web), web::HAMQTH_EVERY),
                _ => (web::wwff_address(&cluster.servers.wwff), web::WWFF_EVERY),
            };
            let question = match name {
                WEB => &mut cluster.web,
                _ => &mut cluster.wwff,
            };
            if wanted && question.answer.is_none() && now >= question.next {
                question.ask(address, now, every);
            }
            let Some(answer) = question.answered() else {
                continue;
            };
            let read = answer.and_then(|a| {
                let read = match name {
                    WEB => web::read_hamqth(&a),
                    _ => web::read_wwff(&a),
                };
                read.ok_or("the answer makes no sense".into())
            });
            match read {
                Ok(spots) => {
                    (question.problem, question.heard) = (None, Some(now));
                    all.extend(spots);
                }
                Err(e) => question.problem = Some(e),
            }
        }
        all
    }

    pub fn worked(&self, spot: &Spot) -> Worked {
        Worked::of(&self.standing(&spot.call, spot.frequency, &spot.mode))
    }

    /// The name of the country a station is in, or nothing.
    pub fn spot_country(&self, spot: &Spot) -> String {
        let countries = self.countries();
        let place = countries.find(&spot.call);
        place.map_or(String::new(), |p| p.entity.name.clone())
    }

    /// What is known about a station, for a list: the country, the reference, where it is and what was said.
    pub fn about_spot(&self, spot: &Spot) -> String {
        let all = [self.spot_country(spot), raw(about(spot)).to_string()];
        let some: Vec<_> = all.into_iter().filter(|t| !t.is_empty()).collect();
        some.join(", ")
    }

    // What is shown

    /// The band the receiver of the Listen screen is on.
    fn received_band(&self) -> Option<usize> {
        self.seen_at(At::On(Screen::Receive), |s| {
            band_at(s.on_air(s.receiver()?))
        })
    }

    /// What was chosen on the screen beside the named filter, but for the band.
    pub fn spot_filter(&self) -> Filter {
        let chosen = |name| self.option(name);
        Filter {
            kinds: KINDS
                .iter()
                .filter(|k| k.0 == chosen(MODE))
                .map(|k| k.1)
                .collect(),
            sources: From::ALL
                .into_iter()
                .filter(|s| s.label() == chosen(SOURCE))
                .collect(),
            programs: Program::ALL
                .into_iter()
                .filter(|p| p.label() == chosen(PROGRAM))
                .collect(),
            age: AGES.iter().find(|a| a.0 == chosen(AGE)).map(|a| a.1),
            text: self.text(FIND).trim().into(),
            ..self.list_filter()
        }
    }

    /// The filter with a name, or one that lets everything through.
    pub fn named_filter(&self, title: &str) -> Filter {
        let found = self.filters().into_iter().find(|f| f.title == title);
        found.unwrap_or_default()
    }

    /// Whether a spot fits all the filters and what it is worth.
    pub fn is_shown(&self, spot: &Spot, filters: &[&Filter], now: f64) -> bool {
        // The quick ones first.
        if filters
            .iter()
            .any(|f| f.age.is_some_and(|a| now - spot.time > a))
        {
            return false;
        }
        let facts = self.facts(spot);
        if !filters.iter().all(|f| f.fits(spot, &facts, now)) {
            return false;
        }
        let least = WORTHS.iter().find(|w| w.0 == self.option(WORTH));
        least.is_none_or(|w| self.worked(spot) <= w.1)
    }

    /// The spots for the list, the newest first.
    pub fn shown_spots(&self) -> Vec<&Spot> {
        let (now, [quick, named]) = (now(), self.filters_now());
        let all = self.cluster.spots.iter();
        let shown = all.filter(|s| self.is_shown(s, &[&quick, &named], now));
        shown.take(named.most.unwrap_or(usize::MAX)).collect()
    }

    /// The names on the waterfall of a radio that shows this part of the band.
    pub fn flags(&self, center: f64, span: f64) -> Vec<Flag> {
        if !self.is_on(ON_SCOPE) || self.cluster.spots.is_empty() {
            return Vec::new();
        }
        let (now, quick) = (now(), self.spot_filter());
        let named = self.named_filter(self.option(SET));
        let near = |s: &&Spot| (self.at_radio(s.frequency) - center).abs() < span / 2.0;
        let shown = self
            .cluster
            .spots
            .iter()
            .filter(near)
            .filter(|s| self.is_shown(s, &[&quick, &named], now));
        shown
            .take(FLAGS)
            .map(|s| Flag {
                hz: self.at_radio(s.frequency),
                on_air: s.frequency,
                call: s.call.clone().into(),
                color: self.worked(s).color(),
            })
            .collect()
    }

    /// The state of the connection in a few words, and whether something is wrong.
    pub fn cluster_words(&self) -> (String, bool) {
        if !self.is_on(SWITCH) {
            return (OFF.into(), false);
        }
        match self.cluster.nodes.first().map(Node::state) {
            None if self.text("Callsign").trim().is_empty() => {
                ("Your callsign is missing in the settings".into(), true)
            }
            state => Self::state_words(state.unwrap_or(State::Connecting)),
        }
    }

    fn asked_words(question: &Question) -> (String, bool) {
        match (&question.problem, question.heard) {
            (Some(why), _) => (format!("No answer: {why}"), true),
            (None, Some(time)) => (format!("Asked at {} UTC", &clock_at(time)[..5]), false),
            (None, None) => ("Asking".into(), false),
        }
    }

    pub fn pota_words(&self) -> (String, bool) {
        match self.is_on(POTA) {
            true => Self::asked_words(&self.cluster.pota),
            false => (OFF.into(), false),
        }
    }

    /// The same for the lists that are read over the web.
    pub fn spot_list_words(&self, name: &str) -> (String, bool) {
        match (self.is_on(name), name) {
            (false, _) => (OFF.into(), false),
            (_, WEB) => Self::asked_words(&self.cluster.web),
            _ => Self::asked_words(&self.cluster.wwff),
        }
    }

    pub fn reporter_words(&self) -> (String, bool) {
        let missing = |what: &str| (format!("Your {what} is missing in the settings"), true);
        let empty = |name| self.text(name).trim().is_empty();
        match self.option(REPORTER) {
            AROUND if empty("Grid locator") => missing("locator"),
            WHO if empty("Callsign") => missing("callsign"),
            kind @ (AROUND | WHO) => {
                let reporter = &self.cluster.reporter;
                match reporter.kind == kind || reporter.next == 0.0 {
                    true => Self::asked_words(reporter),
                    // It wants to be left alone for five minutes, whatever is asked.
                    false => (
                        format!("Asks at {} UTC", &clock_at(reporter.next)[..5]),
                        false,
                    ),
                }
            }
            _ => (OFF.into(), false),
        }
    }

    /// Whether the user wants to know who hears them.
    pub fn asks_who_hears(&self) -> bool {
        self.option(REPORTER) == WHO
    }

    /// The last lines of the node.
    pub fn cluster_lines(&self) -> Vec<String> {
        self.cluster
            .nodes
            .first()
            .map(Node::lines)
            .unwrap_or_default()
    }

    /// What can be done so that something is listed.
    pub fn why_no_spots(&self) -> &'static str {
        let on = [SWITCH, POTA, WEB, WWFF].iter().any(|s| self.is_on(s))
            || self.option(REPORTER) == AROUND;
        match (on, self.cluster.spots.is_empty()) {
            (false, true) => "Turn on a source to see who is on the air.",
            (true, true) => "Stations are listed here as soon as they are spotted.",
            _ => "No spot fits the filters.",
        }
    }

    // What can be done

    /// Listens to a station and writes its callsign into the line of the logbook.
    pub fn take_spot(&mut self, spot: &Spot) {
        let (hz, mode) = (spot.frequency, mode_for(spot));
        let arrives = self.at_radio(hz);
        if self.receiver().is_some() && !self.reaches(arrives) {
            let reach = |r: &Receiver| {
                let range = self.radio(r.device).and_then(|r| r.range());
                range.is_none_or(|(low, high)| (low..=high).contains(&arrives))
            };
            if let Some(index) = self.receivers.iter().position(reach) {
                self.choose_receiver(index);
            }
        }
        self.fill_log(spot);
        let (by_transceiver, more) = self.go_with_spot(spot);
        let name = format!("{} on {} MHz", spot.call, mhz(hz));
        if by_transceiver {
            return self.say(name + &more);
        }
        if self.receiver().is_none() && self.radios.is_empty() {
            return self.say(format!("{name}. No radio is connected"));
        }
        if self.receiver().is_some() && !self.reaches(arrives) {
            // The contact may be made with another radio.
            return self.say(format!("{name}. This radio does not reach it"));
        }
        if self.is_on(list::KEEP_MODE) {
            self.close_over();
            self.jump(hz);
            return self.say(name + &more);
        }
        self.jump_with(hz, mode);
        self.say(format!("{name}, {}{more}", mode.label()));
    }

    /// The same for the receiver of the Listen screen, whichever screen is open.
    pub fn hear_spot(&mut self, spot: &Spot) {
        self.at(At::On(Screen::Receive), |s| s.take_spot(spot));
    }

    /// The spot of a name on the waterfall.
    pub fn take_flag(&mut self, device: usize, call: &str, on_air: f64) {
        let same = |s: &&Spot| s.call == call && s.frequency == on_air;
        let spot = self.cluster.spots.iter().find(same).cloned();
        if let Some(spot) = spot {
            let _ = self.select_radio(device);
            self.take_spot(&spot);
        }
    }

    /// Never over something that was typed by hand.
    fn fill_log(&mut self, spot: &Spot) {
        let field = match self.tablet.on {
            true => quick_log::LINE,
            false => "Call",
        };
        let there = self.text(field).trim();
        if !there.is_empty() && there != self.cluster.filled || self.changing.is_some() {
            return;
        }
        let space = if self.tablet.on { " " } else { "" };
        self.texts.insert(field, format!("{}{space}", spot.call));
        self.cluster.filled = spot.call.clone();
        // A frequency from before does not belong to this station.
        match self.receiver().is_some() && self.reaches(self.at_radio(spot.frequency)) {
            true if self.quick_by_hand() => self.quick_from_receiver(),
            false => self.set_quick_place(spot.frequency, mode_for(spot).label()),
            _ => {}
        }
    }

    /// Whether a rotator could turn to a spot now.
    pub fn may_turn(&self) -> bool {
        self.antenna.status.connection == perfect_sdr_rotor::Connection::Connected
    }

    /// Turns the antenna to a station, as well as its place is known.
    pub fn turn_to_spot(&mut self, spot: &Spot) -> Result<(), String> {
        let countries = self.countries();
        let country = countries.find(&spot.call).map(|p| Location {
            latitude: p.latitude,
            longitude: p.longitude,
            height: 0.0,
        });
        // Never the locator of whoever heard it, which can be on another continent.
        let place = Location::from_grid(&spot.grid).or(country);
        let place = place.ok_or(format!("Nobody knows where {} is", spot.call))?;
        self.turn_antenna_to(&place)?;
        self.say(format!("The antenna turns to {}", spot.call));
        Ok(())
    }

    /// The button for it beside a spot, if there is a rotator.
    pub fn turn_button(&self, spot: &Spot, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (turned, id) = (
            spot.clone(),
            format!("turn {} {}", spot.call, spot.frequency),
        );
        self.may_turn().then(|| {
            button(gpui::SharedString::from(id), "Turn", false).on_click(Self::act(cx, move |s| {
                let done = s.turn_to_spot(&turned);
                s.or_say(done);
            }))
        })
    }

    pub fn send_cluster_line(&mut self, line: &str) -> Result<(), String> {
        self.send_to_node(line)
    }

    pub fn send_typed_line(&mut self) {
        let line = self.text(LINE).to_string();
        match self.send_cluster_line(&line) {
            Ok(()) => {
                self.texts.insert(LINE, String::new());
                // The next command follows.
                self.editing = (self.option(console::VIEW) == console::CONSOLE).then_some(LINE);
            }
            Err(e) => self.say(e),
        }
    }

    /// The functions of this screen, for Ctrl+K.
    pub fn spots_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let sources: Vec<Entry> = vec![
            ("Cluster", "tx", SWITCH, Switch(SWITCH)),
            ("Skimmers", "key", SKIMMERS, Switch(SKIMMERS)),
            ("POTA", "map", POTA, Switch(POTA)),
            ("Web cluster", "tx", WEB, Switch(WEB)),
            ("WWFF", "map", WWFF, Switch(WWFF)),
        ];
        let deeds: Vec<Entry> = vec![
            ("On waterfall", "wf", ON_SCOPE, Switch(ON_SCOPE)),
            (
                "Clear spots",
                "trash",
                "Clear spots",
                Do(|s| s.cluster.spots.clear()),
            ),
            (
                "Send a spot",
                "out",
                "Send a spot",
                Do(Self::open_send_spot),
            ),
            (
                "Connection to the cluster",
                "dsp",
                SWITCH,
                Do(Self::open_cluster),
            ),
            (
                "Own filters",
                "tag",
                "Own filters",
                Do(|s| s.open_around_list(deeds::SpotPart::Filters)),
            ),
            (
                "Look of the list",
                "dsp",
                "Columns",
                Do(|s| s.open_around_list(deeds::SpotPart::Columns)),
            ),
            ("Copy list", "copy", "Spots", Do(Self::copy_spots)),
            (
                "Save list",
                "save",
                "Spots",
                Do(|s| s.wish_spot_file(deeds::SpotFile::List)),
            ),
            ("Fit widths", "side", "Columns", Do(Self::fit_columns)),
        ];
        let alarms: Vec<Entry> = vec![
            ("Alarms", "bell", ways::PAGE, Do(Self::open_alarms)),
            ("Add an alarm", "plus", ways::PAGE, Do(Self::add_alarm)),
            (
                "Silence for 15 min",
                "mute",
                ways::SILENCE,
                Do(|s| s.silence("15 min")),
            ),
            (
                "Turn alarms on again",
                "sound",
                ways::SILENCE,
                Do(|s| s.silence(ways::NOT_SILENT)),
            ),
        ];
        vec![
            self.pictures("Sources of spots", sources, cx),
            self.pictures("Spots", deeds, cx),
            self.pictures("Band maps", maps_entries(), cx),
            self.pictures("Alarms", alarms, cx),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(text: &str) -> Spot {
        perfect_sdr_cluster::read_line(&format!("DX de {text}"), now()).unwrap()
    }

    #[test]
    fn knows_how_to_listen() {
        for (text, mode) in [
            ("Q2XYZ: 14025.0 Q1ABC CW", Mode::Cw),
            ("Q2XYZ: 14250.0 Q1ABC SSB", Mode::Usb),
            ("Q2XYZ: 7150.0 Q1ABC SSB", Mode::Lsb),
            ("Q2XYZ: 5354.0 Q1ABC SSB", Mode::Usb),
            ("Q2XYZ: 7074.0 Q1ABC FT8", Mode::Usb),
            ("Q2XYZ: 145500.0 Q1ABC FM", Mode::Nfm),
        ] {
            assert_eq!(mode_for(&spot(text)), mode, "{text}");
        }
    }

    #[test]
    fn says_everything_once() {
        assert_eq!(
            about(&spot("Q2XYZ: 14200.0 Q1ABC POTA DE-0001")),
            "POTA DE-0001"
        );
        let mut park = spot("Q2XYZ: 14200.0 Q1ABC");
        park.reference = Some((Program::Pota, "DE-0001".into()));
        (park.place, park.level) = ("Made-up Forest".into(), Some(-3));
        assert_eq!(about(&park), "POTA DE-0001, Made-up Forest, -3 dB");
    }

    #[test]
    fn says_how_old_a_spot_is() {
        assert_eq!(age(10.0), "Now");
        assert_eq!(age(150.0), "2 min");
        assert_eq!(age(7200.0), "2 h");
    }
}
