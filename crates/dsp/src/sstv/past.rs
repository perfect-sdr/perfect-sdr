// SPDX-License-Identifier: MPL-2.0

//! The last minutes of the signal, so that a picture can be read once more: in another mode, or moved by hand.

use std::collections::VecDeque;
use std::sync::Arc;

use num_complex::Complex32;

use super::Mode;
use super::decoder::{Picture, Reception};
use super::line::{RATE, samples};

/// Samples of a block, a tenth of a second.
const BLOCK: usize = RATE as usize / 10;
/// So many blocks are kept, ten minutes. The longest picture takes seven. It is 15 MB.
const KEPT: usize = 6_000;

/// The signal of a short time, as strong as eight bits can hold it. The tones are the picture, not the strength.
struct Block {
    scale: f32,
    signal: Vec<[i8; 2]>,
}

impl Block {
    fn new(signal: &[Complex32]) -> Self {
        let most = signal
            .iter()
            .fold(0.0f32, |m, x| m.max(x.re.abs().max(x.im.abs())));
        let scale = most / 127.0;
        let small = |x: f32| {
            if scale > 0.0 {
                (x / scale).round() as i8
            } else {
                0
            }
        };
        Self {
            scale,
            signal: signal.iter().map(|x| [small(x.re), small(x.im)]).collect(),
        }
    }
}

/// How a picture is put straight by hand.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ByHand {
    /// To the right, in points of the picture.
    pub shift: f32,
    /// How much further to the right the last row is moved than the first, in points.
    pub slant: f32,
}

/// The signal that is kept. A copy of it takes nearly no memory.
#[derive(Clone, Default)]
pub struct Past {
    /// Number of the first block since the beginning.
    first: usize,
    blocks: VecDeque<Arc<Block>>,
    /// Too short for a block.
    rest: Vec<Complex32>,
}

impl Past {
    pub(super) fn push(&mut self, signal: &[Complex32]) {
        self.rest.extend_from_slice(signal);
        let whole = self.rest.len() / BLOCK * BLOCK;
        for block in self.rest[..whole].chunks(BLOCK) {
            self.blocks.push_back(Arc::new(Block::new(block)));
        }
        self.rest.drain(..whole);
        while self.blocks.len() > KEPT {
            self.blocks.pop_front();
            self.first += 1;
        }
    }

    /// Counts the blocks that have come, to see whether there is more.
    pub fn count(&self) -> usize {
        self.first + self.blocks.len()
    }

    /// Whether this picture is still there from its beginning on.
    pub fn has(&self, picture: &Picture) -> bool {
        picture.start >= (self.first * BLOCK) as f64
            && picture.start < (self.count() * BLOCK) as f64
    }

    /// Reads a picture once more in this mode. `straight` lets the pulses in it say where its lines are, as when it was
    /// received; without it only `hand` does. `None` if the signal is gone.
    pub fn read(
        &self,
        picture: &Picture,
        mode: Mode,
        straight: bool,
        hand: ByHand,
    ) -> Option<Picture> {
        if !self.has(picture) {
            return None;
        }
        let from = picture.start as usize / BLOCK - self.first;
        // The search for the first pulse looks a little before it.
        let from = from.saturating_sub(2);
        let length = samples(mode.seconds() * 1e3) as usize / BLOCK + 8;
        let mut signal = Vec::with_capacity(length * BLOCK);
        for block in self.blocks.iter().skip(from).take(length) {
            let whole = |x: i8| f32::from(x) * block.scale;
            signal.extend((block.signal.iter()).map(|[a, b]| Complex32::new(whole(*a), whole(*b))));
        }
        let first = picture.start + samples(mode.timing().before);
        let mut reception = Reception::new(mode, first, f64::from(picture.offset));
        reception.from_start = picture.from_start || mode != picture.mode;
        reception.again(&signal, (self.first + from) * BLOCK, straight, hand)
    }
}

/// Moves the rows of a finished picture of this width by hand, for one whose signal is gone. What leaves it on one side
/// comes in on the other, as it does in the signal.
pub fn moved(pixels: &[u8], width: usize, hand: ByHand) -> Vec<u8> {
    let row = width * 3;
    if row == 0 {
        return Vec::new();
    }
    let height = pixels.len() / row;
    let mut done = Vec::with_capacity(pixels.len());
    for (y, line) in pixels.chunks_exact(row).enumerate() {
        let part = y as f32 / height.saturating_sub(1).max(1) as f32;
        let by = (hand.shift + hand.slant * part).rem_euclid(width as f32);
        let (whole, rest) = (by.floor(), by.fract());
        for x in 0..width {
            let from = (x + 2 * width - whole as usize) % width;
            let before = (from + width - 1) % width;
            for color in 0..3 {
                let [a, b] = [from, before].map(|x| f32::from(line[x * 3 + color]));
                done.push((a + (b - a) * rest).round() as u8);
            }
        }
    }
    done
}

