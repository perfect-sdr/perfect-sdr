// SPDX-License-Identifier: MPL-2.0

//! ADALM-Pluto, Pluto+ and boards made like them: receivers and transmitters with an AD9361 or AD9363 behind a small
//! Linux computer, which is reached over its network. A Pluto on USB is a network card with the address 192.168.2.1, a
//! Pluto+ has a socket for a cable.
//!
//! The names of devices, channels and values are those that Analog Devices documents for the Linux driver. Receiving and
//! sending go on at the same time, each with a frequency of its own, but with the same sample rate.
//!
//! What was set stays in the radio when a program ends. The transmitter is therefore silenced when connecting, and
//! not only after sending.

pub mod made_up;

use std::collections::HashMap;
use std::io;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use num_complex::Complex32;

use crate::address::split;
use crate::iio::{Client, PORT, Part};
use crate::send::{Carrier, SendInfo, Sending, Transmitter};
use crate::{Control, Gain, Rate, Receiver, ReceiverInfo, SampleStream};

pub const SCHEME: &str = "pluto://";
/// What a Pluto on USB is called in its own network.
const USUAL_HOST: &str = "192.168.2.1";

const RADIO: &str = "ad9361-phy";
const RECEIVER: &str = "cf-ad9361-lpc";
const SENDER: &str = "cf-ad9361-dds-core-lpc";
const RX_LO: Part = Part::Output("altvoltage0");
const TX_LO: Part = Part::Output("altvoltage1");
/// The rate and the filters of the two receivers and of the two transmitters belong together.
const RX: Part = Part::Input("voltage0");
const TX: Part = Part::Output("voltage0");

/// The app can work with these. The chip itself is not as slow as the first two: there the radio leaves out samples.
const RATES: [u32; 3] = [960_000, 1_920_000, 2_400_000];
const SLOWER: u32 = 8;
/// How much of the band the filters in the radio leave, as a part of the sample rate.
const CLEAN: f64 = 0.85;

/// 17 ms at 960 kS/s, 7 ms at 2.4 MS/s.
const RECEIVED: usize = 16 * 1024;
const RECEIVED_WAITING: u32 = 8;
/// Of what is sent, four blocks of this many parts of a second wait in the radio.
const SENT_PARTS: u32 = 50;
const SENT_WAITING: u32 = 4;

const SILENT: f32 = -89.75;
/// Of the filter for sending in Hz, the narrowest that every version takes.
const SENT_WIDTH: u32 = 1_250_000;
/// Another program may change the sample rate, which would make what is sent wider.
const LOOK: Duration = Duration::from_millis(500);
/// A radio that could not be switched off is tried again after this time, for so long.
const AGAIN: Duration = Duration::from_secs(1);
const GIVE_UP: Duration = Duration::from_secs(3600);

/// Which sockets of the radio are used, 1 or 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sockets {
    pub receive: u8,
    pub send: u8,
}

impl Default for Sockets {
    fn default() -> Self {
        Self {
            receive: 1,
            send: 1,
        }
    }
}

pub fn is_address(address: &str) -> bool {
    without_scheme(address).is_some()
}

/// What follows `pluto://`, or nothing if it is another address.
pub fn without_scheme(address: &str) -> Option<&str> {
    let address = address.trim();
    let start = address.get(..SCHEME.len())?;
    let rest = &address[SCHEME.len()..];
    start.eq_ignore_ascii_case(SCHEME).then_some(rest)
}

/// Host, port and sockets of `host`, `host:port` and `host:port?rx=2&tx=1`.
pub(crate) fn parts(rest: &str) -> io::Result<(String, u16, Sockets)> {
    let (place, wishes) = rest.split_once('?').unwrap_or((rest, ""));
    let place = match place.trim().trim_end_matches('/') {
        "" => USUAL_HOST,
        place => place,
    };
    let (host, port) = split(place, PORT)?;
    let mut sockets = Sockets::default();
    for wish in wishes.split('&').filter(|w| !w.is_empty()) {
        let (name, number) = wish.split_once('=').unwrap_or((wish, ""));
        let number = match number {
            "1" => 1,
            "2" => 2,
            _ => return Err(no("a Pluto has the sockets 1 and 2")),
        };
        match name {
            "rx" => sockets.receive = number,
            "tx" => sockets.send = number,
            _ => return Err(no("only rx and tx can be chosen for a Pluto")),
        }
    }
    Ok((host, port, sockets))
}

