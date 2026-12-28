// SPDX-License-Identifier: MPL-2.0

//! Reads text and packets beside what is heard. The part of the band around the receiver is cut out here, and read in a
//! thread of its own so that it does not disturb the sound.

use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::sync::mpsc::{Receiver as Inbox, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::SystemTime;

use perfect_sdr_dsp::digital::{Band, Mode, Places, Reading, Receiver, Station, rsid};
use perfect_sdr_dsp::morse::{Ear, MorseBand, Wish};
use perfect_sdr_dsp::packet::{self, Packet, Report, Way};
use perfect_sdr_dsp::{AUDIO_RATE, CHANNEL_RATE, Complex32, DecimatingFir, lowpass_taps};

use crate::closeup::{self, CloseUp};
use crate::history::Past;
use crate::lock;

/// Blocks that may wait, a few seconds.
const WAITING: usize = 256;
/// Letters that are kept from stations that were read before.
const KEPT: usize = 20_000;
/// Packets that are kept.
const PACKETS: usize = 500;
/// The same for stations that named their mode.
const ANNOUNCED: usize = 20;
/// How wide a station with Morse code is taken to be.
const MORSE_WIDTH: f64 = 50.0;
/// How far beside its place a station with Morse code is read if it is not followed.
const MORSE_HELD: f32 = 25.0;

/// Two places closer than this in Hz are the same signal.
const SAME: f64 = 20.0;

/// What is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Work {
    /// One signal.
    Text(Mode),
    /// All signals of a mode in the 40 kHz around the receiver.
    Band(Mode),
    Packets(Way),
    /// Morse code of the station at the offset, whatever the receiver is set to.
    Morse,
    /// All stations in the 40 kHz around the receiver that send Morse code.
    MorseBand,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Digital {
    pub work: Work,
    /// Where the middle of the signal is, in Hz from the frequency of the receiver.
    pub offset: f64,
    /// The station sends on the other sideband than usual.
    pub is_reversed: bool,
    /// Finds a signal that lies a little beside and stays with it when it drifts. Otherwise only the offset is read.
    pub follows: bool,
    /// How clear a signal has to be before its text is written, 0 to 1. At 0 everything is written, noise too.
    pub squelch: f32,
    /// Reads Morse code of this speed only, in words per minute. `None` finds it out.
    pub speed: Option<f32>,
}

impl Digital {
    pub fn new(work: Work, offset: f64) -> Self {
        Self {
            work,
            offset,
            is_reversed: false,
            follows: true,
            squelch: 0.5,
            speed: None,
        }
    }
}

/// A station said in which mode it is about to send.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Announced {
    /// Grows with every one of them.
    pub number: u64,
    pub mode: Mode,
    pub hz: f64,
    pub time: SystemTime,
}

/// What was found when a part of the past was read once more.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Again {
    /// Seconds of the past that are read. Zero if nothing was kept.
    pub seconds: f32,
    /// How much of it is done, 0 to 1.
    pub done: f32,
    pub text: String,
}

/// A packet and the report in it.
#[derive(Clone, Debug, PartialEq)]
pub struct HeardPacket {
    /// Grows with every packet.
    pub number: u64,
    pub time: SystemTime,
    pub frequency: f64,
    pub packet: Packet,
    pub report: Option<Report>,
}

/// Everything that was read. All frequencies are in Hz as on a dial.
#[derive(Clone, Debug, Default)]
pub struct DigitalReading {
    /// What was read from a single signal.
    pub text: Reading,
    /// All signals of the band, the lowest first.
    pub stations: Vec<Station>,
    /// The newest at the end.
    pub packets: Arc<Vec<HeardPacket>>,
    /// Where something is sent that can be of the chosen mode, the lowest first, also if it is not read.
    pub signals: Vec<f64>,
    /// What stations in the 40 kHz around the receiver said about their mode, the newest at the end.
    pub announced: Vec<Announced>,
    /// The past, if [`crate::Engine::read_again`] was asked for it.
    pub again: Option<Again>,
}

