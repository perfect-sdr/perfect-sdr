// SPDX-License-Identifier: MPL-2.0

//! What other programs get of the followed satellite: a line of text, again and again.
//!
//! Programs connect to a port of this computer and read, or get the lines as UDP packets at an address of their own. On
//! Windows old programs can also ask by DDE. Nobody can order anything here, so nothing is ever read from them.

use std::io::{ErrorKind, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use perfect_sdr_dde::{Offer, Server as Dde};
use serde_json::{Value, json};

use super::Part;
use crate::dialogs::Item;
use crate::orbit::SATELLITES;
use crate::sat::tuning::Links;
use crate::station::*;
use crate::words::raw;

pub const SWITCH: &str = "Send satellite data to programs";
pub const FORMAT: &str = "Format of the satellite data";
pub const WHO: &str = "Who gets the satellite data";
pub const PORT: &str = "Port for satellite data";
pub const TARGET: &str = "Send satellite data by UDP to";
pub const RATE: &str = "How often satellite data is sent";
pub const LIVE: &str = "Satellite data now";
pub const DDE: &str = "Satellite data by DDE";
/// The port at the first start.
const USUAL: u16 = 7820;

const PLAIN: &str = "Names and values";
const JSON: &str = "JSON";
const NOVA: &str = "Nova";
const ORBITRON: &str = "Orbitron";
const FORMATS: &[&str] = &[PLAIN, JSON, NOVA, ORBITRON];
const HERE: &str = "This computer";
const NETWORK: &str = "The network";
const RATES: &[&str] = &[
    "Once a second",
    "Twice a second",
    "5 times a second",
    "10 times a second",
];

/// Where old programs look for Nova and for Orbitron.
const OFFERS: &[Offer] = &[
    Offer {
        service: "NFW32",
        topic: "NFW_DATA",
        items: &["NFW_SERVER"],
    },
    Offer {
        service: "Orbitron",
        topic: "Tracking",
        items: &["TrackingData", "TrackingDataEx"],
    },
];

pub const PART: Part = Part {
    help: &[
        (
            SWITCH,
            "Lets other programs on this computer read where the followed satellite is and on which frequencies, for example to turn an antenna or to tune a radio. They connect to the port below and get a line of text again and again. They cannot change anything here.",
        ),
        (
            FORMAT,
            "Names and values is easy to read, such as name=\"ISS\" az=212.8 el=45.1. JSON has the same in the form that most programs know. Nova and Orbitron are the texts of these two programs, for those that were made for them.",
        ),
        (
            WHO,
            "This computer lets only programs here connect. The network lets every device in your network read the data; there is no password.",
        ),
        (
            PORT,
            "The number that the other program needs, together with the address of this computer: localhost if it runs here.",
        ),
        (
            TARGET,
            "Also sends every line as a UDP packet to this address, such as localhost:7821 or 192.168.1.20:7821. Empty for none.",
        ),
        (RATE, "How many lines a second the other programs get."),
        (LIVE, "The line that is sent at the moment."),
        (
            DDE,
            "The way in which old Windows programs talk to each other. For those the app looks like Nova (service NFW32, topic NFW_DATA, item NFW_SERVER) and like Orbitron (service Orbitron, topic Tracking, items TrackingData and TrackingDataEx). The real ones must not run at the same time.",
        ),
    ],
    options: &[(FORMAT, PLAIN), (WHO, HERE), (RATE, RATES[0])],
    switches: &[(SWITCH, false), (DDE, false)],
    texts: &[(PORT, "7820"), (TARGET, "")],
    typed: &[],
    entries: |name| match name {
        FORMAT => Some(FORMATS.to_vec()),
        WHO => Some(vec![HERE, NETWORK]),
        RATE => Some(RATES.to_vec()),
        _ => None,
    },
    settings: || {
        let mut all = vec![
            ("For other programs", Item::Heading),
            (SWITCH, Item::Check),
            (
                "Programs that read",
                Item::State(Station::feed_words, |_| None),
            ),
            (FORMAT, Item::Options),
            (
                LIVE,
                Item::State(|s| raw(s.feed_line()).to_string(), |_| None),
            ),
            (RATE, Item::Options),
            (WHO, Item::Options),
            (PORT, Item::Text("7820")),
            (TARGET, Item::Text("localhost:7821")),
        ];
        if Dde::EXISTS {
            all.push((DDE, Item::Check));
        }
        all
    },
    functions: &[],
    follow: Station::follow_feed,
};

/// Everything that a line can say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub time: f64,
    pub name: String,
    pub number: u64,
    pub azimuth: f64,
    pub elevation: f64,
    /// In km and km/s; the speed is positive while it goes away.
    pub range: f64,
    pub range_rate: f64,
    pub latitude: f64,
    pub longitude: f64,
    pub height: f64,
    /// When it rises next, or rose, and when it sets.
    pub rise: Option<f64>,
    pub set: Option<f64>,
    pub links: Links,
}