/// The sockets as they stand at the end of an address. Nothing for the usual ones.
pub(crate) fn wishes(sockets: Sockets) -> String {
    match sockets == Sockets::default() {
        true => String::new(),
        false => format!("?rx={}&tx={}", sockets.receive, sockets.send),
    }
}

fn no(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, what)
}

fn voltage(socket: u8) -> &'static str {
    if socket == 2 { "voltage1" } else { "voltage0" }
}

/// The bits of I and Q of this socket.
fn mask(socket: u8) -> u32 {
    if socket == 2 { 0b1100 } else { 0b0011 }
}

/// `[lowest step highest]`, as the driver writes what is possible.
fn range(text: &str) -> Option<(f64, f64, f64)> {
    let mut numbers = text
        .trim_matches(['[', ']', ' '])
        .split_whitespace()
        .map(|n| n.parse::<f64>());
    let range = (
        numbers.next()?.ok()?,
        numbers.next()?.ok()?,
        numbers.next()?.ok()?,
    );
    (range.0 <= range.2 && range.1 > 0.0).then_some(range)
}

/// A number, maybe with a unit behind it.
fn first_number(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}

/// What the radio says about itself.
#[derive(Clone, Debug)]
struct Board {
    model: String,
    /// The number of each device, by its name.
    devices: HashMap<String, String>,
    /// How many channels of samples it has: two for each socket.
    receives: usize,
    sends: usize,
    /// The tones that the radio can make by itself.
    tones: Vec<String>,
}

