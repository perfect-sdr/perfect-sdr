// SPDX-License-Identifier: MPL-2.0

//! A serial port of this computer on the network, for a keyer or a rotator that another computer uses.
//!
//! What arrives from the port goes to every program that is connected. With RFC 2217, an addition to Telnet, a program
//! can also set the speed and the wires, as if the port were its own. Without it only the bytes go through.

use std::io::Write;
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::serial::Serial;
use crate::server::{Port, Room, read_on};

/// How long the port is held while nothing arrives. Whoever wants to write waits so long at most.
const LISTEN: Duration = Duration::from_millis(5);
/// The wires that come in are looked at every so many times.
const WIRES: u32 = 20;

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;
const BINARY: u8 = 0;
const SUPPRESS: u8 = 3;
const COM: u8 = 44;
/// What the server says has the number of the question and this.
const ANSWER: u8 = 100;
const MODEM_STATE: u8 = 107;

/// How the port is set now, for the questions about it.
struct Now {
    baud: u32,
    data: u8,
    parity: char,
    stop: u8,
    flow: u8,
    dtr: bool,
    rts: bool,
    broken: bool,
}

struct Listener {
    number: u64,
    stream: TcpStream,
    /// Of the wires, those it wants to hear about. Nothing before it has spoken of RFC 2217.
    mask: u8,
}

pub struct Shared {
    port: Mutex<(Serial, Now)>,
    listeners: Mutex<Vec<Listener>>,
    setup: Port,
    telnet: bool,
}

/// What a program sends, taken apart.
#[derive(Default)]
struct Telnet {
    state: State,
    /// What was agreed on, so that nobody answers an answer.
    agreed: Vec<u8>,
    part: Vec<u8>,
    data: Vec<u8>,
    /// Options and numbers of the word before them.
    options: Vec<(u8, u8)>,
    /// What concerns the port.
    asked: Vec<Vec<u8>>,
}

#[derive(Default, PartialEq)]
enum State {
    #[default]
    Data,
    Command,
    Option(u8),
    Part,
    PartCommand,
}

impl Telnet {
    fn hear(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.state = match (&self.state, byte) {
                (State::Data, IAC) => State::Command,
                (State::Data, _) => {
                    self.data.push(byte);
                    State::Data
                }
                (State::Command, IAC) => {
                    self.data.push(IAC);
                    State::Data
                }
                (State::Command, WILL..=DONT) => State::Option(byte),
                (State::Command, SB) => {
                    self.part.clear();
                    State::Part
                }
                (State::Command, _) => State::Data,
                (State::Option(word), _) => {
                    self.options.push((*word, byte));
                    State::Data
                }
                (State::Part, IAC) => State::PartCommand,
                (State::Part, _) => {
                    // None of them is long.
                    if self.part.len() < 256 {
                        self.part.push(byte);
                    }
                    State::Part
                }
                (State::PartCommand, IAC) => {
                    self.part.push(IAC);
                    State::Part
                }
                (State::PartCommand, SE) => {
                    if self.part.first() == Some(&COM) {
                        self.asked.push(self.part[1..].to_vec());
                    }
                    State::Data
                }
                (State::PartCommand, _) => State::Data,
            };
        }
    }

    /// Says yes to what is needed here and no to the rest, but only once.
    fn agree(&mut self) -> Vec<u8> {
        let mut answer = Vec::new();
        for (word, option) in std::mem::take(&mut self.options) {
            let known = [BINARY, SUPPRESS, COM].contains(&option);
            let yes = match word {
                WILL if known => DO,
                WILL => DONT,
                DO if known => WILL,
                DO => WONT,
                _ => continue,
            };
            // The two directions of an option are agreed on by themselves.
            let key = option.wrapping_mul(2).wrapping_add(u8::from(word == DO));
            if !self.agreed.contains(&key) {
                self.agreed.push(key);
                answer.extend([IAC, yes, option]);
            }
        }
        answer
    }
}

