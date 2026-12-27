// SPDX-License-Identifier: MPL-2.0

//! Who is on the air where: collects the spots of a DX cluster, POTA and PSK Reporter, rings for wanted stations and
//! tunes to them. What the services send is read in the crate `perfect_sdr_cluster`.
//!
//! Nothing is asked or connected before somebody turns it on, because a cluster gets the callsign, and PSK Reporter the
//! callsign or the first four letters of the locator.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver as Answer, TryRecvError, channel};

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, Pixels, ScrollEvent, Stateful,
    SystemNotification, TextAlign, canvas, div, px, rgb,
};
use perfect_sdr_cluster::{
    Alarm, BANDS, Filter, Kind, Login, Node, Program, Source as From, Spot, Spots, State, band_at,
    web,
};
use perfect_sdr_entity::Status;
use perfect_sdr_orbit::Location;

use crate::choice::At;
use crate::draw::drawing;
use crate::orbit_data;
use crate::ribbon::{Action::*, Entry};
use crate::scope::Flag;
use crate::screen::mhz;
use crate::station::*;
use crate::tablet::quick_log;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

pub const SWITCH: &str = "DX cluster";
pub const SKIMMERS: &str = "Skimmer spots";
pub const POTA: &str = "POTA spots";
pub const ON_SCOPE: &str = "Spots on the waterfall";
pub const REPORTER: &str = "PSK Reporter";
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
const KINDS: [(&str, Kind); 4] = [
    ("CW", Kind::Morse),
    ("Voice", Kind::Voice),
    ("FT8, FT4", Kind::Ft),
    ("Other data", Kind::Data),
];
const WORTHS: [(&str, Worked); 3] = [
    ("New countries", Worked::Country),
    ("New countries, bands, modes", Worked::Mode),
    ("Not in the log", Worked::New),
];
const AGES: [(&str, f64); 4] = [
    ("15 min", 900.0),
    ("30 min", 1800.0),
    ("1 h", 3600.0),
    ("2 h", 7200.0),
];

/// So many spots have a line in the list, and a name on the waterfall.
pub const LISTED: usize = 300;
const FLAGS: usize = 200;
/// More alarms at a time are told together.
const SEVERAL: usize = 3;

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
        AGE => AGES.map(|a| a.0).to_vec(),
        _ => return None,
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

pub struct Cluster {
    node: Option<Node>,
    pub spots: Spots,
    pota: Question,
    reporter: Question,
    /// Where POTA and PSK Reporter are asked. Tests have their own.
    pub servers: [String; 2],
    /// What a spot has written into the line of the logbook.
    filled: String,
    /// The band on the map and the part of it that is shown, from and to in Hz.
    part: Option<(usize, f64, f64)>,
    /// Every alarm so far. On the screen another message can take its place at once.
    #[cfg(test)]
    pub rung: Vec<String>,
    /// Where the map was drawn last.
    place: Rc<Cell<Bounds<Pixels>>>,
}

impl Default for Cluster {
    fn default() -> Self {
        Self {
            node: None,
            spots: Spots::default(),
            pota: Question::default(),
            reporter: Question::default(),
            servers: [web::POTA.into(), web::REPORTER.into()],
            filled: String::new(),
            part: None,
            #[cfg(test)]
            rung: Vec::new(),
            place: Rc::default(),
        }
    }
}

