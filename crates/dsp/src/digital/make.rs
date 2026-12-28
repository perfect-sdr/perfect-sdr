// SPDX-License-Identifier: MPL-2.0

//! Makes the signals of all modes from text, also while the text is still being written.

use std::collections::VecDeque;
use std::f64::consts::TAU;

use num_complex::Complex32;

use super::fec::{Coder, Interleaver};
use super::ifk::{FURTHER, TONES};
use super::image::{self, Picture};
use super::mfsk::length;
use super::mt63::{CARRIERS, delay};
use super::psk::{TURNS, pulse};
use super::{Kind, Mode, RATE, block, fsq, hell, rtty, throb, varicode};

/// Bits that push the last letter out of the receiver.
const FLUSH: usize = 60;

/// Whether the mode has a sign for this character.
pub fn can_send(mode: Mode, c: char) -> bool {
    if c == '\n' {
        return !mode.is_picture() && !matches!(mode.kind(), Kind::Throb(_));
    }
    if c.is_control() {
        return false;
    }
    let upper = c.to_ascii_uppercase();
    match mode.kind() {
        Kind::Rtty { .. } | Kind::Rttym { .. } => {
            upper.is_ascii()
                && [rtty::LETTERS, rtty::FIGURES]
                    .iter()
                    .any(|list| list.contains(&(upper as u8)))
        }
        Kind::Throb(rules) => c.is_ascii() && rules.pair(Some(c as u8), 0).is_some(),
        Kind::Fsq { .. } => u8::try_from(u32::from(c)).is_ok_and(|c| fsq::numbers(c).is_some()),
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

/// The sound of a picture between text, with a middle of `hz`. It is empty if the mode has no pictures, see
/// [`can_send_picture`](super::can_send_picture).
pub fn picture(mode: Mode, picture: Picture, hz: f64) -> Vec<f32> {
    let mut sender = Sender::new(mode, hz, false);
    if !sender.push_picture(picture) {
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
    let ready = sender.ready.into_iter();
    ready
        .map(|x| if sender.is_mirrored { x.conj() } else { x })
        .collect()
}

/// Makes a signal while its text is still being written. As long as there is no next letter it sends what the mode has for
/// that, so that receivers do not lose it.
pub struct Sender {
    mode: Mode,
    hz: f64,
    is_mirrored: bool,
    maker: Box<dyn Maker + Send>,
    letters: VecDeque<u8>,
    /// The picture that comes when all of these letters are sent, and the text after it.
    picture: Option<Picture>,
    after: VecDeque<u8>,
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
            is_mirrored: is_mirrored != mode.is_mirrored(),
            maker: maker(mode),
            letters: VecDeque::new(),
            picture: None,
            after: VecDeque::new(),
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
            Kind::Olivia { .. } | Kind::Contestia { .. } | Kind::Rttym { .. } | Kind::Fsq { .. }
        );
        let letters = match self.picture {
            Some(_) => &mut self.after,
            None => &mut self.letters,
        };
        for c in text.chars().filter(|c| can_send(self.mode, *c)) {
            is_seen |= !c.is_whitespace();
            if c == '\n' && has_return {
                letters.push_back(b'\r');
            }
            letters.push_back(c as u32 as u8);
        }
        is_seen
    }

    /// Adds a picture behind the text that is waiting. Text that is added later comes after it. Gives back whether the mode
    /// can send it; one that waits already has to be sent first.
    pub fn push_picture(&mut self, picture: Picture) -> bool {
        let is_fine = image::can_send_picture(self.mode)
            && self.picture.is_none()
            && picture.is_whole()
            && picture.rows.iter().all(|row| row.len() == picture.width);
        if is_fine {
            self.picture = Some(picture);
        }
        is_fine
    }

    /// The part of a picture that was sent, from 0 to 1, while there is one.
    pub fn drawn(&self) -> Option<f32> {
        match self.picture {
            Some(_) => Some(0.0),
            None => self.maker.drawn(),
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Letters that are not in the signal yet.
    pub fn waiting(&self) -> usize {
        let letters = self.letters.iter().chain(&self.after);
        letters.filter(|l| **l != b'\r').count()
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
            } else if self.letters.is_empty()
                && let Some(picture) = self.picture.take()
            {
                self.maker.draw(picture, &mut part);
                self.letters = std::mem::take(&mut self.after);
            } else if self.is_over && self.letters.is_empty() && self.maker.drawn().is_none() {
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
    /// Begins a picture, which goes on with every call of `next`.
    fn draw(&mut self, _: Picture, _: &mut Vec<Complex32>) {}
    /// The part of a picture that was sent.
    fn drawn(&self) -> Option<f32> {
        None
    }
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
            coded: Coded::new(tones.ilog2() as usize, baud),
            picture: None,
        }),
        Kind::Ifk {
            baud,
            is_double,
            has_code,
        } => Box::new(Further {
            tone: Tone::new(baud),
            apart: if is_double { 2.0 * baud } else { baud },
            now: 0,
            coded: has_code.then(|| Coded::new(4, baud)),
        }),
        Kind::Olivia { tones, width } => Box::new(Blocks::new(tones, width, block::OLIVIA)),
        Kind::Contestia { tones, width } => Box::new(Blocks::new(tones, width, block::CONTESTIA)),
        Kind::Rttym { tones, width } => Box::new(Blocks::new(tones, width, block::RTTYM)),
        Kind::Throb(rules) => Box::new(Swells {
            clock: Clock::new(rules.baud),
            rules,
            turn: 0,
        }),
        Kind::Fsq { baud } => Box::new(Climb {
            tone: Tone::new(baud),
            now: fsq::TONES / 2,
        }),
        Kind::Mt63 { width, is_long } => Box::new(Carriers::new(width, is_long)),
        Kind::Hell { speed, way } => Box::new(Points {
            clock: Clock::new(speed * way.rows() as f64),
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
        let count = self.clock.next().count();
        self.stay(hz, count, to);
    }

    fn stay(&mut self, hz: f64, count: usize, to: &mut Vec<Complex32>) {
        for _ in 0..count {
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
    length: usize,
    coder: Coder,
    interleaver: Interleaver<bool>,
    pairs: Vec<bool>,
}

impl Coded {
    fn new(bits: usize, baud: f64) -> Self {
        let length = length(bits, baud);
        Self {
            bits,
            length,
            coder: Coder::default(),
            interleaver: Interleaver::spread(bits, length),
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
        let count = FLUSH + (self.length + 1) * self.bits * self.bits;
        all.extend(self.push(std::iter::repeat_n(false, count)));
        all
    }

    /// The header of a picture and the zeros after it, as whole symbols.
    fn header(&mut self, picture: &Picture) -> Vec<usize> {
        let mut all = Vec::new();
        for letter in picture.header().bytes() {
            all.extend(self.letter(letter));
        }
        let zeros = std::iter::repeat_n(false, image::ZEROS);
        all.extend(self.push(std::iter::once(true).chain(zeros)));
        if !self.pairs.is_empty() {
            all.extend(self.push(std::iter::once(false)));
        }
        all
    }
}

struct Steps {
    tone: Tone,
    apart: f64,
    tones: usize,
    coded: Coded,
    /// The picture that is sent, and its next line.
    picture: Option<(Picture, usize)>,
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
        if let Some((picture, line)) = &mut self.picture {
            let reach = image::reach(self.apart);
            for bright in picture.line(*line) {
                let hz = (f64::from(bright) / 127.5 - 1.0) * reach;
                self.tone.stay(hz, samples(image::POINT), to);
            }
            *line += 1;
            if *line == picture.height {
                self.picture = None;
            }
            return;
        }
        let numbers = self.coded.letter(letters.pop_front().unwrap_or(0));
        self.send(numbers, to);
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        let last = self.coded.end();
        self.send(last, to);
    }

    fn draw(&mut self, picture: Picture, to: &mut Vec<Complex32>) {
        let header = self.coded.header(&picture);
        self.send(header, to);
        let lowest = -image::reach(self.apart);
        self.tone.stay(lowest, samples(image::REST), to);
        self.picture = Some((picture, 0));
    }

    fn drawn(&self) -> Option<f32> {
        let (picture, line) = self.picture.as_ref()?;
        Some(*line as f32 / picture.height as f32)
    }
}

/// One or two tones that swell and fade together.
struct Swells {
    clock: Clock,
    rules: throb::Rules,
    /// Pauses that were sent.
    turn: usize,
}

impl Swells {
    fn send(&mut self, letter: Option<u8>, to: &mut Vec<Complex32>) {
        let Some((one, two)) = self.rules.pair(letter, self.turn) else {
            return;
        };
        if matches!(letter, None | Some(b' ')) {
            self.turn += 1;
        }
        let start = self.clock.start();
        let middle = (self.rules.tones() + 1) as f64 / 2.0;
        // As loud as each other, and together as loud as one alone.
        let tones: Vec<f64> = [one, two]
            .into_iter()
            .filter(|t| *t > 0)
            .map(|t| (f64::from(t) - middle) * self.rules.apart)
            .collect();
        for (i, part) in (start..).zip(self.clock.next()) {
            let level = self.rules.swell(part) / tones.len() as f64;
            let turn = |hz: &f64| (hz * i as f64 / f64::from(RATE)).fract() * TAU;
            let sum: Complex32 = (tones.iter())
                .map(|hz| Complex32::from_polar(level as f32, turn(hz) as f32))
                .sum();
            to.push(sum);
        }
    }
}

impl Maker for Swells {
    fn begin(&mut self, to: &mut Vec<Complex32>) {
        (0..4).for_each(|_| self.send(None, to));
    }

    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>) {
        let letter = letters.pop_front();
        self.send(letter, to);
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        self.send(None, to);
    }
}

/// Every tone of FSQ is above the one before, or as far below as all of them are wide.
struct Climb {
    tone: Tone,
    now: usize,
}

impl Climb {
    fn send(&mut self, numbers: &[u8], to: &mut Vec<Complex32>) {
        for number in numbers {
            self.now = (self.now + usize::from(*number) + 1) % fsq::TONES;
            self.stay(to);
        }
    }

    fn stay(&mut self, to: &mut Vec<Complex32>) {
        let hz = (self.now as f64 - (fsq::TONES / 2) as f64) * fsq::APART;
        self.tone.send(hz, to);
    }
}

impl Maker for Climb {
    fn begin(&mut self, to: &mut Vec<Complex32>) {
        self.stay(to);
        // Receivers need none of these, but they help to find a weak signal.
        (0..3).for_each(|_| self.send(&fsq::IDLE, to));
    }

    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>) {
        let numbers = match letters.pop_front() {
            Some(letter) => fsq::numbers(letter).unwrap_or_default(),
            None => fsq::IDLE.to_vec(),
        };
        self.send(&numbers, to);
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        // The last letter ends where the next one begins.
        self.send(&fsq::IDLE, to);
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
    /// What waits for the next block.
    codes: VecDeque<u8>,
    /// Whether the last characters of RTTYM were figures, if that is certain.
    is_figures: Option<bool>,
    layers: Layers,
}

impl Blocks {
    fn new(tones: usize, width: f64, rules: block::Rules) -> Self {
        Self {
            clock: Clock::new(width / tones as f64),
            tones,
            rules,
            codes: VecDeque::new(),
            is_figures: None,
            layers: Layers::default(),
        }
    }

    fn bits(&self) -> usize {
        self.tones.ilog2() as usize
    }

    fn translate(&mut self, letter: u8) {
        match self.rules.length {
            64 => self.codes.push_back(letter),
            32 => self.codes.push_back(block::contestia(letter)),
            _ => self.teletype(letter.to_ascii_uppercase()),
        }
    }

    fn teletype(&mut self, letter: u8) {
        let place = |list: &[u8]| list.iter().position(|l| *l == letter).map(|c| c as u8);
        let (letters, figures) = (place(rtty::LETTERS), place(rtty::FIGURES));
        // Those that are in both lists need no change.
        if letters.is_none() && self.is_figures != Some(true) {
            self.codes.push_back(rtty::TO_FIGURES);
            self.is_figures = Some(true);
        } else if figures.is_none() && self.is_figures != Some(false) {
            self.codes.push_back(block::RTTYM_LETTERS);
            self.is_figures = Some(false);
        }
        self.codes.extend(letters.or(figures));
        if letter == b' ' {
            // Some receivers fall back to letters after a space.
            self.is_figures = None;
        }
    }

    /// Sends the next codes and fills the rest of the block.
    fn block(&mut self, to: &mut Vec<Complex32>) {
        let bits = self.bits();
        let idle = if self.rules.length == 16 {
            block::RTTYM_IDLE
        } else {
            0
        };
        let codes: Vec<u8> = (0..bits)
            .map(|_| self.codes.pop_front().unwrap_or(idle))
            .collect();
        for symbol in 0..self.rules.length {
            let mut number = 0;
            for (character, code) in codes.iter().enumerate() {
                let point = block::point(*code, symbol, self.rules.length);
                if (point > 0.0) != self.rules.turns(character, symbol) {
                    number |= 1 << self.rules.bit(character, symbol, bits);
                }
            }
            self.tone(number ^ number >> 1, to);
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
    fn begin(&mut self, to: &mut Vec<Complex32>) {
        if self.rules.length == 16 {
            // The place of these short blocks has to be found first.
            (0..4).for_each(|_| self.block(to));
        }
    }

    fn next(&mut self, letters: &mut VecDeque<u8>, to: &mut Vec<Complex32>) {
        while self.codes.len() < self.bits()
            && let Some(letter) = letters.pop_front()
        {
            self.translate(letter);
        }
        self.block(to);
    }

    fn end(&mut self, to: &mut Vec<Complex32>) {
        while !self.codes.is_empty() {
            self.block(to);
        }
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
        for point in hell::points(char::from(letter).encode_utf8(&mut [0; 4]), self.way.rows()) {
            let (before, now) = (f64::from(self.before), f64::from(point));
            self.before = point;
            for part in self.clock.next() {
                // How black it is, with soft edges.
                let turn = 0.5 - 0.5 * (std::f64::consts::PI * (part / 0.3).min(1.0)).cos();
                let level = before + (now - before) * turn;
                to.push(match self.way.shift() {
                    None => Complex32::new(level as f32, 0.0),
                    Some(shift) => {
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
