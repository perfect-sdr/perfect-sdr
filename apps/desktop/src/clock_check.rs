// SPDX-License-Identifier: MPL-2.0

//! Whether the clock of this device is right, and the clock on the screen.
//!
//! FT8 and FT4 need the time to about a second. A time server on the internet says how far the clock is off, with the
//! simple network time protocol of RFC 4330, and the slots then follow the right time. The clock of the device itself is
//! never changed: that is a matter of the system, and other programs live with it too. Nobody is asked before somebody
//! presses the button or switches it on.

use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use perfect_sdr_wait::arrives;
use serde_json::{Value, json};

use crate::dialogs::Item;
use crate::station::*;

pub const PAGE: &str = "Clock";
pub const SERVER: &str = "Time server";
pub const ITSELF: &str = "Compare the clock by itself";
pub const FOLLOW: &str = "Correct FT8 and FT4";
pub const SHOWN: &str = "Clock shown";
pub const FORMAT: &str = "Clock format";
const STATE: &str = "Clock of this device";
const NOW: &str = "Time now";

pub const LOCAL: &str = "Local time";
const TWELVE: &str = "12 hours";

/// Anyone may ask this one. The tests ask nobody by accident.
const USUAL: &str = match cfg!(test) {
    true => "127.0.0.1:9",
    false => "time.cloudflare.com",
};

pub const OPTIONS: [(&str, &str); 2] = [(SHOWN, "UTC"), (FORMAT, "24 hours")];
pub const TEXTS: [(&str, &str); 1] = [(SERVER, USUAL)];

pub const HELP: &[(&str, &str)] = &[
    (
        STATE,
        "Asks a time server on the internet how far the clock of this device is off. The app never changes the clock. To set it, on Windows open Settings, Time & language, Date & time and press Sync now; on a Mac open System Settings, General, Date & Time and switch on the automatic time; on Linux switch on the automatic time in the settings or enter timedatectl set-ntp true; on an iPhone, iPad or Android device it is in the settings under Date & Time.",
    ),
    (
        SERVER,
        "The computer on the internet that knows the right time, by the protocol NTP. It gets nothing from you but the question. A server of your own network is fine too.",
    ),
    (
        ITSELF,
        "Asks the time server when the app starts and then every hour.",
    ),
    (
        FOLLOW,
        "Moves the slots of FT8 and FT4 by the difference that was found, for reading and for sending. So they work although the clock of this device is off. Without a comparison nothing is moved.",
    ),
    (
        SHOWN,
        "Radio amateurs all over the world use UTC, and the logbook always does. This is only for the clock on the screen.",
    ),
    (
        FORMAT,
        "Whether the clock on the screen shows 16:52 or 4:52 PM.",
    ),
    (
        NOW,
        "The time as the clock on the screen shows it, already corrected if the clock of this device was compared.",
    ),
];

const PORT: u16 = 123;
/// Seconds from 1900, where NTP begins to count, to 1970.
const SINCE_1900: f64 = 2_208_988_800.0;
/// A question or an answer without a signature.
const LENGTH: usize = 48;
/// How long an answer may take.
const PATIENCE: Duration = Duration::from_millis(1500);
/// An answer after this many seconds is good enough: the time in it is off by half of that at most.
const QUICK: f64 = 0.2;
const TRIES: usize = 3;
/// Between two questions of the app itself, and after one without an answer.
const HOUR: Duration = Duration::from_secs(3600);
const AGAIN: Duration = Duration::from_secs(600);
/// If the clock and the time that has passed disagree by this many seconds, somebody has set the clock or the device
/// has slept.
const SET: f64 = 0.3;

/// What a time server said.
#[derive(Clone, Debug)]
struct Answer {
    /// Seconds that the clock is slow, less than 0 if it is fast.
    slow: f64,
    /// Seconds that the question and the answer were on their way.
    way: f64,
    at: Instant,
    clock: SystemTime,
}

#[derive(Default)]
pub struct ClockCheck {
    asked: Option<Receiver<Result<Answer, String>>>,
    found: Option<Answer>,
    problem: Option<String>,
    last: Option<Instant>,
}

impl Answer {
    /// Whether the clock has gone on evenly since then, so that the difference is still the same.
    fn holds(&self, at: Instant, clock: SystemTime) -> bool {
        let passed = at.saturating_duration_since(self.at).as_secs_f64();
        (since(clock) - since(self.clock) - passed).abs() < SET
    }
}

