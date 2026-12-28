// SPDX-License-Identifier: MPL-2.0

//! A made-up Pluto with a network server like the real one, for tests and to try the app without a radio. Nothing is
//! sent on the air: it hears itself, on its own frequency or, like through a satellite, on another one.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use num_complex::Complex32;

/// What the antenna hears besides the own signal: gets sample rate, middle of the band in Hz and number of samples.
pub type Sky = Box<dyn FnMut(u32, f64, usize) -> Vec<Complex32> + Send>;

/// How it is built and where it stands.
pub struct Setup {
    /// Sockets for each direction, 1 or 2.
    pub sockets: usize,
    /// How much higher the own signal comes back than it was sent, in Hz.
    pub shift: f64,
    /// What arrives of the own signal at full power, 1 is all.
    pub echo: f32,
    pub sky: Option<Sky>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            sockets: 1,
            shift: 0.0,
            echo: 0.5,
            sky: None,
        }
    }
}

struct State {
    values: BTreeMap<String, String>,
    sockets: usize,
    shift: f64,
    echo: f32,
    sky: Option<Sky>,
    /// What was sent and not heard yet.
    sent: VecDeque<Complex32>,
    /// All that was sent since the last look, with its power.
    aired: Vec<Complex32>,
    sender_is_taken: bool,
    turned: f64,
    commands: Vec<String>,
}

/// Runs until it is dropped.
pub struct MadeUp {
    address: SocketAddr,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    line: Arc<Line>,
}

/// The network between the radio and everybody else.
#[derive(Default)]
struct Line {
    is_broken: AtomicBool,
    connections: Mutex<Vec<TcpStream>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

const PHY: &str = "iio:device0";
const DDS: &str = "iio:device2";
const LPC: &str = "iio:device3";

fn first_values(sockets: usize) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    let mut set = |place: String, value: &str| values.insert(place, value.to_string());
    set(format!("{PHY} ensm_mode"), "fdd");
    for (lo, hz) in [("altvoltage0", "2400000000"), ("altvoltage1", "2450000000")] {
        let lo = format!("{PHY} OUTPUT {lo}");
        set(format!("{lo} frequency"), hz);
        set(
            format!("{lo} frequency_available"),
            "[70000000 1 6000000000]",
        );
        set(format!("{lo} powerdown"), "0");
    }
    for side in ["INPUT", "OUTPUT"] {
        for n in 0..sockets {
            let channel = format!("{PHY} {side} voltage{n}");
            set(format!("{channel} sampling_frequency"), "30720000");
            set(format!("{channel} rf_bandwidth"), "18000000");
            let (gain, gains) = match side {
                "INPUT" => ("71.000000 dB", "[-3 1 71]"),
                _ => ("-10.000000 dB", "[-89.750000 0.250000 0.000000]"),
            };
            set(format!("{channel} hardwaregain"), gain);
            set(format!("{channel} hardwaregain_available"), gains);
            set(format!("{channel} gain_control_mode"), "slow_attack");
        }
    }
    for place in [format!("{LPC} INPUT"), format!("{DDS} OUTPUT")] {
        set(format!("{place} voltage0 sampling_frequency"), "30720000");
        let rates = "30720000 3840000 ";
        set(
            format!("{place} voltage0 sampling_frequency_available"),
            rates,
        );
    }
    for tone in 0..sockets * 4 {
        set(format!("{DDS} OUTPUT altvoltage{tone} scale"), "0.250000");
    }
    values
}

