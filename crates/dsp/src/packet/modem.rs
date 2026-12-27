// SPDX-License-Identifier: MPL-2.0

//! From the radio signal to bits and back.

use std::collections::VecDeque;
use std::f32::consts::TAU;

use num_complex::Complex32;

use super::frame::Frames;
use super::{Packet, RATE, Way};
use crate::digital::front::Tuner;
use crate::{DecimatingFir, lowpass_taps};

/// The tones of [`Way::Afsk1200`], one and zero.
const TONES: [f64; 2] = [1_200.0, 2_200.0];
/// How far the frequency goes up and down when sending with tones and without.
const DEVIATION: [f64; 2] = [3_000.0, 2_400.0];
/// Radios make high tones louder or quieter, so the zero is weighed in several ways at once.
const WEIGHTS: [f32; 5] = [0.45, 0.7, 1.0, 1.4, 2.2];
/// Tuned wrong by so many Hz it is still read on shortwave.
const PLACES: [f64; 5] = [0.0, -40.0, 40.0, -80.0, 80.0];

/// Finds the bits in a level that goes above and below zero.
struct Link {
    /// Symbols per sample.
    step: f32,
    /// Changes come at 0, the middle of a symbol is at 0.5.
    phase: f32,
    before: f32,
    level: bool,
    /// The last bits, to undo the scrambling.
    scrambled: Option<u32>,
    frames: Frames,
}

impl Link {
    fn new(step: f64, is_scrambled: bool) -> Self {
        Self {
            step: step as f32,
            phase: 0.0,
            before: 0.0,
            level: false,
            scrambled: is_scrambled.then_some(0),
            frames: Frames::default(),
        }
    }

    fn push(&mut self, x: f32) -> Option<Vec<u8>> {
        let last = std::mem::replace(&mut self.before, x);
        let old = self.phase;
        self.phase += self.step;
        let mut sample = None;
        if old < 0.5 && self.phase >= 0.5 {
            let part = (0.5 - old) / self.step;
            sample = Some(last + (x - last) * part);
        }
        if (last > 0.0) != (x > 0.0) {
            let part = last / (last - x);
            let there = (old + part * self.step).rem_euclid(1.0);
            let late = if there < 0.5 { there } else { there - 1.0 };
            let speed = if self.frames.is_inside { 0.12 } else { 0.35 };
            self.phase -= speed * late;
        }
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        let mut level = sample? > 0.0;
        if let Some(past) = &mut self.scrambled {
            let bit = u32::from(level);
            level = (bit ^ *past >> 11 ^ *past >> 16) & 1 == 1;
            *past = *past << 1 | bit;
        }
        // A change is a zero.
        let bit = level == self.level;
        self.level = level;
        self.frames.push(bit)
    }
}

/// Compares the strength of two tones over the length of a symbol.
struct Pair {
    waves: [Vec<Complex32>; 2],
    past: VecDeque<Complex32>,
}

impl Pair {
    fn new(rate: f64, tones: [f64; 2], baud: f64) -> Self {
        let length = (rate / baud).round() as usize;
        let wave = |hz: f64| {
            let turn = |i: usize| -TAU * (hz * i as f64 / rate).fract() as f32;
            (0..length)
                .map(|i| Complex32::from_polar(1.0, turn(i)))
                .collect()
        };
        Self {
            waves: tones.map(wave),
            past: vec![Complex32::default(); length].into(),
        }
    }

    fn push(&mut self, x: Complex32) -> [f32; 2] {
        self.past.pop_front();
        self.past.push_back(x);
        let strength = |wave: &Vec<Complex32>| {
            let sum: Complex32 = self.past.iter().zip(wave).map(|(x, w)| x * w).sum();
            sum.norm()
        };
        [strength(&self.waves[0]), strength(&self.waves[1])]
    }
}

struct Branch {
    tuner: Tuner,
    offset: f64,
    pair: Pair,
    links: Vec<Link>,
}

enum Work {
    Tones(Vec<Branch>),
    Direct(Box<Direct>),
}

struct Direct {
    tuner: Tuner,
    shape: DecimatingFir<f32>,
    middle: f32,
    link: Link,
}

/// Reads all packets at one place of the band.
pub struct Reader {
    way: Way,
    work: Work,
    last: Complex32,
    /// Frames that came a moment ago, with the sample number, because several branches read the same.
    recent: Vec<(u64, Vec<u8>)>,
    count: u64,
}

