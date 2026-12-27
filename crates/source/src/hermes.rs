// SPDX-License-Identifier: MPL-2.0

//! Hermes Lite 2 and other radios with the first protocol of openHPSDR, over the network.
//!
//! An address is `hl2://host`. Everything goes through one UDP port. The program asks who is there, starts the radio,
//! and then both sides send packets of 1032 bytes all the time: the radio its samples, the program settings, each at a
//! place ("address") of its own. From the openHPSDR documents "Metis" and "USB protocol" and the protocol page of the
//! Hermes Lite 2.
//!
//! These radios can transmit. Every packet from here carries the bit that keeps them receiving, silence instead of a
//! signal, and no power.

use std::io;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use num_complex::Complex32;
use perfect_sdr_wait::arrives;

use crate::address::{addresses, split};
use crate::offers::{self, Offer, offers};
use crate::resample::Resampler;
use crate::{Control, Gain, Receiver, ReceiverInfo, SampleStream};

/// What the addresses begin with.
pub const SCHEME: &str = "hl2://";
pub const DEFAULT_PORT: u16 = 1024;

const ATTEMPTS: usize = 4;
const ANSWER: Duration = Duration::from_millis(500);
/// How often a waiting read looks whether it should end.
const PATIENCE: Duration = Duration::from_millis(100);
/// How long a radio may send nothing.
const SILENCE: Duration = Duration::from_secs(3);
/// A radio that hears nothing from its program stops after some time.
const SIGN_OF_LIFE: Duration = Duration::from_millis(10);

const PACKET: usize = 1032;
const HEAD: usize = 8;
const FRAME: usize = 512;
/// Begins every frame.
const SYNC: [u8; 3] = [0x7f; 3];
/// Samples in a frame with one receiver, and the bytes of one: I and Q with 24 bits, and a microphone with 16.
const SAMPLES: usize = 63;
const SAMPLE: usize = 8;

/// The rates of the radio, and the number of the one that is used.
const RATES: [u32; 4] = [48_000, 96_000, 192_000, 384_000];
/// How much of its rate the radio receives well.
const GOOD_PART: f64 = 0.92;

/// The places of the settings.
const GENERAL: u8 = 0x00;
const TRANSMIT_FREQUENCY: u8 = 0x01;
const RECEIVE_FREQUENCY: u8 = 0x02;
const POWER: u8 = 0x09;
const AMPLIFIER: u8 = 0x0a;
/// They are sent in turn, and those that change also at once.
const PLACES: [u8; 5] = [
    GENERAL,
    RECEIVE_FREQUENCY,
    AMPLIFIER,
    TRANSMIT_FREQUENCY,
    POWER,
];
/// Lets the receiver have a frequency of its own.
const DUPLEX: u32 = 1 << 2;

const HERMES_LITE: u8 = 6;

/// Gain is counted in these steps of 3 dB.
const STEP_DB: i32 = 3;
/// Automatic gain begins at 18 dB and goes no higher. The maker advises 12 to 24 dB.
const HIGHEST_AUTO_STEP: usize = 10;
/// Automatic gain waits this long before it goes down once more, or up.
const DOWN_AGAIN: Duration = Duration::from_millis(150);
const UP_AGAIN: Duration = Duration::from_secs(5);

/// Which radio answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Board(u8);

impl Board {
    fn name(self) -> &'static str {
        match self.0 {
            0 => "Metis",
            1 => "Hermes",
            2 => "Griffin",
            4 => "Angelia (ANAN-100D)",
            5 => "Orion (ANAN-200D)",
            HERMES_LITE => "Hermes Lite 2",
            10 => "Orion MkII (ANAN)",
            _ => "openHPSDR radio",
        }
    }

    /// Lowest and highest frequency in Hz.
    fn range(self) -> (f64, f64) {
        match self.0 {
            HERMES_LITE => (10e3, 38.4e6),
            _ => (10e3, 61.44e6),
        }
    }

    /// In tenths of a dB, lowest first.
    fn gains(self) -> Vec<i32> {
        let (lowest, highest) = match self.0 {
            HERMES_LITE => (-12, 48),
            _ => (-31, 0),
        };
        let steps = (highest - lowest) / STEP_DB;
        (0..=steps)
            .map(|i| 10 * (highest - (steps - i) * STEP_DB))
            .collect()
    }

    /// What is written for one of the gains.
    fn gain_setting(self, tenths: i32) -> u32 {
        let db = tenths / 10;
        match self.0 {
            // The amplifier directly, from -12 dB on.
            HERMES_LITE => 1 << 6 | (db + 12) as u32,
            // An attenuator.
            _ => 1 << 5 | (-db) as u32,
        }
    }
}

