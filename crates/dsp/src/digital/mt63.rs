// SPDX-License-Identifier: MPL-2.0

//! MT63: 64 carriers at once, over all of which every character is spread. What "MT-63 Technical Description" by ZL1BPU
//! leaves open, the order in time and the shift between neighbours, was measured in recordings.

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::Decode;
use super::block::{letter, walsh};
use super::front::{PHASES, Tuner};

pub(super) const CARRIERS: usize = 64;
/// Samples per second for each Hz of the distance between two carriers.
const RATE: usize = 128;
/// Samples from one symbol to the next: 6.4 times the length that belongs to the distance of the carriers, over ten.
const SYMBOL: usize = 200;
const WINDOW: usize = 256;
const SIZE: usize = 512;
/// Places from one carrier to the next.
const STEP: usize = SIZE / RATE;
/// Tuned wrong by so many carriers it is still found.
const ASIDE: usize = 4;

/// How many symbols later a carrier sends its bit of a character.
pub(super) fn delay(carrier: usize, is_long: bool) -> usize {
    let (steps, length): (usize, usize) = match is_long {
        true => (carrier * (carrier + 1) / 2, 64),
        false => ((0..carrier).map(|i| 4 + i % 4).sum(), 32),
    };
    (length - steps % length) % length
}

pub(super) struct Mt63 {
    hz: f64,
    /// Between two carriers, in Hz.
    apart: f64,
    is_long: bool,
    tuner: Tuner,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    waiting: VecDeque<Complex32>,
    fresh: Vec<Complex32>,
    /// The spectra of the last symbol and a half, the newest last.
    past: VecDeque<Vec<Complex32>>,
    count: usize,
    /// How well the turns of all carriers agree, for each beginning and each place between two carriers.
    order: Vec<Complex32>,
    best: usize,
    lines: Vec<Line>,
    line: usize,
}

/// The bits of the last symbols, if the signal was tuned wrong in one certain way.
#[derive(Default)]
struct Line {
    bits: VecDeque<Vec<f32>>,
    fit: f32,
    pending: String,
}

impl Mt63 {
    /// `hz` is the middle and `width` 500, 1000 or 2000 Hz.
    pub fn new(from: f64, hz: f64, width: f64, is_long: bool) -> Self {
        let apart = width / CARRIERS as f64;
        let half = (CARRIERS / 2 + ASIDE + 1) as f64 * apart;
        Self {
            hz,
            apart,
            is_long,
            tuner: Tuner::new(from, hz, half as f32, RATE as f64 * apart),
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            window: (0..WINDOW)
                .map(|i| 0.5 - 0.5 * (TAU * (i as f32 + 0.5) / WINDOW as f32).cos())
                .collect(),
            waiting: VecDeque::new(),
            fresh: Vec::new(),
            past: VecDeque::new(),
            count: 0,
            order: vec![Complex32::default(); PHASES * STEP],
            best: 0,
            lines: (0..2 * (2 * ASIDE + 1)).map(|_| Line::default()).collect(),
            line: ASIDE,
        }
    }

    fn spectrum(&self) -> Vec<Complex32> {
        let mut block = vec![Complex32::default(); SIZE];
        for ((to, x), w) in block.iter_mut().zip(&self.waiting).zip(&self.window) {
            *to = x * w;
        }
        self.fft.process(&mut block);
        block.rotate_left(SIZE / 2);
        block
    }

    /// The turn of a carrier between two symbols, the second of which ended `ago` spectra before the newest.
    fn turn(&self, place: usize, ago: usize) -> Complex32 {
        let now = self.past.len() - 1 - ago;
        let turn = self.past[now][place] * self.past[now - PHASES][place].conj();
        // The carrier itself turns meanwhile.
        let rounds = (place as f32 - (SIZE / 2) as f32) * SYMBOL as f32 / SIZE as f32;
        turn * Complex32::from_polar(1.0, -TAU * rounds.fract())
    }

    fn first(aside: usize) -> usize {
        SIZE / 2 - (CARRIERS / 2 + ASIDE) * STEP + aside * STEP
    }

