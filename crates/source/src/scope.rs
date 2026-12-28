// SPDX-License-Identifier: MPL-2.0

//! The spectrum that a transceiver sends of itself, as a receiver.
//!
//! Such a radio tells how strong each part of the band is, some times a second, and nothing more. This makes samples
//! that have the same spectrum, so that everything that shows a receiver can show it too. There is nothing to hear in
//! them but noise.
//!
//! Whoever talks to the transceiver hands over each line with [`feed`]. The address is `scope:` and the name used there.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use crate::{Control, Gain, Rate, Reach, Receiver, ReceiverInfo, SampleStream};

const START: &str = "scope:";
/// How long a line is waited for.
const PATIENCE: Duration = Duration::from_secs(4);
/// The sample rates the app can use, lowest first.
const RATES: [u32; 4] = [480_000, 960_000, 1_920_000, 2_400_000];
/// Where a transceiver can be tuned, in Hz. A receiver may go anywhere there, because the transceiver may come after it.
const RANGE: (f64, f64) = (30e3, 10.5e9);
/// Parts of the band that are made at once.
const PARTS: usize = 4096;
/// Below the strongest signal, in dB, for what the radio does not show.
const SILENCE: f32 = -140.0;

pub fn is_address(address: &str) -> bool {
    address.starts_with(START)
}

pub fn address(name: &str) -> String {
    format!("{START}{name}")
}

/// One line of the spectrum.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    from: f64,
    to: f64,
    /// In dB below the strongest signal that can be shown.
    levels: Vec<f32>,
}

impl Line {
    fn center(&self) -> f64 {
        (self.from + self.to) / 2.0
    }

    fn span(&self) -> f64 {
        self.to - self.from
    }

    /// The level at a frequency, between those of the two points beside it.
    fn at(&self, hz: f64) -> f32 {
        let last = self.levels.len() - 1;
        let place = (hz - self.from) / self.span() * last as f64;
        if !(0.0..=last as f64).contains(&place) {
            return SILENCE;
        }
        let (left, part) = (place as usize, place.fract() as f32);
        let right = (left + 1).min(last);
        self.levels[left] + (self.levels[right] - self.levels[left]) * part
    }
}

/// The newest line of each transceiver, and when it came.
struct Known {
    lines: Mutex<HashMap<String, (Arc<Line>, Instant)>>,
    news: Condvar,
}

static KNOWN: std::sync::LazyLock<Known> = std::sync::LazyLock::new(|| Known {
    lines: Mutex::default(),
    news: Condvar::new(),
});

fn lines() -> MutexGuard<'static, HashMap<String, (Arc<Line>, Instant)>> {
    KNOWN.lines.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hands over a line of the spectrum: lowest and highest frequency in Hz, and the levels between them in dB below the
/// strongest signal the transceiver can show.
pub fn feed(name: &str, from: f64, to: f64, levels: Vec<f32>) {
    if levels.len() < 2 || !(from > 0.0 && to > from) {
        return;
    }
    let line = Arc::new(Line { from, to, levels });
    lines().insert(name.into(), (line, Instant::now()));
    KNOWN.news.notify_all();
}

/// There are no more lines. The receiver ends then.
pub fn end(name: &str) {
    lines().remove(name);
    KNOWN.news.notify_all();
}

fn newest(name: &str) -> Option<Arc<Line>> {
    let lines = lines();
    let (line, time) = lines.get(name)?;
    (time.elapsed() < PATIENCE).then(|| line.clone())
}

fn gone() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotConnected,
        "the transceiver shows no spectrum",
    )
}

/// The lowest rate that has room for the band.
fn rate_for(span: f64) -> u32 {
    let fits = RATES.into_iter().find(|r| f64::from(*r) >= span);
    fits.unwrap_or(RATES[RATES.len() - 1])
}

pub(crate) fn connect(address: &str) -> io::Result<Receiver> {
    let name = address.strip_prefix(START).unwrap_or(address).to_string();
    let end = Instant::now() + PATIENCE;
    let line = loop {
        if let Some(line) = newest(&name) {
            break line;
        }
        if Instant::now() >= end {
            return Err(gone());
        }
        let wait = Duration::from_millis(200);
        drop(KNOWN.news.wait_timeout(lines(), wait));
    };
    let rate = rate_for(line.span());
    let closed = Arc::<Mutex<bool>>::default();
    Ok(Receiver {
        info: ReceiverInfo {
            name: "Spectrum of the transceiver".into(),
            gains: Vec::new(),
            gain_count: 0,
            range: RANGE,
            fixed: None,
            bypass: false,
            gain_is_fixed: true,
            rates: vec![Rate {
                rate,
                width: (line.span() as u32).clamp(1, rate),
            }],
            is_shared: false,
        },
        stream: Box::new(ScopeStream {
            name: name.clone(),
            rate,
            closed: closed.clone(),
            maker: Maker::new(),
            due: Instant::now(),
        }),
        control: Box::new(ScopeControl { name, closed }),
    })
}

/// Makes samples that have a given spectrum.
struct Maker {
    fft: Arc<dyn Fft<f32>>,
    parts: Vec<Complex32>,
    /// The second half of the last block, which fades out while the next one begins.
    rest: Vec<Complex32>,
    seed: u32,
}

impl Maker {
    fn new() -> Self {
        Self {
            fft: FftPlanner::new().plan_fft_inverse(PARTS),
            parts: vec![Complex32::default(); PARTS],
            rest: vec![Complex32::default(); PARTS / 2],
            seed: 1,
        }
    }

