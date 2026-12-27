// SPDX-License-Identifier: MPL-2.0

//! The connection to a DX cluster: a telnet server that wants a callsign and then sends a line for every spot.
//!
//! A thread of its own signs in, reads, and connects again after a while if the connection breaks. Clusters are run by
//! radio amateurs at home, so the breaks between two attempts become longer.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use perfect_sdr_wait::arrives;

use crate::{Spot, read_line};

/// The port of most nodes.
const PORT: u16 = 7300;
const PATIENCE: Duration = Duration::from_secs(15);
/// How often the thread looks whether there is something to send or it has to end.
const LOOK: Duration = Duration::from_millis(100);
/// Lines of the node that are kept to be read.
const LINES: usize = 300;
/// Spots that wait for the app. It takes them many times a second.
const WAITING: usize = 5000;
/// A longer line is no line.
const LONGEST: usize = 2000;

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
}

const TIMES: Times = Times {
    unasked: Duration::from_secs(5),
    pause: Duration::from_secs(10),
    longest: Duration::from_secs(600),
    silence: Duration::from_secs(300),
};

/// What is needed to sign in.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Login {
    /// host or host:port.
    pub address: String,
    pub call: String,
    /// Sent once after signing in, for example `set/skimmer`.
    pub commands: Vec<String>,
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
    lines: Vec<String>,
    /// Lines to be sent.
    sends: Vec<String>,
}

