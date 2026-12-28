// SPDX-License-Identifier: MPL-2.0

//! From soft bits to bits: the interleaver and the convolutional code of CCSDS 131.0-B.

use std::collections::VecDeque;

/// The generators of the code, the newest bit at the right.
pub(super) const CODE: [u8; 2] = [0x4f, 0x6d];

/// Bits of the convolutional code between two marks.
pub(super) const BETWEEN_MARKS: usize = 72;
const MARK: u8 = 0x27;
pub(super) const MARK_BITS: usize = 8;
const FRAME: usize = BETWEEN_MARKS + MARK_BITS;
/// The bits go through so many delay lines by turns, each longer than the one before by this many bits.
pub(super) const BRANCHES: usize = 36;
pub(super) const DELAY: usize = 2048;

/// The bits of the mark, the first one first.
pub(super) fn mark() -> [bool; MARK_BITS] {
    std::array::from_fn(|i| MARK >> (7 - i) & 1 == 1)
}

fn sign(bit: bool) -> f32 {
    if bit { 1.0 } else { -1.0 }
}

/// What the phases of the receiver can do to a pair of bits.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Turn {
    /// The second bit comes first.
    swapped: bool,
    /// The signs of the two.
    first: bool,
    second: bool,
}

impl Turn {
    const ALL: [Turn; 8] = {
        let mut all = [Turn {
            swapped: false,
            first: false,
            second: false,
        }; 8];
        let mut i = 0;
        while i < 8 {
            all[i] = Turn {
                swapped: i & 1 > 0,
                first: i & 2 > 0,
                second: i & 4 > 0,
            };
            i += 1;
        }
        all
    };

    /// Puts a pair right.
    fn right(self, pair: [f32; 2]) -> [f32; 2] {
        let [a, b] = if self.swapped {
            [pair[1], pair[0]]
        } else {
            pair
        };
        [
            if self.first { -a } else { a },
            if self.second { -b } else { b },
        ]
    }
}

/// Finds the marks and puts the bits between them back in their order.
pub(super) struct Deinterleaver {
    /// How well the mark fits to each place in a frame, for each turn.
    fits: Vec<[f32; 8]>,
    /// The bits of the present frame, and the first ones of the next.
    waiting: VecDeque<f32>,
    /// Bits before the mark, and the turn. There is room for two more marks around the one of the beginning, because
    /// after a slip it must stay the same mark: what is still in the delay lines would not fit any more.
    at: usize,
    turn: Turn,
    is_found: bool,
    lines: Vec<VecDeque<f32>>,
    /// The mark as pairs, turned in each way.
    marks: [[f32; MARK_BITS]; 8],
}

impl Deinterleaver {
    pub fn new() -> Self {
        let plain = mark().map(sign);
        let marks = Turn::ALL.map(|turn| {
            let mut out = [0.0; MARK_BITS];
            for (to, pair) in out.chunks_mut(2).zip(plain.chunks(2)) {
                // The other way around: what the satellite sent becomes what is received.
                let a = if turn.first { -pair[0] } else { pair[0] };
                let b = if turn.second { -pair[1] } else { pair[1] };
                to.copy_from_slice(&if turn.swapped { [b, a] } else { [a, b] });
            }
            out
        });
        Self {
            fits: vec![[0.0; 8]; FRAME],
            waiting: VecDeque::new(),
            at: FRAME,
            turn: Turn::default(),
            is_found: false,
            // Nothing is known about what is not there yet.
            lines: (0..BRANCHES)
                .map(|i| VecDeque::from(vec![0.0; (BRANCHES - 1 - i) * DELAY]))
                .collect(),
            marks,
        }
    }

    pub fn process(&mut self, soft: &[f32], out: &mut Vec<f32>) {
        self.waiting.extend(soft);
        while self.waiting.len() >= 4 * FRAME {
            let now = self.waiting.make_contiguous();
            let mut best = (0.0, 0, 0);
            for (at, fits) in self.fits.iter_mut().enumerate() {
                for (which, (fit, mark)) in fits.iter_mut().zip(&self.marks).enumerate() {
                    let new: f32 = now[at..at + MARK_BITS]
                        .iter()
                        .zip(mark)
                        .map(|(x, m)| x * m)
                        .sum();
                    *fit += (new - *fit) * 0.02;
                    if *fit > best.0 {
                        best = (*fit, at, which);
                    }
                }
            }
            let (fit, at, which) = best;
            let old = Turn::ALL.iter().position(|t| *t == self.turn).unwrap_or(0);
            let present = self.fits[self.at % FRAME][old];
            // One bit beside the mark, and turned, seven of its eight bits can still fit.
            let is_better = !self.is_found || fit > 1.07 * present;
            if fit > 2.0 && is_better {
                let near = [at, at + FRAME, at + 2 * FRAME];
                let near = near.into_iter().min_by_key(|a| a.abs_diff(self.at));
                self.at = near.unwrap_or(at);
                (self.turn, self.is_found) = (Turn::ALL[which], true);
            }
            if self.is_found {
                let from = self.at + MARK_BITS;
                let bits = &now[from..from + BETWEEN_MARKS];
                for (i, pair) in bits.chunks(2).enumerate() {
                    for (j, x) in self.turn.right([pair[0], pair[1]]).into_iter().enumerate() {
                        let line = &mut self.lines[(2 * i + j) % BRANCHES];
                        line.push_back(x);
                        out.extend(line.pop_front());
                    }
                }
            }
            self.waiting.drain(..FRAME);
        }
    }
}

