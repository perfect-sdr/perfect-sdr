// SPDX-License-Identifier: MPL-2.0

//! The checksum and the error-correcting code, a low-density parity-check code of 174 bits for 91.

use std::sync::LazyLock;

use super::message::BITS;
use super::tables::{CHECKS, GENERATOR};

/// Bits of a code word, of the message with its checksum in it, and of the checksum.
pub const LENGTH: usize = 174;
const INSIDE: usize = 91;
const SUM: u32 = 14;
const PARITIES: usize = LENGTH - INSIDE;
const POLYNOMIAL: u128 = 0x6757;

/// The most rounds in which bits and checks correct each other.
const ROUNDS: usize = 30;
/// So many bits of the most certain ones are tried the other way round, alone and in pairs.
const PAIRS: usize = 60;

/// A row of bits, the first in the lowest place.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Word([u64; 3]);

impl Word {
    pub fn get(&self, i: usize) -> bool {
        self.0[i / 64] >> (i % 64) & 1 == 1
    }

    fn set(&mut self, i: usize) {
        self.0[i / 64] |= 1 << (i % 64);
    }

    fn add(&mut self, other: &Self) {
        self.0.iter_mut().zip(other.0).for_each(|(a, b)| *a ^= b);
    }

    fn ones(&self) -> impl Iterator<Item = usize> {
        self.0.into_iter().enumerate().flat_map(|(i, mut part)| {
            std::iter::from_fn(move || {
                let next = (part != 0).then(|| part.trailing_zeros() as usize)?;
                part &= part - 1;
                Some(i * 64 + next)
            })
        })
    }

    /// The message with its checksum, the first bit in the highest place.
    fn inside(&self) -> u128 {
        (0..INSIDE).fold(0, |bits, i| bits << 1 | u128::from(self.get(i)))
    }

    /// The message, if the checksum is right.
    fn message(&self) -> Option<u128> {
        let inside = self.inside();
        let message = inside >> SUM;
        (message != 0 && checksum(message) == inside & ((1 << SUM) - 1)).then_some(message)
    }
}

/// The remainder of the message, made 5 bits longer, by the polynomial.
fn checksum(message: u128) -> u128 {
    let mut rest = message << (5 + SUM);
    for place in (SUM..BITS + 5 + SUM).rev() {
        if rest >> place & 1 == 1 {
            rest ^= POLYNOMIAL << (place - SUM);
        }
    }
    rest
}

/// The bits that are sent for a message.
pub fn encode(message: u128) -> Word {
    spread(message << SUM | checksum(message))
}

fn spread(inside: u128) -> Word {
    let mut word = Word::default();
    for i in 0..INSIDE {
        if inside >> (INSIDE - 1 - i) & 1 == 1 {
            word.set(i);
        }
    }
    for (i, row) in GENERATOR.iter().enumerate() {
        if (inside & row).count_ones() % 2 == 1 {
            word.set(INSIDE + i);
        }
    }
    word
}

/// The bits that belong to each check.
static MEMBERS: LazyLock<Vec<Vec<usize>>> = LazyLock::new(|| {
    let mut members = vec![Vec::new(); PARITIES];
    for (bit, checks) in CHECKS.iter().enumerate() {
        checks.iter().for_each(|c| members[*c as usize].push(bit));
    }
    members
});

/// What each bit of the message with its checksum adds to the code word.
static ROWS: LazyLock<Vec<Word>> =
    LazyLock::new(|| (0..INSIDE).map(|i| spread(1 << (INSIDE - 1 - i))).collect());

/// A message, and how much was against it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub message: u128,
    pub word: Word,
    /// Certainty of the bits that were received the other way round, as part of that of all.
    pub doubt: f32,
    /// How many bits were received the other way round, however certain they were.
    pub wrong: usize,
    /// Whether it comes from [`guess`], which always finds something.
    pub guessed: bool,
}

impl Found {
    fn new(word: Word, bits: &[f32; LENGTH]) -> Option<Self> {
        let message = word.message()?;
        let all: f32 = bits.iter().map(|b| b.abs()).sum();
        let doubt = against(&word, bits) / all.max(f32::MIN_POSITIVE);
        let is_wrong = |(i, b): &(usize, &f32)| (**b > 0.0) != word.get(*i);
        let wrong = bits.iter().enumerate().filter(is_wrong).count();
        Some(Self {
            message,
            word,
            doubt,
            wrong,
            guessed: false,
        })
    }
}

/// Certainty of the bits that differ from this code word.
fn against(word: &Word, bits: &[f32; LENGTH]) -> f32 {
    let differs = |(i, b): &(usize, &f32)| (**b > 0.0) != word.get(*i);
    let all = bits.iter().enumerate().filter(differs);
    all.map(|(_, b)| b.abs()).sum()
}

