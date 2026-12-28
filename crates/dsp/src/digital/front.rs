// SPDX-License-Identifier: MPL-2.0

//! Cuts a narrow signal out of the band and shows how strong each tone in it is.

use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use crate::{DecimatingFir, lowpass_taps};

/// Moves a signal to zero, filters it and gives it any lower rate.
pub(crate) struct Tuner {
    now: Complex32,
    step: Complex32,
    fir: DecimatingFir<Complex32>,
    slow: Vec<Complex32>,
    /// The last four samples, between which it is interpolated.
    last: [Complex32; 4],
    /// Place of the next sample behind `last[1]`, and the distance to the one after it.
    place: f64,
    stride: f64,
    from: f64,
    /// Samples of the input by which the output is late.
    late: f64,
}

impl Tuner {
    /// `from` is the rate that comes in. `half` is how far the signal reaches to each side, in Hz.
    pub fn new(from: f64, hz: f64, half: f32, rate: f64) -> Self {
        // Four times as fast as needed, because the interpolation is only good for slow changes.
        let fastest = (from / (8.0 * half as f64).max(rate)).floor().max(1.0);
        let decimation = fastest as usize;
        let taps = lowpass_taps(from as f32, half * 1.25, (half * 0.5).max(12.0));
        let late = (taps.len() / 2 + 2 * decimation) as f64;
        let mut tuner = Self {
            now: Complex32::new(1.0, 0.0),
            step: Complex32::default(),
            fir: DecimatingFir::new(taps, decimation),
            slow: Vec::new(),
            last: Default::default(),
            place: 0.0,
            stride: from / decimation as f64 / rate,
            from,
            late,
        };
        tuner.tune(hz);
        tuner
    }

    /// Only cuts out a part of the band and makes it slower by a whole number.
    pub fn plain(hz: f64, half: f32, decimation: usize) -> Self {
        let from = super::RATE as f64;
        let mut tuner = Self::new(from, hz, half, from);
        let rate = from as f32 / decimation as f32;
        // What folds over into the edges is not used.
        let edge = (rate - 2.0 * half).max(0.2 * half);
        tuner.fir = DecimatingFir::new(lowpass_taps(from as f32, rate / 2.0, edge), decimation);
        tuner.stride = 1.0;
        tuner
    }

    /// By how many samples of the input the output is late, for one that was made with [`Self::new`].
    pub fn delay(&self) -> f64 {
        self.late
    }

    pub fn tune(&mut self, hz: f64) {
        let step = std::f64::consts::TAU * hz / self.from;
        self.step = Complex32::new(step.cos() as f32, -step.sin() as f32);
    }

    pub fn process(&mut self, input: &[Complex32], output: &mut Vec<Complex32>) {
        let mixed: Vec<Complex32> = input
            .iter()
            .map(|x| {
                let y = x * self.now;
                self.now *= self.step;
                y
            })
            .collect();
        self.now /= self.now.norm();
        self.slow.clear();
        self.fir.process(&mixed, &mut self.slow);
        for x in &self.slow {
            self.last.rotate_left(1);
            self.last[3] = *x;
            while self.place < 1.0 {
                output.push(cubic(&self.last, self.place as f32));
                self.place += self.stride;
            }
            self.place -= 1.0;
        }
    }
}

/// Between the second and the third of four samples.
fn cubic(x: &[Complex32; 4], t: f32) -> Complex32 {
    let a = (x[3] - x[0]) * 0.5 + (x[1] - x[2]) * 1.5;
    let b = x[0] - x[1] * 2.5 + x[2] * 2.0 - x[3] * 0.5;
    let c = (x[2] - x[0]) * 0.5;
    ((a * t + b) * t + c) * t + x[1]
}

/// Steps in which the beginning of a symbol is looked for.
pub(super) const PHASES: usize = 8;
/// Places between two tones that are as far apart as the symbol rate.
pub(super) const FINE: usize = 4;

/// Strength of all tones, [`PHASES`] times in every symbol.
pub(super) struct Tones {
    tuner: Tuner,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    size: usize,
    hop: usize,
    waiting: VecDeque<Complex32>,
    due: usize,
    fresh: Vec<Complex32>,
    row: Vec<f32>,
}