impl Board {
    fn read(xml: &str) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "this is no Pluto");
        let options = roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        };
        let xml = roxmltree::Document::parse_with_options(xml, options).map_err(|_| invalid())?;
        let mut board = Self {
            model: String::new(),
            devices: HashMap::new(),
            receives: 0,
            sends: 0,
            tones: Vec::new(),
        };
        for node in xml.descendants() {
            let is = |name| node.attribute("name") == Some(name);
            match node.tag_name().name() {
                "context-attribute" if is("hw_model") => {
                    board.model = node.attribute("value").unwrap_or_default().into();
                }
                "device" => {
                    let (Some(id), Some(name)) = (node.attribute("id"), node.attribute("name"))
                    else {
                        continue;
                    };
                    board.devices.insert(name.into(), id.into());
                    let channels = node.children().filter(|c| c.has_tag_name("channel"));
                    let buffered = channels
                        .clone()
                        .filter(|c| c.children().any(|x| x.has_tag_name("scan-element")))
                        .count();
                    match name {
                        RECEIVER => board.receives = buffered,
                        SENDER => {
                            board.sends = buffered;
                            board.tones = channels
                                .filter_map(|c| c.attribute("id"))
                                .filter(|id| id.starts_with("altvoltage"))
                                .map(Into::into)
                                .collect();
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if !board.devices.contains_key(RADIO) || board.receives < 2 {
            return Err(invalid());
        }
        Ok(board)
    }

    fn id(&self, name: &str) -> io::Result<&str> {
        let missing = || io::Error::new(io::ErrorKind::NotFound, "the radio has no transmitter");
        self.devices
            .get(name)
            .map(String::as_str)
            .ok_or_else(missing)
    }

    /// Such as `Pluto+`, or what the maker calls it.
    fn name(&self) -> String {
        let model = self.model.replace("Analog Devices ", "");
        let model = model.split(" (").next().unwrap_or_default().trim();
        match model {
            "" => "Pluto".into(),
            model => model.into(),
        }
    }
}

/// The connection for everything but samples.
struct Panel {
    client: Client,
    board: Board,
}

impl Panel {
    fn connect(host: &str, port: u16) -> io::Result<Self> {
        let mut client = Client::connect(host, port)?;
        let board = Board::read(&client.describe()?)?;
        Ok(Self { client, board })
    }

    fn get(&mut self, device: &str, part: Part, name: &str) -> io::Result<String> {
        self.client.read(self.board.id(device)?, part, name)
    }

    fn set(&mut self, device: &str, part: Part, name: &str, value: &str) -> io::Result<()> {
        self.client.write(self.board.id(device)?, part, name, value)
    }

    fn limits(&mut self, part: Part, name: &str) -> Option<(f64, f64, f64)> {
        range(&self.get(RADIO, part, name).ok()?)
    }

    fn number(&mut self, device: &str, part: Part, name: &str) -> io::Result<f64> {
        let text = self.get(device, part, name)?;
        let wrong = || io::Error::new(io::ErrorKind::InvalidData, "the radio tells no number");
        first_number(&text).ok_or_else(wrong)
    }

    /// Takes all power off the transmitter and stops the tones the radio makes by itself.
    fn silence(&mut self) -> io::Result<()> {
        if self.board.sends < 2 {
            return Ok(());
        }
        // Each of them helps, so none is left out because another one failed.
        let mut done = Ok(());
        let sockets = self.board.sends / 2;
        for socket in 1..=sockets.min(2) as u8 {
            done = done.and(self.power(socket, SILENT));
        }
        for tone in self.board.tones.clone() {
            done = done.and(self.set(SENDER, Part::Output(&tone), "scale", "0.000000"));
        }
        done.and(self.set(RADIO, TX_LO, "powerdown", "1"))
    }

    fn power(&mut self, socket: u8, db: f32) -> io::Result<()> {
        let part = Part::Output(voltage(socket));
        // In steps of a quarter.
        let db = (db.clamp(SILENT, 0.0) * 4.0).round() / 4.0;
        self.set(RADIO, part, "hardwaregain", &format!("{db:.6}"))
    }

    /// Whether the radio can leave out samples, so that slower rates than those of the chip are possible.
    fn is_slower(&mut self) -> bool {
        let known = self.get(RECEIVER, RX, "sampling_frequency_available");
        let Some(rates) = known.ok().map(|text| {
            text.split_whitespace()
                .filter_map(|n| n.parse::<f64>().ok())
                .collect::<Vec<_>>()
        }) else {
            return false;
        };
        rates.len() >= 2
    }

    /// Receiving and sending use the same rate.
    fn set_rate(&mut self, rate: u32) -> io::Result<()> {
        let slower = rate < 2_083_334;
        let chip = if slower { rate * SLOWER } else { rate };
        let same = |now: f64, wanted: u32| (now - f64::from(wanted)).abs() < 2.0;
        let sends = self.board.sends >= 2;
        let now = self.number(RADIO, RX, "sampling_frequency")?;
        let is_right = same(now, chip)
            && same(self.number(RECEIVER, RX, "sampling_frequency")?, rate)
            && (!sends || same(self.number(SENDER, TX, "sampling_frequency")?, rate));
        if !is_right {
            // The chip adjusts its transmitter to the new rate, for which that has to run, without any power.
            if sends {
                self.silence()?;
                self.set(RADIO, TX_LO, "powerdown", "0")?;
            }
            self.set(RADIO, RX, "sampling_frequency", &chip.to_string())?;
            self.set(RECEIVER, RX, "sampling_frequency", &rate.to_string())?;
            if sends {
                self.set(SENDER, TX, "sampling_frequency", &rate.to_string())?;
                self.set(RADIO, TX_LO, "powerdown", "1")?;
            }
        }
        self.set(RADIO, RX, "rf_bandwidth", &rate.to_string())
    }
}

/// Connects to `pluto://host`, `pluto://host:port` or `pluto://host:port?rx=2&tx=2`.
pub fn connect(address: &str) -> io::Result<Receiver> {
    let (host, port, sockets) = parts(without_scheme(address).unwrap_or(address))?;
    let mut panel = Panel::connect(&host, port)?;
    let one =
        "this radio has one receiver. A Pluto+ has two after they were switched on in its settings";
    if panel.board.receives < 2 * usize::from(sockets.receive) {
        return Err(no(one));
    }
    // Somebody may be sending with it, and then its transmitter is none of our business.
    let mut buffer = Client::connect(&host, port)?;
    let id = panel.board.id(RECEIVER)?.to_string();
    let is_sending = panel.is_sending();
    if !is_sending {
        panel.silence()?;
    }
    if panel.get(RADIO, Part::Device, "ensm_mode")? != "fdd" {
        panel.set(RADIO, Part::Device, "ensm_mode", "fdd")?;
    }
    let channel = Part::Input(voltage(sockets.receive));
    let gains = panel.limits(channel, "hardwaregain_available");
    // The highest gains are only there on low frequencies. Too high ones are lowered later.
    let highest = gains.map_or(71.0, |g| g.2).clamp(1.0, 80.0) as i32;
    let gains: Vec<i32> = (0..=highest).map(|db| db * 10).collect();
    let reach = panel.limits(RX_LO, "frequency_available");
    let slower = panel.is_slower();
    let rates = RATES
        .into_iter()
        .filter(|rate| slower || *rate > 2_083_333)
        .map(|rate| Rate {
            rate,
            width: (f64::from(rate) * CLEAN) as u32,
        })
        .collect();
    let info = ReceiverInfo {
        name: panel.board.name(),
        gain_count: gains.len(),
        gains,
        range: reach.map_or((325e6, 3.8e9), |r| (r.0, r.2)),
        fixed: None,
        bypass: false,
        gain_is_fixed: false,
        rates,
        is_shared: false,
    };
    buffer.open(&id, RECEIVED, mask(sockets.receive), RECEIVED_WAITING)?;
    let handle = buffer.handle()?;
    let changes = Arc::new(AtomicU32::new(0));
    let transmitter = (panel.board.sends >= 2 * usize::from(sockets.send)).then(|| {
        let range = panel.limits(TX_LO, "frequency_available");
        PlutoTransmitter {
            host,
            port,
            socket: sockets.send,
            info: SendInfo {
                name: panel.board.name(),
                range: range.map_or((325e6, 3.8e9), |r| (r.0, r.2)),
                power: (SILENT, 0.0),
                duplex: true,
            },
            changes: changes.clone(),
        }
    });
    Ok(Receiver {
        info,
        stream: Box::new(PlutoStream {
            client: buffer,
            device: id,
            bytes: vec![0; RECEIVED * 4],
        }),
        control: Box::new(PlutoControl {
            panel,
            buffer: handle,
            channel: voltage(sockets.receive),
            rate: 0,
            transmitter,
            changes,
        }),
    })
}

impl Panel {
    /// Whether some program has the transmitter on at the moment.
    fn is_sending(&mut self) -> bool {
        let off = |text: String| first_number(&text) == Some(1.0);
        let Ok(is_off) = self.get(RADIO, TX_LO, "powerdown").map(off) else {
            return false;
        };
        if is_off || self.board.sends < 2 {
            return false;
        }
        // After it was switched on, the carrier is on too, but nobody has opened the buffer. Only one can.
        let Ok(id) = self.board.id(SENDER).map(str::to_string) else {
            return false;
        };
        match self.client.open(&id, 1024, mask(1), SENT_WAITING) {
            Ok(()) => {
                let _ = self.client.close(&id);
                false
            }
            Err(e) => e.kind() == io::ErrorKind::ResourceBusy,
        }
    }
}

struct PlutoStream {
    client: Client,
    device: String,
    bytes: Vec<u8>,
}

impl SampleStream for PlutoStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        self.client.read_buffer(&self.device, &mut self.bytes)?;
        let value = |b: &[u8]| f32::from(i16::from_le_bytes([b[0], b[1]])) / 2048.0;
        samples.clear();
        samples.extend(
            self.bytes
                .chunks_exact(4)
                .map(|iq| Complex32::new(value(&iq[..2]), value(&iq[2..]))),
        );
        Ok(())
    }
}

struct PlutoControl {
    panel: Panel,
    buffer: TcpStream,
    channel: &'static str,
    rate: u32,
    transmitter: Option<PlutoTransmitter>,
    /// Counts how often the sample rate was changed.
    changes: Arc<AtomicU32>,
}

impl PlutoControl {
    /// A value that cannot be set is no reason to give the connection up, unless that is gone.
    fn end_if_gone(&self, result: io::Result<()>) -> io::Result<()> {
        if result.is_err() {
            let _ = self.buffer.shutdown(Shutdown::Both);
        }
        result
    }
}

impl Control for PlutoControl {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let result = self.panel.set(RADIO, RX_LO, "frequency", &hz.to_string());
        match result {
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => Err(e),
            result => self.end_if_gone(result),
        }
    }

    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()> {
        if self.rate != rate {
            self.changes.fetch_add(1, Relaxed);
            self.rate = rate;
        }
        let result = self.panel.set_rate(rate);
        self.end_if_gone(result)
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        let channel = Part::Input(self.channel);
        let result = match gain {
            Gain::Auto => self
                .panel
                .set(RADIO, channel, "gain_control_mode", "slow_attack"),
            Gain::Step(step) => {
                // What is possible depends on the frequency.
                let limits = self.panel.limits(channel, "hardwaregain_available");
                let most = limits.map_or(62.0, |l| l.2);
                let db = (step as f64).min(most);
                self.panel
                    .set(RADIO, channel, "gain_control_mode", "manual")
                    .and_then(|()| {
                        self.panel
                            .set(RADIO, channel, "hardwaregain", &format!("{db:.6}"))
                    })
            }
        };
        self.end_if_gone(result)
    }

    fn close(&mut self) {
        let _ = self.buffer.shutdown(Shutdown::Both);
    }

    fn transmitter(&self) -> Option<Arc<dyn Transmitter>> {
        let transmitter = self.transmitter.clone()?;
        Some(Arc::new(transmitter))
    }
}

