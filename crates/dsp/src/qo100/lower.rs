// SPDX-License-Identifier: MPL-2.0

//! Recognizes the lower beacon of the transponder, which sends Morse code. It never goes off: the marks are on its
//! frequency and the pauses 400 Hz below. A radio that receives only a few kHz around it never sees the beacon in the
//! middle, so this one has to tell the drift there.

use std::collections::VecDeque;
use std::f32::consts::TAU;

use rustfft::FftPlanner;

use crate::Complex32;

/// How far the beacon in the middle of the transponder is above the marks of this one, in Hz.
pub const BELOW: f64 = 250e3;
/// How far the pauses are sent below the marks, in Hz.
const SHIFT: f64 = 400.0;
/// How far that may seem to be off, in Hz.
const LOOSE: f32 = 40.0;
/// Width of the parts of the band that are compared to find two lines, in Hz.
const CELL: f64 = 15.0;
/// Seconds that are listened to before deciding.
pub const SECONDS: f32 = 1.6;
/// Length of the pieces in which one of the two tones has to be alone, in seconds. Both tones turn a whole number of
/// times in it, so neither disturbs the other.
const PIECE: f32 = 0.02;
/// Pairs of lines that are tried one after the other.
const CANDIDATES: usize = 4;

/// What a listen has shown.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Heard {
    /// Marks and pauses take turns. Where the marks are, in Hz from the middle of the channel.
    Keyed(f32),
    /// Only the tone of the marks, as in the long dash between the texts.
    Steady(f32),
}

/// Where two lines stand [`SHIFT`] apart in the band, as Hz of the upper one from the middle of the band, the clearest
/// first. Only offsets between `from` and `to` are looked at.
pub fn candidates(spectra: &VecDeque<Vec<Complex32>>, rate: f64, from: f64, to: f64) -> Vec<f64> {
    let Some(size) = spectra.front().map(Vec::len) else {
        return Vec::new();
    };
    let width = rate / size as f64;
    let step = ((CELL / width).round() as usize).max(1);
    let half = (size / 2) as f64;
    let first = (((from / width + half).max(0.0)) as usize) / step;
    let last = (((to / width + half).clamp(0.0, size as f64)) as usize) / step;
    if last <= first {
        return Vec::new();
    }
    let levels: Vec<f32> = (first..last)
        .map(|i| {
            let bins = (i * step..(i + 1) * step).map(|bin| (bin + size / 2) % size);
            bins.flat_map(|bin| spectra.iter().map(move |s| s[bin].norm_sqr()))
                .sum()
        })
        .collect();
    let apart = (SHIFT / (step as f64 * width)).round() as usize;
    // A line stands out of what is 100 Hz beside it.
    let beside = (100.0 / (step as f64 * width)).round() as usize;
    let at = |i: usize| levels[i - 1].max(levels[i]).max(levels[i + 1]);
    let is_line = |i: usize| at(i) > 6.0 * levels[i - beside].max(levels[i + beside]);
    let reach = beside + 1;
    if levels.len() < apart + 2 * reach + 1 {
        return Vec::new();
    }
    let mut pairs: Vec<(usize, f32)> = (reach..levels.len() - apart - reach)
        .filter(|i| levels[*i] >= levels[i - 1] && levels[*i] >= levels[i + 1])
        .filter(|i| is_line(*i) && is_line(i + apart))
        .map(|i| (i + apart, at(i).min(at(i + apart))))
        .collect();
    pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut chosen: Vec<usize> = Vec::new();
    for (i, _) in pairs {
        if chosen.len() == CANDIDATES {
            break;
        }
        if chosen.iter().all(|c| c.abs_diff(i) > 2) {
            chosen.push(i);
        }
    }
    let hz = |i: usize| (((first + i) * step) as f64 + step as f64 / 2.0 - half) * width;
    chosen.into_iter().map(hz).collect()
}

