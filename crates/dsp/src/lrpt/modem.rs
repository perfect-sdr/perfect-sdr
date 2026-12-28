// SPDX-License-Identifier: MPL-2.0

//! From samples to soft bits.
//!
//! Squared, offset QPSK has two lines, as far below and above twice its carrier as there are symbols per second. Their
//! place tells the frequency and the rate, their phases tell those of the carrier and of the symbols. This works in much
//! more noise than a decision for each symbol.

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};
use std::f64::consts::TAU as TAU64;
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::{RATE, REACH};
use crate::DecimatingFir;

/// Symbols per second, without and with an interleaver.
pub(super) const RATES: [u32; 2] = [72_000, 80_000];
/// How gently the spectrum of a symbol ends.
pub(super) const ROLL_OFF: f32 = 0.6;

/// Samples after which the phases are corrected.
const BLOCK: usize = 480;
const SECONDS: f32 = BLOCK as f32 / RATE as f32;
/// Samples of one spectrum of the search.
const SEARCH: usize = 1 << 14;
/// So many spectra make one attempt.
const LOOKS: usize = 4;
/// How far both lines have to stand out of the noise in the search.
const CLEAR: f32 = 4.5;
/// Of all power squared, this part is in the lines if there is a signal, and it is lost below the second value.
const IN: f32 = 0.035;
const OUT: f32 = 0.018;

/// The shape of a symbol, `t` in symbols: a root raised cosine.
pub(super) fn pulse(t: f32) -> f32 {
    let a = ROLL_OFF;
    if t.abs() < 1e-4 {
        return 1.0 - a + 4.0 * a / PI;
    }
    let edge = 4.0 * a * t;
    if (edge.abs() - 1.0).abs() < 1e-3 {
        let turn = PI / (4.0 * a);
        return a / 2f32.sqrt() * ((1.0 + 2.0 / PI) * turn.sin() + (1.0 - 2.0 / PI) * turn.cos());
    }
    ((PI * t * (1.0 - a)).sin() + edge * (PI * t * (1.0 + a)).cos())
        / (PI * t * (1.0 - edge * edge))
}

struct Search {
    fft: Arc<dyn Fft<f32>>,
    waiting: Vec<Complex32>,
    power: Vec<f32>,
    looks: usize,
}

impl Search {
    fn new() -> Self {
        Self {
            fft: FftPlanner::new().plan_fft_forward(SEARCH),
            waiting: Vec::with_capacity(SEARCH),
            power: vec![0.0; SEARCH],
            looks: 0,
        }
    }

    fn reset(&mut self) {
        self.waiting.clear();
        self.power.fill(0.0);
        self.looks = 0;
    }

    /// The frequency in Hz and the rate of a signal, once it is clear enough.
    fn look(&mut self, samples: &[Complex32]) -> Option<(f32, usize)> {
        let mut found = None;
        for x in samples {
            self.waiting.push(x * x);
            if self.waiting.len() < SEARCH {
                continue;
            }
            self.fft.process(&mut self.waiting);
            for (sum, x) in self.power.iter_mut().zip(&self.waiting) {
                *sum += x.norm_sqr();
            }
            self.waiting.clear();
            self.looks += 1;
            if self.looks == LOOKS {
                found = self.find();
                self.reset();
            }
        }
        found
    }

    fn find(&self) -> Option<(f32, usize)> {
        const STEP: f32 = RATE as f32 / SEARCH as f32;
        let at = |place: i32| self.power[place.rem_euclid(SEARCH as i32) as usize];
        let reach = (2.0 * REACH as f32 / STEP) as i32;
        let mut best = (CLEAR, 0.0, 0);
        for (which, rate) in RATES.iter().enumerate() {
            // How far each place stands out of its surroundings, below and above.
            let line = |side: f32| -> Vec<f32> {
                let middle = (side * *rate as f32 / STEP).round() as i32;
                let from = middle - reach - 34;
                let part: Vec<f32> = (from..=middle + reach + 34).map(at).collect();
                let mut sum: f32 = part[..65].iter().sum();
                let mut out = Vec::with_capacity(2 * reach as usize + 5);
                for i in 32..part.len() - 32 {
                    let peak = part[i];
                    out.push(peak * 64.0 / (sum - peak).max(1e-30));
                    if i + 33 < part.len() {
                        sum += part[i + 33] - part[i - 32];
                    }
                }
                out
            };
            let (low, high) = (line(-1.0), line(1.0));
            // The middle between them is counted in half steps.
            for (i, below) in low.iter().enumerate().take(low.len() - 2).skip(2) {
                for shift in 0..3 {
                    let j = i + shift - 1;
                    let clear = below.min(high[j]);
                    if clear > best.0 {
                        let place = (i + j) as f32 / 2.0 - (reach + 2) as f32;
                        best = (clear, place * STEP / 2.0, which);
                    }
                }
            }
        }
        (best.0 > CLEAR).then_some((best.1, best.2))
    }
}

