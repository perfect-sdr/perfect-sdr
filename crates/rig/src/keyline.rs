// SPDX-License-Identifier: MPL-2.0

//! Keys a transmitter with the wires of a serial port: Morse code, and the two tones of teletype (true FSK).
//!
//! A thread of its own keeps the time. Each step begins at a moment that was fixed when the text began, so a step that
//! came late does not move the ones after it.
//!
//! All wires are off while nothing is sent, and whatever ends a transmission switches them off: the end of the text, a
//! stop, an error, the longest time, a program that does not call [`KeyLine::status`] any more, and closing.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::wire::{Lent, Line, Serial, Setting, Wire};
use crate::{ALIVE, Connection, Error, LONGEST, PAUSE, Result, Said, Stop, lost};

/// The thread sleeps until this long before a step and then waits awake, because sleeping is not exact.
const AWAKE: Duration = Duration::from_micros(1500);
/// How often it looks whether it has to stop.
const LOOK: Duration = Duration::from_millis(5);
/// Letters of what was sent that are kept.
const ECHO: usize = 200;

/// The signs of ITU-R M.1677-1 as far as every keyer has them.
const CODES: [(char, &str); 49] = [
    ('A', ".-"),
    ('B', "-..."),
    ('C', "-.-."),
    ('D', "-.."),
    ('E', "."),
    ('F', "..-."),
    ('G', "--."),
    ('H', "...."),
    ('I', ".."),
    ('J', ".---"),
    ('K', "-.-"),
    ('L', ".-.."),
    ('M', "--"),
    ('N', "-."),
    ('O', "---"),
    ('P', ".--."),
    ('Q', "--.-"),
    ('R', ".-."),
    ('S', "..."),
    ('T', "-"),
    ('U', "..-"),
    ('V', "...-"),
    ('W', ".--"),
    ('X', "-..-"),
    ('Y', "-.--"),
    ('Z', "--.."),
    ('0', "-----"),
    ('1', ".----"),
    ('2', "..---"),
    ('3', "...--"),
    ('4', "....-"),
    ('5', "....."),
    ('6', "-...."),
    ('7', "--..."),
    ('8', "---.."),
    ('9', "----."),
    ('.', ".-.-.-"),
    (',', "--..--"),
    ('?', "..--.."),
    ('/', "-..-."),
    ('=', "-...-"),
    ('+', ".-.-."),
    ('-', "-....-"),
    (':', "---..."),
    ('(', "-.--."),
    (')', "-.--.-"),
    ('\'', ".----."),
    ('"', ".-..-."),
    ('@', ".--.-."),
];

/// ITA2 as American machines have it, the same signs as in `crates/dsp/src/digital/rtty.rs`. The first bit that is sent
/// is the lowest one of the place in the list.
const LETTERS: &[u8; 32] = b"\0E\nA SIU\rDRJNFCKTZLWHYPQOBG\0MXV\0";
const FIGURES: &[u8; 32] = b"\x003\n- '87\r$4',!:(5+)2#6019?&\0./=\0";
const TO_FIGURES: u8 = 27;
const TO_LETTERS: u8 = 31;

/// A letter, two of them sent as one such as `<SK>`, or the pause between words, which has no code.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Sign {
    pub said: String,
    pub code: String,
}

impl Sign {
    pub fn is_pause(&self) -> bool {
        self.code.is_empty()
    }
}

fn code(letter: char) -> Option<&'static str> {
    let letter = letter.to_ascii_uppercase();
    CODES.iter().find(|c| c.0 == letter).map(|c| c.1)
}

/// The signs of a text, and how many there are no code for.
fn read(text: &str, space_instead: bool) -> (Vec<Sign>, usize) {
    let (mut signs, mut unknown): (Vec<Sign>, _) = (Vec::new(), 0);
    let pause = |signs: &mut Vec<Sign>| {
        if signs.last().is_none_or(|s| !s.is_pause()) {
            signs.push(Sign {
                said: " ".into(),
                code: String::new(),
            });
        }
    };
    let mut rest = text;
    while let Some(letter) = rest.chars().next() {
        let pair = rest.strip_prefix('<').and_then(|r| r.split_once('>'));
        if let Some((name, after)) = pair
            && name.len() == 2
            && let Some(codes) = name.chars().map(code).collect::<Option<Vec<_>>>()
        {
            signs.push(Sign {
                said: format!("<{}>", name.to_ascii_uppercase()),
                code: codes.concat(),
            });
            rest = after;
            continue;
        }
        rest = &rest[letter.len_utf8()..];
        if letter.is_whitespace() {
            pause(&mut signs);
        } else if let Some(code) = code(letter) {
            signs.push(Sign {
                said: letter.to_ascii_uppercase().into(),
                code: code.into(),
            });
        } else {
            unknown += 1;
            if space_instead {
                pause(&mut signs);
            }
        }
    }
    (signs, unknown)
}

