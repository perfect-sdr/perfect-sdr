// SPDX-License-Identifier: MPL-2.0

//! Hears the beacons of NCDXF and IARU in the sound of a receiver in CW. Each sends its callsign at 22 words per minute
//! and then four dashes of a second with 100, 10, 1 and 0.1 watts. The callsign is known before, because the clock says
//! whose turn it is, so it is found by comparing and not by reading. That also works when nobody could read it.

use std::collections::VecDeque;
use std::f32::consts::TAU;

use crate::AUDIO_RATE;
use crate::morse::key;

/// Samples of a frame, 20 ms.
const FRAME: usize = AUDIO_RATE as usize / 50;
/// Frames in a second.
pub const FRAMES: usize = 50;
/// Pitches that are listened to: the first one, and how far they are apart, in Hz. A station that is tuned exactly is
/// heard at 700 Hz.
const LOWEST: f32 = 400.0;
const APART: f32 = 50.0;
const PITCHES: usize = 13;
/// Frames that are kept: one turn, and a bit for sound that comes late.
const KEPT: usize = 13 * FRAMES;

const SPEED: f32 = 22.0;
/// How alike callsign and sound must be, from 0 to 1. Noise reaches 0.35. What is loud and clear has to be more alike:
/// any other Morse code goes up and down too.
const ALIKE: (f32, f32) = (0.5, 0.8);
/// A dash counts from this power on, compared to the noise beside it.
const CLEAR: f32 = 2.0;
/// Noise in a pitch, as a part of that in the 2.5 kHz for which the strength is told. In dB.
const NARROW: f32 = 17.0;

/// Power at each pitch in 20 ms.
pub type Frame = [f32; PITCHES];

/// Turns sound into [`Frame`]s and keeps the last ones.
#[derive(Default)]
pub struct Tones {
    waiting: Vec<f32>,
    frames: VecDeque<Frame>,
}

impl Tones {
    pub fn process(&mut self, sound: &[f32]) {
        self.waiting.extend_from_slice(sound);
        let whole = self.waiting.len() / FRAME * FRAME;
        for part in self.waiting[..whole].chunks_exact(FRAME) {
            if self.frames.len() == KEPT {
                self.frames.pop_front();
            }
            self.frames.push_back(frame(part));
        }
        self.waiting.drain(..whole);
    }

    /// The oldest first.
    pub fn frames(&self) -> Vec<Frame> {
        self.frames.iter().copied().collect()
    }

    pub fn clear(&mut self) {
        self.waiting.clear();
        self.frames.clear();
    }
}

/// Goertzel's filter for each pitch.
fn frame(sound: &[f32]) -> Frame {
    std::array::from_fn(|i| {
        let hz = LOWEST + APART * i as f32;
        let turn = 2.0 * (TAU * hz / AUDIO_RATE as f32).cos();
        let (mut before, mut last) = (0.0f32, 0.0f32);
        for sample in sound {
            (before, last) = (last, sample + turn * last - before);
        }
        let power = last * last + before * before - turn * last * before;
        power * 4.0 / (sound.len() as f32).powi(2)
    })
}

/// A beacon that was heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    /// How many of the four dashes: 4 means that even 0.1 W arrives.
    pub dashes: u8,
    /// Strength of the callsign over the noise in 2.5 kHz, in dB.
    pub snr: f32,
}