pub fn connect(rest: &str) -> io::Result<Receiver> {
    let (host, port) = split(rest, DEFAULT_PORT)?;
    let mut last = io::Error::new(io::ErrorKind::NotFound, "host not found");
    for address in addresses(&host, port)? {
        let own = match address.is_ipv4() {
            true => "0.0.0.0:0",
            false => "[::]:0",
        };
        let socket = UdpSocket::bind(own)?;
        socket.connect(address)?;
        match ask(&socket) {
            Ok(board) => return start(socket, board),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Asks who is there. Packets can get lost, so more than once.
fn ask(socket: &UdpSocket) -> io::Result<Board> {
    let mut question = [0; 63];
    question[..3].copy_from_slice(&[0xef, 0xfe, 2]);
    let mut answer = [0; PACKET];
    for _ in 0..ATTEMPTS {
        socket.send(&question)?;
        let limit = Instant::now() + ANSWER;
        while Instant::now() < limit {
            let Ok(length) = arrives(socket, ANSWER).and_then(|()| socket.recv(&mut answer)) else {
                break;
            };
            match answer[..length] {
                [0xef, 0xfe, 2, ..] if length > 10 => return Ok(Board(answer[10])),
                [0xef, 0xfe, 3, ..] => {
                    return Err(io::Error::new(
                        io::ErrorKind::ConnectionRefused,
                        "another program uses the Hermes Lite 2 at the moment",
                    ));
                }
                _ => {}
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "no Hermes Lite 2 answers at this address. Is it on and in the same network?",
    ))
}

/// What both halves know.
struct Shared {
    frequency: u32,
    /// Its place in the list of gains.
    step: usize,
    is_auto: bool,
    /// Number of the next packet.
    number: u32,
    /// The next of [`PLACES`].
    next: usize,
    sent: Option<Instant>,
}

struct Link {
    socket: UdpSocket,
    board: Board,
    gains: Vec<i32>,
    shared: Mutex<Shared>,
    closed: AtomicBool,
}

impl Link {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn value(&self, place: u8, shared: &Shared) -> u32 {
        match place {
            GENERAL => (RATES.len() as u32 - 1) << 24 | DUPLEX,
            RECEIVE_FREQUENCY | TRANSMIT_FREQUENCY => shared.frequency,
            AMPLIFIER => self.board.gain_setting(self.gains[shared.step]),
            // No power, and the amplifier for sending is off.
            _ => 0,
        }
    }

    /// Sends two settings: this one, or the one whose turn it is, and the next.
    fn send(&self, shared: &mut Shared, first: Option<u8>) -> io::Result<()> {
        // All that is not written below is silence.
        let mut packet = [0; PACKET];
        packet[..4].copy_from_slice(&[0xef, 0xfe, 1, 2]);
        packet[4..HEAD].copy_from_slice(&shared.number.to_be_bytes());
        shared.number = shared.number.wrapping_add(1);
        let mut first = first;
        for frame in packet[HEAD..].as_chunks_mut::<FRAME>().0 {
            let place = first.take().unwrap_or_else(|| {
                shared.next = (shared.next + 1) % PLACES.len();
                PLACES[shared.next]
            });
            frame[..3].copy_from_slice(&SYNC);
            // The lowest bit would make the radio transmit.
            frame[3] = place << 1;
            frame[4..8].copy_from_slice(&self.value(place, shared).to_be_bytes());
        }
        shared.sent = Some(Instant::now());
        self.socket.send(&packet).map(|_| ())
    }

    fn switch(&self, on: bool) -> io::Result<()> {
        let mut packet = [0; 64];
        packet[..4].copy_from_slice(&[0xef, 0xfe, 4, on.into()]);
        self.socket.send(&packet).map(|_| ())
    }
}

fn start(socket: UdpSocket, board: Board) -> io::Result<Receiver> {
    let gains = board.gains();
    let step = HIGHEST_AUTO_STEP.min(gains.len() - 1);
    let offers = offers(&RATES, GOOD_PART);
    let offer = offers[offers.len() - 1];
    let info = ReceiverInfo {
        name: board.name().into(),
        gain_count: gains.len(),
        gains: gains.clone(),
        range: board.range(),
        fixed: None,
        bypass: false,
        gain_is_fixed: false,
        rates: offers::rates(&offers),
        is_shared: false,
    };
    let link = Arc::new(Link {
        socket,
        board,
        gains,
        shared: Mutex::new(Shared {
            frequency: 7_100_000,
            step,
            is_auto: true,
            number: 0,
            next: 0,
            sent: None,
        }),
        closed: AtomicBool::new(false),
    });
    // The radio should know all settings before it begins.
    let mut shared = link.shared();
    for place in PLACES {
        link.send(&mut shared, Some(place))?;
    }
    drop(shared);
    link.switch(true)?;
    Ok(Receiver {
        info,
        stream: Box::new(HermesStream {
            link: link.clone(),
            packet: [0; PACKET + 1],
            expected: None,
            wide: Vec::new(),
            resampler: Resampler::new(offer.given.into(), offer.made.into()),
            overload: Overload::new(),
        }),
        control: Box::new(HermesControl { link, offer }),
    })
}

/// Automatic gain. The radio says itself when a signal is too strong for its converter.
struct Overload {
    changed: Instant,
}

impl Overload {
    fn new() -> Self {
        Self {
            changed: Instant::now(),
        }
    }

    fn see(&mut self, is_too_strong: bool, step: usize) -> usize {
        let since = self.changed.elapsed();
        let next = if is_too_strong && since > DOWN_AGAIN {
            step.saturating_sub(1)
        } else if !is_too_strong && since > UP_AGAIN {
            (step + 1).min(HIGHEST_AUTO_STEP)
        } else {
            return step;
        };
        self.changed = Instant::now();
        next
    }
}

struct HermesStream {
    link: Arc<Link>,
    packet: [u8; PACKET + 1],
    /// Number of the next packet.
    expected: Option<u32>,
    wide: Vec<Complex32>,
    resampler: Resampler,
    overload: Overload,
}

/// Reads the samples of a packet. Returns whether the radio says that a signal is too strong, or `None` if this is
/// something else.
fn decode(packet: &[u8], samples: &mut Vec<Complex32>) -> Option<bool> {
    if packet.len() != PACKET || packet[..4] != [0xef, 0xfe, 1, 6] {
        return None;
    }
    let level = |a, b, c| i32::from_be_bytes([a, b, c, 0]) as f32 / 2_147_483_648.0;
    let mut is_too_strong = false;
    for frame in packet[HEAD..].as_chunks::<FRAME>().0 {
        if frame[..3] != SYNC {
            return None;
        }
        // The first of several states that come in turn.
        is_too_strong |= frame[3] >> 3 == 0 && frame[4] & 1 == 1;
        let all = frame[8..].as_chunks::<SAMPLE>().0;
        samples.extend(
            all.iter()
                .take(SAMPLES)
                .map(|s| Complex32::new(level(s[0], s[1], s[2]), level(s[3], s[4], s[5]))),
        );
    }
    Some(is_too_strong)
}

impl SampleStream for HermesStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        samples.clear();
        self.wide.clear();
        let start = Instant::now();
        // One packet is a third of a millisecond, which is not worth the way to the next thread.
        while self.wide.len() < 1024 {
            if self.link.closed.load(Relaxed) {
                return Err(io::Error::other("closed"));
            }
            if start.elapsed() > SILENCE {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the Hermes Lite 2 stopped sending samples",
                ));
            }
            let mut shared = self.link.shared();
            if shared.sent.is_none_or(|t| t.elapsed() > SIGN_OF_LIFE) {
                self.link.send(&mut shared, None)?;
            }
            drop(shared);
            let socket = &self.link.socket;
            let length =
                match arrives(socket, PATIENCE).and_then(|()| socket.recv(&mut self.packet)) {
                    Ok(length) => length,
                    Err(e) if is_waiting(&e) => continue,
                    Err(e) => return Err(e),
                };
            let packet = &self.packet[..length];
            let number = packet.get(4..HEAD).map(|n| {
                let n = n.try_into().unwrap_or_default();
                u32::from_be_bytes(n)
            });
            let (Some(number), Some([.., 6])) = (number, packet.first_chunk::<4>()) else {
                continue;
            };
            // One that comes after its successor is too late.
            let is_late = self
                .expected
                .is_some_and(|e| (1..1000).contains(&e.wrapping_sub(number)));
            if is_late {
                continue;
            }
            let Some(is_too_strong) = decode(packet, &mut self.wide) else {
                continue;
            };
            self.expected = Some(number.wrapping_add(1));
            let mut shared = self.link.shared();
            if shared.is_auto {
                let step = self.overload.see(is_too_strong, shared.step);
                if step != shared.step {
                    shared.step = step;
                    self.link.send(&mut shared, Some(AMPLIFIER))?;
                }
            }
        }
        self.resampler.process(&self.wide, samples);
        Ok(())
    }
}

