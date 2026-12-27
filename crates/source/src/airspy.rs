// SPDX-License-Identifier: MPL-2.0

//! Airspy R2 and Airspy Mini on USB.
//!
//! An address is `usb:airspy`, the first one, or `usb:airspy/SERIAL`. The requests are those of the maker's own library.
//! The converter sends real samples at twice the rate the radio is known for, with the band around a quarter of it, so
//! I and Q are made here.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use num_complex::Complex32;

use crate::devices::Stick;
use crate::level::AutoGain;
use crate::resample::{Narrower, half_band};
use crate::usb::{self, BulkPipe, Found, Pipe, Wires};
use crate::{Control, Gain, Receiver, ReceiverInfo, SampleStream};

pub(crate) const KIND: &str = "airspy";
const NUMBERS: [(u16, u16); 1] = [(0x1d50, 0x60a1)];

/// Lowest and highest frequency in Hz.
const RANGE: (f64, f64) = (24e6, 1800e6);

/// Less than 1 ms at the highest rate.
const BLOCK_BYTES: usize = 32 * 1024;
const BLOCKS: usize = 64;

/// Numbers of the requests.
const SET_MODE: u8 = 1;
const SET_RATE: u8 = 12;
const SET_FREQUENCY: u8 = 13;
const SET_FIRST_GAIN: u8 = 14;
const SET_MIXER_GAIN: u8 = 15;
const SET_LAST_GAIN: u8 = 16;
const SET_FIRST_AUTO: u8 = 17;
const SET_MIXER_AUTO: u8 = 18;
const SET_PIN: u8 = 21;
const GET_RATES: u8 = 25;
const SET_PACKING: u8 = 26;

/// The pin that switches the power for an active antenna: port 1, pin 13.
const ANTENNA_POWER: u16 = 1 << 5 | 13;

/// Rates of old firmware, which does not tell them.
const USUAL_RATES: [u32; 2] = [10_000_000, 2_500_000];
/// How much of its rate the radio receives well.
const GOOD_PART: f64 = 0.8;

/// Gain at the antenna, of the mixer and before the converter, lowest first, so that strong signals do as little harm as
/// possible. These are the steps that the maker recommends.
const STEPS: [(u8, u8, u8); 22] = [
    (0, 0, 4),
    (0, 0, 5),
    (0, 1, 6),
    (0, 1, 7),
    (0, 1, 8),
    (0, 1, 9),
    (0, 2, 10),
    (1, 2, 10),
    (3, 0, 10),
    (5, 0, 10),
    (6, 1, 10),
    (8, 0, 10),
    (9, 0, 10),
    (8, 5, 10),
    (9, 6, 10),
    (9, 6, 11),
    (10, 7, 11),
    (12, 8, 11),
    (13, 9, 11),
    (14, 11, 11),
    (14, 12, 12),
    (14, 12, 13),
];
const FIRST_AUTO_STEP: usize = 11;

pub(crate) fn list() -> Vec<Stick> {
    usb::sticks(KIND, "Airspy", found())
}

fn found() -> io::Result<Vec<Found>> {
    usb::found(&NUMBERS, |serial| {
        serial.strip_prefix("AIRSPY SN:").unwrap_or(serial)
    })
}

pub(crate) fn connect(serial: Option<&str>) -> io::Result<Receiver> {
    let (_, interface) = usb::open(found()?, serial, None)?;
    let closed = Arc::new(AtomicBool::new(false));
    let pipe = BulkPipe::new(&interface, BLOCKS, BLOCK_BYTES, closed.clone())?;
    start(interface, pipe, closed)
}

/// Makes a setting that is asked for like an answer. One byte comes back and says nothing.
fn set(wires: &impl Wires, request: u8, index: u16) -> io::Result<()> {
    match wires.read(request, 0, index, 1)?.is_empty() {
        false => Ok(()),
        true => Err(io::Error::other("the Airspy does not know this setting")),
    }
}

fn set_gain(wires: &impl Wires, step: usize) -> io::Result<()> {
    let (first, mixer, last) = STEPS[step];
    set(wires, SET_LAST_GAIN, last.into())?;
    set(wires, SET_MIXER_GAIN, mixer.into())?;
    set(wires, SET_FIRST_GAIN, first.into())
}

