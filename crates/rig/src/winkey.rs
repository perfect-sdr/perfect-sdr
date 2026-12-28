// SPDX-License-Identifier: MPL-2.0

//! The WinKeyer of K1EL, versions 1 to 3, which keys Morse code by itself and has a paddle and a speed knob.
//!
//! After its public manuals: "WinKey ver.10 Interface Manual" (2005), "Winkeyer2 IC v23" and "WinKeyer 3.1 IC Interface
//! & Operation Manual", Rev 1.3 (2019). The numbers of the commands and the bits are explained there.
//!
//! Only a few seconds of text are handed over at a time, although it could keep more. So little is still sent if the
//! connection breaks, and a stop is a stop.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::keyline::{Fsk, KeyerStatus, MorseStyle, Sign, fit_fsk, signs};
use crate::wire::{Line, Serial, Setting, Tcp, Wire};
use crate::{ALIVE, Connection, Error, LONGEST, PAUSE, Result, Said, Stop, host_and_port, lost};

const ADMIN: u8 = 0x00;
const CLEAR: u8 = 0x0a;
const KEY: u8 = 0x0b;
const NULL: u8 = 0x13;
const MERGE: u8 = 0x1b;

/// Text for so many seconds is handed over.
const AHEAD: f32 = 2.5;
/// Not more signs at once than the smallest buffer takes after it has said that it is nearly full.
const PART: usize = 8;
/// It may take that long until it tells how its buffer is.
const ANSWER: Duration = Duration::from_millis(250);
/// It has finished if it says nothing about being busy for so long.
const QUIET: Duration = Duration::from_millis(1500);

/// Where the keyer is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum WinKeyerPlace {
    Serial(String),
    /// `host:port` of a serial port that is offered on the network, set to 1200 baud and two stop bits.
    Network(String),
}

/// What the paddle does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Paddle {
    IambicA,
    #[default]
    IambicB,
    Ultimatic,
    /// Both sides pressed give dashes, or dots.
    UltimaticDash,
    UltimaticDot,
    Bug,
}

/// The sockets that are keyed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Output {
    #[default]
    One,
    Two,
    Both,
}

#[derive(Clone, PartialEq, Debug)]
pub struct WinKeyerSettings {
    pub style: MorseStyle,
    /// The knob of the keyer sets the speed instead.
    pub knob: bool,
    pub paddle: Paddle,
    pub swaps_paddle: bool,
    /// Keeps the pauses between letters that are made with the paddle.
    pub autospace: bool,
    /// Six dots between words instead of seven.
    pub contest_spacing: bool,
    /// Tells what was made with the paddle, and what came from the computer.
    pub echoes_paddle: bool,
    pub echoes_text: bool,
    /// Ends after 128 equal signs, because the paddle is stuck.
    pub watchdog: bool,
    pub ptt: bool,
    pub lead: Duration,
    pub tail: Duration,
    /// How long PTT stays between two words that are made with the paddle: 0 to 3.
    pub hang: u8,
    pub output: Output,
    /// In Hz.
    pub sidetone: Option<u16>,
    /// The sidetone is only for the paddle.
    pub sidetone_for_paddle: bool,
    /// For teletype. The key socket has the tones and that of PTT keys the radio, instead of the other way around.
    pub fsk_on_key: bool,
}

impl Default for WinKeyerSettings {
    fn default() -> Self {
        Self {
            style: MorseStyle::default(),
            knob: false,
            paddle: Paddle::default(),
            swaps_paddle: false,
            autospace: false,
            contest_spacing: false,
            echoes_paddle: true,
            echoes_text: true,
            watchdog: true,
            ptt: false,
            lead: Duration::ZERO,
            tail: Duration::ZERO,
            hang: 0,
            output: Output::One,
            sidetone: None,
            sidetone_for_paddle: false,
            fsk_on_key: false,
        }
    }
}

/// The slowest speed of the knob and how many words per minute there are to the fastest one.
const KNOB: (u8, u8) = (5, 31);

