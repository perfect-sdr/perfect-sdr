// SPDX-License-Identifier: MPL-2.0

//! Throb and ThrobX by G3PPT: one or two of a few tones for each letter, which swell and fade. The tones and the shape of a
//! letter are those of "Throb and ThrobX" by F6CTE. No description says which tones belong to which letter, so that was
//! measured: in recordings of all six modes that send the sentence with the quick brown fox. It has all letters and
//! figures, but no other signs, so those cannot be sent and are not shown.

use std::collections::VecDeque;
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::Decode;
use super::front::{PHASES, Tuner};

/// The tones of a letter, counted from one. The second is zero if there is only one.
pub(super) type Pair = (u8, u8);

/// What is sent for the letters from A to Z and the figures from 0 to 9.
const THROB: [Pair; 36] = [
    (4, 5),
    (1, 2),
    (1, 3),
    (1, 4),
    (9, 0),
    (1, 5),
    (1, 6),
    (1, 7),
    (3, 7),
    (1, 8),
    (2, 3),
    (2, 4),
    (2, 8),
    (2, 5),
    (5, 6),
    (2, 6),
    (2, 9),
    (3, 4),
    (3, 5),
    (1, 9),
    (3, 6),
    (8, 9),
    (3, 8),
    (3, 0),
    (2, 0),
    (1, 0),
    (6, 9),
    (3, 9),
    (4, 7),
    (4, 8),
    (4, 9),
    (5, 7),
    (5, 8),
    (5, 9),
    (6, 7),
    (6, 8),
];
const THROBX: [Pair; 36] = [
    (2, 6),
    (2, 5),
    (2, 7),
    (2, 8),
    (5, 6),
    (2, 9),
    (2, 10),
    (4, 8),
    (4, 6),
    (2, 11),
    (3, 4),
    (3, 5),
    (3, 6),
    (6, 9),
    (6, 10),
    (3, 7),
    (3, 8),
    (3, 9),
    (6, 8),
    (6, 7),
    (3, 10),
    (3, 11),
    (4, 5),
    (4, 7),
    (4, 9),
    (4, 10),
    (2, 4),
    (1, 2),
    (1, 3),
    (1, 4),
    (1, 5),
    (1, 7),
    (1, 8),
    (1, 9),
    (1, 10),
    (2, 3),
];
const THROB_IDLE: Pair = (5, 0);
const THROB_SPACE: Pair = (2, 7);
/// ThrobX sends these in turn, for a space as well as while nothing is typed.
const THROBX_PAUSE: [Pair; 2] = [(6, 11), (1, 6)];

/// What a pair of tones means.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sign {
    Letter(u8),
    Idle,
    /// A space in ThrobX, or nothing.
    Pause,
}

/// One of the six modes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rules {
    pub baud: f64,
    pub apart: f64,
    pub is_x: bool,
}

/// The rates come from old sound cards: 8000 samples in a second, 8192 for a symbol.
const SLOWEST: f64 = 8_000.0 / 8_192.0;

impl Rules {
    /// `speed` is 1, 2 or 4, as in the name of the mode.
    pub const fn new(speed: f64, is_x: bool) -> Self {
        let apart = if is_x { 7.812_5 } else { 8.0 };
        Self {
            baud: speed * SLOWEST,
            apart: if speed > 2.0 { 2.0 * apart } else { apart },
            is_x,
        }
    }

    pub fn tones(&self) -> usize {
        if self.is_x { 11 } else { 9 }
    }

    /// The tones of a letter, if it has any. `turn` counts the pauses.
    pub fn pair(&self, letter: Option<u8>, turn: usize) -> Option<Pair> {
        let list = if self.is_x { &THROBX } else { &THROB };
        match letter.map(|l| l.to_ascii_uppercase()) {
            None | Some(b' ') if self.is_x => Some(THROBX_PAUSE[turn % 2]),
            None => Some(THROB_IDLE),
            Some(b' ') => Some(THROB_SPACE),
            Some(l @ b'A'..=b'Z') => Some(list[usize::from(l - b'A')]),
            Some(l @ b'0'..=b'9') => Some(list[usize::from(l - b'0') + 26]),
            _ => None,
        }
    }

