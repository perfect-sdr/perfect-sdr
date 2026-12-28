// SPDX-License-Identifier: MPL-2.0

//! What is done to the rows of a waterfall before they get their colors: smoothing over time and frequency, an amplifier
//! for weak signals, and how strength becomes a color.
//!
//! All of it works on one level per pixel, so it costs the same whatever part of a band is shown.

use super::{Columns, NOISE, Row, View};

/// How the strength of a signal becomes a color.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Scale {
    /// Every 10 dB are the same step.
    #[default]
    Logarithmic,
    /// Goes with the square root of the voltage: the noise is darker and strong signals stand out more.
    Root,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Treat {
    pub scale: Scale,
    /// What is not at least this far above the noise, in dB, gets the darkest color. 0 shows everything.
    pub cut: f32,
    /// Of the amplifier for weak signals, from 0 (off) to 1.
    pub gain: f32,
    /// The neighborhood that a signal is compared with, in Hz.
    pub width: f64,
    /// Rows that are averaged, this one and those before it.
    pub rows: usize,
    /// Values beside each other in the band that are averaged.
    pub values: usize,
}

impl Treat {
    /// Nothing is done.
    pub const PLAIN: Self = Self {
        scale: Scale::Logarithmic,
        cut: 0.0,
        gain: 0.0,
        width: 500.0,
        rows: 1,
        values: 1,
    };
}

impl Default for Treat {
    fn default() -> Self {
        Self::PLAIN
    }
}

/// A signal has to stand out this far from its neighborhood to be amplified, in dB.
const STANDS_OUT: f32 = 2.0;
/// The neighborhood reaches at least so many pixels to each side, or a signal would be compared with itself.
const NEAR: usize = 6;

/// The levels of one row, one for each pixel; `None` where nothing was received.
pub type Line = Vec<Option<f32>>;

impl Treat {
    /// The colors of a level, 0 for the darkest and 1 for the brightest.
    pub fn shade(&self, level: f32, noise: f32, floor: f32, reach: f32) -> f32 {
        let (mut bottom, top) = (floor, floor + reach);
        if self.cut > 0.0 {
            // What is left gets all the colors.
            bottom = (noise + self.cut).min(top - 1.0);
        }
        let part = ((level - bottom) / (top - bottom)).clamp(0.0, 1.0);
        match self.scale {
            Scale::Logarithmic => part,
            Scale::Root => {
                // 40 dB are a hundredth of the voltage and so a tenth of its root.
                let root = |part: f32| 10f32.powf((part - 1.0) * (top - bottom) / 40.0);
                (root(part) - root(0.0)) / (1.0 - root(0.0))
            }
        }
    }

    /// The levels of rows that follow each other, smoothed and amplified. The first `extra` ones are only there for the
    /// average of those after them.
    pub(super) fn lines(&self, view: &View, rows: &[&Row], extra: usize) -> Vec<Line> {
        let mut columns = None;
        let line = |r: &&Row| -> Line {
            let columns = Columns::fit(&mut columns, view, (r.center, r.rate), r.levels.len());
            columns.read(&r.levels).collect()
        };
        let plain: Vec<Line> = rows.iter().map(line).collect();
        if (self.rows, self.values) == (1, 1) && self.gain <= 0.0 {
            return plain.into_iter().skip(extra).collect();
        }
        let band = |r: &Row| (r.center, r.rate, r.levels.len());
        let treated = |i: usize| {
            let row = rows[i];
            let same = (0..=i).rev().take(self.rows);
            let same = same.take_while(|n| band(rows[*n]) == band(row));
            let lines: Vec<&Line> = same.map(|n| &plain[n]).collect();
            let (per_value, per_hz) = (view.pixels_per_value(row), view.pixels_per_hz());
            self.join(&lines, per_value, per_hz, view.noise(row.colors))
        };
        (extra..rows.len()).map(treated).collect()
    }

    /// The first line is the row itself, the others are older ones.
    fn join(&self, lines: &[&Line], per_value: f64, per_hz: f64, noise: f32) -> Line {
        let count = lines.len() as f32;
        let mut line = lines[0].clone();
        for older in &lines[1..] {
            for (sum, level) in line.iter_mut().zip(*older) {
                *sum = sum.zip(*level).map(|(sum, level)| sum + level);
            }
        }
        line.iter_mut().flatten().for_each(|l| *l /= count);
        if self.values > 1 {
            // Close up one value covers many pixels.
            let half = (self.values as f64 / 2.0 * per_value.max(1.0)) as usize;
            line = averages(&line, half);
        }
        if self.gain > 0.0 {
            let half = ((self.width / 2.0 * per_hz) as usize).max(NEAR);
            let around = averages(&line, half);
            for (level, around) in line.iter_mut().zip(around) {
                *level = level.zip(around).map(|(level, around)| {
                    let above = level - around;
                    // Every neighborhood is brought to the level of the noise, and what stands out of it grows.
                    let even = noise + above + 2.0 * (above - STANDS_OUT).max(0.0);
                    level + (even - level) * self.gain
                });
            }
        }
        line
    }
}

