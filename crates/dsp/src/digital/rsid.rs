// SPDX-License-Identifier: MPL-2.0

//! A short row of tones before a transmission that says in which mode it is and where its middle lies: RSID, by Patrick
//! Lindecker F6CTE.
//!
//! The tones, their length and the numbers of the modes are from his paper "Digimode identifiers" (2008, updated in
//! 2018) and from "Technical aspects of RS ID and Call ID" (ARRL and TAPR Digital Communications Conference 2010). They
//! name the kind of the code, Reed-Solomon with 15 signs of 4 bits of which 3 carry data, but not its polynomials. Those
//! were found by trying which of them fit the 15 tones of the recording "RS_ID_QPSK31" that he offers with it.

use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::band::REACH;
use super::{Mode, RATE};

/// Tones in a row, and how many different ones there are.
const LENGTH: usize = 15;
const TONES: usize = 16;
/// Hz between two tones, and how many follow each other in a second.
const STEP: f64 = 11_025.0 / 1_024.0;

/// The numbers of the modes, with our names. Some of them are only read by a later version.
const NUMBERS: [(u16, &str); 86] = [
    (1, "PSK31"),
    (2, "PSK63"),
    (3, "QPSK63"),
    (4, "PSK125"),
    (5, "QPSK125"),
    (9, "MT63-500 long"),
    (10, "MT63-500 short"),
    (12, "MT63-1000 long"),
    (13, "MT63-1000 short"),
    (15, "MT63-2000 long"),
    (17, "MT63-2000 short"),
    (39, "RTTY 45"),
    (40, "RTTY 50"),
    (41, "RTTY 75"),
    (43, "Throb 1"),
    (44, "Throb 2"),
    (45, "Throb 4"),
    (46, "ThrobX 1"),
    (47, "ThrobX 2"),
    (49, "Contestia 8/250"),
    (50, "Contestia 16/500"),
    (51, "Contestia 32/1000"),
    (52, "Contestia 8/500"),
    (53, "Contestia 16/1000"),
    (54, "Contestia 4/500"),
    (55, "Contestia 4/250"),
    (57, "MFSK16"),
    (60, "MFSK8"),
    (61, "RTTYM 8/250"),
    (62, "RTTYM 16/500"),
    (63, "RTTYM 32/1000"),
    (65, "RTTYM 8/500"),
    (66, "RTTYM 16/1000"),
    (67, "RTTYM 4/500"),
    (68, "RTTYM 4/250"),
    (69, "Olivia 8/250"),
    (70, "Olivia 16/500"),
    (71, "Olivia 32/1000"),
    (72, "Olivia 8/500"),
    (73, "Olivia 16/1000"),
    (74, "Olivia 4/500"),
    (75, "Olivia 4/250"),
    (84, "DominoEX 4"),
    (85, "DominoEX 5"),
    (86, "DominoEX 8"),
    (87, "DominoEX 11"),
    (88, "DominoEX 16"),
    (90, "DominoEX 22"),
    (104, "Feld Hell"),
    (106, "Hell 80"),
    (107, "FSK Hell 105"),
    (108, "FSK Hell 245"),
    (110, "QPSK31"),
    (116, "Olivia 8/1000"),
    (117, "Contestia 8/1000"),
    (119, "RTTYM 8/1000"),
    (126, "PSK250"),
    (127, "QPSK250"),
    (136, "THOR 4"),
    (137, "THOR 8"),
    (138, "THOR 16"),
    (139, "THOR 5"),
    (143, "THOR 11"),
    (145, "THOR 22"),
    (146, "ThrobX 4"),
    (147, "MFSK32"),
    (148, "MFSK11"),
    (152, "MFSK22"),
    (163, "Olivia 8/125"),
    (169, "Contestia 8/125"),
    (170, "RTTYM 8/125"),
    (173, "PSK500"),
    (191, "Contestia 64/2000"),
    (193, "Contestia 64/1000"),
    (194, "Contestia 64/500"),
    (201, "Contestia 32/2000"),
    (203, "Olivia 4/125"),
    (204, "Contestia 4/125"),
    (211, "Olivia 64/2000"),
    (214, "Olivia 8/2000"),
    (221, "Olivia 32/2000"),
    (229, "Olivia 4/1000"),
    (234, "Olivia 16/2000"),
    (238, "Olivia 4/2000"),
    (247, "Contestia 8/2000"),
    (259, "Contestia 16/2000"),
];

