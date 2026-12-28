// SPDX-License-Identifier: MPL-2.0

//! Measures how strong a signal is against the noise beside it, in dB in 2500 Hz as is usual among radio amateurs.

use std::f32::consts::TAU;
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

/// Remembers about so many seconds.
const MEMORY: f32 = 1.5;
/// This part of the places beside a signal is quieter than what is taken for the noise. The others may belong to somebody
/// else.
const QUIET: f32 = 0.3;

pub(super) struct Strength {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    waiting: Vec<Complex32>,
    /// Power at every place, zero in the middle.
    powers: Vec<f32>,
    /// Hz from one place to the next, and how far the band reaches to each side.
    place: f64,
    half: f64,
    width: f64,
    /// Looks at the band, and how many of them count.
    looks: f32,
    memory: f32,
}

impl Strength {
    /// `rate` is that of the samples, of which only `half` Hz to each side are useful. The signal is `width` Hz wide.
    pub fn new(rate: f64, width: f64, half: f64) -> Self {
        let size = ((8.0 * rate / width) as usize)
            .next_power_of_two()
            .clamp(64, 4_096);
        Self {
            fft: FftPlanner::new().plan_fft_forward(size),
            window: (0..size)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / size as f32).cos())
                .collect(),
            waiting: Vec::new(),
            powers: vec![0.0; size],
            place: rate / size as f64,
            half,
            width,
            looks: 0.0,
            memory: (MEMORY * rate as f32 / size as f32).max(1.0),
        }
    }

    pub fn process(&mut self, input: &[Complex32]) {
        self.waiting.extend_from_slice(input);
        let size = self.powers.len();
        let whole = self.waiting.len() / size * size;
        for part in self.waiting[..whole].chunks_exact(size) {
            let mut block: Vec<Complex32> = (part.iter().zip(&self.window))
                .map(|(x, w)| x * w)
                .collect();
            self.fft.process(&mut block);
            self.looks = (self.looks + 1.0).min(self.memory);
            for (i, power) in self.powers.iter_mut().enumerate() {
                let new = block[(i + size / 2) % size].norm_sqr();
                *power += (new - *power) / self.looks;
            }
        }
        self.waiting.drain(..whole);
    }

    /// For a signal whose middle is `hz` beside that of the band.
    pub fn snr(&self, hz: f64) -> Option<f32> {
        if self.looks < 1.0 {
            return None;
        }
        let middle = self.powers.len() as f64 / 2.0;
        let edge = self.width / 2.0 + self.place;
        let (mut inside, mut count, mut beside) = (0.0, 0.0, Vec::new());
        for (i, power) in self.powers.iter().enumerate() {
            let place = (i as f64 - middle) * self.place;
            if (place - hz).abs() <= edge {
                inside += power;
                count += 1.0;
            } else if place.abs() < self.half {
                beside.push(*power);
            }
        }
        if beside.len() < 4 {
            return None;
        }
        beside.sort_unstable_by(f32::total_cmp);
        let quiet = beside[(beside.len() as f32 * QUIET) as usize];
        // How far that is below the mean, for a sum of so many looks (Wilson and Hilferty).
        let mean = 1.0 - 1.0 / (9.0 * self.looks) - 0.524 / (3.0 * self.looks.sqrt());
        let noise = (quiet / mean.powi(3)).max(1e-20);
        // The window makes a place one and a half times as wide.
        let wide = 2_500.0 / self.place as f32;
        let signal = (inside - count * noise).max(0.02 * inside);
        Some(crate::power_db(signal / (noise * wide)).clamp(-30.0, 60.0))
    }
}
