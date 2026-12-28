// SPDX-License-Identifier: MPL-2.0

//! Answers browsers: the files of the page, what the station says about itself, and one WebSocket for each listener.

use std::collections::HashMap;
use std::convert::Infallible;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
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
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};
use tokio::time::{Instant, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message};

use super::crowd::{Crowd, Visitor, WAITING, Wish};
use super::guard::{Guard, Ticket, Why, home};
use super::settings::Public;
use crate::{VERSION, lock};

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
const SCRIPT: &str = "text/javascript; charset=utf-8";
const INDEX: &str = include_str!("page/index.html");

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
    connected: Mutex<HashMap<IpAddr, usize>>,
}

impl Server {
    /// `file` is where it remembers whom the owner has blocked.
    pub fn start(public: Public, file: Option<PathBuf>) -> Result<Self, String> {
        let failed = |e: io::Error| {
            let port = public.port;
            format!("The port {port} for the public page cannot be used: {e}")
        };
        let address = SocketAddr::new(public.listen, public.port);
        let listener = std::net::TcpListener::bind(address).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let address = listener.local_addr().map_err(failed)?;
        let (bands, doors) = (public.bands.iter())
            .map(|_| {
                let (door, inbox) = channel();
                ((door, Arc::default()), Mutex::new(Some(inbox)))
            })
            .unzip();
        let shared = Arc::new(Shared {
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
        self.shared.guard.json(&names)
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
        peer.is_loopback() || self.public.behind.contains(&peer)
    }

    /// Who really asks, if another program stands in front of the page.
    fn visitor(&self, peer: IpAddr, request: &Request<Incoming>) -> IpAddr {
        if !self.is_in_front(peer) {
            return peer;
        }
        // The program adds whom it sees at the end. What stands before that can be made up.
        let named = request.headers().get_all("x-forwarded-for").iter().next_back();
        let named = named.and_then(|n| n.to_str().ok()?.rsplit(',').next()?.trim().parse().ok());
        named.unwrap_or(peer)
    }

    fn station(&self) -> String {
        let about = &self.public.about;
        let bands = self.public.bands.iter().zip(&self.bands);
        let bands = bands.map(|(band, (_, count))| {
            let half = f64::from(band.sample_rate) / 2.0;
            json!({
                "name": band.name,
                "low": band.center - half,
                "high": band.center + half,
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
            "version": VERSION,
            "listeners": self.guard.count(),
            "places": self.public.listeners,
            "bands": bands.collect::<Vec<_>>(),
        })
        .to_string()
    }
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

async fn greet(stream: TcpStream, peer: IpAddr, shared: Arc<Shared>, connection: Held) {
    let _ = stream.set_nodelay(true);
    let connection = Arc::new(connection);
    let service = service_fn(move |request| {
        let answer = answer(request, peer, &shared, &connection);
        async move { Ok::<_, Infallible>(answer) }
    });
    // Fails when the other side goes away, which is not worth a word.
    let _ = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(10))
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
) -> Answer {
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return plain(StatusCode::METHOD_NOT_ALLOWED, "Only GET");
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