#[cfg(test)]
impl Cluster {
    pub fn map_bounds(&self) -> Bounds<Pixels> {
        self.place.get()
    }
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
    parts.extend(spot.level.map(|l| format!("{l} dB")));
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

/// Moves lines that want to stand at these heights apart, so that none covers another. The heights are sorted.
fn apart(wanted: &[f32], gap: f32, height: f32) -> Vec<f32> {
    let mut all: Vec<f32> = Vec::with_capacity(wanted.len());
    for y in wanted {
        let least = all.last().map_or(gap / 2.0, |last| last + gap);
        all.push(y.max(least));
    }
    let mut most = height - gap / 2.0;
    for y in all.iter_mut().rev() {
        *y = y.min(most);
        most = *y - gap;
    }
    all
}

/// A distance for the lines of a scale of which about `count` fit.
fn step_for(span: f64, count: f64) -> f64 {
    let least = span / count.max(1.0);
    let ten = 10f64.powf(least.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0].map(|n| n * ten);
    steps
        .into_iter()
        .find(|s| *s >= least)
        .unwrap_or(10.0 * ten)
}

impl Station {
    /// Collects what came in, and asks again when it is time.
    pub fn follow_cluster(&mut self) {
        if !self.ticks.is_multiple_of(10) {
            return;
        }
        let now = now();
        self.follow_node();
        let alarm = Alarm::read(self.text(ALARM));
        let mut news: Vec<Spot> = Vec::new();
        let mut arrived = Vec::new();
        if let Some(node) = &self.cluster.node {
            arrived = node.take_spots();
            // Some nodes send them without being asked.
            if !self.is_on(SKIMMERS) {
                arrived.retain(|s| s.source != From::Skimmer);
            }
        }
        arrived.extend(self.follow_pota(now));
        arrived.extend(self.follow_reporter(now));
        for spot in arrived {
            let country = self.new_country(&spot);
            let spots = &mut self.cluster.spots;
            if spots.add_wanted(spot.clone(), &alarm, country.as_deref(), now) {
                news.push(spot);
            }
        }
        self.cluster.spots.forget(now);
        self.ring(&news);
    }

    fn follow_node(&mut self) {
        let call = self.text("Callsign").trim().to_uppercase();
        if !self.is_on(SWITCH) || call.is_empty() {
            self.cluster.node = None;
            return;
        }
        // Not with every letter that is typed.
        if self.editing.is_some() && self.cluster.node.is_some() {
            return;
        }
        let skimmers = match self.is_on(SKIMMERS) {
            true => "set/skimmer",
            false => "unset/skimmer",
        };
        let own = self.text(COMMANDS).split(';').map(str::trim);
        let commands = std::iter::once(skimmers).chain(own.filter(|c| !c.is_empty()));
        let address = match self.text(ADDRESS).trim() {
            // Tests reach only this computer.
            other if cfg!(test) && !other.starts_with("127.0.0.1") => "127.0.0.1:1",
            address => address,
        };
        let login = Login {
            address: address.into(),
            call,
            commands: commands.map(Into::into).collect(),
        };
        if self
            .cluster
            .node
            .as_ref()
            .is_none_or(|n| *n.login() != login)
        {
            self.cluster.node = Some(Node::start(login));
        }
    }

