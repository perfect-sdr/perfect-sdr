// SPDX-License-Identifier: MPL-2.0

//! Olivia, Contestia and RTTYM: blocks of characters, each of which is spread over all tones of its block. Made from "The
//! Draft Specification For The Olivia HF Transmission System" by SP9VRC. What Contestia does differently was measured, and
//! RTTYM is made from the table that compares the three in "Contestia and RTTYM" by F6CTE and checked with recordings.

use num_complex::Complex32;

use super::Decode;
use super::front::{FINE, PHASES, Tones};
use super::mfsk::Mfsk;
use super::rtty::{FIGURES, LETTERS, TO_FIGURES};

/// Blocks before the one with which a signal was recognized that are still read.
const EARLIER: usize = 2;

/// How a block is made.
#[derive(Clone, Copy)]
pub(super) struct Rules {
    /// Symbols in a block, and points of the Walsh functions.
    pub length: usize,
    /// Turns bits around, so that a signal does not look like itself a little later. The lowest bit is for the first symbol.
    pub scramble: u64,
    /// The sequence is moved on by so many symbols from one character to the next.
    pub shift: usize,
    /// How well a block fits that is surely none, and one that surely is, from 0 to 1. In noise the best of all places
    /// reaches up to 0.17 with 64 symbols and 0.3 with 32.
    pub limits: (f32, f32),
    /// How much a new block counts against the ones before, when the place of the signal is looked for.
    pub newest: f32,
}

pub(super) const OLIVIA: Rules = Rules {
    length: 64,
    scramble: 0xE257_E6D0_2915_74EC,
    shift: 13,
    limits: (0.13, 0.35),
    newest: 0.3,
};

/// The upper bit in the number of the Walsh function is its sign.
pub(super) const CONTESTIA: Rules = Rules {
    length: 32,
    scramble: 0xEDB8_8320,
    shift: 5,
    limits: (0.26, 0.46),
    newest: 0.3,
};

/// Blocks are short, so more of them have to agree.
pub(super) const RTTYM: Rules = Rules {
    length: 16,
    // The end of the number that Contestia has.
    scramble: 0x8320,
    shift: 5,
    limits: (0.42, 0.62),
    newest: 0.15,
};

impl Rules {
    /// Whether the bit is turned around.
    pub fn turns(&self, character: usize, symbol: usize) -> bool {
        let place = (symbol + character * self.shift) % self.length;
        self.scramble >> place & 1 == 1
    }

    /// Which bit of a symbol belongs to a character.
    pub fn bit(&self, character: usize, symbol: usize, bits: usize) -> usize {
        (character + symbol) % bits
    }
}

/// The fast Walsh-Hadamard transform.
pub(super) fn walsh(x: &mut [f32]) {
    let mut half = 1;
    while half < x.len() {
        for part in x.chunks_exact_mut(2 * half) {
            let (a, b) = part.split_at_mut(half);
            for (a, b) in a.iter_mut().zip(b) {
                (*a, *b) = (*a + *b, *a - *b);
            }
        }
        half *= 2;
    }
}

/// The character that fits best to a transformed line, and the strength of its function.
pub(super) fn letter(line: &[f32]) -> (u8, f32) {
    let best = (0..line.len()).max_by(|a, b| line[*a].abs().total_cmp(&line[*b].abs()));
    let best = best.unwrap_or(0);
    // The functions are counted backwards in time, which turns those with an even number of ones around.
    let is_odd = best.count_ones() % 2 == 1;
    let is_upper = (line[best] < 0.0) == is_odd;
    let upper = if is_upper { line.len() } else { 0 };
    ((best + upper) as u8, line[best])
}

/// The bit of a character at a place of its function, the way back from [`letter`]: 1 or -1.
pub(super) fn point(code: u8, place: usize, length: usize) -> f32 {
    let function = usize::from(code) % length;
    let is_odd = (function & (length - 1 - place)).count_ones() % 2 == 1;
    if is_odd == (usize::from(code) < length) {
        1.0
    } else {
        -1.0
    }
}

