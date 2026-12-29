// SPDX-License-Identifier: MPL-2.0

//! The page for everybody: a made-up radio, the station beside it, and browsers that listen.

#[path = "../../../crates/engine/tests/spy/mod.rs"]
mod spy;

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use perfect_sdr_engine::{Access, Connection, Engine, Mode, Settings};
use perfect_sdr_remote::{Decoder, Office, Wave};
use perfect_sdr_station::Station;
use perfect_sdr_station::config::Config;
use perfect_sdr_station::web::Public;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Message, WebSocket, client};

/// A whistle in narrow FM, 1 kHz.
const STATION: f64 = 145.5e6;
/// Lower edge of the band. The made-up radio is asked for a modest rate, as one that belongs to others.
const LOW: f64 = 145_100_007.5;
const PASSWORD: &str = "abcd-efgh-ijkm";

fn station(more: &str) -> Station {
    let server = spy::Server {
        station: STATION,
        rate: 2_400_000,
        range: (24_000_000, 1_800_000_000),
        fixed: None,
    };
    station_with(server.start().0, more)
}

fn station_with(radio: String, more: &str) -> Station {
    let text = format!(
        "callsign = \"Q0ABC\"\nlisten = \"127.0.0.1\"\nlink = \"https://example.org\"\n{more}\n\
         [[band]]\nname = \"2 m\"\ncenter = 145400\nfrequency = 145500\nmode = \"NFM\""
    );
    let mut public = Public::read(&text.parse().unwrap()).unwrap();
    public.port = 0;
    Station::start(&Config {
        name: "A <b>shack</b>".into(),
        password: PASSWORD.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        radios: vec![radio],
        public: Some(public),
        ..Config::default()
    })
    .unwrap()
}

fn get(address: SocketAddr, path: &str, more: &str) -> (String, String) {
    let mut stream = TcpStream::connect(address).unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: here\r\nConnection: close\r\n{more}\r\n");
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    (head.into(), body.into())
}

struct Browser {
    socket: WebSocket<TcpStream>,
    decoder: Decoder,
    sound: Vec<f32>,
    level: f32,
    rows: Vec<Vec<u8>>,
    bytes: usize,
    state: Value,
    signals: Value,
    /// Why this one had to go.
    away: Option<String>,
    /// The band that the radio has instead.
    moved: Option<u64>,
}

impl Browser {
    fn open(address: SocketAddr) -> Self {
        Self::open_for(address, "192.0.2.1")
    }

    /// As a program in front of the page would bring somebody.
    fn open_for(address: SocketAddr, visitor: &str) -> Self {
        Self::open_from(address, visitor, "").unwrap()
    }

    /// `more` is what a widget adds to the address. `None` if the page does not want it.
    fn open_from(address: SocketAddr, visitor: &str, more: &str) -> Option<Self> {
        let stream = TcpStream::connect(address).unwrap();
        let mut request = format!("ws://{address}/listen?band=0{more}")
            .into_client_request()
            .unwrap();
        // Only the last one is from that program.
        let named = format!("198.51.100.7, {visitor}").parse().unwrap();
        request.headers_mut().insert("x-forwarded-for", named);
        let (socket, _) = client(request, stream).ok()?;
        socket
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        Some(Self {
            socket,
            decoder: Decoder::default(),
            sound: Vec::new(),
            level: 0.0,
            rows: Vec::new(),
            bytes: 0,
            state: Value::Null,
            signals: Value::Null,
            away: None,
            moved: None,
        })
    }

    fn wish(&mut self, frequency: f64, mode: &str, sound: bool) {
        let wish = json!({
            "frequency": frequency, "mode": mode, "sound": sound,
            "look": {"low": 144.9e6, "high": 145.9e6, "count": 1024},
        });
        self.socket.send(Message::text(wish.to_string())).unwrap();
    }