fn utc(time: f64) -> String {
    format!("{}T{}Z", date_at(time), clock_at(time))
}

/// One line, without its end. `name="value"` is only in quotes if it is text.
fn plain(r: &Reading) -> String {
    let mut line = format!(
        "name=\"{}\" number={} time={} az={:.1} el={:.1} range_km={:.1} range_rate_km_s={:.4} lat={:.3} lon={:.3} height_km={:.1}",
        r.name.replace('"', "'"),
        r.number,
        utc(r.time),
        r.azimuth,
        r.elevation,
        r.range,
        r.range_rate,
        r.latitude,
        r.longitude,
        r.height,
    );
    for (name, time) in [("rise", r.rise), ("set", r.set)] {
        if let Some(time) = time {
            line += &format!(" {name}={}", utc(time));
        }
    }
    let l = &r.links;
    for (name, hz) in [
        ("down_hz", l.down_hz),
        ("up_hz", l.up_hz),
        ("radio_down_hz", l.radio_down_hz),
        ("radio_up_hz", l.radio_up_hz),
    ] {
        if let Some(hz) = hz {
            line += &format!(" {name}={hz:.0}");
        }
    }
    for (name, mode) in [("down_mode", l.down_mode), ("up_mode", l.up_mode)] {
        if !mode.is_empty() {
            line += &format!(" {name}=\"{mode}\"");
        }
    }
    if let Some(tone) = l.tone {
        line += &format!(" tone_hz={tone:.1}");
    }
    line
}

fn as_json(r: &Reading) -> Value {
    let to = |x: f64, places: i32| {
        let factor = 10f64.powi(places);
        (x * factor).round() / factor
    };
    let hz = |hz: Option<f64>| hz.map(|hz| hz.round() as i64);
    let l = &r.links;
    json!({
        "name": r.name, "number": r.number, "time": utc(r.time),
        "az": to(r.azimuth, 1), "el": to(r.elevation, 1),
        "range_km": to(r.range, 1), "range_rate_km_s": to(r.range_rate, 4),
        "lat": to(r.latitude, 3), "lon": to(r.longitude, 3), "height_km": to(r.height, 1),
        "rise": r.rise.map(utc), "set": r.set.map(utc),
        "down_hz": hz(l.down_hz), "up_hz": hz(l.up_hz),
        "radio_down_hz": hz(l.radio_down_hz), "radio_up_hz": hz(l.radio_up_hz),
        "down_mode": l.down_mode, "up_mode": l.up_mode, "tone_hz": l.tone,
    })
}

/// As described at https://nlsa.com/rotator/dde.html. The name has twelve letters at most there.
fn nova(r: &Reading) -> String {
    let name: String = r.name.chars().take(12).collect();
    let up = if r.elevation > 0.0 { "Y" } else { "N" };
    let (azimuth, elevation, rate) = (r.azimuth, r.elevation, r.range_rate);
    format!("{name} AZ:{azimuth:.1} EL:{elevation:.1} RR:{rate:.10} AH:{up}")
}

