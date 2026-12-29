// SPDX-License-Identifier: MPL-2.0

//! Answers browsers: the files of the page, what the station says about itself, and one WebSocket for each listener.

use std::collections::HashMap;
use std::convert::Infallible;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{self, HeaderValue};
use hyper::service::service_fn;
use hyper::upgrade::Upgraded;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};
use tokio::time::{Instant, timeout};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message};

use super::certificate::Certificate;
use super::choice::Choices;
use super::crowd::POSTS;
use super::crowd::{Crowd, Visitor, WAITING, Wish};
use super::decodes::{Decodes, Posts, frequencies, point};
use super::domain::{Keeper, is_cloudflare};
use super::guard::{Guard, Ticket, Why, home};
use super::labels;
use super::morse::{self, Telegraph};
use super::peek::Peek;
use super::settings::{ANY, Band, Public};
use super::shifts::{self, Shifts};
use super::stations::Stations;
use crate::{VERSION, config, lock};

/// Connections beside those of the listeners: browsers that fetch the page.
const OTHERS: usize = 64;
/// Connections from one address. A browser has six for a page.
const EACH: usize = 24;
/// A browser that says nothing for so long is gone, or never was one.
const SILENCE: Duration = Duration::from_secs(45);
const PING: Duration = Duration::from_secs(15);
/// Between two looks at whose time is over.
const LOOK: Duration = Duration::from_secs(5);
/// A message has to be gone in this time.
const SLOW: Duration = Duration::from_secs(10);
/// A browser has to say its first word in this time.
const FIRST: Duration = Duration::from_secs(10);
/// Longest message to the owner, in bytes.
const LETTER: usize = 16 * 1024;
/// So much more of a body is read away. If a connection ends before everything was read, the other side may lose the answer.
const READ_AWAY: usize = 1 << 20;
/// Longest message from a browser.
const LONGEST: usize = 4096;

/// The files, each with its type.
const FILES: [(&str, &str, &str); 16] = [
    (
        "/page.css",
        "text/css; charset=utf-8",
        include_str!("page/page.css"),
    ),
    ("/page.js", SCRIPT, include_str!("page/page.js")),
    ("/sound.js", SCRIPT, include_str!("page/sound.js")),
    ("/waterfall.js", SCRIPT, include_str!("page/waterfall.js")),
    ("/shared.js", SCRIPT, include_str!("page/shared.js")),
    (
        "/widget.css",
        "text/css; charset=utf-8",
        include_str!("page/widget.css"),
    ),
    ("/widget.js", SCRIPT, include_str!("page/widget.js")),
    (
        "/widget-page.js",
        SCRIPT,
        include_str!("page/widget-page.js"),
    ),
    ("/widgets.js", SCRIPT, include_str!("page/widgets.js")),
    ("/map.js", SCRIPT, include_str!("page/map.js")),
    ("/stations.js", SCRIPT, include_str!("page/stations.js")),
    (
        "/land.txt",
        "text/plain; charset=utf-8",
        include_str!("../../../desktop/assets/land.txt"),
    ),
    ("/words.js", SCRIPT, include_str!("page/words.js")),
    ("/more-words.js", SCRIPT, include_str!("page/more-words.js")),
    (
        "/stations.css",
        "text/css; charset=utf-8",
        include_str!("page/stations.css"),
    ),
    (
        "/icon.svg",
        "image/svg+xml",
        include_str!("../../../desktop/assets/icon/perfect-sdr-small.svg"),
    ),
];
/// Where the certificate office looks.
const PROOF: &str = "/.well-known/acme-challenge/";
/// First byte of an encrypted connection.
const HANDSHAKE: u8 = 0x16;
const SCRIPT: &str = "text/javascript; charset=utf-8";
const INDEX: &str = include_str!("page/index.html");

/// The color of buttons and links.
const USUAL: &str = "#e6c63c";

/// So long the names of frequencies count.
const FRESH: Duration = Duration::from_secs(30);
/// Largest logo and largest file with names in bytes.
const LARGEST: u64 = 1 << 20;

const HTML: &str = "text/html; charset=utf-8";
const WIDGET: &str = include_str!("page/widget.html");
const MAKER: &str = include_str!("page/widgets.html");
const MANY: &str = include_str!("page/stations.html");
/// Only the page itself shows it in a frame.
const FRAMES: &str = "'self'";

type Answer = Response<Full<Bytes>>;

/// Runs in a thread of its own until it is dropped.
pub struct Server {
    address: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
    doors: Vec<Mutex<Option<Receiver<Visitor>>>>,
    shared: Arc<Shared>,
}

