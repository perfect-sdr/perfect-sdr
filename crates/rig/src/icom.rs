// SPDX-License-Identifier: MPL-2.0

//! The client for the network port of Icom radios, for example IC-705, IC-7610, IC-9700 and IC-905.
//!
//! Icom does not document it. What is known here comes from kappanhang (MIT, Norbert Varga HA2NON and Akos Marton
//! ES1AKOS) and icom-lan (MIT, Sergey Morozik KN4KYD); only the table in [`hide`] is taken from there. Two UDP ports matter: the first for the login
//! and one for CI-V, the serial protocol of Icom, which every manual describes. The third one, for sound, stays closed.

use std::collections::VecDeque;
use std::hash::{BuildHasher, RandomState};
use std::io::ErrorKind;
use std::net::{ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use crate::wire::Wire;
use crate::{Error, Result, Stop, host_and_port, lost};

pub const PORT: u16 = 50001;

const PING: Duration = Duration::from_millis(500);
/// The radio notices lost packets by the numbers of later ones, so there is always a later one.
const IDLE: Duration = Duration::from_millis(100);
/// Without any packet for this long the radio is gone.
const SILENCE: Duration = Duration::from_secs(5);
const ANSWER: Duration = Duration::from_secs(5);
const RENEW: Duration = Duration::from_secs(60);

// Kinds of packets.
const DATA: u16 = 0;
const RESEND: u16 = 1;
const SEARCH: u16 = 3;
const HERE: u16 = 4;
const GOODBYE: u16 = 5;
const READY: u16 = 6;
const PINGS: u16 = 7;

/// User and password are hidden with this table, which every program for these radios knows. It protects nothing.
fn hide(text: &str) -> [u8; 16] {
    const TABLE: &[u8; 95] = b"\x47\x5d\x4c\x42\x66\x20\x23\x46\x4e\x57\x45\x3d\x67\x76\x60\x41\x62\x39\x59\x2d\x68\x7e\
        \x7c\x65\x7d\x49\x29\x72\x73\x78\x21\x6e\x5a\x5e\x4a\x3e\x71\x2c\x2a\x54\x3c\x3a\x63\x4f\x43\x75\x27\x79\x5b\x35\
        \x70\x48\x6b\x56\x6f\x34\x32\x6c\x30\x61\x6d\x7b\x2f\x4b\x64\x38\x2b\x2e\x50\x40\x3f\x55\x33\x37\x25\x77\x24\x26\
        \x74\x6a\x28\x53\x4d\x69\x22\x5c\x44\x31\x36\x58\x3b\x7a\x51\x5f\x52";
    let mut hidden = [0; 16];
    for (i, (byte, out)) in text.bytes().zip(&mut hidden).enumerate() {
        let place = match byte as usize + i {
            p if p > 126 => 32 + p % 127,
            p => p,
        };
        *out = TABLE.get(place.wrapping_sub(32)).copied().unwrap_or(0);
    }
    hidden
}

fn half(packet: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([packet[at], packet[at + 1]])
}

fn word(packet: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([packet[at], packet[at + 1], packet[at + 2], packet[at + 3]])
}

/// The text up to the first zero.
fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

/// One of the UDP ports of the radio, with the things they have in common: numbers, pings and lost packets.
struct Port {
    socket: UdpSocket,
    /// Who we are for the radio, and who it is.
    here: u32,
    there: Option<u32>,
    number: u16,
    /// What was sent, in case the radio has not received it.
    sent: VecDeque<(u16, Vec<u8>)>,
    last_sent: Instant,
    ping: u16,
    last_ping: Instant,
    heard: Instant,
}

impl Port {
    fn new(host: &str, port: u16) -> Result<Self> {
        let place = (host, port)
            .to_socket_addrs()
            .ok()
            // Icom radios only know IPv4, but names often have both.
            .and_then(|all| {
                let mut all: Vec<_> = all.collect();
                all.sort_by_key(|a| !a.is_ipv4());
                all.into_iter().next()
            })
            .ok_or_else(|| lost(format!("{host} is unknown")))?;
        let any = if place.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        let socket = UdpSocket::bind(any).map_err(lost)?;
        socket.connect(place).map_err(lost)?;
        let now = Instant::now();
        Ok(Self {
            socket,
            here: random() | 1,
            there: None,
            number: 1,
            sent: VecDeque::new(),
            last_sent: now,
            ping: 0,
            last_ping: now,
            heard: now,
        })
    }

    fn local(&self) -> Result<u16> {
        Ok(self.socket.local_addr().map_err(lost)?.port())
    }

    fn packet(&self, kind: u16, number: u16, content: &[u8]) -> Vec<u8> {
        let mut packet = Vec::with_capacity(16 + content.len());
        packet.extend(((16 + content.len()) as u32).to_le_bytes());
        packet.extend(kind.to_le_bytes());
        packet.extend(number.to_le_bytes());
        packet.extend(self.here.to_be_bytes());
        packet.extend(self.there.unwrap_or(0).to_be_bytes());
        packet.extend(content);
        packet
    }

    fn put(&self, packet: &[u8]) -> Result<()> {
        match self.socket.send(packet) {
            Ok(_) => Ok(()),
            // The echo of an earlier packet to a closed port. If it stays closed the silence tells.
            Err(e) if is_refusal(e.kind()) => Ok(()),
            Err(e) => Err(lost(e)),
        }
    }

    /// Sends something that the radio may ask for again.
    fn send(&mut self, content: &[u8]) -> Result<()> {
        let packet = self.packet(DATA, self.number, content);
        self.put(&packet)?;
        self.sent.push_back((self.number, packet));
        if self.sent.len() > 200 {
            self.sent.pop_front();
        }
        self.number = self.number.wrapping_add(1);
        self.last_sent = Instant::now();
        Ok(())
    }

    fn send_again(&self, number: u16) -> Result<()> {
        match self.sent.iter().find(|s| s.0 == number) {
            Some((_, packet)) => self.put(packet),
            None => self.put(&self.packet(DATA, number, &[])),
        }
    }

    /// Finds the radio at this port.
    fn open(&mut self, stop: &Stop) -> Result<()> {
        for (kind, number, answer) in [(SEARCH, 0, HERE), (READY, 1, READY)] {
            let start = Instant::now();
            let mut next = start;
            loop {
                stop.check()?;
                if start.elapsed() > ANSWER {
                    return Err(lost("no Icom radio answers at this address"));
                }
                if Instant::now() >= next {
                    self.put(&self.packet(kind, number, &[]))?;
                    next += PING;
                }
                if let Some(packet) = self.receive(Duration::from_millis(50))?
                    && half(&packet, 4) == answer
                {
                    self.there = Some(u32::from_be_bytes([
                        packet[8], packet[9], packet[10], packet[11],
                    ]));
                    break;
                }
            }
        }
        self.heard = Instant::now();
        Ok(())
    }

    /// The next packet that matters, if one comes in this time. Answers the others.
    fn receive(&mut self, wait: Duration) -> Result<Option<Vec<u8>>> {
        let mut buffer = [0; 2048];
        self.socket
            .set_read_timeout(Some(wait.max(Duration::from_millis(1))))
            .map_err(lost)?;
        let length = match self.socket.recv(&mut buffer) {
            Ok(length) => length,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                return Ok(None);
            }
            Err(e) if is_refusal(e.kind()) => return Ok(None),
            Err(e) => return Err(lost(e)),
        };
        let packet = &buffer[..length];
        if length < 16 {
            return Ok(None);
        }
        self.heard = Instant::now();
        match half(packet, 4) {
            PINGS if length == 21 => {
                if packet[16] == 0 {
                    let content = [1, packet[17], packet[18], packet[19], packet[20]];
                    self.put(&self.packet(PINGS, half(packet, 6), &content))?;
                }
                Ok(None)
            }
            RESEND if length == 16 => self.send_again(half(packet, 6)).map(|()| None),
            RESEND => {
                for range in packet[16..].as_chunks::<4>().0 {
                    let (first, last) = (half(range, 0), half(range, 2));
                    let count = last.wrapping_sub(first).min(100);
                    for i in 0..=count {
                        self.send_again(first.wrapping_add(i))?;
                    }
                }
                Ok(None)
            }
            GOODBYE => Err(lost("the radio has ended the connection")),
            DATA if length == 16 => Ok(None),
            _ => Ok(Some(packet.to_vec())),
        }
    }

    /// Shows the radio that we are still there, and notices if it is not.
    fn keep(&mut self) -> Result<()> {
        if self.heard.elapsed() > SILENCE {
            return Err(lost("the radio does not answer any more"));
        }
        if self.last_ping.elapsed() >= PING {
            let mut content = [0; 5];
            content[1..].copy_from_slice(&random().to_le_bytes());
            self.put(&self.packet(PINGS, self.ping, &content))?;
            self.ping = self.ping.wrapping_add(1);
            self.last_ping = Instant::now();
        }
        if self.last_sent.elapsed() >= IDLE {
            self.send(&[])?;
        }
        Ok(())
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        if self.there.is_some() {
            for _ in 0..2 {
                let _ = self.put(&self.packet(GOODBYE, 0, &[]));
            }
        }
    }
}