fn description(sockets: usize) -> String {
    let samples = |kind: &str, format: &str| {
        let channel = |n: usize| {
            format!(
                "<channel id=\"voltage{n}\" type=\"{kind}\"><scan-element index=\"{n}\" format=\"{format}\" />\
                 <attribute name=\"sampling_frequency\" /></channel>"
            )
        };
        (0..sockets * 2).map(channel).collect::<String>()
    };
    let tones: String = (0..sockets * 4)
        .map(|n| {
            format!(
                "<channel id=\"altvoltage{n}\" type=\"output\"><attribute name=\"scale\" /></channel>"
            )
        })
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><!DOCTYPE context [<!ELEMENT context (device | \
         context-attribute)*><!ATTLIST context name CDATA #REQUIRED>]><context name=\"local\">\
         <context-attribute name=\"hw_model\" value=\"Analog Devices PlutoSDR Rev.C (Z7010-AD9361)\" />\
         <device id=\"{PHY}\" name=\"ad9361-phy\"><channel id=\"altvoltage1\" name=\"TX_LO\" type=\"output\">\
         <attribute name=\"frequency\" /></channel></device>\
         <device id=\"{DDS}\" name=\"cf-ad9361-dds-core-lpc\">{}{tones}</device>\
         <device id=\"{LPC}\" name=\"cf-ad9361-lpc\">{}</device></context>",
        samples("output", "le:S16/16&gt;&gt;0"),
        samples("input", "le:S12/16&gt;&gt;0"),
    )
}

impl State {
    fn number(&self, place: &str) -> f64 {
        let text = self.values.get(place).map_or("", String::as_str);
        let first = text.split_whitespace().next().unwrap_or_default();
        first.parse().unwrap_or(0.0)
    }

    fn rate(&self, place: &str) -> u32 {
        self.number(&format!("{place} voltage0 sampling_frequency")) as u32
    }

    /// Whether the transmitter has any power, and how much of it.
    fn power(&self) -> f32 {
        if self.number(&format!("{PHY} OUTPUT altvoltage1 powerdown")) == 1.0 {
            return 0.0;
        }
        let db = |n| self.number(&format!("{PHY} OUTPUT voltage{n} hardwaregain")) as f32;
        let most = (0..self.sockets).map(db).fold(-89.75, f32::max);
        if most <= -89.75 {
            0.0
        } else {
            10f32.powf(most / 20.0)
        }
    }

    fn set(&mut self, place: &str, value: &str) -> i32 {
        const INVALID: i32 = -22;
        if !self.values.contains_key(place) {
            return -2;
        }
        let number: Option<f64> = value.trim().parse().ok();
        let value = if place.ends_with("frequency") && place.contains("altvoltage") {
            match number {
                // In steps, like the real one.
                Some(hz) if (70e6..=6e9).contains(&hz) => {
                    format!("{:.0}", (hz / 2.0).floor() * 2.0)
                }
                _ => return INVALID,
            }
        } else if place.ends_with("sampling_frequency") {
            let Some(rate) = number else { return INVALID };
            let chip = self.rate(&format!("{PHY} INPUT"));
            if place.starts_with(PHY) {
                if !(2_083_333.0..=61.44e6).contains(&rate) {
                    return INVALID;
                }
                for side in ["INPUT", "OUTPUT"] {
                    for n in 0..self.sockets {
                        let place = format!("{PHY} {side} voltage{n} sampling_frequency");
                        self.values.insert(place, value.to_string());
                    }
                }
                // Whether samples are left out stays as it was.
                for place in [format!("{LPC} INPUT"), format!("{DDS} OUTPUT")] {
                    let place = format!("{place} voltage0 sampling_frequency");
                    let part = (f64::from(chip) / self.number(&place)).round();
                    let now = format!("{:.0}", rate / part);
                    self.values.insert(place, now);
                }
                return 0;
            }
            if rate as u32 != chip && rate as u32 != chip / 8 {
                return INVALID;
            }
            value.to_string()
        } else if place.ends_with("hardwaregain") {
            let sends = place.contains("OUTPUT");
            match number {
                Some(db) if sends && (-89.75..=0.0).contains(&db) => format!("{db:.6} dB"),
                Some(db) if !sends && (-3.0..=71.0).contains(&db) => format!("{db:.6} dB"),
                _ => return INVALID,
            }
        } else {
            value.to_string()
        };
        self.values.insert(place.to_string(), value);
        0
    }

