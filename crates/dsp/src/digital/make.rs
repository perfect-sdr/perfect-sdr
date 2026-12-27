// SPDX-License-Identifier: MPL-2.0

//! Makes the signals of all modes from text, also while the text is still being written.

use std::collections::VecDeque;
use std::f64::consts::TAU;

use num_complex::Complex32;

use super::fec::{Coder, Interleaver};
use super::ifk::{FURTHER, TONES};
use super::mfsk::length;
use super::mt63::{CARRIERS, delay};
use super::psk::{TURNS, pulse};
use super::{Kind, Mode, RATE, block, hell, rtty, varicode};

/// Bits that push the last letter out of the receiver.
const FLUSH: usize = 60;

/// Whether the mode has a sign for this character.
pub fn can_send(mode: Mode, c: char) -> bool {
    if c == '\n' {
        return !mode.is_picture();
    }
    if c.is_control() {
        return false;
    }
    let upper = c.to_ascii_uppercase();
    match mode.kind() {
        Kind::Rtty { .. } => {
            upper.is_ascii()
                && [rtty::LETTERS, rtty::FIGURES]
                    .iter()
                    .any(|list| list.contains(&(upper as u8)))
        }
        Kind::Psk { .. } | Kind::Olivia { .. } | Kind::Mt63 { .. } => c.is_ascii(),
        Kind::Contestia { .. } | Kind::Hell { .. } => {
            (' '..='_').contains(&upper)
                && !(matches!(mode.kind(), Kind::Contestia { .. }) && "[\\]".contains(c))
        }
        Kind::Mfsk { .. } | Kind::Ifk { .. } => u32::from(c) < 256,
    }
}

/// The sound of a signal whose middle is a tone of `hz`, at [`RATE`]. Never louder than 1.
pub fn sound(mode: Mode, text: &str, hz: f64) -> Vec<f32> {
    let mut sender = Sender::new(mode, hz, false);
    if !sender.push(text) {
        return Vec::new();
    }
    sender.finish();
    sender.take(usize::MAX)
}

/// The signal around zero at [`RATE`], with what a receiver needs before and after the text. What cannot be sent is left
/// out. Nothing is stronger than 1.
pub fn signal(mode: Mode, text: &str) -> Vec<Complex32> {
    let mut sender = Sender::new(mode, 0.0, false);
    if !sender.push(text) {
        return Vec::new();
    }
    sender.finish();
    sender.make(usize::MAX);
    sender.ready.into()
}

/// Makes a signal while its text is still being written. As long as there is no next letter it sends what the mode has for
/// that, so that receivers do not lose it.
pub struct Sender {
    mode: Mode,
    hz: f64,
    is_mirrored: bool,
    maker: Box<dyn Maker + Send>,
    letters: VecDeque<u8>,
    is_over: bool,
    is_done: bool,
    has_begun: bool,
    ready: VecDeque<Complex32>,
    /// Samples that were taken.
    taken: u64,
}

impl Sender {
    /// `hz` is the tone in the middle of the signal. `is_mirrored` turns the signal upside down, as the lower sideband
    /// does once more.
    pub fn new(mode: Mode, hz: f64, is_mirrored: bool) -> Self {
        Self {
            mode,
            hz,
            is_mirrored,
            maker: maker(mode),
            letters: VecDeque::new(),
            is_over: false,
            is_done: false,
            has_begun: false,
            ready: VecDeque::new(),
            taken: 0,
        }
    }