/// Newer modes send this number first and then one of these.
const MORE: u16 = 6;
const FURTHER: [(u16, &str); 1] = [(620, "MFSK64")];

/// What the three parts of a number are multiplied with, in the field of 16 with x^4 + x^3 + 1. Its roots are the third
/// to the fourteenth power of x.
const FACTORS: [u8; 13] = [8, 10, 9, 10, 1, 8, 2, 11, 9, 2, 3, 11, 1];

fn product(a: u8, b: u8) -> u8 {
    let mut a = a;
    let mut sum = 0;
    for bit in 0..4 {
        if b >> bit & 1 == 1 {
            sum ^= a;
        }
        a = if a & 8 == 0 {
            a << 1
        } else {
            a << 1 ^ 0b1_1001
        };
    }
    sum
}

/// The tones of a number, 0 is the lowest.
fn tones(number: u16) -> [u8; LENGTH] {
    let mut tones = [0; LENGTH];
    for place in 0..3 {
        let part = (number >> (8 - 4 * place) & 15) as u8;
        for (tone, factor) in tones[place..].iter_mut().zip(FACTORS) {
            *tone ^= product(part, factor);
        }
    }
    tones
}

fn number(mode: Mode) -> Option<u16> {
    let label = mode.label();
    NUMBERS.iter().find(|n| n.1 == label).map(|n| n.0)
}

/// Whether [`sound`] can name this mode.
pub fn is_possible(mode: Mode) -> bool {
    number(mode).is_some()
}

/// The tones that name this mode, around `hz`, at [`RATE`]. `None` if the mode has no number.
pub fn sound(mode: Mode, hz: f64) -> Option<Vec<f32>> {
    sound_as(mode, hz, false)
}

/// The same upside down for a lower sideband, which turns it back.
pub fn sound_as(mode: Mode, hz: f64, is_mirrored: bool) -> Option<Vec<f32>> {
    let sign = if is_mirrored { -1.0 } else { 1.0 };
    Some(row(number(mode)?, |beside| hz + sign * beside))
}

/// `place` makes the frequency of a tone from its distance to the middle.
fn row(number: u16, place: impl Fn(f64) -> f64) -> Vec<f32> {
    let tones = tones(number);
    let count = (LENGTH as f64 / STEP * f64::from(RATE)).round() as usize;
    let edge = f64::from(RATE) * 0.005;
    let mut phase = 0.0f64;
    (0..count)
        .map(|i| {
            let which = (i as f64 / f64::from(RATE) * STEP) as usize;
            let tone = f64::from(tones[which.min(LENGTH - 1)]);
            let hz = place((tone - (TONES - 1) as f64 / 2.0) * STEP);
            phase = (phase + hz / f64::from(RATE)).fract();
            // Without a click at both ends.
            let end = (i.min(count - 1 - i) as f64 / edge).min(1.0);
            ((TAU * phase).sin() * end) as f32
        })
        .collect()
}

/// A mode that a station has named.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub mode: Mode,
    /// Middle of the signal in Hz.
    pub hz: f64,
}

/// Samples of one tone, and how often there is a look at all of them.
const TONE: usize = 4_458;
const PARTS: usize = 3;
/// Length of the transformation: two tones are two places apart in it.
const SIZE: usize = 8_916;
/// Looks that belong to a row.
const LOOKS: usize = (LENGTH - 1) * PARTS + 1;
/// So many tones have to be the strongest ones in their place before the row is looked at closely.
const FITS: u8 = 7;
/// How unlikely a row is in noise, as a logarithm, above which it is believed. No single tone counts more than `MOST`,
/// so that other signals, some of whose tones fit by chance, are not taken for a row.
const LEAST: f32 = 60.0;
const MOST: f32 = 5.0;

/// One look at the band.
struct Look {
    /// Power at every place, the lowest frequency first.
    powers: Vec<f32>,
    /// Which of the 16 tones is the strongest if the lowest one is at this place.
    strongest: Vec<u8>,
}

/// A row that was found, while there may still be a better place for it.
struct Candidate {
    number: u16,
    place: usize,
    score: f32,
    /// Looks since then.
    age: usize,
    hz: f64,
}