/// Values between the samples.
struct Between {
    /// For each of 64 places between two samples.
    taps: Vec<[f32; 8]>,
}

impl Between {
    fn new() -> Self {
        let taps = (0..=64).map(|place| {
            let t = place as f32 / 64.0;
            let mut taps: [f32; 8] = std::array::from_fn(|i| {
                let x = i as f32 - 3.0 - t;
                let sinc = if x.abs() < 1e-5 {
                    1.0
                } else {
                    (PI * x).sin() / (PI * x)
                };
                sinc * (0.5 + 0.5 * (PI * x / 4.5).cos())
            });
            let sum: f32 = taps.iter().sum();
            taps.iter_mut().for_each(|t| *t /= sum);
            taps
        });
        Self {
            taps: taps.collect(),
        }
    }

    /// The value `t` samples behind the fourth of these eight.
    fn at(&self, samples: impl Iterator<Item = f32>, t: f32) -> f32 {
        let taps = &self.taps[(t.clamp(0.0, 1.0) * 64.0).round() as usize];
        samples.zip(taps).map(|(x, tap)| x * tap).sum()
    }
}

pub(super) struct Modem {
    search: Search,
    waiting: Vec<Complex32>,
    /// Phase of the carrier, and its change per sample.
    phase: f64,
    step: f64,
    filter: Option<DecimatingFir<Complex32>>,
    which: usize,
    /// Symbols until the next sample, and its change per sample. In the middle of a symbol it is a whole number in I,
    /// and in Q a half more.
    clock: f64,
    pace: f64,
    /// Half symbols that were read.
    halves: u64,
    between: Between,
    last: VecDeque<Complex32>,
    lines: f32,
    power: f32,
    /// The phases are being followed.
    locked: bool,
    /// They are right. It is only tried at first.
    is_sure: bool,
    /// Seconds since the search.
    age: f32,
    /// Mean of the amounts of the soft bits, and of their squares.
    amount: f32,
    square: f32,
}

impl Modem {
    pub fn new() -> Self {
        Self {
            search: Search::new(),
            waiting: Vec::new(),
            phase: 0.0,
            step: 0.0,
            filter: None,
            which: 0,
            clock: 0.0,
            pace: 0.0,
            halves: 0,
            between: Between::new(),
            last: VecDeque::from(vec![Complex32::default(); 8]),
            lines: 0.0,
            power: 0.0,
            locked: false,
            is_sure: false,
            age: 0.0,
            amount: 0.0,
            square: 0.0,
        }
    }

    /// 0 until a signal was found.
    pub fn symbols(&self) -> u32 {
        match self.filter {
            Some(_) => RATES[self.which],
            None => 0,
        }
    }

    pub fn is_locked(&self) -> bool {
        self.is_sure
    }

    pub fn offset(&self) -> f32 {
        (self.step / TAU64 * f64::from(RATE)) as f32
    }

    /// How far the soft bits are above the noise, in dB.
    pub fn quality(&self) -> f32 {
        if !self.is_sure {
            return 0.0;
        }
        let signal = self.amount * self.amount;
        let noise = (self.square - signal).max(signal * 1e-4).max(1e-20);
        10.0 * (signal / noise).max(1e-3).log10()
    }

    /// Appends the soft bits, I and Q by turns, with a mean amount near 1.
    pub fn process(&mut self, samples: &[Complex32], soft: &mut Vec<f32>) {
        if !self.locked
            && let Some((hz, which)) = self.search.look(samples)
        {
            self.tune(hz, which);
        }
        if self.filter.is_none() {
            return;
        }
        self.waiting.extend_from_slice(samples);
        let mut waiting = std::mem::take(&mut self.waiting);
        let whole = waiting.len() / BLOCK * BLOCK;
        for block in waiting[..whole].chunks(BLOCK) {
            self.block(block, soft);
        }
        waiting.drain(..whole);
        self.waiting = waiting;
    }