impl WinKeyerSettings {
    /// Everything as commands, always in the same order.
    fn commands(&self, version: u8) -> Vec<Vec<u8>> {
        let bit = |on: bool, place: u8| u8::from(on) << place;
        let whole = |value: f32, low: f32, high: f32| value.round().clamp(low, high) as u8;
        let tens = |time: Duration| (time.as_millis() / 10).min(250) as u8;
        let style = &self.style;
        let (paddle, priority) = match self.paddle {
            Paddle::IambicB => (0, 0),
            Paddle::IambicA => (1, 0),
            Paddle::Ultimatic => (2, 0),
            Paddle::UltimaticDash => (2, 1),
            Paddle::UltimaticDot => (2, 2),
            Paddle::Bug => (3, 0),
        };
        let mode = bit(!self.watchdog, 7)
            | bit(self.echoes_paddle, 6)
            | paddle << 4
            | bit(self.swaps_paddle, 3)
            | bit(self.echoes_text, 2)
            | bit(self.autospace, 1)
            | bit(self.contest_spacing, 0);
        let pins = match version {
            // The first one has a single pin for PTT, the sidetone or a second key.
            ..20 => match (self.ptt, self.sidetone, self.output) {
                (true, ..) => 0b0101,
                (_, Some(_), _) => 0b0110,
                (.., Output::One) => 0b0100,
                (.., Output::Two) => 0b1000,
                (.., Output::Both) => 0b1100,
            },
            _ => {
                let keys = match self.output {
                    Output::One => 0b1000,
                    Output::Two => 0b0100,
                    Output::Both => 0b1100,
                };
                keys | bit(self.sidetone.is_some(), 1) | bit(self.ptt, 0)
            }
        };
        let mut all = vec![
            vec![0x05, KNOB.0, KNOB.1, 255],
            vec![
                0x02,
                if self.knob {
                    0
                } else {
                    whole(style.speed, 5.0, 99.0)
                },
            ],
            vec![0x03, whole(style.weight, 10.0, 90.0)],
            vec![0x04, tens(self.lead), tens(self.tail)],
            vec![0x09, priority << 6 | self.hang.min(3) << 4 | pins],
            // Zero switches the faster letters off.
            vec![0x0d, style.letters.map_or(0, |l| whole(l, 10.0, 99.0))],
            vec![0x0e, mode],
            vec![0x10, whole(style.first_ms, 0.0, 250.0)],
            vec![0x11, whole(style.compensation_ms, 0.0, 250.0)],
        ];
        if let Some(hz) = self.sidetone {
            let hz = f32::from(hz.max(1));
            all.push(vec![
                0x01,
                match version {
                    30.. => whole(62_500.0 / hz, 15.0, 125.0),
                    _ => {
                        whole(4_000.0 / hz, 1.0, 10.0)
                            | bit(self.sidetone_for_paddle && version >= 20, 7)
                    }
                },
            ]);
        }
        if version >= 30 {
            all.push(vec![ADMIN, 22, bit(self.sidetone_for_paddle, 3)]);
        }
        all
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Order {
    Key(bool),
    Stop,
}

struct Shared {
    status: KeyerStatus,
    settings: WinKeyerSettings,
    fsk: Fsk,
    morse: VecDeque<Sign>,
    teletype: VecDeque<char>,
    orders: VecDeque<Order>,
    stays: bool,
    allowed: bool,
    longest: Duration,
    alive: Instant,
    problem: Option<String>,
}

type State = Arc<(Mutex<Shared>, Condvar)>;

fn lock(state: &State) -> MutexGuard<'_, Shared> {
    state.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A WinKeyer, connected in a thread of its own. Dropping it ends its text and gives it back to the paddle.
pub struct WinKeyer {
    state: State,
    stop: Stop,
    ended: Receiver<()>,
}

impl WinKeyer {
    pub fn connect(place: WinKeyerPlace, settings: WinKeyerSettings) -> Self {
        let shared = Shared {
            status: KeyerStatus::default(),
            settings,
            fsk: Fsk::default(),
            morse: VecDeque::new(),
            teletype: VecDeque::new(),
            orders: VecDeque::new(),
            stays: false,
            allowed: false,
            longest: LONGEST,
            alive: Instant::now(),
            problem: None,
        };
        let state: State = Arc::new((Mutex::new(shared), Condvar::new()));
        let stop = Stop::default();
        let (tell, ended) = channel();
        let theirs = (state.clone(), stop.clone());
        std::thread::spawn(move || {
            run(&place, &theirs.0, &theirs.1);
            let _ = tell.send(());
        });
        Self { state, stop, ended }
    }

    /// Has to be called often, or the thread thinks the program has died and stops the text.
    pub fn status(&self) -> KeyerStatus {
        let mut shared = lock(&self.state);
        shared.alive = Instant::now();
        shared.status.clone()
    }

    /// Without this no text is sent. The paddle always works, as it does without a computer.
    pub fn allow_sending(&self, on: bool) {
        lock(&self.state).allowed = on;
    }

    pub fn set_longest(&self, longest: Duration) {
        lock(&self.state).longest = longest;
    }

    /// Only what is different is told to the keyer, also while it sends.
    pub fn set(&self, settings: WinKeyerSettings) {
        lock(&self.state).settings = settings;
    }

    pub fn set_fsk(&self, fsk: Fsk) {
        lock(&self.state).fsk = fsk;
    }

    /// For teletype: stays keyed after the text, because more is coming.
    pub fn stay(&self, on: bool) {
        lock(&self.state).stays = on;
    }

    pub fn send_morse(&self, text: &str) -> Said<()> {
        let mut shared = self.ready()?;
        shared.morse.extend(signs(text));
        Self::note(&mut shared);
        Ok(())
    }

    /// Teletype with two tones that the radio makes, which versions from 3.1 on can key.
    pub fn send_fsk(&self, text: &str) -> Said<()> {
        let mut shared = self.ready()?;
        if shared.status.version.is_none_or(|v| v < 31) {
            return Err("Only a WinKeyer 3.1 or newer can key FSK".into());
        }
        shared.teletype.extend(fit_fsk(text, false).0.chars());
        Self::note(&mut shared);
        Ok(())
    }

    /// Holds the key, to tune. The keyer lets it go by itself after 100 seconds.
    pub fn key(&self, on: bool) -> Said<()> {
        if !on {
            lock(&self.state).orders.push_back(Order::Key(false));
            return Ok(());
        }
        let mut shared = self.ready()?;
        shared.orders.push_back(Order::Key(true));
        shared.status.sending = true;
        Ok(())
    }

    fn ready(&self) -> Said<MutexGuard<'_, Shared>> {
        let shared = lock(&self.state);
        if shared.status.connection != Connection::Connected {
            return Err("The WinKeyer is not connected".into());
        }
        if !shared.allowed {
            return Err("Transmitting is not allowed".into());
        }
        Ok(shared)
    }

    fn note(shared: &mut Shared) {
        let waiting = shared.morse.len() + shared.teletype.len();
        shared.status.left = shared.status.left.max(waiting);
        shared.status.sending |= waiting > 0;
    }

    /// Ends the text at once.
    pub fn stop(&self) {
        let mut shared = lock(&self.state);
        shared.morse.clear();
        shared.teletype.clear();
        shared.stays = false;
        shared.orders.push_back(Order::Stop);
    }

    /// Why it stopped by itself, once.
    pub fn take_problem(&self) -> Option<String> {
        lock(&self.state).problem.take()
    }
}

impl Drop for WinKeyer {
    fn drop(&mut self) {
        self.stop
            .0
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.state.1.notify_all();
        // The program may end right after this.
        let _ = self.ended.recv_timeout(Duration::from_millis(500));
    }
}

fn open(place: &WinKeyerPlace) -> Result<Box<dyn Wire>> {
    Ok(match place {
        WinKeyerPlace::Serial(name) => {
            let setting = Setting {
                baud: 1200,
                two_stop_bits: true,
                flow: false,
                ready: false,
                dtr: false,
            };
            let mut port = Serial::open(name, setting)?;
            // The first ones take their power from this wire.
            let _ = port.line(Line::Dtr, true);
            Box::new(port)
        }
        WinKeyerPlace::Network(address) => {
            let (host, port) = host_and_port(address, 0)?;
            Box::new(Tcp::connect(&host, port)?)
        }
    })
}

fn run(place: &WinKeyerPlace, state: &State, stop: &Stop) {
    while !stop.is_set() {
        let error = match open(place).and_then(|wire| Worker::greet(wire, stop)) {
            Ok(mut worker) => {
                let error = worker.serve(state, stop);
                worker.leave();
                error
            }
            Err(e) => e,
        };
        let mut shared = lock(state);
        shared.morse.clear();
        shared.teletype.clear();
        shared.orders.clear();
        let (connection, again) = match error {
            Error::Refused(reason) => (Connection::Refused(reason), false),
            Error::Lost(reason) => (Connection::Retrying(reason), true),
            Error::Rejected => (Connection::Retrying("no WinKeyer answers".into()), true),
        };
        shared.status = KeyerStatus {
            connection,
            echo: std::mem::take(&mut shared.status.echo),
            ..Default::default()
        };
        if !again {
            return;
        }
        let end = Instant::now() + PAUSE;
        while !stop.is_set() && Instant::now() < end {
            let wait = Duration::from_millis(100);
            shared = match state.1.wait_timeout(shared, wait) {
                Ok(woken) => woken.0,
                Err(e) => e.into_inner().0,
            };
        }
    }
}

struct Worker {
    wire: Box<dyn Wire>,
    version: u8,
    /// The commands that were sent for the settings.
    told: Vec<Vec<u8>>,
    /// Signs that were handed over and not sent yet, as far as that is known.
    handed: VecDeque<String>,
    handed_at: Instant,
    /// When they will have been sent.
    until: Instant,
    is_busy: bool,
    was_busy: bool,
    is_full: bool,
    breaks_in: bool,
    is_keyed: bool,
    /// How teletype is set while it is on, and whether the radio is keyed for it.
    teletype: Option<[u8; 2]>,
    is_open: bool,
    /// Since when it sends because of us.
    since: Option<Instant>,
    knob: Option<u8>,
}

impl Worker {
    /// Opens the keyer for a program. Its answer is its version.
    fn greet(mut wire: Box<dyn Wire>, stop: &Stop) -> Result<Self> {
        // Whatever an earlier program has left half finished, and a keyer it has left open.
        wire.write(&[NULL, NULL, NULL, CLEAR, ADMIN, 3])?;
        let mut version = Self::ask_version(&mut *wire, stop)?;
        if version < 20 {
            // The clock of the first ones is not exact and takes ours.
            wire.write(&[ADMIN, 3, ADMIN, 0])?;
            std::thread::sleep(Duration::from_millis(100));
            wire.write(&[0xff])?;
            version = Self::ask_version(&mut *wire, stop)?;
        }
        if version >= 30 {
            // With all its functions, which the first program for it did not know.
            wire.write(&[ADMIN, 20])?;
        }
        let now = Instant::now();
        Ok(Self {
            wire,
            version,
            told: Vec::new(),
            handed: VecDeque::new(),
            handed_at: now,
            until: now,
            is_busy: false,
            was_busy: false,
            is_full: false,
            breaks_in: false,
            is_keyed: false,
            teletype: None,
            is_open: false,
            since: None,
            knob: None,
        })
    }