/// Finds the message by letting bits and checks correct each other. A bit is likely 1 if its value is above zero, and its
/// size is the logarithm of how much likelier that is.
pub fn correct(bits: &[f32; LENGTH]) -> Option<Found> {
    // What each check says about each of its bits.
    let mut said = [[0_f32; 3]; LENGTH];
    let mut best = usize::MAX;
    let mut stuck = 0;
    for _ in 0..ROUNDS {
        let mut sums = *bits;
        for (sum, said) in sums.iter_mut().zip(&said) {
            *sum += said.iter().sum::<f32>();
        }
        let mut word = Word::default();
        for i in (0..LENGTH).filter(|i| sums[*i] > 0.0) {
            word.set(i);
        }
        let is_odd =
            |members: &&Vec<usize>| members.iter().filter(|bit| word.get(**bit)).count() % 2 == 1;
        let wrong = MEMBERS.iter().filter(is_odd).count();
        if wrong == 0 {
            return Found::new(word, bits);
        }
        // Noise does not get better.
        if wrong < best {
            (best, stuck) = (wrong, 0);
        } else {
            stuck += 1;
            if stuck > 8 && wrong > 12 {
                return None;
            }
        }
        for (check, members) in MEMBERS.iter().enumerate() {
            let place = |bit: usize| {
                let all = CHECKS[bit].iter().position(|c| *c as usize == check);
                all.expect("both lists say the same")
            };
            let mut halves = [0_f32; 8];
            for (half, bit) in halves.iter_mut().zip(members) {
                *half = ((sums[*bit] - said[*bit][place(*bit)]) / -2.0).tanh();
            }
            for (i, bit) in members.iter().enumerate() {
                let others = (0..members.len()).filter(|k| *k != i);
                let product: f32 = others.map(|k| halves[k]).product();
                said[*bit][place(*bit)] = -2.0 * product.clamp(-0.999_999, 0.999_999).atanh();
            }
        }
    }
    None
}

/// Finds the likeliest message from the bits that are the most certain ones. Slower than [`correct`], and it finds more. It
/// always finds something, so the checksum is all that speaks against noise.
pub fn guess(bits: &[f32; LENGTH]) -> Option<Found> {
    let mut order: Vec<usize> = (0..LENGTH).collect();
    order.sort_by(|a, b| bits[*b].abs().total_cmp(&bits[*a].abs()));
    // The code in a form in which the most certain bits that do not depend on each other are the message.
    let mut rows = ROWS.clone();
    let mut basis = Vec::with_capacity(INSIDE);
    for bit in order {
        let done = basis.len();
        if done == INSIDE {
            break;
        }
        let Some(found) = (done..INSIDE).find(|r| rows[*r].get(bit)) else {
            continue;
        };
        rows.swap(done, found);
        let row = rows[done];
        for (r, other) in rows.iter_mut().enumerate() {
            if r != done && other.get(bit) {
                other.add(&row);
            }
        }
        basis.push(bit);
    }
    let mut word = Word::default();
    for (row, bit) in rows.iter().zip(&basis) {
        if bits[*bit] > 0.0 {
            word.add(row);
        }
    }
    // Positive where the word agrees with what was received.
    let mut agrees = [0_f32; LENGTH];
    for (i, agree) in agrees.iter_mut().enumerate() {
        *agree = if word.get(i) { bits[i] } else { -bits[i] };
    }
    let cost = |row: &Word| row.ones().map(|i| agrees[i]).sum::<f32>();
    let single: Vec<f32> = rows.iter().map(cost).collect();
    let mut best = (0.0, None);
    for (i, change) in single.iter().enumerate() {
        if *change < best.0 {
            best = (*change, Some((i, None)));
        }
    }
    // The least certain ones of the basis are its last.
    for i in INSIDE - PAIRS..INSIDE {
        for k in i + 1..INSIDE {
            let both = Word(std::array::from_fn(|p| rows[i].0[p] & rows[k].0[p]));
            // Where both change a bit it stays as it is.
            let change = single[i] + single[k] - 2.0 * cost(&both);
            if change < best.0 {
                best = (change, Some((i, Some(k))));
            }
        }
    }
    if let Some((i, other)) = best.1 {
        word.add(&rows[i]);
        if let Some(k) = other {
            word.add(&rows[k]);
        }
    }
    let found = Found::new(word, bits)?;
    Some(Found {
        guessed: true,
        ..found
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ft8::tests::Noise;

    /// The code word as it is received with noise of this strength.
    fn received(word: &Word, strength: f32, noise: &mut Noise) -> [f32; LENGTH] {
        std::array::from_fn(|i| {
            let sent = if word.get(i) { 1.0 } else { -1.0 };
            (sent + noise.next() * strength) * 2.0 / strength.powi(2).max(0.1)
        })
    }

    #[test]
    fn every_check_holds_in_every_word() {
        for row in ROWS.iter() {
            for members in MEMBERS.iter() {
                assert_eq!(members.iter().filter(|bit| row.get(**bit)).count() % 2, 0);
            }
        }
        assert!(MEMBERS.iter().all(|m| (6..=7).contains(&m.len())));
    }

    #[test]
    fn words_come_back() {
        let mut noise = Noise::new(1);
        for message in [1, 0x1234_5678_9abc_def0_1234, (1 << BITS) - 1] {
            let word = encode(message);
            for strength in [0.01, 0.5] {
                let bits = received(&word, strength, &mut noise);
                let found = correct(&bits).unwrap();
                assert_eq!((found.message, found.word), (message, word));
                assert_eq!(guess(&bits).unwrap().message, message);
            }
        }
    }

    #[test]
    fn guessing_finds_more_than_correcting() {
        let mut noise = Noise::new(2);
        let word = encode(0x0123_4567_89ab_cdef_0123);
        let mut counts = [0; 2];
        for _ in 0..100 {
            let bits = received(&word, 0.85, &mut noise);
            let right = |found: Option<Found>| found.is_some_and(|f| f.word == word);
            counts[0] += usize::from(right(correct(&bits)));
            counts[1] += usize::from(right(guess(&bits)));
        }
        assert!(counts[0] > 20 && counts[1] > counts[0], "{counts:?}");
    }

    #[test]
    fn noise_is_not_a_message() {
        let mut noise = Noise::new(3);
        let nothing = Word::default();
        for _ in 0..300 {
            let bits = received(&nothing, 20.0, &mut noise);
            assert_eq!(correct(&bits), None);
        }
        assert_eq!(correct(&[0.0; LENGTH]), None);
        assert_eq!(correct(&[-1.0; LENGTH]), None);
    }
}