/// The name of a mode as Orbitron writes it.
fn orbitron_mode(mode: &str) -> &str {
    match mode {
        "NFM" | "FM" => "FM-N",
        "WFM" => "FM-W",
        other => other,
    }
}

/// The item TrackingData, as described in the file that comes with the example for drivers at www.stoff.pl.
fn orbitron(r: &Reading) -> String {
    orbitron_with(r, &format!("SN{}", r.name.replace(' ', "_")))
}

fn orbitron_with(r: &Reading, name: &str) -> String {
    let l = &r.links;
    let hz = |hz: Option<f64>| hz.unwrap_or(0.0).round();
    let (down, up) = (hz(l.down_hz), hz(l.up_hz));
    let mut line = format!(
        "{name} AZ{:.1} EL{:.1} DN{down:.0} UP{up:.0}",
        r.azimuth, r.elevation
    );
    for (name, mode) in [("DM", l.down_mode), ("UM", l.up_mode)] {
        if !mode.is_empty() {
            line += &format!(" {name}{}", orbitron_mode(mode));
        }
    }
    line
}

/// The item TrackingDataEx, which has more.
fn orbitron_more(r: &Reading) -> String {
    let stamp = |time: f64| {
        let digits = format!("{}{}", date_at(time), clock_at(time));
        digits.replace(['-', ':'], "")
    };
    let first = orbitron_with(r, &format!("SN\"{}\"", r.name.replace('"', "'")));
    format!(
        "{first} RA{:.3} RR{:.3} LO{:.4} LA{:.4} AL{:.3} TU{} TL{}",
        r.range,
        r.range_rate,
        r.longitude,
        r.latitude,
        r.height,
        stamp(r.time),
        stamp(r.time + super::units::ahead(r.time)),
    )
}

/// Where the lines go.
#[derive(Clone, PartialEq, Debug)]
struct Wish {
    port: u16,
    network: bool,
    /// For UDP, or empty.
    target: String,
}

/// How it stands.
#[derive(Clone, Default, PartialEq, Debug)]
struct State {
    /// The port that is open, once it is.
    port: Option<u16>,
    clients: usize,
    problem: Option<String>,
}

/// Sends lines in a thread of its own until it is dropped.
struct Sending {
    wish: Wish,
    lines: Sender<String>,
    state: Arc<Mutex<State>>,
}

/// More programs than this are turned away.
const MOST: usize = 32;
/// After a problem it is tried again.
const AGAIN: Duration = Duration::from_secs(5);

impl Sending {
    fn start(wish: Wish) -> Self {
        let (lines, inbox) = channel();
        let state = Arc::<Mutex<State>>::default();
        let (shared, asked) = (state.clone(), wish.clone());
        let begun = std::thread::Builder::new()
            .name("sdr-feed".into())
            .spawn(move || send(&asked, &inbox, &shared));
        if let Err(e) = begun {
            log::error!(target: "app", "The satellite data has no thread: {e}");
        }
        Self { wish, lines, state }
    }

    fn state(&self) -> State {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.clone()
    }
}

fn listen(wish: &Wish) -> Result<TcpListener, String> {
    let address = match wish.network {
        true => Ipv4Addr::UNSPECIFIED,
        false => Ipv4Addr::LOCALHOST,
    };
    let port = wish.port;
    let listener = TcpListener::bind((address, port)).map_err(|e| match e.kind() {
        ErrorKind::AddrInUse => format!("Port {port} is used by another program"),
        _ => format!("Port {port}: {e}"),
    })?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    Ok(listener)
}

/// Where the packets go, and a socket for them. An address in another network needs one of the same kind.
fn aim(target: &str) -> Result<Option<UdpSocket>, String> {
    if target.is_empty() {
        return Ok(None);
    }
    let wrong = |e: std::io::Error| format!("{target}: {e}");
    let all: Vec<_> = target.to_socket_addrs().map_err(wrong)?.collect();
    // Most programs listen on the older kind of address.
    let to = all.iter().find(|a| a.is_ipv4()).or(all.first());
    let to = to.ok_or(format!("{target} is not known"))?;
    let from = if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let socket = UdpSocket::bind(from).map_err(wrong)?;
    let _ = socket.set_broadcast(true);
    socket.connect(to).map_err(wrong)?;
    Ok(Some(socket))
}

