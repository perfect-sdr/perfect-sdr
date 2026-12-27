// SPDX-License-Identifier: MPL-2.0

//! Repairs errors: convolutional codes with a Viterbi decoder, and the diagonal interleaver of IZ8BLY.

use std::collections::VecDeque;

/// The NASA code with a constraint length of 7, as in "The MFSK FEC Coder" by IZ8BLY and ZL1BPU.
pub(super) const NASA: [u32; 2] = [0o133, 0o171];

/// The two bits that are sent for the last seven, the newest of which is the highest of `last`.
pub(super) fn pair(last: u32) -> [bool; 2] {
    NASA.map(|taps| (last & taps).count_ones() % 2 == 1)
}

/// Sends two bits for each one.
#[derive(Default)]
pub(super) struct Coder(u32);

impl Coder {
    pub fn push(&mut self, bit: bool) -> [bool; 2] {
        self.0 = self.0 >> 1 | u32::from(bit) << 6;
        pair(self.0)
    }
}

/// Finds the bits that fit best to what was received.
pub(super) struct Viterbi {
    /// Bits that the code remembers.
    memory: u32,
    scores: Vec<f32>,
    /// For every step the bit that left each state.
    paths: VecDeque<Vec<bool>>,
    depth: usize,
    /// How well the best path fits, compared with a perfect signal: 0 to 1, slowly following.
    pub quality: f32,
}

impl Viterbi {
    /// `length` is the number of bits on which each sent symbol depends.
    pub fn new(length: u32) -> Self {
        let memory = length - 1;
        Self {
            memory,
            scores: vec![0.0; 1 << memory],
            paths: VecDeque::new(),
            depth: 7 * length as usize,
            quality: 0.0,
        }
    }

    /// `score` says how well a symbol fits to the last bits, the newest of which is the highest one. `most` is the highest
    /// score that a perfect signal could have. Gives a bit back that lies some way in the past.
    pub fn step(&mut self, most: f32, score: impl Fn(u32) -> f32) -> Option<bool> {
        let states = self.scores.len();
        let mut new = vec![0.0; states];
        let mut from = vec![false; states];
        // A state is the last bits without the oldest, which is lost with the step.
        for (state, (new, from)) in new.iter_mut().zip(&mut from).enumerate() {
            let last = (state as u32) << 1;
            let both = [last, last | 1].map(|l| {
                let before = l as usize & (states - 1);
                self.scores[before] + score(l)
            });
            *from = both[1] > both[0];
            *new = both[0].max(both[1]);
        }
        let before = self.scores.iter().copied().fold(f32::MIN, f32::max);
        let best = (0..states).max_by(|a, b| new[*a].total_cmp(&new[*b]))?;
        let gained = new[best] - before;
        if most > 0.0 {
            self.quality += 0.03 * (gained / most - self.quality);
        }
        // Otherwise the numbers would grow without end.
        let highest = new[best];
        new.iter_mut().for_each(|x| *x -= highest);
        self.scores = new;
        self.paths.push_back(from);
        if self.paths.len() <= self.depth {
            return None;
        }
        let mut state = best;
        let mut bit = false;
        for from in self.paths.iter().rev() {
            bit = state >> (self.memory - 1) & 1 == 1;
            state = (state << 1 | usize::from(from[state])) & (states - 1);
        }
        self.paths.pop_front();
        Some(bit)
    }
}

/// Spreads the bits of a symbol over the following ones, and collects them again.
pub(super) struct Interleaver<T> {
    /// For each bit of a symbol those that wait.
    rows: Vec<VecDeque<T>>,
}

impl<T: Copy + Default> Interleaver<T> {
    fn new(waits: impl Iterator<Item = usize>) -> Self {
        let rows = waits.map(|n| std::iter::repeat_n(T::default(), n).collect());
        Self {
            rows: rows.collect(),
        }
    }

    /// The first bit is sent at once, each following one `steps` symbols later than the one before.
    pub fn spread(bits: usize, steps: usize) -> Self {
        Self::new((0..bits).map(|i| i * steps))
    }

    pub fn collect(bits: usize, steps: usize) -> Self {
        Self::new((0..bits).rev().map(|i| i * steps))
    }

    pub fn push(&mut self, symbol: &mut [T]) {
        for (row, x) in self.rows.iter_mut().zip(symbol) {
            row.push_back(*x);
            *x = row.pop_front().unwrap_or_default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(count: usize) -> Vec<bool> {
        let mut x = 0x1234_5678u32;
        (0..count)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                x >> 30 & 1 == 1
            })
            .collect()
    }

    #[test]
    fn repairs_wrong_bits() {
        let sent = bits(600);
        let mut coder = Coder::default();
        let mut viterbi = Viterbi::new(7);
        let mut read = Vec::new();
        for (i, bit) in sent.iter().enumerate() {
            let mut soft = coder.push(*bit).map(|b| if b { 1.0f32 } else { -1.0 });
            // One of 14 is wrong.
            if i % 7 == 3 {
                soft[i % 2] *= -1.0;
            }
            read.extend(viterbi.step(2.0, |last| {
                let both = pair(last);
                let fit = |i: usize| if both[i] { soft[i] } else { -soft[i] };
                fit(0) + fit(1)
            }));
        }
        assert!(read.len() > 500);
        let late = read.len();
        assert_eq!(read[10..], sent[10..late]);
        assert!(
            (0.8..0.95).contains(&viterbi.quality),
            "{}",
            viterbi.quality
        );
    }

    #[test]
    fn spreads_and_collects() {
        let (mut spread, mut collect) = (
            Interleaver::<usize>::spread(4, 10),
            Interleaver::<usize>::collect(4, 10),
        );
        for i in 0..200 {
            let mut symbol = [1, 2, 3, 4].map(|k| 4 * i + k);
            spread.push(&mut symbol);
            assert_eq!(symbol[0], 4 * i + 1);
            collect.push(&mut symbol);
            if i >= 30 {
                assert_eq!(symbol, [1, 2, 3, 4].map(|k| 4 * (i - 30) + k));
            }
        }
    }
}
