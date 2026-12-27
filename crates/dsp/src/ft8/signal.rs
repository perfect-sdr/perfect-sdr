// SPDX-License-Identifier: MPL-2.0

//! A message as sound. The steps between the tones are rounded, which keeps the signal narrow.

use std::f64::consts::{LN_2, PI, TAU};

use super::{Message, Protocol, RUN, code};

/// The tone of each symbol. `None` if the message cannot be sent.
pub fn tones(protocol: Protocol, message: &Message) -> Option<Vec<u8>> {
    Some(tones_of(protocol, message.write()?))
}

pub(super) fn tones_of(protocol: Protocol, bits: u128) -> Vec<u8> {
    word_tones(protocol, &code::encode(bits ^ protocol.change()))
}

pub(super) fn word_tones(protocol: Protocol, word: &code::Word) -> Vec<u8> {
    let mut tones = vec![0; protocol.symbols()];
    for (start, pattern) in protocol.patterns() {
        tones[start..start + pattern.len()].copy_from_slice(pattern);
    }
    let places = protocol.runs().flat_map(|start| start..start + RUN);
    for (i, place) in places.enumerate() {
        let bits = (0..protocol.bits()).map(|k| word.get(i * protocol.bits() + k));
        let value = bits.fold(0, |value, bit| value << 1 | usize::from(bit));
        tones[place] = protocol.gray()[value];
    }
    tones
}

/// The integral of the bell curve from zero, twice. After Abramowitz and Stegun, 7.1.26.
fn erf(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let parts = [
        1.061_405_429,
        -1.453_152_027,
        1.421_413_741,
        -0.284_496_736,
        0.254_829_592,
    ];
    let sum = parts.iter().fold(0.0, |sum, part| (sum + part) * t);
    (1.0 - sum * (-x * x).exp()).copysign(x)
}

/// The phase of the signal at each sample, from the first symbol to the last. A symbol has to be a whole number of samples at
/// this rate, as it is at multiples of 12000.
pub(super) fn phases(protocol: Protocol, tones: &[u8], hz: f64, rate: u32) -> Vec<f64> {
    let rate = f64::from(rate);
    let length = rate / protocol.spacing();
    // How soft the steps are.
    let soft = match protocol {
        Protocol::Ft8 => 2.0,
        Protocol::Ft4 => 1.0,
    };
    let steep = PI * (2.0 / LN_2).sqrt() * soft;
    let samples = (length * tones.len() as f64).round() as usize;
    // Each symbol reaches half a symbol into its neighbors. The parts of the one before, this one and the next at each
    // moment of a symbol; the moments are the same in all if a symbol is a whole number of samples.
    let moments = length.round() as usize;
    debug_assert!((length - moments as f64).abs() < 1e-6);
    let parts: Vec<[f64; 3]> = (0..moments)
        .map(|i| {
            [1.0, 0.0, -1.0].map(|k| {
                let from = i as f64 / length + k;
                (erf(steep * from) - erf(steep * (from - 1.0))) / 2.0
            })
        })
        .collect();
    let last = tones.len() - 1;
    let mut phase = 0.0;
    (0..samples)
        .map(|i| {
            let now = phase;
            let (symbol, moment) = (i / moments, i % moments);
            let near = [symbol.max(1) - 1, symbol, (symbol + 1).min(last)];
            let levels = near.iter().zip(&parts[moment]);
            let level: f64 = levels.map(|(k, part)| f64::from(tones[*k]) * part).sum();
            phase = (phase + TAU * (hz + level * protocol.spacing()) / rate) % TAU;
            now
        })
        .collect()
}

/// The sound of a message whose lowest tone is at `hz`, with full scale 1 and without pauses. `None` if the message cannot be
/// sent.
pub fn sound(protocol: Protocol, message: &Message, hz: f64, rate: u32) -> Option<Vec<f32>> {
    Some(tones_sound(protocol, &tones(protocol, message)?, hz, rate))
}

fn tones_sound(protocol: Protocol, tones: &[u8], hz: f64, rate: u32) -> Vec<f32> {
    let phases = phases(protocol, tones, hz, rate);
    // The power rises and falls softly.
    let edge = f64::from(rate) / protocol.spacing() / 8.0;
    let last = phases.len() - 1;
    (phases.iter().enumerate())
        .map(|(i, phase)| {
            let near = i.min(last - i) as f64 / edge;
            let loud = (1.0 - (PI * near.min(1.0)).cos()) / 2.0;
            (loud * phase.sin()) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_the_patterns_and_the_length() {
        for protocol in Protocol::ALL {
            let message = Message::parse("CQ Q1ABC JO62").unwrap();
            let tones = tones(protocol, &message).unwrap();
            for (start, pattern) in protocol.patterns() {
                assert_eq!(&tones[start..start + pattern.len()], pattern);
            }
            for rate in [12_000, 48_000] {
                let sound = sound(protocol, &message, 1_000.0, rate).unwrap();
                let seconds = sound.len() as f64 / f64::from(rate);
                assert!((seconds - protocol.length()).abs() < 1e-3);
                assert!(sound.iter().all(|x| x.abs() <= 1.0));
            }
        }
        assert!((Protocol::Ft8.length() - 12.64).abs() < 1e-9);
    }

    #[test]
    fn the_steps_reach_the_tones() {
        let tones = [0, 7, 7, 0];
        let phases = phases(Protocol::Ft8, &tones, 1_000.0, 12_000);
        let hz = |i: usize| (phases[i + 1] - phases[i]).rem_euclid(TAU) / TAU * 12_000.0;
        assert!((hz(200) - 1_000.0).abs() < 0.1);
        assert!((hz(1_920) - 1_021.9).abs() < 0.2, "{}", hz(1_920));
        assert!((hz(3_840) - 1_043.75).abs() < 0.1);
    }

    #[test]
    fn erf_is_right() {
        for (x, y) in [
            (0.0, 0.0),
            (0.5, 0.520_500),
            (-1.0, -0.842_701),
            (3.0, 0.999_978),
        ] {
            assert!((erf(x) - y).abs() < 1e-5, "{x}");
        }
    }
}