    /// Adds text, without what the mode has no sign for. Gives back whether there is anything to see in it.
    pub fn push(&mut self, text: &str) -> bool {
        let mut is_seen = false;
        // Lines end with a return and a new line in the old alphabets.
        let has_return = !matches!(
            self.mode.kind(),
            Kind::Olivia { .. } | Kind::Contestia { .. }
        );
        for c in text.chars().filter(|c| can_send(self.mode, *c)) {
            is_seen |= !c.is_whitespace();
            if c == '\n' && has_return {
                self.letters.push_back(b'\r');
            }
            self.letters.push_back(c as u32 as u8);
        }
        is_seen
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Letters that are not in the signal yet.
    pub fn waiting(&self) -> usize {
        self.letters.iter().filter(|l| **l != b'\r').count()
    }

    /// There will be no more text. The signal ends when all of it was sent.
    pub fn finish(&mut self) {
        self.is_over = true;
    }

    /// The next part of the sound at [`RATE`], less than `count` samples only at the end.
    pub fn take(&mut self, count: usize) -> Vec<f32> {
        self.make(count);
        let count = count.min(self.ready.len());
        let first = self.taken;
        self.taken += count as u64;
        let (hz, is_mirrored) = (self.hz, self.is_mirrored);
        let part = self.ready.drain(..count).zip(first..);
        part.map(|(x, i)| {
            let x = if is_mirrored { x.conj() } else { x };
            let turn = (hz * i as f64 / f64::from(RATE)).fract();
            (x * Complex32::from_polar(1.0, (TAU * turn) as f32)).re
        })
        .collect()
    }

    fn make(&mut self, count: usize) {
        let mut part = Vec::new();
        while self.ready.len() < count && !self.is_done {
            if !self.has_begun {
                self.has_begun = true;
                self.maker.begin(&mut part);
            } else if self.is_over && self.letters.is_empty() {
                self.is_done = true;
                self.maker.end(&mut part);
            } else {
                self.maker.next(&mut self.letters, &mut part);
            }
            self.ready.extend(part.drain(..));
        }
    }
}

/// Makes the signal of a family of modes around zero, piece by piece.
trait Maker {
    /// What a receiver needs before the first letter.
    fn begin(&mut self, to: &mut Vec<Complex32>);
    /// The next letters, or what is sent while there are none.
    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>);
    /// What pushes the last letter out of the receiver.
    fn end(&mut self, to: &mut Vec<Complex32>);
}

fn maker(mode: Mode) -> Box<dyn Maker + Send> {
    match mode.kind() {
        Kind::Rtty { baud, shift } => Box::new(Teletype {
            tone: Tone::new(2.0 * baud),
            shift,
            is_figures: false,
        }),
        Kind::Psk { baud, has_four } => Box::new(Turns {
            clock: Clock::new(baud),
            has_four,
            last: 0,
            phase: 0,
            point: Complex32::default(),
        }),
        Kind::Mfsk { baud, tones } => Box::new(Steps {
            tone: Tone::new(baud),
            apart: baud,
            tones,
            coded: Coded::new(tones.ilog2() as usize),
        }),
        Kind::Ifk {
            baud,
            is_double,
            has_code,
        } => Box::new(Further {
            tone: Tone::new(baud),
            apart: if is_double { 2.0 * baud } else { baud },
            now: 0,
            coded: has_code.then(|| Coded::new(4)),
        }),
        Kind::Olivia { tones, width } => Box::new(Blocks::new(tones, width, block::OLIVIA, |l| l)),
        Kind::Contestia { tones, width } => Box::new(Blocks::new(
            tones,
            width,
            block::CONTESTIA,
            block::contestia,
        )),
        Kind::Mt63 { width, is_long } => Box::new(Carriers::new(width, is_long)),
        Kind::Hell { speed, way } => Box::new(Points {
            clock: Clock::new(speed * hell::HEIGHT as f64),
            way,
            phase: 0.0,
            before: false,
        }),
    }
}

fn samples(seconds: f64) -> usize {
    (seconds * f64::from(RATE)).round() as usize
}

/// Gives every symbol its samples, so that no part of one is lost over a long time.
struct Clock {
    /// Symbols per second.
    rate: f64,
    count: u64,
}

impl Clock {
    fn new(rate: f64) -> Self {
        Self { rate, count: 0 }
    }

    /// First sample of the present symbol.
    fn start(&self) -> usize {
        samples(self.count as f64 / self.rate)
    }

