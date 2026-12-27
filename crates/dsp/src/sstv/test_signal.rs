// SPDX-License-Identifier: MPL-2.0

//! A picture and noise, to test the decoder without a radio.

use super::Mode;
pub use super::make::sound_with as sound;

/// A colorful picture with sharp edges in the size of this mode: three bytes per point, red first.
pub fn picture(mode: Mode) -> Vec<u8> {
    let (width, height) = mode.size();
    let mut pixels = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
            let color = if (u - 0.5).powi(2) + (v - 0.5).powi(2) < 0.04 {
                [230, 60, 40]
            } else if (0.1..0.14).contains(&u) || (0.1..0.14).contains(&v) {
                [250, 250, 250]
            } else {
                [
                    (40.0 + 180.0 * u) as u8,
                    (40.0 + 180.0 * v) as u8,
                    (220.0 - 180.0 * u) as u8,
                ]
            };
            pixels.extend(color);
        }
    }
    pixels
}

/// The same noise in every run, with this effective value.
pub fn noise(count: usize, level: f32) -> impl Iterator<Item = f32> {
    let mut state = 0x1234_5678_9abc_def1u64;
    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1u64 << 24) as f32
    };
    (0..count).map(move |_| {
        // Twelve even numbers between 0 and 1 are close to a normal distribution.
        let sum: f32 = (0..12).map(|_| random()).sum();
        (sum - 6.0) * level
    })
}