fn since(time: SystemTime) -> f64 {
    let passed = time.duration_since(UNIX_EPOCH);
    passed.map_or(0.0, |d| d.as_secs_f64())
}

/// Where a server is, given as `name`, `name:port` or as a number.
fn places(server: &str) -> Result<Vec<SocketAddr>, String> {
    let server = server.trim();
    let is_number = server.parse::<IpAddr>().is_ok();
    let (name, port) = match server.rsplit_once(':') {
        Some((name, port)) if !is_number => (name, port.parse().ok()),
        _ => (server, Some(PORT)),
    };
    let port = port.filter(|_| !name.is_empty() && !name.contains(char::is_whitespace));
    let port = port.ok_or("The time server needs a name, such as pool.ntp.org")?;
    let found = (name.trim_matches(['[', ']']), port).to_socket_addrs();
    Ok(found.map_err(|e| format!("{name}: {e}"))?.collect())
}

/// Seconds since 1970 of eight bytes in an answer.
fn moment(bytes: &[u8]) -> f64 {
    let number = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    let whole = f64::from(number(0));
    // In 2036 the counter begins again.
    let whole = if whole < 2_147_483_648.0 {
        whole + 4_294_967_296.0
    } else {
        whole
    };
    whole - SINCE_1900 + f64::from(number(4)) / 4_294_967_296.0
}

/// The question. Instead of the time it has a number that only the right answer can repeat, so nobody learns what the
/// clock here says.
fn question(mark: [u8; 8]) -> [u8; LENGTH] {
    let mut bytes = [0; LENGTH];
    // Version 4, from somebody who only asks.
    bytes[0] = 4 << 3 | 3;
    bytes[40..].copy_from_slice(&mark);
    bytes
}

/// Reads an answer that arrived for a question. Nothing if it belongs to something else.
fn read(bytes: &[u8], mark: [u8; 8], sent: f64, got: f64) -> Option<Result<(f64, f64), String>> {
    if bytes.len() < LENGTH || bytes[24..32] != mark || bytes[0] & 7 != 4 {
        return None;
    }
    let stratum = bytes[1];
    if stratum == 0 {
        return Some(Err("The time server does not want to be asked now".into()));
    }
    // The upper two bits are set until it knows the time itself.
    if stratum > 15 || bytes[0] >> 6 == 3 || bytes[40..48] == [0; 8] {
        return Some(Err("The time server does not know the time".into()));
    }
    let (arrived, left) = (moment(&bytes[32..40]), moment(&bytes[40..48]));
    let slow = ((arrived - sent) + (left - got)) / 2.0;
    Some(Ok((slow, (got - sent) - (left - arrived))))
}

/// Asks once.
fn ask_once(socket: &UdpSocket) -> Result<Answer, String> {
    let words = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::WouldBlock => "The time server does not answer".to_string(),
        _ => format!("The time server cannot be reached: {e}"),
    };
    let random = ring::rand::SystemRandom::new();
    let mark: [u8; 8] = ring::rand::generate(&random)
        .map_err(|_| "No random number")?
        .expose();
    let (at, clock) = (Instant::now(), SystemTime::now());
    socket.send(&question(mark)).map_err(words)?;
    let mut bytes = [0; 512];
    loop {
        let left = PATIENCE.saturating_sub(at.elapsed());
        arrives(socket, left).map_err(words)?;
        let length = socket.recv(&mut bytes).map_err(words)?;
        // Counted without the clock, which may be set at this very moment.
        let sent = since(clock);
        let got = sent + at.elapsed().as_secs_f64();
        if let Some(read) = read(&bytes[..length], mark, sent, got) {
            let (slow, way) = read?;
            return Ok(Answer {
                slow,
                way,
                at,
                clock,
            });
        }
    }
}

/// Asks a server, again if the answer was long on its way. The quickest one counts.
fn ask(server: &str) -> Result<Answer, String> {
    let mut best: Option<Answer> = None;
    let mut problem = "The time server has no address".to_string();
    for place in places(server)?.into_iter().take(2) {
        let own = match place.is_ipv4() {
            true => "0.0.0.0:0",
            false => "[::]:0",
        };
        let socket = UdpSocket::bind(own).and_then(|s| s.connect(place).map(|()| s));
        let socket = match socket {
            Ok(socket) => socket,
            Err(e) => {
                problem = format!("The time server cannot be reached: {e}");
                continue;
            }
        };
        for _ in 0..TRIES {
            match ask_once(&socket) {
                Ok(answer) => {
                    let quick = answer.way < QUICK;
                    if best.as_ref().is_none_or(|b| answer.way < b.way) {
                        best = Some(answer);
                    }
                    if quick {
                        break;
                    }
                }
                Err(e) => {
                    problem = e;
                    break;
                }
            }
        }
        if best.is_some() {
            break;
        }
    }
    best.ok_or(problem)
}