fn send(wish: &Wish, inbox: &Receiver<String>, state: &Mutex<State>) {
    let mut clients: Vec<TcpStream> = Vec::new();
    let (mut listener, mut socket) = (None, None);
    let mut tried: Option<Instant> = None;
    let mut problem = None;
    loop {
        let line = match inbox.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => Some(line),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let missing = listener.is_none() || socket.is_none() && !wish.target.is_empty();
        if missing && tried.is_none_or(|t| t.elapsed() > AGAIN) {
            tried = Some(Instant::now());
            problem = None;
            if listener.is_none() {
                match listen(wish) {
                    Ok(open) => listener = Some(open),
                    Err(e) => problem = Some(e),
                }
            }
            if socket.is_none() {
                match aim(&wish.target) {
                    Ok(open) => socket = open,
                    Err(e) => problem = problem.or(Some(e)),
                }
            }
        }
        while let Some(Ok((client, _))) = listener.as_ref().map(TcpListener::accept) {
            // Nobody may hold up the others. What does not read its lines loses the connection.
            if clients.len() < MOST && client.set_nonblocking(true).is_ok() {
                let _ = client.set_nodelay(true);
                clients.push(client);
            }
        }
        if let Some(line) = line {
            clients.retain_mut(|c| c.write_all(line.as_bytes()).is_ok());
            if let Some(socket) = &socket {
                // Nobody has to be there: then the next packet fails, which means nothing.
                let _ = socket.send(line.as_bytes());
            }
        }
        let port = listener.as_ref().and_then(|l| l.local_addr().ok());
        let now = State {
            port: port.map(|a| a.port()),
            clients: clients.len(),
            problem: problem.clone(),
        };
        *state.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }
}

#[derive(Default)]
pub struct Feed {
    sending: Option<Sending>,
    dde: Option<Result<Dde, String>>,
    /// When the last line was sent, in seconds since 1970.
    sent: f64,
}

#[cfg(test)]
impl Feed {
    /// The next line is due at once. The clock of a test is faster than the real one.
    pub fn hurry(&mut self) {
        self.sent = 0.0;
    }
}

impl Station {
    /// Everything about the followed satellite now, if its place is known.
    pub fn feed_reading(&self) -> Option<Reading> {
        let (index, now) = (self.tracked, now());
        let (at, view) = (self.sky.at(index, now)?, self.sky.view(index, now)?);
        let mut passes = self.sky.passes(now);
        let pass = passes.find(|p| p.satellite == index);
        Some(Reading {
            time: now,
            name: SATELLITES[index].name.into(),
            number: SATELLITES[index].number,
            azimuth: view.azimuth,
            elevation: view.elevation,
            range: view.distance,
            range_rate: view.speed,
            latitude: at.latitude,
            longitude: at.longitude,
            height: at.height,
            rise: pass.map(|p| p.rise),
            set: pass.map(|p| p.set),
            links: self.sat_links(),
        })
    }

    /// The line in the chosen format, or why there is none.
    pub fn feed_line(&self) -> String {
        match self.feed_reading() {
            Some(reading) => match self.option(FORMAT) {
                JSON => as_json(&reading).to_string(),
                NOVA => nova(&reading),
                ORBITRON => orbitron(&reading),
                _ => plain(&reading),
            },
            None => crate::words::t("Nothing: orbit data or your location is missing").into(),
        }
    }

    fn feed_wish(&self) -> Result<Wish, String> {
        let port = match self.text(PORT).trim() {
            "" => Ok(USUAL),
            text => text.parse::<u16>().ok().filter(|p| *p > 0).ok_or(text),
        };
        Ok(Wish {
            port: port.map_err(|text| format!("\"{text}\" is no port"))?,
            network: self.option(WHO) == NETWORK,
            target: self.text(TARGET).trim().into(),
        })
    }

