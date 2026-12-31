// SPDX-License-Identifier: MPL-2.0

//! Reads every WSPR signal in two minutes of sound.
//!
//! The 200 Hz in which the signals lie are brought down to a slow stream. A picture of that stream, with a column for
//! every eighth of a symbol, shows where the fixed pattern lies: for each start and each frequency the tones of the
//! pattern are compared with the others. The best places are read bit by bit, and the code tells whether a message
//! was really there.

use std::f64::consts::TAU;

use num_complex::Complex32;
use rustfft::FftPlanner;

use super::message::Report;
use super::{AROUND, MIDDLE, RATE, START, SYMBOL, SYMBOLS, SYNC, code, spacing};

/// One message that was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Decode {
    pub report: Report,
    /// The lowest tone in the sound, in Hz.
    pub hz: f64,
    /// How much later than usual the signal began, in seconds.
    pub late: f32,
    /// Above the noise in 2500 Hz, in dB.
    pub snr: f32,
}

/// The slow stream has every 32nd sample, so a symbol has 256 of them.
const SLOWER: usize = 32;
const SLOW_SYMBOL: usize = SYMBOL / SLOWER;
/// A column of the picture every eighth of a symbol, with rows half a tone apart.
const STEP: usize = SLOW_SYMBOL / 8;
const ROWS: usize = 2 * SLOW_SYMBOL;
/// Columns per symbol and rows per tone.
const ACROSS: usize = SLOW_SYMBOL / STEP;
const TONE: usize = 2;
/// How long before and after the usual start a signal is looked for, in seconds.
const EARLY: f64 = 2.0;
const LATE: f64 = 4.0;
/// So many of the best places are tried.
const TRIED: usize = 24;
/// The filter before the slow stream.
const TAPS: usize = 257;

/// The sound around [`MIDDLE`] as a slow stream of complex samples.
fn slow(sound: &[f32]) -> Vec<Complex32> {
    let rate = f64::from(RATE);
    let edge = 170.0 / rate;
    let middle = (TAPS / 2) as f64;
    let taps: Vec<f32> = (0..TAPS)
        .map(|i| {
            let x = i as f64 - middle;
            let sinc = if x == 0.0 {
                2.0 * edge
            } else {
                (TAU * edge * x).sin() / (std::f64::consts::PI * x)
            };
            let window = 0.54 - 0.46 * (TAU * i as f64 / (TAPS - 1) as f64).cos();
            (sinc * window) as f32
        })
        .collect();
    // The turn that brings the middle to zero repeats after a few samples, so a small table is enough.
    let turns: Vec<Complex32> = (0..RATE as usize / 100)
        .map(|i| {
            let angle = -TAU * MIDDLE * i as f64 / rate;
            Complex32::new(angle.cos() as f32, angle.sin() as f32)
        })
        .collect();
    let count = sound.len().saturating_sub(TAPS) / SLOWER;
    (0..count)
        .map(|n| {
            let from = n * SLOWER;
            let mut sum = Complex32::default();
            for (k, tap) in taps.iter().enumerate() {
                let i = from + k;
                sum += turns[i % turns.len()] * (sound[i] * tap);
            }
            sum
        })
        .collect()
}

/// How strong every row is in every column. Row `ROWS / 2` is [`MIDDLE`].
fn picture(stream: &[Complex32]) -> Vec<Vec<f32>> {
    let fft = FftPlanner::<f32>::new().plan_fft_forward(ROWS);
    let columns = stream.len().saturating_sub(SLOW_SYMBOL) / STEP;
    let mut buffer = vec![Complex32::default(); ROWS];
    (0..columns)
        .map(|c| {
            buffer.fill(Complex32::default());
            buffer[..SLOW_SYMBOL].copy_from_slice(&stream[c * STEP..c * STEP + SLOW_SYMBOL]);
            fft.process(&mut buffer);
            (0..ROWS)
                .map(|row| buffer[(row + ROWS / 2) % ROWS].norm())
                .collect()
        })
        .collect()
}

/// How clearly the pattern stands at a start and a row: the tones it asks for against the two others.
fn pattern(picture: &[Vec<f32>], column: usize, row: usize) -> f32 {
    let (mut fits, mut all) = (0.0, 0.0);
    for (n, sync) in SYNC.iter().enumerate() {
        let Some(at) = picture.get(column + n * ACROSS) else {
            break;
        };
        let [a, b, c, d] = [0, 1, 2, 3].map(|tone| at[row + tone * TONE]);
        let with = (b + d) - (a + c);
        fits += if *sync == 1 { with } else { -with };
        all += a + b + c + d;
    }
    if all > 0.0 { fits / all } else { 0.0 }
}

