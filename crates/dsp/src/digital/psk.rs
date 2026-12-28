// SPDX-License-Identifier: MPL-2.0

//! PSK31 and its faster relatives: every bit is a turn of the phase, or none. Made from "PSK31 Spec" of the ARRL.

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

use num_complex::Complex32;

use super::fec::Viterbi;
use super::front::Tuner;
use super::varicode;
use super::{Decode, Tuning};
use crate::DecimatingFir;

/// Samples in a symbol.
const SAMPLES: usize = 16;
/// The turn in quarters of a circle for each run of five bits, the oldest of which is the highest one.
pub(super) const TURNS: [u8; 32] = [
    2, 1, 3, 0, 3, 0, 2, 1, 0, 3, 1, 2, 1, 2, 0, 3, 1, 2, 0, 3, 0, 3, 1, 2, 3, 0, 2, 1, 2, 1, 3, 0,
];
/// Turns that are shown to somebody who tunes.
const SHOWN: usize = 48;
/// Symbols in a row that have to idle before the sender is judged.
const IDLE: usize = 24;
/// Noise that is stronger than this part of the signal hides how clean it is.
const HIDDEN: f32 = 0.003;
/// Longer than any code.
const LONGEST: u32 = 12;

pub(super) struct Psk {
    /// Four directions and a code that repairs errors, instead of two.
    has_four: bool,
    baud: f64,
    hz: f64,
    tuner: Tuner,
    shape: DecimatingFir<Complex32>,
    slow: Vec<Complex32>,
    shaped: Vec<Complex32>,
    /// The last samples, for the place between two of them.
    before: [Complex32; 2],
    /// The rhythm in which the power goes up and down.
    beat: Complex32,
    count: usize,
    next: f32,
    last: Complex32,
    /// How well all turns agree, with their size taken away.
    order: Complex32,
    power: f32,
    drift: f32,
    viterbi: Viterbi,
    letters: Letters,
    follows: bool,
    turns: VecDeque<Complex32>,
    /// Turns by a half circle in a row, the samples of that time, and what they said about the sender.
    idle: usize,
    kept: VecDeque<Complex32>,
    imd: Option<f32>,
}

/// Puts the bits together to characters.
#[derive(Default)]
struct Letters {
    code: u32,
    length: u32,
    /// How many of the last codes exist, 0 to 1.
    sense: f32,
}

impl Letters {
    fn push(&mut self, bit: bool, text: &mut String) {
        self.code = self.code << 1 | u32::from(bit);
        self.length = (self.length + 1).min(32);
        let is_end = self.code & 3 == 0;
        if self.length > LONGEST + 2 && !is_end {
            // The carrier stands still, or this is nothing.
            self.sense -= self.sense / 16.0;
            self.length = LONGEST + 3;
            self.code &= 0x3fff;
        }
        if !is_end {
            return;
        }
        let code = self.code >> 2;
        if code != 0 {
            let letter = (self.length <= LONGEST + 2)
                .then(|| varicode::PSK.iter().position(|c| u32::from(*c) == code))
                .flatten();
            let found = if letter.is_some() { 1.0 } else { 0.0 };
            self.sense += (found - self.sense) / 6.0;
            text.extend(letter.map(|l| l as u8 as char));
        } else {
            // The pause between two overs.
            self.sense += (1.0 - self.sense) / 40.0;
        }
        (self.code, self.length) = (0, 0);
    }
}

/// How strong the sender is at this distance from the middle of a symbol, whose length is 1.
pub(super) fn pulse(t: f32) -> f32 {
    if t.abs() < 1.0 {
        0.5 + 0.5 * (PI * t).cos()
    } else {
        0.0
    }
}

/// Lets as little noise through as possible without mixing a symbol with its neighbours.
fn taps() -> Vec<f32> {
    let n = SAMPLES as i32;
    // The pulse meets itself one symbol later with a sixth of its strength. These parts take that back.
    let parts = [
        (0, 1.060_7),
        (1, -0.182),
        (-1, -0.182),
        (2, 0.031_2),
        (-2, 0.031_2),
    ];
    let mut taps: Vec<f32> = (-3 * n..=3 * n)
        .map(|i| {
            let part = |(k, share): (i32, f32)| share * pulse((i - k * n) as f32 / n as f32);
            parts.into_iter().map(part).sum()
        })
        .collect();
    let sum: f32 = taps.iter().sum();
    taps.iter_mut().for_each(|t| *t /= sum);
    taps
}

impl Psk {
    pub fn new(from: f64, hz: f64, baud: f64, has_four: bool) -> Self {
        Self {
            has_four,
            baud,
            hz,
            tuner: Tuner::new(from, hz, 1.6 * baud as f32, SAMPLES as f64 * baud),
            shape: DecimatingFir::new(taps(), 1),
            slow: Vec::new(),
            shaped: Vec::new(),
            before: Default::default(),
            beat: Complex32::default(),
            count: 0,
            next: SAMPLES as f32,
            last: Complex32::default(),
            order: Complex32::default(),
            power: 0.0,
            drift: 0.0,
            viterbi: Viterbi::new(5),
            letters: Letters::default(),
            follows: true,
            turns: VecDeque::new(),
            idle: 0,
            kept: VecDeque::new(),
            imd: None,
        }
    }

