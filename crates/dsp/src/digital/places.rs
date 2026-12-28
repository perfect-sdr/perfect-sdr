// SPDX-License-Identifier: MPL-2.0

//! Finds where in the band something is sent, whatever it says.

use std::f32::consts::TAU;
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::band::REACH;
use super::{Kind, Mode, RATE};

/// Points of the spectrum in which signals are looked for: 5.9 Hz each.
const SIZE: usize = 8_192;
/// Spectra that are added before there is a look at them, one and a half seconds.
const SPECTRA: usize = 9;
/// A signal is so much stronger than the band around it, as a power.
const CLEAR: f32 = 4.0;
/// Looks after which a place where nothing is sent any more is forgotten, ten seconds.
const FORGOTTEN: usize = 7;

pub struct Places {
    width: f64,
    /// Speed and distance of the tones, if there are two and both have to be there.
    tones: Option<(f64, f64)>,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    waiting: Vec<Complex32>,
    powers: Vec<f32>,
    spectra: usize,
    /// All that were seen, in Hz, and for how many looks they have been gone.
    seen: Vec<(f64, usize)>,
}

impl Places {
    /// Looks for signals of this mode, or for others that are as wide.
    pub fn new(mode: Mode) -> Self {
        let tones = match mode.kind() {
            Kind::Rtty { baud, shift } => Some((baud, shift)),
            _ => None,
        };
        Self {
            tones,
            ..Self::of_width(mode.width())
        }
    }

    pub fn of_width(width: f64) -> Self {
        Self {
            width,
            tones: None,
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            window: (0..SIZE)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / SIZE as f32).cos())
                .collect(),
            waiting: Vec::new(),
            powers: vec![0.0; SIZE],
            spectra: 0,
            seen: Vec::new(),
        }
    }

    /// The whole band has moved by so much: a signal that was at 0 Hz is now at `hz`.
    pub fn move_by(&mut self, hz: f64) {
        self.powers.fill(0.0);
        self.waiting.clear();
        self.spectra = 0;
        self.seen.iter_mut().for_each(|s| s.0 += hz);
        self.seen.retain(|s| s.0.abs() < REACH);
    }

    /// Where something was sent in the last seconds, the lowest first.
    pub fn seen(&self) -> Vec<f64> {
        self.seen.iter().map(|s| s.0).collect()
    }

    /// Takes the next part of the band, at [`RATE`]. Now and then it gives back what there is, the strongest first.
    pub fn process(&mut self, input: &[Complex32]) -> Option<Vec<f64>> {
        let mut found = None;
        self.waiting.extend_from_slice(input);
        while self.waiting.len() >= SIZE {
            let mut block: Vec<Complex32> = (self.waiting.iter().zip(&self.window))
                .map(|(x, w)| x * w)
                .collect();
            self.fft.process(&mut block);
            for (i, power) in self.powers.iter_mut().enumerate() {
                *power += block[(i + SIZE / 2) % SIZE].norm_sqr();
            }
            self.waiting.drain(..SIZE);
            self.spectra += 1;
            if self.spectra == SPECTRA {
                let new = self.look();
                self.remember(&new);
                found = Some(new);
                self.powers.fill(0.0);
                self.spectra = 0;
            }
        }
        found
    }

    fn remember(&mut self, new: &[f64]) {
        self.seen.iter_mut().for_each(|s| s.1 += 1);
        for hz in new {
            let near = |s: &&mut (f64, usize)| (s.0 - hz).abs() < 0.6 * self.width;
            match self.seen.iter_mut().find(near) {
                Some(old) => *old = (*hz, 0),
                None => self.seen.push((*hz, 0)),
            }
        }
        self.seen.retain(|s| s.1 < FORGOTTEN);
        self.seen.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    fn look(&self) -> Vec<f64> {
        let place = f64::from(RATE) / SIZE as f64;
        let width = ((self.width / place) as usize).max(3) | 1;
        let sums: Vec<f64> = std::iter::once(0.0)
            .chain(self.powers.iter().scan(0.0, |sum, p| {
                *sum += f64::from(*p);
                Some(*sum)
            }))
            .collect();
        let mean = |middle: usize, width: usize| {
            let from = middle.saturating_sub(width / 2);
            let to = (from + width).min(SIZE);
            ((sums[to] - sums[from]) / (to - from) as f64) as f32
        };
        let edge = ((REACH / place) as usize).min(SIZE / 2 - width);
        let places = SIZE / 2 - edge..SIZE / 2 + edge;
        let score: Vec<f32> = match self.tones {
            // Both tones have to be there.
            Some((baud, shift)) => {
                let half = (shift / 2.0 / place).round() as usize;
                let own = ((baud / place) as usize).max(3) | 1;
                let tone = |i: usize| mean(i - half, own).min(mean(i + half, own));
                places.clone().map(tone).collect()
            }
            None => places.clone().map(|i| mean(i, width)).collect(),
        };
        let mut sorted = self.powers[places.clone()].to_vec();
        sorted.sort_unstable_by(f32::total_cmp);
        // Also in a full band a fifth of it is free.
        let noise = sorted[sorted.len() / 5].max(1e-20) * 1.35;
        let mut found: Vec<usize> = (0..score.len())
            .filter(|i| {
                let near = i.saturating_sub(width / 2)..(i + width / 2 + 1).min(score.len());
                score[*i] > CLEAR * noise && score[near].iter().all(|s| *s <= score[*i])
            })
            .collect();
        found.sort_by(|a, b| score[*b].total_cmp(&score[*a]));
        // A strong signal has weak edges far around it, and they look like signals of their own.
        let strong: Vec<usize> = found.iter().take(8).copied().collect();
        found.retain(|i| {
            strong.iter().all(|s| {
                let far = s.abs_diff(*i) as f32 / width as f32;
                let part = 10f32.powf(-(2.0 + far / 2.0).min(5.0));
                s == i || score[*i] > part * score[*s]
            })
        });
        let hz = |i: usize| ((i + places.start) as f64 - SIZE as f64 / 2.0) * place;
        found.into_iter().map(hz).collect()
    }
}