#[derive(Clone)]
struct PlutoTransmitter {
    host: String,
    port: u16,
    socket: u8,
    info: SendInfo,
    changes: Arc<AtomicU32>,
}

impl Transmitter for PlutoTransmitter {
    fn info(&self) -> SendInfo {
        self.info.clone()
    }

    fn open(&self, carrier: Carrier) -> io::Result<Box<dyn Sending>> {
        let (low, high) = self.info.range;
        if !(low..=high).contains(&carrier.frequency) {
            return Err(no("this radio cannot send on this frequency"));
        }
        let changes = self.changes.load(Relaxed);
        let mut panel = Panel::connect(&self.host, self.port)?;
        let rate = panel.number(SENDER, TX, "sampling_frequency")?.round() as u32;
        if !RATES.contains(&rate) {
            return Err(io::Error::other(
                "the sample rate of the radio was changed by another program",
            ));
        }
        let device = panel.board.id(SENDER)?.to_string();
        let mut buffer = Client::connect(&self.host, self.port)?;
        let block = (rate / SENT_PARTS) as usize;
        // Only one program at a time gets it, so this comes before anything is changed.
        buffer.open(&device, block, mask(self.socket), SENT_WAITING)?;
        // It is silenced now, and must not be once more while it sends.
        left_on().retain(|radio| *radio != (self.host.clone(), self.port));
        let mut sending = PlutoSending {
            host: self.host.clone(),
            port: self.port,
            panel,
            buffer,
            device,
            socket: self.socket,
            rate,
            block,
            frequency: carrier.frequency,
            power: carrier.power_db,
            waiting: Vec::with_capacity(block * 4),
            changes: (self.changes.clone(), changes),
            looked: Instant::now(),
            is_on: false,
        };
        sending.begin()?;
        Ok(Box::new(sending))
    }
}

