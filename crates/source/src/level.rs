// SPDX-License-Identifier: MPL-2.0

//! Automatic gain for receivers that have none of their own.

use num_complex::Complex32;

/// Chooses a step of the gain by looking at the strongest samples.
///
/// A converter should be used well but never be driven to its end, where strong signals turn into false ones all over
/// the band. So the gain falls at once and rises slowly.
pub(crate) struct AutoGain {
    /// The steps it may use begin at 0 and end before this.
    steps: usize,
    pub step: usize,
    seen: usize,
    too_strong: usize,
    peak: f32,
}

/// Levels from which a sample counts as too strong, and below which there is room for more.
const HIGH: f32 = 0.85;
const LOW: f32 = 0.3;

impl AutoGain {
    pub fn new(steps: usize, step: usize) -> Self {
        Self {
            steps,
            step,
            seen: 0,
            too_strong: 0,
            peak: 0.0,
        }
    }

    /// Looks at samples as they come from the converter, before any filter. Returns the new step if it changes.
    /// `rate` is the number of samples per second.
    pub fn see(&mut self, samples: &[Complex32], rate: u32) -> Option<usize> {
        for x in samples {
            let level = x.re.abs().max(x.im.abs());
            self.peak = self.peak.max(level);
            self.too_strong += usize::from(level >= HIGH);
        }
        self.seen += samples.len();
        let rate = rate as usize;
        // A single click is not worth a change.
        let strong = self.too_strong > rate / 20_000 && self.seen >= rate / 20;
        if !strong && self.seen < rate / 2 {
            return None;
        }
        let step = if strong {
            self.step.saturating_sub(1)
        } else if self.peak < LOW {
            (self.step + 1).min(self.steps - 1)
        } else {
            self.step
        };
        (self.seen, self.too_strong, self.peak) = (0, 0, 0.0);
        let changed = step != self.step;
        self.step = step;
        changed.then_some(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_gain_that_fits() {
        // Each step doubles the level.
        let settle = |signal: f32, first: usize| {
            let mut gain = AutoGain::new(10, first);
            for _ in 0..2000 {
                let level = (signal * 2f32.powi(gain.step as i32)).min(1.0);
                gain.see(&[Complex32::new(level, 0.0); 1000], 100_000);
            }
            gain.step
        };
        assert_eq!(settle(0.01, 0), 5, "0.32 of the full level");
        assert_eq!(settle(0.01, 9), 6, "0.64, there is no reason to go on");
        assert_eq!(settle(0.0, 3), 9, "no antenna");
        assert_eq!(settle(1.0, 3), 0);
    }

    #[test]
    fn a_click_changes_nothing() {
        let mut gain = AutoGain::new(10, 5);
        let mut samples = vec![Complex32::new(0.5, 0.0); 100_000];
        samples[7] = Complex32::new(1.0, 0.0);
        assert_eq!(gain.see(&samples, 100_000), None);
        assert_eq!(gain.step, 5);
    }
}