    fn sign(&self, pair: Pair) -> Option<Sign> {
        match pair {
            THROB_IDLE if !self.is_x => return Some(Sign::Idle),
            THROB_SPACE if !self.is_x => return Some(Sign::Letter(b' ')),
            pair if self.is_x && THROBX_PAUSE.contains(&pair) => return Some(Sign::Pause),
            _ => {}
        }
        let list = if self.is_x { &THROBX } else { &THROB };
        let place = list.iter().position(|p| *p == pair)? as u8;
        Some(Sign::Letter(match place {
            0..26 => b'A' + place,
            _ => b'0' + place - 26,
        }))
    }

    /// How strong a symbol is at a part of its time from 0 to 1.
    pub fn swell(&self, part: f64) -> f64 {
        let part = part.min(1.0 - part);
        // The slow ones only have soft edges.
        let edge = if self.baud < 3.0 { 0.25 } else { 0.5 };
        match part < edge {
            true => 0.5 - 0.5 * (std::f64::consts::PI * part / edge).cos(),
            false => 1.0,
        }
    }
}

/// A signal between two tones may be found at the last place before the upper or at the first after the lower one. It is the
/// same place, only a tone further, so the tones keep their numbers.
pub(super) fn beside(old: usize, new: usize, step: f64, moved: i32) -> i32 {
    let far = (new as f64 - old as f64) / step;
    let moved = moved - far.round() as i32;
    moved.clamp(-1, 1)
}

/// Tuned wrong by so many tones it is still found.
const ASIDE: usize = 2;
/// Points of the spectrum for each one that a symbol gives by itself.
const FINE: usize = 4;
/// Letters that are kept while it is not known whether they are right.
const BEFORE: usize = 8;

/// What is read if the signal was tuned wrong by a certain number of tones.
struct Reader {
    /// How much of the power lies in the tones of the mode.
    share: f32,
    /// How many of the last signs exist.
    sense: f32,
    was_letter: bool,
    pending: String,
}

pub(super) struct Throb {
    hz: f64,
    rules: Rules,
    tuner: Tuner,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    size: usize,
    /// Places of the spectrum between two tones.
    step: f64,
    fresh: Vec<Complex32>,
    waiting: VecDeque<Complex32>,
    /// For every beginning of a symbol and every place between two tones, how clear the signal is there.
    scores: Vec<f32>,
    count: usize,
    best: usize,
    /// Rows until the next symbol is complete; less than one if it was already.
    due: i32,
    /// The last rows, for that.
    past: VecDeque<Vec<f32>>,
    /// How many whole tones the present place has moved since the start.
    moved: i32,
    /// How clear the last signs were.
    clear: f32,
    readers: Vec<Reader>,
    reader: usize,
}

impl Throb {
    pub fn new(from: f64, hz: f64, rules: Rules) -> Self {
        let half = (rules.tones() as f64 / 2.0 + ASIDE as f64 + 0.5) * rules.apart;
        let samples = ((2.6 * half / rules.baud).ceil() as usize).next_power_of_two();
        let size = samples * FINE;
        let step = rules.apart / rules.baud * FINE as f64;
        Self {
            hz,
            rules,
            tuner: Tuner::new(from, hz, half as f32, samples as f64 * rules.baud),
            fft: FftPlanner::new().plan_fft_forward(size),
            window: (0..samples)
                .map(|i| rules.swell((i as f64 + 0.5) / samples as f64) as f32)
                .collect(),
            size,
            step,
            fresh: Vec::new(),
            waiting: VecDeque::new(),
            scores: vec![0.0; PHASES * step.ceil() as usize],
            count: 0,
            best: 0,
            due: 1,
            past: VecDeque::new(),
            moved: 0,
            clear: 0.0,
            readers: (0..=2 * ASIDE)
                .map(|_| Reader {
                    share: 0.0,
                    sense: 0.0,
                    was_letter: false,
                    pending: String::new(),
                })
                .collect(),
            reader: ASIDE,
        }
    }

