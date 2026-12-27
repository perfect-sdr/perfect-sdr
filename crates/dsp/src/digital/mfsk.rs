// SPDX-License-Identifier: MPL-2.0

//! MFSK16 and its relatives: one of many tones at a time, with a code that repairs errors. Made from the "MFSK16 Technical
//! Specification" by ZL1BPU and the descriptions of the coder and the interleaver by IZ8BLY.

use num_complex::Complex32;

use super::Decode;
use super::fec::{Interleaver, Viterbi, pair};
use super::front::{FINE, Tones};
use super::grip::Grip;
use super::varicode;

/// The interleaver of a mode with so many bits in a symbol is so many blocks long.
pub(super) fn length(bits: usize) -> usize {
    // The slow ones with 32 tones would take too long otherwise.
    if bits == 5 { 5 } else { 10 }
}
/// Tuned wrong by so many tones it is still found.
const ASIDE: usize = 4;
/// Letters that are kept while it is not known whether they are right.
const BEFORE: usize = 8;

/// Puts the bits of the MFSK varicode together to characters.
#[derive(Default)]
pub(super) struct Letters {
    code: u32,
    /// How many of the last codes exist, 0 to 1.
    pub sense: f32,
}

impl Letters {
    pub fn push(&mut self, bit: bool) -> Option<char> {
        self.code = self.code << 1 | u32::from(bit);
        if self.code & 7 != 1 {
            return None;
        }
        // The one belongs to the next character.
        let code = std::mem::replace(&mut self.code, 1) >> 1;
        let letter = varicode::MFSK.iter().position(|c| u32::from(*c) == code);
        let found = if letter.is_some() { 1.0 } else { 0.0 };
        self.sense += (found - self.sense) / 8.0;
        letter.map(|l| l as u8 as char)
    }
}

/// The way from the bits of the symbols to the text.
pub(super) struct Chain {
    interleaver: Interleaver<f32>,
    /// It is not known with which bit a pair begins.
    readers: [Reader; 2],
    held: Option<f32>,
    count: usize,
}

struct Reader {
    viterbi: Viterbi,
    letters: Letters,
    pending: String,
    first: Option<f32>,
}

impl Chain {
    pub fn new(bits: usize) -> Self {
        let reader = || Reader {
            viterbi: Viterbi::new(7),
            letters: Letters::default(),
            pending: String::new(),
            first: None,
        };
        Self {
            interleaver: Interleaver::collect(bits, length(bits)),
            readers: [reader(), reader()],
            held: None,
            count: 0,
        }
    }

    /// Takes how sure each bit of a symbol is one (above zero) or zero.
    pub fn push(&mut self, bits: &mut [f32]) {
        self.interleaver.push(bits);
        for bit in bits {
            let before = self.held.replace(*bit);
            let which = self.count % 2;
            self.count += 1;
            if let Some(first) = before {
                self.readers[which].push([first, *bit]);
            }
        }
    }

    fn best(&self) -> usize {
        usize::from(self.readers[1].quality() > self.readers[0].quality())
    }

    pub fn quality(&self) -> f32 {
        self.readers[self.best()].quality()
    }

    /// What was read since the last time.
    pub fn take(&mut self) -> String {
        let best = self.best();
        // The other one may turn out to be right in a moment.
        self.readers[1 - best].keep(BEFORE);
        std::mem::take(&mut self.readers[best].pending)
    }
}

impl Reader {
    fn push(&mut self, soft: [f32; 2]) {
        self.first = None;
        let bit = self.viterbi.step(soft[0].abs() + soft[1].abs(), |last| {
            let both = pair(last);
            let fit = |i: usize| if both[i] { soft[i] } else { -soft[i] };
            fit(0) + fit(1)
        });
        if let Some(letter) = bit.and_then(|b| self.letters.push(b)) {
            self.pending.push(letter);
            // Letters from before the signal are noise, except for the last ones.
            self.keep(if self.quality() < 0.5 { BEFORE } else { 60 });
        }
    }