    fn ask_version(wire: &mut dyn Wire, stop: &Stop) -> Result<u8> {
        for _ in 0..3 {
            wire.write(&[ADMIN, 2])?;
            let (mut heard, end) = (Vec::new(), Instant::now() + Duration::from_secs(1));
            while Instant::now() < end {
                stop.check()?;
                wire.read(&mut heard, Duration::from_millis(20))?;
                // What has the highest bit is about its knob or its state.
                if let Some(version) = heard.iter().find(|b| (1..0x80).contains(*b)) {
                    return Ok(*version);
                }
            }
        }
        Err(Error::Rejected)
    }

    fn serve(&mut self, state: &State, stop: &Stop) -> Error {
        loop {
            if stop.is_set() {
                return lost("stopped");
            }
            if let Err(e) = self.turn(state) {
                return e;
            }
        }
    }

    fn turn(&mut self, state: &State) -> Result<()> {
        let mut heard = Vec::new();
        self.wire.read(&mut heard, Duration::from_millis(10))?;
        let mut shared = lock(state);
        for byte in heard {
            self.hear(byte, &mut shared);
        }
        let mut out: Vec<u8> = Vec::new();
        self.guard(&mut shared, &mut out);
        for order in std::mem::take(&mut shared.orders) {
            match order {
                Order::Stop => self.clear(&mut out),
                Order::Key(on) => {
                    out.extend([KEY, u8::from(on)]);
                    self.is_keyed = on;
                    self.since = self.since.or(on.then(Instant::now));
                }
            }
        }
        let wanted = shared.settings.commands(self.version);
        for command in wanted.iter().filter(|c| !self.told.contains(c)) {
            out.extend(command);
        }
        self.told = wanted;
        self.feed(&mut shared, &mut out);
        self.rest(&shared, &mut out);
        shared.status = KeyerStatus {
            connection: Connection::Connected,
            sending: self.sends(&shared),
            left: shared.morse.len() + shared.teletype.len() + self.handed.len(),
            echo: std::mem::take(&mut shared.status.echo),
            version: Some(self.version),
            is_full: self.is_full,
            breaks_in: self.breaks_in,
            knob: self.knob,
        };
        drop(shared);
        match out.is_empty() {
            true => Ok(()),
            false => self.wire.write(&out),
        }
    }