    fn heard(&mut self, count: usize) -> Vec<Complex32> {
        let rate = self.rate(&format!("{LPC} INPUT"));
        let center = self.number(&format!("{PHY} OUTPUT altvoltage0 frequency"));
        let mut heard = match &mut self.sky {
            Some(sky) => sky(rate, center, count),
            None => vec![Complex32::default(); count],
        };
        let own = self.number(&format!("{PHY} OUTPUT altvoltage1 frequency")) + self.shift;
        let step = (own - center) / f64::from(rate);
        let fits = step.abs() < 0.5 && self.rate(&format!("{DDS} OUTPUT")) == rate;
        for x in &mut heard {
            let Some(own) = self.sent.pop_front() else {
                break;
            };
            if fits {
                let turn = (self.turned * std::f64::consts::TAU) as f32;
                *x += own * self.echo * Complex32::from_polar(1.0, turn);
                self.turned = (self.turned + step).fract();
            }
        }
        heard
    }
}

impl MadeUp {
    /// On a free port of this computer.
    pub fn start(setup: Setup) -> io::Result<Self> {
        Self::start_on(0, setup)
    }

    pub fn start_on(port: u16, setup: Setup) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let state = Arc::new(Mutex::new(State {
            values: first_values(setup.sockets),
            sockets: setup.sockets,
            shift: setup.shift,
            echo: setup.echo,
            sky: setup.sky,
            sent: VecDeque::new(),
            aired: Vec::new(),
            sender_is_taken: false,
            turned: 0.0,
            commands: Vec::new(),
        }));
        let made_up = Self {
            address: listener.local_addr()?,
            state: state.clone(),
            stop: Arc::default(),
            line: Arc::default(),
        };
        let stop = made_up.stop.clone();
        let line = made_up.line.clone();
        std::thread::Builder::new()
            .name("made-up-pluto".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    if stop.load(Relaxed) {
                        return;
                    }
                    if line.is_broken.load(Relaxed) {
                        continue;
                    }
                    if let Ok(stream) = stream.try_clone() {
                        let mut all = line
                            .connections
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner);
                        all.push(stream);
                    }
                    let (state, stop, line) = (state.clone(), stop.clone(), line.clone());
                    std::thread::spawn(move || {
                        let mut taken = false;
                        // It ends when the other side goes away.
                        let _ = serve(stream, &state, [&stop, &line.is_broken], &mut taken);
                        if taken {
                            lock(&state).sender_is_taken = false;
                        }
                    });
                }
            })?;
        Ok(made_up)
    }

    /// To connect to.
    pub fn address(&self) -> String {
        format!("pluto://{}", self.address)
    }

    /// A value as the radio has it now, such as `ad9361-phy OUTPUT voltage0 hardwaregain`.
    pub fn value(&self, place: &str) -> Option<String> {
        let place = place
            .replace("ad9361-phy", PHY)
            .replace("cf-ad9361-dds-core-lpc", DDS)
            .replace("cf-ad9361-lpc", LPC);
        lock(&self.state).values.get(&place).cloned()
    }

    /// Whether anything could leave the antenna now.
    pub fn is_silent(&self) -> bool {
        lock(&self.state).power() == 0.0
    }

    /// What left the antenna since the last call, with its power.
    pub fn take_aired(&self) -> Vec<Complex32> {
        std::mem::take(&mut lock(&self.state).aired)
    }

    /// Another sky from now on.
    pub fn set_sky(&self, sky: Sky) {
        lock(&self.state).sky = Some(sky);
    }

    pub fn set_echo(&self, echo: f32) {
        lock(&self.state).echo = echo;
    }

    /// Nobody reaches it from now on. It stays as it is, also when it is sending.
    pub fn break_line(&self) {
        self.line.is_broken.store(true, Relaxed);
        let mut all = self
            .line
            .connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for stream in all.drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    /// It can be reached again.
    pub fn mend_line(&self) {
        self.line.is_broken.store(false, Relaxed);
    }

    /// Everything it was asked to do since the last call, without the samples.
    pub fn take_commands(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.state).commands)
    }
}

impl Drop for MadeUp {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        // Wakes the thread that waits for somebody.
        let _ = TcpStream::connect(self.address);
    }
}

/// Lets samples through as fast as a radio does.
struct Clock {
    began: Instant,
    seconds: f64,
}

impl Clock {
    fn new() -> Self {
        Self {
            began: Instant::now(),
            seconds: 0.0,
        }
    }

