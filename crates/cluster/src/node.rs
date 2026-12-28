// SPDX-License-Identifier: MPL-2.0

//! The connection to a DX cluster: a telnet server that wants a callsign and then sends a line for every spot.
//!
//! A thread of its own signs in, reads, and connects again after a while if the connection breaks. Clusters are run by
//! radio amateurs at home, so the breaks between two attempts become longer.
//!
//! HamAlert, which asks for a password, and the servers of the Reverse Beacon Network speak the same way but take
//! hardly any commands, so they get none.

use std::collections::VecDeque;
use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use perfect_sdr_wait::arrives;

use crate::line::is_fresh;
use crate::{Bulletin, Software, Spot, read_bulletin, read_line};

/// The port of most nodes.
const PORT: u16 = 7300;
const PATIENCE: Duration = Duration::from_secs(15);
/// How often the thread looks whether there is something to send or it has to end.
const LOOK: Duration = Duration::from_millis(100);
/// Lines of the node that are kept to be read.
const LINES: usize = 1000;
/// Spots that wait for the app. It takes them many times a second.
const WAITING: usize = 5000;
/// A longer line is no line.
const LONGEST: usize = 2000;
/// Letters in the comment of a spot. Most nodes cut longer ones.
pub const COMMENT_MOST: usize = 30;
/// The highest number behind a callsign that is tried by itself.
const LAST_SSID: u8 = 9;

/// Times that tests make shorter.
#[derive(Clone, Copy)]
struct Times {
    /// A node that does not ask gets the callsign after this time.
    unasked: Duration,
    /// Before the first new attempt. It doubles each time, up to the longest.
    pause: Duration,
    longest: Duration,
    /// After so much silence an empty line shows whether anybody is still there.
    silence: Duration,
    /// So long a node may take to say what software it is, or to ask for the callsign with two lines.
    settle: Duration,
    /// Spots that come so soon after asking for the last ones are no news.
    first: Duration,
}

const TIMES: Times = Times {
    unasked: Duration::from_secs(5),
    pause: Duration::from_secs(10),
    longest: Duration::from_secs(600),
    silence: Duration::from_secs(300),
    settle: Duration::from_secs(3),
    first: Duration::from_secs(5),
};

/// What is needed to sign in, and what the node is told then.
#[derive(Clone, PartialEq, Default)]
pub struct Login {
    /// host or host:port.
    pub address: String,
    /// One such as DL/Q1ABC/P is sent as Q1ABC, because nodes want no slashes.
    pub call: String,
    /// The number behind the callsign, as in Q1ABC-2, which lets several programs use the same node.
    pub ssid: Option<u8>,
    /// Empty if there is none.
    pub password: String,
    /// Sent after everything else, for example `accept/spots on hf`.
    pub commands: Vec<String>,
    pub first: First,
    pub person: Person,
    /// Whether the node shall send the spots of automatic receivers.
    pub skimmers: bool,
    /// Whether the next number behind the callsign is tried if somebody with the same one is connected already.
    pub next_ssid: bool,
}

/// How many of the last ones a node is asked for after signing in.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct First {
    pub spots: u16,
    /// Only the spots that the own filter on the node lets through.
    pub mine: bool,
    pub announcements: u16,
    pub wwv: u16,
    pub wcy: u16,
}

/// What others can see about the user on the node. Whatever is empty is not sent.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Person {
    pub name: String,
    pub qth: String,
    /// The locator.
    pub grid: String,
}

impl Login {
    /// Whether a connection made with the other one can stay. [`Node::set_skimmers`] does the rest.
    pub fn same_connection(&self, other: &Self) -> bool {
        let other = Self {
            skimmers: self.skimmers,
            ..other.clone()
        };
        *self == other
    }

    /// Q1ABC-2
    fn name(&self, place: Place, ssid: Option<u8>) -> String {
        let call = self.call.trim();
        if place == Place::HamAlert {
            return call.into();
        }
        let (call, typed) = split_ssid(call);
        let call = plain_call(call).to_ascii_uppercase();
        match ssid.or(typed).filter(|n| *n > 0) {
            Some(ssid) => format!("{call}-{ssid}"),
            None => call,
        }
    }
}

/// The password stays out of every log.
impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Login")
            .field("address", &self.address)
            .field("call", &self.call)
            .field("ssid", &self.ssid)
            .field("password", &!self.password.is_empty())
            .field("commands", &self.commands.len())
            .field("first", &self.first)
            .field("person", &self.person)
            .field("skimmers", &self.skimmers)
            .field("next_ssid", &self.next_ssid)
            .finish()
    }
}

fn split_ssid(call: &str) -> (&str, Option<u8>) {
    match call.rsplit_once('-') {
        Some((before, number)) if number.parse::<u8>().is_ok() => (before, number.parse().ok()),
        _ => (call, None),
    }
}

/// The part of DL/Q1ABC/P that is most like a whole callsign.
fn plain_call(call: &str) -> &str {
    let worth = |part: &&str| {
        let letter = part.ends_with(|c: char| c.is_ascii_alphabetic());
        (crate::is_call(part), letter, part.len())
    };
    call.split('/').max_by_key(worth).unwrap_or(call)
}

/// Services that are no DX cluster are known by their address.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Cluster,
    /// Only knows `sh/dx N`.
    HamAlert,
    /// The servers of the Reverse Beacon Network take no commands.
    Beacons,
}

impl Place {
    fn at(address: &str) -> Self {
        let address = whole_address(address).to_lowercase();
        let host = address.rsplit_once(':').map_or("", |a| a.0);
        let is = |name: &str| host == name || host.ends_with(&format!(".{name}"));
        if is("hamalert.org") {
            Place::HamAlert
        } else if is("reversebeacon.net") {
            Place::Beacons
        } else {
            Place::Cluster
        }
    }
}

