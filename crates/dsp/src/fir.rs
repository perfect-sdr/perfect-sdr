// SPDX-License-Identifier: MPL-2.0

use std::f32::consts::PI;
use std::ops::{AddAssign, Mul};
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

/// Windowed-sinc low-pass filter with unity gain at DC.
///
/// `cutoff` is the middle of the transition band. The Blackman window gives about 74 dB of stopband rejection.
pub fn lowpass_taps(rate: f32, cutoff: f32, transition: f32) -> Vec<f32> {
    let len = ((5.5 * rate / transition).ceil() as usize) | 1;
    let mid = (len - 1) as f32 / 2.0;
    let fc = cutoff / rate;
    let mut taps: Vec<f32> = (0..len)
        .map(|i| {
            let x = i as f32 - mid;
            let sinc = if x == 0.0 {
                2.0 * fc
            } else {
                (2.0 * PI * fc * x).sin() / (PI * x)
            };
            let w = 2.0 * PI * i as f32 / (len - 1) as f32;
            sinc * (0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos())
        })
        .collect();
    let sum: f32 = taps.iter().sum();
    taps.iter_mut().for_each(|t| *t /= sum);
    taps
}

/// FIR filter that only computes the output samples it keeps.
pub struct DecimatingFir<T> {
    taps: Vec<f32>,
    decimation: usize,
    /// Unconsumed input, starting with the first sample the next output needs.
    buffer: Vec<T>,
}

impl<T: Copy + Default + AddAssign + Mul<f32, Output = T>> DecimatingFir<T> {
    /// `taps` must be symmetric, which every filter of [`lowpass_taps`] is.
    pub fn new(taps: Vec<f32>, decimation: usize) -> Self {
        assert!(decimation > 0 && !taps.is_empty());
        let buffer = vec![T::default(); taps.len() - 1];
        Self {
            taps,
            decimation,
            buffer,
        }
    }

    /// Changes what passes without a gap in the sound. The number of taps has to stay the same.
    pub fn set_taps(&mut self, taps: Vec<f32>) {
        assert_eq!(taps.len(), self.taps.len());
        self.taps = taps;
    }

    /// Filters `input` and appends the result to `output`. Blocks may have any length.
    pub fn process(&mut self, input: &[T], output: &mut Vec<T>) {
        self.buffer.extend_from_slice(input);
        let mut start = 0;
        while start + self.taps.len() <= self.buffer.len() {
            output.push(dot(
                &self.buffer[start..start + self.taps.len()],
                &self.taps,
            ));
            start += self.decimation;
        }
        // `start` can be past the end if the decimation exceeds the filter length.
        assert!(
            start <= self.buffer.len(),
            "decimation larger than the filter"
        );
        self.buffer.drain(..start);
    }
}

/// A long FIR filter for complex samples that keeps every one of them. It gives the same as [`DecimatingFir`], but works on whole
/// blocks in the frequency domain, which is several times as fast.
pub struct LongFir {
    taps: Vec<f32>,
    /// The input that the next output still needs.
    kept: Vec<Complex32>,
    planner: FftPlanner<f32>,
    /// The filter for the size in use, already divided by that size.
    ready: Option<Ready>,
    block: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

struct Ready {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    filter: Vec<Complex32>,
}

impl LongFir {
    /// `taps` must be symmetric, as for [`DecimatingFir`].
    pub fn new(taps: Vec<f32>) -> Self {
        assert!(!taps.is_empty());
        Self {
            kept: vec![Complex32::default(); taps.len() - 1],
            taps,
            planner: FftPlanner::new(),
            ready: None,
            block: Vec::new(),
            scratch: Vec::new(),
        }
    }

    /// Changes what passes without a gap in the sound. The number of taps has to stay the same.
    pub fn set_taps(&mut self, taps: Vec<f32>) {
        assert_eq!(taps.len(), self.taps.len());
        self.taps = taps;
        self.ready = None;
    }

    /// Filters `input` and appends the result to `output`, one for each. Blocks may have any length.
    pub fn process(&mut self, input: &[Complex32], output: &mut Vec<Complex32>) {
        let before = self.taps.len() - 1;
        self.kept.extend_from_slice(input);
        // Below that the way there and back takes longer.
        if self.taps.len() < 128 || input.len() < 32 {
            let windows = self.kept.windows(self.taps.len());
            output.extend(windows.map(|window| dot(window, &self.taps)));
        } else {
            // The smallest size for a usual block. A longer one is done in parts.
            let size = (before + input.len().min(2 * before)).next_power_of_two();
            let mut at = 0;
            while at < input.len() {
                let end = (at + size).min(self.kept.len());
                self.block.clear();
                self.block.extend_from_slice(&self.kept[at..end]);
                let count = end - at - before;
                self.block.resize(size, Complex32::default());
                self.turn(size);
                output.extend_from_slice(&self.block[before..before + count]);
                at += count;
            }
        }
        self.kept.drain(..input.len());
    }

