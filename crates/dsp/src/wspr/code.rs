// SPDX-License-Identifier: MPL-2.0

//! The error-correcting code of WSPR: 50 bits and 31 zeros go through two parity generators of 32 bits, and the 162 bits
//! that come out are spread over the whole message.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::{SYMBOLS, SYNC};

const TAPS: [u32; 2] = [0xf2d0_5351, 0xe461_3c47];
/// Bits of a message, and with the zeros that empty the generators.
const BITS: usize = 50;
const ALL: usize = 81;
/// So many paths are followed before a signal is given up.
const PATIENCE: usize = 60_000;

/// Where each bit of the code lies in the message: the places in the order of their numbers read backwards.
fn places() -> [usize; SYMBOLS] {
    let mut places = [0; SYMBOLS];
    let backwards = (0..=255u8).map(|i| usize::from(i.reverse_bits()));
    for (place, at) in places.iter_mut().zip(backwards.filter(|j| *j < SYMBOLS)) {
        *place = at;
    }
    places
}

/// The two bits that follow from the last 32 bits.
fn parities(register: u32) -> [u8; 2] {
    TAPS.map(|taps| ((register & taps).count_ones() & 1) as u8)
}

/// The 162 bits of the code for a message of 50 bits, in the order in which they are sent.
fn encode(bits: u64) -> [u8; SYMBOLS] {
    let places = places();
    let mut sent = [0; SYMBOLS];
    let mut register = 0u32;
    for i in 0..ALL {
        let bit = if i < BITS {
            (bits >> (BITS - 1 - i)) & 1
        } else {
            0
        };
        register = register << 1 | bit as u32;
        for (k, parity) in parities(register).into_iter().enumerate() {
            sent[places[2 * i + k]] = parity;
        }
    }
    sent
}

/// The tones of a message, 0 to 3: the pattern in the low bit, the code in the high one.
pub fn symbols(bits: u64) -> [u8; SYMBOLS] {
    let code = encode(bits);
    std::array::from_fn(|i| SYNC[i] + 2 * code[i])
}

/// A beginning of a message that fits what was received so far.
struct Path {
    /// How well it fits: the higher the better.
    fit: f32,
    bits: u64,
    register: u32,
    length: usize,
}

impl PartialEq for Path {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Path {}

impl PartialOrd for Path {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Path {
    fn cmp(&self, other: &Self) -> Ordering {
        self.fit.total_cmp(&other.fit)
    }
}

/// Finds the 50 bits from how likely each of the 162 received bits is a one: positive for a one, negative for a zero,
/// the further from zero the surer, as the logarithm of the odds. `None` if no message fits well.
///
/// The best beginning is always the one that is made longer by one bit. A beginning gains for every bit that fits and
/// loses much for one that does not, measured against what noise alone would give, so that a longer path is not better
/// just because it is longer.
pub fn decode(likely: &[f32; SYMBOLS]) -> Option<u64> {
    let places = places();
    let ordered: [f32; SYMBOLS] = std::array::from_fn(|i| likely[places[i]]);
    // What a bit of the code adds if it is a zero or a one.
    let gain = |l: f32, bit: u8| {
        let for_it = if bit == 1 { l } else { -l };
        0.5 - (1.0 + (-for_it).exp()).log2()
    };
    let mut open = BinaryHeap::new();
    open.push(Path {
        fit: 0.0,
        bits: 0,
        register: 0,
        length: 0,
    });
    for _ in 0..PATIENCE {
        let path = open.pop()?;
        if path.length == ALL {
            // Noise can lead to an end too, but only with a bad fit.
            return (path.fit > 0.15 * SYMBOLS as f32).then_some(path.bits);
        }
        let choices: &[u64] = if path.length < BITS { &[0, 1] } else { &[0] };
        for bit in choices {
            let register = path.register << 1 | *bit as u32;
            let [a, b] = parities(register);
            let at = 2 * path.length;
            open.push(Path {
                fit: path.fit + gain(ordered[at], a) + gain(ordered[at + 1], b),
                bits: if path.length < BITS {
                    path.bits << 1 | bit
                } else {
                    path.bits
                },
                register,
                length: path.length + 1,
            });
        }
    }
    None
}

#[cfg(test)]
pub(super) fn sent(bits: u64) -> [u8; SYMBOLS] {
    encode(bits)
}