/// Looks for this callsign and its dashes in the frames of a turn. The first frame is the begin of the turn or up to
/// some seconds earlier.
pub fn listen(frames: &[Frame], call: &str) -> Option<Heard> {
    let sign: Vec<f32> = key(call, SPEED)
        .chunks(FRAME)
        .map(|c| c.iter().sum::<f32>() / c.len() as f32)
        .collect();
    let length = sign.len();
    // The callsign has to end before the dashes would not fit any more.
    let starts = (frames.len() + 1).checked_sub(length)?.min(5 * FRAMES);
    let level = |pitch: usize, at: usize| frames[at][pitch].max(0.0).sqrt();
    let (mut best, mut pitch, mut start) = (0.0, 0, 0);
    for p in 0..PITCHES {
        let levels: Vec<f32> = (0..frames.len()).map(|at| level(p, at)).collect();
        for s in 0..starts {
            let alike = likeness(&levels[s..s + length], &sign);
            if alike > best {
                (best, pitch, start) = (alike, p, s);
            }
        }
    }
    let mut heights: Vec<f32> = (start..start + length).map(|at| level(pitch, at)).collect();
    heights.sort_by(f32::total_cmp);
    let part = |part: usize| heights[length * part / 100].max(1e-9);
    // Noise alone has about 11 dB.
    let clear = 20.0 * (part(85) / part(15)).log10();
    if best < ALIKE.0 + (ALIKE.1 - ALIKE.0) * ((clear - 12.0) / 10.0).clamp(0.0, 1.0) {
        return None;
    }
    let power = |at: usize| frames.get(at).map(|f| f[pitch]);
    // Noise is what is there while the key is up, away from its edges.
    let quiet = |i: usize| {
        sign[i.saturating_sub(1)..(i + 2).min(length)]
            .iter()
            .all(|k| *k < 0.01)
    };
    let mut pauses: Vec<f32> = (0..length)
        .filter(|i| quiet(*i))
        .filter_map(|i| power(start + i))
        .collect();
    pauses.sort_by(f32::total_cmp);
    // The middle value of noise is lower than its mean, and single clicks do not count in it.
    let noise = (pauses.get(pauses.len() / 2)? / 0.693).max(1e-15);
    let down: Vec<f32> = (0..length)
        .filter(|i| sign[*i] > 0.99)
        .filter_map(|i| power(start + i))
        .collect();
    let signal = down.iter().sum::<f32>() / down.len().max(1) as f32 - noise;
    let snr = 10.0 * (signal / noise).max(1e-3).log10() - NARROW;
    let last = sign.iter().rposition(|k| *k > 0.5)?;
    Some(Heard {
        dashes: dashes(&power, start + last + 1, noise),
        snr,
    })
}

/// How well both go up and down together, -1 to 1.
fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let mean = |x: &[f32]| x.iter().sum::<f32>() / x.len() as f32;
    let (ma, mb) = (mean(a), mean(b));
    let (mut both, mut of_a, mut of_b) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (x - ma, y - mb);
        both += x * y;
        of_a += x * x;
        of_b += y * y;
    }
    both / (of_a * of_b).sqrt().max(1e-20)
}