/// Runs until dropped.
pub struct Node {
    login: Login,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Node {
    pub fn start(login: Login) -> Self {
        Self::start_with(login, TIMES)
    }

    fn start_with(login: Login, times: Times) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            state: State::Connecting,
            spots: Vec::new(),
            lines: Vec::new(),
            sends: Vec::new(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let node = Self {
            login: login.clone(),
            shared: shared.clone(),
            stop: stop.clone(),
        };
        let run = move || {
            Run {
                login,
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

    pub fn state(&self) -> State {
        lock(&self.shared).state.clone()
    }

    /// What came since the last call.
    pub fn take_spots(&self) -> Vec<Spot> {
        std::mem::take(&mut lock(&self.shared).spots)
    }

    /// The last lines of the node, also those that are no spots.
    pub fn lines(&self) -> Vec<String> {
        lock(&self.shared).lines.clone()
    }

    /// Sends a command, such as `sh/dx 20`.
    pub fn send(&self, line: &str) -> Result<(), String> {
        let line = line.trim();
        if line.is_empty() || line.chars().any(char::is_control) {
            return Err("A command is one line of text".into());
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
        let call = call.trim().to_uppercase();
        if !crate::is_call(&call) {
            return Err(format!("{call} is no callsign"));
        }
        if crate::band_at(frequency).is_none() {
            return Err("Only stations in an amateur band are spotted".into());
        }
        // Longer ones are cut by most nodes.
        let comment: String = comment.split_whitespace().collect::<Vec<_>>().join(" ");
        let comment: String = comment.chars().take(30).collect();
        self.send(&format!("DX {:.1} {call} {comment}", frequency / 1e3))
    }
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
}

impl From<std::io::Error> for End {
    fn from(e: std::io::Error) -> Self {
        End::Broken(e.to_string())
    }
}

struct Run {
    login: Login,
    times: Times,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

impl Run {
    fn is_over(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn set(&self, state: State) {
        lock(&self.shared).state = state;
    }

    fn run(&self) {
        let mut pause = self.times.pause;
        while !self.is_over() {
            self.set(State::Connecting);
            let begun = Instant::now();
            let end = match self.connect() {
                Ok(stream) => self.talk(stream),
                Err(e) => Err(End::Broken(e)),
            };
            let why = match end {
                Ok(()) => return,
                Err(End::Refused(why)) => return self.set(State::Refused(why)),
                Err(End::Broken(why)) => why,
            };
            // It worked for a long time, so this is something new.
            if begun.elapsed() > self.times.longest {
                pause = self.times.pause;
            }
            {
                let mut shared = lock(&self.shared);
                shared.state = State::Waiting(why);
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

    fn connect(&self) -> Result<TcpStream, String> {
        let address = self.login.address.trim();
        let whole = match address.rsplit_once(':') {
            Some((_, port)) if port.parse::<u16>().is_ok() => address.to_string(),
            _ => format!("{address}:{PORT}"),
        };
        let mut problem = format!("{address} is not known");
        for place in whole.to_socket_addrs().map_err(|e| e.to_string())? {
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
        let mut named = false;
        let mut inside = false;
        let mut buffer = [0; 4096];
        while !self.is_over() {
            let count = match arrives(&stream, LOOK).and_then(|()| stream.read(&mut buffer)) {
                Ok(0) => {
                    let why = match inside {
                        true => "The cluster closed the connection",
                        false => "The cluster closed the connection before signing in",
                    };
                    return Err(End::Broken(why.into()));
                }
                Ok(count) => count,
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => 0,
                Err(e) if e.kind() == ErrorKind::Interrupted => 0,
                Err(e) => return Err(e.into()),
            };
            if count > 0 {
                last = Instant::now();
                let answer = telnet.read(&buffer[..count], &mut begun);
                stream.write_all(&answer)?;
            }
            let mut lines = 0;
            while let Some(end) = begun.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = begun.drain(..=end).collect();
                self.take(&String::from_utf8_lossy(&line));
                lines += 1;
            }
            if begun.len() > LONGEST {
                begun.clear();
            }

            if !inside {
                // A question stands at the end, without a new line behind it.
                let question = String::from_utf8_lossy(&begun).trim().to_lowercase();
                if question.ends_with("password:") {
                    let why = "This cluster wants a password for your callsign. Choose another one";
                    return Err(End::Refused(why.into()));
                }
                let asks = ["login:", "call:", "callsign:", "sign:", "call sign:", "id:"]
                    .iter()
                    .any(|q| question.ends_with(q))
                    || question.contains("enter your call");
                if asks && named {
                    let why = format!("The cluster does not accept {}", self.login.call);
                    return Err(End::Refused(why));
                }
                if !named && (asks || connected.elapsed() > self.times.unasked) {
                    stream.write_all(format!("{}\r\n", self.login.call).as_bytes())?;
                    named = true;
                    self.keep(&question);
                    begun.clear();
                } else if named && (lines > 0 || !question.is_empty()) {
                    inside = true;
                    let mut shared = lock(&self.shared);
                    shared.state = State::Connected;
                    shared.sends.extend(self.login.commands.iter().cloned());
                } else if connected.elapsed() > PATIENCE * 2 {
                    return Err(End::Broken("The cluster does not answer".into()));
                }
                continue;
            }
            let sends = std::mem::take(&mut lock(&self.shared).sends);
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
        let _ = stream.write_all(b"bye\r\n");
        Ok(())
    }

    fn take(&self, line: &str) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let spot = read_line(line, now.map_or(0.0, |n| n.as_secs_f64()));
        self.keep(line);
        let mut shared = lock(&self.shared);
        if let Some(spot) = spot.filter(|_| shared.spots.len() < WAITING) {
            shared.spots.push(spot);
        }
    }

    fn keep(&self, line: &str) {
        let line: String = line.chars().filter(|c| !c.is_control()).collect();
        if line.trim().is_empty() {
            return;
        }
        let lines = &mut lock(&self.shared).lines;
        if lines.len() >= LINES {
            lines.remove(0);
        }
        lines.push(line.trim_end().into());
    }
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
            commands: vec!["set/skimmer".into()],
        }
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
            for _ in 0..3 {
                hear();
            }
        }]);
        let node = Node::start_with(login(&address), QUICK);
        // Behind the refused options comes the callsign.
        let first = hear(&heard);
        assert!(first.ends_with("Q1ABC"), "{first}");
        assert_eq!(hear(&heard), "set/skimmer");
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
        let node = Node::start_with(login(&address), QUICK);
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
        let node = Node::start_with(login(&address), QUICK);
        assert_eq!(hear(&heard), "Q1ABC");
        until(&node, |n| {
            matches!(n.state(), State::Waiting(_)) || n.lines().contains(&"Hello".into())
        });
    }

    #[test]
    fn stops_where_it_is_not_wanted() {
        let refused = |talk| {
            let (address, _heard) = made_up(vec![talk]);
            let node = Node::start_with(login(&address), QUICK);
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
        let node = Node::start_with(login(&address), QUICK);
        until(&node, |n| n.state() == State::Connected);
        drop(node);
        while hear(&heard) != "bye" {}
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