/// Whether the beacon is in this channel, with its marks near `guess` Hz from the middle of the channel.
pub fn hear(channel: &[Complex32], rate: f32, guess: f32) -> Option<Heard> {
    let size = channel.len().next_power_of_two();
    let mut spectrum: Vec<Complex32> = channel
        .iter()
        .enumerate()
        .map(|(i, x)| x * (0.5 - 0.5 * (TAU * i as f32 / channel.len() as f32).cos()))
        .collect();
    spectrum.resize(size, Complex32::default());
    FftPlanner::new()
        .plan_fft_forward(size)
        .process(&mut spectrum);
    let width = rate / size as f32;
    let level = |bin: i64| spectrum[bin.rem_euclid(size as i64) as usize].norm_sqr();
    // The strongest line near a frequency, and how strong it is.
    let line = |hz: f32, loose: f32| {
        let (from, to) = (((hz - loose) / width) as i64, ((hz + loose) / width) as i64);
        let top = (from..=to).max_by(|a, b| level(*a).total_cmp(&level(*b)))?;
        let sum: f32 = (-2..=2).map(|i| level(top + i)).sum();
        let lean: f32 = (-2..=2).map(|i| i as f32 * level(top + i)).sum();
        Some(((top as f32 + lean / sum.max(1e-30)) * width, sum))
    };
    let (mark, mark_power) = line(guess, LOOSE)?;
    let (pause, pause_power) = line(mark - SHIFT as f32, LOOSE)?;

    let piece = (rate * PIECE).round() as usize;
    let power = |part: &[Complex32], from: usize, hz: f32| {
        let step = TAU * hz / rate;
        let sum: Complex32 = (part.iter().enumerate())
            .map(|(i, x)| x * Complex32::from_polar(1.0, -step * (from + i) as f32))
            .sum();
        sum.norm_sqr() / part.len() as f32
    };
    let shift = SHIFT as f32;
    let (mut marks, mut pauses, mut pieces) = (0, 0, 0);
    let mut noise = [0.0f32; 2];
    let mut tones = Vec::new();
    for (i, part) in channel.chunks_exact(piece).enumerate() {
        let from = i * piece;
        tones.push((power(part, from, mark), power(part, from, pause)));
        noise[0] += power(part, from, mark + shift);
        noise[1] += power(part, from, pause - shift);
        pieces += 1;
    }
    if pieces < 20 {
        return None;
    }
    let noise = noise[0].min(noise[1]) / pieces as f32;
    for (up, down) in tones {
        if up > 4.0 * down && up > 10.0 * noise {
            marks += 1;
        } else if down > 4.0 * up && down > 10.0 * noise {
            pauses += 1;
        }
    }
    let part = |count: i32| count as f32 / pieces as f32;
    if part(marks) >= 0.2 && part(pauses) >= 0.15 && part(marks + pauses) >= 0.6 {
        return Some(Heard::Keyed(mark));
    }
    let is_alone = mark_power > 30.0 * pause_power;
    (part(marks) >= 0.9 && is_alone).then_some(Heard::Steady(mark))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::AUDIO_RATE;
    use crate::morse::key;
    use crate::qo100::test_signal::Noise;

    /// The beacon sending this text, with the marks at `hz`, in noise of 1 per sample. `snr` in dB in 2.5 kHz.
    pub fn beacon(text: &str, rate: f32, hz: f32, snr: f32, seconds: f32) -> Vec<Complex32> {
        // Without a text the key stays down.
        let keyed = match text {
            "" => vec![1.0],
            _ => key(text, 12.0),
        };
        let amplitude = (10f32.powf(snr / 10.0) * 2500.0 / rate).sqrt();
        let mut random = Noise::new(7);
        let mut turns = 0.0f64;
        (0..(rate * seconds) as usize)
            .map(|i| {
                let at = (i as f64 * AUDIO_RATE as f64 / rate as f64) as usize % keyed.len();
                let tone = if keyed[at] > 0.5 {
                    hz
                } else {
                    hz - SHIFT as f32
                };
                turns = (turns + tone as f64 / rate as f64).fract();
                Complex32::from_polar(amplitude, turns as f32 * TAU) + random.sample()
            })
            .collect()
    }

    #[test]
    fn hears_the_beacon_and_where_its_marks_are() {
        for (rate, hz, snr) in [(3750.0, 212.0, 25.0), (9375.0, -131.0, 12.0)] {
            let sound = beacon("HI DE QO100", rate, hz, snr, SECONDS);
            let heard = hear(&sound, rate, hz + 9.0);
            assert!(
                matches!(heard, Some(Heard::Keyed(at)) if (at - hz).abs() < 5.0),
                "{heard:?}"
            );
        }
    }

    #[test]
    fn takes_neither_the_pauses_nor_plain_morse_code_for_it() {
        let sound = beacon("HI DE QO100", 3750.0, 200.0, 25.0, SECONDS);
        assert_eq!(hear(&sound, 3750.0, 200.0 - SHIFT as f32), None);
        // A station that goes off in the pauses.
        let keyed = key("CQ CQ DE Q0ABC", 12.0);
        let mut random = Noise::new(3);
        let plain: Vec<Complex32> = (0..(3750.0 * SECONDS) as usize)
            .map(|i| {
                let on = keyed[i * AUDIO_RATE as usize / 3750 % keyed.len()];
                Complex32::from_polar(on * 4.0, TAU * 200.0 * i as f32 / 3750.0) + random.sample()
            })
            .collect();
        assert_eq!(hear(&plain, 3750.0, 200.0), None);
        let noise: Vec<Complex32> = (0..6000).map(|_| random.sample()).collect();
        assert_eq!(hear(&noise, 3750.0, 200.0), None);
    }

    #[test]
    fn hears_the_long_dash() {
        let dash: Vec<Complex32> = (0..6000)
            .map(|i| Complex32::from_polar(3.0, TAU * 200.0 * i as f32 / 3750.0))
            .collect();
        let heard = hear(&dash, 3750.0, 195.0);
        assert!(matches!(heard, Some(Heard::Steady(at)) if (at - 200.0).abs() < 5.0));
    }
}