pub(super) struct Blocks {
    hz: f64,
    baud: f64,
    tones: usize,
    rules: Rules,
    front: Tones,
    /// The first place where the lowest tone is looked for.
    first: usize,
    /// For each place of the lowest tone the last bits of a few blocks, for every beginning.
    past: Vec<Vec<f32>>,
    /// How well blocks fit, for every place and every beginning in a block.
    scores: Vec<f32>,
    count: usize,
    best: usize,
    quality: f32,
    /// Steps since a block was read.
    since: usize,
    /// Steps until a block is read, in case a better beginning comes meanwhile.
    due: Option<usize>,
    is_on: bool,
    /// The characters of RTTYM are those of a teletype.
    is_figures: bool,
}

impl Blocks {
    pub fn new(from: f64, hz: f64, tones: usize, width: f64, rules: Rules) -> Self {
        let baud = width / tones as f64;
        // Two tones to each side, or 40 Hz if they are narrow.
        let aside = (2.0f64.max((40.0 / baud).ceil()).min(6.0)) as usize;
        let half = (tones / 2 + aside + 1) as f64 * baud;
        let front = Tones::new(from, hz, half as f32, baud, true);
        let places = 2 * aside * FINE + 1;
        let first = front.middle() - (tones - 1) * FINE / 2 - aside * FINE;
        let bits = tones.ilog2() as usize;
        Self {
            hz,
            baud,
            tones,
            rules,
            front,
            first,
            past: vec![vec![0.0; ((EARLIER + 1) * rules.length + 1) * PHASES * bits]; places],
            scores: vec![0.0; places * rules.length * PHASES],
            count: 0,
            best: 0,
            quality: 0.0,
            since: 0,
            due: None,
            is_on: false,
            is_figures: false,
        }
    }

    /// Reads the block that ended at a place of the ring: how well it fits and its characters.
    fn read(past: &[f32], rules: Rules, bits: usize, end: usize) -> (f32, Vec<u8>) {
        let kept = past.len() / bits;
        let mut fits = 0.0;
        let mut text = Vec::with_capacity(bits);
        for character in 0..bits {
            let mut line = [0.0f32; 64];
            let line = &mut line[..rules.length];
            let mut power = 1e-20;
            for (symbol, x) in line.iter_mut().enumerate() {
                let back = PHASES * (rules.length - 1 - symbol);
                let slot = (end + kept - back) % kept;
                *x = past[slot * bits + rules.bit(character, symbol, bits)];
                power += *x * *x;
                if rules.turns(character, symbol) {
                    *x = -*x;
                }
            }
            walsh(line);
            let (code, value) = letter(line);
            // 1 if all bits are right and equally strong.
            fits += value * value / (power * rules.length as f32);
            text.push(code);
        }
        (fits / bits as f32, text)
    }
}

