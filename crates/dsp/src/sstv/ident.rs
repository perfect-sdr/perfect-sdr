// SPDX-License-Identifier: MPL-2.0

//! The callsign that many programs send as tones after a picture, called FSK ID.
//!
//! It comes from MMSSTV by Makoto Mori, JE3HHT, who describes it in `fskid.txt` and lets everybody use it. 1500 Hz for
//! 300 ms, 2100 Hz for 100 ms and a start bit of 1900 Hz are followed by signs of six bits, 22 ms each, 1900 Hz for a one and
//! 2100 Hz for a zero. The signs are 2A, the callsign, 01, and all signs of the callsign combined with an exclusive or. A sign
//! is its ASCII code less 20. That the lowest bit comes first is in the DSP tutorial of HA2NON
//! (<https://dp.nonoo.hu/projects/ham-dsp-tutorial/21-sstv-encoder/>). `fskid.txt` can be read the other way, so a callsign in
//! that order is read too.

use num_complex::Complex32;

use super::line::{RATE, power};

const ONE: f64 = 1900.0;
const ZERO: f64 = 2100.0;
/// In ms.
const BIT: f64 = 22.0;
/// Samples of a bit, and between two places that are tried.
const LENGTH: usize = (RATE * BIT / 1e3) as usize;
const HOP: usize = LENGTH / 6;
const START: u8 = 0x2a;
const END: u8 = 0x01;
/// Signs of the longest callsign that is sent or read.
const LONGEST: usize = 16;
/// Everything before the first sign: two bits of the pause and the start bit.
const BEFORE: usize = 3;
/// The callsign has to begin so many seconds after the picture. A callsign in Morse code may come before it.
const PATIENCE: f64 = 12.0;

/// The signs of a callsign as they are sent. `None` if there is nothing to send.
fn signs(call: &str) -> Option<Vec<u8>> {
    let call: Vec<u8> = (call.trim().bytes())
        .map(|b| b.to_ascii_uppercase())
        .filter(|b| b.is_ascii_alphanumeric() || *b == b'/' || *b == b'-')
        .map(|b| b - 0x20)
        .take(LONGEST)
        .collect();
    let sum = call.iter().fold(0, |a, b| a ^ b);
    (!call.is_empty()).then(|| [&[START], &call[..], &[END, sum]].concat())
}

/// The tones in Hz, each with its length in ms. Empty if there is no callsign.
pub(super) fn tones(call: &str) -> Vec<(f64, f64)> {
    let Some(signs) = signs(call) else {
        return Vec::new();
    };
    let mut tones = vec![(1500.0, 300.0), (ZERO, 100.0), (ONE, BIT)];
    for sign in signs {
        tones.extend((0..6).map(|bit| match sign >> bit & 1 {
            1 => (ONE, BIT),
            _ => (ZERO, BIT),
        }));
    }
    tones
}

/// Looks for a callsign after a picture.
pub(super) struct Search {
    /// Where the next place is that is tried, and where it is too late, in samples from the beginning.
    next: usize,
    until: usize,
    offset: f64,
}

impl Search {
    /// After a picture that ended there, whose tones were wrong by so many Hz.
    pub fn new(end: usize, offset: f64) -> Self {
        Self {
            next: end,
            until: end + (RATE * PATIENCE) as usize,
            offset,
        }
    }

    /// Whether it is over without a callsign.
    pub fn is_over(&self) -> bool {
        self.next >= self.until
    }

    /// `signal` starts at position `first`.
    pub fn run(&mut self, signal: &[Complex32], first: usize) -> Option<String> {
        self.next = self.next.max(first);
        // The longest one has to be there, because its end is only known when it was read.
        let all = (BEFORE + 6 * (LONGEST + 3)) * LENGTH + 6 * HOP;
        while !self.is_over() && self.next + all <= first + signal.len() {
            let at = self.next - first;
            self.next += HOP;
            if self.begins(signal, at).is_none() {
                continue;
            }
            // Exactly in the middle of the bits.
            let best = (0..6)
                .map(|i| at + i * HOP)
                .filter_map(|at| Some((self.begins(signal, at)?, at)))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, at)) = best
                && let Some(call) = self.read(signal, at)
            {
                self.next = self.until;
                return Some(call);
            }
        }
        None
    }

    /// From -1 for a zero to 1 for a one.
    fn bit(&self, signal: &[Complex32], at: usize, number: usize) -> f32 {
        let from = at + number * LENGTH;
        let part = &signal[from..from + LENGTH];
        power(part, ONE + self.offset) - power(part, ZERO + self.offset)
    }

    /// How clear the beginning is there, if it is one.
    fn begins(&self, signal: &[Complex32], at: usize) -> Option<f32> {
        let mut least = f32::MAX;
        let mut sum = 0.0;
        // The signs before the callsign are the same in both directions of the bits, except for this.
        let start = (0..6).map(|bit| START >> bit & 1 == 1);
        let wanted = [false, false, true].into_iter().chain(start.clone());
        let turned = [false, false, true].into_iter().chain(start.rev());
        let values: Vec<f32> = (0..BEFORE + 6).map(|n| self.bit(signal, at, n)).collect();
        let fits = |wanted: &mut dyn Iterator<Item = bool>| {
            wanted
                .zip(&values)
                .all(|(one, value)| (*value > 0.0) == one)
        };
        if !fits(&mut wanted.into_iter()) && !fits(&mut turned.into_iter()) {
            return None;
        }
        for value in &values {
            least = least.min(value.abs());
            sum += value.abs();
        }
        (least > 0.08).then_some(sum)
    }

    fn read(&self, signal: &[Complex32], at: usize) -> Option<String> {
        let bits: Vec<bool> = (BEFORE..BEFORE + 6 * (LONGEST + 3))
            .map(|n| self.bit(signal, at, n) > 0.0)
            .collect();
        let lowest_first = |six: &[bool]| six.iter().rev().fold(0, |s, b| s << 1 | u8::from(*b));
        let highest_first = |six: &[bool]| six.iter().fold(0, |s, b| s << 1 | u8::from(*b));
        call_in(&bits, lowest_first).or_else(|| call_in(&bits, highest_first))
    }
}