/// Host and port of radios that could not be reached when they had to be switched off.
static LEFT_ON: Mutex<Vec<(String, u16)>> = Mutex::new(Vec::new());

fn left_on() -> MutexGuard<'static, Vec<(String, u16)>> {
    LEFT_ON.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Switches a radio off as soon as it can be reached again, unless it is used to send before that.
fn silence_later(host: String, port: u16) {
    let radio = (host, port);
    {
        let mut all = left_on();
        if all.contains(&radio) {
            return;
        }
        all.push(radio.clone());
    }
    let again = radio.clone();
    let work = move || {
        let began = Instant::now();
        while began.elapsed() < GIVE_UP {
            std::thread::sleep(AGAIN);
            let panel = Panel::connect(&radio.0, radio.1);
            let mut all = left_on();
            if !all.contains(&radio) {
                return;
            }
            if panel.is_ok_and(|mut panel| panel.silence().is_ok()) {
                all.retain(|other| *other != radio);
                return;
            }
        }
        left_on().retain(|other| *other != radio);
    };
    let thread = std::thread::Builder::new().name("pluto-off".into());
    if thread.spawn(work).is_err() {
        left_on().retain(|other| *other != again);
    }
}

struct PlutoSending {
    host: String,
    port: u16,
    panel: Panel,
    buffer: Client,
    device: String,
    socket: u8,
    rate: u32,
    /// Samples in a buffer.
    block: usize,
    frequency: f64,
    power: f32,
    waiting: Vec<u8>,
    changes: (Arc<AtomicU32>, u32),
    looked: Instant,
    is_on: bool,
}