/// A part of the negotiation, with its frame.
fn part(command: u8, value: &[u8]) -> Vec<u8> {
    let mut all = vec![IAC, SB, COM, command];
    for &byte in value {
        all.push(byte);
        if byte == IAC {
            all.push(IAC);
        }
    }
    all.extend([IAC, SE]);
    all
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn new(serial: Serial, setup: &Port, telnet: bool) -> Arc<Self> {
        let now = Now {
            baud: setup.baud,
            data: setup.data,
            parity: setup.parity,
            stop: setup.stop,
            flow: 1,
            dtr: setup.dtr,
            rts: setup.rts,
            broken: false,
        };
        Arc::new(Self {
            port: Mutex::new((serial, now)),
            listeners: Mutex::default(),
            setup: setup.clone(),
            telnet,
        })
    }

    /// Passes on what the port says, to all programs.
    pub fn read_on(&self, room: &Room) {
        let mut wires = None;
        let mut round = 0;
        while !room.is_closed() {
            let read = lock(&self.port).0.read(LISTEN);
            match read {
                Ok(bytes) if bytes.is_empty() => {
                    // Mutexes are not fair, and somebody may want to write.
                    std::thread::sleep(Duration::from_millis(1));
                }
                Ok(bytes) => {
                    room.trace(false, &bytes);
                    let doubled = || {
                        bytes
                            .iter()
                            .flat_map(|b| std::iter::repeat_n(*b, if *b == IAC { 2 } else { 1 }))
                    };
                    let bytes = if self.telnet {
                        doubled().collect()
                    } else {
                        bytes.clone()
                    };
                    self.tell(&bytes, |_| true);
                }
                Err(reason) => return room.fails(reason),
            }
            round += 1;
            if self.telnet && round % WIRES == 0 {
                let now = lock(&self.port).0.wires();
                let before = wires.replace(now).unwrap_or(now);
                if now != before {
                    let state = modem_state(now, before);
                    // The lower half says what has changed.
                    self.tell(&part(MODEM_STATE, &[state]), |mask| mask & state != 0);
                }
            }
        }
    }

    fn tell(&self, bytes: &[u8], wants: impl Fn(u8) -> bool) {
        lock(&self.listeners).retain_mut(|l| {
            if !wants(l.mask) {
                return true;
            }
            let heard = l.stream.write_all(bytes).is_ok();
            if !heard {
                let _ = l.stream.shutdown(Shutdown::Both);
            }
            heard
        });
    }

    /// Serves one program until it leaves.
    pub fn serve(&self, number: u64, mut stream: TcpStream, room: &Room) {
        let Ok(copy) = stream.try_clone() else { return };
        lock(&self.listeners).push(Listener {
            number,
            stream: copy,
            mask: 0,
        });
        let mut telnet = Telnet::default();
        read_on(&mut stream, room, |stream, bytes| {
            if bytes.is_empty() {
                return true;
            }
            if !self.telnet {
                return self.write(bytes, room);
            }
            telnet.hear(bytes);
            let mut answer = telnet.agree();
            for asked in std::mem::take(&mut telnet.asked) {
                answer.extend(self.set(number, &asked));
            }
            let data = std::mem::take(&mut telnet.data);
            let written = data.is_empty() || self.write(&data, room);
            // Two threads write to it, so both do it while they hold the list.
            let listeners = lock(&self.listeners);
            let said = answer.is_empty() || stream.write_all(&answer).is_ok();
            drop(listeners);
            written && said
        });
        let mut listeners = lock(&self.listeners);
        listeners.retain(|l| l.number != number);
        let empty = listeners.is_empty();
        drop(listeners);
        let _ = stream.shutdown(Shutdown::Both);
        if empty {
            // The next one finds the port as it was set up, and no wire stays on that a program has switched on.
            self.reset();
        }
    }

    fn write(&self, bytes: &[u8], room: &Room) -> bool {
        room.trace(true, bytes);
        match lock(&self.port).0.write(bytes) {
            Ok(()) => true,
            Err(reason) => {
                room.fails(reason);
                false
            }
        }
    }

    fn reset(&self) {
        let mut port = lock(&self.port);
        let (serial, now) = &mut *port;
        let setup = &self.setup;
        if now.broken {
            serial.send_break(false);
            now.broken = false;
        }
        if now.dtr != setup.dtr {
            serial.dtr(setup.dtr);
        }
        if now.rts != setup.rts {
            serial.rts(setup.rts);
        }
        if now.baud != setup.baud {
            serial.baud(setup.baud);
        }
        if now.data != setup.data {
            serial.data(setup.data);
        }
        if now.parity != setup.parity {
            serial.parity(setup.parity);
        }
        if now.stop != setup.stop {
            serial.stop(setup.stop);
        }
        if now.flow != 1 {
            serial.flow(1);
        }
        *now = Now {
            baud: setup.baud,
            data: setup.data,
            parity: setup.parity,
            stop: setup.stop,
            flow: 1,
            dtr: setup.dtr,
            rts: setup.rts,
            broken: false,
        };
    }

    /// Does what a program wants from the port and says how it is now, which is also the answer to a question.
    fn set(&self, number: u64, asked: &[u8]) -> Vec<u8> {
        let Some((&command, value)) = asked.split_first() else {
            return Vec::new();
        };
        let first = value.first().copied().unwrap_or(0);
        let mut port = lock(&self.port);
        let (serial, now) = &mut *port;
        let said = match command {
            // Who is there.
            0 if value.is_empty() => b"Perfect SDR".to_vec(),
            0 => return Vec::new(),
            1 => {
                if let Ok(four) = <[u8; 4]>::try_from(value) {
                    let baud = u32::from_be_bytes(four);
                    if baud > 0 && baud != now.baud && serial.baud(baud) {
                        now.baud = baud;
                    }
                }
                now.baud.to_be_bytes().to_vec()
            }
            2 => {
                if (5..=8).contains(&first) && serial.data(first) {
                    now.data = first;
                }
                vec![now.data]
            }
            3 => {
                let kinds = ['N', 'O', 'E'];
                let kind = kinds.get(usize::from(first).wrapping_sub(1));
                if let Some(kind) = kind.filter(|k| serial.parity(**k)) {
                    now.parity = *kind;
                }
                let place = kinds.iter().position(|k| *k == now.parity);
                vec![place.unwrap_or(0) as u8 + 1]
            }
            4 => {
                if first > 0 && serial.stop(first) {
                    now.stop = first;
                }
                vec![now.stop]
            }
            5 => {
                match first {
                    1..=3 if serial.flow(first) => now.flow = first,
                    5 | 6 => {
                        now.broken = first == 5;
                        serial.send_break(now.broken);
                    }
                    8 | 9 => {
                        now.dtr = first == 8;
                        serial.dtr(now.dtr);
                    }
                    11 | 12 => {
                        now.rts = first == 11;
                        serial.rts(now.rts);
                    }
                    _ => {}
                }
                vec![match first {
                    0..=3 => now.flow,
                    4..=6 => 6 - u8::from(now.broken),
                    7..=9 => 9 - u8::from(now.dtr),
                    10..=12 => 12 - u8::from(now.rts),
                    // The flow the other way is the same.
                    _ => now.flow + 13,
                }]
            }
            // Errors on the line are not told.
            10 => vec![0],
            11 => {
                let mut listeners = lock(&self.listeners);
                if let Some(own) = listeners.iter_mut().find(|l| l.number == number) {
                    own.mask = first;
                }
                vec![first]
            }
            12 => {
                serial.clear(first);
                vec![first]
            }
            _ => return Vec::new(),
        };
        part(command + ANSWER, &said)
    }
}