impl DigitalReading {
    /// The next signal above this frequency, or below it.
    pub fn signal_beside(&self, hz: f64, is_up: bool) -> Option<f64> {
        // The one that is read already is not the next one.
        let is_near = |s: &&f64| (**s - hz).abs() < SAME;
        let signals = self.signals.iter().filter(|s| !is_near(s));
        match is_up {
            true => signals.filter(|s| **s > hz).copied().next(),
            false => signals.filter(|s| **s < hz).copied().last(),
        }
    }
}

enum Order {
    Plan(Digital),
    /// A part of the band and the frequency of its middle.
    Samples(Arc<[Complex32]>, f64),
    /// What follows is something else.
    End,
    Clear,
}

/// Cuts the 48 kHz around a frequency out of the band.
pub(crate) struct Channel {
    rate: u32,
    hz: f64,
    now: Complex32,
    step: Complex32,
    first: DecimatingFir<Complex32>,
    second: DecimatingFir<Complex32>,
    mixed: Vec<Complex32>,
    slim: Vec<Complex32>,
}

impl Channel {
    pub fn new(rate: u32) -> Self {
        let wide = CHANNEL_RATE as f32;
        Self {
            rate,
            hz: 0.0,
            now: Complex32::new(1.0, 0.0),
            step: Complex32::new(1.0, 0.0),
            first: DecimatingFir::new(
                lowpass_taps(rate as f32, wide / 2.0, 160_000.0),
                (rate / CHANNEL_RATE).max(1) as usize,
            ),
            second: DecimatingFir::new(
                lowpass_taps(wide, 24_000.0, 7_000.0),
                (CHANNEL_RATE / AUDIO_RATE) as usize,
            ),
            mixed: Vec::new(),
            slim: Vec::new(),
        }
    }

    pub fn process(&mut self, samples: &[Complex32], hz: f64) -> Vec<Complex32> {
        if self.hz != hz {
            let step = -TAU * hz / f64::from(self.rate);
            self.step = Complex32::new(step.cos() as f32, step.sin() as f32);
            self.hz = hz;
        }
        self.mixed.clear();
        for x in samples {
            self.mixed.push(x * self.now);
            self.now *= self.step;
        }
        self.now /= self.now.norm();
        self.slim.clear();
        self.first.process(&self.mixed, &mut self.slim);
        let mut channel = Vec::with_capacity(self.slim.len() / 5 + 1);
        self.second.process(&self.slim, &mut channel);
        channel
    }
}

/// Runs until dropped.
pub(crate) struct Reader {
    orders: SyncSender<Order>,
    plan: Digital,
    /// What reads the past goes on as long as this is there.
    again: Option<Arc<()>>,
}

impl Reader {
    fn start(plan: Digital, shared: Arc<Mutex<DigitalReading>>) -> Self {
        let (orders, inbox) = sync_channel(WAITING);
        std::thread::Builder::new()
            .name("sdr-digital".into())
            .spawn(move || run(plan, &inbox, &shared))
            .expect("thread");
        Self {
            orders,
            plan,
            again: None,
        }
    }

    /// An interface may send the same all the time.
    fn set(&mut self, plan: Digital) {
        if self.plan != plan {
            self.plan = plan;
            _ = self.orders.send(Order::Plan(plan));
        }
    }

    fn end(&self) {
        _ = self.orders.send(Order::End);
    }

    fn clear(&self) {
        _ = self.orders.send(Order::Clear);
    }

    fn give(&self, part: Arc<[Complex32]>, frequency: f64) {
        // A missing letter is better than a gap in the sound.
        _ = self.orders.try_send(Order::Samples(part, frequency));
    }
}

/// What every reader has found, by its id. It stays after the end of a reader until it is cleared.
#[derive(Default)]
pub(crate) struct Found {
    readings: Mutex<BTreeMap<u64, Arc<Mutex<DigitalReading>>>>,
    announced: Arc<Mutex<Vec<Announced>>>,
    /// The fine waterfall of the same part of the band.
    pub rows: closeup::Rows,
}

impl Found {
    fn of(&self, id: u64) -> Arc<Mutex<DigitalReading>> {
        lock(&self.readings).entry(id).or_default().clone()
    }

    pub fn reading(&self, id: u64) -> DigitalReading {
        let reading = lock(&self.readings).get(&id).cloned();
        let mut reading = reading.map_or_else(DigitalReading::default, |r| lock(&r).clone());
        reading.announced.clone_from(&lock(&self.announced));
        reading
    }
}