    /// Opens and closes what the switches say, and sends the next line.
    fn follow_feed(&mut self, now: f64) {
        let typing = self.editing.is_some_and(|f| [PORT, TARGET].contains(&f));
        let wish = self.feed_wish().ok().filter(|_| self.is_on(SWITCH));
        let feed = &mut self.sat.feed;
        if !typing && feed.sending.as_ref().map(|s| &s.wish) != wish.as_ref() {
            // The old one goes first, because it may have the same port.
            feed.sending = None;
            feed.sending = wish.map(Sending::start);
        }
        let dde = Dde::EXISTS && self.is_on(DDE);
        let feed = &mut self.sat.feed;
        if feed.dde.is_some() != dde {
            feed.dde = dde.then(|| Dde::start(OFFERS));
        }
        if feed.sending.is_none() && feed.dde.is_none() {
            return;
        }
        let pause = match self.option(RATE) {
            "Twice a second" => 0.5,
            "5 times a second" => 0.2,
            "10 times a second" => 0.1,
            _ => 1.0,
        };
        // The clock can be set back.
        if (0.0..pause - 0.01).contains(&(now - self.sat.feed.sent)) {
            return;
        }
        self.sat.feed.sent = now;
        let Some(reading) = self.feed_reading() else {
            if let Some(Ok(dde)) = &self.sat.feed.dde {
                let items = OFFERS.iter().flat_map(|o| o.items);
                items.for_each(|item| dde.set(item, ""));
            }
            return;
        };
        if let Some(sending) = &self.sat.feed.sending {
            let _ = sending.lines.send(self.feed_line() + "\r\n");
        }
        if let Some(Ok(dde)) = &self.sat.feed.dde {
            dde.set("NFW_SERVER", &nova(&reading));
            dde.set("TrackingData", &orbitron(&reading));
            dde.set("TrackingDataEx", &orbitron_more(&reading));
        }
    }

    /// Who reads, or what is wrong, in words.
    pub fn feed_words(&self) -> String {
        let dde = match &self.sat.feed.dde {
            Some(Err(problem)) => return problem.clone(),
            Some(Ok(dde)) => dde.clients(),
            None => 0,
        };
        if !self.is_on(SWITCH) && dde == 0 {
            return "Off".into();
        }
        if self.is_on(SWITCH)
            && let Err(problem) = self.feed_wish()
        {
            return problem;
        }
        let state = self.sat.feed.sending.as_ref().map(Sending::state);
        let state = state.unwrap_or_default();
        match (state.problem, state.clients + dde) {
            (Some(problem), _) => problem,
            (_, 0) => "None at the moment".into(),
            (_, 1) => "1 program reads".into(),
            (_, n) => format!("{n} programs read"),
        }
    }