    fn sends(&self, shared: &Shared) -> bool {
        !shared.morse.is_empty()
            || !shared.teletype.is_empty()
            || !self.handed.is_empty()
            || self.is_open
            || self.is_keyed
    }

    fn hear(&mut self, byte: u8, shared: &mut Shared) {
        match byte >> 6 {
            0b10 => self.knob = Some(KNOB.0 + (byte & 0x3f)),
            // One of its buttons was pressed, which only newer ones tell.
            0b11 if byte & 0b1000 != 0 && self.version >= 30 => {}
            0b11 => {
                self.is_busy = byte & 0b100 != 0;
                self.was_busy |= self.is_busy;
                self.is_full = byte & 1 != 0;
                let breaks_in = byte & 0b10 != 0;
                if breaks_in && !self.breaks_in && self.sends(shared) {
                    // It forgets the text by itself, and the rest makes no sense any more.
                    shared.morse.clear();
                    shared.teletype.clear();
                    self.handed.clear();
                    self.is_open = false;
                    shared.problem = Some("The paddle has taken over".into());
                }
                self.breaks_in = breaks_in;
            }
            _ => {
                let letter = char::from(byte).to_ascii_uppercase();
                let said = if letter == '}' { '\n' } else { letter };
                shared.status.hear(said.encode_utf8(&mut [0; 4]));
                // It does not tell everything it sends, so this looks a little ahead.
                let holds = |h: &String| h.contains(letter);
                if let Some(at) = self.handed.iter().take(4).position(holds) {
                    self.handed.drain(..=at);
                }
            }
        }
    }