/// Looks for such rows everywhere in the band.
pub struct Detector {
    fft: Arc<dyn Fft<f32>>,
    waiting: Vec<Complex32>,
    looks: VecDeque<Look>,
    /// All numbers that are known and their tones.
    known: Vec<(u16, [u8; LENGTH])>,
    /// Which of them have this tone at this time.
    having: Vec<Vec<u8>>,
    found: Vec<Candidate>,
    /// Where a row was found that only says that another one follows, and how many looks ago.
    follows: Vec<(f64, usize)>,
}

impl Default for Detector {
    fn default() -> Self {
        Self::new()
    }
}

impl Detector {
    pub fn new() -> Self {
        let has_mode = |label: &str| Mode::from_label(label).is_some();
        let all = NUMBERS.iter().chain(&FURTHER);
        let numbers = all.filter(|n| has_mode(n.1)).map(|n| n.0);
        let known: Vec<_> = numbers.chain([MORE]).map(|n| (n, tones(n))).collect();
        let mut having = vec![Vec::new(); LENGTH * TONES];
        for (which, (_, tones)) in known.iter().enumerate() {
            for (time, tone) in tones.iter().enumerate() {
                having[time * TONES + usize::from(*tone)].push(which as u8);
            }
        }
        Self {
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            waiting: Vec::new(),
            looks: VecDeque::new(),
            known,
            having,
            found: Vec::new(),
            follows: Vec::new(),
        }
    }

    /// The band is another one now.
    pub fn reset(&mut self) {
        self.waiting.clear();
        self.looks.clear();
        self.found.clear();
        self.follows.clear();
    }

    /// Takes the next part of the band, at [`RATE`]. Gives back what was named in it.
    pub fn process(&mut self, input: &[Complex32]) -> Vec<Found> {
        self.waiting.extend_from_slice(input);
        let mut named = Vec::new();
        let mut from = 0;
        while self.waiting.len() - from >= TONE {
            let look = self.look(from);
            if self.looks.len() == LOOKS {
                self.looks.pop_front();
            }
            self.looks.push_back(look);
            if self.looks.len() == LOOKS {
                self.search();
            }
            named.extend(self.finish());
            from += TONE / PARTS;
        }
        self.waiting.drain(..from);
        named
    }

    fn look(&self, from: usize) -> Look {
        let mut block = vec![Complex32::default(); SIZE];
        block[..TONE].copy_from_slice(&self.waiting[from..from + TONE]);
        self.fft.process(&mut block);
        let powers: Vec<f32> = (0..SIZE)
            .map(|i| block[(i + SIZE / 2) % SIZE].norm_sqr())
            .collect();
        let strongest = (0..SIZE - 2 * TONES)
            .map(|place| {
                let power = |tone: usize| powers[place + 2 * tone];
                (1..TONES).fold(0, |a, b| if power(b) > power(a) { b } else { a }) as u8
            })
            .collect();
        Look { powers, strongest }
    }

    /// The place of the lowest tone if the middle is at this frequency.
    fn place(hz: f64) -> f64 {
        hz * SIZE as f64 / f64::from(RATE) + SIZE as f64 / 2.0 - (TONES - 1) as f64
    }

    /// Looks for rows that end now.
    fn search(&mut self) {
        let times: [&Look; LENGTH] = std::array::from_fn(|i| &self.looks[i * PARTS]);
        let mut fits = vec![0u8; self.known.len()];
        let mut new = Vec::new();
        for place in Self::place(-REACH) as usize..Self::place(REACH) as usize {
            fits.fill(0);
            let mut most = 0;
            for (time, look) in times.iter().enumerate() {
                let tone = usize::from(look.strongest[place]);
                for which in &self.having[time * TONES + tone] {
                    let count = &mut fits[usize::from(*which)];
                    *count += 1;
                    most = most.max(*count);
                }
            }
            if most < FITS {
                continue;
            }
            for (which, _) in fits.iter().enumerate().filter(|f| *f.1 >= FITS) {
                let (number, tones) = &self.known[which];
                let (proof, score) = weigh(&times, tones, place);
                if proof > LEAST {
                    new.push((*number, place, score, middle(&times, tones, place)));
                }
            }
        }
        for (number, place, score, hz) in new {
            let is_same = |c: &&mut Candidate| c.number == number && c.place.abs_diff(place) < 4;
            match self.found.iter_mut().find(is_same) {
                Some(old) if old.score >= score => {}
                Some(old) => (old.place, old.score, old.age, old.hz) = (place, score, 0, hz),
                None => self.found.push(Candidate {
                    number,
                    place,
                    score,
                    age: 0,
                    hz,
                }),
            }
        }
    }