/// The rates of the radio, in its order.
fn read_rates(wires: &impl Wires) -> Vec<u32> {
    let numbers = |count: u16, length: u16| -> Vec<u32> {
        let bytes = wires.read(GET_RATES, 0, count, length).unwrap_or_default();
        let (numbers, _) = bytes.as_chunks::<4>();
        numbers.iter().map(|n| u32::from_le_bytes(*n)).collect()
    };
    // First only how many there are.
    let count = numbers(0, 4).first().copied().unwrap_or(0).min(32) as u16;
    let rates = match count {
        0 => Vec::new(),
        count => numbers(count, 4 * count),
    };
    match rates.iter().any(|r| *r > 0) {
        true => rates,
        false => USUAL_RATES.to_vec(),
    }
}

/// The lowest rate of the radio that has enough for this one: its place in the list, and the rate.
fn best(rates: &[u32], made: u32) -> (usize, u32) {
    let all = || rates.iter().copied().enumerate();
    let fits = |rate: u32| f64::from(rate) * GOOD_PART >= f64::from(made);
    let lowest = all().filter(|(_, r)| fits(*r)).min_by_key(|(_, r)| *r);
    let highest = || all().max_by_key(|(_, r)| *r);
    lowest.or_else(highest).unwrap_or((0, USUAL_RATES[0]))
}

/// What both halves know.
struct Shared {
    /// Of the radio and of the app.
    rates: (u32, u32),
    auto: Option<AutoGain>,
}

struct Common<W> {
    wires: W,
    shared: Mutex<Shared>,
}

impl<W> Common<W> {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn start<W: Wires + 'static>(
    wires: W,
    pipe: impl Pipe + 'static,
    closed: Arc<AtomicBool>,
) -> io::Result<Receiver> {
    // It keeps what the last program has set.
    wires.write(SET_MODE, 0, 0, &[])?;
    let known = read_rates(&wires);
    // Old firmware packs nothing and does not know the request.
    let _ = set(&wires, SET_PACKING, 0);
    // Power for an active antenna can harm others.
    wires.write(SET_PIN, 0, ANTENNA_POWER, &[])?;
    set(&wires, SET_MIXER_AUTO, 0)?;
    set(&wires, SET_FIRST_AUTO, 0)?;
    set_gain(&wires, FIRST_AUTO_STEP)?;
    let made = 960_000;
    let (place, given) = best(&known, made);
    set(&wires, SET_RATE, place as u16)?;
    wires.write(SET_MODE, 1, 0, &[])?;
    let common = Arc::new(Common {
        wires,
        shared: Mutex::new(Shared {
            rates: (given, made),
            auto: Some(AutoGain::new(STEPS.len(), FIRST_AUTO_STEP)),
        }),
    });
    Ok(Receiver {
        info: ReceiverInfo {
            name: match known.contains(&USUAL_RATES[0]) {
                true => "Airspy R2".into(),
                false => "Airspy Mini".into(),
            },
            gains: Vec::new(),
            gain_count: STEPS.len(),
            range: RANGE,
            fixed: None,
            bypass: false,
            gain_is_fixed: false,
            rates: Vec::new(),
            is_shared: false,
        },
        stream: Box::new(Stream {
            pipe,
            common: common.clone(),
            bytes: Vec::new(),
            real: Vec::new(),
            wide: Vec::new(),
            chain: Chain::new((given, made)),
        }),
        control: Box::new(Airspy {
            common,
            known,
            closed,
        }),
    })
}

/// Makes I and Q of real samples and halves the rate. What is at a quarter of it, upside down, gets into the middle.
struct FromReal {
    side: Vec<f32>,
    /// Every second sample, and those between them, with changing signs.
    even: Vec<f32>,
    odd: Vec<f32>,
    turned: bool,
}

impl FromReal {
    /// `pass` is the part of the incoming rate that is needed on each side of the middle.
    fn new(pass: f64) -> Self {
        let side = half_band(pass);
        Self {
            even: vec![0.0; 2 * side.len() - 1],
            odd: vec![0.0; 2 * side.len() - 1],
            side,
            turned: false,
        }
    }

    fn process(&mut self, input: &[f32], output: &mut Vec<Complex32>) {
        let (pairs, _) = input.as_chunks::<2>();
        for pair in pairs {
            let sign = if self.turned { 1.0 } else { -1.0 };
            self.turned = !self.turned;
            self.even.push(pair[0] * sign);
            self.odd.push(pair[1] * sign);
        }
        let half = self.side.len();
        let taps = 2 * half;
        // Turning real samples a quarter each time leaves I in every second one and Q in the others. The filter has
        // zeros at every second place, so Q is only delayed.
        for (at, even) in self.even.windows(taps).enumerate() {
            let (first, last) = even.split_at(half);
            let mut sum = 0.0;
            for i in 0..half {
                sum += self.side[i] * (first[i] + last[half - 1 - i]);
            }
            output.push(Complex32::new(2.0 * sum, self.odd[at + half - 1]));
        }
        self.even.drain(..pairs.len());
        self.odd.drain(..pairs.len());
    }
}

