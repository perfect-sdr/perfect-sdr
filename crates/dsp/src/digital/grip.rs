// SPDX-License-Identifier: MPL-2.0

//! Finds out when the symbols of a signal with many tones begin, and where between two places its tones lie.

use super::front::PHASES;

pub(super) struct Grip {
    /// Places between two tones.
    step: usize,
    /// Places in which tones are looked for.
    range: std::ops::Range<usize>,
    /// How much of the power is in a single tone, for each beginning and each place.
    scores: Vec<f32>,
    count: usize,
    best: usize,
    keep: f32,
}

impl Grip {
    /// `reach` is how many places to each side of `middle` belong to the signal. Remembers about `symbols` symbols.
    pub fn new(middle: usize, reach: usize, step: usize, symbols: f32) -> Self {
        Self {
            step,
            range: middle.saturating_sub(reach)..(middle + reach + 1).min(2 * middle),
            scores: vec![0.0; PHASES * step],
            count: 0,
            best: 0,
            keep: 1.0 / symbols,
        }
    }

    /// If a symbol was complete with this row, the first place where one of its tones may lie.
    pub fn push(&mut self, row: &[f32]) -> Option<usize> {
        let phase = self.count % PHASES;
        self.count += 1;
        let part = &row[self.range.clone()];
        let all: f32 = part.iter().sum();
        for place in 0..self.step {
            let highest = part.iter().skip(place).step_by(self.step);
            let highest = highest.copied().fold(0.0, f32::max);
            let share = if all > 0.0 { highest / all } else { 0.0 };
            let score = &mut self.scores[phase * self.step + place];
            *score += self.keep * (share - *score);
        }
        if phase == 0 {
            let new =
                (0..self.scores.len()).max_by(|a, b| self.scores[*a].total_cmp(&self.scores[*b]));
            // A jump costs a symbol, so it has to be worth it.
            if let Some(new) = new
                && self.scores[new] > 1.04 * self.scores[self.best]
            {
                self.best = new;
            }
        }
        (phase == self.best / self.step).then(|| self.range.start + self.best % self.step)
    }
    /// How much later than the row that was taken a symbol was really complete, in rows from -0.5 to 0.5.
    pub fn late(&self) -> f64 {
        let (phase, place) = (self.best / self.step, self.best % self.step);
        let score =
            |beside: usize| f64::from(self.scores[(phase + beside) % PHASES * self.step + place]);
        let (before, here, after) = (score(PHASES - 1), score(0), score(1));
        // The power goes down evenly to both sides.
        let down = here - before.min(after);
        match down > 1e-6 {
            true => (0.5 * (after - before) / down).clamp(-0.5, 0.5),
            false => 0.0,
        }
    }
}