pub(crate) fn signs(text: &str) -> Vec<Sign> {
    read(text, false).0
}

/// The text as a keyer can send it, and how many signs there is no Morse code for. They are left out or become a space.
pub fn fit_morse(text: &str, space_instead: bool) -> (String, usize) {
    let (signs, unknown) = read(text, space_instead);
    (signs.iter().map(|s| s.said.as_str()).collect(), unknown)
}

/// The same for teletype. A new line stays one.
pub fn fit_fsk(text: &str, space_instead: bool) -> (String, usize) {
    let mut unknown = 0;
    let text = text.chars().filter_map(|c| {
        let c = c.to_ascii_uppercase();
        let known = |list: &[u8; 32]| c != '\0' && list.contains(&(c as u8));
        if c.is_ascii() && (known(LETTERS) || known(FIGURES)) {
            return Some(c);
        }
        unknown += 1;
        space_instead.then_some(' ')
    });
    (text.collect(), unknown)
}

/// How Morse code is keyed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MorseStyle {
    /// In words per minute, with all pauses.
    pub speed: f32,
    /// Speed of the letters alone if they are faster than that, after Farnsworth.
    pub letters: Option<f32>,
    /// 50 is as it should be. More makes the signs longer and the pauses in them shorter, in percent of two dots.
    pub weight: f32,
    /// So much longer is the first sign after a pause, for radios that begin late, in milliseconds.
    pub first_ms: f32,
    /// So much longer is every sign at the cost of the pause after it, in milliseconds.
    pub compensation_ms: f32,
}

impl Default for MorseStyle {
    fn default() -> Self {
        Self {
            speed: 20.0,
            letters: None,
            weight: 50.0,
            first_ms: 0.0,
            compensation_ms: 0.0,
        }
    }
}

impl MorseStyle {
    /// Seconds of a dot inside a letter.
    fn dot(&self) -> f32 {
        let speed = self.speed.clamp(5.0, 99.0);
        1.2 / self.letters.map_or(speed, |l| l.clamp(speed, 99.0))
    }

    /// Seconds between letters and between words. The formula for slower pauses is that of J. Bloom, "A Standard for
    /// Morse Timing Using the Farnsworth Technique", QEX, April 1990.
    fn pauses(&self) -> (f32, f32) {
        let (speed, letters) = (self.speed.clamp(5.0, 99.0), 1.2 / self.dot());
        let unit = (60.0 * letters - 37.2 * speed) / (speed * letters) / 19.0;
        match letters > speed {
            true => (3.0 * unit, 7.0 * unit),
            false => (3.0 * self.dot(), 7.0 * self.dot()),
        }
    }

    /// How long the key is down and then up for each part of a letter, in seconds.
    fn parts(&self, code: &str, is_first: bool) -> Vec<(f32, f32)> {
        let dot = self.dot();
        let more = dot * (self.weight - 50.0) / 50.0 + self.compensation_ms / 1e3;
        // Something of the dot and of the pause always stays.
        let more = more.clamp(-0.8 * dot, 0.8 * dot);
        let mut parts: Vec<_> = code
            .bytes()
            .map(|b| if b == b'-' { 3.0 * dot } else { dot })
            .map(|down| (down + more, dot - more))
            .collect();
        if let Some(first) = parts.first_mut().filter(|_| is_first) {
            first.0 += self.first_ms.max(0.0) / 1e3;
        }
        if let Some(last) = parts.last_mut() {
            last.1 = self.pauses().0 - more;
        }
        parts
    }