impl PlutoSending {
    /// The carrier is moved and the chip adjusts itself before there is any power.
    fn begin(&mut self) -> io::Result<()> {
        // From here on it has to be switched off again, also after an error.
        self.is_on = true;
        self.panel.silence()?;
        self.panel.set(RADIO, TX_LO, "powerdown", "0")?;
        let width = SENT_WIDTH.to_string();
        self.panel.set(RADIO, TX, "rf_bandwidth", &width)?;
        self.set_frequency(self.frequency)?;
        // Nothing of what an earlier program left goes out.
        let nothing = vec![0; self.block * 4];
        self.buffer.write_buffer(&self.device, &nothing)?;
        self.set_power(self.power)
    }

    /// The rate belongs to the receiver as well.
    fn check(&mut self) -> io::Result<()> {
        let changed = "the sample rate of the radio was changed, so sending has stopped";
        if self.changes.0.load(Relaxed) != self.changes.1 {
            return Err(io::Error::other(changed));
        }
        if self.looked.elapsed() < LOOK {
            return Ok(());
        }
        self.looked = Instant::now();
        let rate = self.panel.number(SENDER, TX, "sampling_frequency")?;
        match (rate - f64::from(self.rate)).abs() < 2.0 {
            true => Ok(()),
            false => Err(io::Error::other(changed)),
        }
    }
}

impl Sending for PlutoSending {
    fn rate(&self) -> u32 {
        self.rate
    }

    fn frequency(&self) -> f64 {
        self.frequency
    }

    fn write(&mut self, samples: &[Complex32]) -> io::Result<()> {
        for x in samples {
            for value in [x.re, x.im] {
                let value = (value.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
                // The converter has twelve bits, at the upper end.
                self.waiting.extend((value & !0xf).to_le_bytes());
            }
        }
        let size = self.block * 4;
        while self.waiting.len() >= size {
            self.check()?;
            let rest = self.waiting.split_off(size);
            self.buffer.write_buffer(&self.device, &self.waiting)?;
            self.waiting = rest;
        }
        Ok(())
    }

    fn set_frequency(&mut self, hz: f64) -> io::Result<()> {
        let panel = &mut self.panel;
        panel.set(RADIO, TX_LO, "frequency", &format!("{hz:.0}"))?;
        // It has steps of a few Hz and tells where it is.
        self.frequency = panel.number(RADIO, TX_LO, "frequency")?;
        Ok(())
    }

    fn set_power(&mut self, db: f32) -> io::Result<()> {
        self.power = db;
        self.panel.power(self.socket, db)
    }

    fn stop(&mut self) -> io::Result<()> {
        if !self.is_on {
            return Ok(());
        }
        self.is_on = false;
        if self.panel.silence().is_ok() {
            // Without its buffer the radio sends the tones instead, which are off.
            let _ = self.buffer.close(&self.device);
            return Ok(());
        }
        // What was set stays in the radio when the network breaks, so it would go on with its carrier.
        let silenced = Panel::connect(&self.host, self.port).and_then(|mut panel| panel.silence());
        if silenced.is_err() {
            silence_later(self.host.clone(), self.port);
        }
        silenced
    }
}

impl Drop for PlutoSending {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::made_up::{MadeUp, Setup};
    use super::*;

    const POWER: &str = "ad9361-phy OUTPUT voltage0 hardwaregain";
    const CARRIER_OFF: &str = "ad9361-phy OUTPUT altvoltage1 powerdown";

    fn tone(count: usize) -> Vec<Complex32> {
        vec![Complex32::new(0.5, 0.0); count]
    }

    fn start(setup: Setup) -> (MadeUp, Receiver) {
        let radio = MadeUp::start(setup).unwrap();
        let mut receiver = connect(&radio.address()).unwrap();
        receiver.control.set_sample_rate(960_000).unwrap();
        (radio, receiver)
    }

