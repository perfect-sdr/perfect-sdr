// SPDX-License-Identifier: MPL-2.0

//! Airspy HF+, HF+ Dual Port and HF+ Discovery on USB.
//!
//! An address is `usb:airspyhf`, the first one, or `usb:airspyhf/SERIAL`. The requests are those of the maker's own
//! library. The radio tunes in steps of 1 kHz; the rest is done here.

use std::f64::consts::TAU;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use num_complex::{Complex32, Complex64};

use crate::balance::Balance;
use crate::devices::Stick;
use crate::offers::{self, Offer, offers};
use crate::resample::Resampler;
use crate::usb::{self, BulkPipe, Found, Pipe, Wires};
use crate::{Control, Gain, Receiver, ReceiverInfo, SampleStream};

pub(crate) const KIND: &str = "airspyhf";
const NUMBERS: [(u16, u16); 1] = [(0x03eb, 0x800c)];

/// Lowest and highest frequency in Hz. Between 31 and 60 MHz it hears little.
const RANGE: (f64, f64) = (9e3, 260e6);

/// 3 ms at the highest rate.
const BLOCK_BYTES: usize = 8 * 1024;
const BLOCKS: usize = 32;
/// The radio has several ways to use the cable, and this one is for samples.
const CABLE_SETTING: u8 = 1;

/// Numbers of the requests.
const SET_MODE: u8 = 1;
const SET_FREQUENCY: u8 = 2;
const GET_RATES: u8 = 3;
const SET_RATE: u8 = 4;
const GET_MEMORY: u8 = 5;
const SET_AUTO: u8 = 10;
const SET_AUTO_THRESHOLD: u8 = 11;
const SET_ATTENUATOR: u8 = 12;
const SET_AMPLIFIER: u8 = 13;
const GET_KINDS: u8 = 14;
const GET_LIFT: u8 = 15;

const MEMORY_BYTES: u16 = 256;
/// Stands before the measured error of the clock in the memory of the radio.
const MEASURED: u32 = 0xa5ca_71b0;

/// The rate of old firmware, which does not tell it.
const USUAL_RATE: u32 = 768_000;
/// How much of its rate the radio receives well.
const GOOD_PART: f64 = 0.86;

/// The lowest frequencies the mixer can be set to, in kHz, for the two ways the radio works.
const LOWEST_AT_ZERO: u32 = 180;
const LOWEST_BESIDE: u32 = 84;
/// Where the mixer is at the frequency itself, it is set this much higher, so that its own spike is not in the middle.
const ASIDE_HZ: i64 = 5000;

/// The attenuator has eight steps of 6 dB, and the amplifier adds as much.
const ATTENUATIONS: usize = 8;
const GAIN_COUNT: usize = ATTENUATIONS + 2;

pub(crate) fn list() -> Vec<Stick> {
    usb::sticks(KIND, "Airspy HF+", found())
}

fn found() -> io::Result<Vec<Found>> {
    usb::found(&NUMBERS, |serial| {
        serial.strip_prefix("AIRSPYHF SN:").unwrap_or(serial)
    })
}

pub(crate) fn connect(serial: Option<&str>) -> io::Result<Receiver> {
    let (found, interface) = usb::open(found()?, serial, Some(CABLE_SETTING))?;
    let closed = Arc::new(AtomicBool::new(false));
    let pipe = BulkPipe::new(&interface, BLOCKS, BLOCK_BYTES, closed.clone())?;
    start(found.name("Airspy HF+"), interface, pipe, closed)
}

/// A rate of the radio.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Known {
    rate: u32,
    /// Whether the mixer stands beside the band. Then the radio does everything else by itself.
    beside: bool,
}

fn read_rates(wires: &impl Wires) -> Vec<Known> {
    let read = |request: u8, count: u16, length: u16| {
        let answer = wires.read(request, 0, count, length);
        answer.unwrap_or_default()
    };
    let numbers = |bytes: Vec<u8>| -> Vec<u32> {
        let (numbers, _) = bytes.as_chunks::<4>();
        numbers.iter().map(|n| u32::from_le_bytes(*n)).collect()
    };
    // First only how many there are.
    let count = numbers(read(GET_RATES, 0, 4)).first().copied();
    let count = count.unwrap_or(0).min(32) as u16;
    if count == 0 {
        return vec![Known {
            rate: USUAL_RATE,
            beside: false,
        }];
    }
    let kinds = read(GET_KINDS, count, 4 * count);
    let known = |(i, rate)| Known {
        rate,
        beside: kinds.get(i).is_some_and(|kind| *kind != 0),
    };
    let rates = numbers(read(GET_RATES, count, 4 * count));
    rates.into_iter().enumerate().map(known).collect()
}

