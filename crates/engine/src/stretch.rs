// SPDX-License-Identifier: MPL-2.0

//! Plays sound slower or faster at the same pitch: short pieces are put together closer or further apart than they were,
//! each where it fits best to the one before (WSOLA, Verhelst and Hercules 1993).

/// Length of a piece, and how far one may be moved to fit, in seconds.
const PIECE: f64 = 0.015;
const REACH: f64 = 0.008;
/// The best place is first looked for in steps of so many samples.
const COARSE: usize = 4;

pub(crate) struct Stretch {
    piece: usize,
    reach: usize,
    /// Sound that is still needed, and where in it the next piece would begin.
    input: Vec<f32>,
    at: f64,
    /// How the sound would have gone on after the last piece.
    next: Vec<f32>,
    /// Where that ends in `input`.
    end: usize,
}

impl Stretch {
    pub fn new(rate: u32) -> Self {
        Self {
            piece: (f64::from(rate) * PIECE) as usize,
            reach: (f64::from(rate) * REACH) as usize,
            input: Vec::new(),
            at: 0.0,
            next: Vec::new(),
            end: 0,
        }
    }

    /// Nothing at the end of the sound also gives what was kept.
    pub fn change(&mut self, values: &[f32], speed: f64) -> Vec<f32> {
        if self.piece == 0 {
            return values.to_vec();
        }
        self.input.extend(values);
        if speed == 1.0 || values.is_empty() {
            let mut out = std::mem::take(&mut self.next);
            out.extend(&self.input[self.end.min(self.input.len())..]);
            self.input.clear();
            (self.at, self.end) = (0.0, 0);
            return out;
        }
        let (piece, reach) = (self.piece, self.reach);
        let mut out = Vec::new();
        while self.at as usize + reach + 2 * piece <= self.input.len() {
            if self.next.is_empty() {
                self.next = self.input[..piece].to_vec();
            }
            let start = self.best(self.at as usize);
            let new = &self.input[start..start + piece];
            out.extend(
                self.next
                    .iter()
                    .zip(new)
                    .enumerate()
                    .map(|(i, (old, new))| {
                        let part = i as f32 / piece as f32;
                        old * (1.0 - part) + new * part
                    }),
            );
            self.end = start + 2 * piece;
            self.next = self.input[start + piece..self.end].to_vec();
            self.at += piece as f64 * speed;
        }
        // Fast sound leaps over more than there is yet.
        let gone = (self.at as usize)
            .saturating_sub(reach)
            .min(self.end)
            .min(self.input.len());
        self.input.drain(..gone);
        self.at -= gone as f64;
        self.end -= gone;
        out
    }

    /// Where near this place the sound is most like what is expected.
    fn best(&self, place: usize) -> usize {
        let likeness = |start: usize, step: usize| {
            let there = self.input[start..start + self.piece].iter().step_by(step);
            let (mut both, mut power) = (0.0, 1e-9);
            for (a, b) in there.zip(self.next.iter().step_by(step)) {
                both += a * b;
                power += a * a;
            }
            both / power.sqrt()
        };
        let find = |from: usize, to: usize, step: usize| {
            let all = (from..=to).step_by(step).map(|s| (s, likeness(s, step)));
            all.max_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(place, |b| b.0)
        };
        let (low, high) = (place.saturating_sub(self.reach), place + self.reach);
        let near = find(low, high, COARSE);
        find(
            near.saturating_sub(COARSE).max(low),
            (near + COARSE).min(high),
            1,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_the_length_and_not_the_pitch() {
        let tone: Vec<f32> = (0..96_000)
            .map(|i| (i as f32 * 800.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5)
            .collect();
        for speed in [0.5, 0.75, 1.0, 1.5, 2.0] {
            let mut stretch = Stretch::new(48_000);
            let mut out = Vec::new();
            for block in tone.chunks(1000) {
                out.extend(stretch.change(block, speed));
            }
            out.extend(stretch.change(&[], speed));
            let expected = 96_000.0 / speed;
            let off = (out.len() as f64 - expected).abs();
            assert!(off < 3000.0, "{speed}: {}", out.len());
            // As many waves per second as before, and none broken where the pieces meet.
            let ups = out.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            let pitch = ups as f64 / out.len() as f64 * 48_000.0;
            assert!((pitch - 800.0).abs() < 8.0, "{speed}: {pitch}");
            let quiet = out.chunks(240).filter(|c| c.len() == 240);
            let least = quiet.map(|c| c.iter().fold(0f32, |m, x| m.max(x.abs())));
            assert!(least.fold(1.0, f32::min) > 0.4, "{speed}");
        }
    }

    #[test]
    fn goes_back_to_the_usual_speed_without_a_gap() {
        let mut stretch = Stretch::new(48_000);
        let ramp: Vec<f32> = (0..20_000).map(|i| i as f32).collect();
        stretch.change(&ramp[..10_000], 1.5);
        let out = stretch.change(&ramp[10_000..], 1.0);
        assert!(out.windows(2).all(|w| w[1] - w[0] == 1.0));
        assert_eq!(out.last(), ramp.last());
        assert_eq!(stretch.change(&[1.0, 2.0], 1.0), [1.0, 2.0]);
    }
}
