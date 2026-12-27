// SPDX-License-Identifier: MPL-2.0

//! Reads text and packets beside what is heard. The part of the band around the receiver is cut out here, and read in a
//! thread of its own so that it does not disturb the sound.

use std::f64::consts::TAU;
use std::sync::mpsc::{Receiver as Inbox, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use perfect_sdr_dsp::digital::{Band, Mode, Reading, Receiver, Station};
use perfect_sdr_dsp::packet::{self, Packet, Report, Way};
use perfect_sdr_dsp::{AUDIO_RATE, CHANNEL_RATE, Complex32, DecimatingFir, lowpass_taps};

use crate::lock;

/// Blocks that may wait, a few seconds.
const WAITING: usize = 256;
/// Letters that are kept from stations that were read before.
const KEPT: usize = 20_000;
/// Packets that are kept.
const PACKETS: usize = 500;

/// What is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Work {
    /// One signal.
    Text(Mode),
    /// All signals of a mode in the 40 kHz around the receiver.
    Band(Mode),
    Packets(Way),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Digital {
    pub work: Work,
    /// Where the middle of the signal is, in Hz from the frequency of the receiver.
    pub offset: f64,
    /// The station sends on the other sideband than usual.
    pub is_reversed: bool,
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
}

enum Order {
    Plan(Digital),
    /// A part of the band and the frequency of its middle.
    Samples(Vec<Complex32>, f64),
    /// What follows is something else.
    End,
    Clear,
}

/// Cuts the 48 kHz around a frequency out of the band.
struct Channel {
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
    fn new(rate: u32) -> Self {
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

    fn process(&mut self, samples: &[Complex32], hz: f64) -> Vec<Complex32> {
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
    channel: Option<Channel>,
}

impl Reader {
    pub fn start(plan: Digital, shared: Arc<Mutex<DigitalReading>>) -> Self {
        let (orders, inbox) = sync_channel(WAITING);
        std::thread::Builder::new()
            .name("sdr-digital".into())
            .spawn(move || run(plan, &inbox, &shared))
            .expect("thread");
        Self {
            orders,
            plan,
            channel: None,
        }
    }

    /// An interface may send the same all the time.
    pub fn set(&mut self, plan: Digital) {
        if self.plan != plan {
            self.plan = plan;
            _ = self.orders.send(Order::Plan(plan));
        }
    }

    pub fn end(&self) {
        _ = self.orders.send(Order::End);
    }

    pub fn clear(&self) {
        _ = self.orders.send(Order::Clear);
    }

    /// Takes what the radio receives around `center`, while the receiver is at `frequency`.
    pub fn give(&mut self, samples: &[Complex32], rate: u32, center: f64, frequency: f64) {
        let channel = self.channel.take().filter(|c| c.rate == rate);
        let mut channel = channel.unwrap_or_else(|| Channel::new(rate));
        let part = channel.process(samples, frequency - center);
        self.channel = Some(channel);
        // A missing letter is better than a gap in the sound.
        _ = self.orders.try_send(Order::Samples(part, frequency));
    }
}

enum Machine {
    Text(Box<Receiver>),
    Band(Box<Band>),
    Packets(Box<packet::Reader>),
}

impl Machine {
    fn new(plan: Digital) -> Self {
        match plan.work {
            Work::Text(mode) => {
                let receiver = Receiver::new(mode, plan.offset, plan.is_reversed);
                Machine::Text(Box::new(receiver))
            }
            Work::Band(mode) => Machine::Band(Box::new(Band::new(mode, plan.is_reversed))),
            Work::Packets(way) => Machine::Packets(Box::new(packet::Reader::new(way, plan.offset))),
        }
    }
}

struct Desk<'a> {
    plan: Digital,
    machine: Machine,
    /// The place where the machine looks for the signal, in Hz as on a dial, and the middle of the band.
    place: Option<(f64, f64)>,
    /// The text of the stations before.
    before: String,
    next: u64,
    shared: &'a Mutex<DigitalReading>,
}

impl Desk<'_> {
    /// What comes now is another signal.
    fn restart(&mut self) {
        if let Machine::Text(receiver) = &self.machine {
            self.before.push_str(&receiver.reading().text);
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
        self.place = None;
    }

    fn plan(&mut self, plan: Digital) {
        let old = std::mem::replace(&mut self.plan, plan);
        let is_same = Digital {
            offset: plan.offset,
            ..old
        } == plan;
        if !is_same {
            self.restart();
        }
    }

    /// Follows the dial.
    fn move_to(&mut self, frequency: f64) {
        let place = frequency + self.plan.offset;
        let Some((old, middle)) = self.place else {
            if !matches!(self.machine, Machine::Text(_)) {
                self.place = Some((place, frequency));
                return;
            }
            self.machine = Machine::new(self.plan);
            self.place = Some((place, frequency));
            return;
        };
        if (place, frequency) == (old, middle) {
            return;
        }
        match &mut self.machine {
            // The packets of all stations nearby belong together.
            Machine::Packets(reader) => reader.move_to(self.plan.offset),
            Machine::Band(band) => band.move_by(middle - frequency),
            Machine::Text(receiver) => {
                // A little further it is still the same signal, which is found beside the place.
                if (place - old).abs() < (receiver.mode().width() / 2.0).max(30.0) {
                    receiver.move_to(old - frequency);
                    self.place = Some((old, frequency));
                    return;
                }
                self.restart();
            }
        }
        self.place = Some((place, frequency));
    }

    fn samples(&mut self, samples: &[Complex32], frequency: f64) {
        self.move_to(frequency);
        match &mut self.machine {
            Machine::Text(receiver) => receiver.process(samples),
            Machine::Band(band) => band.process(samples),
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
        match &self.machine {
            Machine::Text(receiver) => {
                let reading = receiver.reading();
                let found = reading.found.map(|hz| hz + frequency);
                shown.text = Reading {
                    text: self.before.clone() + &reading.text,
                    found,
                    ..reading.clone()
                };
            }
            Machine::Band(band) => {
                shown.stations = band.stations();
                shown.stations.iter_mut().for_each(|s| s.hz += frequency);
            }
            Machine::Packets(_) => {}
        }
    }

    fn clear(&mut self) {
        self.before.clear();
        match &mut self.machine {
            Machine::Text(receiver) => receiver.clear(),
            Machine::Band(_) => self.machine = Machine::new(self.plan),
            Machine::Packets(_) => {}
        }
        let mut shown = lock(self.shared);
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
    let mut desk = Desk {
        plan,
        machine: Machine::new(plan),
        place: None,
        before,
        next,
        shared,
    };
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
        Digital {
            work,
            offset,
            is_reversed: false,
        }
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
            .map(|block| Order::Samples(block.to_vec(), dial))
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
}