    /// Gives back what has no better place any more.
    fn finish(&mut self) -> Vec<Found> {
        self.found.iter_mut().for_each(|c| c.age += 1);
        self.follows.iter_mut().for_each(|f| f.1 += 1);
        // The second row begins soon after the first.
        self.follows.retain(|f| f.1 < 2 * LOOKS);
        let mut named = Vec::new();
        let (done, open) = std::mem::take(&mut self.found)
            .into_iter()
            .partition(|c| c.age > PARTS + 1);
        self.found = open;
        let done: Vec<Candidate> = done;
        for row in done {
            if row.number == MORE {
                self.follows.push((row.hz, 0));
                continue;
            }
            let is_after = |f: &(f64, usize)| (f.0 - row.hz).abs() < STEP;
            let label = match NUMBERS.iter().find(|n| n.0 == row.number) {
                Some(n) => Some(n.1),
                None if self.follows.iter().any(is_after) => {
                    let further = FURTHER.iter().find(|n| n.0 == row.number);
                    further.map(|n| n.1)
                }
                None => None,
            };
            named.extend(
                label
                    .and_then(Mode::from_label)
                    .map(|mode| Found { mode, hz: row.hz }),
            );
        }
        named
    }
}

/// How unlikely it is that noise has so much power in these tones, and how much there is, to compare places. Of a strong
/// row hardly a tone may be missing: then it is a part of something else that fits by chance.
fn weigh(times: &[&Look; LENGTH], tones: &[u8; LENGTH], place: usize) -> (f32, f32) {
    let mut proof = 0.0;
    let mut score = 0.0;
    let (mut strong, mut missing) = (0, 0);
    for (look, tone) in times.iter().zip(tones) {
        let all = &look.powers[place..place + 2 * TONES];
        let sum: f32 = all.iter().step_by(2).sum();
        let share = all[2 * usize::from(*tone)] / sum.max(1e-30);
        proof += (-((TONES - 1) as f32) * (1.0 - share).max(1e-6).ln()).min(MOST);
        score += share;
        strong += usize::from(share > 0.35);
        missing += usize::from(share < 0.1);
    }
    if strong > LENGTH / 2 && missing > 1 {
        return (0.0, score);
    }
    (proof, score)
}

/// The middle of the row in Hz, between two places.
fn middle(times: &[&Look; LENGTH], tones: &[u8; LENGTH], place: usize) -> f64 {
    let power = |beside: usize| -> f64 {
        let rows = times.iter().zip(tones);
        rows.map(|(look, tone)| {
            f64::from(look.powers[place - 1 + beside + 2 * usize::from(*tone)]).sqrt()
        })
        .sum()
    };
    let (below, here, above) = (power(0), power(1), power(2));
    let bend = below - 2.0 * here + above;
    let lean = match bend < 0.0 {
        true => (0.5 * (below - above) / bend).clamp(-0.5, 0.5),
        false => 0.0,
    };
    let middle = place as f64 + lean + (TONES - 1) as f64 - SIZE as f64 / 2.0;
    middle * f64::from(RATE) / SIZE as f64
}

#[cfg(test)]
mod tests {
    use super::super::tests::noise;
    use super::*;

    /// A row in the band as the upper sideband has it, in noise. `snr` is in dB against the noise in 2500 Hz.
    fn band(numbers: &[u16], hz: f64, snr: f32, seed: u32) -> Vec<Complex32> {
        // The strength of a tone against the noise in the whole band.
        let level = (10f32.powf(-snr / 10.0) * RATE as f32 / 2_500.0).sqrt();
        let mut row: Vec<Complex32> = Vec::new();
        for number in numbers {
            let (one, turned) = (
                super::row(*number, |b| hz + b),
                // A quarter of a turn later, for the other half of the signal.
                quarter(*number, hz),
            );
            row.extend(one.iter().zip(turned).map(|(s, c)| Complex32::new(c, *s)));
        }
        let mut all = noise(row.len() + RATE as usize, level, seed);
        // Not at a whole step of the detector.
        for (x, s) in all[RATE as usize / 3..].iter_mut().zip(row) {
            *x += s;
        }
        all
    }

