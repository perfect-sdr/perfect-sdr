// SPDX-License-Identifier: MPL-2.0

//! The Reed-Solomon code (255, 223) of CCSDS 131.0-B, in the usual representation of the numbers and not the dual one.

use std::sync::LazyLock;

pub(super) const WHOLE: usize = 255;
pub(super) const CHECKS: usize = 32;
/// x^8 + x^7 + x^2 + x + 1.
const FIELD: u16 = 0x187;
/// The roots of the generator are the powers of the eleventh power, beginning with this one.
const FIRST: usize = 112;
const APART: usize = 11;

struct Field {
    power: [u8; 510],
    log: [u8; 256],
}

static FIELDS: LazyLock<Field> = LazyLock::new(|| {
    let mut field = Field {
        power: [0; 510],
        log: [0; 256],
    };
    let mut x = 1u16;
    for i in 0..255 {
        (field.power[i], field.power[i + 255]) = (x as u8, x as u8);
        field.log[x as usize] = i as u8;
        x <<= 1;
        if x > 255 {
            x ^= FIELD;
        }
    }
    field
});

impl Field {
    fn times(&self, a: u8, b: u8) -> u8 {
        match (a, b) {
            (0, _) | (_, 0) => 0,
            _ => self.power[self.log[a as usize] as usize + self.log[b as usize] as usize],
        }
    }

    fn inverse(&self, a: u8) -> u8 {
        self.power[255 - self.log[a as usize] as usize]
    }

    /// This power of the first element.
    fn to(&self, exponent: usize) -> u8 {
        self.power[exponent % 255]
    }

    /// The value of a polynomial, the constant part first.
    fn value(&self, polynomial: &[u8], x: u8) -> u8 {
        polynomial
            .iter()
            .rev()
            .fold(0, |sum, c| self.times(sum, x) ^ c)
    }
}

/// The checks that belong behind these bytes.
pub(super) fn checks(data: &[u8]) -> [u8; CHECKS] {
    let f = &*FIELDS;
    // The highest power first, without the leading one.
    let mut generator = vec![1u8];
    for i in 0..CHECKS {
        let root = f.to(APART * (FIRST + i));
        let mut next = generator.clone();
        next.push(0);
        for (to, c) in next[1..].iter_mut().zip(&generator) {
            *to ^= f.times(*c, root);
        }
        generator = next;
    }
    let mut rest = [0; CHECKS];
    for byte in data {
        let lead = byte ^ rest[0];
        rest.rotate_left(1);
        rest[CHECKS - 1] = 0;
        for (to, c) in rest.iter_mut().zip(&generator[1..]) {
            *to ^= f.times(lead, *c);
        }
    }
    rest
}

/// Repairs up to 16 wrong bytes and tells how many there were, or nothing if there were more.
pub(super) fn repair(word: &mut [u8; WHOLE]) -> Option<usize> {
    let f = &*FIELDS;
    let syndromes: [u8; CHECKS] = std::array::from_fn(|i| {
        let root = f.to(APART * (FIRST + i));
        word.iter().fold(0, |sum, c| f.times(sum, root) ^ c)
    });
    if syndromes == [0; CHECKS] {
        return Some(0);
    }
    // Berlekamp and Massey: the polynomial whose roots tell where the faults are.
    let (mut places, mut old) = (vec![1u8], vec![1u8]);
    let (mut count, mut since, mut before) = (0, 1, 1u8);
    for i in 0..CHECKS {
        let wrong = (1..=count.min(places.len() - 1)).fold(syndromes[i], |sum, j| {
            sum ^ f.times(places[j], syndromes[i - j])
        });
        if wrong == 0 {
            since += 1;
            continue;
        }
        let factor = f.times(wrong, f.inverse(before));
        let last = places.clone();
        places.resize(places.len().max(old.len() + since), 0);
        for (j, c) in old.iter().enumerate() {
            places[j + since] ^= f.times(factor, *c);
        }
        if 2 * count <= i {
            (count, old, before, since) = (i + 1 - count, last, wrong, 1);
        } else {
            since += 1;
        }
    }
    if count > CHECKS / 2 {
        return None;
    }
    let mut amounts = vec![0u8; CHECKS];
    for (i, to) in amounts.iter_mut().enumerate() {
        for (j, c) in places.iter().enumerate().take(i + 1) {
            *to ^= f.times(*c, syndromes[i - j]);
        }
    }
    let slope: Vec<u8> = (places.iter().enumerate().skip(1))
        .map(|(i, c)| if i % 2 == 1 { *c } else { 0 })
        .collect();
    let mut found = 0;
    for (place, byte) in word.iter_mut().enumerate() {
        // Each place stands for a power of the eleventh power.
        let exponent = APART * (WHOLE - 1 - place) % 255;
        let inverse = f.to(255 - exponent);
        if f.value(&places, inverse) != 0 {
            continue;
        }
        let below = f.value(&slope, inverse);
        if below == 0 {
            return None;
        }
        // The first root is not the first power, which leaves a factor.
        let factor = f.to(exponent * (255 - (FIRST - 1)) % 255);
        let amount = f.times(f.value(&amounts, inverse), f.inverse(below));
        *byte ^= f.times(amount, factor);
        found += 1;
    }
    (found == count).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_sixteen_bytes_and_no_more() {
        let mut word = [0; WHOLE];
        for (i, byte) in word[..223].iter_mut().enumerate() {
            *byte = (i * 37 + 11) as u8;
        }
        let checks = checks(&word[..223]);
        word[223..].copy_from_slice(&checks);
        assert_eq!(repair(&mut word.clone()), Some(0));
        for count in [1, 2, 7, 16] {
            let mut broken = word;
            for i in 0..count {
                broken[(i * 53 + 5) % WHOLE] ^= (i * 29 + 1) as u8;
            }
            assert_eq!(repair(&mut broken), Some(count));
            assert_eq!(broken, word);
        }
        let mut broken = word;
        for i in 0..20 {
            broken[i * 12] ^= 0x55;
        }
        assert_eq!(repair(&mut broken), None);
    }
}