    fn chance(&mut self) -> f32 {
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1 << 24) as f32
    }

    /// Half a block of samples whose middle is that of the line.
    fn make(&mut self, line: &Line, rate: u32, samples: &mut Vec<Complex32>) {
        let step = f64::from(rate) / PARTS as f64;
        for i in 0..PARTS {
            let away = if i < PARTS / 2 {
                i as f64
            } else {
                i as f64 - PARTS as f64
            };
            let level = line.at(line.center() + away * step);
            let size = 10f32.powf(level / 20.0);
            let (sin, cos) = (self.chance() * std::f32::consts::TAU).sin_cos();
            self.parts[i] = Complex32::new(cos, sin) * size;
        }
        self.fft.process(&mut self.parts);
        // Nothing gets louder than full scale even if every part of a strong, narrow signal comes together.
        let gain = 1.0 / 32.0;
        let half = PARTS / 2;
        samples.clear();
        for i in 0..half {
            let turn = std::f32::consts::FRAC_PI_2 * (i as f32 + 0.5) / half as f32;
            let sum = self.parts[i] * turn.sin() + self.rest[i] * turn.cos();
            samples.push(sum * gain);
        }
        self.rest.copy_from_slice(&self.parts[half..]);
    }
}

struct ScopeStream {
    name: String,
    rate: u32,
    closed: Arc<Mutex<bool>>,
    maker: Maker,
    due: Instant,
}

impl SampleStream for ScopeStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        let now = Instant::now();
        std::thread::sleep(self.due.saturating_duration_since(now));
        if now.saturating_duration_since(self.due) > Duration::from_millis(500) {
            self.due = now;
        }
        if *self.closed.lock().unwrap_or_else(PoisonError::into_inner) {
            return Err(gone());
        }
        let line = newest(&self.name).ok_or_else(gone)?;
        // The width belongs to the connection, so another one needs a new connection.
        if rate_for(line.span()) != self.rate {
            return Err(io::Error::other("the transceiver shows another width now"));
        }
        self.maker.make(&line, self.rate, samples);
        self.due += Duration::from_secs_f64(samples.len() as f64 / f64::from(self.rate));
        Ok(())
    }
}

/// The transceiver decides what is shown, so nothing can be set here.
struct ScopeControl {
    name: String,
    closed: Arc<Mutex<bool>>,
}

impl Control for ScopeControl {
    fn set_frequency(&mut self, _: u64) -> io::Result<()> {
        Ok(())
    }

    fn set_sample_rate(&mut self, _: u32) -> io::Result<()> {
        Ok(())
    }

    fn set_gain(&mut self, _: Gain) -> io::Result<()> {
        Ok(())
    }

    fn close(&mut self) {
        *self.closed.lock().unwrap_or_else(PoisonError::into_inner) = true;
    }

    fn reach(&self) -> Option<Reach> {
        let line = newest(&self.name)?;
        Some(Reach {
            centers: (line.center(), line.center()),
            range: RANGE,
            gain_is_fixed: true,
            width: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How strong the samples are around a frequency, in dB.
    fn power(samples: &[Complex32], rate: f64, away: f64) -> f32 {
        let mut sum = 0.0;
        for block in samples.chunks_exact(4096) {
            for shift in -2..=2 {
                let hz = away + f64::from(shift) * rate / 4096.0;
                let part: Complex32 = block
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let turn = -std::f64::consts::TAU * hz * i as f64 / rate;
                        let window = (std::f64::consts::PI * i as f64 / 4096.0).sin().powi(2);
                        s * Complex32::from_polar(window as f32, turn as f32)
                    })
                    .sum();
                sum += part.norm_sqr();
            }
        }
        10.0 * sum.log10()
    }

    #[test]
    fn has_the_spectrum_of_the_transceiver() {
        // 200 kHz around 14.1 MHz with one station 50 kHz above the middle.
        let mut levels = vec![-80.0; 401];
        levels[298..=302].fill(-20.0);
        feed("test 1", 14.0e6, 14.2e6, levels);
        let mut receiver = connect(&address("test 1")).unwrap();
        assert_eq!(receiver.info.rates[0].width, 200_000);
        assert_eq!(receiver.info.rates[0].rate, 480_000);
        let reach = receiver.control.reach().unwrap();
        assert_eq!(reach.centers, (14.1e6, 14.1e6));
        let (mut all, mut samples) = (Vec::<Complex32>::new(), Vec::new());
        for _ in 0..20 {
            receiver.stream.read(&mut samples).unwrap();
            all.extend(&samples);
        }
        assert!(all.iter().all(|s| s.norm() < 1.0));
        let there = power(&all, 480e3, 50e3);
        let beside = power(&all, 480e3, -50e3);
        assert!((50.0..70.0).contains(&(there - beside)), "{there} {beside}");

        receiver.control.close();
        assert!(receiver.stream.read(&mut samples).is_err());
    }

    #[test]
    fn follows_the_transceiver_and_ends_with_it() {
        feed("test 2", 7.0e6, 7.1e6, vec![-60.0; 100]);
        let mut receiver = connect(&address("test 2")).unwrap();
        let mut samples = Vec::new();
        receiver.stream.read(&mut samples).unwrap();
        feed("test 2", 14.0e6, 14.1e6, vec![-60.0; 100]);
        receiver.stream.read(&mut samples).unwrap();
        assert_eq!(receiver.control.reach().unwrap().centers.0, 14.05e6);
        // Ten times as wide.
        feed("test 2", 14.0e6, 15.0e6, vec![-60.0; 100]);
        assert!(receiver.stream.read(&mut samples).is_err());
        assert_eq!(
            connect(&address("test 2")).unwrap().info.rates[0].rate,
            1_920_000
        );
        end("test 2");
        assert!(receiver.stream.read(&mut samples).is_err());
        assert!(connect(&address("test 2")).is_err());
    }
}