    fn open(receiver: &Receiver, frequency: f64) -> io::Result<Box<dyn Sending>> {
        let transmitter = receiver.control.transmitter().unwrap();
        transmitter.open(Carrier {
            frequency,
            power_db: -10.0,
        })
    }

    #[test]
    fn receives() {
        let sky = |rate, center: f64, count| {
            assert_eq!((rate, center), (960_000, 739.6e6));
            vec![Complex32::new(0.25, -0.5); count]
        };
        let radio = MadeUp::start(Setup {
            sky: Some(Box::new(sky)),
            ..Default::default()
        });
        let radio = radio.unwrap();
        let mut receiver = connect(&radio.address()).unwrap();
        assert_eq!(receiver.info.name, "PlutoSDR Rev.C");
        assert_eq!(receiver.info.range, (70e6, 6e9));
        assert_eq!(receiver.info.gains.len(), 72);
        assert_eq!(receiver.info.rates[0].rate, 960_000);
        receiver.control.set_sample_rate(960_000).unwrap();
        receiver.control.set_frequency(739_600_000).unwrap();
        receiver.control.set_gain(Gain::Step(40)).unwrap();
        let chip = "ad9361-phy INPUT voltage0";
        let is = |name: &str, value: &str| {
            assert_eq!(radio.value(name).as_deref(), Some(value), "{name}");
        };
        is(&format!("{chip} sampling_frequency"), "7680000");
        is(&format!("{chip} hardwaregain"), "40.000000 dB");
        is(&format!("{chip} gain_control_mode"), "manual");
        let mut samples = Vec::new();
        receiver.stream.read(&mut samples).unwrap();
        assert_eq!(samples.len(), RECEIVED);
        assert_eq!(samples[7], Complex32::new(0.25, -0.5));
        receiver.control.set_sample_rate(2_400_000).unwrap();
        is(&format!("{chip} sampling_frequency"), "2400000");
        is("cf-ad9361-lpc INPUT voltage0 sampling_frequency", "2400000");
        receiver.control.close();
        assert!(receiver.stream.read(&mut samples).is_err());
    }

    #[test]
    fn is_silent_until_it_sends_and_afterwards() {
        let (radio, receiver) = start(Setup::default());
        assert!(radio.is_silent(), "a real one starts with a carrier");
        let tones = "cf-ad9361-dds-core-lpc OUTPUT altvoltage3 scale";
        assert_eq!(radio.value(tones).as_deref(), Some("0.000000"));
        radio.take_commands();
        let mut sending = open(&receiver, 2_400_250_001.0).unwrap();
        assert_eq!(sending.rate(), 960_000);
        assert_eq!(sending.frequency(), 2_400_250_000.0, "where it really is");
        // First quiet, then on the right place, and only then loud.
        let commands = radio.take_commands();
        let at = |what: &str| commands.iter().position(|c| c.contains(what)).unwrap();
        let last = |what: &str| commands.iter().rposition(|c| c.contains(what)).unwrap();
        assert!(at("hardwaregain") < at("altvoltage1 powerdown"));
        assert!(at("altvoltage1 frequency") < at("WRITEBUF"));
        assert!(at("WRITEBUF") < last("hardwaregain"));
        assert!(radio.take_aired().iter().all(|x| x.norm() == 0.0));

        sending.write(&tone(40_000)).unwrap();
        let aired = radio.take_aired();
        let loudest = aired.iter().map(|x| x.norm()).fold(0.0, f32::max);
        assert!(
            (loudest - 0.5 * 10f32.powf(-0.5)).abs() < 0.001,
            "{loudest}"
        );
        sending.set_power(-20.1).unwrap();
        assert_eq!(radio.value(POWER).as_deref(), Some("-20.000000 dB"));
        drop(sending);
        assert!(radio.is_silent());
        assert_eq!(radio.value(CARRIER_OFF).as_deref(), Some("1"));
        // And again.
        assert!(open(&receiver, 2_400_250_000.0).is_ok());
    }

