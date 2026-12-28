// SPDX-License-Identifier: MPL-2.0

//! The sound of the receiver against time, as on an oscilloscope, in a strip below the waterfall.

use gpui::{PathBuilder, TextAlign, point, px, rgb};

use super::{GUTTER, Pen};
use crate::theme::{hue, theme};
use crate::words::raw;

/// Height of the strip.
pub const HIGH: f32 = 64.0;
/// Part of the sound that is as wide as the strip, in seconds.
const LONG: f32 = 0.04;
/// Quieter sound than this is not made larger, or silence would look like a signal.
const LEAST: f32 = 0.004;

/// The sound of this receiver lately, as [`perfect_sdr_engine::Engine::wave`] has it.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Wave {
    pub sound: Vec<f32>,
    pub rate: f32,
}

impl Wave {
    /// The part that is drawn. It begins where the sound rises through zero, so that a steady tone stands still.
    pub(super) fn part(&self) -> &[f32] {
        let count = (LONG * self.rate) as usize;
        let spare = self.sound.len().saturating_sub(count);
        let rises = |i: &usize| self.sound[*i] < 0.0 && self.sound[*i + 1] >= 0.0;
        // The newest one that leaves enough.
        let from = (0..spare).rev().find(rises).map_or(spare, |i| i + 1);
        &self.sound[from..(from + count).min(self.sound.len())]
    }

    /// The strongest value, 1 is full scale.
    pub(super) fn peak(&self) -> f32 {
        self.sound.iter().fold(0.0, |most, x| x.abs().max(most))
    }
}

/// How much larger it is drawn, in steps, so that it does not grow and shrink all the time.
fn larger(peak: f32) -> f32 {
    2f32.powf((0.95 / peak.max(LEAST)).log2().floor()).max(1.0)
}

impl Pen<'_> {
    /// Draws it with its upper edge at `top` between the scales.
    pub(super) fn wave(&mut self, wave: &Wave, top: f32, width: f32, color: u32) {
        self.rect(0.0, top, GUTTER + width, HIGH, rgb(hue().panel));
        self.rect(GUTTER, top + 1.0, width, HIGH - 1.0, rgb(theme().plot));
        let (middle, half) = (top + HIGH / 2.0, HIGH / 2.0 - 3.0);
        self.rect(GUTTER, middle, width, 1.0, rgb(theme().grid));
        // One line for each hundredth of a second.
        let lines = (LONG * 100.0).round() as usize;
        for i in 1..lines {
            let x = GUTTER + width * i as f32 / lines as f32;
            self.rect(x.round(), top + 1.0, 1.0, HIGH - 1.0, rgb(theme().grid));
        }
        let (part, peak) = (wave.part(), wave.peak());
        let grown = larger(peak);
        if part.len() > 1 {
            let mut path = PathBuilder::stroke(px(1.2));
            let step = width / (part.len() - 1) as f32;
            for (i, x) in part.iter().enumerate() {
                let y = middle - (x * grown).clamp(-1.0, 1.0) * half;
                let at = point(px(self.left + GUTTER + step * i as f32), px(self.top + y));
                match i {
                    0 => path.move_to(at),
                    _ => path.line_to(at),
                }
            }
            if let Ok(path) = path.build() {
                self.window.paint_path(path, rgb(color));
            }
        }
        let text = match peak > 0.0 {
            true => raw(format!("{:.0} dB", 20.0 * peak.log10())),
            false => "Silent".into(),
        };
        let color = rgb(hue().text_dim);
        self.text(&text, GUTTER + 6.0, top + 14.0, TextAlign::Left, color);
        let long = raw(format!("{:.0} ms", LONG * 1e3));
        let right = GUTTER + width - 6.0;
        self.text(&long, right, top + 14.0, TextAlign::Right, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steady_tone_stands_still() {
        let tone = |begin: f32| {
            let at = |i: usize| (begin + i as f32 * 700.0 / 48_000.0 * std::f32::consts::TAU).sin();
            Wave {
                sound: (0..4_800).map(at).collect(),
                rate: 48_000.0,
            }
        };
        for begin in [0.3, 1.7, 4.0] {
            let wave = tone(begin);
            let part = wave.part();
            assert_eq!(part.len(), 1_920);
            assert!((0.0..0.1).contains(&part[0]) && part[10] > 0.5, "{begin}");
        }
        // Nothing heard yet, or only a little.
        assert!(Wave::default().part().is_empty());
        let short = Wave {
            sound: vec![0.1; 100],
            rate: 48_000.0,
        };
        assert_eq!(short.part().len(), 100);
    }

    #[test]
    fn quiet_sound_is_drawn_larger_in_steps() {
        assert_eq!((larger(1.0), larger(0.5), larger(0.4)), (1.0, 1.0, 2.0));
        assert_eq!(larger(0.1), 8.0);
        assert_eq!(larger(0.0), larger(LEAST));
    }
}