    fn sound(&mut self, message: &[u8]) {
        let two = |at: usize| [message[at], message[at + 1]];
        self.level = f32::from(i16::from_le_bytes(two(2))) / 10.0;
        let mut at = 4;
        while at < message.len() {
            let count = u16::from_le_bytes(two(at + 4));
            let wave = match message[at] {
                0 => Wave::Silence(count),
                every => {
                    let codes = message[at + 6..][..count.into()].to_vec();
                    Wave::Small {
                        every,
                        step: message[at + 1],
                        start: i16::from_le_bytes(two(at + 2)),
                        codes,
                    }
                }
            };
            at += 6;
            if message[at - 6] != 0 {
                at += usize::from(count);
            }
            self.decoder.decode(&wave, &mut self.sound);
        }
    }

    /// Reads until this is so.
    fn wait(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{what}: {} {} {}",
                self.state,
                self.sound.len(),
                self.rows.len()
            );
            match self.socket.read() {
                Ok(Message::Binary(bytes)) => {
                    self.bytes += bytes.len();
                    match bytes[0] {
                        1 => self.sound(&bytes),
                        _ => self.rows.push(bytes.to_vec()),
                    }
                }
                Ok(Message::Text(text)) => {
                    let message: Value = serde_json::from_str(&text).unwrap();
                    match message["type"].as_str().unwrap() {
                        "state" => self.state = message,
                        "signals" => self.signals = message,
                        "away" => self.away = message["why"].as_str().map(Into::into),
                        "moved" => self.moved = message["band"].as_u64(),
                        other => panic!("{other}"),
                    }
                }
                _ => {}
            }
        }
    }

    /// How often the last half second goes through zero, as a tone in Hz.
    fn tone(&self) -> f32 {
        let last = &self.sound[self.sound.len() - 24_000..];
        let turns = last
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        turns as f32 * 2.0
    }
}

#[test]
fn a_browser_hears_and_sees_the_band() {
    let station = station("");
    let address = station.page().unwrap();
    let mut browser = Browser::open(address);
    browser.wish(STATION, "NFM", false);
    browser.wait("the picture", |b| b.rows.len() > 8);
    assert!(browser.sound.is_empty(), "nobody has pressed play");
    assert_eq!(browser.state["ready"], true);
    let low = f64::from_le_bytes(browser.rows[8][4..12].try_into().unwrap());
    assert_eq!(low, LOW);

    browser.wish(STATION, "NFM", true);
    browser.wait("the whistle", |b| b.sound.len() > 72_000);
    assert!(
        (950.0..1050.0).contains(&browser.tone()),
        "{}",
        browser.tone()
    );
    assert!((-40.0..-20.0).contains(&browser.level), "{}", browser.level);
    browser.wait("what is on the air", |b| b.signals.is_object());
    let first = &browser.signals["signals"][0];
    assert_eq!(first["mode"], "NFM");
    let place = first["frequency"].as_f64().unwrap();
    assert!((place - STATION).abs() <= 1500.0, "{place}");

    // Light enough for a slow line: less than 100 kbit/s.
    let (start, before) = (Instant::now(), browser.bytes);
    browser.wait("some seconds", |_| start.elapsed() > Duration::from_secs(3));
    let rate = (browser.bytes - before) as f64 * 8.0 / start.elapsed().as_secs_f64();
    assert!((40e3..90e3).contains(&rate), "{rate} bit/s");
    assert_eq!(station.listeners(), 1);
    assert!(station.guests().is_empty(), "visitors are no guests");
}

#[test]
fn a_radio_that_is_not_there_yet_refuses_nothing() {
    // Takes the connection and never says a word.
    let silent = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let station = station_with(format!("sdr://{}", silent.local_addr().unwrap()), "");
    let mut browser = Browser::open(station.page().unwrap());
    browser.wish(STATION, "NFM", true);
    let start = Instant::now();
    browser.wait("a while", |_| start.elapsed() > Duration::from_secs(5));
    assert_eq!(browser.state["ready"], false);
    assert_eq!(browser.state["refused"][0], 0);
    // What is closed is closed without a radio too.
    browser.wish(99.7e6, "WFM", true);
    browser.wait("a refusal", |b| b.state["refused"][1] == "closed");
}