    #[test]
    fn hears_itself_while_it_sends() {
        let (_radio, mut receiver) = start(Setup {
            shift: -1_660.5e6,
            echo: 1.0,
            ..Default::default()
        });
        receiver.control.set_frequency(739_700_000).unwrap();
        let mut sending = open(&receiver, 2_400_250_000.0).unwrap();
        let thread = std::thread::spawn(move || {
            sending.write(&tone(300_000)).unwrap();
        });
        // It comes 50 kHz above the middle.
        let mut best = 0.0f32;
        let mut samples = Vec::new();
        for _ in 0..20 {
            receiver.stream.read(&mut samples).unwrap();
            let sum: Complex32 = samples
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    let turn = (i as f64 * 50e3 / 960e3).fract() * std::f64::consts::TAU;
                    x * Complex32::from_polar(1.0, -turn as f32)
                })
                .sum();
            best = best.max(sum.norm() / samples.len() as f32);
        }
        thread.join().unwrap();
        assert!((best - 0.158).abs() < 0.01, "{best}");
    }

    #[test]
    fn one_at_a_time_and_only_with_the_right_rate() {
        let (radio, mut receiver) = start(Setup::default());
        let mut sending = open(&receiver, 435e6).unwrap();
        let error = open(&receiver, 435e6).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::ResourceBusy);
        // Somebody else who only listens leaves the transmitter alone.
        let other = connect(&radio.address()).unwrap();
        assert!(!radio.is_silent());
        drop(other);
        receiver.control.set_sample_rate(2_400_000).unwrap();
        assert!(radio.is_silent(), "it would be too wide");
        assert!(sending.write(&tone(40_000)).is_err());
        drop(sending);
        assert!(open(&receiver, 7e9).is_err());
        assert_eq!(open(&receiver, 435e6).unwrap().rate(), 2_400_000);
    }

    #[track_caller]
    fn becomes_silent(radio: &MadeUp) {
        let limit = Instant::now() + Duration::from_secs(20);
        while !radio.is_silent() {
            assert!(Instant::now() < limit, "it is still sending");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn is_switched_off_after_the_network_broke() {
        let (radio, receiver) = start(Setup::default());
        let mut sending = open(&receiver, 435e6).unwrap();
        sending.write(&tone(40_000)).unwrap();
        radio.break_line();
        assert!(sending.write(&tone(40_000)).is_err());
        assert!(sending.stop().is_err(), "nobody can know that it is off");
        drop(sending);
        assert!(!radio.is_silent());
        radio.mend_line();
        becomes_silent(&radio);
        // A short break is over before somebody has to be told.
        let mut sending = open(&receiver, 435e6).unwrap();
        radio.break_line();
        radio.mend_line();
        assert!(sending.write(&tone(40_000)).is_err());
        assert!(sending.stop().is_ok());
        assert!(radio.is_silent());
    }

    #[test]
    fn has_two_sockets_if_there_are_two() {
        let (radio, _receiver) = start(Setup::default());
        assert!(connect(&format!("{}?rx=2", radio.address())).is_err());
        let radio = MadeUp::start(Setup {
            sockets: 2,
            ..Default::default()
        });
        let radio = radio.unwrap();
        let mut receiver = connect(&format!("{}?rx=2&tx=2", radio.address())).unwrap();
        receiver.control.set_sample_rate(1_920_000).unwrap();
        let sending = open(&receiver, 435e6).unwrap();
        let commands = radio.take_commands();
        assert!(
            commands
                .iter()
                .any(|c| c == "OPEN iio:device3 16384 0000000c")
        );
        assert!(
            commands
                .iter()
                .any(|c| c == "OPEN iio:device2 38400 0000000c")
        );
        let other = radio.value(POWER).unwrap();
        assert_eq!(other, "-89.750000 dB", "the other socket stays off");
        drop(sending);
    }

    #[test]
    fn understands_what_the_radio_says() {
        assert_eq!(range("[-89.75 0.25 0.0]"), Some((-89.75, 0.25, 0.0)));
        assert_eq!(range("A_BALANCED B"), None);
        assert_eq!(first_number("71.000000 dB"), Some(71.0));
        assert!(Board::read("<context/>").is_err() && Board::read("HTTP").is_err());
        for wrong in ["host?rx=3", "host?gain=1", "host:port", "a b"] {
            assert!(parts(wrong).is_err(), "{wrong}");
        }
        assert_eq!(
            parts("").unwrap(),
            (USUAL_HOST.into(), PORT, Sockets::default())
        );
    }
}
