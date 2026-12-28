// SPDX-License-Identifier: MPL-2.0

//! Finds the frames in the bits, takes the randomizer away and repairs them.

use std::sync::LazyLock;

use super::solomon::{self, CHECKS, WHOLE};

/// The bits before every frame.
pub(super) const MARK: u32 = 0x1acf_fc1d;
/// So many codewords share a frame, byte by byte.
pub(super) const SHARES: usize = 4;
/// Bytes behind the mark, and those of them that are not checks.
pub(super) const CODED: usize = SHARES * WHOLE;
pub(super) const DATA: usize = SHARES * (WHOLE - CHECKS);

/// Wrong bits in a mark that begins a frame, and in one that is expected there.
const NEW: u32 = 2;
const EXPECTED: u32 = 10;
/// Frames in a row that may be broken before the mark is looked for again.
const PATIENCE: u32 = 6;

/// What is mixed into the frames so that they look like noise.
pub(super) static NOISE: LazyLock<[u8; WHOLE]> = LazyLock::new(|| {
    let mut register = 0xffu8;
    std::array::from_fn(|_| {
        let mut byte = 0;
        for _ in 0..8 {
            byte = byte << 1 | register >> 7;
            // x^8 + x^7 + x^5 + x^3 + 1.
            let next = (register >> 7 ^ register >> 4 ^ register >> 2 ^ register) & 1;
            register = register << 1 | next;
        }
        byte
    })
});

/// Follows the frames in one way to read the bits.
#[derive(Default)]
struct Track {
    register: u32,
    seen: u64,
    /// The bytes of the frame so far, while there is one, and bits of the next byte.
    frame: Option<Vec<u8>>,
    bits: u32,
    /// Whether the next bits should be a mark, and how many of them came.
    expected: Option<u32>,
    broken: u32,
}

impl Track {
    /// Takes a bit and returns a complete frame, still with its noise.
    fn bit(&mut self, bit: u8) -> Option<Vec<u8>> {
        self.register = self.register << 1 | u32::from(bit);
        self.seen += 1;
        if let Some(frame) = &mut self.frame {
            self.bits += 1;
            if self.bits == 8 {
                self.bits = 0;
                frame.push(self.register as u8);
            }
            if frame.len() == CODED {
                self.expected = Some(0);
                return self.frame.take();
            }
            return None;
        }
        let wrong = (self.register ^ MARK).count_ones();
        let begins = match &mut self.expected {
            Some(count) => {
                *count += 1;
                if *count < 32 {
                    return None;
                }
                self.expected = None;
                wrong <= EXPECTED
            }
            None => self.seen >= 32 && wrong <= NEW,
        };
        if begins {
            self.frame = Some(Vec::with_capacity(CODED));
            self.bits = 0;
        }
        None
    }

    /// Whether the frame was all right decides if the next one is believed to follow.
    fn judge(&mut self, is_good: bool) {
        self.broken = if is_good { 0 } else { self.broken + 1 };
        if self.broken > PATIENCE {
            (self.expected, self.broken) = (None, 0);
        }
    }
}

pub(super) struct Framer {
    /// The bits as they are and the changes between them, each also the other way around.
    tracks: [Track; 4],
    last: u8,
    /// The track of the last good frame.
    liked: Option<usize>,
    pub good: u64,
    pub bad: u64,
}

impl Framer {
    pub fn new() -> Self {
        Self {
            tracks: Default::default(),
            last: 0,
            liked: None,
            good: 0,
            bad: 0,
        }
    }

    /// The frames without their checks.
    pub fn process(&mut self, bits: &[u8]) -> Vec<Vec<u8>> {
        let mut found = Vec::new();
        for bit in bits {
            let change = bit ^ self.last;
            self.last = *bit;
            for (which, bit) in [*bit, bit ^ 1, change, change ^ 1].into_iter().enumerate() {
                let Some(frame) = self.tracks[which].bit(bit) else {
                    continue;
                };
                let data = repaired(frame);
                self.tracks[which].judge(data.is_some());
                match data {
                    Some(data) => {
                        self.good += 1;
                        self.liked = Some(which);
                        found.push(data);
                    }
                    // On the other tracks a mark is only there by chance.
                    None if self.liked == Some(which) => self.bad += 1,
                    None => {}
                }
            }
        }
        found
    }
}

fn repaired(mut frame: Vec<u8>) -> Option<Vec<u8>> {
    for (i, byte) in frame.iter_mut().enumerate() {
        *byte ^= NOISE[i % WHOLE];
    }
    for share in 0..SHARES {
        let mut word: [u8; WHOLE] = std::array::from_fn(|i| frame[i * SHARES + share]);
        solomon::repair(&mut word)?;
        for (i, byte) in word.into_iter().enumerate() {
            frame[i * SHARES + share] = byte;
        }
    }
    frame.truncate(DATA);
    // Nothing at all is a codeword too, but not a frame.
    frame.iter().any(|b| *b != 0).then_some(frame)
}