/// Listens for stations that name their mode with RSID, once for all readers. Runs until dropped.
struct Listener {
    parts: SyncSender<(Arc<[Complex32]>, f64)>,
}

impl Listener {
    fn start(announced: Arc<Mutex<Vec<Announced>>>) -> Self {
        let (parts, inbox) = sync_channel(WAITING);
        std::thread::Builder::new()
            .name("sdr-rsid".into())
            .spawn(move || listen(&inbox, &announced))
            .expect("thread");
        Self { parts }
    }
}

fn listen(inbox: &Inbox<(Arc<[Complex32]>, f64)>, announced: &Mutex<Vec<Announced>>) {
    let mut detector = rsid::Detector::new();
    let mut dial = None;
    for (part, frequency) in inbox {
        if dial.replace(frequency) != Some(frequency) {
            detector.reset();
        }
        for found in detector.process(&part) {
            let mut all = lock(announced);
            let number = all.last().map_or(0, |a| a.number + 1);
            all.push(Announced {
                number,
                mode: found.mode,
                hz: frequency + found.hz,
                time: SystemTime::now(),
            });
            let old = all.len().saturating_sub(ANNOUNCED);
            all.drain(..old);
        }
    }
}

/// All readers of a radio. The part of the band around the receiver is cut out once for all of them.
pub(crate) struct Readers {
    found: Arc<Found>,
    readers: BTreeMap<u64, Reader>,
    channel: Option<Channel>,
    close: CloseUp,
    listener: Option<Listener>,
}

impl Readers {
    pub fn new(found: Arc<Found>) -> Self {
        Self {
            found,
            readers: BTreeMap::new(),
            channel: None,
            close: CloseUp::new(),
            listener: None,
        }
    }

    pub fn set(&mut self, plans: &[(u64, Digital)]) {
        self.readers
            .retain(|id, _| plans.iter().any(|p| p.0 == *id));
        for (id, plan) in plans {
            match self.readers.get_mut(id) {
                Some(reader) => reader.set(*plan),
                None => {
                    let reader = Reader::start(*plan, self.found.of(*id));
                    self.readers.insert(*id, reader);
                }
            }
        }
        // Nobody who reads packets looks for a mode.
        let is_text = |work| !matches!(work, Work::Packets(_));
        if !plans.iter().any(|p| is_text(p.1.work)) {
            self.listener = None;
        } else if self.listener.is_none() {
            self.listener = Some(Listener::start(self.found.announced.clone()));
        }
    }

    /// Reads the past at the place of this reader, which stands at `frequency` now.
    pub fn read_again(&mut self, id: u64, past: Past, frequency: f64) {
        let Some(reader) = self.readers.get_mut(&id) else {
            return;
        };
        let goes_on = Arc::new(());
        let (plan, shared) = (reader.plan, self.found.of(id));
        let seconds = past.length().as_secs_f32();
        lock(&shared).again = Some(Again {
            seconds,
            ..Again::default()
        });
        let watched = Arc::downgrade(&goes_on);
        reader.again = Some(goes_on);
        if seconds > 0.0 {
            std::thread::Builder::new()
                .name("sdr-digital-past".into())
                .spawn(move || read_past(plan, past, frequency, &watched, &shared))
                .expect("thread");
        }
    }

    pub fn end(&self) {
        self.readers.values().for_each(Reader::end);
    }

    pub fn clear(&self, id: u64) {
        match self.readers.get(&id) {
            Some(reader) => reader.clear(),
            None => _ = lock(&self.found.readings).remove(&id),
        }
    }

    /// Takes what the radio receives around `center`, while the receiver is at `frequency`.
    pub fn give(&mut self, samples: &[Complex32], rate: u32, center: f64, frequency: f64) {
        if self.readers.is_empty() {
            return;
        }
        let channel = self.channel.take().filter(|c| c.rate == rate);
        let mut channel = channel.unwrap_or_else(|| Channel::new(rate));
        let part: Arc<[Complex32]> = channel.process(samples, frequency - center).into();
        self.channel = Some(channel);
        self.close.push(&part, frequency, &self.found.rows);
        if let Some(listener) = &self.listener {
            _ = listener.parts.try_send((part.clone(), frequency));
        }
        for reader in self.readers.values() {
            reader.give(part.clone(), frequency);
        }
    }
}