    /// About how long a sign takes, in seconds.
    pub(crate) fn time(&self, sign: &Sign) -> f32 {
        let (letter, word) = self.pauses();
        match sign.is_pause() {
            true => word - letter,
            false => self
                .parts(&sign.code, false)
                .iter()
                .map(|p| p.0 + p.1)
                .sum(),
        }
    }
}

/// How teletype is keyed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fsk {
    /// 45.45, 50 or 75.
    pub baud: f64,
    /// Sends the sign for letters again and again while there is no text, so that the other side stays in step.
    pub idles: bool,
    /// Turns the two tones around.
    pub is_reversed: bool,
}

impl Default for Fsk {
    fn default() -> Self {
        Self {
            baud: 45.45,
            idles: true,
            is_reversed: false,
        }
    }
}

/// The wires that key Morse code.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CwLine {
    #[default]
    Dtr,
    Rts,
    Both,
}

impl CwLine {
    fn lines(self) -> &'static [Line] {
        match self {
            CwLine::Dtr => &[Line::Dtr],
            CwLine::Rts => &[Line::Rts],
            CwLine::Both => &[Line::Dtr, Line::Rts],
        }
    }
}

/// What switches between the two tones of teletype.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FskPin {
    Line(Line),
    /// The port sends the letters by itself, as five bits.
    Data,
}

/// Which port has the wires.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LinePort {
    /// One of its own.
    Own(String),
    /// The one the transceiver is connected to, as [`crate::Address`] has it.
    OfRadio(String),
}

/// What is connected where.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Lines {
    pub port: LinePort,
    pub cw: CwLine,
    pub fsk: FskPin,
    /// The wire that makes the radio transmit, if it needs one.
    pub ptt: Option<Line>,
}

/// How a keyer is, for both kinds of them.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct KeyerStatus {
    pub connection: Connection,
    /// It keys, or is about to.
    pub sending: bool,
    /// Signs that still have to be sent.
    pub left: usize,
    /// What was sent last, also with the paddle.
    pub echo: String,
    /// Of a WinKeyer: its version, such as 23 or 31.
    pub version: Option<u8>,
    /// Of a WinKeyer: its buffer is nearly full, and somebody uses the paddle.
    pub is_full: bool,
    pub breaks_in: bool,
    /// Of a WinKeyer: what its knob is set to, in words per minute.
    pub knob: Option<u8>,
}

impl KeyerStatus {
    pub(crate) fn hear(&mut self, said: &str) {
        self.echo.push_str(said);
        let count = self.echo.chars().count();
        if count > ECHO {
            self.echo = self.echo.chars().skip(count - ECHO).collect();
        }
    }
}

enum Piece {
    Morse(Sign),
    Fsk(char),
}

struct Shared {
    status: KeyerStatus,
    pieces: VecDeque<Piece>,
    style: MorseStyle,
    fsk: Fsk,
    /// How long the radio is keyed before and after, in ms.
    lead: Duration,
    tail: Duration,
    /// The wire that makes the radio transmit is used for Morse code too.
    ptt_for_morse: bool,
    /// More text is coming, so it stays keyed.
    stays: bool,
    allowed: bool,
    longest: Duration,
    alive: Instant,
    /// What went wrong last.
    problem: Option<String>,
}

type State = Arc<(Mutex<Shared>, Condvar)>;

fn lock(state: &State) -> MutexGuard<'_, Shared> {
    state.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something that switches the wires, for whoever has other ones than those of a serial port.
pub type Switch = Box<dyn FnMut(Line, bool) -> Said<()> + Send>;

/// The wires of a serial port as a keyer. Dropping it lets everything go.
pub struct KeyLine {
    state: State,
    stop: Stop,
    /// Ends the present text only.
    cut: Arc<AtomicBool>,
    ended: Receiver<()>,
    lines: Lines,
}

impl KeyLine {
    /// Opens the port in the background, and again if it was lost.
    pub fn connect(lines: Lines) -> Self {
        Self::start(lines, None, KeyClock::default())
    }

    /// The same without a serial port: this is called instead.
    pub fn over(lines: Lines, switch: Switch) -> Self {
        Self::start(lines, Some(switch), KeyClock::default())
    }

    /// The same with another clock, which that function can read too.
    pub fn over_with(lines: Lines, switch: Switch, clock: KeyClock) -> Self {
        Self::start(lines, Some(switch), clock)
    }