fn is_refusal(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::ConnectionRefused | ErrorKind::ConnectionReset
    )
}

fn random() -> u32 {
    RandomState::new().hash_one(0) as u32
}

/// The first port after the login, until it is dropped.
struct Control {
    port: Port,
    /// Counts what is asked on this port.
    count: u16,
    request: u16,
    token: u32,
    renewed: Instant,
}

impl Control {
    fn login(mut port: Port, user: &str, password: &str, stop: &Stop) -> Result<Self> {
        let request = random() as u16;
        let mut login = [0; 0x70];
        login[..4].copy_from_slice(&0x70u32.to_be_bytes());
        login[4] = 1;
        login[10..12].copy_from_slice(&request.to_le_bytes());
        login[0x30..0x40].copy_from_slice(&hide(user));
        login[0x40..0x50].copy_from_slice(&hide(password));
        login[0x50..0x5b].copy_from_slice(b"perfect-sdr");
        port.send(&login)?;
        let answer = wait(&mut port, stop, |p| p.len() == 0x60)?;
        match word(&answer, 0x30) {
            0xfeff_ffff => {
                return Err(Error::Refused(
                    "The radio does not accept this user name and password".into(),
                ));
            }
            0xffff_ffff => return Err(busy()),
            _ => {}
        }
        let mut control = Self {
            port,
            count: 1,
            request,
            token: word(&answer, 0x1c),
            renewed: Instant::now(),
        };
        control.token(2)?;
        control.token(5)?;
        Ok(control)
    }

