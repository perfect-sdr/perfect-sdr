// SPDX-License-Identifier: MPL-2.0

//! What is sent before a text: words for the waterfalls of others, and tones that name the mode.

use perfect_sdr_dsp::digital::{RATE, rsid, video};
use perfect_sdr_dsp::lowpass_taps;
use perfect_sdr_engine::DigitalMode;

use super::options::{LETTERS, RSID, VIDEO};
use super::*;
use crate::macros::run::Opening;

/// Silence between the parts, in samples.
const GAP: usize = RATE as usize / 10;

/// Turns a sound upside down around this tone, as the lower sideband does once more.
fn turned_over(sound: &[f32], hz: f64) -> Vec<f32> {
    // Together with a tone twice as high there is one copy as wanted, and one far above it.
    let rate = f64::from(RATE);
    let mixed = sound.iter().enumerate().map(|(i, x)| {
        let turn = (2.0 * hz * i as f64 / rate).fract() * std::f64::consts::TAU;
        2.0 * x * turn.cos() as f32
    });
    let mixed: Vec<f32> = mixed.collect();
    let (rate, hz) = (RATE as f32, hz as f32);
    let taps = lowpass_taps(rate, 2.0 * hz, hz);
    let half = taps.len() / 2;
    // The taps are the same from both ends.
    let at = |i: usize| -> f32 {
        let from = i.saturating_sub(half);
        let near = mixed[from..(i + half + 1).min(mixed.len())].iter();
        near.zip(&taps[from + half - i..]).map(|(x, t)| x * t).sum()
    };
    (0..mixed.len())
        .map(at)
        .map(|x| x.clamp(-1.0, 1.0))
        .collect()
}

impl Station {
    /// The sound before a text in this mode, around the tone of the signal: as the switches say, and what a macro has
    /// asked for. Letter by letter it would come before every word, so there only the macro counts.
    pub(super) fn lead(
        &self,
        opening: Opening,
        mode: DigitalMode,
        hz: f64,
        is_mirrored: bool,
    ) -> Vec<f32> {
        let mut parts = Vec::new();
        let is_whole = !self.is_on(LETTERS);
        let usual = || self.video_text(mode.label());
        let words: Option<String> = opening
            .ident
            .or_else(|| (is_whole && self.is_on(VIDEO)).then(usual));
        if let Some(words) = words {
            parts.push(video::sound(&words, hz, self.video_way()));
        }
        if opening.rsid || is_whole && self.is_on(RSID) {
            parts.extend(rsid::sound(mode, hz));
        }
        parts.retain(|p| !p.is_empty());
        let mut lead = Vec::new();
        for part in parts {
            lead.extend(match is_mirrored {
                true => turned_over(&part, hz),
                false => part,
            });
            lead.extend(std::iter::repeat_n(0.0, GAP));
        }
        lead
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How strong a tone is in the sound.
    fn strength(sound: &[f32], hz: f64) -> f64 {
        let sum = sound.iter().enumerate().fold((0.0, 0.0), |sum, (i, x)| {
            let turn = (hz * i as f64 / f64::from(RATE)).fract() * std::f64::consts::TAU;
            let x = f64::from(*x);
            (sum.0 + x * turn.cos(), sum.1 + x * turn.sin())
        });
        sum.0.hypot(sum.1) * 2.0 / sound.len() as f64
    }

    #[test]
    fn a_tone_goes_to_the_other_side() {
        let tone = |hz: f64| -> Vec<f32> {
            let turn = |i| (hz * f64::from(i) / f64::from(RATE)).fract() * std::f64::consts::TAU;
            (0..24_000).map(|i| 0.8 * turn(i).sin() as f32).collect()
        };
        for middle in [500.0, 1_500.0, 2_500.0] {
            let turned = turned_over(&tone(middle + 80.0), middle);
            assert_eq!(turned.len(), 24_000);
            let there = strength(&turned, middle - 80.0);
            assert!((0.7..0.9).contains(&there), "{middle}: {there}");
            assert!(strength(&turned, middle + 80.0) < 0.02);
            assert!(strength(&turned, 3.0 * middle + 80.0) < 0.05, "{middle}");
        }
    }
}