    /// Goes on by a symbol. For each of its samples there is how much of the symbol is over.
    fn next(&mut self) -> impl Iterator<Item = f64> + use<> {
        let (from, count, rate) = (self.start(), self.count as f64, self.rate);
        self.count += 1;
        (from..self.start()).map(move |i| (i as f64 / f64::from(RATE) * rate - count).max(0.0))
    }
}

/// A tone whose frequency changes, but never its phase.
struct Tone {
    clock: Clock,
    phase: f64,
}

impl Tone {
    fn new(rate: f64) -> Self {
        Self {
            clock: Clock::new(rate),
            phase: 0.0,
        }
    }

    fn send(&mut self, hz: f64, to: &mut Vec<Complex32>) {
        for _ in self.clock.next() {
            self.phase = (self.phase + hz / f64::from(RATE)).fract();
            to.push(Complex32::from_polar(1.0, (TAU * self.phase) as f32));
        }
    }
}

struct Teletype {
    /// For halves of a bit, because the rest between two letters lasts one and a half.
    tone: Tone,
    shift: f64,
    is_figures: bool,
}

impl Teletype {
    fn halves(&mut self, count: usize, bit: bool, to: &mut Vec<Complex32>) {
        let hz = if bit { 0.5 } else { -0.5 } * self.shift;
        (0..count).for_each(|_| self.tone.send(hz, to));
    }

    fn code(&mut self, code: u8, to: &mut Vec<Complex32>) {
        self.halves(2, false, to);
        (0..5).for_each(|i| self.halves(2, code >> i & 1 == 1, to));
        self.halves(3, true, to);
    }
}

impl Maker for Teletype {
    fn begin(&mut self, to: &mut Vec<Complex32>) {
        self.halves(16, true, to);
        (0..4).for_each(|_| self.code(rtty::TO_LETTERS, to));
    }

    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>) {
        let Some(letter) = letters.pop_front() else {
            self.is_figures = false;
            return self.code(rtty::TO_LETTERS, to);
        };
        let letter = letter.to_ascii_uppercase();
        let place = |list: &[u8]| list.iter().position(|l| *l == letter);
        let (own, other) = match self.is_figures {
            true => (rtty::FIGURES, rtty::LETTERS),
            false => (rtty::LETTERS, rtty::FIGURES),
        };
        if let Some(code) = place(own) {
            self.code(code as u8, to);
        } else if let Some(code) = place(other) {
            self.is_figures = !self.is_figures;
            let change = match self.is_figures {
                true => rtty::TO_FIGURES,
                false => rtty::TO_LETTERS,
            };
            self.code(change, to);
            self.code(code as u8, to);
        }
        if letter == b' ' {
            // Receivers fall back to letters after a space.
            self.is_figures = false;
        }
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        (0..2).for_each(|_| self.code(rtty::TO_LETTERS, to));
        self.halves(8, true, to);
    }
}

struct Turns {
    clock: Clock,
    has_four: bool,
    last: usize,
    phase: u32,
    point: Complex32,
}

impl Turns {
    /// Goes from the present point to this one.
    fn go(&mut self, point: Complex32, to: &mut Vec<Complex32>) {
        let before = std::mem::replace(&mut self.point, point);
        let samples = self.clock.next().map(|part| part as f32);
        to.extend(samples.map(|part| before * pulse(part) + point * pulse(part - 1.0)));
    }

    fn bit(&mut self, bit: bool, to: &mut Vec<Complex32>) {
        self.last = (self.last << 1 | usize::from(bit)) & 31;
        self.phase += match self.has_four {
            true => u32::from(TURNS[self.last]),
            false => 2 * u32::from(!bit),
        };
        self.phase %= 4;
        self.go(Complex32::i().powu(self.phase), to);
    }
}