/// With the usual port if there is none. "host 7300" and "telnet://host:7300" are the same as "host:7300".
fn whole_address(address: &str) -> String {
    let address = address.trim();
    let address = address.strip_prefix("telnet://").unwrap_or(address);
    let address = address.trim_end_matches('/');
    let address = address.split_whitespace().collect::<Vec<_>>().join(":");
    match address.rsplit_once(':') {
        Some((_, port)) if port.parse::<u16>().is_ok() => address,
        _ => format!("{address}:{PORT}"),
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Connecting,
    /// Connected, but the node has not let us in yet.
    SigningIn,
    Connected,
    /// Tries again by itself later.
    Waiting(String),
    /// It makes no sense to try again.
    Refused(String),
}

struct Shared {
    state: State,
    spots: Vec<Spot>,
    /// Spots that are no news.
    first: Vec<Spot>,
    bulletins: Vec<Bulletin>,
    lines: VecDeque<String>,
    /// All lines since the start.
    count: u64,
    software: Option<Software>,
    /// The callsign that was sent, with its number.
    name: String,
    skimmers: bool,
    /// Whether somebody chose that while the node could not be told.
    chosen: bool,
    /// Whether the first commands are sent.
    settled: bool,
    /// Lines to be sent.
    sends: Vec<String>,
}

/// Runs until dropped.
pub struct Node {
    login: Login,
    place: Place,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Node {
    pub fn start(login: Login) -> Self {
        let place = Place::at(&login.address);
        Self::start_at(place, login, TIMES)
    }

    fn start_at(place: Place, login: Login, times: Times) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            state: State::Connecting,
            spots: Vec::new(),
            first: Vec::new(),
            bulletins: Vec::new(),
            lines: VecDeque::new(),
            count: 0,
            software: None,
            name: login.name(place, login.ssid),
            skimmers: login.skimmers,
            chosen: false,
            settled: false,
            sends: Vec::new(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let node = Self {
            login: login.clone(),
            place,
            shared: shared.clone(),
            stop: stop.clone(),
        };
        let run = move || {
            Run {
                ssid: login.ssid.or(split_ssid(&login.call).1),
                login,
                place,
                times,
                shared,
                stop,
            }
            .run()
        };
        let thread = std::thread::Builder::new()
            .name("cluster".into())
            .spawn(run);
        if let Err(e) = thread {
            lock(&node.shared).state = State::Refused(e.to_string());
        }
        node
    }

    pub fn login(&self) -> &Login {
        &self.login
    }

    /// Whether this is a server of the Reverse Beacon Network, which has only what skimmers hear and takes no commands.
    pub fn is_beacons(&self) -> bool {
        Place::at(&self.login.address) == Place::Beacons
    }

    pub fn state(&self) -> State {
        lock(&self.shared).state.clone()
    }

    /// What the node says that it runs on.
    pub fn software(&self) -> Option<Software> {
        lock(&self.shared).software
    }

    /// The callsign that signs in, such as Q1ABC-2.
    pub fn name(&self) -> String {
        lock(&self.shared).name.clone()
    }

    /// The new spots since the last call. Those that somebody asked for are in [`Node::take_first`] instead.
    pub fn take_spots(&self) -> Vec<Spot> {
        std::mem::take(&mut lock(&self.shared).spots)
    }

    /// Earlier spots since the last call, which are to be shown but are no reason for an alarm: rows of a list, as
    /// the answer to `sh/dx`, and whatever comes in the first seconds after asking for [`First::spots`].
    pub fn take_first(&self) -> Vec<Spot> {
        std::mem::take(&mut lock(&self.shared).first)
    }

    /// Announcements and reports about the sun since the last call. Those of a list have their own, earlier time.
    pub fn take_bulletins(&self) -> Vec<Bulletin> {
        std::mem::take(&mut lock(&self.shared).bulletins)
    }

    /// The last lines of the node, also those that are no spots.
    pub fn lines(&self) -> Vec<String> {
        lock(&self.shared).lines.iter().cloned().collect()
    }

    /// How many lines there were since the start. If it is another number than before, [`Node::lines`] has news.
    pub fn line_count(&self) -> u64 {
        lock(&self.shared).count
    }

    pub fn skimmers(&self) -> bool {
        lock(&self.shared).skimmers
    }

    /// Turns the spots of automatic receivers on or off, at once or after signing in.
    pub fn set_skimmers(&self, on: bool) {
        let mut shared = lock(&self.shared);
        if shared.skimmers == on {
            return;
        }
        shared.skimmers = on;
        if self.place != Place::Cluster {
            return;
        }
        match shared.settled {
            true => {
                let command = skimmer_command(shared.software, on);
                shared.sends.push(command.into());
            }
            false => shared.chosen = true,
        }
    }

    /// Sends a command, such as `sh/dx 20`.
    pub fn send(&self, line: &str) -> Result<(), String> {
        let line = line.trim();
        if line.is_empty() || line.chars().any(char::is_control) {
            return Err("A command is one line of text".into());
        }
        if self.place == Place::Beacons {
            return Err("This server takes no commands".into());
        }
        let mut shared = lock(&self.shared);
        if shared.state != State::Connected {
            return Err("The cluster is not connected".into());
        }
        shared.sends.push(line.into());
        Ok(())
    }

    /// Tells all others about a station.
    pub fn spot(&self, frequency: f64, call: &str, comment: &str) -> Result<(), String> {
        self.spot_split(frequency, None, call, comment)
    }

    /// The same for a station that listens somewhere else, which then stands at the beginning of the comment.
    /// The comment is cut after [`COMMENT_MOST`] letters.
    pub fn spot_split(
        &self,
        frequency: f64,
        qsx: Option<f64>,
        call: &str,
        comment: &str,
    ) -> Result<(), String> {
        self.may_tell()?;
        let call = call.trim().to_uppercase();
        if !crate::is_call(&call) {
            return Err(format!("{call} is no callsign"));
        }
        if crate::band_at(frequency).is_none() {
            return Err("Only stations in an amateur band are spotted".into());
        }
        if qsx.is_some_and(|q| crate::band_at(q).is_none()) {
            return Err("The station has to listen in an amateur band".into());
        }
        let qsx = qsx.map(|q| format!("QSX {:.1}", q / 1e3));
        let words = qsx.iter().map(String::as_str);
        let words = words.chain(comment.split_whitespace());
        let comment: String = words.collect::<Vec<_>>().join(" ");
        let comment: String = comment.chars().take(COMMENT_MOST).collect();
        self.send(&format!("DX {:.1} {call} {comment}", frequency / 1e3))
    }

    /// Says something to everybody on this node, or on all of them.
    pub fn announce(&self, text: &str, everywhere: bool) -> Result<(), String> {
        self.may_tell()?;
        let text = text.trim();
        if text.is_empty() {
            return Err("An announcement needs a text".into());
        }
        let first = text.split_whitespace().next().unwrap_or_default();
        if !everywhere && first.eq_ignore_ascii_case("full") {
            return Err("An announcement that begins with Full would go to all nodes".into());
        }
        let software = self.software().unwrap_or(Software::Spider);
        self.send(&format!("{} {text}", software.announce(everywhere)))
    }

    fn may_tell(&self) -> Result<(), String> {
        match self.place {
            Place::Cluster => Ok(()),
            _ => Err("Nothing can be sent to others over this server".into()),
        }
    }
}

/// DXSpider and CC Cluster understand the same for a node that does not say what it is.
fn skimmer_command(software: Option<Software>, on: bool) -> &'static str {
    software.unwrap_or(Software::Spider).skimmers(on)
}

impl Drop for Node {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Why a connection ended.
enum End {
    /// Trying again can help.
    Broken(String),
    Refused(String),
    /// Somebody with the same callsign is connected already.
    Taken(String),
}

impl From<std::io::Error> for End {
    fn from(e: std::io::Error) -> Self {
        End::Broken(e.to_string())
    }
}

struct Run {
    login: Login,
    place: Place,
    /// The number behind the callsign that is tried now.
    ssid: Option<u8>,
    times: Times,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

/// How far signing in is.
#[derive(Default)]
struct Progress {
    /// When the callsign was sent.
    named: Option<Instant>,
    password: bool,
    /// Whether the node said anything after the callsign.
    answered: bool,
    /// When the node let us in.
    inside: Option<Instant>,
    /// When the first commands were sent.
    settled: Option<Instant>,
    /// The last line which said that the callsign is taken, and when.
    taken: Option<(String, Instant)>,
}

impl Run {
    fn is_over(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn set(&self, state: State) {
        lock(&self.shared).state = state;
    }

    fn name(&self) -> String {
        self.login.name(self.place, self.ssid)
    }

    fn run(mut self) {
        let mut pause = self.times.pause;
        let begin = self.ssid;
        while !self.is_over() {
            {
                let mut shared = lock(&self.shared);
                shared.state = State::Connecting;
                shared.name = self.name();
                shared.software = None;
                shared.settled = false;
            }
            let begun = Instant::now();
            let end = match self.connect() {
                Ok(stream) => self.talk(stream),
                Err(e) => Err(End::Broken(e)),
            };
            let why = match end {
                Ok(()) => return,
                Err(End::Refused(why)) => return self.set(State::Refused(why)),
                Err(End::Broken(why)) => why,
                Err(End::Taken(why)) => {
                    let next = self.ssid.unwrap_or(0) + 1;
                    if self.may_try(next) {
                        self.ssid = Some(next);
                        let mut shared = lock(&self.shared);
                        shared.sends.clear();
                        continue;
                    }
                    self.ssid = begin;
                    why
                }
            };
            // It worked for a long time, so this is something new.
            if begun.elapsed() > self.times.longest {
                pause = self.times.pause;
            }
            {
                let mut shared = lock(&self.shared);
                shared.state = State::Waiting(why);
                shared.settled = false;
                shared.sends.clear();
            }
            let until = Instant::now() + pause;
            while Instant::now() < until {
                if self.is_over() {
                    return;
                }
                std::thread::sleep(LOOK.min(pause));
            }
            pause = (pause * 2).min(self.times.longest);
        }
    }

    fn may_try(&self, ssid: u8) -> bool {
        self.login.next_ssid && self.place != Place::HamAlert && ssid <= LAST_SSID
    }

    fn connect(&self) -> Result<TcpStream, String> {
        let address = whole_address(&self.login.address);
        let mut problem = format!("{address} is not known");
        for place in address.to_socket_addrs().map_err(|e| e.to_string())? {
            match TcpStream::connect_timeout(&place, PATIENCE) {
                Ok(stream) => return Ok(stream),
                Err(e) => problem = e.to_string(),
            }
            if self.is_over() {
                break;
            }
        }
        Err(problem)
    }

    /// Signs in and reads until the connection breaks or nobody wants it any more.
    fn talk(&self, mut stream: TcpStream) -> Result<(), End> {
        stream.set_write_timeout(Some(PATIENCE))?;
        self.set(State::SigningIn);
        let mut telnet = Telnet::default();
        // What came of a line that is not complete yet.
        let mut begun: Vec<u8> = Vec::new();
        let mut last = Instant::now();
        let connected = Instant::now();
        let mut progress = Progress::default();
        let mut buffer = [0; 4096];
        while !self.is_over() {
            let count = match arrives(&stream, LOOK).and_then(|()| stream.read(&mut buffer)) {
                Ok(0) => return Err(self.closed(&progress)),
                Ok(count) => count,
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => 0,
                Err(e) if e.kind() == ErrorKind::Interrupted => 0,
                // Some nodes break the connection right behind their last words.
                Err(e) => match self.closed(&progress) {
                    End::Taken(why) => return Err(End::Taken(why)),
                    _ => return Err(e.into()),
                },
            };
            if count > 0 {
                last = Instant::now();
                let answer = telnet.read(&buffer[..count], &mut begun);
                stream.write_all(&answer)?;
            }
            while let Some(end) = begun.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = begun.drain(..=end).collect();
                self.take(&String::from_utf8_lossy(&line), &mut progress)?;
            }
            if begun.len() > LONGEST {
                begun.clear();
            }

            // A question stands at the end, without a new line behind it.
            let question = String::from_utf8_lossy(&begun).trim().to_lowercase();
            if let Some(software) = Software::of_prompt(&question) {
                lock(&self.shared).software = Some(software);
            }
            if question.ends_with("password:") && progress.settled.is_none() {
                if self.login.password.is_empty() {
                    let why = "This cluster wants a password for your callsign. Add it or choose another cluster";
                    return Err(End::Refused(why.into()));
                }
                if progress.password {
                    return Err(End::Refused(
                        "The cluster does not accept the password".into(),
                    ));
                }
                stream.write_all(format!("{}\r\n", self.login.password).as_bytes())?;
                progress.password = true;
                self.keep(&question);
                begun.clear();
                continue;
            }
            if progress.inside.is_none() {
                self.sign_in(&mut stream, &mut begun, &question, connected, &mut progress)?;
                continue;
            }
            if progress.settled.is_none() {
                self.settle(&mut progress);
            }
            let sends = match progress.settled {
                Some(_) => std::mem::take(&mut lock(&self.shared).sends),
                None => Vec::new(),
            };
            for line in sends {
                self.keep(&format!("> {line}"));
                stream.write_all(format!("{line}\r\n").as_bytes())?;
            }
            if last.elapsed() > self.times.silence {
                stream.write_all(b"\r\n")?;
                last = Instant::now();
            }
        }
        // Says goodbye, so that the node does not think that we are still there.
        if self.place == Place::Cluster {
            let _ = stream.write_all(b"bye\r\n");
        }
        Ok(())
    }

    fn closed(&self, progress: &Progress) -> End {
        if let Some((why, when)) = &progress.taken
            && when.elapsed() < PATIENCE
        {
            return End::Taken(why.clone());
        }
        let why = match (progress.inside, progress.password) {
            (Some(_), _) => "The cluster closed the connection",
            (None, true) => "The cluster closed the connection. Is the password right?",
            (None, false) => "The cluster closed the connection before signing in",
        };
        End::Broken(why.into())
    }

    fn sign_in(
        &self,
        stream: &mut TcpStream,
        begun: &mut Vec<u8>,
        question: &str,
        connected: Instant,
        progress: &mut Progress,
    ) -> Result<(), End> {
        let asks = ["login:", "call:", "callsign:", "sign:", "call sign:", "id:"]
            .iter()
            .any(|q| question.ends_with(q))
            || question.contains("enter your call");
        let Some(named) = progress.named else {
            if asks || connected.elapsed() > self.times.unasked {
                stream.write_all(format!("{}\r\n", self.name()).as_bytes())?;
                progress.named = Some(Instant::now());
                self.keep(question);
                begun.clear();
            }
            return Ok(());
        };
        if asks {
            // CC Cluster asks with two lines, and the second one can come after the answer.
            if named.elapsed() > self.times.settle {
                let secret = if progress.password {
                    " with this password"
                } else {
                    ""
                };
                let why = format!("The cluster does not accept {}{secret}", self.name());
                return Err(End::Refused(why));
            }
        } else if progress.answered || !(question.is_empty() || self.is_echo(question)) {
            progress.inside = Some(Instant::now());
            self.set(State::Connected);
        } else if connected.elapsed() > PATIENCE * 2 {
            return Err(End::Broken("The cluster does not answer".into()));
        }
        Ok(())
    }

    /// Whether a node only sends back what it got.
    fn is_echo(&self, text: &str) -> bool {
        let text = text.trim();
        text.eq_ignore_ascii_case(&self.name())
            || text.chars().all(|c| c == '*')
            || (!text.is_empty() && text.eq_ignore_ascii_case(self.login.password.trim()))
    }

    /// Tells the node what we want from it, as soon as its software is known or it does not say it for a while.
    fn settle(&self, progress: &mut Progress) {
        let mut shared = lock(&self.shared);
        let waited = progress
            .inside
            .is_some_and(|i| i.elapsed() > self.times.settle);
        if self.place == Place::Cluster && shared.software.is_none() && !waited {
            return;
        }
        let mut commands = self.commands(&shared);
        // Whatever somebody typed meanwhile comes behind it.
        commands.append(&mut shared.sends);
        shared.sends = commands;
        shared.settled = true;
        shared.chosen = false;
        progress.settled = Some(Instant::now());
    }

    fn commands(&self, shared: &Shared) -> Vec<String> {
        let first = &self.login.first;
        let dx = || (first.spots > 0).then(|| format!("sh/dx {}", first.spots));
        let mut commands = Vec::new();
        match (self.place, shared.software) {
            (Place::Beacons, _) => return commands,
            (Place::HamAlert, _) => commands.extend(dx()),
            (Place::Cluster, Some(software)) => {
                commands.extend(software.person(&self.login.person));
                // The only filter of AR-Cluster stays as it is on the node unless somebody wants to change it.
                let ar = software == Software::ArCluster;
                if !ar || shared.skimmers || shared.chosen {
                    commands.push(software.skimmers(shared.skimmers).into());
                }
                commands.extend(software.first(first));
            }
            (Place::Cluster, None) => {
                commands.push(skimmer_command(None, shared.skimmers).into());
                commands.extend(dx());
            }
        }
        let own = self.login.commands.iter().map(|c| c.trim());
        let own = own.filter(|c| !c.is_empty() && !c.chars().any(char::is_control));
        commands.extend(own.map(Into::into));
        commands
    }

    fn take(&self, line: &str, progress: &mut Progress) -> Result<(), End> {
        let end = self.sort(line, progress);
        // Last, so that whoever sees the line also finds the spot in it.
        self.keep(line);
        end
    }

    /// Puts what a line says where the app looks for it.
    fn sort(&self, line: &str, progress: &mut Progress) -> Result<(), End> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0.0, |n| n.as_secs_f64());
        let words = line.trim();
        if progress.named.is_some() && !words.is_empty() && !self.is_echo(words) {
            progress.answered = true;
        }
        if let Some(spot) = read_line(line, now) {
            let soon = |s: Instant| s.elapsed() < self.times.first;
            let asked = self.login.first.spots > 0 && progress.settled.is_some_and(soon);
            let mut shared = lock(&self.shared);
            let spots = match asked || !is_fresh(&spot.raw) {
                true => &mut shared.first,
                false => &mut shared.spots,
            };
            if spots.len() < WAITING {
                spots.push(spot);
            }
            return Ok(());
        }
        if let Some(bulletin) = read_bulletin(line, now) {
            let bulletins = &mut lock(&self.shared).bulletins;
            if bulletins.len() < WAITING {
                bulletins.push(bulletin);
            }
            return Ok(());
        }
        if progress.settled.is_none()
            && let Some(software) = Software::of_greeting(line)
        {
            lock(&self.shared).software.get_or_insert(software);
        }
        if progress.named.is_some() && says_taken(words) {
            let why = format!("{} is connected to this cluster already", self.name());
            // Some nodes write in their greeting what to do in that case. If it is meant, they hang up.
            if is_about(words, &self.name()) {
                return Err(End::Taken(why));
            }
            progress.taken = Some((why, Instant::now()));
        }
        Ok(())
    }

    fn keep(&self, line: &str) {
        let mut line: String = line.chars().filter(|c| !c.is_control()).collect();
        // Some nodes send back what they get.
        let secret = self.login.password.trim();
        if !secret.is_empty() {
            line = line.replace(secret, "****");
        }
        if line.trim().is_empty() {
            return;
        }
        let mut shared = lock(&self.shared);
        if shared.lines.len() >= LINES {
            shared.lines.pop_front();
        }
        shared.lines.push_back(line.trim_end().into());
        shared.count += 1;
    }
}

/// Whether a line says that a callsign is connected already, or has just been connected somewhere else.
fn says_taken(line: &str) -> bool {
    const WORDS: [&str; 5] = [
        "already connected",
        "already logged in",
        "reconnected elsewhere",
        "connected elsewhere",
        "connected from another",
    ];
    let line = line.to_lowercase();
    WORDS.iter().any(|w| line.contains(w))
}

/// Whether such a line speaks to us, and does not explain something to everybody.
fn is_about(line: &str, name: &str) -> bool {
    let line = line.to_uppercase();
    let mut words = line.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '/')));
    let explains = words.clone().any(|w| matches!(w, "IF" | "WHEN"));
    !explains && (line.contains("SORRY") || line.contains("ELSEWHERE") || words.any(|w| w == name))
}