/// How much too slow the clock runs, in billionths, as measured by the maker.
fn read_correction(wires: &impl Wires) -> i64 {
    let memory = wires.read(GET_MEMORY, 0, 0, MEMORY_BYTES);
    match memory.unwrap_or_default().as_chunks::<4>().0 {
        [mark, measured, ..] if u32::from_le_bytes(*mark) == MEASURED => {
            i32::from_le_bytes(*measured).into()
        }
        _ => 0,
    }
}

/// What to do with the samples.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Work {
    offer: Offer,
    beside: bool,
    /// How much weaker the samples have to be made, as a factor.
    scale: f32,
    /// How far the wanted middle is above that of the radio, in Hz.
    shift: i64,
}

struct Common<W> {
    wires: W,
    work: Mutex<Work>,
}

impl<W> Common<W> {
    fn work(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn start<W: Wires + 'static>(
    name: String,
    wires: W,
    pipe: impl Pipe + 'static,
    closed: Arc<AtomicBool>,
) -> io::Result<Receiver> {
    wires.write(SET_MODE, 0, 0, &[])?;
    let known = read_rates(&wires);
    let correction = read_correction(&wires);
    let given: Vec<u32> = known.iter().map(|k| k.rate).collect();
    let offers = offers(&given, GOOD_PART);
    if offers.is_empty() {
        return Err(io::Error::other("the Airspy HF+ names no sample rate"));
    }
    let work = Work {
        offer: offers[0],
        beside: false,
        scale: 1.0,
        shift: 0,
    };
    let info = ReceiverInfo {
        name,
        gains: (0..GAIN_COUNT as i32).map(|step| 60 * step).collect(),
        gain_count: GAIN_COUNT,
        range: RANGE,
        fixed: None,
        bypass: false,
        gain_is_fixed: false,
        rates: offers::rates(&offers),
        is_shared: false,
    };
    let common = Arc::new(Common {
        wires,
        work: Mutex::new(work),
    });
    let mut control = AirspyHf {
        common: common.clone(),
        known,
        correction,
        offers,
        frequency: 7_100_000,
        mixer: None,
        closed,
    };
    control.set_sample_rate(0)?;
    control.set_gain(Gain::Auto)?;
    common.wires.write(SET_MODE, 1, 0, &[])?;
    Ok(Receiver {
        info,
        stream: Box::new(Stream {
            pipe,
            common,
            bytes: Vec::new(),
            wide: Vec::new(),
            turn: Complex64::ONE,
            chain: None,
        }),
        control: Box::new(control),
    })
}

struct Stream<W, P> {
    pipe: P,
    common: Arc<Common<W>>,
    bytes: Vec<u8>,
    wide: Vec<Complex32>,
    turn: Complex64,
    chain: Option<(Offer, Balance, Resampler)>,
}

impl<W: Wires, P: Pipe> SampleStream for Stream<W, P> {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        samples.clear();
        while samples.is_empty() {
            self.pipe.next(&mut self.bytes)?;
            let work = *self.common.work();
            let offer = work.offer;
            let level = |a, b| f32::from(i16::from_le_bytes([a, b])) / 32_768.0 * work.scale;
            let (pairs, _) = self.bytes.as_chunks::<4>();
            self.wide.clear();
            // Q comes first.
            self.wide.extend(
                pairs
                    .iter()
                    .map(|p| Complex32::new(level(p[2], p[3]), level(p[0], p[1]))),
            );
            let (_, balance, resampler) = match &mut self.chain {
                Some(chain) if chain.0 == offer => chain,
                chain => chain.insert((
                    offer,
                    Balance::new(offer.given),
                    Resampler::new(offer.given.into(), offer.made.into()),
                )),
            };
            if !work.beside {
                balance.process(&mut self.wide);
            }
            if work.shift != 0 {
                let angle = -TAU * work.shift as f64 / f64::from(offer.given);
                let step = Complex64::from_polar(1.0, angle);
                for x in &mut self.wide {
                    *x *= Complex32::new(self.turn.re as f32, self.turn.im as f32);
                    self.turn *= step;
                }
                self.turn /= self.turn.norm();
            }
            resampler.process(&self.wide, samples);
        }
        Ok(())
    }
}