    fn step(&mut self) {
        let phase = self.count % PHASES;
        self.count += 1;
        if self.past.len() < PHASES + PHASES / 2 + 1 {
            return;
        }
        for fine in 0..STEP {
            let (mut sum, mut all) = (Complex32::default(), 1e-20f32);
            for carrier in 0..CARRIERS {
                let ago = if carrier % 2 == 0 { PHASES / 2 } else { 0 };
                let turn = self.turn(Self::first(ASIDE) + carrier * STEP + fine, ago);
                let size = turn.norm().max(1e-20);
                sum += turn * turn / size;
                all += size;
            }
            let order = &mut self.order[phase * STEP + fine];
            *order += (sum / all - *order) / 12.0;
        }
        if phase == 0 {
            let size = |i: usize| self.order[i].norm();
            let new = (0..self.order.len()).max_by(|a, b| size(*a).total_cmp(&size(*b)));
            if let Some(new) = new
                && size(new) > 1.05 * size(self.best)
            {
                // The other half of the symbol belongs to the odd carriers and is as good.
                self.best = new;
            }
        }
        let (own, fine) = (self.best / STEP, self.best % STEP);
        let half = match (phase + PHASES - own) % PHASES {
            0 => 0,
            n if n == PHASES / 2 => 1,
            _ => return,
        };
        let off = self.order[self.best].arg() / 2.0;
        let back = Complex32::from_polar(1.0, -off);
        for aside in 0..=2 * ASIDE {
            let bits: Vec<f32> = (0..CARRIERS)
                .map(|carrier| {
                    let ago = if carrier % 2 == 0 { PHASES / 2 } else { 0 };
                    let place = Self::first(aside) + carrier * STEP + fine;
                    let turn = self.turn(place, ago) * back;
                    turn.re / turn.norm().max(1e-20).sqrt()
                })
                .collect();
            let is_long = self.is_long;
            self.lines[half * (2 * ASIDE + 1) + aside].push(bits, is_long);
        }
    }
}

impl Line {
    fn push(&mut self, bits: Vec<f32>, is_long: bool) {
        let length = if is_long { 64 } else { 32 };
        self.bits.push_back(bits);
        if self.bits.len() < length {
            return;
        }
        let mut sent: Vec<f32> = (0..CARRIERS)
            .map(|c| self.bits[delay(c, is_long)][c])
            .collect();
        self.bits.pop_front();
        let power = sent.iter().map(|x| x * x).sum::<f32>().max(1e-20);
        walsh(&mut sent);
        let (code, value) = letter(&sent);
        self.fit += (value * value / (power * CARRIERS as f32) - self.fit) / 8.0;
        if code != 0 {
            self.pending.push(code as char);
        }
        if self.pending.len() > 40 {
            self.pending.remove(0);
        }
    }
}

impl Decode for Mt63 {
    fn process(&mut self, input: &[Complex32], text: &mut String) {
        self.fresh.clear();
        self.tuner.process(input, &mut self.fresh);
        self.waiting.extend(&self.fresh);
        while self.waiting.len() >= WINDOW {
            let spectrum = self.spectrum();
            self.past.push_back(spectrum);
            if self.past.len() > PHASES + PHASES / 2 + 1 {
                self.past.pop_front();
            }
            self.waiting.drain(..SYMBOL / PHASES);
            self.step();
        }
        let fit = |i: usize| self.lines[i].fit;
        let best = (0..self.lines.len()).max_by(|a, b| fit(*a).total_cmp(&fit(*b)));
        if let Some(best) = best
            && fit(best) > fit(self.line) + 0.05
        {
            self.line = best;
        }
        text.push_str(&std::mem::take(&mut self.lines[self.line].pending));
    }

    fn quality(&self) -> f32 {
        ((self.lines[self.line].fit - 0.16) / 0.3).clamp(0.0, 1.0)
    }

    fn found(&self) -> f64 {
        let aside = (self.line % (2 * ASIDE + 1)) as f64 - ASIDE as f64;
        let fine = (self.best % STEP) as f64 / STEP as f64;
        let turn = f64::from(self.order[self.best].arg() / 2.0 / (2.0 * PI));
        let baud = self.apart * RATE as f64 / SYMBOL as f64;
        self.hz + (aside + fine) * self.apart + turn * baud
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreads_over_the_whole_time() {
        for (is_long, length) in [(false, 32), (true, 64)] {
            let mut all: Vec<usize> = (0..CARRIERS).map(|c| delay(c, is_long)).collect();
            assert_eq!(all[0], 0);
            all.sort_unstable();
            all.dedup();
            assert!(all.len() > length / 3 && all.iter().all(|d| *d < length));
        }
    }
}