    /// While nothing is typed, every turn is a half circle, and only two tones are sent, half of the symbol rate to each
    /// side. `off` is how far the signal is from where it is taken to be, in parts of the symbol rate. An amplifier that is driven too hard adds others, first at three times that distance.
    fn judge(&mut self, turn: Complex32, off: f32) {
        self.idle = if turn.re < 0.0 { self.idle + 1 } else { 0 };
        if self.idle < IDLE || !self.idle.is_multiple_of(IDLE / 2) || self.order.norm() < 0.45 {
            return;
        }
        let count = self.kept.len() as f32;
        let power = |place: f32| {
            let step = -TAU * (place + off) / SAMPLES as f32;
            let sum: Complex32 = (self.kept.iter().enumerate())
                .map(|(i, x)| {
                    let window = 0.5 - 0.5 * (TAU * i as f32 / count).cos();
                    x * Complex32::from_polar(window, step * i as f32)
                })
                .sum();
            sum.norm_sqr()
        };
        let wanted = (power(-0.5) + power(0.5)) / 2.0;
        let unwanted = (power(-1.5) + power(1.5)) / 2.0;
        // Between those tones there is only noise.
        let noise = (power(-1.0) + power(1.0)) / 2.0;
        self.imd = (noise < HIDDEN * wanted)
            .then(|| crate::power_db((unwanted - noise).max(0.0) / wanted).max(-50.0));
    }

    fn symbol(&mut self, x: Complex32, text: &mut String) {
        let turn = x * self.last.conj();
        self.last = x;
        self.power += (x.norm_sqr() - self.power) / 32.0;
        let size = turn.norm();
        if size <= 0.0 {
            return;
        }
        if self.turns.len() == SHOWN {
            self.turns.pop_front();
        }
        self.turns.push_back(turn / self.power.max(1e-20));
        let turn = turn / size;
        // All directions fall together if the turn is taken two or four times.
        let twice = turn * turn;
        let (all, times) = match self.has_four {
            true => (twice * twice, 4.0),
            false => (twice, 2.0),
        };
        self.order += (all - self.order) / 32.0;
        let off = self.order.arg() / times;
        if self.follows && self.order.norm() > 0.4 {
            // Slowly, and only as far as it is still the same station.
            let hz = off / TAU * self.baud as f32;
            self.drift =
                (self.drift + 0.03 * hz).clamp(-0.6 * self.baud as f32, 0.6 * self.baud as f32);
            self.tuner.tune(self.hz + f64::from(self.drift));
        }
        let turn = turn * Complex32::from_polar(1.0, -off);
        if !self.has_four {
            self.judge(turn, off / TAU);
            self.letters.push(turn.re > 0.0, text);
            return;
        }
        let fit = |last: u32| {
            // Here the newest bit is the highest one, in the table the lowest.
            let place = (last.reverse_bits() >> 27) as usize;
            let there = Complex32::from_polar(1.0, f32::from(TURNS[place]) * PI / 2.0);
            (turn * there.conj()).re
        };
        if let Some(bit) = self.viterbi.step(1.0, fit) {
            self.letters.push(bit, text);
        }
    }
}

impl Decode for Psk {
    fn process(&mut self, input: &[Complex32], text: &mut String) {
        self.slow.clear();
        self.tuner.process(input, &mut self.slow);
        let mut shaped = std::mem::take(&mut self.shaped);
        shaped.clear();
        self.shape.process(&self.slow, &mut shaped);
        if !self.has_four {
            self.kept.extend(&self.slow);
            let old = self.kept.len().saturating_sub(IDLE * SAMPLES);
            self.kept.drain(..old);
        }
        for x in &shaped {
            let place = (self.count % SAMPLES) as f32;
            self.count += 1;
            let turn = -TAU * place / SAMPLES as f32;
            let power = x.norm_sqr();
            self.beat += (Complex32::from_polar(power, turn) - self.beat) / (24 * SAMPLES) as f32;
            self.next -= 1.0;
            if self.next <= 0.0 {
                // Between the last two samples.
                let t = (1.0 + self.next).clamp(0.0, 1.0);
                let middle = self.before[1] * (1.0 - t) + x * t;
                self.symbol(middle, text);
                // The power is highest in the middle of the symbols.
                let top = (-self.beat.arg() / TAU * SAMPLES as f32).rem_euclid(SAMPLES as f32);
                let now = place - 1.0 + t;
                let half = SAMPLES as f32 / 2.0;
                let late = (top - now + half).rem_euclid(SAMPLES as f32) - half;
                self.next += SAMPLES as f32 + (0.2 * late).clamp(-1.5, 1.5);
            }
            self.before = [self.before[1], *x];
        }
        self.shaped = shaped;
    }

    fn quality(&self) -> f32 {
        let fit = match self.has_four {
            // Beside the signal the turns agree too, but the code does not fit. In noise it reaches 0.72.
            true => {
                let code = (self.viterbi.quality - 0.6) / 0.25;
                (1.5 * self.order.norm()).min(1.0) * code.clamp(0.0, 1.0)
            }
            false => self.order.norm(),
        };
        fit * self.letters.sense
    }

    fn found(&self) -> f64 {
        self.hz + f64::from(self.drift)
    }

    fn power(&self) -> f32 {
        self.power
    }

    fn imd(&self) -> Option<f32> {
        self.imd
    }

    fn tuning(&self) -> Tuning {
        Tuning::Turns(self.turns.iter().copied().collect())
    }

    fn follow(&mut self, on: bool) {
        self.follows = on;
    }
}