struct AirspyHf<W: Wires> {
    common: Arc<Common<W>>,
    /// The rates of the radio, in its order.
    known: Vec<Known>,
    correction: i64,
    offers: Vec<Offer>,
    frequency: i64,
    /// Where the mixer is, in kHz.
    mixer: Option<u32>,
    closed: Arc<AtomicBool>,
}

impl<W: Wires> AirspyHf<W> {
    fn tune(&mut self) -> io::Result<()> {
        let mut work = self.common.work();
        let (lowest, aside) = match work.beside {
            true => (LOWEST_BESIDE, 0),
            false => (LOWEST_AT_ZERO, ASIDE_HZ),
        };
        let wanted = self.frequency + self.frequency * self.correction / 1_000_000_000;
        let khz = ((wanted + aside + 500) / 1000).max(lowest.into()) as u32;
        if self.mixer != Some(khz) {
            // The only number that begins with its largest part.
            let wires = &self.common.wires;
            wires.write(SET_FREQUENCY, 0, 0, &khz.to_be_bytes())?;
            self.mixer = Some(khz);
        }
        work.shift = wanted - i64::from(khz) * 1000;
        Ok(())
    }
}

impl<W: Wires> Control for AirspyHf<W> {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        self.frequency = hz.min(RANGE.1 as u64) as i64;
        self.tune()
    }

    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()> {
        let offer = offers::choose(&self.offers, rate);
        let is_meant = |k: &Known| k.rate == offer.given;
        let place = self.known.iter().position(is_meant).unwrap_or(0);
        let beside = self.known[place].beside;
        let wires = &self.common.wires;
        if !beside && self.mixer.is_none_or(|khz| khz < LOWEST_AT_ZERO) {
            // At this rate the mixer does not work so low, so it has to leave first.
            wires.write(SET_FREQUENCY, 0, 0, &LOWEST_AT_ZERO.to_be_bytes())?;
            self.mixer = Some(LOWEST_AT_ZERO);
        }
        wires.write(SET_RATE, 0, place as u16, &[])?;
        // The filter for each rate lifts the level by some dB. Old firmware does not know this.
        let lift = wires.read(GET_LIFT, 0, 0, 1).unwrap_or_default();
        let lift = f32::from(lift.first().copied().unwrap_or(0));
        let mut work = self.common.work();
        (work.offer, work.beside) = (offer, beside);
        work.scale = 10f32.powf(-lift / 20.0);
        drop(work);
        self.tune()
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        let set = |request, value| self.common.wires.write(request, value, 0, &[]);
        match gain {
            Gain::Auto => {
                set(SET_AMPLIFIER, 0)?;
                set(SET_ATTENUATOR, 0)?;
                set(SET_AUTO_THRESHOLD, 0)?;
                set(SET_AUTO, 1)
            }
            Gain::Step(step) => {
                set(SET_AUTO, 0)?;
                set(SET_ATTENUATOR, ATTENUATIONS.saturating_sub(step) as u16)?;
                set(SET_AMPLIFIER, (step > ATTENUATIONS).into())
            }
        }
    }

    fn close(&mut self) {
        if !self.closed.swap(true, Relaxed) {
            // Fails if it was unplugged, and then there is nothing to switch off.
            let _ = self.common.wires.write(SET_MODE, 0, 0, &[]);
        }
    }
}

impl<W: Wires> Drop for AirspyHf<W> {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::tests::{FakePipe, FakeWires};

    /// 912 kS/s with the mixer in the middle, 456 kS/s with the mixer beside the band and a filter that lifts by 6 dB. The
    /// clock is measured to be off by one millionth.
    fn made_up(blocks: Vec<Vec<u8>>) -> (Arc<FakeWires>, Receiver) {
        let wires = FakeWires::new(|request, _, index, length| {
            let rates = [912_000u32, 456_000];
            let bytes: Vec<u8> = match (request, index) {
                (GET_RATES, 0) => 2u32.to_le_bytes().to_vec(),
                (GET_RATES, _) => rates.iter().flat_map(|r| r.to_le_bytes()).collect(),
                (GET_KINDS, _) => vec![0, 1],
                (GET_LIFT, _) => vec![6],
                (GET_MEMORY, _) => {
                    let mut memory = MEASURED.to_le_bytes().to_vec();
                    memory.extend(1000i32.to_le_bytes());
                    memory.resize(MEMORY_BYTES.into(), 0);
                    memory
                }
                _ => panic!("request {request}"),
            };
            assert!(bytes.len() <= length.into());
            bytes
        });
        let pipe = FakePipe(blocks.into());
        let closed = Arc::new(AtomicBool::new(false));
        let receiver = start("Airspy HF+".into(), wires.clone(), pipe, closed);
        (wires, receiver.unwrap())
    }