/// Reads every message. The sound begins `lead` seconds before the even minute and should reach to the end of the
/// messages, about 114 seconds after it.
pub fn decode(sound: &[f32], lead: f64) -> Vec<Decode> {
    let stream = slow(sound);
    let picture = picture(&stream);
    if picture.len() < SYMBOLS * ACROSS / 2 {
        return Vec::new();
    }
    let per_second = f64::from(RATE) / (SLOWER * STEP) as f64;
    // The filter delays the stream by half its length.
    let usual = (lead + START) * per_second - (TAPS / 2) as f64 / (SLOWER * STEP) as f64;
    let first = ((usual - EARLY * per_second).max(0.0)) as usize;
    let last = (usual + LATE * per_second) as usize;
    let hz_per_row = f64::from(RATE) / (SLOWER * ROWS) as f64;
    let reach = ((AROUND + 10.0) / hz_per_row) as usize;
    let rows = ROWS / 2 - reach..ROWS / 2 + reach - 3 * TONE;
    // The best start for every row.
    let mut places: Vec<(f32, usize, usize)> = rows
        .map(|row| {
            let best = (first..=last)
                .map(|column| (pattern(&picture, column, row), column))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            let (fit, column) = best.unwrap_or_default();
            (fit, column, row)
        })
        .collect();
    places.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut found: Vec<Decode> = Vec::new();
    let mut tried: Vec<usize> = Vec::new();
    for (fit, column, row) in places {
        if tried.len() >= TRIED || fit < 0.05 {
            break;
        }
        // The rows beside a signal show the same pattern, only weaker.
        if tried.iter().any(|t| t.abs_diff(row) < TONE) {
            continue;
        }
        tried.push(row);
        let Some(report) = read(&picture, column, row) else {
            continue;
        };
        if found.iter().any(|f| f.report == report) {
            continue;
        }
        found.push(Decode {
            report,
            hz: MIDDLE + (row as f64 - (ROWS / 2) as f64) * hz_per_row,
            late: ((column as f64 - usual) / per_second) as f32,
            snr: strength(&picture, column, row),
        });
    }
    found
}

/// The message at a place, if the code agrees that there is one.
fn read(picture: &[Vec<f32>], column: usize, row: usize) -> Option<Report> {
    let mut steps = [0.0f32; SYMBOLS];
    for (n, sync) in SYNC.iter().enumerate() {
        let at = picture.get(column + n * ACROSS)?;
        let low = row + usize::from(*sync) * TONE;
        steps[n] = at[low + 2 * TONE] - at[low];
    }
    let spread = (steps.iter().map(|s| s * s).sum::<f32>() / SYMBOLS as f32).sqrt();
    if spread <= 0.0 {
        return None;
    }
    // How sure a bit is for its size is not known exactly. A strong signal is read with any guess, a weak one with one
    // of them.
    [2.0, 3.5, 1.2].into_iter().find_map(|sure| {
        let likely = steps.map(|s| s / spread * sure);
        code::decode(&likely).and_then(Report::unpack)
    })
}

/// How far a signal is above the noise in 2500 Hz, in dB.
fn strength(picture: &[Vec<f32>], column: usize, row: usize) -> f32 {
    let (mut with, mut without) = (0.0f32, 0.0f32);
    let mut count = 0.0f32;
    for n in 0..SYMBOLS {
        let Some(at) = picture.get(column + n * ACROSS) else {
            break;
        };
        let tones = [0, 1, 2, 3].map(|tone| at[row + tone * TONE].powi(2));
        let strongest = tones.into_iter().fold(0.0, f32::max);
        with += strongest;
        // The three other tones hold noise only.
        without += (tones.iter().sum::<f32>() - strongest) / 3.0;
        count += 1.0;
    }
    if count == 0.0 || without <= 0.0 {
        return 0.0;
    }
    // The strongest of four is a little above the noise even without a signal.
    let signal = (with - 2.08 * without).max(without * 0.001);
    // A row takes as much noise as one tone is wide.
    let noise = without / spacing() as f32 * 2_500.0;
    10.0 * (signal / noise).log10()
}