/// Says why this cannot be the text of a field, if it is one of this file.
pub fn check(field: &str, text: &str) -> Result<(), String> {
    let text = text.trim();
    match field == SERVER && (text.is_empty() || text.contains(char::is_whitespace)) {
        true => Err("The time server needs a name, such as pool.ntp.org".into()),
        false => Ok(()),
    }
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    match name {
        SHOWN => Some(vec!["UTC", LOCAL]),
        FORMAT => Some(vec!["24 hours", TWELVE]),
        _ => None,
    }
}

/// A difference in words that fit behind "is".
fn apart(slow: f64) -> String {
    let how = if slow > 0.0 { "behind" } else { "ahead" };
    match slow.abs() {
        s if s < 0.05 => "right".into(),
        s if s < 10.0 => format!("{s:.1} s {how}"),
        s if s < 600.0 => format!("{s:.0} s {how}"),
        s => format!("{:.0} min {how}", s / 60.0),
    }
}

/// Hours and minutes, and what kind of time it is.
fn face(time: f64, zone: Option<&TimeZone>, twelve: bool) -> String {
    let local = zone.and_then(|zone| {
        let at = Timestamp::from_second(time as i64).ok()?;
        let info = zone.to_offset_info(at);
        let seconds = f64::from(info.offset().seconds());
        Some((seconds, info.abbreviation().to_string()))
    });
    let (more, name) = local.unwrap_or((0.0, "UTC".into()));
    let minutes = ((time + more) / 60.0) as u64;
    let (hour, minute) = (minutes / 60 % 24, minutes % 60);
    match twelve {
        true => {
            let half = if hour < 12 { "AM" } else { "PM" };
            format!("{}:{minute:02} {half} {name}", (hour + 11) % 12 + 1)
        }
        false => format!("{hour:02}:{minute:02} {name}"),
    }
}

/// What there is to compare, for the View sheet of the FT8 screen.
pub fn comparing() -> Vec<(&'static str, Item)> {
    vec![
        (
            STATE,
            Item::State(Station::clock_words, Station::clock_deed),
        ),
        (FOLLOW, Item::Check),
    ]
}

/// The page of the settings.
pub fn settings() -> Vec<(&'static str, Item)> {
    let mut all = vec![
        (NOW, Item::State(Station::clock_face, |_| None)),
        (SHOWN, Item::Options),
        (FORMAT, Item::Options),
        ("Internet time", Item::Heading),
    ];
    all.extend(comparing());
    all.extend([(SERVER, Item::Text(USUAL)), (ITSELF, Item::Check)]);
    all
}

impl Station {
    /// Asks the time server, unless it is being asked already.
    pub fn compare_clock(&mut self) {
        if self.clock.asked.is_some() {
            return;
        }
        let (tell, asked) = channel();
        let server = self.text(SERVER).to_string();
        let thread = std::thread::Builder::new().name("time server".into());
        let started = thread.spawn(move || {
            let _ = tell.send(ask(&server));
        });
        self.clock.last = Some(Instant::now());
        match started {
            Ok(_) => self.clock.asked = Some(asked),
            Err(e) => self.clock.problem = Some(e.to_string()),
        }
    }

