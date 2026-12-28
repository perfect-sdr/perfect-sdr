// SPDX-License-Identifier: MPL-2.0

//! The picture of the band. It is made once for all visitors, with far more detail than a screen can show. Everybody gets
//! the piece they look at, as wide as their screen, so that a listener can look at a single voice while another one sees the
//! whole band.
//!
//! Levels go out in steps of [`STEP`]. Neighbours are mostly alike, so only the differences are written, small ones with
//! few bits (Rice code). Unlike sound codes that do not follow a jump at once, this keeps thin lines thin.

use std::time::{Duration, Instant};

use perfect_sdr_remote::View;

use super::ranges::Ranges;

/// Time between two rows.
const PAUSE: Duration = Duration::from_millis(120);
/// Distance of two levels in dB, and the lowest one.
const STEP: f32 = 1.5;
const LOWEST: f32 = -170.0;
/// Level of what is not open to visitors.
const CLOSED: f32 = f32::NEG_INFINITY;
/// Most values in a row for one visitor.
pub const WIDEST: usize = 2048;
/// At the beginning of a message with a row. Sound has 1.
pub const ROW: u8 = 2;

/// How much detail the radio has to make, so that Morse code can be told apart.
pub fn bins(sample_rate: u32) -> usize {
    let fine = f64::from(sample_rate) / 40.0;
    (fine as usize)
        .clamp(256, 65_536)
        .next_power_of_two()
        .min(65_536)
}

/// The band at one moment, in dB.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Lower edge in Hz.
    pub low: f64,
    /// Width of a level in Hz.
    pub step: f64,
    pub levels: Vec<f32>,
}

impl Row {
    pub fn high(&self) -> f64 {
        self.low + self.step * self.levels.len() as f64
    }

    fn of(view: &View) -> Self {
        let rate = f64::from(view.sample_rate);
        Self {
            low: view.center - rate / 2.0,
            step: rate / view.levels.len().max(1) as f64,
            levels: view.levels.clone(),
        }
    }

    /// Leaves only so many Hz in the middle.
    pub fn narrow(&mut self, width: f64) {
        let count = self.levels.len();
        let away = ((count as f64 - width / self.step) / 2.0).max(0.0) as usize;
        if away > 0 && away * 2 < count {
            self.levels.truncate(count - away);
            self.levels.drain(..away);
            self.low += self.step * away as f64;
        }
    }

    fn fits(&self, view: &View) -> bool {
        let rate = f64::from(view.sample_rate);
        self.levels.len() == view.levels.len()
            && self.low == view.center - rate / 2.0
            && self.step == rate / view.levels.len() as f64
    }
}

/// Puts the pictures of the radio together to rows.
pub struct Picture {
    open: Ranges,
    sum: Option<Row>,
    count: f32,
    begun: Instant,
}

impl Picture {
    pub fn new(open: Ranges) -> Self {
        Self {
            open,
            sum: None,
            count: 0.0,
            begun: Instant::now(),
        }
    }

    pub fn add(&mut self, view: &View) -> Option<Row> {
        if view.levels.is_empty() {
            return None;
        }
        match self.sum.as_mut().filter(|sum| sum.fits(view)) {
            Some(sum) => {
                for (sum, level) in sum.levels.iter_mut().zip(&view.levels) {
                    *sum += level;
                }
                self.count += 1.0;
            }
            None => {
                self.sum = Some(Row::of(view));
                self.count = 1.0;
                self.begun = Instant::now();
            }
        }
        if self.begun.elapsed() < PAUSE {
            return None;
        }
        // Keeps to the time, whatever the pace of the radio is.
        self.begun = Instant::now();
        let mut row = self.sum.take()?;
        for level in &mut row.levels {
            *level /= self.count;
        }
        self.close(&mut row);
        Some(row)
    }

    /// Takes out what visitors may not see.
    fn close(&self, row: &mut Row) {
        let count = row.levels.len();
        let mut from = 0;
        for (low, high) in self.open.within(row.low, row.high()) {
            let begin = ((low - row.low) / row.step).ceil() as usize;
            let end = ((high - row.low) / row.step).floor() as usize;
            row.levels[from..begin.clamp(from, count)].fill(CLOSED);
            from = end.clamp(from, count);
        }
        row.levels[from..].fill(CLOSED);
    }
}

/// The part of a row that somebody looks at, in at most `most` values, and its edges.
pub fn levels(row: &Row, low: f64, high: f64, most: usize) -> (f64, f64, Vec<f32>) {
    let count = row.levels.len();
    let place = |hz: f64| ((hz - row.low) / row.step).clamp(0.0, count as f64);
    let from = (place(low).floor() as usize).min(count.saturating_sub(1));
    let to = (place(high).ceil() as usize).clamp(from + 1, count);
    let levels = &row.levels[from..to];
    let values = levels.len().min(most.clamp(1, WIDEST));
    let end = |i: usize| i * levels.len() / values;
    // The strongest of each part: a thin line would drown in the mean of the noise around it.
    let strongest = |part: &[f32]| part.iter().copied().fold(CLOSED, f32::max);
    let values = (0..values).map(|i| strongest(&levels[end(i)..end(i + 1)]));
    let edge = |i: usize| row.low + row.step * i as f64;
    (edge(from), edge(to), values.collect())
}

/// The same, ready to be sent.
pub fn piece(row: &Row, low: f64, high: f64, most: usize) -> Vec<u8> {
    let (low, high, levels) = levels(row, low, high, most);
    let steps = levels.iter().map(|level| match *level {
        CLOSED => 0,
        level => ((level - LOWEST) / STEP).round().clamp(1.0, 127.0) as u8,
    });
    let steps: Vec<u8> = steps.collect();
    let mut message = vec![ROW, 0];
    message.extend((steps.len() as u16).to_le_bytes());
    message.extend(low.to_le_bytes());
    message.extend(high.to_le_bytes());
    message[1] = write(&steps, &mut message);
    message
}