/// Reads the past as fast as this computer can, until somebody does not want it any more.
fn read_past(
    plan: Digital,
    past: Past,
    frequency: f64,
    goes_on: &Weak<()>,
    shown: &Mutex<DigitalReading>,
) {
    let own = Mutex::default();
    let mut desk = Desk::new(plan, String::new(), 0, &own);
    let mut channel: Option<Channel> = None;
    let count = past.count();
    for (i, (rate, center, samples)) in past.samples().enumerate() {
        if goes_on.strong_count() == 0 {
            return;
        }
        let place = frequency - center;
        // The radio was somewhere else then.
        if place.abs() < f64::from(rate) / 2.0 {
            let old = channel.take().filter(|c| c.rate == rate);
            let mut now = old.unwrap_or_else(|| Channel::new(rate));
            desk.samples(&now.process(&samples, place), frequency);
            channel = Some(now);
        }
        let text = desk.words();
        // The last part is shown when everything is finished.
        let done = (i as f32 / count as f32).min(0.99);
        if let Some(again) = &mut lock(shown).again {
            (again.done, again.text) = (done, text);
        }
    }
    if let Machine::Morse(ear) = &mut desk.machine {
        ear.finish();
    }
    let text = desk.words();
    if goes_on.strong_count() > 0
        && let Some(again) = &mut lock(shown).again
    {
        (again.done, again.text) = (1.0, text);
    }
}

enum Machine {
    Text(Box<Receiver>),
    Band(Box<Band>),
    Morse(Box<Ear>),
    MorseBand(Box<MorseBand>),
    Packets(Box<packet::Reader>),
}

impl Machine {
    fn new(plan: Digital) -> Self {
        let mut machine = match plan.work {
            Work::Text(mode) => {
                let receiver = Receiver::new(mode, plan.offset, plan.is_reversed);
                Machine::Text(Box::new(receiver))
            }
            Work::Band(mode) => Machine::Band(Box::new(Band::new(mode, plan.is_reversed))),
            Work::Morse => Machine::Morse(Box::new(Ear::new(plan.offset, wish(plan)))),
            Work::MorseBand => Machine::MorseBand(Box::new(MorseBand::new(wish(plan)))),
            Work::Packets(way) => Machine::Packets(Box::new(packet::Reader::new(way, plan.offset))),
        };
        machine.set(plan);
        machine
    }

    /// Takes over what does not need a new beginning.
    fn set(&mut self, plan: Digital) {
        match self {
            Machine::Text(receiver) => receiver.set(plan.follows, plan.squelch),
            Machine::Band(band) => band.set_squelch(plan.squelch),
            Machine::Morse(ear) => ear.set(wish(plan)),
            Machine::MorseBand(band) => band.set(wish(plan)),
            Machine::Packets(_) => {}
        }
    }

    /// What was read from a single signal.
    fn reading(&self) -> Option<Reading> {
        match self {
            Machine::Text(receiver) => Some(receiver.reading().clone()),
            Machine::Morse(ear) => {
                let reading = ear.reading();
                Some(Reading {
                    text: reading.text.clone(),
                    quality: ear.quality(),
                    is_locked: reading.beside.is_some(),
                    found: ear.found(),
                    snr: reading.snr,
                    speed: reading.speed,
                    ..Reading::default()
                })
            }
            _ => None,
        }
    }

    /// Within so many Hz of its place it is still the same signal.
    fn reach(&self) -> f64 {
        match self {
            Machine::Text(receiver) => (receiver.mode().width() / 2.0).max(30.0),
            _ => 30.0,
        }
    }
}

/// How Morse code is read.
fn wish(plan: Digital) -> Wish {
    let usual = Wish::default();
    Wish {
        speed: plan.speed,
        squelch: plan.squelch,
        reach: if plan.follows {
            usual.reach
        } else {
            MORSE_HELD
        },
    }
}

/// What looks for signals of the same kind around the one that is read. Readers of the whole band do that themselves.
fn places(plan: Digital) -> Option<Places> {
    match plan.work {
        Work::Text(mode) => Some(Places::new(mode)),
        Work::Morse => Some(Places::of_width(MORSE_WIDTH)),
        _ => None,
    }
}

