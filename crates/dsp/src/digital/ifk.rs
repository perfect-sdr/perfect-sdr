// SPDX-License-Identifier: MPL-2.0

//! DominoEX and THOR: what counts is how far a tone is from the one before. Made from "DominoEX Technical Information" by
//! ZL1BPU.

use num_complex::Complex32;

use super::Decode;
use super::front::{FINE, Tones};
use super::grip::Grip;
use super::mfsk::{Chain, length};
use super::varicode;

pub(super) const TONES: usize = 18;
/// Every tone is so much further than its digit says, so that no tone is sent twice.
pub(super) const FURTHER: usize = 2;
/// Tuned wrong by so many tones it is still found.
const ASIDE: usize = 6;

pub(super) struct Ifk {
    hz: f64,
    /// Places between two tones.
    step: usize,
    front: Tones,
    grip: Grip,
    last: Vec<f32>,
    digits: Vec<u8>,
    /// How clear the digits are.
    clear: f32,
    sense: f32,
    /// Only for THOR.
    chain: Option<Chain>,
}

impl Ifk {
    /// `double` is for the slow ones whose tones are twice as far apart. `has_code` is THOR.
    pub fn new(from: f64, hz: f64, baud: f64, double: bool, has_code: bool) -> Self {
        let step = if double { 2 } else { 1 };
        let half = ((TONES / 2 + ASIDE) * step) as f64 * baud;
        let front = Tones::new(from, hz, half as f32, baud, false);
        let reach = (TONES / 2 + ASIDE) * step * FINE - FINE;
        let step = step * FINE;
        Self {
            hz,
            step,
            grip: Grip::new(front.middle(), reach, step, 16.0),
            front,
            last: Vec::new(),
            digits: Vec::new(),
            clear: 0.0,
            sense: 0.0,
            chain: has_code.then(|| Chain::new(4, length(4, baud))),
        }
    }

    /// How well each of the 16 digits fits to two tones after each other.
    fn fits(last: &[f32], now: &[f32]) -> [f32; 16] {
        std::array::from_fn(|digit| {
            let up = digit + FURTHER;
            let mut most = 0.0f32;
            for (i, before) in last.iter().enumerate() {
                let above = now.get(i + up).copied().unwrap_or(0.0);
                let below = (i + up)
                    .checked_sub(TONES)
                    .and_then(|i| now.get(i))
                    .copied();
                most = most.max(before * above.max(below.unwrap_or(0.0)));
            }
            most.sqrt()
        })
    }

    fn digit(&mut self, digit: u8, text: &mut String) {
        if digit < 8 && !self.digits.is_empty() {
            let letter = varicode::DOMINO.iter().position(|c| **c == self.digits[..]);
            // The second alphabet, for a text that is sent in the pauses, begins with three digits too.
            let found = if letter.is_some() || self.digits.len() == 3 {
                1.0
            } else {
                0.0
            };
            self.sense += (found - self.sense) / 10.0;
            text.extend(letter.map(|l| l as u8 as char));
            self.digits.clear();
        }
        // Without a beginning there is nothing to add to.
        if digit < 8 || !self.digits.is_empty() && self.digits.len() < 4 {
            self.digits.push(digit);
        }
    }
}

impl Decode for Ifk {
    fn process(&mut self, input: &[Complex32], text: &mut String) {
        let mut symbols = Vec::new();
        let (grip, step) = (&mut self.grip, self.step);
        self.front.process(input, |row| {
            if let Some(first) = grip.push(row) {
                let count = (TONES + 2 * ASIDE).min((row.len() - first).div_ceil(step));
                symbols.push(
                    (0..count)
                        .map(|t| row[first + t * step])
                        .collect::<Vec<f32>>(),
                );
            }
        });
        for now in symbols {
            let fits = Self::fits(&self.last, &now);
            self.last = now;
            let all: f32 = fits.iter().sum::<f32>().max(1e-20);
            let best = (0..16)
                .max_by(|a, b| fits[*a].total_cmp(&fits[*b]))
                .unwrap_or(0);
            let second = (0..16)
                .filter(|i| *i != best)
                .map(|i| fits[i])
                .fold(0.0, f32::max);
            self.clear += ((fits[best] - second) / fits[best].max(1e-20) - self.clear) / 16.0;
            match &mut self.chain {
                None => self.digit(best as u8, text),
                Some(chain) => {
                    let mut bits: [f32; 4] = std::array::from_fn(|i| {
                        let bit = 3 - i;
                        let most = |side: usize| {
                            let fits = (0..16).filter(|d| d >> bit & 1 == side).map(|d| fits[d]);
                            fits.fold(0.0, f32::max)
                        };
                        (most(1) - most(0)) / all
                    });
                    _ = chain.push(&mut bits);
                    text.push_str(&chain.take());
                }
            }
        }
    }

    fn quality(&self) -> f32 {
        match &self.chain {
            Some(chain) => chain.quality(),
            None => (2.0 * self.clear).min(1.0) * self.sense,
        }
    }

    fn found(&self) -> f64 {
        self.hz
    }
}
