// SPDX-License-Identifier: MPL-2.0

//! MFSK16 and its relatives: one of many tones at a time, with a code that repairs errors. Made from the "MFSK16 Technical
//! Specification" by ZL1BPU and the descriptions of the coder and the interleaver by IZ8BLY.

use std::collections::VecDeque;
use std::sync::Arc;

use num_complex::Complex32;

use super::Decode;
use super::fec::{Interleaver, Viterbi, pair};
use super::front::{FINE, PHASES, Tones};
use super::grip::Grip;
use super::image::{self, Picture, Scan};
use super::varicode;

/// The interleaver of a mode with so many bits in a symbol is so many blocks long.
pub(super) fn length(bits: usize, baud: f64) -> usize {
    match bits {
        // The slow ones with 32 tones would take too long otherwise.
        5 => 5,
        // Measured in a recording of MFSK128.
        _ if baud > 100.0 => 20,
        _ => 10,
    }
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
    /// The end of the text, in which pictures are announced.
    end: String,
}

struct Reader {
    viterbi: Viterbi,
    letters: Letters,
    pending: String,
}

impl Chain {
    pub fn new(bits: usize, length: usize) -> Self {
        let reader = || Reader {
            viterbi: Viterbi::new(7),
            letters: Letters::default(),
            pending: String::new(),
        };
        Self {
            interleaver: Interleaver::collect(bits, length),
            readers: [reader(), reader()],
            held: None,
            count: 0,
            end: String::new(),
        }
    }

    /// Takes how sure each bit of a symbol is one (above zero) or zero. If this symbol ended the header of a picture, that is
    /// given back with the number of the pair in the symbol that did.
    pub fn push(&mut self, bits: &mut [f32]) -> Option<(Picture, usize)> {
        self.interleaver.push(bits);
        let mut announced = None;
        for (place, bit) in bits.iter().enumerate() {
            let before = self.held.replace(*bit);
            let which = self.count % 2;
            self.count += 1;
            if let Some(first) = before {
                let letter = self.readers[which].push([first, *bit]);
                if let Some(letter) = letter.filter(|_| which == self.best()) {
                    self.end.push(letter);
                    if letter == ';' {
                        announced = Picture::announced(&self.end).map(|p| (p, place / 2));
                        self.end.clear();
                    }
                    if self.end.chars().count() > 20 {
                        self.end.remove(0);
                    }
                }
            }
        }
        announced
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
    fn push(&mut self, soft: [f32; 2]) -> Option<char> {
        let bit = self.viterbi.step(soft[0].abs() + soft[1].abs(), |last| {
            let both = pair(last);
            let fit = |i: usize| if both[i] { soft[i] } else { -soft[i] };
            fit(0) + fit(1)
        });
        let letter = bit.and_then(|b| self.letters.push(b));
        if let Some(letter) = letter {
            self.pending.push(letter);
            // Letters from before the signal are noise, except for the last ones.
            self.keep(if self.quality() < 0.5 { BEFORE } else { 60 });
        }
        letter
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
    /// Rate that comes in.
    from: f64,
    /// Samples that came in, and those of them that were not read because a picture was drawn.
    seen: u64,
    left_out: u64,
    rows: u64,
    /// The last of what came in, as far as a picture may have begun in it.
    past: VecDeque<Complex32>,
    scan: Option<Scan>,
    pictures: u64,
    picture: Option<Arc<Picture>>,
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
                .map(|_| {
                    let bits = tones.ilog2() as usize;
                    Chain::new(bits, length(bits, baud))
                })
                .collect(),
            best: ASIDE,
            shares: vec![0.0; 2 * ASIDE + 1],
            place: 0,
            from,
            seen: 0,
            left_out: 0,
            rows: 0,
            past: VecDeque::new(),
            scan: None,
            pictures: 0,
            picture: None,
        }
    }

    /// Keeps the end of what comes in, because a picture has already begun when its header is read.
    fn keep(&mut self, input: &[Complex32]) {
        if !image::has_pictures(self.baud, self.tones) {
            return;
        }
        self.past.extend(input);
        let kept = (8.0 * self.from / self.baud) as usize + input.len();
        let old = self.past.len().saturating_sub(kept);
        self.past.drain(..old);
    }

    /// Goes on with the picture, if there is one. Gives back whether it was that.
    fn draw(&mut self, input: &[Complex32]) -> bool {
        let Some(scan) = &mut self.scan else {
            return false;
        };
        let is_over = scan.process(input);
        let lines = self.picture.as_ref().map(|p| (p.number, p.rows.len()));
        if lines != Some((scan.picture.number, scan.picture.rows.len())) {
            self.picture = Some(Arc::new(scan.picture.clone()));
        }
        if is_over {
            self.scan = None;
        }
        true
    }

    /// The header of a picture ended with a pair of bits in the symbol that began with a certain row.
    fn begin(&mut self, mut picture: Picture, pair: usize, row: u64, aside: usize, first: usize) {
        self.pictures += 1;
        picture.number = self.pictures;
        // The bit that ended the header was sent as many symbols ago as the interleaver and the Viterbi decoder are long. After
        // it came the zeros, which are one symbol less than that.
        let symbols = (row as f64 + self.grip.late()) / PHASES as f64 - 1.0 + pair as f64;
        let start = symbols / self.baud * self.from - self.front.delay()
            + self.left_out as f64
            + image::REST * self.from;
        let start = start - (self.seen as f64 - self.past.len() as f64);
        let lowest = first as f64 + (aside * FINE) as f64 - self.front.middle() as f64;
        let middle = self.hz + (lowest / FINE as f64 + 7.5) * self.baud;
        self.scan = Some(Scan::new(picture, self.from, middle, self.baud, start));
        let past: Vec<Complex32> = self.past.drain(..).collect();
        self.draw(&past);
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
        self.seen += input.len() as u64;
        if self.draw(input) {
            self.left_out += input.len() as u64;
            return;
        }
        self.keep(input);
        let mut announced = None;
        let rows = &mut self.rows;
        let (tones, chains) = (self.tones, &mut self.chains);
        let (grip, place) = (&mut self.grip, &mut self.place);
        let shares = &mut self.shares;
        let mut some = false;
        self.front.process(input, |row| {
            *rows += 1;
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
                let mut soft = Self::soft(&powers, tones.ilog2() as usize, |t| t ^ t >> 1);
                if let Some((picture, pair)) = chain.push(&mut soft)
                    && chain.quality() > 0.5
                {
                    announced = Some((picture, pair, *rows - 1, aside, first));
                }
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
        if let Some((picture, pair, row, aside, first)) = announced
            && image::has_pictures(self.baud, self.tones)
        {
            self.begin(picture, pair, row, aside, first);
        }
    }

    fn picture(&self) -> Option<Arc<Picture>> {
        self.picture.clone()
    }

    fn quality(&self) -> f32 {
        self.chains[self.best].quality()
    }

    fn found(&self) -> f64 {
        let lowest = self.place as f64 + (self.best * FINE) as f64 - self.front.middle() as f64;
        self.hz + (lowest / FINE as f64 + (self.tones - 1) as f64 / 2.0) * self.baud
    }
}