/// Counts the dashes after the callsign, which ended before the frame `from`.
fn dashes(power: &impl Fn(usize) -> Option<f32>, from: usize, noise: f32) -> u8 {
    let mean = |start: usize, length: usize| {
        let all: Vec<f32> = (start..start + length).map_while(power).collect();
        // One that is cut off is not known.
        (all.len() == length).then(|| all.iter().sum::<f32>() / length as f32)
    };
    // The pauses are not the same everywhere: before the first dash, and between two of them.
    let fits = |first: usize, pause: usize| {
        let dash = |k: usize| from + first + k * (FRAMES + pause);
        let edge = |k: usize| Some(mean(dash(k), FRAMES)? - mean(dash(k) + FRAMES, pause)?);
        let before = mean(from + first.saturating_sub(4), 4).unwrap_or(0.0);
        edge(0).unwrap_or(0.0) - before + 3.0 * edge(1).unwrap_or(0.0)
    };
    let ways = (3..45).flat_map(|first| (3..20).map(move |pause| (first, pause)));
    let best = ways.max_by(|a, b| fits(a.0, a.1).total_cmp(&fits(b.0, b.1)));
    let (first, pause) = best.unwrap_or((19, 5));
    (0..4)
        // Without its edges.
        .take_while(|k| {
            let start = from + first + k * (FRAMES + pause) + 4;
            mean(start, FRAMES - 8).is_some_and(|p| p > CLEAR * noise)
        })
        .count() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not really random, but it sounds like it, with a power of 1.
    fn noise(samples: usize, seed: u32) -> Vec<f32> {
        let mut state = seed;
        let mut even = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 24) as f32
        };
        (0..samples)
            .map(|_| (-2.0 * even().max(1e-9).ln()).sqrt() * (TAU * even()).cos())
            .collect()
    }

    /// One turn of a beacon that arrives with this strength over the noise in 2.5 kHz.
    fn turn(call: &str, snr: f32, pitch: f32, late: f32, seed: u32) -> Vec<Frame> {
        let second = AUDIO_RATE as usize;
        let mut down = vec![0.0; (late * second as f32) as usize];
        down.extend(key(call, SPEED));
        for watts in [100.0f32, 10.0, 1.0, 0.1] {
            down.extend(std::iter::repeat_n((watts / 100.0).sqrt(), second));
            down.extend(std::iter::repeat_n(0.0, second / 6));
        }
        down.resize(11 * second, 0.0);
        // The noise has its power in 24 kHz.
        let loud = (2.0 * 2500.0 / 24_000.0 * 10f32.powf(snr / 10.0)).sqrt();
        let mut tones = Tones::default();
        let sound: Vec<f32> = down
            .iter()
            .zip(noise(down.len(), seed))
            .enumerate()
            .map(|(i, (d, n))| {
                0.05 * (n + loud * d * (TAU * (pitch / AUDIO_RATE as f32 * i as f32).fract()).sin())
            })
            .collect();
        for block in sound.chunks(777) {
            tones.process(block);
        }
        tones.frames()
    }

    #[test]
    fn counts_the_dashes() {
        for seed in 1..5 {
            // Each dash is 10 dB weaker. The last one that is heard is 7 dB over the noise of a pitch.
            for (snr, dashes) in [(22.0, 4), (10.0, 3), (0.0, 2), (-10.0, 1)] {
                for (pitch, late) in [(700.0, 0.1), (655.0, 0.9)] {
                    let heard = listen(&turn("4X6TU", snr, pitch, late, seed), "4X6TU");
                    let heard = heard.unwrap_or_else(|| panic!("{snr} dB, {pitch} Hz"));
                    assert_eq!(heard.dashes, dashes, "{snr} dB, {pitch} Hz: {heard:?}");
                    assert!((heard.snr - snr).abs() < 4.0, "{snr} dB: {heard:?}");
                }
            }
        }
    }

    #[test]
    fn hears_nothing_in_noise() {
        for seed in 10..40 {
            let frames = turn("VK6RBP", -90.0, 700.0, 0.0, seed);
            assert_eq!(listen(&frames, "VK6RBP"), None);
        }
        assert_eq!(listen(&[], "VK6RBP"), None);
        assert_eq!(listen(&[[0.0; PITCHES]; 550], "VK6RBP"), None);
    }

    #[test]
    fn does_not_take_another_station_for_it() {
        let all = [
            "4U1UN", "VE8AT", "ZL6B", "VK6RBP", "ZS6DN", "5Z4B", "OH2B", "CS3B",
        ];
        for sends in all {
            let frames = turn(sends, 20.0, 700.0, 0.2, 3);
            for call in all {
                assert_eq!(
                    listen(&frames, call).is_some(),
                    call == sends,
                    "{sends}, {call}"
                );
            }
        }
        // Somebody who tunes his transmitter.
        let frames = vec![[0.1; PITCHES]; 550];
        assert_eq!(listen(&frames, "CS3B"), None);
    }

    #[test]
    fn keeps_only_the_last_turn() {
        let mut tones = Tones::default();
        tones.process(&vec![0.1; 20 * AUDIO_RATE as usize]);
        assert_eq!(tones.frames().len(), KEPT);
        tones.clear();
        assert!(tones.frames().is_empty());
    }
}
