// SPDX-License-Identifier: MPL-2.0

//! Squares of 8 by 8 pixels as in a gray JPEG picture (ITU T.81), with the usual tables of its annex K.

use std::sync::LazyLock;

pub(super) const SIDE: usize = 8;
pub(super) const PIXELS: usize = SIDE * SIDE;

/// Table K.1, row by row.
const STEPS: [u8; PIXELS] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

/// The order in which the values are sent.
const ORDER: [u8; PIXELS] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Tables K.3 and K.5: how many codes there are of each length, and what they stand for.
const DC_COUNTS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
const DC_VALUES: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const AC_COUNTS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d];
const AC_VALUES: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
    0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
    0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

struct Codes {
    /// For each length: the first code, how many there are, and where their values begin.
    lengths: [(u32, u32, usize); 16],
    values: &'static [u8],
    /// Code and length of each value.
    by_value: [(u16, u8); 256],
}

impl Codes {
    fn new(counts: &[u8; 16], values: &'static [u8]) -> Self {
        let mut codes = Self {
            lengths: [(0, 0, 0); 16],
            values,
            by_value: [(0, 0); 256],
        };
        let (mut code, mut from) = (0u32, 0);
        for (i, count) in counts.iter().enumerate() {
            codes.lengths[i] = (code, u32::from(*count), from);
            for value in &values[from..from + *count as usize] {
                codes.by_value[*value as usize] = (code as u16, i as u8 + 1);
                code += 1;
            }
            from += *count as usize;
            code <<= 1;
        }
        codes
    }
}

static DC: LazyLock<Codes> = LazyLock::new(|| Codes::new(&DC_COUNTS, &DC_VALUES));
static AC: LazyLock<Codes> = LazyLock::new(|| Codes::new(&AC_COUNTS, &AC_VALUES));

/// Cosines of the transform: for each place and each wave.
static WAVES: LazyLock<[[f32; SIDE]; SIDE]> = LazyLock::new(|| {
    std::array::from_fn(|x| {
        std::array::from_fn(|u| {
            let size = if u == 0 { 0.125f32.sqrt() } else { 0.5 };
            size * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos()
        })
    })
});

/// The size of the steps for this quality, from the most important one to the least.
fn steps(quality: u8) -> [f32; PIXELS] {
    let quality = f32::from(quality);
    let part = match quality {
        q if q < 50.0 => 50.0 / q.max(1.0),
        q => 2.0 - q / 50.0,
    };
    ORDER.map(|place| (f32::from(STEPS[place as usize]) * part).round().max(1.0))
}

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let byte = *self.bytes.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(u32::from(bit))
    }

    fn code(&mut self, codes: &Codes) -> Option<u8> {
        let mut code = 0;
        for (first, count, from) in codes.lengths {
            code = code << 1 | self.bit()?;
            if code >= first && code - first < count {
                return Some(codes.values[from + (code - first) as usize]);
            }
        }
        None
    }

    /// A number of so many bits. Those that begin with 0 are below zero.
    fn number(&mut self, size: u8) -> Option<i32> {
        let mut number = 0;
        for _ in 0..size {
            number = number << 1 | self.bit()? as i32;
        }
        let is_negative = size > 0 && number < 1 << (size - 1);
        Some(if is_negative {
            number + 1 - (1 << size)
        } else {
            number
        })
    }
}

/// Unpacks up to `count` squares that lie beside each other. There are fewer if something is broken.
pub(super) fn unpack(bytes: &[u8], quality: u8, count: usize) -> Vec<[u8; PIXELS]> {
    let mut bits = Bits { bytes, at: 0 };
    let steps = steps(quality);
    let mut mean = 0;
    (0..count)
        .map_while(|_| square(&mut bits, &steps, &mut mean))
        .collect()
}