/// The callsign in these bits, if its sum is right.
fn call_in(bits: &[bool], sign: impl Fn(&[bool]) -> u8) -> Option<String> {
    let mut signs = bits.chunks_exact(6).map(sign);
    if signs.next() != Some(START) {
        return None;
    }
    let (mut call, mut sum) = (String::new(), 0);
    loop {
        match signs.next()? {
            END => break,
            sign => {
                sum ^= sign;
                call.push(char::from(sign + 0x20));
            }
        }
    }
    let known = |c: char| c.is_ascii_alphanumeric() || c == '/' || c == '-';
    let is_call = call.len() >= 3
        && call.chars().all(known)
        && call.contains(|c: char| c.is_ascii_digit())
        && call.contains(|c: char| c.is_ascii_uppercase());
    (is_call && signs.next()? == sum).then_some(call)
}

#[cfg(test)]
mod tests {
    use super::super::test_signal::{noise, picture};
    use super::super::{Decoder, Mode, Sending};
    use super::*;

    /// The callsigns that were read after a small picture, sent with this one.
    fn read(call: &str, ratio: f32, offset: f64, pause: f32) -> Vec<String> {
        let mode = Mode::Robot36;
        let sending = Sending {
            offset,
            ..Sending::default()
        };
        let mut sound = vec![0.0; 24_000];
        sound.extend(sending.picture(mode, &picture(mode)).unwrap());
        sound.extend(vec![0.0; (48_000.0 * pause) as usize]);
        sound.extend(sending.call(call));
        sound.extend(vec![0.0; 48_000 * 4]);
        // As much noise in 3 kHz as the ratio says.
        let level = 0.354 / 10f32.powf(ratio / 20.0) * 8f32.sqrt();
        let count = sound.len();
        for (x, n) in sound.iter_mut().zip(noise(count, level)) {
            *x += n;
        }
        let mut decoder = Decoder::new();
        let mut calls = Vec::new();
        for part in sound.chunks(4_800) {
            decoder.process(part);
            calls.extend(decoder.take_call());
        }
        calls
    }

    #[test]
    fn a_callsign_comes_back() {
        assert_eq!(read("q1abc", 40.0, 0.0, 0.0), ["Q1ABC"]);
        assert_eq!(read("EA8/Q1ABC/P", 40.0, 60.0, 0.4), ["EA8/Q1ABC/P"]);
        assert_eq!(read("Q99ZZZZZ", 6.0, -80.0, 3.0), ["Q99ZZZZZ"]);
        assert_eq!(read("Q1ABC", 0.0, 0.0, 0.0), ["Q1ABC"]);
    }

    #[test]
    fn no_callsign_is_made_up() {
        assert!(read("", 20.0, 0.0, 0.0).is_empty());
        assert!(read("", -10.0, 0.0, 0.0).is_empty());
        assert!(read("Q1ABC", -20.0, 0.0, 0.0).is_empty());
        assert!(tones(" % ").is_empty());
    }

    #[test]
    fn both_directions_of_the_bits_are_read() {
        let signs = signs("Q1ABC").unwrap();
        assert_eq!(
            signs,
            [
                0x2a,
                0x31,
                0x11,
                0x21,
                0x22,
                0x23,
                0x01,
                0x31 ^ 0x11 ^ 0x21 ^ 0x22 ^ 0x23
            ]
        );
        let first = |i: u8| {
            signs
                .iter()
                .flat_map(move |s| {
                    (0..6).map(move |b| s >> (if i == 0 { b } else { 5 - b }) & 1 == 1)
                })
                .collect::<Vec<_>>()
        };
        let low = |six: &[bool]| six.iter().rev().fold(0, |s, b| s << 1 | u8::from(*b));
        let high = |six: &[bool]| six.iter().fold(0, |s, b| s << 1 | u8::from(*b));
        assert_eq!(call_in(&first(0), low).as_deref(), Some("Q1ABC"));
        assert_eq!(call_in(&first(1), high).as_deref(), Some("Q1ABC"));
        assert_eq!(call_in(&first(1), low), None);
        let mut wrong = first(0);
        wrong[8] ^= true;
        assert_eq!(call_in(&wrong, low), None);
    }
}
