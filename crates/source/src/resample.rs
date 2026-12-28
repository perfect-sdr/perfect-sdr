// SPDX-License-Identifier: MPL-2.0

//! Changes the sample rate by any fraction.

use std::f64::consts::PI;

use num_complex::Complex32;

/// Length of the filter in samples of the lower rate.
const TAPS: f64 = 64.0;
/// Shape of the window for 80 dB between what is kept and what is not.
const BETA: f64 = 7.86;

/// Makes `up` samples of every `down`. What does not fit into the lower rate is filtered out.
pub(crate) struct Resampler {
    up: usize,
    down: usize,
    /// One filter for each position between two samples, one after the other.
    filters: Vec<f32>,
    taps: usize,
    /// Which of them is next.
    phase: usize,
    /// Samples that are needed again.
    kept: Vec<Complex32>,
}

impl Resampler {
    /// Whether the filter from one rate to the other is of a reasonable size. With rates that no real radio has, it would
    /// not fit into the memory.
    pub fn is_possible(from: u64, to: u64) -> bool {
        const MOST: f64 = (1 << 22) as f64;
        if from == 0 || to == 0 {
            return false;
        }
        let up = (to / gcd(from, to)) as f64;
        up * (TAPS * (from as f64 / to as f64).max(1.0)) <= MOST
    }

    pub fn new(from: u64, to: u64) -> Self {
        let common = gcd(from, to);
        let (up, down) = ((to / common) as usize, (from / common) as usize);
        // In parts of the old rate.
        let lower = (up as f64 / down as f64).min(1.0);
        let taps = (TAPS / lower).ceil() as usize;
        // The filter ends where the lower rate does.
        let edge = lower * (0.5 - 2.5 / TAPS);
        let middle = taps as f64 / 2.0;
        let mut filters = Vec::with_capacity(up * taps);
        for phase in 0..up {
            let late = phase as f64 / up as f64;
            // The newest sample is the last one.
            let filter: Vec<f64> = (0..taps)
                .map(|i| {
                    let t = i as f64 + 1.0 - middle - late;
                    2.0 * edge * sinc(2.0 * edge * t) * window(t / middle)
                })
                .collect();
            let sum: f64 = filter.iter().sum();
            filters.extend(filter.iter().map(|x| (x / sum) as f32));
        }
        Self {
            up,
            down,
            filters,
            taps,
            phase: 0,
            kept: vec![Complex32::ZERO; taps - 1],
        }
    }

    /// Adds the new samples to `output`.
    pub fn process(&mut self, input: &[Complex32], output: &mut Vec<Complex32>) {
        if self.up == self.down {
            output.extend_from_slice(input);
            return;
        }
        self.kept.extend_from_slice(input);
        let mut at = 0;
        while at + self.taps <= self.kept.len() {
            let filter = &self.filters[self.phase * self.taps..][..self.taps];
            let samples = &self.kept[at..at + self.taps];
            output.push(sum(samples, filter));
            self.phase += self.down;
            at += self.phase / self.up;
            self.phase %= self.up;
        }
        // It may go on behind the end of what has arrived, but never by a whole filter.
        self.kept.drain(..at.min(self.kept.len()));
    }
}

/// The sum of all products. In groups, so that the compiler can work on several at once.
fn sum(samples: &[Complex32], filter: &[f32]) -> Complex32 {
    const GROUP: usize = 8;
    let (samples, last_samples) = samples.as_chunks::<GROUP>();
    let (filter, last_filter) = filter.as_chunks::<GROUP>();
    let (mut re, mut im) = ([0.0f32; GROUP], [0.0f32; GROUP]);
    for (x, k) in samples.iter().zip(filter) {
        for i in 0..GROUP {
            re[i] += x[i].re * k[i];
            im[i] += x[i].im * k[i];
        }
    }
    let first = Complex32::new(re.iter().sum(), im.iter().sum());
    let last = last_samples.iter().zip(last_filter);
    last.fold(first, |sum, (x, k)| sum + x * k)
}

/// One side of a filter that halves the band, without its middle, which is 0.5, and without the zeros at every second
/// place. From the outside to the middle. `pass` is the part of the incoming rate that is needed on each side of 0 Hz.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(crate) fn half_band(pass: f64) -> Vec<f32> {
    // 80 dB, as above.
    let length = 72.0 / (14.36 * (0.5 - 2.0 * pass));
    let pairs = (length / 4.0).ceil() as usize + 1;
    let reach = 2.0 * pairs as f64;
    let side = (0..pairs).map(|i| {
        let t = reach - 1.0 - 2.0 * i as f64;
        0.5 * sinc(0.5 * t) * window(t / reach)
    });
    let side: Vec<f64> = side.collect();
    // Together with the other side it is as much as the middle.
    let sum: f64 = side.iter().sum();
    side.iter().map(|x| (x * 0.25 / sum) as f32).collect()
}

/// Halves the sample rate. Only good for the middle of the band, where nothing of the outer part must appear.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
struct Half {
    /// See [`half_band`].
    side: Vec<f32>,
    kept: Vec<Complex32>,
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
impl Half {
    fn new(pass: f64) -> Self {
        let side = half_band(pass);
        Self {
            kept: vec![Complex32::ZERO; 4 * side.len() - 2],
            side,
        }
    }