struct Shared {
    public: Public,
    index: String,
    /// The page of the small widgets, and the one that makes the lines for other websites.
    widget: String,
    maker: String,
    /// All stations of a club at once.
    many: String,
    bands: Vec<(Sender<Visitor>, Arc<AtomicUsize>, Arc<Peek>)>,
    /// What the station has read in each band.
    decodes: Vec<Arc<Decodes>>,
    guard: Arc<Guard>,
    /// The picture of the station, and what kind it is.
    logo: Option<(&'static str, Bytes)>,
    /// Where the names of frequencies are, when they were read the last time, and what visitors may know.
    names: Option<PathBuf>,
    labels: Mutex<Option<(Instant, Bytes)>>,
    keeper: Option<Keeper>,
    stations: Option<Stations>,
    certificate: Option<Arc<Certificate>>,
    connected: Mutex<HashMap<IpAddr, usize>>,
    /// The bands that visitors have chosen.
    choices: Arc<Choices>,
}

impl Server {
    /// `file` is where it remembers whom the owner has blocked. The certificate gets a file beside it.
    pub fn start(public: Public, file: Option<PathBuf>) -> Result<Self, String> {
        let failed = |e: io::Error| {
            let port = public.port;
            format!("The port {port} for the public page cannot be used: {e}")
        };
        let listener = bind(&public).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let address = listener.local_addr().map_err(failed)?;
        let (bands, doors) = (public.bands.iter())
            .map(|_| {
                let (door, inbox) = channel();
                (
                    (door, Arc::default(), Arc::default()),
                    Mutex::new(Some(inbox)),
                )
            })
            .unzip();
        let domain = public.domain.clone();
        let certificate = domain.as_ref().filter(|d| d.certificate).map(|_| {
            let beside = file.as_ref().map(|f| f.with_file_name(config::CERTIFICATE));
            Arc::new(Certificate::new(beside))
        });
        let keeper = domain.map(|domain| {
            let agent = perfect_sdr_orbit_data::agent(VERSION, ureq::Proxy::try_from_env());
            Keeper::start(domain, certificate.clone(), agent)
        });
        let stations = Stations::start(
            public.stations.clone(),
            point(&public.about.locator),
            perfect_sdr_orbit_data::agent(VERSION, ureq::Proxy::try_from_env()),
        );
        let names = public.bands.iter().map(|b| b.name.clone()).collect();
        let (logo, labels) = (
            logo(&public.about.logo, file.as_deref()),
            file.as_ref().map(|f| f.with_file_name(config::LABELS)),
        );
        let guard = Guard::new(public.listeners, public.limits.clone(), names, file)
            .with_events(public.events.clone());
        let shared = Arc::new(Shared {
            keeper,
            stations,
            certificate,
            logo,
            names: labels,
            labels: Mutex::default(),
            index: with_names(INDEX, &public),
            widget: with_names(WIDGET, &public),
            maker: with_names(MAKER, &public),
            many: with_names(MANY, &public),
            decodes: public.bands.iter().map(|_| Arc::default()).collect(),
            bands,
            guard: Arc::new(guard),
            connected: Mutex::default(),
            choices: Arc::default(),
            public,
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let (stop, stopped) = oneshot::channel();
        let inside = shared.clone();
        let thread = std::thread::Builder::new()
            .name("station-page".into())
            .spawn(move || {
                runtime.block_on(async {
                    let Ok(listener) = TcpListener::from_std(listener) else {
                        return;
                    };
                    tokio::select! {
                        () = serve(listener, inside.clone()) => {}
                        () = look(inside) => {}
                        _ = stopped => {}
                    }
                });
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            address,
            stop: Some(stop),
            thread: Some(thread),
            doors,
            shared,
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// The people who listen now.
    pub fn listeners(&self) -> usize {
        self.shared.guard.count()
    }

    /// Who listens, who is blocked and the numbers of the last days, for the owner.
    pub fn json(&self) -> Value {
        let mut told = self.shared.guard.json();
        let keeper = self.shared.keeper.as_ref();
        told["domain"] = json!(keeper.map(|k| k.json(self.address.port())));
        let now = shifts::now();
        let bands = self
            .shared
            .public
            .bands
            .iter()
            .enumerate()
            .map(|(place, band)| {
                let (is_active, _, held) = self.shared.shift(place, now);
                json!({"name": band.name, "active": is_active, "held_until": held})
            });
        told["bands"] = bands.collect();
        told
    }

    pub fn guard(&self) -> &Guard {
        &self.shared.guard
    }

    /// Those who come for the radio with this name, in all bands that it has. Each radio may ask once. `first` says that it is the
    /// one that is meant when none is named.
    pub fn crowd(&self, radio: &str, first: bool) -> Option<Shifts> {
        let bands = &self.shared.public.bands;
        let is_named = bands.iter().any(|b| b.radio == radio);
        let name = if is_named { radio } else { "" };
        let places = bands.iter().enumerate().filter(|(_, b)| b.radio == name);
        let places = places.filter(|_| is_named || first);
        let crowds = places.map(|(i, b)| Some((b.times.clone(), self.band(i)?)));
        let crowds: Vec<_> = crowds.collect::<Option<_>>()?;
        let choices = self.shared.choices.clone();
        (!crowds.is_empty()).then(|| Shifts::new(crowds).with_choices(choices, name))
    }

    fn band(&self, place: usize) -> Option<Crowd> {
        let shared = &self.shared;
        let door = lock(&self.doors[place]).take()?;
        let count = shared.bands[place].1.clone();
        let open = shared.public.open.clone();
        let peek = shared.bands[place].2.clone();
        let band = shared.public.bands[place].clone();
        let reads = frequencies(&shared.public.reads, &open, band.edges());
        let grid = &shared.public.about.locator;
        let posts = Posts::new(reads, POSTS, grid, shared.decodes[place].clone());
        let morse = morse::middle(&open, band.edges()).filter(|_| shared.public.reads_morse);
        let telegraph = Telegraph::new(morse);
        let crowd = Crowd::new(band, open, door, count, peek, (posts, telegraph));
        Some(crowd.with_rewind(shared.public.rewind).at(place))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Shared {
    /// Whether this address says for whom it asks.
    fn is_in_front(&self, peer: IpAddr) -> bool {
        let domain = self.public.domain.as_ref();
        peer.is_loopback()
            || self.public.behind.contains(&peer)
            || domain.is_some_and(|d| d.hidden) && is_cloudflare(peer)
    }

    /// Who really asks, if another program stands in front of the page.
    fn visitor(&self, peer: IpAddr, request: &Request<Incoming>) -> IpAddr {
        if !self.is_in_front(peer) {
            return peer;
        }
        // The program adds whom it sees at the end. What stands before that can be made up.
        let named = request
            .headers()
            .get_all("x-forwarded-for")
            .iter()
            .next_back();
        let named = named.and_then(|n| n.to_str().ok()?.rsplit(',').next()?.trim().parse().ok());
        named.unwrap_or(peer)
    }

    /// Where the visitor comes from. Only Cloudflare says it, and nobody else is believed.
    fn country<'a>(&self, peer: IpAddr, request: &'a Request<Incoming>) -> Option<&'a str> {
        let named = request.headers().get("cf-ipcountry")?;
        named.to_str().ok().filter(|_| self.is_in_front(peer))
    }

    /// Where somebody should go who came to the name of the page without encryption. Nobody is sent away who used an address,
    /// because the certificate counts only for the name. A program in front has encryption of its own.
    fn safe_place(&self, peer: IpAddr, request: &Request<Incoming>) -> Option<HeaderValue> {
        let (keeper, domain) = (self.keeper.as_ref()?, self.public.domain.as_ref()?);
        let host = request.headers().get(header::HOST)?.to_str().ok()?;
        let name = host.split(':').next()?;
        let is_there = self.certificate.as_ref()?.is_there();
        let is_brought =
            self.is_in_front(peer) && request.headers().contains_key("x-forwarded-for");
        if !is_there || !name.eq_ignore_ascii_case(&domain.name) || is_brought {
            return None;
        }
        let link = keeper.link(self.public.port);
        let path = request.uri().path_and_query()?.as_str();
        HeaderValue::from_str(&format!("{}{path}", link.trim_end_matches('/'))).ok()
    }

    /// The names of frequencies. The owner may change the file at any time.
    fn labels(&self) -> Bytes {
        let mut kept = lock(&self.labels);
        if let Some((_, all)) = kept.as_ref().filter(|(at, _)| at.elapsed() < FRESH) {
            return all.clone();
        }
        let text = self.names.as_ref().and_then(|f| read(f, LARGEST));
        let text = text.unwrap_or_default();
        let bands: Vec<_> = self.public.bands.iter().map(Band::edges).collect();
        let all = labels::json(&String::from_utf8_lossy(&text), &bands, &self.public.open);
        let all = Bytes::from(all);
        *kept = Some((Instant::now(), all.clone()));
        all
    }

    /// What was on the air a moment ago in each band, without taking a place. `band`, `low`, `high` and `count` ask for a picture of
    /// a part of one of them.
    fn now(&self, request: &Request<Incoming>) -> String {
        let number = |name| asked(request, name)?.parse::<f64>().ok();
        let wanted = number("band").map(|b| b as usize);
        let look = match (number("low"), number("high"), number("count")) {
            (Some(low), Some(high), Some(count)) => Some((low, high, count as usize)),
            _ => None,
        };
        let bands = self.bands.iter().enumerate();
        let bands = bands.filter(|(i, _)| wanted.is_none_or(|w| w == *i));
        let bands = bands.map(|(i, (.., peek))| {
            let mut now = peek.json(look.filter(|_| wanted == Some(i)));
            if now.is_null() {
                now = json!({});
            }
            now["name"] = json!(self.public.bands[i].name);
            now
        });
        let bands: Vec<Value> = bands.collect();
        json!({
            "bands": bands,
            "listeners": self.guard.count(),
            "places": self.public.listeners,
        })
        .to_string()
    }

    /// The newest messages that the station has read. `band` asks for one band, `count` for more or less of them, and `ask=1`
    /// makes the station read although nobody listens.
    fn read(&self, request: &Request<Incoming>) -> String {
        let number = |name| asked(request, name)?.parse::<usize>().ok();
        let (wanted, count) = (number("band"), number("count").unwrap_or(100));
        let asks = asked(request, "ask") == Some("1");
        let bands = self.public.bands.iter().zip(&self.decodes).enumerate();
        let bands = bands.filter(|(i, _)| wanted.is_none_or(|w| w == *i));
        let bands = bands.map(|(_, (band, decodes))| {
            json!({
                "name": band.name,
                "decodes": decodes.json(count, asks),
                "morse": decodes.morse(),
            })
        });
        json!({"bands": bands.collect::<Vec<_>>()}).to_string()
    }

    /// Where the receiver and the player may be shown, for the browser.
    fn sites(&self) -> String {
        let mut all = String::from(FRAMES);
        for (name, _) in &self.public.sites {
            if name == ANY {
                return ANY.into();
            }
            // A name alone would mean only the usual port, and only https:// if this page is encrypted.
            for start in ["http://", "http://www.", "https://", "https://www."] {
                all += &format!(" {start}{name}:*");
            }
        }
        all
    }

    /// A small picture for websites that allow nothing else.
    fn badge(&self) -> String {
        let bands: Vec<&str> = self.public.bands.iter().map(|b| b.name.as_str()).collect();
        let few = match bands.len() {
            0..=3 => bands.join(", "),
            n => format!("{}, +{}", bands[..3].join(", "), n - 3),
        };
        let (here, places) = (self.guard.count(), self.public.listeners);
        badge(
            &self.public.about.title,
            &format!("{few} · {here}/{places}"),
            match self.public.about.color.as_str() {
                "" => USUAL,
                color => color,
            },
        )
    }

    /// How many listen to the radio of this band, in all its bands.
    fn listeners_of(&self, place: usize) -> usize {
        let radio = &self.public.bands[place].radio;
        let same = self.public.bands.iter().zip(&self.bands);
        let same = same.filter(|(band, _)| band.radio == *radio);
        same.map(|(_, (_, count, _))| count.load(Ordering::Relaxed))
            .sum()
    }

    /// Whether the radio of this band has it now, when the clock changes it the next time and to which one, and until when
    /// it stays because visitors chose it.
    fn shift(&self, place: usize, now: f64) -> (bool, Option<(f64, usize)>, Option<f64>) {
        let (by_clock, change) = self.public.shift(place, now);
        if self.public.choose.is_none() {
            return (by_clock, change, None);
        }
        let radio = &self.public.bands[place].radio;
        let same = self.public.bands.iter().enumerate();
        let mut same = same.filter(|(_, band)| band.radio == *radio);
        let clock = same.find(|(other, _)| self.public.shift(*other, now).0);
        let clock = clock.map_or(place, |(other, _)| other);
        let listeners = self.listeners_of(place);
        let active = self.choices.active(radio, clock, listeners, now);
        (active == place, change, self.choices.held(radio, now))
    }

    /// A visitor wants the radio to have this band.
    fn choose(&self, peer: IpAddr, request: &Request<Incoming>) -> String {
        let place = asked(request, "band").and_then(|band| band.parse::<usize>().ok());
        let place = place.filter(|place| *place < self.public.bands.len());
        let (Some(rule), Some(place)) = (self.public.choose, place) else {
            return json!({"moved": false, "why": "off"}).to_string();
        };
        let now = shifts::now();
        let radio = &self.public.bands[place].radio;
        let same = || {
            self.public
                .bands
                .iter()
                .enumerate()
                .filter(|(_, band)| band.radio == *radio)
        };
        let active = same().find(|(other, _)| self.shift(*other, now).0);
        let clock = same().find(|(other, _)| self.public.shift(*other, now).0);
        let (active, clock) = (active.map_or(place, |b| b.0), clock.map_or(place, |b| b.0));
        let who = self.visitor(peer, request);
        let listeners = self.listeners_of(place);
        let told = self
            .choices
            .wish(rule, radio, (place, active, clock), who, listeners, now);
        told.to_string()
    }

    fn station(&self) -> String {
        let about = &self.public.about;
        let now = shifts::now();
        let bands = self.public.bands.iter().zip(&self.bands).enumerate();
        let bands = bands.map(|(place, (band, (_, count, _)))| {
            let (low, high) = band.edges();
            let (is_active, change, held) = self.shift(place, now);
            json!({
                "active": is_active,
                "held_until": held,
                "change": change.map(|(at, to)| json!({"at": at, "to": to})),
                "name": band.name,
                "low": low,
                "high": high,
                "first": band.is_first,
                "is_measured": band.meter_db.is_some(),
                "frequency": band.frequency,
                "mode": band.mode.label(),
                "antenna": band.antenna,
                "listeners": count.load(Ordering::Relaxed),
                "morse": morse::middle(&self.public.open, (low, high)).filter(|_| self.public.reads_morse),
                "reads": frequencies(&self.public.reads, &self.public.open, (low, high))
                    .iter()
                    .map(|(protocol, hz)| json!({"protocol": protocol.name(), "frequency": hz}))
                    .collect::<Vec<_>>(),
            })
        });
        json!({
            "title": about.title,
            "choose": self.public.choose.map(|rule| rule.word()),
            "callsign": about.callsign,
            "locator": about.locator,
            "antenna": about.antenna,
            "radio": about.radio,
            "computer": about.computer,
            "text": about.text,
            "link": about.link,
            "donate": about.donate,
            "stations": self.public.stations.len(),
            "logo": self.logo.is_some(),
            "version": VERSION,
            "listeners": self.guard.count(),
            "places": self.public.listeners,
            "rewind": self.public.rewind.as_secs(),
            "statistics": self.public.statistics,
            "letters": self.public.letters,
            "notice": self.guard.notice(),
            "bands": bands.collect::<Vec<_>>(),
            "events": self.public.announced(now),
        })
        .to_string()
    }
}

/// `None` if it is not there or larger.
fn read(path: &Path, most: u64) -> Option<Vec<u8>> {
    let is_fine = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= most);
    is_fine.then(|| std::fs::read(path).ok()).flatten()
}

/// The picture of the station. Nothing but a picture ever gets out, whatever the settings name.
fn logo(path: &str, beside: Option<&Path>) -> Option<(&'static str, Bytes)> {
    if path.is_empty() {
        return None;
    }
    let folder = beside.and_then(Path::parent).unwrap_or(Path::new(""));
    let bytes = read(&folder.join(path), LARGEST).unwrap_or_default();
    let kind = picture_kind(&bytes);
    if kind.is_none() {
        log::warn!("The logo {path} is no PNG, JPEG, WebP or GIF of at most 1 MB");
    }
    Some((kind?, bytes.into()))
}

pub(crate) fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
}

fn badge(title: &str, more: &str, color: &str) -> String {
    // How wide the letters are depends on the font of the visitor, so the browser fits them in.
    let wide = |text: &str, letter: f64| (text.chars().count() as f64 * letter).round();
    let title: String = title.chars().take(40).collect();
    let (first, second) = (wide(&title, 7.2), wide(more, 6.6));
    let whole = 30.0 + first + 20.0 + second + 10.0;
    let (at, middle) = (30.0 + first + 10.0, 30.0 + first + 20.0);
    let (title, more) = (safe(&title), safe(more));
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{whole}" height="28" role="img" aria-label="{title}: {more}"><title>{title}: {more}</title><rect width="{whole}" height="28" rx="6" fill="#1d1d1d"/><path d="M{at} 0h{rest}a6 6 0 0 1 6 6v16a6 6 0 0 1-6 6h-{rest}z" fill="{color}"/><circle cx="15" cy="14" r="5" fill="#5fd068"/><g font-family="Verdana,Geneva,DejaVu Sans,sans-serif" font-size="12"><text x="28" y="18" fill="#fff" font-weight="700" textLength="{first}" lengthAdjust="spacingAndGlyphs">{title}</text><text x="{middle}" y="18" fill="#111" textLength="{second}" lengthAdjust="spacingAndGlyphs">{more}</text></g></svg>"##,
        rest = whole - at - 6.0,
    )
}

fn safe(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

/// Opens the port. A page with an IPv6 address needs one for both kinds.
fn bind(public: &Public) -> io::Result<std::net::TcpListener> {
    let wants = public.domain.as_ref().is_some_and(|d| d.wants_ipv6());
    if wants && public.listen == Ipv4Addr::UNSPECIFIED {
        let both = || {
            let kind = (socket2::Domain::IPV6, socket2::Type::STREAM);
            let socket = socket2::Socket::new(kind.0, kind.1, None)?;
            socket.set_only_v6(false)?;
            #[cfg(unix)]
            socket.set_reuse_address(true)?;
            socket.bind(&SocketAddr::from((Ipv6Addr::UNSPECIFIED, public.port)).into())?;
            socket.listen(128)?;
            Ok::<_, io::Error>(socket.into())
        };
        match both() {
            Ok(listener) => return Ok(listener),
            Err(e) => log::warn!("The public page has no IPv6: {e}"),
        }
    }
    std::net::TcpListener::bind((public.listen, public.port))
}

/// The page with the name of the station in it, for search engines and for those who get a link.
fn with_names(page: &str, public: &Public) -> String {
    let bands: Vec<&str> = public.bands.iter().map(|b| b.name.as_str()).collect();
    page.replace("{title}", &safe(&public.about.title))
        .replace("{bands}", &safe(&bands.join(", ")))
        .replace("{version}", &safe(VERSION))
}

async fn serve(listener: TcpListener, shared: Arc<Shared>) {
    let connections = Arc::new(Semaphore::new(shared.public.listeners + OTHERS));
    loop {
        let Ok(connection) = connections.clone().acquire_owned().await else {
            return;
        };
        let Ok((stream, peer)) = listener.accept().await else {
            // Too many files are open, or the like.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let peer = peer.ip().to_canonical();
        if let Some(line) = Line::new(peer, &shared) {
            tokio::spawn(greet(stream, peer, shared.clone(), (connection, line)));
        }
    }
}

async fn look(shared: Arc<Shared>) {
    let mut turn = tokio::time::interval(LOOK);
    loop {
        turn.tick().await;
        shared.guard.look();
    }
}

/// One of the connections from an address, which may have only so many.
struct Line {
    home: IpAddr,
    shared: Arc<Shared>,
}

impl Line {
    fn new(peer: IpAddr, shared: &Arc<Shared>) -> Option<Self> {
        let home = home(peer);
        let mut connected = lock(&shared.connected);
        let count = connected.entry(home).or_default();
        if *count >= EACH && !shared.is_in_front(peer) {
            return None;
        }
        *count += 1;
        let shared = shared.clone();
        Some(Self { home, shared })
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let mut connected = lock(&self.shared.connected);
        if let Some(count) = connected.get_mut(&self.home) {
            *count -= 1;
            if *count == 0 {
                connected.remove(&self.home);
            }
        }
    }
}

/// What a connection holds until it ends, also as a WebSocket.
type Held = (OwnedSemaphorePermit, Line);

/// Whoever begins with a handshake for an encrypted connection gets one. The others are in the same house, or come before there is a
/// certificate.
async fn greet(stream: TcpStream, peer: IpAddr, shared: Arc<Shared>, connection: Held) {
    let _ = stream.set_nodelay(true);
    let mut first = [0];
    let Ok(Ok(1)) = timeout(FIRST, stream.peek(&mut first)).await else {
        return;
    };
    if first[0] != HANDSHAKE {
        return talk(stream, peer, shared, connection, false).await;
    }
    let Some(config) = shared.certificate.as_ref().and_then(|c| c.config()) else {
        return;
    };
    if let Ok(Ok(stream)) = timeout(FIRST, TlsAcceptor::from(config).accept(stream)).await {
        talk(stream, peer, shared, connection, true).await;
    }
}

async fn talk(
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    peer: IpAddr,
    shared: Arc<Shared>,
    connection: Held,
    is_safe: bool,
) {
    let connection = Arc::new(connection);
    let service = service_fn(move |request| {
        let (shared, connection) = (shared.clone(), connection.clone());
        async move {
            let is_letter = request.method() == Method::POST && request.uri().path() == "/letter";
            Ok::<_, Infallible>(match *request.method() {
                Method::GET | Method::HEAD => answer(request, peer, &shared, &connection, is_safe),
                Method::POST if request.uri().path() == "/choose" => {
                    let told = shared.choose(peer, &request);
                    whole(request.into_body(), 0).await;
                    open_json(told)
                }
                _ if is_letter && shared.public.letters => {
                    take_letter(request, peer, &shared).await
                }
                _ => {
                    whole(request.into_body(), 0).await;
                    plain(StatusCode::METHOD_NOT_ALLOWED, "Only GET")
                }
            })
        }
    });
    // Fails when the other side goes away, which is not worth a word.
    let _ = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(FIRST)
        .max_buf_size(16 * 1024)
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades()
        .await;
}

/// What somebody sends, or `None` if it is larger than `most` bytes or takes too long. The rest is read too, but not kept.
async fn whole(mut body: Incoming, most: usize) -> Option<Vec<u8>> {
    let (mut kept, mut count) = (Vec::new(), 0);
    let read = async {
        while let Some(frame) = body.frame().await {
            let Ok(frame) = frame else {
                return false;
            };
            let part = frame.into_data().unwrap_or_default();
            count += part.len();
            if count <= most {
                kept.extend_from_slice(&part);
            } else if count > most + READ_AWAY {
                return false;
            }
        }
        true
    };
    let is_whole = timeout(SLOW, read).await.unwrap_or(false);
    (is_whole && count <= most).then_some(kept)
}

/// Somebody writes to the owner.
async fn take_letter(request: Request<Incoming>, peer: IpAddr, shared: &Shared) -> Answer {
    // Browsers let other websites send this kind only if the station agrees first, which it never does.
    let kind = request.headers().get(header::CONTENT_TYPE);
    let is_json = kind.is_some_and(|k| k == "application/json");
    let visitor = shared.visitor(peer, &request);
    let body = whole(request.into_body(), LETTER).await;
    if !is_json {
        return plain(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Only application/json");
    }
    let Some(body) = body else {
        return plain(StatusCode::PAYLOAD_TOO_LARGE, "The message is too long");
    };
    let letter = serde_json::from_slice::<Value>(&body).unwrap_or_default();
    match shared.guard.write(visitor, &letter) {
        Ok(()) => plain(StatusCode::OK, "The owner has it"),
        Err(why) => {
            let mut answer = Response::new(Full::new(why.into()));
            *answer.status_mut() = StatusCode::TOO_MANY_REQUESTS;
            answer
        }
    }
}

fn answer(
    request: Request<Incoming>,
    peer: IpAddr,
    shared: &Arc<Shared>,
    connection: &Arc<Held>,
    is_safe: bool,
) -> Answer {
    if let Some(token) = request.uri().path().strip_prefix(PROOF) {
        let proof = shared.certificate.as_ref().and_then(|c| c.proof(token));
        return match proof {
            Some(proof) => Response::new(Full::new(proof.into())),
            None => plain(StatusCode::NOT_FOUND, "There is no such page"),
        };
    }
    if !is_safe && let Some(to) = shared.safe_place(peer, &request) {
        let mut answer = plain(StatusCode::TEMPORARY_REDIRECT, "The page is encrypted");
        answer.headers_mut().insert(header::LOCATION, to);
        return answer;
    }
    match request.uri().path() {
        "/" => file(&request, HTML, shared.index.clone().into(), FRAMES),
        "/station.json" => open_json(shared.station()),
        "/now.json" => open_json(shared.now(&request)),
        "/statistics.json" if shared.public.statistics => {
            let mut told = shared.guard.statistics();
            // These are only for the owner.
            for name in ["sites", "countries"] {
                told.as_object_mut().map(|t| t.remove(name));
            }
            open_json(told.to_string())
        }
        "/stations.json" if let Some(stations) = &shared.stations => {
            open_json(stations.json(asked(&request, "read") == Some("1")))
        }
        "/decodes.json" => open_json(shared.read(&request)),
        "/badge.svg" => {
            let mut answer = file(&request, "image/svg+xml", shared.badge().into(), FRAMES);
            let minute = HeaderValue::from_static("max-age=60");
            answer.headers_mut().insert(header::CACHE_CONTROL, minute);
            answer
        }
        "/widget/receiver" => {
            let index = shared.index.replacen("<html", "<html class=\"widget\"", 1);
            file(&request, HTML, index.into(), &shared.sites())
        }
        "/widget/player" => file(
            &request,
            HTML,
            shared.widget.clone().into(),
            &shared.sites(),
        ),
        "/widget/card" | "/widget/activity" | "/widget/decodes" | "/widget/event"
        | "/widget/map" => file(&request, HTML, shared.widget.clone().into(), "*"),
        "/widgets" => file(&request, HTML, shared.maker.clone().into(), FRAMES),
        "/stations" if shared.stations.is_some() => {
            file(&request, HTML, shared.many.clone().into(), FRAMES)
        }
        "/labels.json" => file(&request, "application/json", shared.labels(), FRAMES),
        "/logo" => match &shared.logo {
            Some((kind, picture)) => file(&request, kind, picture.clone(), FRAMES),
            None => plain(StatusCode::NOT_FOUND, "There is no logo"),
        },
        "/listen" => listen(request, peer, shared, connection.clone()),
        path => match FILES.iter().find(|(name, ..)| *name == path) {
            Some((_, kind, text)) if path.ends_with(".css") => {
                // The color of the station comes last, so it wins.
                let color = &shared.public.about.color;
                let own = match color.is_empty() {
                    true => String::new(),
                    false => format!(
                        "\n:root {{ --accent: {color}; --link: {color}; --on: #111 }}\n:root.light {{ --link: #161616 }}\n"
                    ),
                };
                file(&request, kind, format!("{text}{own}").into(), FRAMES)
            }
            Some((_, kind, text)) => {
                file(&request, kind, Bytes::from_static(text.as_bytes()), FRAMES)
            }
            None => plain(StatusCode::NOT_FOUND, "There is no such page"),
        },
    }
}

/// Facts that other websites may show too.
fn open_json(text: String) -> Answer {
    let mut answer = Response::new(Full::new(text.into()));
    let headers = answer.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "no-store"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    answer
}

fn plain(status: StatusCode, text: &'static str) -> Answer {
    let mut answer = Response::new(Full::new(Bytes::from_static(text.as_bytes())));
    *answer.status_mut() = status;
    let kind = HeaderValue::from_static("text/plain; charset=utf-8");
    answer.headers_mut().insert(header::CONTENT_TYPE, kind);
    answer
}

/// A file of the page. `frames` are the websites that may show it. The browser keeps it and only asks whether it is still the same.
fn file(request: &Request<Incoming>, kind: &'static str, body: Bytes, frames: &str) -> Answer {
    let sum = ring::digest::digest(&ring::digest::SHA256, &body);
    let tag: String = sum.as_ref()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let tag = format!("\"{tag}\"");
    let known = request.headers().get(header::IF_NONE_MATCH);
    let is_known = known.is_some_and(|k| k.as_bytes() == tag.as_bytes());
    let mut answer = Response::new(Full::new(if is_known { Bytes::new() } else { body }));
    if is_known {
        *answer.status_mut() = StatusCode::NOT_MODIFIED;
    }
    let headers = answer.headers_mut();
    if let Ok(tag) = tag.parse() {
        headers.insert(header::ETAG, tag);
    }
    let policy = format!(
        "default-src 'self'; connect-src 'self' ws: wss:; img-src 'self' data:; media-src 'self' blob:; \
                  object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors {frames}"
    );
    for (name, value) in [
        (header::CONTENT_TYPE, kind),
        (header::CACHE_CONTROL, "no-cache"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    if let Ok(policy) = policy.parse() {
        headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    answer
}

/// What stands behind this name in the address.
fn asked<'a>(request: &'a Request<Incoming>, name: &str) -> Option<&'a str> {
    let query = request.uri().query()?;
    let mut parts = query.split('&').filter_map(|part| part.split_once('='));
    parts.find(|p| p.0 == name).map(|p| p.1)
}

/// `/listen?band=1`
fn listen(
    mut request: Request<Incoming>,
    peer: IpAddr,
    shared: &Arc<Shared>,
    connection: Arc<Held>,
) -> Answer {
    let has = |name, value: &str| {
        let found = request.headers().get(name).and_then(|v| v.to_str().ok());
        found.is_some_and(|v| v.to_ascii_lowercase().contains(value))
    };
    let key = request.headers().get(header::SEC_WEBSOCKET_KEY);
    let (true, true, Some(key)) = (
        has(header::UPGRADE, "websocket"),
        has(header::CONNECTION, "upgrade"),
        key,
    ) else {
        return plain(StatusCode::UPGRADE_REQUIRED, "Only for the page itself");
    };
    let accept = derive_accept_key(key.as_bytes());
    let band = asked(&request, "band").and_then(|b| b.parse().ok());
    let band = band.unwrap_or(0usize);
    // The widget says where it stands. Browsers show it only where the owner allows it, see `sites`.
    let site = asked(&request, "site").map(|name| shared.public.site(name));
    let site = match &site {
        None => None,
        Some(Some((name, most))) => Some((name.as_str(), *most)),
        Some(None) => return plain(StatusCode::FORBIDDEN, "Not on this website"),
    };
    let Some((door, ..)) = shared.bands.get(band) else {
        return plain(StatusCode::NOT_FOUND, "There is no such band");
    };
    let place = shared.guard.enter(
        shared.visitor(peer, &request),
        band,
        site,
        asked(&request, "code"),
    );
    if let (Ok(place), Some(country)) = (&place, shared.country(peer, &request)) {
        place.is_from(country);
    }
    let door = door.clone();
    let (edges, open) = (
        shared.public.bands[band].edges(),
        shared.public.open.clone(),
    );
    let is_heard = move |wish: &Wish| {
        (edges.0..=edges.1).contains(&wish.frequency)
            && open.allow(wish.frequency, wish.mode, wish.width)
    };
    let upgrade = hyper::upgrade::on(&mut request);
    tokio::spawn(async move {
        if let Ok(upgraded) = upgrade.await {
            let config = WebSocketConfig::default()
                .max_message_size(Some(LONGEST))
                .max_frame_size(Some(LONGEST));
            let io = TokioIo::new(upgraded);
            let socket = WebSocketStream::from_raw_socket(io, Role::Server, Some(config)).await;
            attend(socket, &door, place, is_heard).await;
        }
        drop(connection);
    });
    let mut answer = Response::new(Full::default());
    *answer.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    let headers = answer.headers_mut();
    let upgrade = HeaderValue::from_static("Upgrade");
    headers.insert(header::CONNECTION, upgrade);
    let kind = HeaderValue::from_static("websocket");
    headers.insert(header::UPGRADE, kind);
    if let Ok(accept) = accept.parse() {
        headers.insert(header::SEC_WEBSOCKET_ACCEPT, accept);
    }
    answer
}

/// Carries messages between a browser and the radio until one of them goes. A `place` can also be refused. `is_heard` says
/// whether a wish is possible in this band, so that the owner is not told what nobody has heard.
async fn attend(
    mut socket: WebSocketStream<TokioIo<Upgraded>>,
    door: &Sender<Visitor>,
    place: Result<Ticket, Why>,
    is_heard: impl Fn(&Wish) -> bool,
) {
    let refuse = |why: Why| Message::text(json!({"type": "away", "why": why.word()}).to_string());
    let mut place = match place {
        Ok(place) => place,
        Err(why) => {
            let _ = timeout(SLOW, socket.send(refuse(why))).await;
            let _ = timeout(SLOW, socket.close(None)).await;
            return;
        }
    };
    let (wishes, inbox) = sync_channel(16);
    let (out, mut messages) = tokio::sync::mpsc::channel(WAITING);
    if door.send(Visitor { wishes: inbox, out }).is_err() {
        let _ = timeout(SLOW, socket.send(Message::text(r#"{"type":"gone"}"#))).await;
        return;
    }
    let mut heard = Instant::now();
    let mut ping = tokio::time::interval(PING);
    loop {
        let message = tokio::select! {
            message = messages.recv() => match message {
                Some(message) => message,
                None => break,
            },
            why = place.ended() => {
                let _ = timeout(SLOW, socket.send(refuse(why))).await;
                break;
            }
            _ = ping.tick() => {
                if heard.elapsed() > SILENCE {
                    break;
                }
                Message::Ping(Bytes::new())
            }
            message = socket.next() => {
                heard = Instant::now();
                match message {
                    Some(Ok(Message::Text(text))) => {
                        // A page says something only if the person does something.
                        place.touch();
                        if let Some(wish) = Wish::read(&text) {
                            place.follow(&wish, is_heard(&wish));
                            // Only a program has so many that there is no room.
                            let _ = wishes.try_send(wish);
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
                continue;
            }
        };
        let mut bytes = message.len();
        let sent = async {
            socket.feed(message).await?;
            // What waits goes in the same packet.
            while let Ok(message) = messages.try_recv() {
                bytes += message.len();
                socket.feed(message).await?;
            }
            socket.flush().await
        };
        if !matches!(timeout(SLOW, sent).await, Ok(Ok::<(), Error>(()))) {
            return;
        }
        place.sent(bytes);
    }
    let _ = timeout(Duration::from_secs(1), socket.close(None)).await;
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme};

    use super::*;

    /// The certificate of the test has nobody behind it.
    #[derive(Debug)]
    struct Anybody;

    impl ServerCertVerifier for Anybody {
        fn verify_server_cert(
            &self,
            _: &CertificateDer<'_>,
            _: &[CertificateDer<'_>],
            _: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![SignatureScheme::ECDSA_NISTP256_SHA256]
        }
    }

    fn get(mut stream: impl Read + Write, host: &str, path: &str) -> String {
        let text = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(text.as_bytes()).unwrap();
        let mut answer = Vec::new();
        // Some end without a word of goodbye.
        let _ = stream.read_to_end(&mut answer);
        String::from_utf8(answer).unwrap()
    }

    #[test]
    fn is_encrypted_at_its_name_and_plain_at_home() {
        let folder = std::env::temp_dir().join(format!("sdr-page-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let name = "q0abc.example.org";
        let kept = super::super::certificate::tests::file(name);
        std::fs::write(folder.join(config::CERTIFICATE), kept).unwrap();
        let text = format!(
            "listen = \"127.0.0.1\"\n[domain]\nname = \"{name}\"\ncertificate = true\noutside = 443\n\
             [[band]]\ncenter = 7100"
        );
        let mut public = Public::read(&text.parse().unwrap()).unwrap();
        public.port = 0;
        let page = Server::start(public, Some(folder.join(config::VISITORS))).unwrap();
        let connect = || TcpStream::connect(page.address()).unwrap();

        #[expect(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let trust = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Anybody))
            .with_no_client_auth();
        let to = ServerName::try_from(name).unwrap();
        let line = ClientConnection::new(Arc::new(trust), to).unwrap();
        let safe = rustls::StreamOwned::new(line, connect());
        let answer = get(safe, name, "/station.json");
        assert!(answer.contains("7.1 MHz"), "{answer}");

        let plain = get(connect(), "192.168.1.20", "/station.json");
        assert!(plain.starts_with("HTTP/1.1 200"), "{plain}");
        let moved = get(connect(), name, "/?a=1");
        assert!(moved.starts_with("HTTP/1.1 307"), "{moved}");
        assert!(moved.contains(&format!("location: https://{name}/?a=1")));
        // A program in front has encryption of its own.
        let brought = format!("{name}\r\nX-Forwarded-For: 192.0.2.1");
        let brought = get(connect(), &brought, "/station.json");
        assert!(brought.starts_with("HTTP/1.1 200"), "{brought}");
        let none = get(connect(), name, "/.well-known/acme-challenge/x");
        assert!(none.starts_with("HTTP/1.1 404"), "{none}");
        let told = page.json();
        assert_eq!(told["domain"]["link"], format!("https://{name}/"));
        assert!(told["domain"]["certificate"]["until"].is_number());
        drop(page);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