    fn places(&self) -> usize {
        self.scores.len() / PHASES
    }

    /// How far the lowest of all tones that are looked at lies below the middle of the spectrum, for a place between two.
    fn lowest(&self, fine: usize) -> f64 {
        let tones = (self.rules.tones() + 2 * ASIDE) as f64;
        fine as f64 + (f64::from(self.moved) - 0.5) * self.step - (tones - 1.0) / 2.0 * self.step
    }

    /// The power of all tones, also of those beside the signal.
    fn tones(&self, row: &[f32], fine: usize) -> Vec<f32> {
        let lowest = self.lowest(fine) + (self.size / 2) as f64;
        let place = |t: usize| (lowest + t as f64 * self.step).round() as usize;
        (0..self.rules.tones() + 2 * ASIDE)
            .map(|t| row.get(place(t)).copied().unwrap_or(0.0))
            .collect()
    }

    fn row(&mut self, row: &[f32]) {
        let phase = self.count % PHASES;
        self.count += 1;
        let all = self.whole(row);
        let places = self.places();
        let tops: Vec<[f32; 2]> = (0..places)
            .map(|fine| {
                (self.tones(row, fine).into_iter()).fold([0.0f32; 2], |most, power| {
                    match power > most[0] {
                        true => [power, most[0]],
                        false => [most[0], most[1].max(power)],
                    }
                })
            })
            .collect();
        let loudest = tops.iter().copied().max_by(|a, b| a[0].total_cmp(&b[0]));
        let is_single = loudest.is_some_and(|[one, two]| two < 0.1 * one);
        for (fine, [one, two]) in tops.into_iter().enumerate() {
            let clear = (one + two) / all;
            // The same tone again and again, as in a pause, tells its place, but not where a symbol begins.
            if is_single {
                let mean = (0..PHASES).map(|p| self.scores[p * places + fine]);
                let step = (clear - mean.sum::<f32>() / PHASES as f32) / 10.0 / PHASES as f32;
                (0..PHASES).for_each(|p| self.scores[p * places + fine] += step);
            } else {
                let score = &mut self.scores[phase * places + fine];
                *score += (clear - *score) / 10.0;
            }
        }
        if phase == 0 {
            let new = (0..self.scores.len())
                .max_by(|a, b| self.scores[*a].total_cmp(&self.scores[*b]))
                .unwrap_or(0);
            if self.scores[new] > 1.05 * self.scores[self.best] {
                self.moved = beside(
                    self.best % self.places(),
                    new % self.places(),
                    self.step,
                    self.moved,
                );
                // The shorter way to the new beginning, so that no symbol is lost or read twice.
                let later = (new / self.places() + PHASES - self.best / self.places()) % PHASES;
                self.due += later as i32;
                if later >= PHASES / 2 {
                    self.due -= PHASES as i32;
                }
                self.best = new;
            }
        }
        self.past.push_front(row.to_vec());
        self.past.truncate(PHASES);
        self.due -= 1;
        if self.due <= 0 {
            let ago = self.due.unsigned_abs() as usize;
            let row = &self.past[ago.min(self.past.len() - 1)];
            self.due += PHASES as i32;
            let all = self.whole(row);
            let powers = self.tones(row, self.best % self.places());
            self.symbol(&powers, all);
        }
    }

    /// What a single tone would have if all of the power was in it.
    fn whole(&self, row: &[f32]) -> f32 {
        row.iter().sum::<f32>().max(1e-20) / self.scale()
    }

    /// The sum of the spectrum of a steady tone with a height of one.
    fn scale(&self) -> f32 {
        let sum = self.window.iter().sum::<f32>();
        let squares = self.window.iter().map(|w| w * w).sum::<f32>();
        self.size as f32 * squares / (sum * sum)
    }