    fn process(&mut self, input: &[Complex32], output: &mut Vec<Complex32>) {
        self.kept.extend_from_slice(input);
        let taps = 4 * self.side.len() - 1;
        let mut at = 0;
        while at + taps <= self.kept.len() {
            let samples = &self.kept[at..at + taps];
            let mut sum = samples[taps / 2] * 0.5;
            for (i, k) in self.side.iter().enumerate() {
                sum += (samples[2 * i] + samples[taps - 1 - 2 * i]) * k;
            }
            output.push(sum);
            at += 2;
        }
        self.kept.drain(..at);
    }
}

/// Makes a lower rate of a high one. As long as there is much too much, the rate is halved with short filters.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(crate) struct Narrower {
    halves: Vec<Half>,
    rest: Resampler,
    buffers: [Vec<Complex32>; 2],
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
impl Narrower {
    pub fn new(from: u32, to: u32) -> Self {
        let (mut from, to) = (u64::from(from), u64::from(to));
        let mut halves = Vec::new();
        while from.is_multiple_of(2) && from >= 3 * to {
            halves.push(Half::new(0.5 * to as f64 / from as f64));
            from /= 2;
        }
        Self {
            halves,
            rest: Resampler::new(from, to),
            buffers: Default::default(),
        }
    }

    /// Adds the new samples to `output`.
    pub fn process(&mut self, input: &[Complex32], output: &mut Vec<Complex32>) {
        let [done, next] = &mut self.buffers;
        done.clear();
        let mut halves = self.halves.iter_mut();
        let Some(first) = halves.next() else {
            return self.rest.process(input, output);
        };
        first.process(input, done);
        for half in halves {
            next.clear();
            half.process(done, next);
            std::mem::swap(done, next);
        }
        self.rest.process(done, output);
    }
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

pub(crate) fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// The Kaiser window from -1 to 1.
pub(crate) fn window(x: f64) -> f64 {
    if x.abs() > 1.0 {
        return 0.0;
    }
    bessel(BETA * (1.0 - x * x).sqrt()) / bessel(BETA)
}

/// The modified Bessel function of order zero.
fn bessel(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..40 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: f64, hz: f64, count: usize) -> Vec<Complex32> {
        let turn = |i: usize| (i as f64 * hz / rate).fract() * 2.0 * PI;
        (0..count)
            .map(|i| Complex32::new(turn(i).cos() as f32, turn(i).sin() as f32))
            .collect()
    }

    /// Level of a tone after the change, and of everything else, in dB.
    fn measured(from: u64, to: u64, hz: f64) -> (f64, f64) {
        let mut resampler = Resampler::new(from, to);
        measured_with(from, to, hz, |input, output| {
            resampler.process(input, output)
        })
    }

    fn measured_with(
        from: u64,
        to: u64,
        hz: f64,
        mut change: impl FnMut(&[Complex32], &mut Vec<Complex32>),
    ) -> (f64, f64) {
        let mut output = Vec::new();
        // In blocks of an odd size, as they come from a network.
        for block in tone(from as f64, hz, from as usize / 20).chunks(1237) {
            change(block, &mut output);
        }
        let expected = to as f64 / 20.0;
        assert!((output.len() as f64 - expected).abs() < 100.0);
        let output = &output[200..];
        let wanted = tone(to as f64, hz, output.len());
        let count = output.len() as f64;
        let both = || output.iter().zip(&wanted);
        // With f32 the sum of so many numbers is not exact enough.
        let same = both().fold((0.0, 0.0), |sum, (a, b)| {
            let turned = a * b.conj();
            (sum.0 + f64::from(turned.re), sum.1 + f64::from(turned.im))
        });
        let same = Complex32::new((same.0 / count) as f32, (same.1 / count) as f32);
        let rest: f64 = both()
            .map(|(a, b)| f64::from((a - b * same).norm_sqr()))
            .sum();
        let db = |x: f64| 10.0 * x.max(1e-12).log10();
        (db(f64::from(same.norm_sqr())), db(rest / count))
    }

    #[test]
    fn keeps_the_band_and_nothing_else() {
        for (from, to) in [
            (2_500_000, 2_400_000),
            (768_000, 720_000),
            (600_000, 720_000),
            (737_500, 720_000),
            (300_000, 480_000),
            (1_200_000, 1_200_000),
        ] {
            let lower = from.min(to) as f64;
            for part in [-0.42, -0.1, 0.0, 0.2, 0.42] {
                let (level, rest) = measured(from, to, lower * part);
                assert!(level.abs() < 0.2, "{from} to {to} at {part}: {level}");
                assert!(rest < -70.0, "{from} to {to} at {part}: {rest}");
            }
        }
        // It would appear at another place.
        let (_, rest) = measured(2_500_000, 2_400_000, 1_220_000.0);
        assert!(rest < -55.0, "{rest}");
    }

    #[test]
    fn narrows_in_steps() {
        for (from, to) in [
            (4_800_000, 960_000),
            (4_800_000, 2_400_000),
            (10_000_000, 1_920_000),
            (10_000_000, 960_000),
            (12_000_000, 960_000),
        ] {
            let measured = |hz: f64| {
                let mut narrower = Narrower::new(from, to);
                let (from, to) = (u64::from(from), u64::from(to));
                measured_with(from, to, hz, |input, output| {
                    narrower.process(input, output)
                })
            };
            for part in [-0.42, 0.0, 0.2, 0.42] {
                let (level, rest) = measured(f64::from(to) * part);
                assert!(level.abs() < 0.2, "{from} to {to} at {part}: {level}");
                assert!(rest < -70.0, "{from} to {to} at {part}: {rest}");
            }
            // From outside, where halving would put it into the band.
            for away in [0.52, 0.8, 1.1, 1.9, 2.4] {
                let hz = f64::from(to) * away;
                if hz < f64::from(from) / 2.0 {
                    let (_, rest) = measured(hz);
                    assert!(rest < -55.0, "{from} to {to} at {away}: {rest}");
                }
            }
        }
    }
}