/// Averages over so many values to each side, only of what was received.
fn averages(line: &Line, half: usize) -> Line {
    let mut sums = Vec::with_capacity(line.len() + 1);
    let mut sum = (0.0f64, 0usize);
    sums.push(sum);
    for level in line {
        if let Some(level) = level {
            sum = (sum.0 + f64::from(*level), sum.1 + 1);
        }
        sums.push(sum);
    }
    let average = |i: usize| {
        line[i]?;
        let (from, to) = (
            sums[i.saturating_sub(half)],
            sums[(i + half + 1).min(line.len())],
        );
        Some(((to.0 - from.0) / (to.1 - from.1) as f64) as f32)
    };
    (0..line.len()).map(average).collect()
}

impl View {
    fn pixels_per_hz(&self) -> f64 {
        f64::from(self.width) / self.span
    }

    fn pixels_per_value(&self, row: &Row) -> f64 {
        row.rate / row.levels.len().max(1) as f64 * self.pixels_per_hz()
    }

    /// The level of the noise at the time of a row.
    pub(super) fn noise(&self, colors: Option<(f32, f32)>) -> f32 {
        let now = (self.floor - self.sliders.0, self.reach / self.sliders.1);
        let (floor, reach) = colors.unwrap_or(now);
        floor + reach * NOISE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOISE_AT: f32 = -100.0;

    /// Noise that changes from pixel to pixel but is always the same.
    fn noise(seed: usize) -> Line {
        let level = |x: usize| {
            let part = ((x * 7919 + seed * 104_729) % 1009) as f32 / 1009.0;
            Some(NOISE_AT + 6.0 * (part - 0.5))
        };
        (0..600).map(level).collect()
    }

    /// How far a line is from its middle on average.
    fn roughness(line: &Line) -> f32 {
        let levels: Vec<f32> = line.iter().flatten().copied().collect();
        let mean = levels.iter().sum::<f32>() / levels.len() as f32;
        levels.iter().map(|l| (l - mean).abs()).sum::<f32>() / levels.len() as f32
    }

    #[test]
    fn scales_are_darker_or_cut_at_the_noise() {
        let shade = |treat: Treat, level| treat.shade(level, NOISE_AT, -110.0, 60.0);
        let log = Treat::default();
        let root = Treat {
            scale: Scale::Root,
            ..log
        };
        let cut = Treat { cut: 10.0, ..log };
        for treat in [log, root, cut] {
            assert_eq!(shade(treat, -130.0), 0.0);
            assert_eq!(shade(treat, -110.0), 0.0);
            assert_eq!(shade(treat, -50.0), 1.0);
            let rising = (0..60).map(|i| shade(treat, -110.0 + i as f32));
            assert!(rising.collect::<Vec<_>>().is_sorted());
        }
        assert!((shade(log, -80.0) - 0.5).abs() < 1e-6);
        // Half way up in dB is far less than half of the root.
        assert!((0.1..0.2).contains(&shade(root, -80.0)));
        assert_eq!(shade(cut, -91.0), 0.0);
        assert!((shade(cut, -70.0) - 0.5).abs() < 1e-6);
        // More than all the signals have.
        assert_eq!(shade(Treat { cut: 90.0, ..log }, -60.0), 0.0);
    }

    #[test]
    fn smoothing_makes_the_noise_even() {
        let join = |treat: Treat, count| {
            let lines: Vec<Line> = (0..count).map(noise).collect();
            treat.join(&lines.iter().collect::<Vec<_>>(), 1.0, 1.0, NOISE_AT)
        };
        let raw = roughness(&join(Treat::default(), 1));
        assert_eq!(join(Treat::default(), 1), noise(0));
        let slow = roughness(&join(
            Treat {
                rows: 8,
                ..Treat::default()
            },
            8,
        ));
        let wide = roughness(&join(
            Treat {
                values: 9,
                ..Treat::default()
            },
            1,
        ));
        assert!(slow < raw * 0.6 && wide < raw * 0.6, "{raw} {slow} {wide}");
        // A place without a level stays without one and does not spread.
        let mut line = noise(1);
        line[..50].fill(None);
        let line = Treat {
            values: 5,
            ..Treat::default()
        }
        .join(&[&line], 4.0, 1.0, NOISE_AT);
        assert!(line[49].is_none() && line[50].is_some_and(|l| (l - NOISE_AT).abs() < 3.0));
    }

    #[test]
    fn a_weak_signal_stands_out_beside_a_strong_one() {
        let mut line = noise(2);
        // The ground rises to the right, as beside a strong station.
        for (x, level) in line.iter_mut().enumerate() {
            *level = level.map(|l| l + x as f32 * 0.05);
        }
        for x in 100..103 {
            line[x] = line[x].map(|_| NOISE_AT + 5.0 + 9.0);
        }
        let amplify = |gain| {
            let treat = Treat {
                gain,
                width: 100.0,
                ..Treat::default()
            };
            treat.join(&[&line], 1.0, 1.0, NOISE_AT)
        };
        assert_eq!(amplify(0.0), line);
        let (half, full) = (amplify(0.5), amplify(1.0));
        // Everywhere else the ground is even now, and the signal is stronger than before.
        let ground = |line: &Line, x: usize| line[x..x + 80].iter().flatten().sum::<f32>() / 80.0;
        assert!(ground(&line, 500) - ground(&line, 150) > 15.0);
        assert!((ground(&full, 500) - ground(&full, 150)).abs() < 1.0);
        assert!(full[101].unwrap() > line[101].unwrap());
        assert!(
            full[101].unwrap() - ground(&full, 150) > 14.0,
            "{:?}",
            full[101]
        );
        assert!(half[550].unwrap() < line[550].unwrap() && half[550].unwrap() > full[550].unwrap());
    }
}
