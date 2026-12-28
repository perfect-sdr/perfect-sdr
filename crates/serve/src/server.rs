// SPDX-License-Identifier: MPL-2.0

//! The ways in: listening, the programs that are connected, and what they last asked for.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use perfect_sdr_rig::Said;
use perfect_sdr_wait::arrives;

use crate::desk::Desk;
use crate::hub::Hub;
use crate::serial::Serial;
use crate::{hrd, kenwood, plain, port, rigctld};

/// How often a thread looks whether it is still needed.
const LOOK: Duration = Duration::from_millis(50);
/// Programs at a time on one way.
const MOST: usize = 16;
/// Requests that are kept for the person to see.
const KEPT: usize = 12;
/// Lines of the trace that are kept.
const TRACE: usize = 500;

/// How a serial port of this computer is set.
#[derive(Clone, PartialEq, Debug)]
pub struct Port {
    pub name: String,
    pub baud: u32,
    /// Data bits, parity as N, E or O, and stop bits.
    pub data: u8,
    pub parity: char,
    pub stop: u8,
    /// Whether these wires are on while nobody says otherwise. Many keyers take their power from them.
    pub dtr: bool,
    pub rts: bool,
}

impl Port {
    /// The usual setting, 8N1 without power on the wires.
    pub fn new(name: &str, baud: u32) -> Self {
        Self {
            name: name.into(),
            baud,
            data: 8,
            parity: 'N',
            stop: 1,
            dtr: false,
            rts: false,
        }
    }
}