/// Takes the commands of the telnet protocol (RFC 854) out of what comes, and says no to all its options.
#[derive(Default)]
struct Telnet {
    step: Step,
}

#[derive(Default, Clone, Copy)]
enum Step {
    #[default]
    Text,
    Command,
    /// The option for WILL, WONT, DO or DONT comes next.
    Option(u8),
    /// Inside of details about an option, which end with IAC SE.
    Details,
    DetailsCommand,
}

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;

impl Telnet {
    /// Appends the text to `text` and returns what has to be answered.
    fn read(&mut self, bytes: &[u8], text: &mut Vec<u8>) -> Vec<u8> {
        let mut answer = Vec::new();
        for &byte in bytes {
            self.step = match (self.step, byte) {
                (Step::Text, IAC) => Step::Command,
                (Step::Text, _) => {
                    text.push(byte);
                    Step::Text
                }
                (Step::Command, WILL | WONT | DO | DONT) => Step::Option(byte),
                (Step::Command, SB) => Step::Details,
                (Step::Command, _) => Step::Text,
                (Step::Option(kind), option) => {
                    match kind {
                        DO => answer.extend([IAC, WONT, option]),
                        WILL => answer.extend([IAC, DONT, option]),
                        _ => {}
                    }
                    Step::Text
                }
                (Step::Details, IAC) => Step::DetailsCommand,
                (Step::Details, _) => Step::Details,
                (Step::DetailsCommand, SE) => Step::Text,
                (Step::DetailsCommand, _) => Step::Details,
            };
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, channel};

    const QUICK: Times = Times {
        unasked: Duration::from_millis(300),
        pause: Duration::from_millis(50),
        longest: Duration::from_millis(200),
        silence: Duration::from_millis(300),
        settle: Duration::from_millis(100),
        first: Duration::from_secs(60),
    };

    type Talk = fn(&mut TcpStream, &mut dyn FnMut() -> String);

    /// A made-up node: for each connection it says something, and passes on what it hears.
    fn made_up(talks: Vec<Talk>) -> (String, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (sender, heard) = channel();
        std::thread::spawn(move || {
            for talk in talks {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut hear = || {
                    let mut line = Vec::new();
                    let _ = reader.read_until(b'\n', &mut line);
                    let line = String::from_utf8_lossy(&line).trim().to_string();
                    let _ = sender.send(line.clone());
                    line
                };
                talk(&mut stream, &mut hear);
            }
        });
        (address, heard)
    }

    fn login(address: &str) -> Login {
        Login {
            address: address.into(),
            call: "Q1ABC".into(),
            commands: vec!["sh/time".into()],
            skimmers: true,
            ..Login::default()
        }
    }

    fn start(login: Login) -> Node {
        Node::start_at(Place::Cluster, login, QUICK)
    }

    #[track_caller]
    fn until(node: &Node, done: impl Fn(&Node) -> bool) {
        let limit = Instant::now() + Duration::from_secs(20);
        while !done(node) {
            assert!(
                Instant::now() < limit,
                "{:?} {:?}",
                node.state(),
                node.lines()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn hear(heard: &Receiver<String>) -> String {
        heard.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    /// Without the empty lines that keep the connection alive.
    fn heard_next(heard: &Receiver<String>) -> String {
        loop {
            let line = hear(heard);
            if !line.is_empty() {
                return line;
            }
        }
    }

    #[test]
    fn signs_in_and_brings_spots() {
        let (address, heard) = made_up(vec![|stream, hear| {
            let ask = [&[IAC, WILL, 1, IAC, DO, 24][..], b"Welcome\r\nlogin: "].concat();
            stream.write_all(&ask).unwrap();
            hear();
            // Spots can be torn apart anywhere.
            stream
                .write_all(b"Hello Q1ABC\r\nDX de Q2XYZ:  140")
                .unwrap();
            hear();
            stream.write_all(b"25.0  Q3ABC  up 2   0333Z\r\n").unwrap();
            for _ in 0..20 {
                hear();
            }
        }]);
        let node = start(login(&address));
        // Behind the refused options comes the callsign.
        let first = hear(&heard);
        assert!(first.ends_with("Q1ABC"), "{first}");
        assert_eq!(hear(&heard), "set/skimmer");
        assert_eq!(heard_next(&heard), "sh/time");
        until(&node, |n| n.lines().iter().any(|l| l.starts_with("DX de")));
        assert_eq!(node.state(), State::Connected);
        let spots = node.take_spots();
        assert_eq!(
            (spots[0].call.as_str(), spots[0].frequency),
            ("Q3ABC", 14.025e6)
        );
        assert!(node.take_spots().is_empty());
        assert!(node.lines().contains(&"Welcome".to_string()));

        node.spot(14_195_040.0, "q3abc", "very  loud").unwrap();
        let mut said = hear(&heard);
        // An empty line keeps the connection alive.
        while said.is_empty() {
            said = hear(&heard);
        }
        assert_eq!(said, "DX 14195.0 Q3ABC very loud");
        let long = "a comment that is too long for all";
        node.spot_split(14_195e3, Some(14_205e3), "Q3ABC", long)
            .unwrap();
        let said = heard_next(&heard);
        let comment = said.strip_prefix("DX 14195.0 Q3ABC ").unwrap();
        assert_eq!(comment, "QSX 14205.0 a comment that is");
        assert!(comment.len() <= COMMENT_MOST);
        assert!(node.spot_split(14.2e6, Some(1.0), "Q3ABC", "").is_err());
        assert!(node.spot(100e6, "Q3ABC", "").is_err());
        assert!(node.spot(14.2e6, "hello", "").is_err());
        assert!(node.send("a\r\nb").is_err());
    }

    #[test]
    fn a_node_that_does_not_ask_gets_the_callsign_too() {
        let (address, heard) = made_up(vec![|stream, hear| {
            hear();
            stream.write_all(b"Q0NODE> ").unwrap();
            hear();
        }]);
        let node = start(login(&address));
        assert_eq!(hear(&heard), "Q1ABC");
        until(&node, |n| n.state() == State::Connected);
    }

    #[test]
    fn connects_again() {
        let (address, heard) = made_up(vec![|_, _| {}, |stream, hear| {
            stream.write_all(b"Please enter your call: ").unwrap();
            hear();
            stream.write_all(b"Hello\r\n").unwrap();
            hear();
        }]);
        let node = start(login(&address));
        assert_eq!(hear(&heard), "Q1ABC");
        until(&node, |n| {
            matches!(n.state(), State::Waiting(_)) || n.lines().contains(&"Hello".into())
        });
    }

    #[test]
    fn stops_where_it_is_not_wanted() {
        let refused = |talk| {
            let (address, _heard) = made_up(vec![talk]);
            let node = start(login(&address));
            until(&node, |n| matches!(n.state(), State::Refused(_)));
            assert!(node.send("sh/dx").is_err());
            node.state()
        };
        let password = refused(|stream, hear| {
            stream.write_all(b"login: ").unwrap();
            hear();
            stream.write_all(b"password: ").unwrap();
            hear();
        });
        assert!(matches!(password, State::Refused(w) if w.contains("password")));
        let again = refused(|stream, hear| {
            stream.write_all(b"login: ").unwrap();
            hear();
            stream.write_all(b"login: ").unwrap();
            hear();
        });
        assert!(matches!(again, State::Refused(w) if w.contains("Q1ABC")));
    }

    #[test]
    fn says_goodbye() {
        let (address, heard) = made_up(vec![|stream, hear| {
            stream.write_all(b"login: ").unwrap();
            hear();
            stream.write_all(b"Hello\r\n").unwrap();
            while hear() != "bye" {}
        }]);
        let node = start(login(&address));
        until(&node, |n| n.state() == State::Connected);
        drop(node);
        while hear(&heard) != "bye" {}
    }

    /// Asks for the callsign, greets, and then only listens.
    macro_rules! greets {
        ($greeting:expr) => {
            |stream: &mut TcpStream, hear: &mut dyn FnMut() -> String| {
                stream.write_all(b"login: ").unwrap();
                hear();
                stream.write_all($greeting).unwrap();
                while hear() != "bye" {}
            }
        };
    }

    fn whole_login(address: &str) -> Login {
        Login {
            first: First {
                spots: 20,
                mine: false,
                announcements: 5,
                wwv: 4,
                wcy: 3,
            },
            person: Person {
                name: "Made  up".into(),
                qth: String::new(),
                grid: "KN41".into(),
            },
            skimmers: false,
            ..login(address)
        }
    }

    /// What a node with this greeting hears after the callsign.
    fn told(talk: Talk, login: impl Fn(&str) -> Login) -> (Node, Vec<String>, Receiver<String>) {
        let (address, heard) = made_up(vec![talk]);
        let node = start(login(&address));
        assert!(hear(&heard).ends_with("Q1ABC"));
        let mut said = vec![heard_next(&heard)];
        while said.last().is_some_and(|l| l != "sh/time") {
            said.push(heard_next(&heard));
        }
        said.pop();
        (node, said, heard)
    }

    #[test]
    fn speaks_as_each_software_wants_it() {
        let spider = greets!(b"Hello, this is Q0NODE running DXSpider V1.57\r\n");
        let (node, said, heard) = told(spider, whole_login);
        assert_eq!(node.software().unwrap().label(), "DXSpider");
        let expected = [
            "set/name Made up",
            "set/qra KN41",
            "unset/skimmer",
            "sh/dx 20",
            "sh/announcement 5",
            "sh/wwv 4",
            "sh/wcy 3",
        ];
        assert_eq!(said, expected);
        // Without connecting again.
        node.set_skimmers(true);
        assert_eq!(heard_next(&heard), "set/skimmer");
        node.set_skimmers(true);
        node.announce("hello all", true).unwrap();
        assert_eq!(heard_next(&heard), "announce full hello all");
        node.announce("hello", false).unwrap();
        assert_eq!(heard_next(&heard), "announce hello");
        assert!(node.announce("full moon", false).is_err());
        assert!(node.announce(" ", true).is_err());

        let cc = greets!(b"Hello\r\nQ1ABC de Q0NODE 27-Dec-2026 1813Z   CCC >");
        let (node, said, _heard) = told(cc, |a| {
            let mut login = whole_login(a);
            login.first.mine = true;
            login
        });
        assert_eq!(node.software(), Some(Software::CcCluster));
        let expected = [
            "set/name Made up",
            "set/qra KN41",
            "set/noskimmer",
            "sh/mydx/20",
            "sh/myann",
            "sh/wwv/4",
            "sh/wcy/3",
        ];
        assert_eq!(said, expected);

        let ar = greets!(b"Welcome to the Q0NODE AR-Cluster node\r\n");
        let (node, said, heard) = told(ar, whole_login);
        assert_eq!(node.software(), Some(Software::ArCluster));
        let expected = [
            "set station name Made up",
            "set station grid KN41",
            "show/dx/20",
            "show/announce/5",
            "show/wwv/4",
            "show/wcy/3",
        ];
        assert_eq!(said, expected);
        node.set_skimmers(true);
        assert_eq!(heard_next(&heard), "set dx filter skimmer or not skimmer");
        node.set_skimmers(false);
        assert_eq!(heard_next(&heard), "set dx filter not skimmer");

        let (node, said, _heard) = told(greets!(b"Hello\r\n"), whole_login);
        assert_eq!(node.software(), None);
        assert_eq!(said, ["unset/skimmer", "sh/dx 20"]);
    }

    #[test]
    fn earlier_spots_are_no_news() {
        let talk: Talk = |stream, hear| {
            stream.write_all(b"login: ").unwrap();
            hear();
            stream
                .write_all(b"DX de Q2XYZ: 14025.0 Q3ABC 0333Z\r\nQ0NODE dxspider >")
                .unwrap();
            while hear() != "sh/time" {}
            stream
                .write_all(
                    b"\r\n 14026.0 Q4ABC 26-Dec-2026 2359Z up 2 <Q2XYZ>\r\n\
                    DX de Q2XYZ: 14027.0 Q5ABC 0333Z\r\nTo ALL de Q2XYZ: hello\r\n",
                )
                .unwrap();
            while hear() != "bye" {}
        };
        let calls = |spots: Vec<Spot>| spots.into_iter().map(|s| s.call).collect::<Vec<_>>();
        let is_done = |n: &Node| n.lines().iter().any(|l| l.starts_with("To ALL"));
        let (node, _, _heard) = told(talk, whole_login);
        until(&node, is_done);
        assert_eq!(calls(node.take_spots()), ["Q3ABC"]);
        assert_eq!(calls(node.take_first()), ["Q4ABC", "Q5ABC"]);
        assert_eq!(node.take_bulletins()[0].text, "hello");
        assert!(node.take_bulletins().is_empty());
        assert!(node.line_count() >= node.lines().len() as u64);
        // Without asking, only the form of the line counts.
        let (node, _, _heard) = told(talk, login);
        until(&node, is_done);
        assert_eq!(calls(node.take_spots()), ["Q3ABC", "Q5ABC"]);
        assert_eq!(calls(node.take_first()), ["Q4ABC"]);
    }

    #[test]
    fn keeps_the_password_to_itself() {
        let talk: Talk = |stream, hear| {
            stream.write_all(b"login: ").unwrap();
            hear();
            // What was typed comes back before the next question.
            stream.write_all(b"Q1ABC\r\npassword: ").unwrap();
            let password = hear();
            stream
                .write_all(format!("{password}\r\nHello Q1ABC, this is HamAlert\r\n").as_bytes())
                .unwrap();
            for _ in 0..20 {
                hear();
            }
        };
        let (address, heard) = made_up(vec![talk]);
        let mut login = whole_login(&address);
        login.password = "not-a-real-one".into();
        assert!(!format!("{login:?}").contains("not-a-real-one"));
        let node = Node::start_at(Place::HamAlert, login.clone(), QUICK);
        assert_eq!(hear(&heard), "Q1ABC");
        assert_eq!(hear(&heard), "not-a-real-one");
        // It knows nothing else.
        assert_eq!(hear(&heard), "sh/dx 20");
        assert_eq!(heard_next(&heard), "sh/time");
        assert_eq!(node.state(), State::Connected);
        let lines = node.lines();
        assert!(lines.contains(&"****".to_string()), "{lines:?}");
        assert!(lines.iter().all(|l| !l.contains("not-a-real-one")));
        assert!(node.spot(14.2e6, "Q3ABC", "").is_err());

        let (address, _heard) = made_up(vec![|stream, hear| {
            stream.write_all(b"login: ").unwrap();
            hear();
            stream.write_all(b"password: ").unwrap();
            hear();
            stream.write_all(b"wrong\r\npassword: ").unwrap();
            hear();
        }]);
        login.address = address;
        let node = start(login);
        until(&node, |n| matches!(n.state(), State::Refused(_)));
        assert!(matches!(node.state(), State::Refused(w) if w.contains("password")));
    }

    #[test]
    fn a_question_of_two_lines_is_answered_once() {
        let (address, heard) = made_up(vec![|stream, hear| {
            stream.write_all(b"Please enter your call: ").unwrap();
            hear();
            stream.write_all(b"\r\nlogin: ").unwrap();
            stream.write_all(b"Hello\r\nccc >").unwrap();
            for _ in 0..20 {
                hear();
            }
        }]);
        let node = start(login(&address));
        assert_eq!(hear(&heard), "Q1ABC");
        assert_eq!(heard_next(&heard), "set/skimmer");
        assert_eq!(node.state(), State::Connected);
    }

    #[test]
    fn takes_the_next_number_if_the_callsign_is_taken() {
        let taken: Talk = |stream, hear| {
            stream.write_all(b"login: ").unwrap();
            let call = hear();
            stream
                .write_all(format!("Sorry {call} is already connected\r\n").as_bytes())
                .unwrap();
        };
        let elsewhere: Talk = |stream, hear| {
            stream.write_all(b"login: ").unwrap();
            hear();
            stream.write_all(b"You are already connected\r\n").unwrap();
        };
        let fine = greets!(b"If you are already connected, use another number\r\ndxspider >");
        let (address, heard) = made_up(vec![taken, elsewhere, fine]);
        let mut login = login(&address);
        login.call = "DL/Q1ABC/P".into();
        login.next_ssid = true;
        // The usual break would take too long.
        let slow = Times {
            pause: Duration::from_secs(600),
            ..QUICK
        };
        let node = Node::start_at(Place::Cluster, login.clone(), slow);
        for name in ["Q1ABC", "Q1ABC-1", "Q1ABC-2"] {
            assert_eq!(heard_next(&heard), name);
        }
        until(&node, |n| n.state() == State::Connected);
        assert_eq!(node.name(), "Q1ABC-2");

        let (address, _heard) = made_up(vec![taken]);
        login.address = address;
        login.ssid = Some(9);
        let node = Node::start_at(Place::Cluster, login, slow);
        until(&node, |n| matches!(n.state(), State::Waiting(_)));
        assert!(matches!(node.state(), State::Waiting(w) if w.contains("Q1ABC-9 is connected")));
    }

    #[test]
    fn beacons_get_only_the_callsign() {
        let (address, heard) = made_up(vec![|stream, hear| {
            stream.write_all(b"Please enter your call: ").unwrap();
            hear();
            stream
                .write_all(b"Hello\r\nDX de Q2XYZ-#: 14025.0 Q3ABC CW 24 dB 22 WPM CQ 0333Z\r\n")
                .unwrap();
            hear();
        }]);
        let node = Node::start_at(Place::Beacons, whole_login(&address), QUICK);
        assert_eq!(hear(&heard), "Q1ABC");
        until(&node, |n| {
            !lock(&n.shared).first.is_empty() || !lock(&n.shared).spots.is_empty()
        });
        assert_eq!(node.take_spots().len(), 1);
        node.set_skimmers(true);
        assert!(node.send("sh/dx").is_err());
        assert!(node.announce("hello", true).is_err());
        // The empty line that keeps the connection alive.
        assert_eq!(hear(&heard), "");
        assert!(!node.lines().iter().any(|l| l.starts_with('>')));
    }

    #[test]
    fn knows_whom_it_talks_to() {
        for (address, place, whole) in [
            ("node.example", Place::Cluster, "node.example:7300"),
            ("node.example 7373", Place::Cluster, "node.example:7373"),
            (
                "telnet://node.example:23/",
                Place::Cluster,
                "node.example:23",
            ),
            ("HamAlert.org", Place::HamAlert, "HamAlert.org:7300"),
            (
                "telnet.reversebeacon.net:7001",
                Place::Beacons,
                "telnet.reversebeacon.net:7001",
            ),
            (
                "notreversebeacon.net:1",
                Place::Cluster,
                "notreversebeacon.net:1",
            ),
        ] {
            assert_eq!(Place::at(address), place, "{address}");
            assert_eq!(whole_address(address), whole);
        }
        let name = |call: &str, ssid| {
            let login = Login {
                call: call.into(),
                ..Login::default()
            };
            login.name(Place::Cluster, ssid)
        };
        assert_eq!(name("q1abc", None), "Q1ABC");
        assert_eq!(name("DL/Q1ABC/P", Some(2)), "Q1ABC-2");
        assert_eq!(name("Q1ABC/QRP", None), "Q1ABC");
        assert_eq!(name("Q1AB/DL5", None), "Q1AB");
        assert_eq!(name("Q1ABC-3", None), "Q1ABC-3");
        assert_eq!(name("Q1ABC-3", Some(4)), "Q1ABC-4");
        assert_eq!(name("Q1ABC", Some(0)), "Q1ABC");
        assert_eq!(name("", None), "");
    }

    #[test]
    fn only_skimmers_change_without_connecting_again() {
        let one = login("node.example");
        let mut two = one.clone();
        two.skimmers = false;
        assert!(one != two && one.same_connection(&two));
        two.ssid = Some(1);
        assert!(!one.same_connection(&two));
    }

    #[test]
    fn takes_telnet_out_of_the_text() {
        let mut telnet = Telnet::default();
        let mut text = Vec::new();
        let answer = telnet.read(&[b'a', IAC, DO, 24, IAC, SB, 1, IAC], &mut text);
        assert_eq!(answer, [IAC, WONT, 24]);
        let answer = telnet.read(&[SE, b'b', IAC, 241, b'c', IAC, WONT, 3], &mut text);
        assert!(answer.is_empty());
        assert_eq!(text, b"abc");
    }
}