    /// Filters the block in place. Its beginning is wrong, because it has nothing before it.
    fn turn(&mut self, size: usize) {
        let is_ready = self.ready.as_ref().is_some_and(|r| r.filter.len() == size);
        if !is_ready {
            let forward = self.planner.plan_fft_forward(size);
            let inverse = self.planner.plan_fft_inverse(size);
            let taps = self
                .taps
                .iter()
                .map(|t| Complex32::new(t / size as f32, 0.0));
            let mut filter: Vec<Complex32> = taps.collect();
            filter.resize(size, Complex32::default());
            forward.process(&mut filter);
            let need = forward
                .get_inplace_scratch_len()
                .max(inverse.get_inplace_scratch_len());
            self.scratch.resize(need, Complex32::default());
            self.ready = Some(Ready {
                forward,
                inverse,
                filter,
            });
        }
        let Some(ready) = &self.ready else {
            return;
        };
        ready
            .forward
            .process_with_scratch(&mut self.block, &mut self.scratch);
        for (x, h) in self.block.iter_mut().zip(&ready.filter) {
            *x *= h;
        }
        ready
            .inverse
            .process_with_scratch(&mut self.block, &mut self.scratch);
    }
}

/// Eight independent sums, which the compiler turns into SIMD code.
pub(crate) fn dot<T: Copy + Default + AddAssign + Mul<f32, Output = T>>(
    samples: &[T],
    taps: &[f32],
) -> T {
    let mut lanes = [T::default(); 8];
    let (s, t) = (samples.chunks_exact(8), taps.chunks_exact(8));
    let mut sum = T::default();
    for (&x, &h) in s.remainder().iter().zip(t.remainder()) {
        sum += x * h;
    }
    for (x, h) in s.zip(t) {
        for i in 0..8 {
            lanes[i] += x[i] * h[i];
        }
    }
    for lane in lanes {
        sum += lane;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain_at(freq: f32) -> f32 {
        let rate = 960_000.0;
        let mut fir = DecimatingFir::new(lowpass_taps(rate, 120_000.0, 40_000.0), 4);
        let input: Vec<f32> = (0..40_000)
            .map(|i| (2.0 * PI * ((freq * i as f32) % rate) / rate).sin())
            .collect();
        let mut out = Vec::new();
        fir.process(&input, &mut out);
        let tail = &out[1000..];
        (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32 * 2.0).sqrt()
    }

    #[test]
    fn passes_the_passband_and_rejects_aliases() {
        assert!((gain_at(50_000.0) - 1.0).abs() < 0.01);
        assert!(gain_at(150_000.0) < 0.001);
        assert!(gain_at(400_000.0) < 0.001);
    }

    #[test]
    fn the_fast_way_gives_the_same() {
        let input: Vec<Complex32> = (0..9000)
            .map(|i| ((i * 7919) % 1000) as f32 / 1000.0 - 0.5)
            .map(|x| Complex32::new(x, x * x - 0.1))
            .collect();
        for transition in [250.0, 1_000.0, 4_000.0] {
            let taps = |cutoff| lowpass_taps(48_000.0, cutoff, transition);
            let mut slow = DecimatingFir::new(taps(1_300.0), 1);
            let mut fast = LongFir::new(taps(1_300.0));
            let (mut wanted, mut got) = (Vec::new(), Vec::new());
            let mut left = input.as_slice();
            for length in [384, 1, 40, 0, 1300, 385, 6000, 384].iter().cycle() {
                let (block, rest) = left.split_at((*length).min(left.len()));
                slow.process(block, &mut wanted);
                fast.process(block, &mut got);
                left = rest;
                if rest.is_empty() {
                    break;
                }
                if *length == 40 {
                    slow.set_taps(taps(900.0));
                    fast.set_taps(taps(900.0));
                }
            }
            assert_eq!((wanted.len(), got.len()), (input.len(), input.len()));
            let away = wanted.iter().zip(&got).map(|(a, b)| (a - b).norm());
            let away = away.fold(0.0, f32::max);
            assert!(away < 2e-6, "{transition}: {away}");
        }
    }

    #[test]
    fn block_size_does_not_change_the_result() {
        let input: Vec<f32> = (0..5000)
            .map(|i| ((i * 7919) % 1000) as f32 / 1000.0)
            .collect();
        let taps = lowpass_taps(48_000.0, 5_000.0, 4_000.0);
        let (mut whole, mut parts) = (Vec::new(), Vec::new());
        DecimatingFir::new(taps.clone(), 5).process(&input, &mut whole);
        let mut fir = DecimatingFir::new(taps, 5);
        for block in input.chunks(37) {
            fir.process(block, &mut parts);
        }
        assert_eq!(whole, parts);
        assert_eq!(whole.len(), 1000);
    }
}