/// Everything that is done with the samples for one pair of rates.
struct Chain {
    rates: (u32, u32),
    from_real: FromReal,
    between: Vec<Complex32>,
    narrower: Narrower,
}

impl Chain {
    fn new((given, made): (u32, u32)) -> Self {
        let pass = 0.25 * f64::from(made) / f64::from(given);
        Self {
            rates: (given, made),
            from_real: FromReal::new(pass),
            between: Vec::new(),
            narrower: Narrower::new(given, made),
        }
    }

    fn process(&mut self, input: &[f32], output: &mut Vec<Complex32>) {
        self.between.clear();
        self.from_real.process(input, &mut self.between);
        self.narrower.process(&self.between, output);
    }
}

struct Stream<W, P> {
    pipe: P,
    common: Arc<Common<W>>,
    bytes: Vec<u8>,
    real: Vec<f32>,
    /// The same for the gain control, in pairs.
    wide: Vec<Complex32>,
    chain: Chain,
}

impl<W: Wires, P: Pipe> SampleStream for Stream<W, P> {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        samples.clear();
        while samples.is_empty() {
            self.pipe.next(&mut self.bytes)?;
            // Twelve bits, with the middle at 2048.
            let level = |bytes: &[u8; 2]| f32::from(u16::from_le_bytes(*bytes)) / 2048.0 - 1.0;
            let (numbers, _) = self.bytes.as_chunks::<2>();
            self.real.clear();
            self.real.extend(numbers.iter().map(level));
            let (pairs, _) = self.real.as_chunks::<2>();
            self.wide.clear();
            self.wide
                .extend(pairs.iter().map(|p| Complex32::new(p[0], p[1])));
            let mut shared = self.common.shared();
            let rates = shared.rates;
            if let Some(auto) = &mut shared.auto
                && let Some(step) = auto.see(&self.wide, rates.0)
            {
                set_gain(&self.common.wires, step)?;
            }
            drop(shared);
            if self.chain.rates != rates {
                self.chain = Chain::new(rates);
            }
            self.chain.process(&self.real, samples);
        }
        Ok(())
    }
}

struct Airspy<W: Wires> {
    common: Arc<Common<W>>,
    /// The rates of the radio, in its order.
    known: Vec<u32>,
    closed: Arc<AtomicBool>,
}

impl<W: Wires> Control for Airspy<W> {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let hz = hz.clamp(RANGE.0 as u64, RANGE.1 as u64) as u32;
        let wires = &self.common.wires;
        wires.write(SET_FREQUENCY, 0, 0, &hz.to_le_bytes())
    }

    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()> {
        let (place, given) = best(&self.known, rate);
        let mut shared = self.common.shared();
        if shared.rates.0 != given {
            let wires = &self.common.wires;
            wires.write(SET_MODE, 0, 0, &[])?;
            set(wires, SET_RATE, place as u16)?;
            wires.write(SET_MODE, 1, 0, &[])?;
        }
        shared.rates = (given, rate);
        Ok(())
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        let mut shared = self.common.shared();
        let step = match gain {
            Gain::Auto if shared.auto.is_some() => return Ok(()),
            Gain::Auto => {
                shared.auto = Some(AutoGain::new(STEPS.len(), FIRST_AUTO_STEP));
                FIRST_AUTO_STEP
            }
            Gain::Step(step) => {
                shared.auto = None;
                step.min(STEPS.len() - 1)
            }
        };
        set_gain(&self.common.wires, step)
    }

    fn close(&mut self) {
        if !self.closed.swap(true, Relaxed) {
            // Fails if it was unplugged, and then there is nothing to switch off.
            let _ = self.common.wires.write(SET_MODE, 0, 0, &[]);
        }
    }
}

impl<W: Wires> Drop for Airspy<W> {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;
    use crate::usb::tests::{FakePipe, FakeWires, Written};

