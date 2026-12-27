// SPDX-License-Identifier: MPL-2.0

//! Makes I and Q equal again.
//!
//! In receivers that mix down to zero, the two paths are never quite alike. Every signal then has a weak mirror image on
//! the other side of the middle. What is received has no reason to prefer one of the paths, so over a longer time their
//! levels are the same and they have nothing in common. What is left over is the fault of the receiver.

use num_complex::Complex32;

/// Seconds until a new value counts fully.
const SLOWNESS: f32 = 2.0;
/// No receiver is further off. More comes from the signal itself.
const LIMIT: f32 = 0.15;

pub(crate) struct Balance {
    rate: f32,
    middle: Option<Complex32>,
    /// Mean squares of I and Q, and the mean of their product.
    levels: Option<(f32, f32, f32)>,
}

impl Balance {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate as f32,
            middle: None,
            levels: None,
        }
    }

    pub fn process(&mut self, samples: &mut [Complex32]) {
        if samples.is_empty() {
            return;
        }
        let count = samples.len() as f32;
        let share = (count / self.rate / SLOWNESS).min(1.0);
        let mean = samples.iter().sum::<Complex32>() / count;
        let middle = self.middle.get_or_insert(mean);
        *middle += (mean - *middle) * share;
        let middle = *middle;
        let (mut i, mut q, mut both) = (0.0, 0.0, 0.0);
        for x in samples.iter_mut() {
            *x -= middle;
            i += x.re * x.re;
            q += x.im * x.im;
            both += x.re * x.im;
        }
        let new = (i / count, q / count, both / count);
        let levels = self.levels.get_or_insert(new);
        levels.0 += (new.0 - levels.0) * share;
        levels.1 += (new.1 - levels.1) * share;
        levels.2 += (new.2 - levels.2) * share;
        let (i, q, both) = *levels;
        if i <= 0.0 || q <= 0.0 {
            return;
        }
        // Takes out of Q what it has of I, then makes it as strong.
        let common = (both / i).clamp(-LIMIT, LIMIT);
        let rest = (q - both * both / i).max(f32::MIN_POSITIVE);
        let gain = (i / rest).sqrt().clamp(1.0 - LIMIT, 1.0 + LIMIT);
        for x in samples {
            x.im = (x.im - common * x.re) * gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    #[test]
    fn removes_the_mirror_image() {
        let mut balance = Balance::new(100_000);
        let mut last = Vec::new();
        for block in 0..200 {
            last = (0..1000)
                .map(|n| {
                    // A tenth of the rate up. I is a bit too strong, Q a bit late, and both are not around zero.
                    let turn = ((block * 1000 + n) % 10) as f32 / 10.0 * TAU;
                    Complex32::new(1.05 * turn.cos() + 0.02, (turn - 0.04).sin() - 0.03)
                })
                .collect();
            balance.process(&mut last);
        }
        let strength = |way: f32| {
            let sum: Complex32 = last
                .iter()
                .enumerate()
                .map(|(n, x)| x * Complex32::from_polar(1.0, -way * (n % 10) as f32 / 10.0 * TAU))
                .sum();
            20.0 * (sum.norm() / last.len() as f32).log10()
        };
        assert!(strength(1.0).abs() < 1.0, "{}", strength(1.0));
        assert!(strength(-1.0) < -55.0, "{}", strength(-1.0));
        assert!(strength(0.0) < -55.0, "{}", strength(0.0));
    }

    #[test]
    fn silence_stays_silence() {
        let mut samples = [Complex32::ZERO; 10];
        Balance::new(1000).process(&mut samples);
        Balance::new(1000).process(&mut []);
        assert_eq!(samples, [Complex32::ZERO; 10]);
    }
}