fn square(bits: &mut Bits, steps: &[f32; PIXELS], mean: &mut i32) -> Option<[u8; PIXELS]> {
    let size = bits.code(&DC)?;
    *mean += bits.number(size)?;
    let mut waves = [0.0; PIXELS];
    waves[0] = *mean as f32 * steps[0];
    let mut place = 1;
    while place < PIXELS {
        let code = bits.code(&AC)?;
        let (zeros, size) = (code >> 4, code & 15);
        match (zeros, size) {
            (0, 0) => break,
            (15, 0) => {
                place += 16;
                continue;
            }
            _ => {}
        }
        place += zeros as usize;
        let value = bits.number(size)? as f32;
        *waves.get_mut(ORDER[..].get(place).copied()? as usize)? = value * steps[place];
        place += 1;
    }
    // First the rows, then the columns.
    let mut half = [0.0; PIXELS];
    for y in 0..SIDE {
        for x in 0..SIDE {
            half[y * SIDE + x] = (0..SIDE).map(|u| waves[y * SIDE + u] * WAVES[x][u]).sum();
        }
    }
    Some(std::array::from_fn(|i| {
        let (y, x) = (i / SIDE, i % SIDE);
        let value: f32 = (0..SIDE).map(|v| half[v * SIDE + x] * WAVES[y][v]).sum();
        (value + 128.0).round().clamp(0.0, 255.0) as u8
    }))
}

/// Packs squares as a satellite does.
pub(super) fn pack(squares: &[[u8; PIXELS]], quality: u8) -> Vec<u8> {
    let steps = steps(quality);
    let (mut bytes, mut open, mut length) = (Vec::new(), 0u64, 0);
    let mut put = |value: u32, size: u8| {
        open = open << size | u64::from(value);
        length += size;
        while length >= 8 {
            length -= 8;
            bytes.push((open >> length) as u8);
        }
    };
    let split = |value: i32| {
        let size = (32 - value.unsigned_abs().leading_zeros()) as u8;
        let bits = if value < 0 {
            value - 1 + (1 << size)
        } else {
            value
        };
        (size, bits as u32)
    };
    let mut mean = 0;
    for square in squares {
        let values: [i32; PIXELS] = std::array::from_fn(|i| {
            let (v, u) = (ORDER[i] as usize / SIDE, ORDER[i] as usize % SIDE);
            let sum: f32 = (square.iter().enumerate())
                .map(|(j, p)| (f32::from(*p) - 128.0) * WAVES[j / SIDE][v] * WAVES[j % SIDE][u])
                .sum();
            (sum / steps[i]).round() as i32
        });
        let (size, bits) = split(values[0] - mean);
        mean = values[0];
        let (code, length) = DC.by_value[size as usize];
        put(u32::from(code), length);
        put(bits, size);
        let mut zeros = 0;
        for value in &values[1..] {
            if *value == 0 {
                zeros += 1;
                continue;
            }
            while zeros > 15 {
                let (code, length) = AC.by_value[0xf0];
                put(u32::from(code), length);
                zeros -= 16;
            }
            let (size, bits) = split(*value);
            let (code, length) = AC.by_value[(zeros << 4 | size) as usize];
            put(u32::from(code), length);
            put(bits, size);
            zeros = 0;
        }
        if zeros > 0 {
            let (code, length) = AC.by_value[0];
            put(u32::from(code), length);
        }
    }
    put(0x7f, 7);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_squares_come_back() {
        let squares: Vec<[u8; PIXELS]> = (0..14)
            .map(|n| std::array::from_fn(|i| (n * 12 + (i % 8) * 9 + (i / 8) * 5) as u8))
            .collect();
        for (quality, off) in [(90, 6), (60, 14), (25, 24)] {
            let back = unpack(&pack(&squares, quality), quality, 14);
            assert_eq!(back.len(), 14);
            for (a, b) in squares.iter().flatten().zip(back.iter().flatten()) {
                assert!(a.abs_diff(*b) <= off, "{a} {b} at {quality}");
            }
        }
        // What is cut off is not made up.
        let packed = pack(&squares, 90);
        assert!(unpack(&packed[..packed.len() / 2], 90, 14).len() < 10);
    }

    #[test]
    fn the_steps_are_those_of_the_standard() {
        assert_eq!(steps(50)[..6], [16.0, 11.0, 12.0, 14.0, 12.0, 10.0]);
        assert_eq!(steps(100)[63], 1.0);
        assert_eq!(steps(25)[0], 32.0);
    }
}