impl Reader {
    /// `hz` is the middle of the signal in a band at [`RATE`].
    pub fn new(way: Way, hz: f64) -> Self {
        let baud = way.baud();
        let from = f64::from(RATE);
        let branch = |offset: f64, half: f32, rate: f64, tones, weights: usize| Branch {
            tuner: Tuner::new(from, hz + offset, half, rate),
            offset,
            pair: Pair::new(rate, tones, baud),
            links: (0..weights)
                .map(|_| Link::new(baud / rate, false))
                .collect(),
        };
        let work = match way {
            Way::Afsk1200 => {
                let tones = branch(0.0, 6_500.0, 24_000.0, TONES, WEIGHTS.len());
                Work::Tones(vec![tones])
            }
            Way::Hf300 => {
                let of = |place| branch(place, 260.0, 4_800.0, [100.0, -100.0], WEIGHTS.len());
                Work::Tones(PLACES.map(of).into())
            }
            Way::Fsk9600 => Work::Direct(Box::new(Direct {
                tuner: Tuner::new(from, hz, 9_000.0, from),
                shape: DecimatingFir::new(lowpass_taps(from as f32, 5_200.0, 5_000.0), 1),
                middle: 0.0,
                link: Link::new(baud / from, true),
            })),
        };
        Self {
            way,
            work,
            last: Complex32::default(),
            recent: Vec::new(),
            count: 0,
        }
    }

    pub fn way(&self) -> Way {
        self.way
    }

    /// The signal is now at this place.
    pub fn move_to(&mut self, hz: f64) {
        match &mut self.work {
            Work::Tones(branches) => {
                branches
                    .iter_mut()
                    .for_each(|b| b.tuner.tune(hz + b.offset));
            }
            Work::Direct(direct) => direct.tuner.tune(hz),
        }
    }

    /// Takes the next part of the band and gives back the packets that ended in it.
    pub fn process(&mut self, input: &[Complex32]) -> Vec<Packet> {
        self.count += input.len() as u64;
        let mut fresh = Vec::new();
        let mut frames = Vec::new();
        let mut turn = |x: Complex32| {
            let last = std::mem::replace(&mut self.last, x);
            (x * last.conj()).arg()
        };
        match &mut self.work {
            Work::Tones(branches) => {
                for branch in branches {
                    fresh.clear();
                    branch.tuner.process(input, &mut fresh);
                    for x in &fresh {
                        let x = match self.way {
                            Way::Afsk1200 => Complex32::new(turn(*x), 0.0),
                            _ => *x,
                        };
                        let [one, zero] = branch.pair.push(x);
                        for (link, weight) in branch.links.iter_mut().zip(WEIGHTS) {
                            frames.extend(link.push(one - weight * zero));
                        }
                    }
                }
            }
            Work::Direct(direct) => {
                let Direct {
                    tuner,
                    shape,
                    middle,
                    link,
                } = &mut **direct;
                tuner.process(input, &mut fresh);
                let turns: Vec<f32> = fresh.into_iter().map(turn).collect();
                let mut shaped = Vec::new();
                shape.process(&turns, &mut shaped);
                for x in shaped {
                    // Tuned wrong the whole signal lies higher or lower.
                    *middle += 0.004 * (x - *middle);
                    frames.extend(link.push(x - *middle));
                }
            }
        }
        let now = self.count;
        self.recent.retain(|(at, _)| now - at < u64::from(RATE) / 2);
        let mut packets = Vec::new();
        for frame in frames {
            if self.recent.iter().any(|(_, f)| *f == frame) {
                continue;
            }
            packets.extend(Packet::from_bytes(&frame));
            self.recent.push((now, frame));
        }
        packets
    }
}

/// The levels of a packet, one for each symbol: high or low.
fn levels(way: Way, packet: &Packet) -> Vec<bool> {
    // A quarter of a second in which the radios switch over.
    let flags = (way.baud() / 4.0 / 8.0) as usize;
    let mut level = false;
    let mut past = 0u32;
    let bits = packet.bits(flags);
    let levels = bits.into_iter().map(|bit| {
        level ^= !bit;
        if way != Way::Fsk9600 {
            return level;
        }
        let bit = (u32::from(level) ^ past >> 11 ^ past >> 16) & 1;
        past = past << 1 | bit;
        bit == 1
    });
    levels.collect()
}

/// What goes into the microphone socket of a radio, at [`RATE`] and never louder than 1. For [`Way::Hf300`] in the middle
/// of a sideband at `hz`, which means nothing for the others. 9600 baud needs a socket that lets everything through.
pub fn sound(way: Way, packet: &Packet, hz: f64) -> Vec<f32> {
    let levels = levels(way, packet);
    let samples = f64::from(RATE) / way.baud();
    let count = (levels.len() as f64 * samples) as usize;
    if way == Way::Fsk9600 {
        let shape = lowpass_taps(RATE as f32, 5_200.0, 5_000.0);
        let mut fir = DecimatingFir::new(shape, 1);
        let at = |i: usize| levels.get((i as f64 / samples) as usize) == Some(&true);
        let raw: Vec<f32> = (0..count).map(|i| if at(i) { 0.8 } else { -0.8 }).collect();
        let mut sound = Vec::new();
        fir.process(&raw, &mut sound);
        return sound;
    }
    let tones = match way {
        Way::Hf300 => [hz + 100.0, hz - 100.0],
        _ => TONES,
    };
    let mut phase = 0.0f64;
    (0..count)
        .map(|i| {
            let level = levels[((i as f64 / samples) as usize).min(levels.len() - 1)];
            phase = (phase + tones[usize::from(!level)] / f64::from(RATE)).fract();
            (std::f64::consts::TAU * phase).sin() as f32
        })
        .collect()
}