    #[test]
    fn is_told_what_to_do() {
        let (wires, mut receiver) = made_up(Vec::new());
        let rates: Vec<_> = receiver
            .info
            .rates
            .iter()
            .map(|r| (r.rate, r.width))
            .collect();
        assert_eq!(rates, [(480_000, 392_160), (960_000, 784_320)]);
        let first = wires.take();
        assert_eq!(first[0], (SET_MODE, 0, 0, vec![]));
        assert_eq!(first.last(), Some(&(SET_MODE, 1, 0, vec![])));
        assert!(first.contains(&(SET_RATE, 0, 1, vec![])));

        let control = &mut receiver.control;
        control.set_frequency(100_000_200).unwrap();
        let khz = |khz: u32| (SET_FREQUENCY, 0, 0, khz.to_be_bytes().to_vec());
        assert_eq!(wires.take(), [khz(100_000)]);
        control.set_frequency(100_000_100).unwrap();
        assert_eq!(wires.take(), [], "the radio can stay where it is");
        // Now the mixer goes 5 kHz up.
        control.set_sample_rate(960_000).unwrap();
        assert_eq!(
            wires.take(),
            [
                (SET_RATE, 0, 0, vec![]),
                (GET_LIFT, 0, 0, vec![]),
                khz(100_005)
            ]
        );
        control.set_frequency(100_000).unwrap();
        assert_eq!(wires.take(), [khz(LOWEST_AT_ZERO)]);

        control.set_gain(Gain::Step(0)).unwrap();
        let set = |request, value| (request, value, 0, vec![]);
        assert_eq!(wires.take(), [set(10, 0), set(12, 8), set(13, 0)]);
        control.set_gain(Gain::Step(9)).unwrap();
        assert_eq!(wires.take(), [set(10, 0), set(12, 0), set(13, 1)]);
        drop(receiver);
        assert_eq!(wires.take(), [set(SET_MODE, 0)]);
    }

    #[test]
    fn puts_the_signal_where_it_belongs() {
        for (made, given, beside) in [(480_000, 456_000, true), (960_000, 912_000, false)] {
            // A station 20 kHz above 7.1 MHz, seen from where the mixer is.
            let wanted = 7_100_000 + 7;
            let khz = if beside { 7100 } else { 7105 };
            let offset = f64::from(wanted + 20_000 - khz * 1000);
            let sample = |i: usize| {
                let turn = (i as f64 * offset / f64::from(given)).fract() * TAU;
                let level = |x: f64| ((x * 16_384.0) as i16).to_le_bytes();
                [level(turn.sin()), level(turn.cos())].concat()
            };
            let bytes: Vec<u8> = (0..given as usize).flat_map(sample).collect();
            let blocks: Vec<_> = bytes.chunks(BLOCK_BYTES).map(<[u8]>::to_vec).collect();
            let count = blocks.len();
            let (_, mut receiver) = made_up(blocks);
            receiver.control.set_sample_rate(made).unwrap();
            receiver.control.set_frequency(7_100_000).unwrap();
            let (mut all, mut block) = (Vec::new(), Vec::new());
            for _ in 0..count {
                receiver.stream.read(&mut block).unwrap();
                all.extend_from_slice(&block);
            }
            let step = Complex32::from_polar(1.0, (20_000.0 / f64::from(made) * TAU) as f32);
            // 6 dB less than what came.
            let level = 0.5 * 10f32.powf(-6.0 / 20.0);
            for pair in all[all.len() / 2..].windows(2) {
                assert!((pair[0].norm() - level).abs() < 0.01, "{}", pair[0]);
                assert!((pair[0] * step - pair[1]).norm() < 0.01);
            }
        }
    }

    #[test]
    fn works_with_old_firmware() {
        let wires = FakeWires::new(|_, _, _, _| Vec::new());
        assert_eq!(
            read_rates(&wires),
            [Known {
                rate: 768_000,
                beside: false
            }]
        );
        assert_eq!(read_correction(&wires), 0);
    }
}