impl Maker for Turns {
    fn begin(&mut self, to: &mut Vec<Complex32>) {
        self.go(Complex32::new(1.0, 0.0), to);
        (0..32).for_each(|_| self.bit(false, to));
    }

    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>) {
        if let Some(letter) = letters.pop_front() {
            let code = varicode::PSK[usize::from(letter) & 127];
            let length = 16 - code.leading_zeros();
            for i in (0..length).rev() {
                self.bit(code >> i & 1 == 1, to);
            }
        }
        (0..2).for_each(|_| self.bit(false, to));
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        if self.has_four {
            // The code gives the last bits back only after a while.
            (0..40).for_each(|_| self.bit(false, to));
        }
        (0..32).for_each(|_| self.bit(true, to));
        self.go(Complex32::default(), to);
    }
}

/// Makes the numbers of symbols from letters in the MFSK varicode, with everything that repairs errors.
struct Coded {
    bits: usize,
    coder: Coder,
    interleaver: Interleaver<bool>,
    pairs: Vec<bool>,
}

impl Coded {
    fn new(bits: usize) -> Self {
        Self {
            bits,
            coder: Coder::default(),
            interleaver: Interleaver::spread(bits, length(bits)),
            pairs: Vec::new(),
        }
    }

    fn push(&mut self, bits: impl Iterator<Item = bool>) -> Vec<usize> {
        for bit in bits {
            self.pairs.extend(self.coder.push(bit));
        }
        let whole = self.pairs.len() / self.bits * self.bits;
        let mut pairs: Vec<bool> = self.pairs.drain(..whole).collect();
        let symbols = pairs.chunks_exact_mut(self.bits).map(|symbol| {
            self.interleaver.push(symbol);
            let bits = symbol.iter();
            bits.fold(0, |all, bit| all << 1 | usize::from(*bit))
        });
        symbols.collect()
    }

    fn letter(&mut self, letter: u8) -> Vec<usize> {
        let code = varicode::MFSK[usize::from(letter)];
        let length = 16 - code.leading_zeros();
        self.push((0..length).rev().map(|i| code >> i & 1 == 1))
    }

    /// Zero has no meaning. Until its last time the receiver has found the beginning of the symbols.
    fn begin(&mut self) -> Vec<usize> {
        (0..8).flat_map(|_| self.letter(0)).collect()
    }

    fn end(&mut self) -> Vec<usize> {
        // The first bit of a letter ends the one before.
        let mut all = self.letter(0);
        let count = FLUSH + (length(self.bits) + 1) * self.bits * self.bits;
        all.extend(self.push(std::iter::repeat_n(false, count)));
        all
    }
}

struct Steps {
    tone: Tone,
    apart: f64,
    tones: usize,
    coded: Coded,
}

impl Steps {
    fn send(&mut self, numbers: Vec<usize>, to: &mut Vec<Complex32>) {
        for number in numbers {
            // The way back from the Gray code.
            let tone = (1..self.coded.bits).fold(number, |all, i| all ^ number >> i);
            let lowest = -((self.tones - 1) as f64) / 2.0;
            self.tone.send((tone as f64 + lowest) * self.apart, to);
        }
    }
}

impl Maker for Steps {
    fn begin(&mut self, to: &mut Vec<Complex32>) {
        // The lowest tone first, to tune.
        self.send(vec![0; 8], to);
        let first = self.coded.begin();
        self.send(first, to);
    }

    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>) {
        let numbers = self.coded.letter(letters.pop_front().unwrap_or(0));
        self.send(numbers, to);
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        let last = self.coded.end();
        self.send(last, to);
    }
}

/// Every tone is so much further than the one before.
struct Further {
    tone: Tone,
    apart: f64,
    now: usize,
    coded: Option<Coded>,
}

impl Further {
    fn send(&mut self, digits: &[usize], to: &mut Vec<Complex32>) {
        for digit in digits {
            self.now = (self.now + digit + FURTHER) % TONES;
            self.stay(to);
        }
    }

    fn stay(&mut self, to: &mut Vec<Complex32>) {
        let lowest = -((TONES - 1) as f64) / 2.0;
        self.tone.send((self.now as f64 + lowest) * self.apart, to);
    }
}