struct Desk<'a> {
    plan: Digital,
    machine: Machine,
    places: Option<Places>,
    /// The place where the machine looks for the signal, in Hz as on a dial, and the middle of the band.
    place: Option<(f64, f64)>,
    /// The text of the stations before.
    before: String,
    next: u64,
    shared: &'a Mutex<DigitalReading>,
}

impl<'a> Desk<'a> {
    fn new(plan: Digital, before: String, next: u64, shared: &'a Mutex<DigitalReading>) -> Self {
        Self {
            plan,
            machine: Machine::new(plan),
            places: places(plan),
            place: None,
            before,
            next,
            shared,
        }
    }

    /// All that was read, in lines.
    fn words(&self) -> String {
        let shown = lock(self.shared);
        match &self.machine {
            Machine::Packets(_) => {
                let lines = shown.packets.iter().map(|p| p.packet.line());
                lines.collect::<Vec<String>>().join("\n")
            }
            Machine::Band(_) | Machine::MorseBand(_) => {
                let lines = shown.stations.iter().map(|s| s.text.trim());
                lines.collect::<Vec<&str>>().join("\n")
            }
            _ => {
                let now = self.machine.reading().unwrap_or_default().text;
                self.before.clone() + &now
            }
        }
    }

    /// What comes now is another signal.
    fn restart(&mut self) {
        if let Machine::Morse(ear) = &mut self.machine {
            ear.finish();
        }
        if let Some(reading) = self.machine.reading() {
            self.before.push_str(&reading.text);
            if !self.before.is_empty() && !self.before.ends_with('\n') {
                self.before.push('\n');
            }
            let mut from = self.before.len().saturating_sub(KEPT);
            while !self.before.is_char_boundary(from) {
                from += 1;
            }
            self.before.drain(..from);
        }
        self.machine = Machine::new(self.plan);
        self.places = places(self.plan);
        self.place = None;
    }

    fn plan(&mut self, plan: Digital) {
        let old = std::mem::replace(&mut self.plan, plan);
        if (old.work, old.is_reversed) != (plan.work, plan.is_reversed) {
            self.restart();
        } else {
            self.machine.set(plan);
        }
    }

    /// Follows the dial.
    fn move_to(&mut self, frequency: f64) {
        let place = frequency + self.plan.offset;
        let Some((old, middle)) = self.place else {
            if matches!(self.machine, Machine::Text(_) | Machine::Morse(_)) {
                self.machine = Machine::new(self.plan);
            }
            self.place = Some((place, frequency));
            return;
        };
        if (place, frequency) == (old, middle) {
            return;
        }
        if let Some(places) = self.places.as_mut().filter(|_| middle != frequency) {
            places.move_by(middle - frequency);
        }
        // A little further it is still the same signal, which is found beside the place.
        let is_near = (place - old).abs() < self.machine.reach();
        match &mut self.machine {
            // The packets of all stations nearby belong together.
            Machine::Packets(reader) => reader.move_to(self.plan.offset),
            Machine::Band(band) => band.move_by(middle - frequency),
            Machine::MorseBand(band) => band.move_by(middle - frequency),
            // Without following only the place itself counts.
            _ if !self.plan.follows && place != old => self.restart(),
            Machine::Text(receiver) if is_near => {
                receiver.move_to(old - frequency);
                self.place = Some((old, frequency));
                return;
            }
            Machine::Morse(ear) if is_near => {
                ear.move_to(old - frequency);
                self.place = Some((old, frequency));
                return;
            }
            Machine::Text(_) | Machine::Morse(_) => self.restart(),
        }
        self.place = Some((place, frequency));
    }