    /// Takes what the time server said, asks it by itself and lets the slots follow. Runs with every tick.
    pub fn follow_clock(&mut self) {
        let answer = self.clock.asked.as_ref().map(Receiver::try_recv);
        match answer {
            Some(Ok(answer)) => {
                self.clock.asked = None;
                self.ft8.late = None;
                match answer {
                    Ok(found) => {
                        self.clock.problem = None;
                        self.clock.found = Some(found);
                    }
                    Err(e) => {
                        log::warn!(target: "clock", "{e}");
                        self.clock.problem = Some(e);
                    }
                }
            }
            Some(Err(TryRecvError::Disconnected)) => self.clock.asked = None,
            _ => {}
        }
        if !self.ticks.is_multiple_of(20) {
            return;
        }
        let (at, clock) = (Instant::now(), SystemTime::now());
        if self
            .clock
            .found
            .as_ref()
            .is_some_and(|f| !f.holds(at, clock))
        {
            self.clock.found = None;
            self.clock.last = None;
            self.ft8.late = None;
        }
        let pause = match self.clock.problem {
            Some(_) => AGAIN,
            None => HOUR,
        };
        if self.is_on(ITSELF) && self.clock.last.is_none_or(|l| l.elapsed() > pause) {
            self.compare_clock();
        }
        let slow = self.slow();
        for radio in &self.radios {
            if let Source::Live { engine, .. } = &radio.source {
                engine.correct_clock(slow);
            }
        }
    }

    /// Seconds that are added to the clock of this device. 0 without a comparison, or if nobody wants it.
    fn slow(&self) -> f64 {
        let found = self.clock.found.as_ref().filter(|_| self.is_on(FOLLOW));
        found.map_or(0.0, |f| f.slow)
    }

    /// Seconds since 1970 by the corrected clock.
    pub fn true_now(&self) -> f64 {
        now() + self.slow()
    }

    /// Seconds that the clock is ahead and nothing corrects, if that is known.
    pub fn clock_ahead(&self) -> Option<f32> {
        let found = self.clock.found.as_ref().filter(|_| !self.is_on(FOLLOW));
        found.map(|f| -f.slow as f32)
    }

    /// The clock on the screen.
    pub fn clock_face(&self) -> String {
        let zone = match self.option(SHOWN) {
            LOCAL => TimeZone::try_system().ok(),
            _ => None,
        };
        face(
            self.true_now(),
            zone.as_ref(),
            self.option(FORMAT) == TWELVE,
        )
    }

    pub fn clock_words(&self) -> String {
        if self.clock.asked.is_some() {
            return "Asking the time server".into();
        }
        if let Some(problem) = &self.clock.problem {
            return problem.clone();
        }
        let Some(found) = &self.clock.found else {
            return "Not compared yet".into();
        };
        let apart = apart(found.slow);
        match self.is_on(FOLLOW) && apart != "right" {
            true => format!("It is {apart}, corrected here"),
            false => format!("It is {apart}"),
        }
    }

    fn clock_deed(&self) -> Option<crate::dialogs::Deed> {
        let free = self.clock.asked.is_none();
        free.then_some(("Compare now", Station::compare_clock))
    }

    pub fn clock_state(&self) -> Value {
        let found = self.clock.found.as_ref();
        let round = |s: f64| (s * 1000.0).round() / 1000.0;
        json!({
            "shown": self.clock_face(),
            "seconds_behind": found.map(|f| round(f.slow)),
            "uncertain_s": found.map(|f| round(f.way.max(0.0) / 2.0)),
            "corrected": found.is_some() && self.is_on(FOLLOW),
            "asking": self.clock.asked.is_some(),
            "problem": self.clock.problem,
        })
    }
}

/// A time server that says what a test wants, until it is dropped.
#[cfg(test)]
pub mod server {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

    use super::*;