impl Maker for Further {
    fn begin(&mut self, to: &mut Vec<Complex32>) {
        self.stay(to);
        let digits = self.coded.as_mut().map_or(vec![0; 2], Coded::begin);
        self.send(&digits, to);
    }

    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>) {
        let letter = letters.pop_front().unwrap_or(0);
        let digits = match &mut self.coded {
            Some(coded) => coded.letter(letter),
            None => {
                let code = varicode::DOMINO[usize::from(letter)];
                code.iter().map(|d| usize::from(*d)).collect()
            }
        };
        self.send(&digits, to);
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        // A letter ends where the next one begins.
        let digits = self.coded.as_mut().map_or(vec![0; 3], Coded::end);
        self.send(&digits, to);
    }
}

/// Puts signals above each other that are longer than a symbol.
#[derive(Default)]
struct Layers {
    /// Begins with the present symbol.
    sum: VecDeque<Complex32>,
}

impl Layers {
    fn add(&mut self, late: usize, part: impl ExactSizeIterator<Item = Complex32>) {
        let length = self.sum.len().max(late + part.len());
        self.sum.resize(length, Complex32::default());
        for (to, x) in self.sum.iter_mut().skip(late).zip(part) {
            *to += x;
        }
    }

    /// Nothing comes on top of the first `count` samples any more.
    fn give(&mut self, count: usize, scale: f32, to: &mut Vec<Complex32>) {
        let count = count.min(self.sum.len());
        to.extend(self.sum.drain(..count).map(|x| {
            let x = x * scale;
            x / x.norm().max(1.0)
        }));
    }
}

/// How strong a symbol is that rises and falls over `long` samples.
fn swell(k: usize, long: usize) -> f32 {
    let place = (k as f32 + 0.5) / long as f32;
    0.5 - 0.5 * (std::f32::consts::TAU * place).cos()
}

struct Blocks {
    clock: Clock,
    tones: usize,
    rules: block::Rules,
    translate: fn(u8) -> u8,
    layers: Layers,
}

impl Blocks {
    fn new(tones: usize, width: f64, rules: block::Rules, translate: fn(u8) -> u8) -> Self {
        Self {
            clock: Clock::new(width / tones as f64),
            tones,
            rules,
            translate,
            layers: Layers::default(),
        }
    }

    fn tone(&mut self, tone: usize, to: &mut Vec<Complex32>) {
        let (baud, i) = (self.clock.rate, self.clock.count);
        let long = samples(2.0 / baud);
        let hz = (tone as f64 - (self.tones - 1) as f64 / 2.0) * baud;
        // A turn by a quarter to either side, so that a repeated tone is not a steady carrier.
        let side = if (i * 7 + i / 3) % 2 == 0 {
            0.25
        } else {
            -0.25
        };
        let first = (side * i as f64).fract();
        self.layers.add(
            0,
            (0..long).map(|k| {
                let time = k as f64 / f64::from(RATE) - 1.0 / baud;
                let turn = TAU * (hz * time + first).fract();
                Complex32::from_polar(swell(k, long), turn as f32)
            }),
        );
        let count = self.clock.next().count();
        self.layers.give(count, 1.0, to);
    }
}

impl Maker for Blocks {
    fn begin(&mut self, _: &mut Vec<Complex32>) {}

    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>) {
        let bits = self.tones.ilog2() as usize;
        let count = bits.min(letters.len());
        let part: Vec<u8> = letters.drain(..count).map(self.translate).collect();
        for symbol in 0..self.rules.length {
            let mut number = 0;
            for character in 0..bits {
                let code = part.get(character).copied().unwrap_or(0);
                let point = block::point(code, symbol, self.rules.length);
                if (point > 0.0) != self.rules.turns(character, symbol) {
                    number |= 1 << self.rules.bit(character, symbol, bits);
                }
            }
            self.tone(number ^ number >> 1, to);
        }
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        self.layers.give(usize::MAX, 1.0, to);
    }
}

