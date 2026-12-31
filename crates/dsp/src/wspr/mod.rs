// SPDX-License-Identifier: MPL-2.0

//! WSPR: a callsign, a place and a power, sent in two minutes with so little signal that it is read far below the noise.
//!
//! A message has 50 bits. An error-correcting code makes 162 of them, and each is sent together with one bit of a fixed
//! pattern as a step between four tones, by which a receiver finds the start and the frequency.
//!
//! Written from "The WSPR Coding Process" by Andy Talbot, G4JNT, June 2009. The programs of the mode's authors are under
//! the GPL, and nothing here comes from them. The way of reading the signal is our own.

mod code;
mod decoder;
mod message;

pub use code::symbols;
pub use decoder::{Decode, decode};
pub use message::Report;

/// Sample rate of the sound for [`decode`].
pub const RATE: u32 = 12_000;
/// Samples of one symbol at [`RATE`].
const SYMBOL: usize = 8_192;
/// Symbols of a message.
pub const SYMBOLS: usize = 162;
/// A transmission begins every two minutes, this long after the even minute.
pub const SLOT: f64 = 120.0;
pub const START: f64 = 1.0;
/// The middle of the part of the sound in which the signals lie, and how far they lie from it, in Hz.
pub const MIDDLE: f64 = 1_500.0;
pub const AROUND: f64 = 100.0;

/// Distance between two tones in Hz, and symbols per second.
pub fn spacing() -> f64 {
    f64::from(RATE) / SYMBOL as f64
}

/// Seconds that a message takes.
pub fn length() -> f64 {
    (SYMBOLS * SYMBOL) as f64 / f64::from(RATE)
}

/// The fixed pattern, one bit with every symbol.
const SYNC: [u8; SYMBOLS] = [
    1, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1, 0, 1, 1, 1, 1, 0, 0, 0, 0, 0,
    0, 0, 1, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1, 0, 0, 0, 1, 1, 0, 1, 0,
    0, 0, 0, 1, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 0, 1, 0, 0, 1, 0, 1, 1, 0, 0, 0, 1, 1, 0, 1, 0, 1, 0,
    0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 1, 1, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1, 0, 0, 0, 1, 1, 1,
    0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 1, 0, 1, 1, 0, 0, 0, 1, 1, 0,
    0, 0,
];

/// The sound of a message at `rate`, with its lowest tone at `hz`. The power rises and falls softly at the ends.
pub fn sound(report: &Report, hz: f64, rate: u32) -> Option<Vec<f32>> {
    let symbols = symbols(report.pack()?);
    let each = f64::from(rate) / spacing();
    let count = (SYMBOLS as f64 * each).round() as usize;
    let edge = (f64::from(rate) * 0.02) as usize;
    let mut phase = 0.0f64;
    let sound = (0..count).map(|i| {
        let symbol = symbols[((i as f64 / each) as usize).min(SYMBOLS - 1)];
        let tone = hz + f64::from(symbol) * spacing();
        phase = (phase + std::f64::consts::TAU * tone / f64::from(rate)) % std::f64::consts::TAU;
        let from_end = i.min(count - 1 - i);
        let rise = (from_end as f64 / edge.max(1) as f64).min(1.0);
        (phase.sin() * (0.5 - 0.5 * (std::f64::consts::PI * rise).cos())) as f32
    });
    Some(sound.collect())
}

#[cfg(test)]
mod tests;