    fn samples(&mut self, samples: &[Complex32], frequency: f64) {
        self.move_to(frequency);
        if let Some(places) = &mut self.places {
            places.process(samples);
        }
        match &mut self.machine {
            Machine::Text(receiver) => receiver.process(samples),
            Machine::Band(band) => band.process(samples),
            Machine::Morse(ear) => ear.process(samples),
            Machine::MorseBand(band) => band.process(samples),
            Machine::Packets(reader) => {
                let new = reader.process(samples);
                if new.is_empty() {
                    return;
                }
                let mut shown = lock(self.shared);
                let packets = Arc::make_mut(&mut shown.packets);
                for packet in new {
                    let report = packet.report();
                    packets.push(HeardPacket {
                        number: self.next,
                        time: SystemTime::now(),
                        frequency: frequency + self.plan.offset,
                        packet,
                        report,
                    });
                    self.next += 1;
                }
                let old = packets.len().saturating_sub(PACKETS);
                packets.drain(..old);
                return;
            }
        }
        self.show(frequency);
    }

    fn show(&self, frequency: f64) {
        let mut shown = lock(self.shared);
        let (stations, signals) = match &self.machine {
            Machine::Band(band) => (band.stations(), band.places()),
            Machine::MorseBand(band) => (band.stations(), band.places()),
            _ => {
                if let Some(mut reading) = self.machine.reading() {
                    reading.text.insert_str(0, &self.before);
                    reading.found = reading.found.map(|hz| hz + frequency);
                    shown.text = reading;
                }
                (
                    Vec::new(),
                    self.places.as_ref().map_or_else(Vec::new, Places::seen),
                )
            }
        };
        shown.stations = stations;
        shown.stations.iter_mut().for_each(|s| s.hz += frequency);
        shown.signals = signals.iter().map(|hz| hz + frequency).collect();
    }

    fn clear(&mut self) {
        self.before.clear();
        match &mut self.machine {
            Machine::Text(receiver) => receiver.clear(),
            Machine::Morse(ear) => ear.clear(),
            Machine::Band(_) | Machine::MorseBand(_) => self.machine = Machine::new(self.plan),
            Machine::Packets(_) => {}
        }
        let mut shown = lock(self.shared);
        shown.again = None;
        shown.packets = Arc::default();
        shown.stations.clear();
        shown.text.text.clear();
        shown.text.columns.clear();
    }
}

fn run(plan: Digital, inbox: &Inbox<Order>, shared: &Mutex<DigitalReading>) {
    let (before, next) = {
        // Goes on where it was turned off.
        let mut shown = lock(shared);
        shown.stations.clear();
        let mut text = std::mem::take(&mut shown.text).text;
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        shown.text.text.clone_from(&text);
        (text, shown.packets.last().map_or(0, |p| p.number + 1))
    };
    let mut desk = Desk::new(plan, before, next, shared);
    for order in inbox {
        match order {
            Order::Plan(plan) => desk.plan(plan),
            Order::Samples(samples, frequency) => desk.samples(&samples, frequency),
            Order::End => desk.restart(),
            Order::Clear => desk.clear(),
        }
    }
}

#[cfg(test)]
mod tests {
    use perfect_sdr_dsp::{digital, packet};

    use super::*;

    const DIAL: f64 = 14_070_000.0;

    fn plan(work: Work, offset: f64) -> Digital {
        Digital::new(work, offset)
    }

    fn mode() -> Mode {
        Mode::from_label("PSK63").unwrap()
    }

    /// A signal at a frequency, received around another one.
    fn station(signal: &[Complex32], hz: f64, dial: f64) -> Vec<Order> {
        let rate = f64::from(AUDIO_RATE);
        let mut band: Vec<Complex32> = (signal.iter().enumerate())
            .map(|(i, x)| {
                let turn = TAU * ((hz - dial) * i as f64 / rate).fract();
                x * Complex32::from_polar(0.1, turn as f32)
            })
            .collect();
        band.resize(band.len() + AUDIO_RATE as usize, Complex32::default());
        // No band is quite silent.
        let mut seed = 1u32;
        for x in band.iter_mut().flat_map(|x| [&mut x.re, &mut x.im]) {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *x += 1e-3 * ((seed >> 8) as f32 / (1 << 23) as f32 - 1.0);
        }
        (band.chunks(960))
            .map(|block| Order::Samples(block.into(), dial))
            .collect()
    }

    fn text(text: &str, hz: f64, dial: f64) -> Vec<Order> {
        station(&digital::signal(mode(), text), hz, dial)
    }

    fn read(plan: Digital, orders: Vec<Order>) -> DigitalReading {
        let (sender, inbox) = sync_channel(orders.len());
        orders.into_iter().for_each(|o| sender.send(o).unwrap());
        drop(sender);
        let shared = Mutex::default();
        run(plan, &inbox, &shared);
        shared.into_inner().unwrap()
    }