    /// For other programs that ask how it stands.
    pub fn feed_state(&self) -> Value {
        let state = self.sat.feed.sending.as_ref().map(Sending::state);
        let state = state.unwrap_or_default();
        let dde = self.sat.feed.dde.as_ref();
        json!({
            "on": self.is_on(SWITCH), "port": state.port, "programs": state.clients,
            "udp_to": self.text(TARGET), "format": self.option(FORMAT), "for": self.option(WHO), "rate": self.option(RATE),
            "problem": self.feed_wish().err().or(state.problem),
            "dde_possible": Dde::EXISTS, "dde_on": self.is_on(DDE),
            "dde_programs": dde.and_then(|d| Some(d.as_ref().ok()?.clients())),
            "line": self.feed_line(), "reading": self.feed_reading().as_ref().map(as_json),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};

    use super::*;

    fn reading() -> Reading {
        Reading {
            time: 1_798_115_696.0,
            name: "AO 7".into(),
            number: 7530,
            azimuth: 212.84,
            elevation: -51.77,
            range: 9821.3,
            range_rate: -1.439_699_689_5,
            latitude: -12.34567,
            longitude: 98.7654,
            height: 1450.0,
            rise: Some(1_798_116_000.0),
            set: Some(1_798_117_000.0),
            links: Links {
                down_hz: Some(145_898_299.4),
                up_hz: Some(435_255_072.6),
                radio_down_hz: Some(145_898_299.4),
                radio_up_hz: Some(435_255_072.6),
                down_mode: "NFM",
                up_mode: "LSB",
                tone: Some(67.0),
            },
        }
    }

    #[test]
    fn writes_every_format() {
        let r = reading();
        assert_eq!(nova(&r), "AO 7 AZ:212.8 EL:-51.8 RR:-1.4396996895 AH:N");
        assert_eq!(
            orbitron(&r),
            "SNAO_7 AZ212.8 EL-51.8 DN145898299 UP435255073 DMFM-N UMLSB"
        );
        let more = orbitron_more(&r);
        let start = "SN\"AO 7\" AZ212.8 EL-51.8 DN145898299 UP435255073 DMFM-N UMLSB RA9821.300 RR-1.440 \
            LO98.7654 LA-12.3457 AL1450.000 TU20261224123456 TL2026122";
        assert!(more.starts_with(start), "{more}");
        assert_eq!(
            plain(&r),
            "name=\"AO 7\" number=7530 time=2026-12-24T12:34:56Z az=212.8 el=-51.8 range_km=9821.3 \
             range_rate_km_s=-1.4397 lat=-12.346 lon=98.765 height_km=1450.0 rise=2026-12-24T12:40:00Z \
             set=2026-12-24T12:56:40Z down_hz=145898299 up_hz=435255073 radio_down_hz=145898299 \
             radio_up_hz=435255073 down_mode=\"NFM\" up_mode=\"LSB\" tone_hz=67.0"
        );
        let json = as_json(&r);
        assert_eq!(
            (&json["az"], &json["up_hz"]),
            (&json!(212.8), &json!(435_255_073))
        );
        // Without frequencies the old format still has its fields.
        let bare = Reading {
            links: Links::default(),
            elevation: 3.0,
            ..r
        };
        assert_eq!(orbitron(&bare), "SNAO_7 AZ212.8 EL3.0 DN0 UP0");
        assert!(nova(&bare).ends_with("AH:Y") && !plain(&bare).contains("hz"));
    }

    /// Sends the same line until this is true, but not for ever.
    fn until(sending: &Sending, line: &str, mut done: impl FnMut(&State) -> bool) {
        for _ in 0..1000 {
            sending.lines.send(line.into()).unwrap();
            std::thread::sleep(Duration::from_millis(10));
            if done(&sending.state()) {
                return;
            }
        }
        panic!("{:?}", sending.state());
    }

    #[test]
    fn several_programs_read() {
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        udp.set_nonblocking(true).unwrap();
        let sending = Sending::start(Wish {
            port: 0,
            network: false,
            target: udp.local_addr().unwrap().to_string(),
        });
        until(&sending, "x\r\n", |s| s.port.is_some());
        let port = sending.state().port.unwrap();
        let mut clients = [0; 3].map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap());
        until(&sending, "hello\r\n", |s| s.clients == 3);
        for client in &mut clients {
            let mut line = String::new();
            BufReader::new(client).read_line(&mut line).unwrap();
            assert_eq!(line, "hello\r\n");
        }
        let mut packet = [0; 100];
        let length = udp.recv(&mut packet).unwrap();
        assert_eq!(&packet[..length], b"x\r\n");
        // One leaves, the others stay.
        let [first, _second, _third] = clients;
        drop(first);
        until(&sending, "hello\r\n", |s| s.clients == 2);
        // The port is taken, and free again when the feed ends.
        let wish = Wish {
            port,
            ..sending.wish.clone()
        };
        assert!(listen(&wish).unwrap_err().contains("another program"));
        drop(sending);
        let mut free = false;
        for _ in 0..200 {
            free = free || listen(&wish).is_ok();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(free);
    }
}