    fn start(lines: Lines, switch: Option<Switch>, clock: KeyClock) -> Self {
        let shared = Shared {
            status: KeyerStatus::default(),
            pieces: VecDeque::new(),
            style: MorseStyle::default(),
            fsk: Fsk::default(),
            lead: Duration::ZERO,
            tail: Duration::ZERO,
            ptt_for_morse: true,
            stays: false,
            allowed: false,
            longest: LONGEST,
            alive: Instant::now(),
            problem: None,
        };
        let state: State = Arc::new((Mutex::new(shared), Condvar::new()));
        let (stop, cut) = (Stop::default(), Arc::new(AtomicBool::new(false)));
        let (tell, ended) = channel();
        let worker = Worker {
            state: state.clone(),
            stop: stop.clone(),
            cut: cut.clone(),
            lines: lines.clone(),
            clock,
        };
        std::thread::spawn(move || {
            worker.run(switch);
            let _ = tell.send(());
        });
        Self {
            state,
            stop,
            cut,
            ended,
            lines,
        }
    }

    /// Has to be called often, or the keyer thinks the program has died and stops.
    pub fn status(&self) -> KeyerStatus {
        let mut shared = lock(&self.state);
        shared.alive = Instant::now();
        shared.status.clone()
    }

    /// Without this nothing is keyed.
    pub fn allow_sending(&self, on: bool) {
        lock(&self.state).allowed = on;
    }

    pub fn set_longest(&self, longest: Duration) {
        lock(&self.state).longest = longest;
    }

    pub fn set_style(&self, style: MorseStyle) {
        lock(&self.state).style = style;
    }

    pub fn set_fsk(&self, fsk: Fsk) {
        lock(&self.state).fsk = fsk;
    }

    /// How long the radio is keyed before the first and after the last sign.
    pub fn set_times(&self, lead: Duration, tail: Duration) {
        let mut shared = lock(&self.state);
        (shared.lead, shared.tail) = (lead, tail);
    }

    /// Whether Morse code needs PTT as well. Many radios transmit by themselves when the key is pressed.
    pub fn use_ptt_for_morse(&self, on: bool) {
        lock(&self.state).ptt_for_morse = on;
    }

    /// Stays keyed after the text, because more is coming.
    pub fn stay(&self, on: bool) {
        lock(&self.state).stays = on;
    }

    pub fn send_morse(&self, text: &str) -> Said<()> {
        let used = lock(&self.state).ptt_for_morse;
        let ptt = self.lines.ptt.filter(|_| used);
        let conflict = ptt.is_some_and(|p| self.lines.cw.lines().contains(&p));
        self.send(
            conflict,
            signs(text).into_iter().map(Piece::Morse).collect(),
        )
    }

    pub fn send_fsk(&self, text: &str) -> Said<()> {
        let conflict = self.lines.ptt.map(FskPin::Line) == Some(self.lines.fsk);
        self.send(
            conflict,
            fit_fsk(text, false).0.chars().map(Piece::Fsk).collect(),
        )
    }

    fn send(&self, conflict: bool, pieces: Vec<Piece>) -> Said<()> {
        if conflict {
            return Err("PTT and the key need different lines".into());
        }
        let mut shared = lock(&self.state);
        if shared.status.connection != Connection::Connected {
            return Err("The port of the keyer is not open".into());
        }
        if !shared.allowed {
            return Err("Transmitting is not allowed".into());
        }
        // A stop that nobody has noticed yet was not meant for this.
        if shared.pieces.is_empty() && !shared.status.sending {
            self.cut.store(false, Ordering::Relaxed);
        }
        shared.pieces.extend(pieces);
        shared.status.left = shared.pieces.len();
        shared.status.sending |= !shared.pieces.is_empty();
        self.state.1.notify_all();
        Ok(())
    }

    /// Ends the text at once.
    pub fn stop(&self) {
        let mut shared = lock(&self.state);
        shared.pieces.clear();
        shared.stays = false;
        self.cut.store(true, Ordering::Relaxed);
        self.state.1.notify_all();
    }

    /// Why it stopped by itself, once.
    pub fn take_problem(&self) -> Option<String> {
        lock(&self.state).problem.take()
    }
}