/// Difference to the one before, the sign in the last bit.
fn differences(steps: &[u8]) -> impl Iterator<Item = u32> + '_ {
    let before = std::iter::once(0).chain(steps.iter().copied());
    before.zip(steps).map(|(a, b)| {
        let d = i32::from(*b) - i32::from(a);
        ((d << 1) ^ (d >> 31)) as u32
    })
}

/// Each difference as its upper part in ones and a zero, and then so many lower bits as is best for this row. Returns that number.
fn write(steps: &[u8], out: &mut Vec<u8>) -> u8 {
    let cost = |k: u8| -> u32 {
        differences(steps)
            .map(|d| (d >> k) + 1 + u32::from(k))
            .sum()
    };
    let k = (0..6).min_by_key(|k| cost(*k)).unwrap_or(0);
    let (mut byte, mut filled) = (0u8, 0);
    let mut bit = |on: bool| {
        byte |= u8::from(on) << filled;
        filled += 1;
        if filled == 8 {
            out.push(byte);
            (byte, filled) = (0, 0);
        }
    };
    for difference in differences(steps) {
        (0..difference >> k).for_each(|_| bit(true));
        bit(false);
        (0..k).for_each(|i| bit(difference >> i & 1 == 1));
    }
    // The last byte.
    (0..7).for_each(|_| bit(false));
    k
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the page does.
    fn read(message: &[u8]) -> (f64, f64, Vec<u8>) {
        assert_eq!(message[0], ROW);
        let number = |at: usize| f64::from_le_bytes(message[at..at + 8].try_into().unwrap());
        let count = u16::from_le_bytes([message[2], message[3]]);
        let mut place = 0;
        let mut bit = || {
            place += 1;
            message[20 + (place - 1) / 8] >> ((place - 1) % 8) & 1
        };
        let mut last = 0i32;
        let steps = (0..count).map(|_| {
            let mut d = 0i32;
            while bit() == 1 {
                d += 1;
            }
            d <<= message[1];
            (0..message[1]).for_each(|i| d |= i32::from(bit()) << i);
            last += (d >> 1) ^ -(d & 1);
            last as u8
        });
        let steps = steps.collect();
        (number(4), number(12), steps)
    }

    fn noisy(count: usize) -> Row {
        let mut seed = 1u32;
        let levels = (0..count).map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            -100.0 + (seed >> 24) as f32 / 40.0
        });
        Row {
            low: 7e6,
            step: 25.0,
            levels: levels.collect(),
        }
    }

    #[test]
    fn a_piece_has_the_lines_at_their_places() {
        let mut row = noisy(8192);
        row.levels[4000] = -30.0;
        row.levels[100] = CLOSED;
        // Everything, in few values.
        let (low, high, steps) = read(&piece(&row, 0.0, 1e9, 1024));
        assert_eq!((low, high, steps.len()), (7e6, row.high(), 1024));
        assert_eq!(steps[500], ((-30.0 - LOWEST) / STEP).round() as u8);
        assert!(steps.iter().filter(|s| **s > 60).count() == 1);
        // A part with all details, and not more than there are.
        let (low, high, steps) = read(&piece(&row, 7e6, 7_005_000.0, 1024));
        assert_eq!((low, high, steps.len()), (7e6, 7_005_000.0, 200));
        assert_eq!(steps[100], 0, "closed");
        for (place, level) in [(99, row.levels[99]), (101, row.levels[101])] {
            let shown = f32::from(steps[place]) * STEP + LOWEST;
            assert!((shown - level).abs() <= STEP / 2.0 + 0.01);
        }
    }

    #[test]
    fn a_row_is_small() {
        let size = piece(&noisy(65_536), 0.0, 1e9, 1024).len();
        assert!(size < 520, "{size} bytes");
    }

    #[test]
    fn nonsense_does_no_harm() {
        let row = noisy(1024);
        for (low, high) in [
            (f64::NAN, 1.0),
            (8e9, 9e9),
            (7.01e6, 7.001e6),
            (0.0, 0.0),
            (f64::NEG_INFINITY, f64::INFINITY),
        ] {
            for most in [0, 1, usize::MAX] {
                assert!(!read(&piece(&row, low, high, most)).2.is_empty());
            }
        }
    }

    #[test]
    fn what_is_closed_is_not_in_the_picture() {
        let mut picture = Picture::new(Ranges::read(["7000-7010", "7020-7030"]).unwrap());
        let view = View {
            center: 7.02e6,
            sample_rate: 40_000,
            levels: vec![-90.0; 4000],
        };
        assert_eq!(picture.add(&view), None, "too early");
        std::thread::sleep(PAUSE);
        let row = picture.add(&view).unwrap();
        assert_eq!(row.low, 7e6);
        let at = |hz: f64| row.levels[((hz - 7e6) / row.step) as usize];
        assert!((at(7_005_000.0) + 90.0).abs() < 0.01);
        assert!((at(7_025_000.0) + 90.0).abs() < 0.01);
        assert_eq!((at(7_015_000.0), at(7_035_000.0)), (CLOSED, CLOSED));
        // Another band begins a new one.
        std::thread::sleep(PAUSE);
        let elsewhere = View {
            center: 8e6,
            ..view
        };
        assert_eq!(picture.add(&elsewhere), None);
    }

    #[test]
    fn the_detail_is_enough_for_morse_code() {
        for (rate, expected) in [(960_000, 32_768), (2_400_000, 65_536), (12_000, 512)] {
            assert_eq!(bins(rate), expected);
        }
    }
}