impl Tones {
    /// `from` is the rate that comes in, `half` is how far the tones reach to each side in Hz. `is_soft` is for tones that fade in and out over two symbols.
    pub fn new(from: f64, hz: f64, half: f32, baud: f64, is_soft: bool) -> Self {
        let samples = ((2.6 * half as f64 / baud).ceil() as usize)
            .next_power_of_two()
            .max(PHASES);
        let size = samples * FINE;
        let window: Vec<f32> = match is_soft {
            true => (0..2 * samples)
                .map(|i| 0.5 - 0.5 * (TAU * (i as f32 + 0.5) / (2 * samples) as f32).cos())
                .collect(),
            false => vec![1.0; samples],
        };
        Self {
            tuner: Tuner::new(from, hz, half, samples as f64 * baud),
            fft: FftPlanner::new().plan_fft_forward(size),
            size,
            hop: samples / PHASES,
            due: window.len(),
            waiting: VecDeque::new(),
            fresh: Vec::new(),
            row: vec![0.0; size],
            window,
        }
    }

    /// By how many samples of the input the rows are late.
    pub fn delay(&self) -> f64 {
        self.tuner.delay()
    }

    /// Place of the frequency that was tuned to.
    pub fn middle(&self) -> usize {
        self.size / 2
    }

    /// Calls `each` with the power at every place, the lowest frequency first.
    pub fn process(&mut self, input: &[Complex32], mut each: impl FnMut(&[f32])) {
        self.fresh.clear();
        self.tuner.process(input, &mut self.fresh);
        self.waiting.extend(&self.fresh);
        let mut block = vec![Complex32::default(); self.size];
        while self.waiting.len() >= self.due {
            block.fill(Complex32::default());
            for ((to, x), w) in block.iter_mut().zip(&self.waiting).zip(&self.window) {
                *to = x * w;
            }
            self.fft.process(&mut block);
            let half = self.size / 2;
            for (i, power) in self.row.iter_mut().enumerate() {
                *power = block[(i + half) % self.size].norm_sqr();
            }
            each(&self.row);
            self.waiting.drain(..self.hop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digital::RATE;

    fn tone(hz: f64, seconds: f64) -> Vec<Complex32> {
        (0..(RATE as f64 * seconds) as usize)
            .map(|i| {
                let turn = (hz * i as f64 / RATE as f64).fract() as f32;
                Complex32::from_polar(1.0, TAU * turn)
            })
            .collect()
    }

    #[test]
    fn cuts_out_a_tone_at_an_odd_rate() {
        let mut tuner = Tuner::new(48e3, 5_000.0, 200.0, 11.0 * 64.0);
        let mut slow = Vec::new();
        for block in tone(5_020.0, 1.0).chunks(777) {
            tuner.process(block, &mut slow);
        }
        assert!(slow.len().abs_diff(704) < 40, "{}", slow.len());
        let end = &slow[200..];
        for pair in end.windows(2) {
            let turn = (pair[1] * pair[0].conj()).arg() / TAU * 704.0;
            assert!((turn - 20.0).abs() < 0.5, "{turn}");
            assert!((pair[0].norm() - 1.0).abs() < 0.02, "{}", pair[0].norm());
        }
        let mut beside = Vec::new();
        let mut tuner = Tuner::new(48e3, 5_000.0, 200.0, 704.0);
        tuner.process(&tone(5_400.0, 1.0), &mut beside);
        assert!(beside[200..].iter().all(|x| x.norm() < 0.01));
    }

    #[test]
    fn finds_the_place_of_a_tone() {
        for is_soft in [false, true] {
            let mut tones = Tones::new(48e3, 1_000.0, 200.0, 15.625, is_soft);
            let middle = tones.middle();
            let mut rows = 0;
            tones.process(&tone(1_000.0 + 3.0 * 15.625, 2.0), |row| {
                rows += 1;
                if rows > 30 {
                    let best = (0..row.len()).max_by(|a, b| row[*a].total_cmp(&row[*b]));
                    assert_eq!(best, Some(middle + 3 * FINE));
                }
            });
            assert!(rows > 200, "{rows}");
        }
    }
}