impl Drop for KeyLine {
    fn drop(&mut self) {
        self.stop.0.store(true, Ordering::Relaxed);
        self.state.1.notify_all();
        // The program may end right after this.
        let _ = self.ended.recv_timeout(Duration::from_millis(500));
    }
}

enum Port {
    Own(Serial),
    Lent(Lent),
    Other(Switch),
}

impl Port {
    fn line(&mut self, line: Line, on: bool) -> Result<()> {
        match self {
            Port::Own(port) => port.line(line, on),
            Port::Lent(port) => port.line(line, on),
            Port::Other(switch) => switch(line, on).map_err(Error::Lost),
        }
    }

    fn check(&self) -> Result<()> {
        match self {
            Port::Lent(port) if !port.is_there() => {
                Err(lost("the transceiver has closed its port"))
            }
            _ => Ok(()),
        }
    }
}

/// Why a transmission ended early.
enum End {
    /// Somebody wanted it, or it had to be. With what is to be said about it.
    Stopped(Option<String>),
    Failed(Error),
}

impl From<Error> for End {
    fn from(e: Error) -> Self {
        End::Failed(e)
    }
}

struct Worker {
    state: State,
    stop: Stop,
    cut: Arc<AtomicBool>,
    lines: Lines,
    clock: KeyClock,
}

impl Worker {
    fn open(&self) -> Result<Port> {
        let port = match &self.lines.port {
            LinePort::OfRadio(_) if self.lines.fsk == FskPin::Data => {
                return Err(Error::Refused(
                    "FSK with TX data needs a port that the transceiver does not use".into(),
                ));
            }
            LinePort::OfRadio(name) => return Ok(Port::Lent(Lent::of(name)?)),
            LinePort::Own(name) => name,
        };
        let setting = Setting {
            baud: 9600,
            two_stop_bits: false,
            flow: false,
            ready: false,
            dtr: false,
        };
        Ok(Port::Own(Serial::open(port, setting)?))
    }