/// How programs speak to it.
#[derive(Clone, PartialEq, Debug)]
pub enum Way {
    /// As to rigctld of Hamlib.
    Rigctld,
    /// As to a Kenwood in the network.
    Kenwood(kenwood::Model),
    /// As to a Kenwood on this serial port, which leads to another computer or is one half of a virtual pair.
    KenwoodSerial(kenwood::Model, Port),
    /// As to a Kenwood on a made-up serial port, which is found under this name if it can be made.
    KenwoodMadeUp(kenwood::Model, Option<PathBuf>),
    /// As to Rig Control of Ham Radio Deluxe.
    Hrd,
    /// In lines of JSON.
    Plain,
    /// To what is connected to a serial port. With `telnet` as RFC 2217 has it, so that programs can also change the
    /// speed and the wires.
    Serial { port: Port, telnet: bool },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Setup {
    pub way: Way,
    /// Where it listens, if it is in the network. 0 takes any that is free.
    pub port: u16,
    /// Whether other computers may connect.
    pub open: bool,
}

/// A program that is connected.
#[derive(Clone, PartialEq, Debug)]
pub struct Client {
    pub who: String,
    pub since: Instant,
}

/// Something a program asked for.
#[derive(Clone, PartialEq, Debug)]
pub struct Request {
    pub who: String,
    pub text: String,
    /// How often in a row, or in turn with others.
    pub count: u64,
    pub last: Instant,
}

/// Bytes that went through the serial port.
#[derive(Clone, PartialEq, Debug)]
pub struct Passed {
    pub when: Instant,
    /// Into the serial port, or out of it.
    pub into: bool,
    pub bytes: Vec<u8>,
}

/// What is going on at a server.
#[derive(Clone, Default, Debug)]
pub struct About {
    /// Where it listens.
    pub port: u16,
    /// The name of a made-up serial port.
    pub path: Option<String>,
    pub clients: Vec<Client>,
    /// The newest first.
    pub requests: Vec<Request>,
    /// Why it has ended, if it has.
    pub problem: Option<String>,
}

#[derive(Default)]
struct Notes {
    clients: Vec<(u64, Client)>,
    requests: Vec<Request>,
    trace: VecDeque<Passed>,
    problem: Option<String>,
}

/// What the threads of one server share.
#[derive(Default)]
pub struct Room {
    stop: AtomicBool,
    notes: Mutex<Notes>,
}

impl Room {
    fn notes(&self) -> MutexGuard<'_, Notes> {
        self.notes.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_closed(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn enters(&self, number: u64, who: &str) -> bool {
        let mut notes = self.notes();
        if notes.clients.len() >= MOST {
            return false;
        }
        let client = Client {
            who: who.into(),
            since: Instant::now(),
        };
        notes.clients.push((number, client));
        true
    }

    pub fn leaves(&self, number: u64) {
        self.notes().clients.retain(|c| c.0 != number);
    }

    pub fn note(&self, who: &str, text: &str) {
        // Nobody reads more, and somebody might send a lot.
        let text: String = text.chars().take(80).collect();
        let mut notes = self.notes();
        let same = |r: &Request| r.who == who && r.text == text;
        let request = match notes.requests.iter().position(same) {
            Some(place) => {
                let mut known = notes.requests.remove(place);
                known.count += 1;
                known.last = Instant::now();
                known
            }
            None => Request {
                who: who.into(),
                text,
                count: 1,
                last: Instant::now(),
            },
        };
        notes.requests.insert(0, request);
        notes.requests.truncate(KEPT);
    }

    pub fn trace(&self, into: bool, bytes: &[u8]) {
        let mut notes = self.notes();
        for bytes in bytes.chunks(256) {
            notes.trace.push_back(Passed {
                when: Instant::now(),
                into,
                bytes: bytes.to_vec(),
            });
        }
        let more = notes.trace.len().saturating_sub(TRACE);
        notes.trace.drain(..more);
    }

    pub fn fails(&self, reason: String) {
        self.notes().problem.get_or_insert(reason);
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A protocol, for one program.
pub trait Talk: Send {
    /// Takes what has arrived and adds the answer. Returns false to end the connection.
    fn hear(&mut self, bytes: &[u8], answer: &mut Vec<u8>, desk: &Desk) -> bool;
    /// Called again and again, for what is told without a question.
    fn idle(&mut self, _answer: &mut Vec<u8>, _desk: &Desk) {}
}

/// One way in, until it is dropped.
pub struct Server {
    room: Arc<Room>,
    port: u16,
    path: Option<String>,
    threads: Vec<JoinHandle<()>>,
}

impl Drop for Server {
    /// Waits until the port is free, because the next one may want it at once.
    fn drop(&mut self) {
        self.room.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

impl Server {
    pub fn start(setup: &Setup, hub: Arc<Hub>) -> Said<Self> {
        let room = Arc::new(Room::default());
        let mut server = Self {
            room: room.clone(),
            port: 0,
            path: None,
            threads: Vec::new(),
        };
        let talk: fn(&Way) -> Box<dyn Talk> = match &setup.way {
            Way::KenwoodSerial(model, port) => {
                let (serial, who) = (Serial::open(port)?, port.name.clone());
                server.speak_serial(serial, *model, hub, who)?;
                return Ok(server);
            }
            Way::KenwoodMadeUp(model, link) => {
                let (serial, path) = Serial::make_up(link.as_deref())?;
                server.path = Some(path);
                server.speak_serial(serial, *model, hub, "Serial port".into())?;
                return Ok(server);
            }
            Way::Serial { port, telnet } => {
                let serial = Serial::open(port)?;
                let listeners = server.listen(setup)?;
                let shared = port::Shared::new(serial, port, *telnet);
                let reader = (shared.clone(), room.clone());
                server.spawn("serial port", move || reader.0.read_on(&reader.1))?;
                for listener in listeners {
                    let (shared, room, hub) = (shared.clone(), room.clone(), hub.clone());
                    let greet = move |stream, from| {
                        let (shared, room) = (shared.clone(), room.clone());
                        let number = hub.number();
                        let who = named(from);
                        if room.enters(number, &who) {
                            let run = move || {
                                shared.serve(number, stream, &room);
                                room.leaves(number);
                            };
                            _ = thread("serial port client", run);
                        }
                    };
                    let room = server.room.clone();
                    server.spawn("serial port server", move || accept(listener, &room, greet))?;
                }
                return Ok(server);
            }
            Way::Rigctld => |_| Box::new(rigctld::Rigctld::default()),
            Way::Kenwood(_) => |way| match way {
                Way::Kenwood(model) => Box::new(kenwood::Kenwood::new(*model)),
                _ => unreachable!("chosen by the way"),
            },
            Way::Hrd => |_| Box::new(hrd::Hrd::default()),
            Way::Plain => |_| Box::new(plain::Plain::default()),
        };
        for listener in server.listen(setup)? {
            let (hub, way, room) = (hub.clone(), setup.way.clone(), room.clone());
            let greet = move |stream, from| {
                let who = named(from);
                let number = hub.number();
                if !room.enters(number, &who) {
                    return;
                }
                let desk = Desk {
                    hub: hub.clone(),
                    room: room.clone(),
                    number,
                    who,
                };
                let talk = talk(&way);
                _ = thread("program", move || speak(stream, talk, desk));
            };
            let room = server.room.clone();
            server.spawn("programs", move || accept(listener, &room, greet))?;
        }
        Ok(server)
    }

    pub fn about(&self) -> About {
        let notes = self.room.notes();
        About {
            port: self.port,
            path: self.path.clone(),
            clients: notes.clients.iter().map(|c| c.1.clone()).collect(),
            requests: notes.requests.clone(),
            problem: notes.problem.clone(),
        }
    }

    /// What went through the serial port, the newest last.
    pub fn trace(&self) -> Vec<Passed> {
        self.room.notes().trace.iter().cloned().collect()
    }

    fn spawn(&mut self, name: &str, run: impl FnOnce() + Send + 'static) -> Said<()> {
        self.threads.push(thread(name, run)?);
        Ok(())
    }

    fn listen(&mut self, setup: &Setup) -> Said<Vec<TcpListener>> {
        let place = match setup.open {
            true => Ipv4Addr::UNSPECIFIED,
            false => Ipv4Addr::LOCALHOST,
        };
        let first = TcpListener::bind((place, setup.port)).map_err(|e| match e.kind() {
            ErrorKind::AddrInUse => format!(
                "Port {} is used by another program. Choose another one",
                setup.port
            ),
            _ => format!("Port {}: {e}", setup.port),
        })?;
        self.port = first.local_addr().map_err(|e| e.to_string())?.port();
        let mut all = vec![first];
        // Some programs find localhost only there. Not every computer has it.
        all.extend(TcpListener::bind((Ipv6Addr::LOCALHOST, self.port)).ok());
        for listener in &all {
            listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        }
        Ok(all)
    }

    fn speak_serial(
        &mut self,
        serial: Serial,
        model: kenwood::Model,
        hub: Arc<Hub>,
        who: String,
    ) -> Said<()> {
        // There is no telling who is at the other end.
        let desk = Desk {
            number: hub.number(),
            hub,
            room: self.room.clone(),
            who,
        };
        self.spawn("Kenwood", move || speak_serial(serial, model, desk))
    }
}

fn thread(name: &str, run: impl FnOnce() + Send + 'static) -> Said<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(run)
        .map_err(|e| e.to_string())
}

/// Who it is, in words.
fn named(from: SocketAddr) -> String {
    match from.ip() {
        ip if ip.is_loopback() => "This computer".into(),
        IpAddr::V6(ip) => ip.to_string(),
        IpAddr::V4(ip) => ip.to_string(),
    }
}

fn accept(listener: TcpListener, room: &Room, greet: impl Fn(TcpStream, SocketAddr)) {
    while !room.is_closed() {
        if arrives(&listener, LOOK).is_err() {
            continue;
        }
        let Ok((stream, from)) = listener.accept() else {
            std::thread::sleep(LOOK);
            continue;
        };
        // On some systems it takes over that the listener does not wait.
        let ready = stream
            .set_nonblocking(false)
            .and_then(|()| stream.set_nodelay(true))
            .and_then(|()| stream.set_write_timeout(Some(Duration::from_secs(3))));
        if ready.is_ok() {
            greet(stream, from);
        }
    }
}

/// Whether it is a web page that tries to speak to a program on this computer.
fn is_browser(bytes: &[u8]) -> bool {
    let line = bytes.split(|b| *b == b'\n').next().unwrap_or_default();
    line.windows(8).any(|w| w == b" HTTP/1.")
}

/// Reads until the program or the server goes away. What comes in is passed on, nothing at all every now and then.
pub fn read_on(
    stream: &mut TcpStream,
    room: &Room,
    mut pass: impl FnMut(&mut TcpStream, &[u8]) -> bool,
) {
    let mut buffer = [0; 4096];
    while !room.is_closed() {
        let count = match arrives(stream, LOOK).and_then(|()| stream.read(&mut buffer)) {
            Ok(0) => return,
            Ok(count) => count,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => 0,
            Err(_) => return,
        };
        if !pass(stream, &buffer[..count]) {
            return;
        }
    }
}

fn speak(mut stream: TcpStream, mut talk: Box<dyn Talk>, desk: Desk) {
    let room = desk.room.clone();
    let mut first = true;
    read_on(&mut stream, &room, |stream, bytes| {
        let mut answer = Vec::new();
        let mut goes_on = true;
        if bytes.is_empty() {
            talk.idle(&mut answer, &desk);
        } else {
            if std::mem::take(&mut first) && is_browser(bytes) {
                return false;
            }
            goes_on = talk.hear(bytes, &mut answer, &desk);
        }
        (answer.is_empty() || stream.write_all(&answer).is_ok()) && goes_on
    });
    let _ = stream.shutdown(Shutdown::Both);
}

fn speak_serial(mut serial: Serial, model: kenwood::Model, desk: Desk) {
    let mut talk = kenwood::Kenwood::new(model);
    while !desk.room.is_closed() {
        let mut answer = Vec::new();
        let done = serial.read(LOOK).and_then(|bytes| {
            match bytes.is_empty() {
                true => talk.idle(&mut answer, &desk),
                false => _ = talk.hear(&bytes, &mut answer, &desk),
            }
            match answer.is_empty() {
                true => Ok(()),
                false => serial.write(&answer),
            }
        });
        if let Err(reason) = done {
            desk.room.fails(reason);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_pages_are_not_heard() {
        assert!(is_browser(
            b"POST / HTTP/1.1\r\nHost: localhost\r\n\r\nF 14000000\n"
        ));
        assert!(!is_browser(b"F 14000000\n"));
        assert!(!is_browser(b"\\dump_state\n"));
    }

    #[test]
    fn the_same_request_is_counted() {
        let room = Room::default();
        for _ in 0..3 {
            room.note("This computer", "f");
            room.note("This computer", "m");
        }
        let notes = room.notes();
        let all: Vec<_> = notes
            .requests
            .iter()
            .map(|r| (r.text.as_str(), r.count))
            .collect();
        assert_eq!(all, [("m", 3), ("f", 3)]);
    }
}