fn modem_state(now: [bool; 4], before: [bool; 4]) -> u8 {
    let bits = |wires: [bool; 4]| {
        let wires = wires.iter().enumerate();
        wires.fold(0, |all, (i, on)| all | u8::from(*on) << i)
    };
    bits(now) << 4 | (bits(now) ^ bits(before))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telnet_is_taken_apart_wherever_it_is_cut() {
        let all = [
            b'A', IAC, IAC, IAC, WILL, COM, IAC, DO, 1, IAC, SB, COM, 1, 0, 0, IAC, IAC, 0, IAC,
            SE, b'B',
        ];
        for cut in 0..all.len() {
            let mut telnet = Telnet::default();
            telnet.hear(&all[..cut]);
            telnet.hear(&all[cut..]);
            assert_eq!(telnet.data, [b'A', IAC, b'B'], "{cut}");
            assert_eq!(telnet.asked, [[1, 0, 0, 255, 0]], "{cut}");
            assert_eq!(telnet.agree(), [IAC, DO, COM, IAC, WONT, 1], "{cut}");
            // Nobody answers an answer.
            telnet.hear(&[IAC, WILL, COM]);
            assert!(telnet.agree().is_empty());
        }
    }

    #[test]
    fn the_wires_say_what_changed() {
        let state = modem_state([true, false, false, true], [true, true, false, false]);
        assert_eq!(state, 0b1001_1010);
    }
}