    /// Ends what has to be ended.
    fn guard(&mut self, shared: &mut Shared, out: &mut Vec<u8>) {
        if !self.sends(shared) {
            self.since = None;
            return;
        }
        let since = *self.since.get_or_insert_with(Instant::now);
        let is_over = since.elapsed() > shared.longest;
        if is_over {
            shared.problem = Some(format!(
                "The keyer stopped after {} seconds, the longest time allowed",
                shared.longest.as_secs()
            ));
        }
        if is_over || !shared.allowed || shared.alive.elapsed() > ALIVE {
            shared.morse.clear();
            shared.teletype.clear();
            shared.stays = false;
            shared.orders.retain(|o| *o != Order::Key(true));
            self.clear(out);
        }
    }

    fn clear(&mut self, out: &mut Vec<u8>) {
        if self.is_open {
            // Ends teletype in the middle of a letter.
            out.push(b'\\');
        }
        out.extend([CLEAR, KEY, 0]);
        self.handed.clear();
        (self.is_open, self.is_keyed, self.since) = (false, false, None);
        self.until = Instant::now();
    }

    /// Hands over the next signs when it is time.
    fn feed(&mut self, shared: &mut Shared, out: &mut Vec<u8>) {
        let now = Instant::now();
        if self.handed.is_empty() || !self.is_busy && self.was_busy && now > self.handed_at + ANSWER
        {
            // It was faster than expected.
            self.until = now;
        }
        let ahead = self.until.saturating_duration_since(now).as_secs_f32();
        if self.is_full || self.breaks_in || self.is_keyed {
            return;
        }
        if !self.handed.is_empty() && now < self.handed_at + ANSWER {
            return;
        }
        let mut style = shared.settings.style;
        if let Some(knob) = self.knob.filter(|_| shared.settings.knob) {
            style.speed = f32::from(knob);
        }
        let mut time = 0.0;
        let before = self.handed.len();
        let begins = self.handed.is_empty() && !self.is_open;
        while time + ahead < AHEAD && self.handed.len() < before + PART {
            if !shared.morse.is_empty() && !self.is_open {
                if self.teletype.take().is_some() {
                    out.extend([ADMIN, 19, 0, 0]);
                }
                let Some(sign) = shared.morse.pop_front() else {
                    break;
                };
                time += style.time(&sign);
                out.extend(bytes(&sign));
                self.handed.push_back(sign.said);
            } else if !shared.teletype.is_empty() && (self.is_open || begins) {
                self.open_teletype(shared, out);
                let Some(letter) = shared.teletype.pop_front() else {
                    break;
                };
                time += 7.5 / shared.fsk.baud as f32;
                let letter = if letter == '\n' { '}' } else { letter };
                out.push(letter as u8);
                self.handed.push_back(letter.into());
            } else {
                break;
            }
        }
        if self.handed.len() > before {
            self.handed_at = now;
            self.was_busy = false;
            self.until = self.until.max(now) + Duration::from_secs_f32(time);
        }
    }