    pub struct Server {
        pub place: String,
        pub asked: Arc<AtomicUsize>,
        end: Arc<AtomicBool>,
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.end.store(true, Relaxed);
        }
    }

    /// Eight bytes of a time since 1970.
    pub fn stamp(time: f64) -> [u8; 8] {
        let time = time + SINCE_1900;
        let whole = (time.floor() as u64 % (1 << 32)) as u32;
        let part = (time.fract() * 4_294_967_296.0) as u32;
        let mut bytes = [0; 8];
        bytes[..4].copy_from_slice(&whole.to_be_bytes());
        bytes[4..].copy_from_slice(&part.to_be_bytes());
        bytes
    }

    pub fn answer(question: &[u8], stratum: u8, time: f64) -> [u8; LENGTH] {
        let mut bytes = [0; LENGTH];
        bytes[..2].copy_from_slice(&[4 << 3 | 4, stratum]);
        bytes[24..32].copy_from_slice(&question[40..48]);
        bytes[32..40].copy_from_slice(&stamp(time));
        bytes[40..48].copy_from_slice(&stamp(time));
        bytes
    }

    /// Its clock is this many seconds ahead of the one here.
    pub fn start(ahead: f64, stratum: u8) -> Server {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let place = socket.local_addr().unwrap().to_string();
        let server = Server {
            place,
            asked: Arc::default(),
            end: Arc::default(),
        };
        let (asked, end) = (server.asked.clone(), server.end.clone());
        std::thread::spawn(move || {
            let mut bytes = [0; 512];
            while !end.load(Relaxed) {
                if arrives(&socket, Duration::from_millis(50)).is_err() {
                    continue;
                }
                let Ok((length, from)) = socket.recv_from(&mut bytes) else {
                    continue;
                };
                assert_eq!((length, bytes[0]), (LENGTH, 0x23));
                // Nothing in the question says anything about who asks.
                assert!(bytes[1..40].iter().all(|b| *b == 0));
                asked.fetch_add(1, Relaxed);
                // Somebody else's answer comes first.
                let mut wrong = answer(&bytes, 2, 0.0);
                wrong[24] ^= 1;
                let _ = socket.send_to(&wrong, from);
                let right = answer(&bytes, stratum, now() + ahead);
                let _ = socket.send_to(&right, from);
            }
        });
        server
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_says_how_far_the_clock_is_off() {
        let mark = [1, 2, 3, 4, 5, 6, 7, 8];
        let asked = question(mark);
        assert_eq!((asked[0], &asked[40..]), (0x23, &mark[..]));
        // On its way for 0.2 s each time, to a server that is 3 s ahead.
        let sent = 1_798_000_000.0;
        let bytes = server::answer(&asked, 1, sent + 3.2);
        let (slow, way) = read(&bytes, mark, sent, sent + 0.4).unwrap().unwrap();
        assert!((slow - 3.0).abs() < 1e-5 && (way - 0.4).abs() < 1e-5);
        assert!(read(&bytes, [0; 8], sent, sent).is_none());
        assert!(read(&bytes[..40], mark, sent, sent).is_none());
        assert!(read(&asked, mark, sent, sent).is_none());
        for stratum in [0, 16] {
            let bytes = server::answer(&asked, stratum, sent);
            assert!(read(&bytes, mark, sent, sent).unwrap().is_err());
        }
        // After the counter has begun again in 2036.
        let later = 2_100_000_000.25;
        assert_eq!(moment(&server::stamp(later)), later);
    }

    #[test]
    fn asks_a_server() {
        let right = server::start(-2.5, 2);
        let answer = ask(&right.place).unwrap();
        assert!((answer.slow + 2.5).abs() < 0.2, "{answer:?}");
        let tired = server::start(0.0, 0);
        assert!(ask(&tired.place).unwrap_err().contains("does not want"));
        for wrong in ["", "a b", "name:port", ":123"] {
            assert!(places(wrong).is_err(), "{wrong}");
        }
        assert_eq!(places("127.0.0.1").unwrap()[0].port(), PORT);
        assert_eq!(places("::1").unwrap()[0].port(), PORT);
        assert_eq!(places("[::1]:77").unwrap()[0].port(), 77);
    }

    #[test]
    fn a_clock_that_was_set_has_to_be_compared_again() {
        let answer = Answer {
            slow: 1.0,
            way: 0.0,
            at: Instant::now(),
            clock: SystemTime::now(),
        };
        let later = |real: f32, clock: f32| {
            let (real, clock) = (
                Duration::from_secs_f32(real),
                Duration::from_secs_f32(clock),
            );
            answer.holds(answer.at + real, answer.clock + clock)
        };
        assert!(later(100.0, 100.1));
        assert!(!later(100.0, 101.0) && !later(100.0, 99.0));
    }

    #[test]
    fn shows_every_kind_of_time() {
        // 24 December 2026, 00:45 UTC.
        let time = 1_798_073_157.0;
        let zone = TimeZone::fixed(jiff::tz::offset(3));
        assert_eq!(face(time, None, false), "00:45 UTC");
        assert_eq!(face(time, None, true), "12:45 AM UTC");
        assert_eq!(face(time + 43_200.0, None, true), "12:45 PM UTC");
        assert_eq!(face(time, Some(&zone), false), "03:45 +03");
        assert_eq!(face(time, Some(&zone), true), "3:45 AM +03");
    }

    #[test]
    fn says_how_far_it_is_off() {
        assert_eq!(apart(0.01), "right");
        assert_eq!(apart(2.31), "2.3 s behind");
        assert_eq!(apart(-75.0), "75 s ahead");
        assert_eq!(apart(3600.0), "60 min behind");
    }
}