    fn run(&self, mut switch: Option<Switch>) {
        let is_ours = switch.is_some();
        while !self.stop.is_set() {
            let port = match switch.take() {
                Some(switch) => Ok(Port::Other(switch)),
                None => self.open(),
            };
            let error = match port {
                Ok(mut port) => self.serve(&mut port),
                Err(e) => e,
            };
            let mut shared = lock(&self.state);
            shared.pieces.clear();
            let (connection, again) = match error {
                Error::Refused(reason) => (Connection::Refused(reason), false),
                Error::Lost(reason) => (Connection::Retrying(reason), !is_ours),
                Error::Rejected => (
                    Connection::Refused("The port has no such line".into()),
                    false,
                ),
            };
            shared.status = KeyerStatus {
                connection,
                echo: std::mem::take(&mut shared.status.echo),
                ..Default::default()
            };
            drop(shared);
            if !again {
                return;
            }
            let end = Instant::now() + PAUSE;
            while !self.stop.is_set() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// Switches everything off, also what was never on.
    fn release(&self, port: &mut Port) -> Result<()> {
        let mut used: Vec<Line> = self.lines.cw.lines().to_vec();
        if let FskPin::Line(line) = self.lines.fsk {
            used.push(line);
        }
        // The key first, so that the radio never sends a tone after its end.
        used.extend(self.lines.ptt);
        let mut done = Ok(());
        for line in used {
            // The others too if one does not work.
            done = port.line(line, false).and(done);
        }
        done
    }

    fn serve(&self, port: &mut Port) -> Error {
        // Some adapters begin with their wires on.
        if let Err(e) = self.release(port) {
            return e;
        }
        lock(&self.state).status.connection = Connection::Connected;
        loop {
            if self.stop.is_set() {
                return lost("stopped");
            }
            if let Err(e) = port.check() {
                return e;
            }
            let shared = lock(&self.state);
            let Some(piece) = shared.pieces.front() else {
                drop(
                    self.state
                        .1
                        .wait_timeout(shared, Duration::from_millis(100)),
                );
                continue;
            };
            let is_morse = matches!(piece, Piece::Morse(_));
            drop(shared);
            let done = self.transmit(port, is_morse);
            let released = self.release(port);
            let mut shared = lock(&self.state);
            shared.status.sending = !shared.pieces.is_empty();
            if let Err(end) = done {
                shared.pieces.clear();
                (shared.status.left, shared.status.sending) = (0, false);
                match end {
                    End::Stopped(why) => shared.problem = why.or(shared.problem.take()),
                    End::Failed(e) => return e,
                }
            }
            if let Err(e) = released {
                return e;
            }
        }
    }

    /// Sends the pieces of one kind.
    fn transmit(&self, port: &mut Port, is_morse: bool) -> std::result::Result<(), End> {
        let (fsk, lead, ptt) = {
            let mut shared = lock(&self.state);
            shared.status.sending = true;
            let used = !is_morse || shared.ptt_for_morse;
            (shared.fsk, shared.lead, self.lines.ptt.filter(|_| used))
        };
        let mut time = Time {
            at: self.clock.now(),
            began: Instant::now(),
            worker: self,
        };
        let mut teletype = Teletype {
            pin: self.lines.fsk,
            fsk,
            has_figures: false,
        };
        time.check()?;
        if !is_morse {
            teletype.prepare(port)?;
        }
        if let Some(line) = ptt {
            port.line(line, true)?;
            time.hold(lead)?;
        }
        if !is_morse {
            // The receiver finds the beginning of a letter after a pause.
            time.hold(teletype.step() * 8)?;
            teletype.code(port, &mut time, TO_LETTERS)?;
        }
        // Until when the radio stays keyed.
        let mut end = None;
        let mut is_first = true;
        loop {
            let (piece, style, stays, tail) = {
                let mut shared = lock(&self.state);
                let fits = |p: &Piece| matches!(p, Piece::Morse(_)) == is_morse;
                let piece = match shared.pieces.front().is_some_and(fits) {
                    true => shared.pieces.pop_front(),
                    false => None,
                };
                (piece, shared.style, shared.stays, shared.tail)
            };
            let Some(piece) = piece else {
                let until = *end.get_or_insert_with(|| time.at + tail);
                if stays {
                    end = None;
                } else if time.at >= until {
                    return Ok(());
                }
                match is_morse {
                    false if stays && fsk.idles => teletype.code(port, &mut time, TO_LETTERS)?,
                    _ => time.hold(LOOK)?,
                }
                continue;
            };
            end = None;
            let said = match piece {
                Piece::Morse(sign) if sign.is_pause() => {
                    let (letter, word) = style.pauses();
                    time.hold(seconds(word - letter))?;
                    is_first = true;
                    sign.said
                }
                Piece::Morse(sign) => {
                    for (down, up) in style.parts(&sign.code, is_first) {
                        self.key(port, true)?;
                        time.hold(seconds(down))?;
                        self.key(port, false)?;
                        time.hold(seconds(up))?;
                    }
                    is_first = false;
                    sign.said
                }
                Piece::Fsk(letter) => {
                    teletype.letter(port, &mut time, letter)?;
                    letter.to_string()
                }
            };
            let mut shared = lock(&self.state);
            shared.status.hear(&said);
            shared.status.left = shared.pieces.len();
        }
    }

    fn key(&self, port: &mut Port, on: bool) -> Result<()> {
        let mut lines = self.lines.cw.lines().iter();
        lines.try_for_each(|line| port.line(*line, on))
    }
}

fn seconds(time: f32) -> Duration {
    Duration::from_secs_f32(time.max(0.0))
}

/// What the steps of a transmission are timed with.
#[derive(Clone, Default)]
pub struct KeyClock(Option<Arc<Mutex<Instant>>>);

impl KeyClock {
    /// Its time stands still during the work and jumps over the pauses, so that a busy computer cannot be late.
    pub fn made_up() -> Self {
        Self(Some(Arc::new(Mutex::new(Instant::now()))))
    }

    pub fn now(&self) -> Instant {
        self.0
            .as_ref()
            .map_or_else(Instant::now, |now| *lock_time(now))
    }

    fn jumps(&self, to: Instant, over: Duration) -> bool {
        let Some(now) = &self.0 else {
            return false;
        };
        *lock_time(now) = to;
        // Others can still say something in between.
        std::thread::sleep(over / 20);
        true
    }
}

fn lock_time(time: &Mutex<Instant>) -> MutexGuard<'_, Instant> {
    time.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The clock of a transmission.
struct Time<'a> {
    /// When the next step begins.
    at: Instant,
    began: Instant,
    worker: &'a Worker,
}

impl Time<'_> {
    /// Waits until this long after the last step, no matter how long the step itself took.
    fn hold(&mut self, time: Duration) -> std::result::Result<(), End> {
        self.at += time;
        if self.worker.clock.jumps(self.at, time) {
            return self.check();
        }
        loop {
            self.check()?;
            let now = Instant::now();
            // After a long break of the computer the rest must not be sent in a hurry.
            if now > self.at + Duration::from_millis(50) {
                self.at = now;
            }
            let left = self.at.saturating_duration_since(now);
            if left <= AWAKE {
                break;
            }
            std::thread::sleep((left - AWAKE).min(LOOK));
        }
        while Instant::now() < self.at {
            std::hint::spin_loop();
        }
        Ok(())
    }