#[test]
fn visitors_hear_only_what_is_open_and_do_not_move_the_band() {
    let station = station("open = [\"145400-145600\"]");
    let mut browser = Browser::open(station.page().unwrap());
    browser.wish(STATION, "NFM", true);
    browser.wait("sound", |b| b.sound.len() > 4800);
    let refused = |b: &Browser| b.state["refused"][0].as_u64().unwrap_or(0);
    for (hz, why) in [(145.7e6, "closed"), (99.7e6, "closed")] {
        let before = refused(&browser);
        browser.wish(hz, "NFM", true);
        browser.wait("a refusal", |b| refused(b) > before);
        assert_eq!(browser.state["refused"][1], why);
        assert_eq!(browser.state["frequency"], STATION, "stays where it was");
    }
    assert_eq!(browser.state["low"], LOW);
    browser.wait("a row", |b| !b.rows.is_empty());
    // The upper end is closed, so nothing changes there, which is written as zeros.
    let row = browser.rows.last().unwrap();
    assert!(row[row.len() - 20..].iter().all(|b| *b == 0), "{row:?}");
}

#[test]
fn an_app_can_take_the_band_and_gives_it_back() {
    let station = station("");
    let mut browser = Browser::open(station.page().unwrap());
    browser.wish(STATION, "NFM", true);
    browser.wait("sound", |b| b.sound.len() > 4800);
    let (engine, _audio) = Engine::start(Settings {
        mode: Mode::Nfm,
        ..Default::default()
    });
    engine.set_access(Access {
        password: PASSWORD.into(),
        name: "Owner".into(),
        ..Default::default()
    });
    engine.set_frequency(435e6);
    engine.connect(&format!("station://{}", station.address()));
    let start = Instant::now();
    let share = loop {
        let status = engine.status();
        let share = status.station.and_then(|s| s.share);
        if status.connection == Connection::Connected
            && let Some(share) = share
        {
            break share;
        }
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(!share.holds, "coming in moves nothing");
    assert_eq!(share.holder.as_deref(), Some("The public page"));
    let count = browser.sound.len();
    browser.wait("sound as before", |b| b.sound.len() > count + 24_000);
    assert_eq!(browser.state["home"], true);

    engine.take_band();
    browser.wait("the owner", |b| b.state["home"] == false);
    engine.set_frequency(435e6);
    browser.wait("another band", |b| {
        b.state["low"].as_f64().is_some_and(|low| low > 400e6)
    });
    drop(engine);
    browser.wait("the old band", |b| b.state["low"] == LOW);
    let count = browser.sound.len();
    browser.wait("sound again", |b| b.sound.len() > count + 48_000);
    assert!((950.0..1050.0).contains(&browser.tone()));
}

#[test]
fn a_full_station_says_so_and_a_place_becomes_free() {
    let station = station("listeners = 2\neach = 9");
    let address = station.page().unwrap();
    let first = Browser::open(address);
    let _second = Browser::open(address);
    let start = Instant::now();
    while station.listeners() < 2 {
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    let mut third = Browser::open(address);
    third.wait("no place", |b| b.away.as_deref() == Some("full"));
    drop(first);
    while station.listeners() == 2 {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut fourth = Browser::open(address);
    fourth.wish(STATION, "NFM", false);
    fourth.wait("a place", |b| b.state["frequency"] == STATION);
}

#[test]
fn the_page_is_small_and_loads_nothing_from_elsewhere() {
    let station = station("");
    let address = station.page().unwrap();
    let (head, page) = get(address, "/", "");
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert!(page.contains("<title>A &lt;b>shack&lt;/b></title>"));
    assert!(page.contains("2 m"));
    let mut size = page.len();
    let parts = page
        .split(['"'])
        .filter(|p| p.starts_with('/') && p.contains('.'));
    for path in parts.chain(["/sound.js", "/waterfall.js", "/words.js"]) {
        let (head, body) = get(address, path, "");
        assert!(head.starts_with("HTTP/1.1 200"), "{path}: {head}");
        assert!(head.contains("content-security-policy: default-src 'self'"));
        let tag = head.lines().find_map(|l| l.strip_prefix("etag: ")).unwrap();
        let (again, _) = get(address, path, &format!("If-None-Match: {tag}\r\n"));
        assert!(again.starts_with("HTTP/1.1 304"), "{again}");
        size += body.len();
    }
    assert!(size < 100_000, "{size} bytes");

    let (_, facts) = get(address, "/station.json", "");
    let facts: Value = serde_json::from_str(&facts).unwrap();
    assert_eq!(facts["callsign"], "Q0ABC");
    assert_eq!(facts["bands"][0]["name"], "2 m");
    assert_eq!(facts["places"], 10);
    assert!(!facts.to_string().contains(PASSWORD));
    // FT8 at 144.174 MHz is outside of this band.
    assert_eq!(facts["bands"][0]["reads"], json!([]));
    let (_, decodes) = get(address, "/decodes.json?band=0&count=5&ask=1", "");
    let decodes: Value = serde_json::from_str(&decodes).unwrap();
    assert_eq!(
        decodes,
        json!({"bands": [{"name": "2 m", "decodes": [], "morse": []}]})
    );
    for path in [
        "/statistics.json",
        "/../Cargo.toml",
        "/station.toml",
        "/listen",
    ] {
        let (head, _) = get(address, path, "");
        assert!(head.starts_with("HTTP/1.1 4"), "{path}: {head}");
    }
}

#[test]
fn a_visitor_goes_back_in_time() {
    let station = station("rewind = 20");
    let address = station.page().unwrap();
    let mut browser = Browser::open_from(address, "192.0.2.1", "").unwrap();
    let mut other = Browser::open_from(address, "192.0.2.2", "").unwrap();
    let wish = |back: Value| {
        let wish = json!({"frequency": STATION, "mode": "NFM", "sound": true, "back": back});
        Message::text(wish.to_string())
    };
    browser.socket.send(wish(Value::Null)).unwrap();
    other.wish(STATION, "NFM", true);
    browser.wait("no sound", |b| b.sound.len() > 3 * 24_000);
    assert_eq!(browser.state["ago"], Value::Null);
    browser.socket.send(wish(json!([1, 2.0]))).unwrap();
    browser.wait("not back", |b| b.state["ago"].as_f64().is_some());
    let ago = browser.state["ago"].as_f64().unwrap();
    assert!((1.0..=3.0).contains(&ago), "{ago}");
    browser.sound.clear();
    browser.wait("the past is silent", |b| b.sound.len() > 24_000);
    assert!((browser.tone() - 1000.0).abs() < 20.0, "{}", browser.tone());
    other.wait("no state", |b| b.state.is_object());
    assert_eq!(other.state["ago"], Value::Null);
    // The same number again is no new wish.
    browser.socket.send(wish(json!([1, 0]))).unwrap();
    browser.socket.send(wish(json!([2, 0]))).unwrap();
    browser.wait("not in the present", |b| b.state["ago"].is_null());
}

/// The websites that may show this in a frame.
fn frames(address: SocketAddr, path: &str) -> String {
    let (head, _) = get(address, path, "");
    assert!(head.starts_with("HTTP/1.1 200"), "{path}: {head}");
    let (_, frames) = head.split_once("frame-ancestors ").unwrap();
    frames.lines().next().unwrap().to_string()
}

#[test]
fn only_named_websites_show_the_receiver() {
    let closed = station("");
    let address = closed.page().unwrap();
    for path in ["/", "/widgets", "/widget/receiver", "/widget/player"] {
        assert_eq!(frames(address, path), "'self'", "{path}");
    }
    for path in ["/widget/card", "/widget/activity", "/widget/decodes"] {
        assert_eq!(frames(address, path), "*", "{path}");
    }
    assert!(Browser::open_from(address, "192.0.2.1", "&site=club.example").is_none());
    drop(closed);

    let open = station("sites = {\"club.example\" = 1, \"school.example\" = 0}");
    let address = open.page().unwrap();
    assert_eq!(frames(address, "/"), "'self'");
    let player = frames(address, "/widget/player");
    for part in ["https://club.example:*", "https://www.school.example:*"] {
        assert!(player.contains(part), "{player}");
    }
    assert!(!player.contains(" *"), "{player}");

    // One place for the club, wherever its listeners are. Others go on.
    let club = "&site=www.club.example";
    let mut first = Browser::open_from(address, "192.0.2.1", club).unwrap();
    first.wish(STATION, "NFM", true);
    first.wait("no sound", |b| b.sound.len() > 4800);
    let mut second = Browser::open_from(address, "192.0.2.2", "&site=club.example").unwrap();
    second.wait("the club has two places", |b| b.away.is_some());
    let school = "&site=school.example";
    let mut third = Browser::open_from(address, "192.0.2.3", school).unwrap();
    third.wish(STATION, "NFM", true);
    third.wait("no sound", |b| b.sound.len() > 4800);
}

#[test]
fn a_widget_shows_what_is_on_the_air_without_a_place() {
    let station = station("");
    let address = station.page().unwrap();
    let part = "/now.json?band=0&low=145400000&high=145600000&count=100";
    let start = Instant::now();
    let now = loop {
        let (head, now) = get(address, part, "");
        assert!(head.contains("access-control-allow-origin: *"), "{head}");
        let now: Value = serde_json::from_str(&now).unwrap();
        if now["bands"][0]["levels"].is_array() {
            break now;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{now}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!((&now["listeners"], &now["places"]), (&json!(0), &json!(10)));
    let levels = now["bands"][0]["levels"].as_array().unwrap();
    let level = |v: &Value| v.as_f64().unwrap_or(-200.0);
    let best = (0..levels.len()).max_by(|a, b| level(&levels[*a]).total_cmp(&level(&levels[*b])));
    let best = best.unwrap() as f64 / levels.len() as f64;
    assert!((best - 0.5).abs() < 0.05, "{best}");
    // Nobody can ask for a picture that is too big, or for nonsense.
    for wrong in [
        "low=145400000&high=145600000&count=999999999",
        "low=1&high=0&count=10",
        "low=145600000&high=145400000&count=10",
        "low=nan&high=inf&count=-1",
        "band=77",
    ] {
        let (head, body) = get(address, &format!("/now.json?band=0&{wrong}"), "");
        assert!(head.starts_with("HTTP/1.1 200"), "{wrong}: {head}");
        assert!(body.len() < 60_000, "{wrong}: {}", body.len());
    }
    let (head, badge) = get(address, "/badge.svg", "");
    assert!(head.contains("image/svg+xml"), "{head}");
    assert!(badge.contains("A &lt;b>shack&lt;/b>"), "{badge}");
    assert!(badge.contains("2 m · 0/10"), "{badge}");
}

#[test]
fn the_owner_sees_who_listens_and_sends_them_away() {
    let station = station("each = 2");
    let page = station.page().unwrap();
    let mut first = Browser::open_for(page, "192.0.2.1");
    first.wish(STATION, "NFM", true);
    first.wait("sound", |b| b.sound.len() > 4800);
    let mut second = Browser::open_for(page, "192.0.2.1");
    second.wish(STATION, "NFM", false);
    second.wait("the picture", |b| !b.rows.is_empty());
    let mut third = Browser::open_for(page, "192.0.2.1");
    third.wait("no place", |b| b.away.as_deref() == Some("many"));
    let mut other = Browser::open_for(page, "192.0.2.2");
    other.wish(STATION, "NFM", false);
    other.wait("the picture", |b| !b.rows.is_empty());

    let address = format!("127.0.0.1:{}", station.address().port());
    let mut office = Office::open(&address, PASSWORD, Default::default(), None).unwrap();
    let mut look = || office.ask("overview", Value::Null).unwrap()["station"]["page"].clone();
    let told = look();
    let first_one = &told["listeners"][0];
    assert_eq!(first_one["address"], "192.0.2.1");
    assert_eq!(first_one["frequency"], STATION);
    assert_eq!(
        (&first_one["sound"], &first_one["band"]),
        (&json!(true), &json!("2 m"))
    );
    assert_eq!(told["listeners"].as_array().unwrap().len(), 3);
    assert_eq!(told["days"][0]["most"], 3);

    let whom = first_one["id"].clone();
    office.ask("block", json!({"whom": whom})).unwrap();
    for browser in [&mut first, &mut second] {
        browser.wait("the end", |b| b.away.as_deref() == Some("blocked"));
    }
    assert!(other.away.is_none());
    let mut again = Browser::open_for(page, "192.0.2.1");
    again.wait("no way in", |b| b.away.as_deref() == Some("blocked"));
    let told = office.ask("overview", Value::Null).unwrap()["station"]["page"].clone();
    assert_eq!(told["blocked"][0]["address"], "192.0.2.1");
    office
        .ask("allow", json!({"address": "192.0.2.1"}))
        .unwrap();
    let mut again = Browser::open_for(page, "192.0.2.1");
    again.wish(STATION, "NFM", false);
    again.wait("the picture", |b| !b.rows.is_empty());
}

/// Writes to the owner as the page does.
fn write(address: SocketAddr, visitor: &str, kind: &str, letter: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    let request = format!(
        "POST /letter HTTP/1.1\r\nHost: here\r\nConnection: close\r\nContent-Type: {kind}\r\n\
         X-Forwarded-For: {visitor}\r\nContent-Length: {}\r\n\r\n{letter}",
        letter.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer.split_whitespace().nth(1).unwrap().into()
}

#[test]
fn a_letter_may_come_in_pieces() {
    let station = station("messages = true");
    let mut stream = TcpStream::connect(station.page().unwrap()).unwrap();
    // Some programs in front of the page send it like this.
    let head = "POST /letter HTTP/1.1\r\nHost: here\r\nConnection: close\r\n\
                Content-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n";
    let parts = "8\r\n{\"text\":\r\n8\r\n\"Hello\"}\r\n0\r\n\r\n";
    stream
        .write_all(format!("{head}{parts}").as_bytes())
        .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
}

#[test]
fn visitors_write_to_the_owner_who_tells_all_something() {
    let station = station("messages = true");
    let page = station.page().unwrap();
    let letter = json!({"name": "Q1ABC", "contact": "", "text": "Nice <i>signal</i>"}).to_string();
    let json = "application/json";
    assert_eq!(write(page, "192.0.2.1", json, &letter), "200");
    // What the form of another website could send.
    assert_eq!(write(page, "192.0.2.1", "text/plain", &letter), "415");
    let long = json!({"text": "x".repeat(900_000)}).to_string();
    assert_eq!(write(page, "192.0.2.1", json, &long), "413");
    assert_eq!(write(page, "192.0.2.1", json, "{}"), "429");

    let address = format!("127.0.0.1:{}", station.address().port());
    let mut office = Office::open(&address, PASSWORD, Default::default(), None).unwrap();
    let mut look = || office.ask("overview", Value::Null).unwrap()["station"]["page"].clone();
    let told = look();
    assert_eq!(told["letters"].as_array().unwrap().len(), 1);
    assert_eq!(told["letters"][0]["text"], "Nice <i>signal</i>");
    // Visitors never see what others wrote.
    assert!(!get(page, "/station.json", "").1.contains("Q1ABC"));
    let id = told["letters"][0]["id"].clone();
    office.ask("remove_letter", json!({"id": id})).unwrap();
    office.ask("remove_letter", json!({"id": id})).unwrap_err();
    let line = json!({"text": "Antenna work"});
    office.ask("notice", line).unwrap();
    let told = office.ask("overview", Value::Null).unwrap()["station"]["page"].clone();
    assert_eq!(told["letters"], json!([]));
    let shown: Value = serde_json::from_str(&get(page, "/station.json", "").1).unwrap();
    assert_eq!(shown["notice"], "Antenna work");
}

#[test]
fn a_club_shows_its_other_stations_and_its_color() {
    let other = station("title = \"Valley\"\nlocator = \"JO31\"");
    let link = format!("http://{}", other.page().unwrap());
    let nobody = "[[station]]\nname = \"Hill\"\nlink = \"http://127.0.0.1:1\"";
    let club = station(&format!(
        "locator = \"JO62\"\ncolor = \"#0000ff\"\ndonate = \"https://example.org/give\"\n\
         [[station]]\nlink = \"{link}\"\n{nobody}"
    ));
    let page = club.page().unwrap();
    let start = Instant::now();
    let told = loop {
        let told = get(page, "/stations.json", "").1;
        let told: Value = serde_json::from_str(&told).unwrap();
        if told["stations"][0]["is_there"] == true {
            break told["stations"].clone();
        }
        assert!(start.elapsed() < Duration::from_secs(30), "{told}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(
        (&told[0]["name"], &told[0]["places"]),
        (&json!("Valley"), &json!(10))
    );
    assert_eq!(told[0]["bands"][0]["name"], "2 m");
    assert!(told[0]["km"].as_f64().unwrap() > 300.0);
    assert_eq!(
        (&told[1]["name"], &told[1]["is_there"]),
        (&json!("Hill"), &json!(false))
    );
    let shown: Value = serde_json::from_str(&get(page, "/station.json", "").1).unwrap();
    assert_eq!(
        (&shown["stations"], &shown["donate"]),
        (&json!(2), &json!("https://example.org/give"))
    );
    // Dark blue cannot be read on the dark page.
    let style = get(page, "/page.css", "").1;
    assert!(style.contains("--link: #") && !style.contains("#0000ff"));
    let alone = other.page().unwrap();
    for path in ["/stations.json", "/stations"] {
        assert!(get(alone, path, "").0.contains("404"), "{path}");
    }
    assert!(get(page, "/stations", "").1.contains("/stations.js"));
    // Those that it names may play this one on their pages, and nobody else.
    assert!(Browser::open_from(page, "192.0.2.1", "&site=127.0.0.1").is_some());
    assert!(Browser::open_from(page, "192.0.2.1", "&site=club.example").is_none());
}

#[test]
fn nobody_writes_where_the_owner_does_not_want_it() {
    let station = station("");
    let page = station.page().unwrap();
    let letter = json!({"text": "Hello"}).to_string();
    let answer = write(page, "192.0.2.1", "application/json", &letter);
    assert!(answer.starts_with('4'), "{answer}");
}

#[test]
fn members_get_the_place_that_is_kept_for_them() {
    let members = "[[members]]\nname = \"Club\"\nplaces = 1\ncode = \"club-2027\"";
    let station = station(&format!("listeners = 2\n{members}"));
    let page = station.page().unwrap();
    assert!(!get(page, "/station.json", "").1.contains("club-2027"));
    let mut guest = Browser::open_for(page, "192.0.2.1");
    guest.wish(STATION, "NFM", false);
    guest.wait("a place", |b| b.state["frequency"] == STATION);
    let mut other = Browser::open_for(page, "192.0.2.2");
    other.wait("the kept place", |b| b.away.as_deref() == Some("full"));
    let mut wrong = Browser::open_from(page, "192.0.2.2", "&code=club-2026").unwrap();
    wrong.wait("the wrong code", |b| b.away.as_deref() == Some("full"));
    let mut member = Browser::open_from(page, "192.0.2.3", "&code=club-2027").unwrap();
    member.wish(STATION, "NFM", false);
    member.wait("the own place", |b| b.state["frequency"] == STATION);
    assert!(guest.away.is_none());
}

#[test]
fn who_asks_for_a_band_of_another_time_hears_where_the_radio_is() {
    let past =
        "[[band]]\nname = \"Last year\"\ncenter = 14185\ntimes = [\"2025-01-03 09:00-10:30 UTC\"]";
    let station = station(past);
    let page = station.page().unwrap();
    let told: Value = serde_json::from_str(&get(page, "/station.json", "").1).unwrap();
    let is_active = |i: usize| told["bands"][i]["active"].clone();
    assert_eq!((is_active(0), is_active(1)), (json!(false), json!(true)));
    let mut browser = Browser::open(page);
    browser.wait("the other band", |b| b.moved == Some(1));
}

/// Asks for another band as the page does.
fn choose(address: SocketAddr, visitor: &str, band: usize) -> Value {
    let mut stream = TcpStream::connect(address).unwrap();
    let request = format!(
        "POST /choose?band={band} HTTP/1.1\r\nHost: here\r\nConnection: close\r\n\
         X-Forwarded-For: {visitor}\r\nContent-Length: 0\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let body = answer.split("\r\n\r\n").nth(1).unwrap();
    serde_json::from_str(body).unwrap()
}

#[test]
fn a_visitor_who_is_alone_chooses_the_band_of_the_radio() {
    let more = "choose = \"alone\"\n[[band]]\nname = \"70 cm\"\ncenter = 433400\nfrequency = 433500\nmode = \"NFM\"";
    let station = station(more);
    let page = station.page().unwrap();
    let told = || -> Value { serde_json::from_str(&get(page, "/station.json", "").1).unwrap() };
    let now = told();
    assert_eq!(now["choose"], "alone", "{now}");
    assert_eq!(now["bands"][0]["active"], true, "{now}");
    assert_eq!(now["bands"][1]["active"], false, "{now}");
    let mut browser = Browser::open(page);
    browser.wait("a place", |b| b.state["ready"] == true);
    let mut other = Browser::open_for(page, "192.0.2.2");
    other.wait("a second place", |b| b.state["listeners"] == 2);
    // Nobody takes the band away from somebody else.
    let refused = choose(page, "192.0.2.1", 1);
    assert_eq!(refused["why"], "others", "{refused}");
    assert_eq!(told()["bands"][0]["active"], true);
    drop(other);
    browser.wait("the other one leaves", |b| b.state["listeners"] == 1);
    let start = Instant::now();
    while told()["bands"][0]["listeners"] != 1 {
        assert!(start.elapsed() < Duration::from_secs(20), "{}", told());
        std::thread::sleep(Duration::from_millis(50));
    }
    let moved = choose(page, "192.0.2.1", 1);
    assert_eq!(moved["moved"], true, "{moved}");
    browser.wait("the band of the visitor", |b| b.moved == Some(1));
    let now = told();
    assert_eq!(now["bands"][1]["active"], true, "{now}");
    assert!(now["bands"][1]["held_until"].is_number(), "{now}");
    // It stays for a while, also for the one who chose it.
    let held = choose(page, "192.0.2.1", 0);
    assert_eq!(held["why"], "held", "{held}");
    assert_eq!(choose(page, "192.0.2.1", 9)["why"], "off");
}

#[test]
fn visitors_choose_no_band_unless_the_owner_wants_it() {
    let past =
        "[[band]]\nname = \"Last year\"\ncenter = 14185\ntimes = [\"2025-01-03 09:00-10:30 UTC\"]";
    let station = station(past);
    let page = station.page().unwrap();
    let told = choose(page, "192.0.2.1", 0);
    assert_eq!(told["why"], "off", "{told}");
    let now: Value = serde_json::from_str(&get(page, "/station.json", "").1).unwrap();
    assert!(now["choose"].is_null(), "{now}");
    assert_eq!(now["bands"][0]["active"], false, "{now}");
}
