// SPDX-License-Identifier: MPL-2.0

//! Radio teletype: two tones, five bits for each letter in the alphabet ITA2.

use std::collections::VecDeque;

use num_complex::Complex32;

use super::front::Tuner;
use super::{Decode, Tuning};

/// Samples per second after the tuner.
const SLOW: f64 = 2_000.0;
/// Samples that are shown to somebody who tunes, three bits.
const SHOWN: usize = 128;

pub(super) const LETTERS: &[u8; 32] = b"\0E\nA SIU\rDRJNFCKTZLWHYPQOBG\0MXV\0";
/// The signs of ITA2. American machines have the apostrophe in the place of the bell, so it is in both.
pub(super) const FIGURES: &[u8; 32] = b"\x003\n- '87\r$4',!:(5+)2#6019?&\0./=\0";
pub(super) const TO_FIGURES: u8 = 27;
pub(super) const TO_LETTERS: u8 = 31;

/// One of the two tones.
struct Tone {
    now: Complex32,
    step: Complex32,
    /// The last bit, and its sum.
    past: VecDeque<Complex32>,
    sum: Complex32,
    /// How strong it is when it is sent.
    top: f32,
}

impl Tone {
    fn new(hz: f64, length: usize) -> Self {
        let step = std::f64::consts::TAU * hz / SLOW;
        Self {
            now: Complex32::new(1.0, 0.0),
            step: Complex32::new(step.cos() as f32, -step.sin() as f32),
            past: std::iter::repeat_n(Complex32::default(), length).collect(),
            sum: Complex32::default(),
            top: 0.0,
        }
    }

    fn push(&mut self, x: Complex32) -> f32 {
        let y = x * self.now;
        self.now *= self.step;
        self.past.push_back(y);
        self.sum += y;
        if let Some(old) = self.past.pop_front() {
            self.sum -= old;
        }
        let level = self.sum.norm();
        // Up at once, down within a few letters.
        let speed = if level > self.top { 0.1 } else { 0.001 };
        self.top += speed * (level - self.top);
        level
    }

    /// What its filter gives out now, as a tone that goes up and down.
    fn swing(&self) -> f32 {
        (self.sum * self.now.conj()).re
    }

    fn correct(&mut self) {
        self.now /= self.now.norm();
        self.sum = self.past.iter().sum();
    }
}

pub(super) struct Rtty {
    hz: f64,
    tuner: Tuner,
    slow: Vec<Complex32>,
    mark: Tone,
    space: Tone,
    noise: f32,
    /// Samples in a bit.
    bit: f32,
    /// Whether the upper tone is there, one value for each sample.
    line: VecDeque<f32>,
    /// Samples until a new letter may begin.
    rest: usize,
    is_figures: bool,
    /// How clear the bits are: 0.5 in noise, 1 in a perfect signal.
    clear: f32,
    /// How many letters end as they should.
    ends: f32,
    swings: VecDeque<Complex32>,
}

impl Rtty {
    /// `hz` is the middle between both tones, of which the upper one is the rest position.
    pub fn new(from: f64, hz: f64, baud: f64, shift: f64) -> Self {
        let bit = SLOW / baud;
        let half = shift / 2.0;
        let length = bit.round() as usize;
        Self {
            hz,
            tuner: Tuner::new(from, hz, (half + 1.5 * baud) as f32, SLOW),
            slow: Vec::new(),
            mark: Tone::new(half, length),
            space: Tone::new(-half, length),
            noise: 0.0,
            bit: bit as f32,
            line: VecDeque::new(),
            rest: 0,
            is_figures: false,
            clear: 0.5,
            ends: 0.0,
            swings: VecDeque::new(),
        }
    }

    /// Looks whether a letter begins at the oldest sample that is kept.
    fn letter(&mut self, text: &mut String) {
        // The sum over a bit is largest when the bit is over.
        let at = |bits: f32| self.line[(bits * self.bit).round() as usize];
        if !(self.line[0] > 0.0 && self.line[1] <= 0.0) || at(0.5) >= 0.0 {
            return;
        }
        // The line falls in the middle of the change, so the first bit is complete half a bit later.
        let bits: [f32; 7] = std::array::from_fn(|i| at(0.5 + i as f32));
        let clear = bits.iter().map(|b| b.abs()).sum::<f32>() / 7.0;
        self.clear += (clear - self.clear) / 6.0;
        let has_end = bits[6] > 0.0;
        self.ends += (if has_end { 1.0 } else { 0.0 } - self.ends) / 8.0;
        if !has_end {
            return;
        }
        self.rest = (6.2 * self.bit) as usize;
        let code = (0..5).fold(0u8, |code, i| code | u8::from(bits[i + 1] > 0.0) << i);
        match code {
            TO_FIGURES => self.is_figures = true,
            TO_LETTERS => self.is_figures = false,
            _ => {
                let list = if self.is_figures { FIGURES } else { LETTERS };
                let letter = list[usize::from(code)];
                if letter == b' ' {
                    // Many senders expect that, and a lost shift does less harm.
                    self.is_figures = false;
                }
                if letter > 7 {
                    text.push(letter as char);
                }
            }
        }
    }
}

impl Decode for Rtty {
    fn process(&mut self, input: &[Complex32], text: &mut String) {
        let mut slow = std::mem::take(&mut self.slow);
        slow.clear();
        self.tuner.process(input, &mut slow);
        for x in &slow {
            let (mark, space) = (self.mark.push(*x), self.space.push(*x));
            if self.swings.len() == SHOWN {
                self.swings.pop_front();
            }
            self.swings
                .push_back(Complex32::new(self.mark.swing(), self.space.swing()));
            let weak = mark.min(space);
            self.noise += (if weak < self.noise { 0.01 } else { 0.001 }) * (weak - self.noise);
            // Each tone is compared with its own strength, because one of them often fades alone.
            let (up, down) = (
                (self.mark.top - self.noise).max(1e-9),
                (self.space.top - self.noise).max(1e-9),
            );
            let m = (mark - self.noise).clamp(0.0, up);
            let s = (space - self.noise).clamp(0.0, down);
            let value = m * up - s * down - 0.5 * (up * up - down * down);
            self.line.push_back(2.0 * value / (up * up + down * down));
            let whole = (6.5 * self.bit).round() as usize + 2;
            while self.line.len() > whole {
                match self.rest {
                    0 => self.letter(text),
                    _ => self.rest -= 1,
                }
                self.line.pop_front();
            }
        }
        self.mark.correct();
        self.space.correct();
        self.slow = slow;
    }

    fn quality(&self) -> f32 {
        ((self.clear - 0.45) / 0.45).clamp(0.0, 1.0) * self.ends
    }

    fn found(&self) -> f64 {
        self.hz
    }

    fn power(&self) -> f32 {
        let of = |tone: &Tone| (tone.top - self.noise).max(1e-9).powi(2);
        of(&self.mark) + of(&self.space)
    }

    fn tuning(&self) -> Tuning {
        let top = self.mark.top.max(self.space.top).max(1e-9);
        Tuning::Tones(self.swings.iter().map(|x| x / top).collect())
    }
}