    fn symbol(&mut self, powers: &[f32], all: f32) {
        let mut order: Vec<usize> = (0..powers.len()).collect();
        order.sort_by(|a, b| powers[*b].total_cmp(&powers[*a]));
        let (first, second) = (order[0], order[1]);
        let has_two = powers[second] > 0.3 * powers[first];
        let clear = powers[first] + if has_two { powers[second] } else { 0.0 };
        self.clear += (clear / all - self.clear) / 6.0;
        let total = powers.iter().sum::<f32>().max(1e-20);
        let tones = self.rules.tones();
        for (aside, reader) in self.readers.iter_mut().enumerate() {
            let own = powers[aside..aside + tones].iter().sum::<f32>();
            reader.share += (own / total - reader.share) / 30.0;
            let tone = |place: usize| place.checked_sub(aside).filter(|t| *t < tones);
            let sign = match (tone(first), has_two.then(|| tone(second))) {
                (Some(one), None) => self.rules.sign((one as u8 + 1, 0)),
                (Some(one), Some(Some(two))) => {
                    let pair = (one.min(two) as u8 + 1, one.max(two) as u8 + 1);
                    self.rules.sign(pair)
                }
                _ => None,
            };
            let found = if sign.is_some() { 1.0 } else { 0.0 };
            reader.sense += (found - reader.sense) / 8.0;
            match sign {
                Some(Sign::Letter(letter)) => reader.pending.push(char::from(letter)),
                // Many of them in a row are a pause.
                Some(Sign::Pause) if reader.was_letter => reader.pending.push(' '),
                _ => {}
            }
            reader.was_letter = matches!(sign, Some(Sign::Letter(_)));
            while reader.pending.len() > 60 {
                reader.pending.remove(0);
            }
        }
        let fit = |i: usize| self.readers[i].share * (0.2 + 0.8 * self.readers[i].sense);
        // The nearest to the middle is taken if several are as good.
        let mut places: Vec<usize> = (0..self.readers.len()).collect();
        places.sort_by_key(|i| i.abs_diff(ASIDE));
        let better = |a: usize, b: usize| if fit(b) > 1.02 * fit(a) { b } else { a };
        self.reader = places.into_iter().fold(self.reader, better);
    }
}

impl Decode for Throb {
    fn process(&mut self, input: &[Complex32], text: &mut String) {
        self.fresh.clear();
        self.tuner.process(input, &mut self.fresh);
        self.waiting.extend(&self.fresh);
        let mut block = vec![Complex32::default(); self.size];
        while self.waiting.len() >= self.window.len() {
            block.fill(Complex32::default());
            for ((to, x), w) in block.iter_mut().zip(&self.waiting).zip(&self.window) {
                *to = x * w;
            }
            self.fft.process(&mut block);
            block.rotate_left(self.size / 2);
            let row: Vec<f32> = block.iter().map(Complex32::norm_sqr).collect();
            self.row(&row);
            self.waiting.drain(..self.window.len() / PHASES);
        }
        text.push_str(&std::mem::take(&mut self.readers[self.reader].pending));
        // The others keep the end of what they read, in case one of them turns out to be right.
        for reader in &mut self.readers {
            let long = reader.pending.len().saturating_sub(BEFORE);
            reader.pending.drain(..long);
        }
    }

    fn quality(&self) -> f32 {
        ((self.clear - 0.3) / 0.25).clamp(0.0, 1.0) * self.readers[self.reader].sense
    }

    fn found(&self) -> f64 {
        let lowest = self.lowest(self.best % self.places()) + self.reader as f64 * self.step;
        let middle = lowest + (self.rules.tones() - 1) as f64 / 2.0 * self.step;
        self.hz + middle / FINE as f64 * self.rules.baud
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_has_its_own_tones() {
        for is_x in [false, true] {
            let rules = Rules::new(1.0, is_x);
            for letter in (b'A'..=b'Z').chain(b'0'..=b'9') {
                let pair = rules.pair(Some(letter), 0).unwrap();
                assert!(usize::from(pair.0.max(pair.1)) <= rules.tones());
                assert_eq!(rules.sign(pair), Some(Sign::Letter(letter)));
            }
            assert_eq!(rules.pair(Some(b'?'), 0), None);
        }
    }
}