    fn open_teletype(&mut self, shared: &Shared, out: &mut Vec<u8>) {
        let (fsk, settings) = (&shared.fsk, &shared.settings);
        let bit = |on: bool, place: u8| u8::from(on) << place;
        let speed = match fsk.baud {
            ..48.0 => 0b00,
            ..60.0 => 0b01,
            ..90.0 => 0b10,
            _ => 0b11,
        };
        let first = 0x80
            | bit(fsk.idles, 6)
            | bit(settings.fsk_on_key, 5)
            | bit(settings.echoes_text, 3)
            | bit(fsk.is_reversed, 2)
            | speed;
        // Idles with the sign for letters, and sends the sign for figures again after a space. The manual contradicts
        // itself about the stop bits, and what it sends without the bit for them is right for every receiver.
        let wanted = [first, 0b101];
        if self.teletype != Some(wanted) {
            out.extend([ADMIN, 19, wanted[0], wanted[1]]);
            self.teletype = Some(wanted);
        }
        if !self.is_open {
            out.push(b'[');
            self.is_open = true;
        }
    }

    /// Notices when everything has been sent.
    fn rest(&mut self, shared: &Shared, out: &mut Vec<u8>) {
        if !shared.morse.is_empty() || !shared.teletype.is_empty() {
            return;
        }
        let now = Instant::now();
        // With teletype it stays busy until it is told that this was all.
        if self.is_open {
            if !shared.stays {
                out.push(b']');
                self.is_open = false;
                self.handed_at = now;
            }
            return;
        }
        let quiet = now.saturating_duration_since(self.handed_at);
        let has_answered = quiet > ANSWER && self.was_busy || quiet > QUIET;
        if !self.is_busy && has_answered && now >= self.until.min(self.handed_at + QUIET) {
            self.handed.clear();
        }
    }

    /// Says goodbye, so that the paddle works by itself again.
    fn leave(&mut self) {
        let mut out = Vec::new();
        self.clear(&mut out);
        out.extend([ADMIN, 3]);
        let _ = self.wire.write(&out);
    }
}

/// A sign as the keyer wants it. It has some prosigns in the places of other signs, but two letters sent as one work for all.
fn bytes(sign: &Sign) -> Vec<u8> {
    let said = sign.said.as_bytes();
    match said {
        [b'<', a, b, b'>'] => vec![MERGE, *a, *b],
        // Its own sign in this place is another one.
        b":" => vec![MERGE, b'O', b'S'],
        _ => said.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_become_the_bytes_of_the_manual() {
        let mut settings = WinKeyerSettings {
            style: MorseStyle {
                speed: 18.0,
                letters: Some(25.0),
                weight: 55.0,
                first_ms: 12.0,
                compensation_ms: 7.0,
            },
            paddle: Paddle::UltimaticDot,
            autospace: true,
            contest_spacing: true,
            swaps_paddle: true,
            watchdog: false,
            ptt: true,
            lead: Duration::from_millis(50),
            tail: Duration::from_millis(1600),
            hang: 2,
            sidetone: Some(800),
            sidetone_for_paddle: true,
            ..Default::default()
        };
        let has = |s: &WinKeyerSettings, version, wanted: &[u8]| {
            let all = s.commands(version);
            assert!(
                all.iter().any(|c| c == wanted),
                "{version}: {wanted:x?} is not in {all:x?}"
            );
        };
        for version in [10, 23, 31] {
            has(&settings, version, &[0x02, 18]);
            has(&settings, version, &[0x0d, 25]);
            has(&settings, version, &[0x03, 55]);
            has(&settings, version, &[0x04, 5, 0xa0]);
            has(&settings, version, &[0x0e, 0b1110_1111]);
            has(&settings, version, &[0x10, 12]);
            has(&settings, version, &[0x11, 7]);
        }
        has(&settings, 10, &[0x09, 0b1010_0101]);
        has(&settings, 23, &[0x09, 0b1010_1011]);
        has(&settings, 10, &[0x01, 5]);
        has(&settings, 23, &[0x01, 0x85]);
        has(&settings, 31, &[0x01, 78]);
        has(&settings, 31, &[0x00, 22, 0b1000]);
        (settings.knob, settings.ptt, settings.output) = (true, false, Output::Both);
        has(&settings, 31, &[0x02, 0]);
        has(&settings, 31, &[0x09, 0b1010_1110]);
    }

    #[test]
    fn prosigns_are_merged() {
        let all: Vec<u8> = signs("k: <sk>").iter().flat_map(bytes).collect();
        assert_eq!(all, b"K\x1bOS \x1bSK");
    }
}
