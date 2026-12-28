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
use http_body_util::Full;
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
use super::crowd::{Crowd, Visitor, WAITING, Wish};
use super::domain::{Keeper, is_cloudflare};
use super::guard::{Guard, Ticket, Why, home};
use super::labels;
use super::settings::{Band, Public};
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
/// Longest message from a browser.
const LONGEST: usize = 4096;

/// The files, each with its type.
const FILES: [(&str, &str, &str); 6] = [
    (
        "/page.css",
        "text/css; charset=utf-8",
        include_str!("page/page.css"),
    ),
    ("/page.js", SCRIPT, include_str!("page/page.js")),
    ("/sound.js", SCRIPT, include_str!("page/sound.js")),
    ("/waterfall.js", SCRIPT, include_str!("page/waterfall.js")),
    ("/words.js", SCRIPT, include_str!("page/words.js")),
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

/// So long the names of frequencies count.
const FRESH: Duration = Duration::from_secs(30);
/// Largest logo and largest file with names in bytes.
const LARGEST: u64 = 1 << 20;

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
    bands: Vec<(Sender<Visitor>, Arc<AtomicUsize>)>,
    guard: Arc<Guard>,
    /// The picture of the station, and what kind it is.
    logo: Option<(&'static str, Bytes)>,
    /// Where the names of frequencies are, when they were read the last time, and what visitors may know.
    names: Option<PathBuf>,
    labels: Mutex<Option<(Instant, Bytes)>>,
    keeper: Option<Keeper>,
    certificate: Option<Arc<Certificate>>,
    connected: Mutex<HashMap<IpAddr, usize>>,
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
                ((door, Arc::default()), Mutex::new(Some(inbox)))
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
        let shared = Arc::new(Shared {
            keeper,
            certificate,
            logo: logo(&public.about.logo, file.as_deref()),
            names: file.as_ref().map(|f| f.with_file_name(config::LABELS)),
            labels: Mutex::default(),
            index: index(&public),
            bands,
            guard: Arc::new(Guard::new(public.listeners, public.limits.clone(), file)),
            connected: Mutex::default(),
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
        let bands = self.shared.public.bands.iter();
        let names: Vec<&str> = bands.map(|b| b.name.as_str()).collect();
        let mut told = self.shared.guard.json(&names);
        let keeper = self.shared.keeper.as_ref();
        told["domain"] = json!(keeper.map(|k| k.json(self.address.port())));
        told
    }

    pub fn guard(&self) -> &Guard {
        &self.shared.guard
    }

    /// Those who come for the radio with this name. Each radio may ask once. `first` says that it is the one that is meant when
    /// none is named.
    pub fn crowd(&self, radio: &str, first: bool) -> Option<Crowd> {
        let shared = &self.shared;
        let bands = &shared.public.bands;
        let place = (bands.iter())
            .position(|b| b.radio == radio)
            .or_else(|| bands.iter().position(|b| first && b.radio.is_empty()))?;
        let door = lock(&self.doors[place]).take()?;
        let count = shared.bands[place].1.clone();
        let open = shared.public.open.clone();
        Some(Crowd::new(bands[place].clone(), open, door, count))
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

    fn station(&self) -> String {
        let about = &self.public.about;
        let bands = self.public.bands.iter().zip(&self.bands);
        let bands = bands.map(|(band, (_, count))| {
            let (low, high) = band.edges();
            json!({
                "name": band.name,
                "low": low,
                "high": high,
                "first": band.is_first,
                "is_measured": band.meter_db.is_some(),
                "frequency": band.frequency,
                "mode": band.mode.label(),
                "antenna": band.antenna,
                "listeners": count.load(Ordering::Relaxed),
            })
        });
        json!({
            "title": about.title,
            "callsign": about.callsign,
            "locator": about.locator,
            "antenna": about.antenna,
            "radio": about.radio,
            "computer": about.computer,
            "text": about.text,
            "link": about.link,
            "logo": self.logo.is_some(),
            "version": VERSION,
            "listeners": self.guard.count(),
            "places": self.public.listeners,
            "bands": bands.collect::<Vec<_>>(),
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
fn index(public: &Public) -> String {
    let safe = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('"', "&quot;")
    };
    let bands: Vec<&str> = public.bands.iter().map(|b| b.name.as_str()).collect();
    INDEX
        .replace("{title}", &safe(&public.about.title))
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
        let answer = answer(request, peer, &shared, &connection, is_safe);
        async move { Ok::<_, Infallible>(answer) }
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

fn answer(
    request: Request<Incoming>,
    peer: IpAddr,
    shared: &Arc<Shared>,
    connection: &Arc<Held>,
    is_safe: bool,
) -> Answer {
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return plain(StatusCode::METHOD_NOT_ALLOWED, "Only GET");
    }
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
        "/" => file(
            &request,
            "text/html; charset=utf-8",
            shared.index.clone().into(),
        ),
        "/station.json" => {
            let mut answer = Response::new(Full::new(shared.station().into()));
            let headers = answer.headers_mut();
            let json = HeaderValue::from_static("application/json");
            headers.insert(header::CONTENT_TYPE, json);
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            // Others may show who listens.
            let any = HeaderValue::from_static("*");
            headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, any);
            answer
        }
        "/labels.json" => file(&request, "application/json", shared.labels()),
        "/logo" => match &shared.logo {
            Some((kind, picture)) => file(&request, kind, picture.clone()),
            None => plain(StatusCode::NOT_FOUND, "There is no logo"),
        },
        "/listen" => listen(request, peer, shared, connection.clone()),
        path => match FILES.iter().find(|(name, ..)| *name == path) {
            Some((_, kind, text)) => file(&request, kind, Bytes::from_static(text.as_bytes())),
            None => plain(StatusCode::NOT_FOUND, "There is no such page"),
        },
    }
}

fn plain(status: StatusCode, text: &'static str) -> Answer {
    let mut answer = Response::new(Full::new(Bytes::from_static(text.as_bytes())));
    *answer.status_mut() = status;
    let kind = HeaderValue::from_static("text/plain; charset=utf-8");
    answer.headers_mut().insert(header::CONTENT_TYPE, kind);
    answer
}

/// A file of the page. The browser keeps it and only asks whether it is still the same.
fn file(request: &Request<Incoming>, kind: &'static str, body: Bytes) -> Answer {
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
    let policy = "default-src 'self'; connect-src 'self' ws: wss:; img-src 'self' data:; media-src 'self' blob:; \
                  object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'";
    for (name, value) in [
        (header::CONTENT_TYPE, kind),
        (header::CACHE_CONTROL, "no-cache"),
        (header::CONTENT_SECURITY_POLICY, policy),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    answer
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
    let query = request.uri().query().unwrap_or_default();
    let band = query.strip_prefix("band=").and_then(|b| b.parse().ok());
    let band = band.unwrap_or(0usize);
    let Some((door, _)) = shared.bands.get(band) else {
        return plain(StatusCode::NOT_FOUND, "There is no such band");
    };
    let place = shared.guard.enter(shared.visitor(peer, &request), band);
    let door = door.clone();
    let upgrade = hyper::upgrade::on(&mut request);
    tokio::spawn(async move {
        if let Ok(upgraded) = upgrade.await {
            let config = WebSocketConfig::default()
                .max_message_size(Some(LONGEST))
                .max_frame_size(Some(LONGEST));
            let io = TokioIo::new(upgraded);
            let socket = WebSocketStream::from_raw_socket(io, Role::Server, Some(config)).await;
            attend(socket, &door, place).await;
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

/// Carries messages between a browser and the radio until one of them goes. A `place` can also be refused.
async fn attend(
    mut socket: WebSocketStream<TokioIo<Upgraded>>,
    door: &Sender<Visitor>,
    place: Result<Ticket, Why>,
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
                            place.follow(&wish);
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