/// Also when nobody listened at the first packet, which comes back as an error on some systems.
fn is_waiting(e: &io::Error) -> bool {
    use io::ErrorKind::*;
    matches!(
        e.kind(),
        WouldBlock | TimedOut | Interrupted | ConnectionRefused | ConnectionReset
    )
}

struct HermesControl {
    link: Arc<Link>,
    offer: Offer,
}

impl Control for HermesControl {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let mut shared = self.link.shared();
        shared.frequency = hz.min(self.link.board.range().1 as u64) as u32;
        self.link.send(&mut shared, Some(RECEIVE_FREQUENCY))
    }

    /// There is only one that is worth it.
    fn set_sample_rate(&mut self, _rate: u32) -> io::Result<()> {
        debug_assert_eq!(self.offer.given, RATES[RATES.len() - 1]);
        Ok(())
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        let mut shared = self.link.shared();
        let last = self.link.gains.len() - 1;
        match gain {
            Gain::Auto if shared.is_auto => return Ok(()),
            Gain::Auto => (shared.is_auto, shared.step) = (true, HIGHEST_AUTO_STEP.min(last)),
            Gain::Step(step) => (shared.is_auto, shared.step) = (false, step.min(last)),
        }
        self.link.send(&mut shared, Some(AMPLIFIER))
    }

    fn close(&mut self) {
        if !self.link.closed.swap(true, Relaxed) {
            // If it gets lost, the radio stops by itself soon.
            let _ = self.link.switch(false);
        }
    }
}

