// SPDX-License-Identifier: MPL-2.0

//! FSQ by ZL2AFP and ZL1BPU: how far each of 33 tones is above the one before says which letter it is. Made from "Fast Simple
//! QSO mode for HF and VHF" and the table "WSQ Varicode V3.0" by ZL1BPU. The speeds are those of the "FSQ Fast Public
//! Technical Specification" by W4IJG.
//!
//! Nothing marks the beginning of a symbol, and the receiver does not need to know the speed exactly: a tone never comes
//! twice, so every change is a new symbol.

use std::collections::VecDeque;

use num_complex::Complex32;

use super::Decode;
use super::front::{FINE, Tones};
use super::throb::beside;

pub(super) const TONES: usize = 33;
/// Between two tones, in Hz.
pub(super) const APART: f64 = 8.789_062_5;
/// Tuned wrong by so many tones it is still read.
const ASIDE: usize = 5;

/// The signs with one number, by that number. The last one is a new line.
const PLAIN: &[u8; 29] = b" abcdefghijklmnopqrstuvwxyz.\n";
/// Those with a second number of 29, 30 and 31. Zeros have no meaning or none that can be shown.
const MORE: [&[u8; 29]; 3] = [
    b"@ABCDEFGHIJKLMNOPQRSTUVWXYZ,?",
    b"~1234567890!\"#$%&'()*+-/:;<>\0",
    b"=[\\]^_{|}`\xb1\xf7\xb0\xd7\xa3\0\0\0\0\0\0\0\0\0\0\0\0\x08\0",
];
/// The first number that chooses one of the other lists.
const LISTS: u8 = 29;
/// What is sent while nothing is typed.
pub(super) const IDLE: [u8; 2] = [28, 30];

/// The numbers of a character in Latin 1, of which there are one or two.
pub(super) fn numbers(letter: u8) -> Option<Vec<u8>> {
    let place = |list: &[u8; 29]| list.iter().position(|l| *l == letter).map(|p| p as u8);
    if letter == 0 {
        return None;
    }
    let more = || {
        (LISTS..)
            .zip(MORE)
            .find_map(|(which, list)| Some(vec![place(list)?, which]))
    };
    place(PLAIN).map(|p| vec![p]).or_else(more)
}

/// Finds the tones of a signal, whenever they change: the best way through the powers of all tones, on which a change costs
/// something.
struct Path {
    scores: Vec<f32>,
    /// For every step the tone from which each one was reached, and how much of the power it had.
    past: VecDeque<(Vec<u8>, Vec<f32>)>,
    /// Steps that are looked back until a tone is certain.
    depth: usize,
}

/// A change costs so many steps with all of the power in the wrong tone.
const CHANGE: f32 = 1.4;

impl Path {
    fn new(tones: usize, depth: usize) -> Self {
        Self {
            scores: vec![0.0; tones],
            past: VecDeque::new(),
            depth,
        }
    }

    /// Takes the shares of all tones and gives the one back that was there some time ago, with its share.
    fn push(&mut self, shares: Vec<f32>) -> Option<(u8, f32)> {
        let highest = |scores: &[f32]| {
            (0..scores.len())
                .max_by(|a, b| scores[*a].total_cmp(&scores[*b]))
                .unwrap_or(0)
        };
        let best = highest(&self.scores);
        let top = self.scores[best];
        let mut from = vec![0; shares.len()];
        for (i, (score, from)) in self.scores.iter_mut().zip(&mut from).enumerate() {
            let stays = *score >= top - CHANGE;
            *from = if stays { i } else { best } as u8;
            *score = score.max(top - CHANGE) - top + shares[i];
        }
        let mut now = highest(&self.scores);
        self.past.push_back((from, shares));
        if self.past.len() <= self.depth {
            return None;
        }
        for (from, _) in self.past.iter().skip(1).rev() {
            now = usize::from(from[now]);
        }
        let (_, shares) = self.past.pop_front()?;
        Some((now as u8, shares[now]))
    }
}

/// Rows of the spectrum in a symbol.
const ROWS: usize = 16;

pub(super) struct Fsq {
    hz: f64,
    /// Places of the spectrum between two tones.
    step: f64,
    front: Tones,
    /// How much of the power is in a single tone, for each place between two tones.
    scores: Vec<f32>,
    fine: usize,
    /// How many whole tones the present place has moved since the start.
    moved: i32,
    path: Path,
    /// The tone that is there now and the steps since it began.
    tone: Option<u8>,
    long: usize,
    last: Option<u8>,
    first: Option<u8>,
    /// How clear the tones are.
    clear: f32,
    /// How often each tone came in the last time.
    used: Vec<f32>,
    /// How many of the last tones were as long as a symbol.
    steady: f32,
}

impl Fsq {
    pub fn new(from: f64, hz: f64, baud: f64) -> Self {
        let half = ((TONES / 2 + ASIDE + 1) as f64 * APART) as f32;
        // Half a symbol at a time, so that some of them lie completely in one.
        let front = Tones::new(from, hz, half, 2.0 * baud, false);
        let step = APART / (2.0 * baud) * FINE as f64;
        Self {
            hz,
            step,
            front,
            scores: vec![0.0; step.ceil() as usize],
            fine: 0,
            moved: 0,
            path: Path::new(TONES + 2 * ASIDE, 2 * ROWS),
            tone: None,
            long: 0,
            last: None,
            first: None,
            clear: 0.0,
            used: vec![0.0; TONES + 2 * ASIDE],
            steady: 0.0,
        }
    }