impl Decode for Blocks {
    fn process(&mut self, input: &[Complex32], text: &mut String) {
        let bits = self.tones.ilog2() as usize;
        let (tones, rules, first) = (self.tones, self.rules, self.first);
        let slots = rules.length * PHASES;
        let kept = (EARLIER + 1) * slots + PHASES;
        let mut powers = vec![0.0; tones];
        let mut rows = Vec::new();
        self.front.process(input, |row| {
            for place in 0..self.past.len() {
                for (t, power) in powers.iter_mut().enumerate() {
                    *power = row[first + place + t * FINE];
                }
                // The bits are counted from the lowest one here.
                rows.extend(Mfsk::soft(&powers, bits, |tone| {
                    (1..bits).fold(tone, |all, i| all ^ tone >> i)
                }));
            }
        });
        for row in rows.chunks_exact(bits * self.past.len()) {
            let (slot, end) = (self.count % slots, self.count % kept);
            self.count += 1;
            self.since += 1;
            let mut here = slot;
            for (place, soft) in row.chunks_exact(bits).enumerate() {
                let past = &mut self.past[place];
                for (bit, x) in soft.iter().rev().enumerate() {
                    past[end * bits + bit] = *x;
                }
                let (fit, _) = Self::read(past, rules, bits, end);
                let score = &mut self.scores[place * slots + slot];
                *score += rules.newest * (fit - *score);
                if *score > self.scores[here] {
                    here = place * slots + slot;
                }
            }
            let score = self.scores[here];
            if score > 1.02 * self.scores[self.best] {
                self.best = here;
            }
            if self.best % slots == slot {
                self.quality = self.scores[self.best];
                // Beginnings beside the right one fit too, but the block is written only once.
                if self.due.is_some() || self.since > slots / 2 {
                    self.due = Some(PHASES);
                }
            }
            if let Some(due) = &mut self.due {
                *due -= 1;
                if *due == 0 {
                    self.due = None;
                    self.since = 0;
                    let end = (end + kept - (PHASES - 1)) % kept;
                    let was_on = self.is_on;
                    self.is_on = self.quality() >= 0.5;
                    let earlier = if self.is_on && !was_on { EARLIER } else { 0 };
                    for back in (0..=earlier).rev().filter(|_| self.is_on) {
                        let end = (end + kept - back * slots) % kept;
                        let past = &self.past[self.best / slots];
                        let (fit, letters) = Self::read(past, rules, bits, end);
                        // After the end there is only noise.
                        if fit > 0.75 * rules.limits.0 + 0.25 * rules.limits.1 {
                            let is_figures = &mut self.is_figures;
                            for letter in letters {
                                match rules.length {
                                    16 => teletype(letter, is_figures, text),
                                    length => put(letter, length, text),
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn quality(&self) -> f32 {
        let (none, sure) = self.rules.limits;
        ((self.quality - none) / (sure - none)).clamp(0.0, 1.0)
    }

    fn found(&self) -> f64 {
        let slots = self.rules.length * PHASES;
        let place = self.first + self.best / slots;
        let lowest = (place as f64 - self.front.middle() as f64) / FINE as f64;
        self.hz + (lowest + (self.tones - 1) as f64 / 2.0) * self.baud
    }
}

/// The code of a character in Contestia, the way back from [`put`].
pub(super) fn contestia(letter: u8) -> u8 {
    match letter.to_ascii_uppercase() {
        b' ' => 59,
        b'\n' => 60,
        letter => letter.saturating_sub(32) & 63,
    }
}

/// Writes a character of a block.
fn put(letter: u8, length: usize, text: &mut String) {
    if length == 64 {
        // Zero fills blocks that are not full.
        if letter != 0 {
            text.push(letter as char);
        }
    } else {
        // Only capitals: the 64 signs from the space on. Three of them are used in another way.
        text.extend(match letter {
            0 => None,
            59 => Some(' '),
            60 => Some('\n'),
            61 => Some('\u{8}'),
            _ => Some((letter + 32) as char),
        });
    }
}

/// In RTTYM the change to letters is this code, and the one that a teletype has for it fills blocks that are not full.
pub(super) const RTTYM_LETTERS: u8 = 0;
pub(super) const RTTYM_IDLE: u8 = 31;

/// Writes a character of RTTYM.
fn teletype(code: u8, is_figures: &mut bool, text: &mut String) {
    match code {
        TO_FIGURES => *is_figures = true,
        RTTYM_LETTERS => *is_figures = false,
        RTTYM_IDLE => {}
        code => {
            let list = if *is_figures { FIGURES } else { LETTERS };
            let letter = list[usize::from(code)];
            text.extend((letter > 7).then_some(char::from(letter)));
            // As with a teletype.
            *is_figures &= letter != b' ';
        }
    }
}