impl Drop for HermesControl {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;
    use std::sync::mpsc;

    use super::*;

    /// A made-up radio. It sends a tone 50 kHz above the middle and tells what it was told: place and value.
    fn radio(board: u8, is_busy: bool) -> (String, mpsc::Receiver<(u8, u32)>) {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap().to_string();
        let (tell, told) = mpsc::channel();
        std::thread::spawn(move || {
            let mut packet = [0; 2000];
            let limit = Instant::now() + Duration::from_secs(20);
            let (mut listener, mut number, mut sample, mut gain) = (None, 0u32, 0usize, 0);
            while Instant::now() < limit {
                let wait = Duration::from_millis(1);
                while let Ok((length, from)) =
                    arrives(&socket, wait).and_then(|()| socket.recv_from(&mut packet))
                {
                    match (packet[2], length) {
                        (2, 63) => {
                            let mut answer = [0; 60];
                            answer[..3].copy_from_slice(&[0xef, 0xfe, 2 + u8::from(is_busy)]);
                            answer[10] = board;
                            socket.send_to(&answer, from).unwrap();
                        }
                        (4, 64) if packet[3] == 1 => listener = Some(from),
                        (4, 64) => {
                            tell.send((255, 0)).unwrap();
                            return;
                        }
                        (1, PACKET) => {
                            assert_eq!(packet[3], 2);
                            for frame in packet[HEAD..PACKET].as_chunks::<FRAME>().0 {
                                assert_eq!(frame[..3], SYNC);
                                assert_eq!(frame[3] & 1, 0, "must never transmit");
                                assert!(frame[8..].iter().all(|b| *b == 0));
                                let value = u32::from_be_bytes(*frame[4..].first_chunk().unwrap());
                                let place = frame[3] >> 1;
                                if place == AMPLIFIER {
                                    gain = value & 63;
                                }
                                let _ = tell.send((place, value));
                            }
                        }
                        other => panic!("{other:?}"),
                    }
                }
                let Some(listener) = listener else { continue };
                for _ in 0..4 {
                    let mut packet = [0; PACKET];
                    packet[..4].copy_from_slice(&[0xef, 0xfe, 1, 6]);
                    packet[4..8].copy_from_slice(&number.to_be_bytes());
                    number += 1;
                    for frame in packet[HEAD..].as_chunks_mut::<FRAME>().0 {
                        frame[..3].copy_from_slice(&SYNC);
                        // Too strong for its converter above 0 dB.
                        frame[4] = (gain > 12).into();
                        for s in frame[8..].as_chunks_mut::<SAMPLE>().0 {
                            let turn = (sample as f64 * 50e3 / 384e3).fract() * TAU;
                            sample += 1;
                            let level = |x: f64| ((x * 4_194_304.0) as i32).to_be_bytes();
                            s[..3].copy_from_slice(&level(turn.cos())[1..]);
                            s[3..6].copy_from_slice(&level(turn.sin())[1..]);
                        }
                    }
                    let _ = socket.send_to(&packet, listener);
                    if number == 20 {
                        // Once more, as if it had taken another way.
                        let _ = socket.send_to(&packet, listener);
                    }
                }
            }
        });
        (address, told)
    }