    /// Forgets all but the last letters.
    fn keep(&mut self, letters: usize) {
        while self.pending.chars().count() > letters {
            self.pending.remove(0);
        }
    }

    fn quality(&self) -> f32 {
        // The best way through noise fits with up to 0.92 of its strength.
        ((self.viterbi.quality - 0.9) / 0.08).clamp(0.0, 1.0) * self.letters.sense
    }
}

pub(super) struct Mfsk {
    hz: f64,
    baud: f64,
    tones: usize,
    front: Tones,
    grip: Grip,
    /// One for each number of tones by which it may be tuned wrong.
    chains: Vec<Chain>,
    best: usize,
    /// How much of the power lies in the tones of each of them.
    shares: Vec<f32>,
    place: usize,
}

impl Mfsk {
    pub fn new(from: f64, hz: f64, baud: f64, tones: usize) -> Self {
        let half = (tones / 2 + ASIDE + 1) as f64 * baud;
        let front = Tones::new(from, hz, half as f32, baud, false);
        let grip = Grip::new(front.middle(), (tones / 2 + ASIDE) * FINE, FINE, 24.0);
        Self {
            hz,
            baud,
            tones,
            front,
            grip,
            chains: (0..=2 * ASIDE)
                .map(|_| Chain::new(tones.ilog2() as usize))
                .collect(),
            best: ASIDE,
            shares: vec![0.0; 2 * ASIDE + 1],
            place: 0,
        }
    }

    /// How sure every bit is, the highest one first. `powers` are those of all tones, and `number` is what a tone stands for.
    pub fn soft(powers: &[f32], bits: usize, number: impl Fn(usize) -> usize) -> Vec<f32> {
        let all: f32 = powers.iter().sum::<f32>().max(1e-20);
        (0..bits)
            .rev()
            .map(|bit| {
                let mut most = [0.0f32; 2];
                for (tone, power) in powers.iter().enumerate() {
                    let side = &mut most[number(tone) >> bit & 1];
                    *side = side.max(*power);
                }
                (most[1] - most[0]) / all
            })
            .collect()
    }
}

impl Decode for Mfsk {
    fn process(&mut self, input: &[Complex32], text: &mut String) {
        let (tones, chains) = (self.tones, &mut self.chains);
        let (grip, place) = (&mut self.grip, &mut self.place);
        let shares = &mut self.shares;
        let mut some = false;
        self.front.process(input, |row| {
            let Some(first) = grip.push(row) else {
                return;
            };
            (some, *place) = (true, first);
            let all = row.iter().skip(first % FINE).step_by(FINE).sum::<f32>();
            let all = all.max(1e-20);
            for (aside, chain) in chains.iter_mut().enumerate() {
                let powers =
                    (0..tones).map(|t| row.get(first + (aside + t) * FINE).copied().unwrap_or(0.0));
                let powers: Vec<f32> = powers.collect();
                let share = powers.iter().sum::<f32>() / all;
                shares[aside] += (share - shares[aside]) / 200.0;
                chain.push(&mut Self::soft(&powers, tones.ilog2() as usize, |t| {
                    t ^ t >> 1
                }));
            }
        });
        if !some {
            return;
        }
        let quality = |i: usize| self.chains[i].quality();
        let best = (0..self.chains.len()).max_by(|a, b| quality(*a).total_cmp(&quality(*b)));
        // The tone at the beginning and the end makes sense in other places too, but the signal does not fit into them.
        if let Some(best) = best
            && quality(best) > quality(self.best) + 0.1
            && self.shares[best] > 0.98 * self.shares[self.best]
        {
            self.best = best;
        }
        // The others keep the end of what they read, in case one of them turns out to be right.
        text.push_str(&self.chains[self.best].take());
    }

    fn quality(&self) -> f32 {
        self.chains[self.best].quality()
    }

    fn found(&self) -> f64 {
        let lowest = self.place as f64 + (self.best * FINE) as f64 - self.front.middle() as f64;
        self.hz + (lowest / FINE as f64 + (self.tones - 1) as f64 / 2.0) * self.baud
    }
}