    fn check(&self) -> std::result::Result<(), End> {
        if self.worker.stop.is_set() || self.worker.cut.swap(false, Ordering::Relaxed) {
            return Err(End::Stopped(None));
        }
        let shared = lock(&self.worker.state);
        if !shared.allowed || shared.alive.elapsed() > ALIVE {
            return Err(End::Stopped(None));
        }
        if self.began.elapsed() > shared.longest {
            return Err(End::Stopped(Some(format!(
                "The keyer stopped after {} seconds, the longest time allowed",
                shared.longest.as_secs()
            ))));
        }
        Ok(())
    }
}

struct Teletype {
    pin: FskPin,
    fsk: Fsk,
    has_figures: bool,
}

impl Teletype {
    /// The speed a port can be set to, which is a whole number.
    fn baud(&self) -> f64 {
        match self.pin {
            FskPin::Data => self.fsk.baud.floor(),
            FskPin::Line(_) => self.fsk.baud,
        }
    }

    fn step(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.baud())
    }

    fn prepare(&self, port: &mut Port) -> Result<()> {
        match (self.pin, port) {
            (FskPin::Line(_), port) => self.tone(port, true),
            (FskPin::Data, Port::Own(serial)) => serial.use_five_bits(self.baud() as u32),
            (FskPin::Data, _) => Err(Error::Rejected),
        }
    }

    /// The tone for one ("mark") is the wire without a voltage, so that a radio that is not keyed hears it.
    fn tone(&self, port: &mut Port, mark: bool) -> Result<()> {
        match self.pin {
            FskPin::Line(line) => port.line(line, mark == self.fsk.is_reversed),
            FskPin::Data => Ok(()),
        }
    }

    fn code(&self, port: &mut Port, time: &mut Time, code: u8) -> std::result::Result<(), End> {
        if let (FskPin::Data, Port::Own(serial)) = (self.pin, &mut *port) {
            serial.write(&[code])?;
            return time.hold(self.step() * 15 / 2);
        }
        self.tone(port, false)?;
        time.hold(self.step())?;
        for bit in 0..5 {
            self.tone(port, code >> bit & 1 == 1)?;
            time.hold(self.step())?;
        }
        self.tone(port, true)?;
        time.hold(self.step() * 3 / 2)
    }

    fn letter(
        &mut self,
        port: &mut Port,
        time: &mut Time,
        letter: char,
    ) -> std::result::Result<(), End> {
        let letter = letter as u8;
        if letter == b'\n' {
            // A machine has to move its carriage back as well.
            self.code(port, time, 8)?;
        }
        let place = |list: &[u8; 32]| list.iter().position(|l| *l == letter);
        let (own, other) = match self.has_figures {
            true => (FIGURES, LETTERS),
            false => (LETTERS, FIGURES),
        };
        if let Some(code) = place(own) {
            self.code(port, time, code as u8)?;
        } else if let Some(code) = place(other) {
            self.has_figures = !self.has_figures;
            let change = if self.has_figures {
                TO_FIGURES
            } else {
                TO_LETTERS
            };
            self.code(port, time, change)?;
            self.code(port, time, code as u8)?;
        }
        if letter == b' ' {
            // Receivers fall back to letters after a space.
            self.has_figures = false;
        }
        Ok(())
    }
}