    fn tune(&mut self, hz: f32, which: usize) {
        self.step = f64::from(hz) / f64::from(RATE) * TAU64;
        if self.filter.is_none() || self.which != which {
            self.which = which;
            let symbol = RATE as f32 / RATES[which] as f32;
            let half = (6.0 * symbol) as i32;
            let mut taps: Vec<f32> = (-half..=half).map(|i| pulse(i as f32 / symbol)).collect();
            let sum: f32 = taps.iter().sum();
            taps.iter_mut().for_each(|t| *t /= sum);
            self.filter = Some(DecimatingFir::new(taps, 1));
            self.pace = f64::from(RATES[which]) / f64::from(RATE);
            (self.clock, self.halves) = (0.0, 0);
        }
        (self.locked, self.is_sure, self.age) = (true, false, 0.0);
        (self.lines, self.power) = (0.0, 0.0);
    }

    fn block(&mut self, block: &[Complex32], soft: &mut Vec<f32>) {
        let turn = Complex32::new(self.step.cos() as f32, -self.step.sin() as f32);
        let mut now = Complex32::from_polar(1.0, -self.phase as f32);
        let mixed: Vec<Complex32> = (block.iter())
            .map(|x| {
                let y = x * now;
                now *= turn;
                y
            })
            .collect();
        self.phase = (self.phase + self.step * block.len() as f64) % TAU64;
        let mut clean = Vec::with_capacity(block.len());
        if let Some(filter) = &mut self.filter {
            filter.process(&mixed, &mut clean);
        }

        // The two lines.
        let mut now = Complex32::from_polar(1.0, TAU * self.clock.fract() as f32);
        let turn = Complex32::from_polar(1.0, (TAU64 * self.pace) as f32);
        let (mut low, mut high) = (Complex32::default(), Complex32::default());
        let mut power = 0.0;
        for x in &clean {
            let square = x * x;
            high += square * now.conj();
            low += square * now;
            power += x.norm_sqr();
            now *= turn;
        }

        self.symbols_of(&clean, soft);

        // Both are positive if the phases are right.
        self.lines += (low.re + high.re - self.lines) * 0.02;
        self.power += (2.0 * power - self.power) * 0.02;
        let part = self.lines / self.power.max(1e-30);
        if !self.settled(part) {
            return;
        }
        let (low, high) = (low.arg(), high.arg());
        let carrier = f64::from((low + high) / 4.0);
        let clock = f64::from((high - low) / 2.0) / TAU64;
        self.phase += carrier * 0.17;
        self.step += carrier * 0.0144 / BLOCK as f64;
        self.clock += clock * 0.06;
        self.pace += clock * 0.0016 / BLOCK as f64;
        let usual = f64::from(RATES[self.which]) / f64::from(RATE);
        self.pace = self.pace.clamp(usual * 0.9997, usual * 1.0003);
        let limit = TAU64 * (REACH + 1_000.0) / f64::from(RATE);
        self.step = self.step.clamp(-limit, limit);
    }

    /// Whether the phases may be corrected.
    fn settled(&mut self, part: f32) -> bool {
        self.age += SECONDS;
        if self.is_sure {
            if part < OUT {
                (self.is_sure, self.locked) = (false, false);
                self.search.reset();
            }
        } else if part > IN {
            // Also when the signal comes back where it was.
            (self.is_sure, self.locked) = (true, true);
        } else if self.locked && self.age > 0.5 {
            self.locked = false;
            self.search.reset();
        }
        self.locked
    }

    /// Reads the middles of the symbols. Goes on at the same pace if the signal fades, so that nothing is displaced
    /// afterwards.
    fn symbols_of(&mut self, clean: &[Complex32], soft: &mut Vec<f32>) {
        for x in clean {
            self.last.pop_front();
            self.last.push_back(*x);
            // The fourth of the eight.
            let start = self.clock - 4.0 * self.pace;
            self.clock += self.pace;
            let next = self.halves as f64 / 2.0;
            if next > start + self.pace {
                continue;
            }
            let t = ((next - start) / self.pace) as f32;
            let value = match self.halves % 2 {
                0 => self.between.at(self.last.iter().map(|x| x.re), t),
                _ => self.between.at(self.last.iter().map(|x| x.im), t),
            };
            self.halves += 1;
            let part = if self.amount == 0.0 { 1.0 } else { 1e-3 };
            self.amount += (value.abs() - self.amount) * part;
            self.square += (value * value - self.square) * part;
            soft.push((value / self.amount.max(1e-20)).clamp(-4.0, 4.0));
        }
    }
}