const STATES: usize = 64;
/// Bits after which nearly all paths have the same past.
const DEPTH: usize = 96;
/// Pairs with which the search tries all turns.
const TRY: usize = 1024;

pub(super) struct Viterbi {
    /// What the code sends for a state and the next bit: the bits as an index.
    sent: [[u8; 2]; STATES],
    score: [f32; STATES],
    /// For each pair, which way led to each state.
    ways: VecDeque<u64>,
    pairs: VecDeque<[f32; 2]>,
    /// The state before the oldest of them, to count errors.
    oldest: usize,
    errors: f32,
    /// What the search has not used yet, and what it found: the turn and whether a pair begins one later.
    waiting: Vec<f32>,
    turn: Turn,
    shift: usize,
}

/// The two outputs for these seven bits, the first at 2 and the second at 1.
fn coded(register: usize) -> u8 {
    let parity = |code: u8| ((register as u8 & code).count_ones() & 1) as u8;
    parity(CODE[0]) << 1 | parity(CODE[1])
}

impl Viterbi {
    pub fn new() -> Self {
        Self {
            sent: std::array::from_fn(|s| [coded(s << 1), coded(s << 1 | 1)]),
            score: [0.0; STATES],
            ways: VecDeque::new(),
            pairs: VecDeque::new(),
            oldest: 0,
            errors: 0.5,
            waiting: Vec::new(),
            turn: Turn::default(),
            shift: 0,
        }
    }

    /// The part of the received bits that were wrong lately.
    pub fn errors(&self) -> f32 {
        self.errors
    }

    /// Goes one pair on: the new scores, and which way was the better one to each state.
    fn step(&self, score: &mut [f32; STATES], pair: [f32; 2]) -> u64 {
        let [a, b] = pair;
        let gains = [-a - b, -a + b, a - b, a + b];
        let mut next = [0.0; STATES];
        let mut ways = 0;
        for (to, next) in next.iter_mut().enumerate() {
            // The oldest bit of the state before is shifted out.
            let (low, high, bit) = (to >> 1, (to >> 1) | (STATES / 2), to & 1);
            let one = score[low] + gains[self.sent[low][bit] as usize];
            let other = score[high] + gains[self.sent[high][bit] as usize];
            if other > one {
                ways |= 1 << to;
                *next = other;
            } else {
                *next = one;
            }
        }
        *score = next;
        ways
    }

    /// Appends the bits, some of which only come with the next pairs.
    pub fn decode(&mut self, soft: &[f32], bits: &mut Vec<u8>) {
        for &pair in soft.as_chunks::<2>().0 {
            let mut score = self.score;
            let ways = self.step(&mut score, pair);
            self.score = score;
            self.ways.push_back(ways);
            self.pairs.push_back(pair);
            if self.ways.len() >= 3 * DEPTH {
                self.trace(bits);
            }
        }
    }

    fn trace(&mut self, bits: &mut Vec<u8>) {
        let best = (0..STATES).max_by(|a, b| self.score[*a].total_cmp(&self.score[*b]));
        let mut state = best.unwrap_or(0);
        let top = self.score[state];
        self.score.iter_mut().for_each(|s| *s -= top);
        let ready = self.ways.len() - DEPTH;
        let mut found = vec![0; ready];
        for i in (0..self.ways.len()).rev() {
            if i < ready {
                found[i] = (state & 1) as u8;
            }
            let way = self.ways[i] >> state & 1;
            state = state >> 1 | (way as usize) << 5;
        }
        self.ways.drain(..ready);
        self.oldest = state;
        let mut wrong = 0;
        for (bit, pair) in found.iter().zip(self.pairs.drain(..ready)) {
            let sent = self.sent[self.oldest][*bit as usize];
            wrong += u32::from((sent & 2 > 0) != (pair[0] > 0.0));
            wrong += u32::from((sent & 1 > 0) != (pair[1] > 0.0));
            self.oldest = (self.oldest << 1 | *bit as usize) % STATES;
        }
        let part = wrong as f32 / (2 * ready) as f32;
        self.errors += (part - self.errors) * 0.1;
        bits.extend(found);
    }

    /// The same for bits whose pairs, order and signs are not known.
    pub fn search_and_decode(&mut self, soft: &[f32], bits: &mut Vec<u8>) {
        self.waiting.extend(soft);
        while self.waiting.len() >= 2 * TRY + 2 {
            let block: Vec<f32> = self.waiting[..2 * TRY + 1].to_vec();
            self.waiting.drain(..2 * TRY);
            if self.errors > 0.07 {
                self.search(&block);
            }
            let turned: Vec<f32> = (block[self.shift..].as_chunks::<2>().0.iter())
                .flat_map(|p| self.turn.right(*p))
                .collect();
            self.decode(&turned, bits);
        }
    }

    fn search(&mut self, block: &[f32]) {
        let fit = |turn: Turn, shift: usize| {
            let mut score = [0.0; STATES];
            for pair in block[shift..].as_chunks::<2>().0 {
                self.step(&mut score, turn.right(*pair));
            }
            score.into_iter().fold(f32::MIN, f32::max)
        };
        // With both signs changed the bits are only the other way around, so a half of the turns is enough.
        let turns = Turn::ALL.into_iter().filter(|t| !t.first);
        let ways = turns.flat_map(|t| [(t, 0), (t, 1)]);
        let best = ways
            .map(|w| (fit(w.0, w.1), w))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let present = fit(self.turn, self.shift);
        if let Some((fit, (turn, shift))) = best
            && fit > present * 1.03
        {
            (self.turn, self.shift) = (turn, shift);
        }
    }
}