    fn quarter(number: u16, hz: f64) -> Vec<f32> {
        let tones = tones(number);
        let mut phase = 0.0f64;
        let count = super::row(number, |b| b).len();
        (0..count)
            .map(|i| {
                let which = (i as f64 / f64::from(RATE) * STEP) as usize;
                let tone = f64::from(tones[which.min(LENGTH - 1)]) - 7.5;
                phase = (phase + (hz + tone * STEP) / f64::from(RATE)).fract();
                (TAU * phase).cos() as f32
            })
            .collect()
    }

    fn detect(band: &[Complex32]) -> Vec<Found> {
        let mut detector = Detector::new();
        let parts = band.chunks(960);
        parts.flat_map(|part| detector.process(part)).collect()
    }

    #[test]
    fn makes_the_tones_of_the_recording() {
        let heard = [0, 2, 3, 12, 13, 14, 12, 1, 13, 2, 15, 15, 3, 0, 14];
        assert_eq!(tones(110), heard);
        // Any two of them have at most two tones in the same place.
        for (i, a) in NUMBERS.iter().enumerate() {
            for b in &NUMBERS[..i] {
                let pairs = tones(a.0).into_iter().zip(tones(b.0));
                assert!(pairs.filter(|(a, b)| a == b).count() < 3, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn finds_every_mode_in_noise() {
        let modes: Vec<Mode> = Mode::all().filter(|m| is_possible(*m)).collect();
        assert!(modes.len() > 55, "{}", modes.len());
        let apart = 36_001.3 / modes.len() as f64;
        for (i, mode) in modes.into_iter().enumerate() {
            let hz = -18_000.0 + apart * i as f64;
            let found = detect(&band(&[number(mode).unwrap()], hz, -8.0, 5 + i as u32));
            assert_eq!(found.len(), 1, "{} {found:?}", mode.label());
            assert_eq!(found[0].mode, mode);
            assert!((found[0].hz - hz).abs() < 2.7, "{hz} {found:?}");
        }
    }

    #[test]
    fn finds_most_that_are_weak() {
        let found = (0..12)
            .filter(|i| {
                let hz = 1_500.0 + 1.3 * f64::from(*i);
                let found = detect(&band(&[72], hz, -14.0, 100 + i));
                assert!(found.iter().all(|f| (f.hz - hz).abs() < 4.0), "{found:?}");
                !found.is_empty()
            })
            .count();
        assert!(found >= 10, "{found}");
    }

    #[test]
    fn leaves_out_the_lower_side_of_am() {
        // Real sound has both sides. Upside down, a part of these rows is nearly that of DominoEX 16.
        let sound = [MORE, 620]
            .map(|n| row(n, |beside| 1_500.0 + beside))
            .concat();
        let mut band = noise(sound.len() + RATE as usize, 0.1, 8);
        band.iter_mut().zip(&sound).for_each(|(x, s)| x.re += s);
        let found = detect(&band);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].mode.label(), "MFSK64");
        assert!((found[0].hz - 1_500.0).abs() < 2.7);
    }

    #[test]
    fn finds_the_second_row_of_a_new_mode() {
        let found = detect(&band(&[MORE, 620], 1_500.0, 0.0, 3));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].mode.label(), "MFSK64");
        assert!(detect(&band(&[620], 1_500.0, 0.0, 3)).is_empty());
    }

    #[test]
    fn finds_nothing_in_noise_and_other_signals() {
        assert!(detect(&noise(60 * RATE as usize, 1.0, 9)).is_empty());
        for label in [
            "MFSK16",
            "DominoEX 11",
            "THOR 11",
            "MFSK11",
            "PSK31",
            "RTTY 45",
        ] {
            let mode = Mode::from_label(label).unwrap();
            let text = "CQ CQ de Q1ABC Q1ABC Q1ABC pse k ".repeat(4);
            assert!(
                detect(&super::super::signal(mode, &text)).is_empty(),
                "{label}"
            );
        }
    }

    #[test]
    fn is_right_in_a_lower_sideband() {
        let mode = Mode::from_label("QPSK31").unwrap();
        let sound = sound_as(mode, 1_500.0, true).unwrap();
        // What is sent above the middle arrives below it.
        let mut band = noise(sound.len() + RATE as usize, 0.1, 4);
        band.iter_mut().zip(&sound).for_each(|(x, s)| x.re += s);
        let found = detect(&band);
        assert!(
            found
                .iter()
                .any(|f| f.mode == mode && (f.hz + 1_500.0).abs() < 2.7)
        );
        assert!(sound.iter().all(|x| x.abs() <= 1.0));
    }
}