/// Makes a picture lighter and stronger, both from -100 to 100. 0 leaves it as it is.
pub fn lit(pixels: &mut [u8], brightness: f32, contrast: f32) {
    let by = 2f32.powf(contrast.clamp(-100.0, 100.0) / 50.0);
    let more = brightness.clamp(-100.0, 100.0) * 1.275;
    let table: [u8; 256] = std::array::from_fn(|i| {
        let value = (i as f32 - 127.5) * by + 127.5 + more;
        value.round().clamp(0.0, 255.0) as u8
    });
    pixels.iter_mut().for_each(|p| *p = table[usize::from(*p)]);
}

#[cfg(test)]
mod tests {
    use super::super::Decoder;
    use super::super::test_signal::{noise, picture, sound};
    use super::*;

    fn received(mode: Mode, clock: f64, seconds: f32) -> (Decoder, Vec<Picture>, Vec<u8>) {
        let sent = picture(mode);
        let mut heard = vec![0.0; 48_000];
        heard.extend(sound(mode, &sent, clock, 30.0));
        heard.extend(vec![0.0; (48_000.0 * seconds) as usize]);
        let level = 0.35 * 0.01;
        for (x, n) in heard.iter_mut().zip(noise(usize::MAX, level)) {
            *x += n;
        }
        let mut decoder = Decoder::new();
        let got = heard
            .chunks(4_800)
            .flat_map(|p| decoder.process(p))
            .collect();
        (decoder, got, sent)
    }

    fn difference(a: &[u8], b: &[u8]) -> f32 {
        let sum: u64 = a
            .iter()
            .zip(b)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        sum as f32 / a.len() as f32
    }

    #[test]
    fn a_picture_is_read_again_long_after_it() {
        let (decoder, got, sent) = received(Mode::Martin2, 1e-3, 90.0);
        let past = decoder.past();
        assert!(past.has(&got[0]));
        let again = past
            .read(&got[0], Mode::Martin2, true, ByHand::default())
            .unwrap();
        assert_eq!((again.rows, again.finished), (256, true));
        assert!(difference(&again.pixels, &sent) < 6.0);
        // In a wrong mode it is another picture, but there is one.
        let other = past
            .read(&got[0], Mode::Scottie2, true, ByHand::default())
            .unwrap();
        assert_eq!(other.mode, Mode::Scottie2);
        assert!(other.rows > 200);
    }

    #[test]
    fn a_crooked_picture_is_put_straight_by_hand() {
        let mode = Mode::Martin2;
        let clock = 1e-4;
        let (decoder, got, sent) = received(mode, clock, 5.0);
        let past = decoder.past();
        let crooked = past.read(&got[0], mode, false, ByHand::default()).unwrap();
        assert!(difference(&crooked.pixels, &sent) > 6.0);
        // Each line comes a little earlier, so the picture leans to the left.
        let timing = mode.timing();
        let points = clock * timing.line / timing.point() * timing.lines() as f64;
        let hand = ByHand {
            shift: 0.0,
            slant: points as f32,
        };
        let straight = past.read(&got[0], mode, false, hand).unwrap();
        let left = difference(&straight.pixels, &sent);
        assert!(left < 6.0, "{left}");
        // The same without the signal, except for what runs over the edge.
        let straight = moved(&crooked.pixels, 320, hand);
        let left = difference(&straight, &sent);
        assert!(left < 12.0, "{left}");
    }

    #[test]
    fn rows_move_around_the_edge() {
        let line: Vec<u8> = (0..4u8).flat_map(|x| [x * 10; 3]).collect();
        let two = [line.clone(), line].concat();
        let hand = ByHand {
            shift: 1.0,
            slant: -2.0,
        };
        let firsts = |p: &[u8]| p.chunks(3).map(|c| c[0]).collect::<Vec<_>>();
        assert_eq!(
            firsts(&moved(&two, 4, hand)),
            [30, 0, 10, 20, 10, 20, 30, 0]
        );
        let half = ByHand {
            shift: 0.5,
            slant: 0.0,
        };
        assert_eq!(firsts(&moved(&two[..12], 4, half)), [15, 5, 15, 25]);
        assert!(moved(&[], 0, half).is_empty());
    }

    #[test]
    fn light_and_contrast() {
        let mut gray = [0, 64, 128, 255];
        lit(&mut gray, 0.0, 0.0);
        assert_eq!(gray, [0, 64, 128, 255]);
        lit(&mut gray, 20.0, 0.0);
        assert_eq!(gray, [26, 90, 154, 255]);
        let mut gray = [100, 160];
        lit(&mut gray, 0.0, 50.0);
        assert_eq!(gray, [73, 193]);
    }

    #[test]
    fn only_the_last_minutes_are_kept() {
        let mut past = Past::default();
        let second = vec![Complex32::new(0.1, -0.2); 12_000];
        for _ in 0..700 {
            past.push(&second);
        }
        assert_eq!(
            (past.blocks.len(), past.first, past.count()),
            (6_000, 1_000, 7_000)
        );
    }
}