    fn follow_pota(&mut self, now: f64) -> Vec<Spot> {
        let wanted = self.is_on(POTA);
        let pota = &mut self.cluster.pota;
        if wanted && pota.answer.is_none() && now >= pota.next {
            pota.ask(
                web::pota_address(&self.cluster.servers[0]),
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
        let server = &self.cluster.servers[1];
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

    /// Tells about stations somebody waits for.
    fn ring(&mut self, news: &[Spot]) {
        let title = |s: &Spot| format!("{} on {}", s.call, s.band_name());
        let mut told: Vec<(String, String)> = Vec::new();
        if news.len() > SEVERAL {
            let calls: Vec<_> = news.iter().map(|s| s.call.as_str()).take(12).collect();
            told.push((format!("{} wanted stations", news.len()), calls.join(", ")));
        } else {
            told.extend(news.iter().map(|s| {
                let mut text = format!("{} MHz {}", mhz(s.frequency), s.mode);
                let country = self.spot_country(s);
                if !country.is_empty() {
                    text += &format!(", {country}");
                }
                if let Some((_, reference)) = &s.reference {
                    text += &format!(", {reference}");
                }
                (
                    title(s),
                    format!("{}, heard by {}", text.trim_end(), s.spotter),
                )
            }));
        }
        for (title, text) in told {
            #[cfg(test)]
            self.cluster.rung.push(format!("{title}. {text}"));
            self.say(format!("{title}. {text}"));
            self.watch.news.push(SystemNotification {
                tag: format!("spot {title}").into(),
                title: title.into(),
                body: text.into(),
                actions: Vec::new(),
            });
        }
    }

    pub fn worked(&self, spot: &Spot) -> Worked {
        let is = self.standing(&spot.call, spot.frequency, &spot.mode);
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

    /// The country, if the alarm for new ones is on and this is one. With an empty logbook every country would be.
    fn new_country(&self, spot: &Spot) -> Option<String> {
        let rings = self.is_on(COUNTRIES)
            && !self.award_log().contacts.is_empty()
            && self.worked(spot) == Worked::Country;
        rings.then(|| self.spot_country(spot))
    }

    // What is shown

    /// The band the receiver of the Listen screen is on.
    fn received_band(&self) -> Option<usize> {
        self.seen_at(At::On(Screen::Receive), |s| {
            band_at(s.on_air(s.receiver()?))
        })
    }

    /// What was chosen on the screen, but for the band.
    fn spot_filter(&self) -> Filter {
        let chosen = |name| self.option(name);
        Filter {
            band: None,
            kind: KINDS.iter().find(|k| k.0 == chosen(MODE)).map(|k| k.1),
            source: From::ALL.into_iter().find(|s| s.label() == chosen(SOURCE)),
            program: Program::ALL
                .into_iter()
                .find(|p| p.label() == chosen(PROGRAM)),
            age: AGES.iter().find(|a| a.0 == chosen(AGE)).map(|a| a.1),
            // The country is not in the spot, see below.
            text: String::new(),
        }
    }

    /// Whether a spot fits the filter and what else was chosen.
    fn is_shown(&self, spot: &Spot, filter: &Filter, now: f64) -> bool {
        if !filter.fits(spot, now) {
            return false;
        }
        let least = WORTHS.iter().find(|w| w.0 == self.option(WORTH));
        if least.is_some_and(|w| self.worked(spot) > w.1) {
            return false;
        }
        let text = self.text(FIND).trim();
        if text.is_empty() {
            return true;
        }
        let found = Filter {
            text: text.into(),
            ..Filter::default()
        };
        found.fits(spot, now)
            || self
                .spot_country(spot)
                .to_uppercase()
                .contains(&text.to_uppercase())
    }

    /// The spots for the list, the newest first.
    pub fn shown_spots(&self) -> Vec<&Spot> {
        let now = now();
        let mut filter = self.spot_filter();
        filter.band = match self.option(BAND) {
            RECEIVED => self.received_band(),
            name => BANDS.iter().position(|b| b.name == name),
        };
        self.cluster
            .spots
            .iter()
            .filter(|s| self.is_shown(s, &filter, now))
            .collect()
    }

    /// The band on the map: the chosen one, or that of the receiver.
    pub fn mapped_band(&self) -> usize {
        let chosen = BANDS.iter().position(|b| b.name == self.option(BAND));
        let usual = || BANDS.iter().position(|b| b.name == "20 m").unwrap_or(0);
        chosen
            .or_else(|| self.received_band())
            .unwrap_or_else(usual)
    }

    /// The part of the band on the map, from and to in Hz.
    fn mapped_part(&self) -> (f64, f64) {
        let band = self.mapped_band();
        match self.cluster.part {
            Some((of, low, high)) if of == band => (low, high),
            _ => (BANDS[band].low, BANDS[band].high),
        }
    }

    /// Shows less or more of the band. This place stays where it is, 0 at the lower end and 1 at the upper one.
    pub fn zoom_map(&mut self, place: f64, factor: f64) {
        let band = self.mapped_band();
        let (least, most) = (BANDS[band].low, BANDS[band].high);
        let (low, high) = self.mapped_part();
        let span = ((high - low) * factor).clamp(5e3_f64.min(most - least), most - least);
        let still = low + (high - low) * place;
        let low = (still - span * place).clamp(least, most - span);
        self.cluster.part = (span < most - least).then_some((band, low, low + span));
    }

    /// The names on the waterfall of a radio that shows this part of the band.
    pub fn flags(&self, center: f64, span: f64) -> Vec<Flag> {
        if !self.is_on(ON_SCOPE) || self.cluster.spots.is_empty() {
            return Vec::new();
        }
        let (now, filter) = (now(), self.spot_filter());
        let near = |s: &&Spot| (self.at_radio(s.frequency) - center).abs() < span / 2.0;
        let shown = self
            .cluster
            .spots
            .iter()
            .filter(near)
            .filter(|s| self.is_shown(s, &filter, now));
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
        match self.cluster.node.as_ref().map(Node::state) {
            None if self.text("Callsign").trim().is_empty() => {
                ("Your callsign is missing in the settings".into(), true)
            }
            None | Some(State::Connecting) => ("Connecting".into(), false),
            Some(State::SigningIn) => ("Signing in".into(), false),
            Some(State::Connected) => ("Connected".into(), false),
            Some(State::Waiting(why)) => (format!("Tries again soon: {why}"), true),
            Some(State::Refused(why)) => (why, true),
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
            .node
            .as_ref()
            .map(Node::lines)
            .unwrap_or_default()
    }

    /// What can be done so that something is listed.
    pub fn why_no_spots(&self) -> &'static str {
        let on = self.is_on(SWITCH) || self.is_on(POTA) || self.option(REPORTER) == AROUND;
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
        let name = format!("{} on {} MHz", spot.call, mhz(hz));
        if self.receiver().is_none() && self.radios.is_empty() {
            return self.say(format!("{name}. No radio is connected"));
        }
        if self.receiver().is_some() && !self.reaches(arrives) {
            // The contact may be made with another radio.
            return self.say(format!("{name}. This radio does not reach it"));
        }
        self.jump_with(hz, mode);
        self.say(format!("{name}, {}", mode.label()));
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

    /// Tells the others on the cluster about a station.
    pub fn send_spot(
        &mut self,
        hz: Option<f64>,
        call: &str,
        comment: &str,
    ) -> Result<String, String> {
        let node = self.cluster.node.as_ref().ok_or("The DX cluster is off")?;
        let tuned = self.seen_at(At::On(Screen::Receive), |s| Some(s.on_air(s.receiver()?)));
        let hz = hz
            .or(tuned)
            .ok_or("There is no receiver whose frequency could be sent")?;
        node.spot(hz, call, comment)?;
        Ok(format!(
            "Spot sent: {} on {} MHz",
            call.trim().to_uppercase(),
            mhz(hz)
        ))
    }

    /// Sends what was typed.
    pub fn send_typed_spot(&mut self) {
        let (call, comment) = (self.text(CALL).to_string(), self.text(COMMENT).to_string());
        match self.send_spot(None, &call, &comment) {
            Ok(done) => {
                self.texts.insert(CALL, String::new());
                self.texts.insert(COMMENT, String::new());
                self.say(done);
            }
            Err(e) => self.say(e),
        }
    }

    pub fn send_cluster_line(&mut self, line: &str) -> Result<(), String> {
        let node = self.cluster.node.as_ref().ok_or("The DX cluster is off")?;
        node.send(line)
    }

    pub fn send_typed_line(&mut self) {
        let line = self.text(LINE).to_string();
        match self.send_cluster_line(&line) {
            Ok(()) => _ = self.texts.insert(LINE, String::new()),
            Err(e) => self.say(e),
        }
    }

    /// The functions of this screen, for Ctrl+K.
    pub fn spots_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let sources: Vec<Entry> = vec![
            ("Cluster", "tx", SWITCH, Switch(SWITCH)),
            ("Skimmers", "key", SKIMMERS, Switch(SKIMMERS)),
            ("POTA", "map", POTA, Switch(POTA)),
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
        ];
        vec![
            self.pictures("Sources of spots", sources, cx),
            self.pictures("Spots", deeds, cx),
        ]
    }

    // The band map

    /// One band as a scale from top to bottom, with the callsigns beside it.
    pub fn band_map(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let gap = tap(20.0);
        let bounds = self.cluster.place.get();
        let height = f32::from(bounds.size.height).max(gap);
        let band = self.mapped_band();
        let (low, high) = self.mapped_part();
        let y_of = move |hz: f64| ((hz - low) / (high - low)) as f32 * height;
        let (now, mut filter) = (now(), self.spot_filter());
        filter.band = Some(band);
        // The newest ones get the places that there are.
        let mut spots: Vec<&Spot> = Vec::new();
        let shown = |s: &&Spot| self.is_shown(s, &filter, now);
        for spot in self.cluster.spots.iter().filter(shown) {
            let inside = (low..=high).contains(&spot.frequency);
            if inside && !spots.iter().any(|s| s.call == spot.call) {
                spots.push(spot);
            }
        }
        spots.truncate((height / gap) as usize);
        spots.sort_by(|a, b| a.frequency.total_cmp(&b.frequency));
        let wanted: Vec<f32> = spots.iter().map(|s| y_of(s.frequency)).collect();
        let places = apart(&wanted, gap, height);
        let lines: Vec<(f32, f32, u32)> = spots
            .iter()
            .zip(wanted.iter().zip(&places))
            .map(|(s, (from, to))| (*from, *to, self.worked(s).color()))
            .collect();
        let tuned = self.seen_at(At::On(Screen::Receive), |s| Some(s.on_air(s.receiver()?)));
        let tuned = tuned.filter(|hz| (low..=high).contains(hz)).map(y_of);
        let color = self.seen_at(At::On(Screen::Receive), |s| s.current().map(Radio::color));
        let step = step_for(high - low, f64::from(height) / 46.0);
        let decimals = if step < 1e3 { 4 } else { 3 };
        let ticks: Vec<(f32, String)> = ((low / step).ceil() as i64..=(high / step).floor() as i64)
            .map(|n| n as f64 * step)
            .map(|hz| (y_of(hz), format!("{:.decimals$}", hz / 1e6)))
            .collect();
        let scale = letters(56.0);
        let start = scale + 26.0;
        let place = self.cluster.place.clone();
        let picture = drawing(1.0, move |b| {
            let unit = 1.0 / b.size.0;
            let x = |pixels: f32| pixels * unit;
            b.rect(x(scale), 0.0, unit, b.size.1 * unit, rgb(hue().mark));
            for (y, text) in &ticks {
                b.rect(x(scale - 5.0), y * unit, x(5.0), unit, rgb(hue().mark));
                // The first and last number would be cut off.
                if *y > 6.0 && *y < b.size.1 - 6.0 {
                    let at = (x(scale - 8.0), (y + 4.0) * unit);
                    b.text(text, at, small(), TextAlign::Right, hue().text_dim, None);
                }
            }
            for (from, to, color) in &lines {
                let points = [
                    (x(scale), from * unit),
                    (x(scale + 8.0), from * unit),
                    (x(start - 3.0), to * unit),
                ];
                b.shape(&points, Some(1.0), rgb(*color));
            }
            if let Some(y) = tuned {
                let color = rgb(color.unwrap_or(hue().text_strong));
                b.rect(x(scale - 5.0), (y - 1.0) * unit, x(16.0), 3.0 * unit, color);
            }
        });
        let labels: Vec<_> = spots
            .iter()
            .zip(places)
            .map(|(spot, y)| {
                let taken = (*spot).clone();
                row()
                    .id(gpui::SharedString::from(format!(
                        "{} {}",
                        spot.call, spot.frequency
                    )))
                    .absolute()
                    .top(px(y - gap / 2.0))
                    .left(px(start))
                    .right_0()
                    .h(px(gap))
                    .px(px(4.0))
                    .gap(px(6.0))
                    .rounded(px(4.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(hue().button)))
                    .child(
                        bold(spot.call.clone())
                            .flex_none()
                            .text_color(rgb(self.worked(spot).color())),
                    )
                    .child(dim(spot.mode.clone()).text_size(px(small())))
                    .on_click(Self::act(cx, move |s| s.hear_spot(&taken)))
            })
            .collect();
        div()
            .id("band map")
            .picture("Band map")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .cursor_pointer()
            .child(
                canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(div().absolute().size_full().child(picture))
            .children(labels)
            .on_click(cx.listener(|s, event: &ClickEvent, _, cx| {
                let place = s.map_place(event.position().y);
                let (low, high) = s.mapped_part();
                // Nobody hits a single Hz.
                let hz = ((low + (high - low) * place) / 100.0).round() * 100.0;
                s.at(At::On(Screen::Receive), |s| {
                    match s.reaches(s.at_radio(hz)) {
                        true => s.jump(hz),
                        false => s.say(format!("This radio does not reach {} MHz", mhz(hz))),
                    }
                });
                cx.notify();
            }))
            .on_scroll(cx.listener(|s, event: &ScrollEvent, _, cx| {
                let steps = s.scroll_steps(&event.delta);
                if steps != 0.0 {
                    s.zoom_map(s.map_place(event.position.y), 0.8f64.powf(steps));
                    cx.notify();
                }
            }))
    }

    /// 0 at the upper end of the map and 1 at the lower one.
    fn map_place(&self, y: Pixels) -> f64 {
        let bounds = self.cluster.place.get();
        let height = f32::from(bounds.size.height).max(1.0);
        f64::from(f32::from(y - bounds.origin.y) / height).clamp(0.0, 1.0)
    }

    /// Name of the band and buttons to see less or more of it.
    pub fn band_map_head(&self, cx: &mut Context<Self>) -> Div {
        let whole = self.cluster.part.is_none_or(|p| p.0 != self.mapped_band());
        row()
            .flex_none()
            .gap(px(4.0))
            .whitespace_nowrap()
            .child(
                self.label(BANDS[self.mapped_band()].name, "Band map", cx)
                    .flex_1()
                    .font_weight(BOLD),
            )
            .child(
                button("map closer", "+", false)
                    .named("Zoom in")
                    .on_click(Self::act(cx, |s| s.zoom_map(0.5, 0.5))),
            )
            .child(
                button("map wider", "\u{2212}", false)
                    .named("Zoom out")
                    .on_click(Self::act(cx, |s| s.zoom_map(0.5, 2.0))),
            )
            .child(
                button("map whole", "Whole", whole)
                    .on_click(Self::act(cx, |s| s.cluster.part = None)),
            )
    }

    /// The map with its head, for its own window and for a phone.
    pub fn band_map_box(&self, cx: &mut Context<Self>) -> AnyElement {
        column()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(10.0))
            .gap(px(8.0))
            .child(self.band_map_head(cx))
            .child(self.band_map(cx))
            .into_any_element()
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
    fn callsigns_do_not_cover_each_other() {
        assert_eq!(apart(&[50.0, 52.0, 54.0], 10.0, 200.0), [50.0, 60.0, 70.0]);
        // At the lower end they move up.
        assert_eq!(
            apart(&[190.0, 199.0, 200.0], 10.0, 200.0),
            [175.0, 185.0, 195.0]
        );
        assert_eq!(apart(&[0.0], 10.0, 200.0), [5.0]);
        assert!(apart(&[], 10.0, 200.0).is_empty());
    }

    #[test]
    fn a_scale_has_round_numbers() {
        assert_eq!(step_for(350e3, 10.0), 50e3);
        assert_eq!(step_for(10e3, 10.0), 1e3);
        assert_eq!(step_for(60e6, 20.0), 5e6);
    }

    #[test]
    fn says_how_old_a_spot_is() {
        assert_eq!(age(10.0), "Now");
        assert_eq!(age(150.0), "2 min");
        assert_eq!(age(7200.0), "2 h");
    }
}
