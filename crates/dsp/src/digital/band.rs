// SPDX-License-Identifier: MPL-2.0

//! Reads all signals of one mode that are in the band at the same time.

use std::f32::consts::TAU;
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::receiver::Receiver;
use super::{Kind, Mode, RATE};

/// Points of the spectrum in which signals are looked for: 5.9 Hz each.
const SIZE: usize = 8_192;
/// Only this part of the band is looked at, in Hz to each side. The rest has the edge of a filter.
pub const REACH: f64 = 20_000.0;
/// A signal is so much stronger than the band around it, as a power.
const CLEAR: f32 = 4.0;

/// A signal in the band.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    /// Stays the same as long as the signal is there.
    pub number: u64,
    pub hz: f64,
    pub text: String,
    pub quality: f32,
}

struct Heard {
    number: u64,
    receiver: Receiver,
    hz: f64,
    /// Samples since it was read.
    silent: usize,
    was_read: bool,
}

pub struct Band {
    mode: Mode,
    is_reversed: bool,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    waiting: Vec<Complex32>,
    powers: Vec<f32>,
    spectra: usize,
    heard: Vec<Heard>,
    next: u64,
}

impl Band {
    pub fn new(mode: Mode, is_reversed: bool) -> Self {
        Self {
            mode,
            is_reversed,
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            window: (0..SIZE)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / SIZE as f32).cos())
                .collect(),
            waiting: Vec::new(),
            powers: vec![0.0; SIZE],
            spectra: 0,
            heard: Vec::new(),
            next: 0,
        }
    }

    /// Whether there is something to read for this mode. Pictures of text have to be looked at one by one.
    pub fn is_possible(mode: Mode) -> bool {
        !mode.is_picture()
    }

    /// How many are read at the same time. Wide ones take more work, and there is less room for them.
    fn most(&self) -> usize {
        ((4_000.0 / self.mode.width()) as usize).clamp(4, 24)
    }

    /// The whole band has moved by so much: a signal that was at 0 Hz is now at `hz`.
    pub fn move_by(&mut self, hz: f64) {
        for heard in &mut self.heard {
            heard.hz += hz;
            heard.receiver.move_to(heard.hz);
        }
        self.heard.retain(|h| h.hz.abs() < REACH);
        self.powers.fill(0.0);
        self.waiting.clear();
        self.spectra = 0;
    }

    /// All that were read, the lowest first.
    pub fn stations(&self) -> Vec<Station> {
        let read = self.heard.iter().filter(|h| h.was_read);
        let mut all: Vec<Station> = read
            .map(|h| {
                let reading = h.receiver.reading();
                Station {
                    number: h.number,
                    hz: reading.found.unwrap_or(h.hz),
                    text: reading.text.clone(),
                    quality: reading.quality,
                }
            })
            .collect();
        all.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        all
    }

    /// Takes the next part of the band, at [`RATE`].
    pub fn process(&mut self, input: &[Complex32]) {
        for heard in &mut self.heard {
            heard.receiver.process(input);
            let is_locked = heard.receiver.reading().is_locked;
            heard.silent = if is_locked {
                0
            } else {
                heard.silent + input.len()
            };
            heard.was_read |= is_locked && !heard.receiver.reading().text.trim().is_empty();
        }
        // The slow modes need longer until they are read for the first time.
        let patience = match self.mode.kind() {
            Kind::Rtty { .. } | Kind::Psk { .. } => 10,
            _ => 45,
        };
        self.heard.retain(|h| {
            let patience = if h.was_read { 60 } else { patience };
            h.silent < patience * RATE as usize
        });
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
            if self.spectra == 9 {
                self.look();
                self.powers.fill(0.0);
                self.spectra = 0;
            }
        }
    }

    /// Looks for signals that are not read yet.
    fn look(&mut self) {
        let place = f64::from(RATE) / SIZE as f64;
        let width = ((self.mode.width() / place) as usize).max(3) | 1;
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
        let score: Vec<f32> = match self.mode.kind() {
            // Both tones have to be there.
            Kind::Rtty { baud, shift } => {
                let half = (shift / 2.0 / place).round() as usize;
                let own = ((baud / place) as usize).max(3) | 1;
                let tone = |i: usize| mean(i - half, own).min(mean(i + half, own));
                places.clone().map(tone).collect()
            }
            _ => places.clone().map(|i| mean(i, width)).collect(),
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
        for i in found {
            let hz = ((i + places.start) as f64 - SIZE as f64 / 2.0) * place;
            let is_known = self.heard.iter().any(|h| {
                let there = h.receiver.reading().found.unwrap_or(h.hz);
                (there - hz).abs() < 0.6 * self.mode.width()
            });
            if is_known || self.heard.len() >= self.most() {
                continue;
            }
            self.heard.push(Heard {
                number: self.next,
                receiver: Receiver::new(self.mode, hz, self.is_reversed),
                hz,
                silent: 0,
                was_read: false,
            });
            self.next += 1;
        }
    }
}