    /// Where the lowest tone that is looked at lies, for a place between two.
    fn bottom(&self, fine: usize) -> f64 {
        let half =
            (TONES / 2 + ASIDE) as f64 * self.step + (0.5 - f64::from(self.moved)) * self.step;
        self.front.middle() as f64 - half + fine as f64
    }

    /// The power of all tones, also of those beside the signal.
    fn powers(&self, row: &[f32], fine: usize) -> Vec<f32> {
        let bottom = self.bottom(fine);
        let place = |t: usize| (bottom + t as f64 * self.step).round() as usize;
        (0..TONES + 2 * ASIDE)
            .map(|t| row.get(place(t)).copied().unwrap_or(0.0))
            .collect()
    }

    fn row(&mut self, row: &[f32], text: &mut String) {
        // All of the power of a tone together has this height.
        let all = row.iter().sum::<f32>().max(1e-20) / FINE as f32;
        let tops: Vec<f32> = (0..self.scores.len())
            .map(|fine| self.powers(row, fine).into_iter().fold(0.0, f32::max) / all)
            .collect();
        for (score, top) in self.scores.iter_mut().zip(tops) {
            *score += (top - *score) / 100.0;
        }
        let best =
            (0..self.scores.len()).max_by(|a, b| self.scores[*a].total_cmp(&self.scores[*b]));
        if let Some(best) = best
            && self.scores[best] > 1.05 * self.scores[self.fine]
        {
            self.moved = beside(self.fine, best, self.step, self.moved);
            self.fine = best;
        }
        let shares = self
            .powers(row, self.fine)
            .into_iter()
            .map(|p| p / all)
            .collect();
        let Some((tone, share)) = self.path.push(shares) else {
            return;
        };
        self.clear += (share - self.clear) / 60.0;
        self.long += 1;
        if self.tone == Some(tone) {
            if self.long == 4 * ROWS {
                // The end: the last letter waits for a second number that does not come any more.
                self.number(None, text);
                self.last = None;
            }
            return;
        }
        let is_steady = (ROWS * 5 / 8..ROWS * 7 / 4).contains(&self.long);
        self.steady += (if is_steady { 1.0 } else { 0.0 } - self.steady) / 8.0;
        (self.tone, self.long) = (Some(tone), 0);
        if is_steady {
            self.used.iter_mut().for_each(|u| *u *= 0.98);
            self.used[usize::from(tone)] += 1.0;
        }
        if let Some(last) = self.last.replace(tone) {
            // Those beside the signal are among them, so it can be more than all tones down.
            let up = (tone + 2 * TONES as u8 - last) % TONES as u8;
            match up.checked_sub(1) {
                Some(number) => self.number(Some(number), text),
                // As far as from the first to the last tone and one more, which cannot be.
                None => self.first = None,
            }
        }
    }

    /// Puts the numbers together to letters.
    fn number(&mut self, number: Option<u8>, text: &mut String) {
        let mut write = |letter: u8| {
            if letter != 0 {
                text.push(char::from(letter));
            }
        };
        match (self.first.take(), number) {
            (Some(first), Some(list)) if list >= LISTS => {
                write(MORE[usize::from(list - LISTS)][usize::from(first)]);
            }
            (first, number) => {
                if let Some(first) = first {
                    write(PLAIN[usize::from(first)]);
                }
                self.first = number.filter(|n| *n < LISTS);
            }
        }
    }
}

impl Decode for Fsq {
    fn process(&mut self, input: &[Complex32], text: &mut String) {
        let mut rows = Vec::new();
        self.front.process(input, |row| rows.push(row.to_vec()));
        rows.iter().for_each(|row| self.row(row, text));
    }

    fn quality(&self) -> f32 {
        // In noise the best tone has less than 0.06 of the power, even at the highest speed.
        ((self.clear - 0.06) / 0.12).clamp(0.0, 1.0) * self.steady
    }

    fn found(&self) -> f64 {
        // All tones are used, so the signal lies where the most of them fit in, in the middle of all places that are as good.
        let fit = |i: usize| self.used[i..i + TONES].iter().sum::<f32>();
        let most = (0..=2 * ASIDE).map(fit).fold(0.0, f32::max);
        let good: Vec<usize> = (0..=2 * ASIDE).filter(|i| fit(*i) > 0.97 * most).collect();
        let lowest = good.iter().sum::<usize>() as f64 / good.len().max(1) as f64;
        let middle = self.bottom(self.fine) + (lowest + (TONES / 2) as f64) * self.step;
        self.hz + (middle - self.front.middle() as f64) / self.step * APART
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_belong_to_one_sign_each() {
        let mut all: Vec<Vec<u8>> = (0..=255).filter_map(numbers).collect();
        // 104 signs of the table without the one for a pause and the one that deletes.
        assert_eq!(all.len(), 102);
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 102);
        for (letter, wanted) in [
            (b' ', vec![0]),
            (b'z', vec![26]),
            (b'.', vec![27]),
            (b'\n', vec![28]),
            (b'A', vec![1, 29]),
            (b'?', vec![28, 29]),
            (b'0', vec![10, 30]),
            (b'>', vec![27, 30]),
            (b'\x08', vec![27, 31]),
        ] {
            assert_eq!(numbers(letter), Some(wanted));
        }
    }
}