/// The radio signal around zero, at [`RATE`].
pub fn signal(way: Way, packet: &Packet) -> Vec<Complex32> {
    let turn = |x: f64| Complex32::from_polar(1.0, (std::f64::consts::TAU * x) as f32);
    if way == Way::Hf300 {
        // Both sidebands of the sound at 0 Hz would fall together, so the tones are made here.
        let levels = levels(way, packet);
        let samples = f64::from(RATE) / way.baud();
        let mut phase = 0.0f64;
        return (0..(levels.len() as f64 * samples) as usize)
            .map(|i| {
                let level = levels[((i as f64 / samples) as usize).min(levels.len() - 1)];
                let hz = if level { 100.0 } else { -100.0 };
                phase = (phase + hz / f64::from(RATE)).fract();
                turn(phase)
            })
            .collect();
    }
    let deviation = DEVIATION[usize::from(way == Way::Fsk9600)];
    let mut phase = 0.0f64;
    let sound = sound(way, packet, 0.0).into_iter();
    sound
        .map(|x| {
            phase = (phase + deviation * f64::from(x) / f64::from(RATE)).fract();
            turn(phase)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digital::tests::noise;

    fn packet(i: usize) -> Packet {
        let of = |text: &str| text.parse().unwrap();
        let text = format!("!4903.50N/07201.75W-Test number {i} of all");
        Packet::broadcast(of("Q1ABC-9"), of("APRS"), vec![of("WIDE1-1")], &text)
    }

    /// Ten packets at a place of the band. `snr` is in dB inside the width of the way.
    fn heard(way: Way, hz: f64, tuned: f64, snr: f64) -> usize {
        let mut all = Vec::new();
        for i in 0..10 {
            all.extend(signal(way, &packet(i)));
            all.extend(vec![Complex32::default(); 7_000 + 37 * i]);
        }
        let level = (10f64.powf(-snr / 10.0) * f64::from(RATE) / way.width()).sqrt();
        let mut band = noise(all.len(), level as f32, 3);
        for (i, (to, x)) in band.iter_mut().zip(&all).enumerate() {
            let turn = (hz * i as f64 / f64::from(RATE)).fract() as f32 * TAU;
            *to += x * Complex32::from_polar(1.0, turn);
        }
        let mut reader = Reader::new(way, tuned);
        let found: Vec<_> = band.chunks(960).flat_map(|b| reader.process(b)).collect();
        found.iter().enumerate().for_each(|(i, p)| {
            assert!((0..10).any(|k| *p == packet(k)), "{way:?} {i}: {p:?}");
        });
        found.len()
    }

    #[test]
    fn reads_clear_packets() {
        for way in Way::ALL {
            assert_eq!(heard(way, 5_000.0, 5_000.0, 30.0), 10, "{way:?}");
        }
    }

    #[test]
    fn reads_packets_beside_the_place_that_was_tuned() {
        assert_eq!(heard(Way::Afsk1200, 5_000.0, 6_500.0, 25.0), 10);
        assert_eq!(heard(Way::Fsk9600, 5_000.0, 5_800.0, 30.0), 10);
        assert_eq!(heard(Way::Hf300, 1_600.0, 1_545.0, 15.0), 10);
    }

    #[test]
    fn reads_weak_packets() {
        for (way, snr) in [
            (Way::Afsk1200, 10.0),
            (Way::Fsk9600, 15.0),
            (Way::Hf300, 10.0),
        ] {
            let count = heard(way, -3_000.0, -3_000.0, snr);
            assert!(count >= 8, "{way:?} {count}");
        }
    }

    #[test]
    fn finds_nothing_in_noise() {
        let band = noise(20 * RATE as usize, 0.3, 11);
        for way in Way::ALL {
            let mut reader = Reader::new(way, 1_000.0);
            assert!(band.chunks(960).all(|b| reader.process(b).is_empty()));
        }
    }

    /// A receiver makes the high tone quieter if the sender did not make it louder.
    #[test]
    fn reads_tones_of_different_strength() {
        for ratio in [0.35f32, 2.8] {
            let mut pair = Pair::new(48e3, TONES, 1_200.0);
            let mut links: Vec<Link> = WEIGHTS.map(|_| Link::new(1_200.0 / 48e3, false)).into();
            let sound = sound(Way::Afsk1200, &packet(0), 0.0);
            let mut count = 0;
            let mut last = [0.0; 2];
            for x in &sound {
                // Goes up with the frequency, or down.
                let y = if ratio > 1.0 {
                    x - last[0]
                } else {
                    *x + 0.93 * last[1]
                };
                last = [*x, y];
                let [one, zero] = pair.push(Complex32::new(y, 0.0));
                for (link, weight) in links.iter_mut().zip(WEIGHTS) {
                    count += usize::from(link.push(one - weight * zero).is_some());
                }
            }
            assert!(count > 0, "{ratio}");
        }
    }
}