    /// A made-up radio with these rates.
    fn made_up(rates: &'static [u32], blocks: Vec<Vec<u8>>) -> (Arc<FakeWires>, Receiver) {
        let wires = FakeWires::new(move |request, _, index, length| {
            let bytes: Vec<u8> = match (request, index) {
                (GET_RATES, 0) => (rates.len() as u32).to_le_bytes().to_vec(),
                (GET_RATES, _) => rates.iter().flat_map(|r| r.to_le_bytes()).collect(),
                _ => vec![0],
            };
            assert!(bytes.is_empty() || bytes.len() == length.into());
            bytes
        });
        let pipe = FakePipe(blocks.into());
        let receiver = start(wires.clone(), pipe, Arc::new(AtomicBool::new(false)));
        (wires, receiver.unwrap())
    }

    fn asked(request: u8, index: u16) -> Written {
        (request, 0, index, vec![])
    }

    fn mode(on: u16) -> Written {
        (SET_MODE, on, 0, vec![])
    }

    #[test]
    fn is_told_what_to_do() {
        let (wires, mut receiver) = made_up(&[10_000_000, 2_500_000], Vec::new());
        assert_eq!(receiver.info.name, "Airspy R2");
        assert_eq!(receiver.info.gain_count, 22);
        let first = wires.take();
        assert_eq!(first[0], mode(0));
        assert!(first.contains(&(21, 0, 45, vec![])), "no antenna power");
        assert!(first.ends_with(&[asked(SET_RATE, 1), mode(1)]));

        let control = &mut receiver.control;
        control.set_frequency(145_500_000).unwrap();
        let hz = 145_500_000u32.to_le_bytes().to_vec();
        assert_eq!(wires.take(), [(13, 0, 0, hz)]);
        control.set_sample_rate(1_920_000).unwrap();
        assert_eq!(wires.take(), [], "the same rate of the radio is enough");
        control.set_sample_rate(2_400_000).unwrap();
        assert_eq!(wires.take(), [mode(0), asked(SET_RATE, 0), mode(1)]);

        control.set_gain(Gain::Step(21)).unwrap();
        assert_eq!(wires.take(), [asked(16, 13), asked(15, 12), asked(14, 14)]);
        control.set_gain(Gain::Auto).unwrap();
        assert_eq!(wires.take().len(), 3);
        drop(receiver);
        assert_eq!(wires.take(), [mode(0)]);
    }

    #[test]
    fn knows_the_mini_and_old_firmware() {
        let (_, receiver) = made_up(&[6_000_000, 3_000_000], Vec::new());
        assert_eq!(receiver.info.name, "Airspy Mini");
        let old = FakeWires::new(|_, _, _, _| Vec::new());
        assert_eq!(read_rates(&old), USUAL_RATES);
        let mini = [6_000_000, 3_000_000];
        assert_eq!(best(&mini, 2_400_000), (1, 3_000_000));
        assert_eq!(best(&mini, 5_000_000), (0, 6_000_000));
        assert_eq!(best(&USUAL_RATES, 2_400_000), (0, 10_000_000));
    }

    #[test]
    fn delivers_the_signal() {
        // For every rate the app asks for: a station above the middle, which the radio delivers upside down, so below a
        // quarter of the converter's rate.
        for made in [960_000, 1_920_000, 2_400_000] {
            let (_, given) = best(&USUAL_RATES, made);
            let (converter, offset) = (2.0 * f64::from(given), 150_000.0);
            let hz = converter / 4.0 - offset;
            let sample = |i: usize| {
                let turn = (i as f64 * hz / converter).fract();
                (((turn * TAU).cos() * 1024.0 + 2048.0).round() as u16).to_le_bytes()
            };
            let bytes: Vec<u8> = (0..converter as usize / 50).flat_map(sample).collect();
            let blocks: Vec<Vec<u8>> = bytes.chunks(BLOCK_BYTES).map(<[u8]>::to_vec).collect();
            let count = blocks.len();
            let (_, mut receiver) = made_up(&USUAL_RATES, blocks);
            receiver.control.set_sample_rate(made).unwrap();
            let (mut all, mut block) = (Vec::new(), Vec::new());
            for _ in 0..count {
                receiver.stream.read(&mut block).unwrap();
                all.extend_from_slice(&block);
            }
            assert!((all.len() as f64 - f64::from(made) / 50.0).abs() < 100.0);
            let step = Complex32::from_polar(1.0, (offset / f64::from(made) * TAU) as f32);
            for pair in all[200..].windows(2) {
                assert!((pair[0].norm() - 0.5).abs() < 0.01, "{made}: {}", pair[0]);
                assert!((pair[0] * step - pair[1]).norm() < 0.01, "{made}");
            }
        }
    }
}
