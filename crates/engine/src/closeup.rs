// SPDX-License-Identifier: MPL-2.0

//! A fine spectrum of the 48 kHz around the receiver, for a waterfall in which signals of a few Hz can be told apart.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use perfect_sdr_dsp::{AUDIO_RATE, Complex32, Spectrum, Window};

use crate::{SpectrumFrame, lock};

/// Levels of a row, 5.9 Hz each.
const SIZE: usize = 8_192;
/// Samples between two rows. They overlap, because one alone is longer than a letter of a fast mode.
const STEP: usize = SIZE / 2;
/// Rows that wait at most, about three seconds.
const WAITING: usize = 32;
/// Time between two rows.
pub const CLOSE_ROW: Duration = Duration::from_micros(STEP as u64 * 1_000_000 / AUDIO_RATE as u64);

pub(crate) type Rows = Mutex<VecDeque<SpectrumFrame>>;

pub(crate) struct CloseUp {
    spectrum: Spectrum,
    kept: Vec<Complex32>,
    hz: f64,
}

impl CloseUp {
    pub fn new() -> Self {
        // One frame for each `SIZE` samples that it gets.
        let rate = AUDIO_RATE as f32 / SIZE as f32;
        Self {
            spectrum: Spectrum::new(AUDIO_RATE, SIZE, rate, Window::Hann),
            kept: Vec::new(),
            hz: 0.0,
        }
    }

    /// Takes the band around `hz` at [`AUDIO_RATE`].
    pub fn push(&mut self, part: &[Complex32], hz: f64, rows: &Rows) {
        if self.hz != hz {
            // A row over two places would show every signal twice.
            self.hz = hz;
            self.kept.clear();
        }
        self.kept.extend_from_slice(part);
        while self.kept.len() >= SIZE {
            self.spectrum.process(&self.kept[..SIZE], |levels| {
                let mut rows = lock(rows);
                if rows.len() == WAITING {
                    rows.pop_front();
                }
                rows.push_back(SpectrumFrame {
                    center: hz,
                    sample_rate: AUDIO_RATE,
                    levels,
                });
            });
            self.kept.drain(..STEP);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;

    #[test]
    fn two_close_carriers_are_two_lines() {
        let mut close = CloseUp::new();
        let rows = Rows::default();
        let tone: Vec<Complex32> = (0..AUDIO_RATE)
            .map(|i| {
                let at = |hz: f64| {
                    let turn = (hz * f64::from(i) / f64::from(AUDIO_RATE)).fract() * TAU;
                    Complex32::from_polar(0.1, turn as f32)
                };
                at(1_500.0) + at(1_531.25)
            })
            .collect();
        for part in tone.chunks(1_000) {
            close.push(part, 14.07e6, &rows);
        }
        let rows = rows.into_inner().unwrap();
        assert_eq!(rows.len(), 10);
        let row = rows.back().unwrap();
        let level = |hz: f64| row.levels[SIZE / 2 + (hz / 48e3 * SIZE as f64).round() as usize];
        assert!(level(1_500.0) > -25.0 && level(1_531.25) > -25.0);
        assert!(level(1_515.6) < level(1_500.0) - 10.0);
        assert!(level(3_000.0) < -80.0);
    }
}