/// So strong are all carriers of MT63 together at most, except for very few moments.
const PEAK: f32 = 22.0;

struct Carriers {
    clock: Clock,
    apart: f64,
    is_long: bool,
    /// The last letters, the newest first.
    codes: VecDeque<u8>,
    phases: Vec<f64>,
    layers: Layers,
}

impl Carriers {
    fn new(width: f64, is_long: bool) -> Self {
        let apart = width / CARRIERS as f64;
        Self {
            clock: Clock::new(apart * 0.64),
            apart,
            is_long,
            codes: VecDeque::new(),
            // Different phases keep the peaks low.
            phases: (0..CARRIERS)
                .map(|c| (c * c) as f64 / CARRIERS as f64 / 2.0)
                .collect(),
            layers: Layers::default(),
        }
    }

    fn length(&self) -> usize {
        if self.is_long { 64 } else { 32 }
    }

    fn letter(&mut self, letter: u8, to: &mut Vec<Complex32>) {
        self.codes.push_front(letter & 127);
        self.codes.truncate(CARRIERS + 1);
        let start = self.clock.start();
        let long = samples(2.0 / self.clock.rate);
        let half = samples((self.clock.count as f64 + 0.5) / self.clock.rate) - start;
        for carrier in 0..CARRIERS {
            let hz = (carrier as f64 - CARRIERS as f64 / 2.0) * self.apart;
            let late = delay(carrier, self.is_long);
            let code = self.codes.get(late).copied().unwrap_or(0);
            let phase = &mut self.phases[carrier];
            if block::point(code, carrier, CARRIERS) < 0.0 {
                *phase = (*phase + 0.5).fract();
            }
            let phase = *phase;
            let late = if carrier % 2 == 1 { half } else { 0 };
            self.layers.add(
                late,
                (0..long).map(|k| {
                    let turn = hz * (start + late + k) as f64 / f64::from(RATE) + phase;
                    Complex32::from_polar(swell(k, long), (TAU * turn.fract()) as f32)
                }),
            );
        }
        let count = self.clock.next().count();
        self.layers.give(count, 1.0 / PEAK, to);
    }
}

impl Maker for Carriers {
    fn begin(&mut self, to: &mut Vec<Complex32>) {
        (0..self.length() / 2).for_each(|_| self.letter(0, to));
    }

    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>) {
        self.letter(letters.pop_front().unwrap_or(0), to);
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        // Until the last letter is out completely.
        (0..self.length() + 4).for_each(|_| self.letter(0, to));
        self.layers.give(usize::MAX, 1.0 / PEAK, to);
    }
}

struct Points {
    clock: Clock,
    way: hell::Way,
    phase: f64,
    before: bool,
}

impl Points {
    fn letter(&mut self, letter: u8, to: &mut Vec<Complex32>) {
        for point in hell::points(char::from(letter).encode_utf8(&mut [0; 4])) {
            let (before, now) = (f64::from(self.before), f64::from(point));
            self.before = point;
            for part in self.clock.next() {
                // How black it is, with soft edges.
                let turn = 0.5 - 0.5 * (std::f64::consts::PI * (part / 0.3).min(1.0)).cos();
                let level = before + (now - before) * turn;
                to.push(match self.way {
                    hell::Way::Carrier => Complex32::new(level as f32, 0.0),
                    hell::Way::Shift(shift) => {
                        let hz = shift * (0.5 - level);
                        self.phase = (self.phase + hz / f64::from(RATE)).fract();
                        Complex32::from_polar(1.0, (TAU * self.phase) as f32)
                    }
                });
            }
        }
    }
}

impl Maker for Points {
    fn begin(&mut self, to: &mut Vec<Complex32>) {
        self.letter(b' ', to);
    }

    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>) {
        self.letter(letters.pop_front().unwrap_or(b' '), to);
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        (0..2).for_each(|_| self.letter(b' ', to));
    }
}