    #[test]
    fn receives_and_never_transmits() {
        let (address, told) = radio(6, false);
        let mut receiver = connect(&address).unwrap();
        let info = &receiver.info;
        assert_eq!(info.name, "Hermes Lite 2");
        assert_eq!((info.gains[0], info.gains[20]), (-120, 480));
        assert_eq!(info.rates.len(), 1);
        assert_eq!(
            (info.rates[0].rate, info.rates[0].width),
            (480_000, 353_280)
        );
        receiver.control.set_frequency(14_100_000).unwrap();
        receiver.control.set_gain(Gain::Step(20)).unwrap();
        let (mut all, mut block) = (Vec::new(), Vec::new());
        while all.len() < 20_000 {
            receiver.stream.read(&mut block).unwrap();
            all.extend_from_slice(&block);
        }
        let step = Complex32::from_polar(1.0, (50e3 / 480e3 * TAU) as f32);
        for pair in all[1000..].windows(2) {
            assert!((pair[0].norm() - 0.5).abs() < 0.01, "{}", pair[0]);
            assert!((pair[0] * step - pair[1]).norm() < 0.01);
        }
        receiver.control.close();
        assert!(receiver.stream.read(&mut block).is_err());
        let told: Vec<_> = told.iter().collect();
        assert_eq!(told.last(), Some(&(255, 0)), "stopped");
        assert!(told.contains(&(GENERAL, 3 << 24 | 4)));
        assert!(told.contains(&(RECEIVE_FREQUENCY, 14_100_000)));
        assert!(told.contains(&(AMPLIFIER, 64 | 60)));
        assert!(told.iter().all(|(place, v)| *place != POWER || *v == 0));
    }

    #[test]
    fn turns_the_gain_down_when_a_signal_is_too_strong() {
        let (address, told) = radio(6, false);
        let mut receiver = connect(&address).unwrap();
        let mut block = Vec::new();
        let limit = Instant::now() + Duration::from_secs(10);
        // From 18 dB to 0 dB.
        while !told.try_iter().any(|t| t == (AMPLIFIER, 64 | 12)) {
            receiver.stream.read(&mut block).unwrap();
            assert!(Instant::now() < limit);
        }
    }

    #[test]
    fn says_why_there_is_no_connection() {
        let (address, _told) = radio(6, true);
        let error = connect(&address).err().unwrap();
        assert!(error.to_string().contains("another program"));
        // Nobody reads there.
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        let error = connect(&silent.local_addr().unwrap().to_string());
        assert!(error.err().unwrap().to_string().contains("no Hermes"));
        assert!(connect("").is_err());
    }

    #[test]
    fn knows_the_relatives() {
        let hermes = Board(1);
        assert_eq!(hermes.gains().last(), Some(&0));
        assert_eq!(hermes.gain_setting(-300), 32 | 30);
        assert_eq!(Board(6).gain_setting(-120), 64);
        assert!(hermes.range().1 > 60e6);
        for board in 0..20 {
            assert!(!Board(board).name().is_empty());
        }
    }
}