    /// Waits until all but `ahead` seconds are over.
    fn pass(&mut self, seconds: f64, ahead: f64) {
        let now = self.began.elapsed().as_secs_f64();
        // What nobody fetched is lost.
        self.seconds = self.seconds.max(now - 0.2) + seconds;
        let wait = self.seconds - ahead - now;
        if wait > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(wait));
        }
    }
}

fn serve(
    stream: TcpStream,
    state: &Mutex<State>,
    ends: [&AtomicBool; 2],
    taken: &mut bool,
) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let mut output = stream.try_clone()?;
    let mut input = BufReader::new(stream);
    let mut clock = Clock::new();
    loop {
        let mut line = String::new();
        // What was on its way when the line broke does not arrive any more.
        let is_over = || ends.iter().any(|e| e.load(Relaxed));
        if input.read_line(&mut line)? == 0 || is_over() {
            return Ok(());
        }
        let line = line.trim();
        let mut words = line.split(' ');
        let (command, rest) = line.split_once(' ').unwrap_or((line, ""));
        lock(state).commands.push(line.into());
        let size = || words.next_back().and_then(|n| n.parse::<usize>().ok());
        match command {
            "PRINT" => {
                let text = description(lock(state).sockets);
                write!(output, "{}\n{text}\n", text.len())?;
            }
            "READ" => match lock(state).values.get(rest) {
                // The end of a text in C counts.
                Some(value) => write!(output, "{}\n{value}\0\n", value.len() + 1)?,
                None => output.write_all(b"-2\n")?,
            },
            "WRITE" => {
                let mut size = size;
                let mut value = vec![0; size().unwrap_or_default()];
                input.read_exact(&mut value)?;
                if is_over() {
                    return Ok(());
                }
                let place = rest.rsplit_once(' ').map_or("", |r| r.0);
                let answer = match lock(state).set(place, &String::from_utf8_lossy(&value)) {
                    0 => value.len() as i32,
                    error => error,
                };
                writeln!(output, "{answer}")?;
            }
            "OPEN" if rest.starts_with(DDS) => {
                let mut state = lock(state);
                if state.sender_is_taken {
                    output.write_all(b"-16\n")?;
                } else {
                    state.sender_is_taken = true;
                    *taken = true;
                    clock = Clock::new();
                    output.write_all(b"0\n")?;
                }
            }
            "CLOSE" => {
                if std::mem::take(taken) {
                    lock(state).sender_is_taken = false;
                }
                output.write_all(b"0\n")?;
            }
            "OPEN" | "SET" | "TIMEOUT" => output.write_all(b"0\n")?,
            "READBUF" => {
                let mut size = size;
                let count = size().unwrap_or_default() / 4;
                let rate = lock(state).rate(&format!("{LPC} INPUT"));
                clock.pass(count as f64 / f64::from(rate), 0.0);
                let heard = lock(state).heard(count);
                let mut bytes = format!("{}\n00000003\n", count * 4).into_bytes();
                for value in heard.iter().flat_map(|x| [x.re, x.im]) {
                    let value = (value * 2048.0).round().clamp(-2048.0, 2047.0) as i16;
                    bytes.extend(value.to_le_bytes());
                }
                output.write_all(&bytes)?;
            }
            "WRITEBUF" => {
                let mut size = size;
                output.write_all(b"0\n")?;
                let mut bytes = vec![0; size().unwrap_or_default()];
                input.read_exact(&mut bytes)?;
                let value = |b: &[u8]| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0;
                let rate = {
                    let mut state = lock(state);
                    let power = state.power();
                    let signal: Vec<Complex32> = bytes
                        .chunks_exact(4)
                        .map(|iq| Complex32::new(value(&iq[..2]), value(&iq[2..])) * power)
                        .collect();
                    state.sent.extend(&signal);
                    // Nobody may be listening.
                    let old = state.sent.len().saturating_sub(1 << 20);
                    state.sent.drain(..old);
                    state.aired.extend(&signal);
                    let old = state.aired.len().saturating_sub(1 << 24);
                    state.aired.drain(..old);
                    state.rate(&format!("{DDS} OUTPUT"))
                };
                clock.pass(bytes.len() as f64 / 4.0 / f64::from(rate), 0.08);
                writeln!(output, "{}", bytes.len())?;
            }
            _ => output.write_all(b"-22\n")?,
        }
    }
}