    #[test]
    fn reads_beside_the_dial_and_begins_a_new_line_elsewhere() {
        let mut orders = text("CQ de Q1ABC", DIAL + 1_500.0, DIAL);
        // The dial turns a little while the station is still the same.
        orders.extend(text("CQ de Q2XYZ", DIAL + 1_500.0, DIAL + 20.0));
        orders.extend(text("CQ de Q3AAA", DIAL + 6_500.0, DIAL + 5_000.0));
        let reading = read(plan(Work::Text(mode()), 1_500.0), orders);
        let lines: Vec<&str> = reading.text.text.lines().collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("Q1ABC") && lines[0].contains("Q2XYZ"));
        assert!(lines[1].contains("Q3AAA"));
        let found = reading.text.found.unwrap();
        assert!((found - DIAL - 6_500.0).abs() < 2.0, "{found}");
    }

    #[test]
    fn lists_the_stations_of_the_band() {
        let mut orders = text("CQ de Q1ABC Q1ABC k", DIAL + 3_000.0, DIAL);
        orders.extend(text("CQ de Q1ABC Q1ABC k", DIAL + 3_000.0, DIAL + 1_000.0));
        let reading = read(plan(Work::Band(mode()), 0.0), orders);
        assert_eq!(reading.stations.len(), 1, "{:?}", reading.stations);
        let station = &reading.stations[0];
        assert!((station.hz - DIAL - 3_000.0).abs() < 3.0, "{station:?}");
        assert_eq!(station.text.matches("Q1ABC k").count(), 2);
    }

    #[test]
    fn collects_packets_until_they_are_cleared() {
        let of = |text: &str| text.parse().unwrap();
        let packet = Packet::broadcast(of("Q1ABC-9"), of("APRS"), vec![], ">on the air");
        let signal = packet::signal(Way::Afsk1200, &packet);
        let plan = plan(Work::Packets(Way::Afsk1200), 0.0);
        let mut orders = station(&signal, 144.8e6, 144.8e6);
        orders.extend(station(&signal, 144.8e6, 144.8e6));
        let reading = read(plan, orders);
        assert_eq!(reading.packets.len(), 2);
        let heard = &reading.packets[1];
        assert_eq!((heard.number, heard.frequency), (1, 144.8e6));
        assert_eq!(heard.packet, packet);
        assert_eq!(heard.report.as_ref().unwrap().text, "on the air");
        let mut orders = station(&signal, 144.8e6, 144.8e6);
        orders.push(Order::Clear);
        assert!(read(plan, orders).packets.is_empty());
    }

    #[test]
    fn another_mode_or_the_end_begins_anew_and_keeps_the_text() {
        let mut orders = text("CQ de Q1ABC", DIAL, DIAL);
        orders.push(Order::Plan(plan(Work::Band(mode()), 0.0)));
        orders.push(Order::Plan(plan(Work::Text(mode()), 0.0)));
        orders.push(Order::End);
        orders.extend(text("CQ de Q2XYZ", DIAL, DIAL));
        let reading = read(plan(Work::Text(mode()), 0.0), orders).text;
        let (first, second) = reading.text.split_once('\n').unwrap();
        assert!(first.contains("Q1ABC") && second.contains("Q2XYZ"));
        assert!(reading.is_locked || !reading.text.is_empty());
    }

    /// The part around the dial comes through as it is, and what is far away does not.
    #[test]
    fn cuts_out_the_band_around_the_dial() {
        for rate in [240_000u32, 960_000, 2_400_000] {
            for (hz, is_inside) in [(15_000.0, true), (-19_000.0, true), (40_000.0, false)] {
                let tone: Vec<Complex32> = (0..rate as usize / 10)
                    .map(|i| {
                        let turn = (60_000.0 + hz) * i as f64 / f64::from(rate);
                        Complex32::from_polar(1.0, (TAU * turn.fract()) as f32)
                    })
                    .collect();
                let out = Channel::new(rate).process(&tone, 60_000.0);
                assert!(out.len().abs_diff(4_800) < 5, "{}", out.len());
                let end = &out[out.len() / 2..];
                let level = end.iter().map(|x| x.norm()).sum::<f32>() / end.len() as f32;
                if is_inside {
                    let turn = (end[1] * end[0].conj()).arg() as f64 / TAU * 48e3;
                    assert!((turn - hz).abs() < 5.0 && (level - 1.0).abs() < 0.02);
                } else {
                    assert!(level < 0.01, "{rate} {hz} {level}");
                }
            }
        }
    }

    #[test]
    fn reads_morse_code_at_a_place_and_in_the_whole_band() {
        let key = |text: &str| -> Vec<Complex32> {
            let style = perfect_sdr_dsp::morse::Style::new(20.0);
            let keyed = perfect_sdr_dsp::morse::key_with(text, &style);
            keyed.iter().map(|x| Complex32::new(*x, 0.0)).collect()
        };
        let orders = || station(&key("CQ CQ DE Q1ABC Q1ABC K"), DIAL + 700.0, DIAL);
        let one = read(plan(Work::Morse, 700.0), orders());
        assert!(one.text.text.contains("Q1ABC"), "{:?}", one.text.text);
        assert!(one.signals.iter().any(|s| (s - DIAL - 700.0).abs() < 10.0));
        let all = read(plan(Work::MorseBand, 0.0), orders());
        assert_eq!(all.stations.len(), 1, "{:?}", all.stations);
        assert!((all.stations[0].hz - DIAL - 700.0).abs() < 10.0);
        assert!(all.stations[0].text.contains("Q1ABC"));
    }

    #[test]
    fn a_station_names_its_mode() {
        let tones = digital::rsid::sound(mode(), 1_500.0).unwrap();
        let signal: Vec<Complex32> = tones.iter().map(|x| Complex32::new(*x, 0.0)).collect();
        let (sender, inbox) = sync_channel(10_000);
        for order in station(&signal, DIAL, DIAL) {
            if let Order::Samples(part, dial) = order {
                sender.send((part, dial)).unwrap();
            }
        }
        drop(sender);
        let announced = Mutex::default();
        listen(&inbox, &announced);
        let announced = announced.into_inner().unwrap();
        let named = announced.iter().find(|a| a.hz > DIAL).unwrap();
        assert_eq!(named.mode, mode());
        assert!((named.hz - DIAL - 1_500.0).abs() < 6.0, "{named:?}");
    }

    #[test]
    fn a_strict_reader_leaves_a_signal_beside_its_place_alone() {
        let held = Digital {
            follows: false,
            ..plan(Work::Text(mode()), 1_480.0)
        };
        let reading = read(held, text("CQ de Q1ABC", DIAL + 1_500.0, DIAL));
        assert!(!reading.text.text.contains("Q1ABC"), "{:?}", reading.text);
        // It is still shown that something is there.
        assert!(!reading.signals.is_empty());
    }

    #[test]
    fn reads_the_past_once_more() {
        use crate::history::{Block, History};
        use std::time::{Duration, Instant};

        let rate = AUDIO_RATE * 5;
        let slow = digital::signal(mode(), "CQ de Q1ABC Q1ABC k");
        let samples: Vec<Complex32> = (slow.iter().flat_map(|x| [*x; 5]).enumerate())
            .map(|(i, x)| {
                let turn = (TAU * 21_500.0 * i as f64 / f64::from(rate)) as f32;
                x * Complex32::from_polar(0.3, turn)
            })
            .collect();
        let mut history = History::default();
        history.set_length(Duration::from_secs(600));
        let start = Instant::now();
        for (i, part) in samples.chunks(4_800).enumerate() {
            let time = start + Duration::from_millis(20 * i as u64);
            history.push(Block::new(time, DIAL - 20_000.0, rate, part));
        }
        let mut readers = Readers::new(Arc::default());
        readers.set(&[(7, plan(Work::Text(mode()), 1_500.0))]);
        readers.read_again(7, history.since(start), DIAL);
        for _ in 0..600 {
            let again = readers.found.reading(7).again.unwrap();
            assert!(again.seconds > 1.0);
            if again.done == 1.0 {
                assert!(again.text.contains("Q1ABC"), "{again:?}");
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{:?}", readers.found.reading(7).again);
    }
}