    /// The beginning of everything that is asked after the login.
    fn ask(&mut self, length: usize, what: u8) -> Vec<u8> {
        let mut content = vec![0; length];
        content[..4].copy_from_slice(&(length as u32).to_be_bytes());
        content[4..6].copy_from_slice(&[1, what]);
        content[6..8].copy_from_slice(&self.count.to_be_bytes());
        content[10..12].copy_from_slice(&self.request.to_le_bytes());
        content[12..16].copy_from_slice(&self.token.to_le_bytes());
        self.count = self.count.wrapping_add(1);
        content
    }

    /// 1 gives the access back, 2 confirms it and 5 makes it last longer.
    fn token(&mut self, what: u8) -> Result<()> {
        let content = self.ask(0x30, what);
        self.renewed = Instant::now();
        self.port.send(&content)
    }

    /// Asks for the CI-V port and returns its number.
    fn request(&mut self, radio: &Radio, user: &str, ports: [u16; 2], stop: &Stop) -> Result<u16> {
        let mut content = self.ask(0x80, 3);
        content[0x10..0x20].copy_from_slice(&radio.id);
        let name = &radio.name.as_bytes()[..radio.name.len().min(31)];
        content[0x30..0x30 + name.len()].copy_from_slice(name);
        content[0x50..0x60].copy_from_slice(&hide(user));
        // Sound from the radio would be 16 bits at 16 kHz, if we opened its port. No sound to the radio.
        content[0x60..0x64].copy_from_slice(&[1, 0, 4, 0]);
        for (at, value) in [
            (0x64, 16_000),
            (0x68, 16_000),
            (0x6c, u32::from(ports[0])),
            (0x70, u32::from(ports[1])),
            (0x74, 150),
        ] {
            content[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
        content[0x78] = 1;
        self.port.send(&content)?;
        let answer = wait(&mut self.port, stop, |p| p.len() == 0x50)?;
        if word(&answer, 0x30) != 0 {
            return Err(busy());
        }
        match u16::from_be_bytes([answer[0x42], answer[0x43]]) {
            0 => Err(busy()),
            port => Ok(port),
        }
    }

    fn keep(&mut self) -> Result<()> {
        while let Some(packet) = self.port.receive(Duration::ZERO)? {
            let ended = match packet.len() {
                0x50 => word(&packet, 0x30) == 0xffff_ffff || packet[0x40] == 1,
                0x40 => packet[0x15] == 5 && word(&packet, 0x30) == 0xffff_ffff,
                _ => false,
            };
            if ended {
                return Err(lost("the radio has ended the connection"));
            }
        }
        if self.renewed.elapsed() >= RENEW {
            self.token(5)?;
        }
        self.port.keep()
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        // The radio may ask for a lost packet once more.
        if self.token(1).is_ok() {
            let end = Instant::now() + Duration::from_millis(250);
            while Instant::now() < end {
                if self.port.receive(Duration::from_millis(20)).is_err() {
                    break;
                }
                let _ = self.port.keep();
            }
        }
    }
}

fn busy() -> Error {
    lost("the radio is not ready, or another program is connected to it")
}

/// Waits for a packet, and keeps the port alive meanwhile.
fn wait(port: &mut Port, stop: &Stop, wanted: impl Fn(&[u8]) -> bool) -> Result<Vec<u8>> {
    let start = Instant::now();
    while start.elapsed() < ANSWER {
        stop.check()?;
        if let Some(packet) = port.receive(Duration::from_millis(20))?
            && wanted(&packet)
        {
            return Ok(packet);
        }
        port.keep()?;
    }
    Err(lost("the radio does not answer the login"))
}

/// What the radio tells about itself after the login.
struct Radio {
    id: [u8; 16],
    name: String,
    /// On the CI-V bus.
    address: u8,
}

impl Radio {
    /// The list of radios behind this address. There is one, unless it is a server from Icom.
    fn read(packet: &[u8]) -> Option<Self> {
        let first = packet.get(0x42..0xa8)?;
        Some(Self {
            id: first[..16].try_into().ok()?,
            name: text(&first[16..48]),
            address: first[82],
        })
    }
}

pub struct Icom {
    // They are dropped in this order: first the CI-V port, then the login.
    civ: Civ,
    control: Control,
    radio: Radio,
}

impl Icom {
    pub fn connect(address: &str, user: &str, password: &str, stop: &Stop) -> Result<Self> {
        let (host, port) = host_and_port(address, PORT)?;
        let mut port = Port::new(&host, port)?;
        port.open(stop)?;
        let mut control = Control::login(port, user, password, stop)?;
        let list = wait(&mut control.port, stop, |p| p.len() >= 0xa8 && p[0x15] == 2)?;
        let radio = Radio::read(&list).ok_or_else(busy)?;
        // Our own ports have to be known before the radio tells its own. The one for sound is never used.
        let sound = UdpSocket::bind("0.0.0.0:0").map_err(lost)?;
        let mut civ = Port::new(&host, 1)?;
        let ports = [civ.local()?, sound.local_addr().map_err(lost)?.port()];
        let number = control.request(&radio, user, ports, stop)?;
        let place = control.port.socket.peer_addr().map_err(lost)?;
        civ.socket.connect((place.ip(), number)).map_err(lost)?;
        civ.open(stop)?;
        let mut civ = Civ {
            port: civ,
            count: 0,
        };
        civ.switch(true)?;
        Ok(Self {
            civ,
            control,
            radio,
        })
    }

    /// What the radio calls itself, and its address on the CI-V bus.
    pub fn radio(&self) -> (&str, u8) {
        (&self.radio.name, self.radio.address)
    }
}

impl Wire for Icom {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        // Each packet carries one frame, whose length is a single byte.
        for part in bytes.chunks(200) {
            self.civ.send(part)?;
        }
        Ok(())
    }

    fn read(&mut self, into: &mut Vec<u8>, wait: Duration) -> Result<()> {
        // The packets in between, such as the answers to pings, come without anything.
        let end = Instant::now() + wait;
        loop {
            self.keep()?;
            let left = end.saturating_duration_since(Instant::now());
            let packet = self.civ.port.receive(left.min(Duration::from_millis(15)))?;
            if let Some(packet) = packet
                && packet.get(16) == Some(&0xc1)
            {
                into.extend(&packet[21.min(packet.len())..]);
                return Ok(());
            }
            if left.is_zero() {
                return Ok(());
            }
        }
    }

    fn keep(&mut self) -> Result<()> {
        self.control.keep()?;
        self.civ.port.keep()
    }
}

/// The CI-V port, closed when it is dropped.
struct Civ {
    port: Port,
    count: u16,
}

impl Civ {
    /// Opens or closes the stream of CI-V frames.
    fn switch(&mut self, on: bool) -> Result<()> {
        let [high, low] = self.count.to_be_bytes();
        self.count = self.count.wrapping_add(1);
        self.port
            .send(&[0xc0, 1, 0, high, low, if on { 4 } else { 0 }])
    }

    fn send(&mut self, bytes: &[u8]) -> Result<()> {
        let [high, low] = self.count.to_be_bytes();
        self.count = self.count.wrapping_add(1);
        let mut content = vec![0xc1, bytes.len() as u8, 0, high, low];
        content.extend(bytes);
        self.port.send(&content)
    }
}

impl Drop for Civ {
    fn drop(&mut self) {
        let _ = self.switch(false);
    }
}
