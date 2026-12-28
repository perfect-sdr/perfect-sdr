// SPDX-License-Identifier: MPL-2.0

//! Cuts the band into slices, so that many who receive something in it share the first and widest filter.

use num_complex::Complex32;

use crate::fir::dot;
use crate::{CHANNEL_RATE, Mode, lowpass_taps};

/// Between the middles of two slices, in Hz. Each has twice as many samples in a second, so they overlap.
const DISTANCE: f64 = CHANNEL_RATE as f64 / 2.0;
/// A slice is flat up to so far from its middle, in Hz, and nothing from outside falls into that part.
const FLAT: f64 = 100_000.0;
/// What a receiver needs to each side of its frequency for every mode but [`Mode::Wfm`], in Hz.
const NEEDS: f64 = 24_000.0;

/// A place on the dial for a filter that needs no memory: a slice can be cut from any piece of the band.
pub struct Slicer {
    taps: Vec<f32>,
    decimation: usize,
    /// One turn of the slowest shift.
    turn: Vec<Complex32>,
}

impl Slicer {
    /// `None` if there is nothing to gain. `rate` has to be a multiple of [`CHANNEL_RATE`].
    pub fn new(rate: u32) -> Option<Self> {
        if rate <= CHANNEL_RATE || !rate.is_multiple_of(CHANNEL_RATE) {
            return None;
        }
        let decimation = (rate / CHANNEL_RATE) as usize;
        let length = 2 * decimation;
        let angle = |i: usize| -std::f64::consts::TAU * i as f64 / length as f64;
        Some(Self {
            taps: lowpass_taps(rate as f32, 120_000.0, 40_000.0),
            decimation,
            turn: (0..length)
                .map(|i| Complex32::new(angle(i).cos() as f32, angle(i).sin() as f32))
                .collect(),
        })
    }

    /// How many slices there are.
    pub fn count(&self) -> usize {
        self.turn.len()
    }

    /// How many samples in front of a piece it needs.
    pub fn before(&self) -> usize {
        self.taps.len() - 1
    }

    /// The slice for a frequency relative to the middle of the band, and its own middle. `now` is the slice in use, which stays
    /// as long as it is good enough. `None` if the mode needs more than a slice.
    pub fn choose(&self, offset: f64, mode: Mode, now: Option<i32>) -> Option<(i32, f64)> {
        if mode == Mode::Wfm {
            return None;
        }
        let middle = |slice: i32| f64::from(slice) * DISTANCE;
        let is_good = |slice: &i32| (offset - middle(*slice)).abs() <= FLAT - NEEDS;
        let half = (self.count() / 2) as i32;
        let slice = now
            .filter(is_good)
            .unwrap_or_else(|| ((offset / DISTANCE).round() as i32).clamp(-half, half));
        Some((slice, middle(slice)))
    }

    /// The samples of a slice at [`CHANNEL_RATE`]. `samples` begins with those of [`Slicer::before`], and `first` is the number of
    /// the first one behind them, counted without a gap.
    pub fn cut(&self, samples: &[Complex32], first: u64, slice: i32) -> Vec<Complex32> {
        let count = self.count();
        let step = slice.rem_euclid(count as i32) as usize;
        let place = |i: usize| {
            let number =
                (first as usize % count + count * self.taps.len() + i - self.before()) % count;
            self.turn[number * step % count]
        };
        let turn: Vec<Complex32> = (0..count).map(place).collect();
        let mixed: Vec<Complex32> = samples
            .chunks(count)
            .flat_map(|chunk| chunk.iter().zip(&turn).map(|(x, t)| x * t))
            .collect();
        let late = (first % self.decimation as u64) as usize;
        let start = (self.decimation - late) % self.decimation;
        let windows = (start..).step_by(self.decimation);
        let windows = windows.map_while(|at| mixed.get(at..at + self.taps.len()));
        windows.map(|window| dot(window, &self.taps)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AUDIO_RATE, Demodulator};

    /// Stations in AM with a tone at these places, and noise.
    fn band(rate: u32, places: &[f64], seconds: f64) -> Vec<Complex32> {
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32 - 0.5
        };
        let count = (f64::from(rate) * seconds) as usize;
        let at = |hz: f64, i: usize| {
            let turns = (hz * i as f64 / f64::from(rate)).fract();
            Complex32::from_polar(0.05, (std::f64::consts::TAU * turns) as f32)
        };
        (0..count)
            .map(|i| {
                let hiss = Complex32::new(noise(), noise()) * 0.01;
                let tones = places
                    .iter()
                    .map(|&p| at(p, i) * 2.0 + at(p + 700.0, i) + at(p - 700.0, i));
                tones.sum::<Complex32>() + hiss
            })
            .collect()
    }

    /// What is left when the one is taken from the other, in dB below it.
    fn difference(a: &[f32], b: &[f32]) -> f32 {
        let power = |all: &mut dyn Iterator<Item = f32>| all.map(|x| x * x).sum::<f32>();
        let left = power(&mut a.iter().zip(b).map(|(x, y)| x - y));
        10.0 * (power(&mut a.iter().copied()) / left).log10()
    }

    /// In AM, because in the others the phase is another one, which nobody hears.
    #[test]
    fn sounds_like_the_whole_band() {
        for (rate, offset) in [
            (960_000, 7_300.0),
            (960_000, -339_000.0),
            (960_000, 478_000.0),
            (1_920_000, 181_000.0),
            (2_400_000, -1_100_500.0),
        ] {
            let samples = band(rate, &[offset, offset + 130_000.0, offset - 240_000.0], 0.6);
            let slicer = Slicer::new(rate).unwrap();
            let (slice, middle) = slicer.choose(offset, Mode::Am, None).unwrap();
            let mut whole = Demodulator::new(rate, Mode::Am);
            whole.set_offset(offset);
            let mut part = Demodulator::new(CHANNEL_RATE, Mode::Am);
            part.set_offset(offset - middle);
            let (mut wanted, mut got) = (Vec::new(), Vec::new());
            let mut kept = vec![Complex32::default(); slicer.before()];
            let (mut first, mut at, mut turn) = (0, 0, 0);
            while at < samples.len() {
                // Blocks may have any length.
                let length = [7_680, 1, 5_003, 16_384][turn % 4].min(samples.len() - at);
                let block = &samples[at..at + length];
                whole.process(block, &mut Vec::new());
                wanted.extend_from_slice(whole.plain());
                kept.extend_from_slice(block);
                part.process(&slicer.cut(&kept, first, slice), &mut Vec::new());
                got.extend_from_slice(part.plain());
                kept.drain(..length);
                (first, at, turn) = (first + length as u64, at + length, turn + 1);
            }
            assert!(wanted.len().abs_diff(got.len()) <= 1);
            let begin = AUDIO_RATE as usize / 5;
            let same = difference(&wanted[begin..], &got[begin..]);
            // The filters end at slightly different places, which is far below what can be heard.
            assert!(same > 40.0, "{rate} {offset}: {same} dB");
        }
    }

    #[test]
    fn a_slice_stays_until_it_is_too_far_away() {
        let slicer = Slicer::new(960_000).unwrap();
        let choose = |offset, now| slicer.choose(offset, Mode::Usb, now).unwrap().0;
        assert_eq!(choose(59_000.0, None), 0);
        assert_eq!(choose(61_000.0, None), 1);
        assert_eq!(choose(61_000.0, Some(0)), 0);
        assert_eq!(choose(80_000.0, Some(0)), 1);
        assert_eq!(slicer.choose(0.0, Mode::Wfm, None), None);
        assert!(Slicer::new(CHANNEL_RATE).is_none());
    }
}
