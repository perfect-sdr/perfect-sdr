// SPDX-License-Identifier: MPL-2.0

//! Pictures between the text of MFSK. The header, the time of a point, the order of the colours and the frequencies are
//! those of "SSTV in MFSK16" by F6CTE. How long the lowest tone lasts between the header and the first point was measured
//! in the recording "The audio for the MFSK32 image on The Mighty KBC" of VOA Radiogram.

use std::collections::VecDeque;

use num_complex::Complex32;

use super::front::Tuner;
use super::{Kind, Mode};

/// Every point lasts so long, in every mode.
pub(super) const POINT: f64 = 0.001;
/// So many zeros follow the bit that ends the header, up to a whole symbol.
pub(super) const ZEROS: usize = 106;
/// The lowest tone then stays for so long.
pub(super) const REST: f64 = 0.044;
/// More points would take a quarter of an hour.
const MOST: usize = 1_000_000;
/// Samples of a point after the tuner.
const SAMPLES: usize = 4;
/// Without a signal for so many points there is nothing to draw any more.
const LOST: usize = 4_000;

/// A picture that is sent between text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    /// Counts the pictures of a receiver, so that a new one can be told from the last.
    pub number: u64,
    pub width: usize,
    pub height: usize,
    /// Otherwise it is grey, which takes a third of the time.
    pub is_color: bool,
    /// The points of each line, from the top and from the left, as red, green and blue. While the picture comes in, the
    /// last lines are missing.
    pub rows: Vec<Vec<[u8; 3]>>,
}

impl Picture {
    /// Puts a picture together from its points, line by line. There is none if the number is wrong or if it is too large.
    pub fn new(width: usize, points: &[[u8; 3]], is_color: bool) -> Option<Self> {
        if width == 0 || !points.len().is_multiple_of(width) {
            return None;
        }
        Some(Self {
            rows: points.chunks(width).map(<[_]>::to_vec).collect(),
            ..Self::empty(width, points.len() / width, is_color)?
        })
    }

    fn empty(width: usize, height: usize, is_color: bool) -> Option<Self> {
        let picture = Self {
            number: 0,
            width,
            height,
            is_color,
            rows: Vec::new(),
        };
        let is_fine = (1..=9_999).contains(&width) && (1..=9_999).contains(&height);
        (is_fine && width * height * picture.colors() <= MOST).then_some(picture)
    }

    /// Whether all lines are there.
    pub fn is_whole(&self) -> bool {
        self.rows.len() == self.height
    }

    /// How long it takes to send it, without the text before.
    pub fn seconds(&self) -> f64 {
        (self.width * self.height * self.colors()) as f64 * POINT
    }

    pub(super) fn colors(&self) -> usize {
        if self.is_color { 3 } else { 1 }
    }

    /// The text that announces it.
    pub(super) fn header(&self) -> String {
        let color = if self.is_color { "C" } else { "" };
        format!("Pic:{}x{}{color};", self.width, self.height)
    }

    /// The picture that the end of a text announces.
    pub(super) fn announced(text: &str) -> Option<Self> {
        let size = text.strip_suffix(';')?.rsplit_once("Pic:")?.1;
        let (size, is_color) = match size.strip_suffix('C') {
            Some(size) => (size, true),
            None => (size, false),
        };
        let (width, height) = size.split_once('x')?;
        Self::empty(width.parse().ok()?, height.parse().ok()?, is_color)
    }

    /// What is sent for a line, in the order of time: all of the red, then all of the green and of the blue.
    pub(super) fn line(&self, row: usize) -> Vec<u8> {
        let row = &self.rows[row];
        if self.is_color {
            return (0..3).flat_map(|c| row.iter().map(move |p| p[c])).collect();
        }
        // As bright as the colours are to the eye.
        let grey = |p: &[u8; 3]| {
            let [r, g, b] = p.map(f32::from);
            (0.3 * r + 0.59 * g + 0.11 * b).round() as u8
        };
        row.iter().map(grey).collect()
    }
}

/// Whether pictures can be sent in this mode. The slower ones have no room for them, and how the others begin is not
/// known.
pub fn can_send_picture(mode: Mode) -> bool {
    let Kind::Mfsk { baud, tones } = mode.kind() else {
        return false;
    };
    has_pictures(baud, tones)
}

pub(super) fn has_pictures(baud: f64, tones: usize) -> bool {
    tones == 16 && [15.625, 31.25, 62.5].contains(&baud)
}

/// How far the frequency goes to each side of the middle, in Hz.
pub(super) fn reach(baud: f64) -> f64 {
    7.5 * baud
}

/// Draws a picture from its signal.
pub(super) struct Scan {
    pub picture: Picture,
    reach: f64,
    tuner: Tuner,
    fresh: Vec<Complex32>,
    last: Complex32,
    /// Samples before the first point.
    skip: usize,
    /// The turns from sample to sample of the points that are not finished.
    turns: VecDeque<Complex32>,
    /// The brightness of the points of a line.
    line: Vec<u8>,
    /// How much of the signal lies far beside the frequencies of a picture.
    beside: f32,
    points: usize,
}

impl Scan {
    /// `from` is the rate that comes in and `hz` the middle. The first point begins `start` samples after the first one that
    /// comes in.
    pub fn new(picture: Picture, from: f64, hz: f64, baud: f64, start: f64) -> Self {
        let reach = reach(baud);
        let rate = SAMPLES as f64 / POINT;
        // Points that are different follow each other fast, but noise far outside does not help.
        let half = (reach + 0.4 / POINT).min(0.45 * from);
        let tuner = Tuner::new(from, hz, half as f32, rate);
        let start = (start + tuner.delay()) / from * rate;
        Self {
            picture,
            reach,
            tuner,
            fresh: Vec::new(),
            last: Complex32::default(),
            // The first turn belongs to the time between two samples.
            skip: start.round().max(0.0) as usize + 1,
            turns: VecDeque::new(),
            line: Vec::new(),
            beside: 0.0,
            points: 0,
        }
    }

    /// Goes on with the picture. Gives back whether it is over.
    pub fn process(&mut self, input: &[Complex32]) -> bool {
        self.fresh.clear();
        self.tuner.process(input, &mut self.fresh);
        for x in &self.fresh {
            let turn = x * std::mem::replace(&mut self.last, *x).conj();
            if self.skip > 0 {
                self.skip -= 1;
            } else {
                self.turns.push_back(turn);
            }
        }
        while self.turns.len() >= SAMPLES && !self.picture.is_whole() {
            let turn: Complex32 = self.turns.drain(..SAMPLES).sum();
            let hz = f64::from(turn.arg()) / std::f64::consts::TAU * SAMPLES as f64 / POINT;
            let bright = (hz / self.reach + 1.0) / 2.0;
            let far = if (-0.5..1.5).contains(&bright) {
                0.0
            } else {
                1.0
            };
            self.beside += (far - self.beside) / 1_000.0;
            self.points += 1;
            self.line
                .push((bright * 255.0).round().clamp(0.0, 255.0) as u8);
            let width = self.picture.width;
            if self.line.len() == width * self.picture.colors() {
                let line = std::mem::take(&mut self.line);
                let color =
                    |i: usize, c: usize| line[i + if line.len() > width { c * width } else { 0 }];
                let row = (0..width).map(|i| std::array::from_fn(|c| color(i, c)));
                self.picture.rows.push(row.collect());
            }
        }
        self.picture.is_whole() || self.points > LOST && self.beside > 0.4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announces_pictures() {
        let read = |text| Picture::announced(text).map(|p| (p.width, p.height, p.is_color));
        assert_eq!(read("Sending Pic:188x92C;"), Some((188, 92, true)));
        assert_eq!(read("Pic:320x256;"), Some((320, 256, false)));
        for wrong in ["Pic:0x5;", "Pic:9999x9999;", "Pic:5;", "Pic:5x5", "x5;"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
        let picture = Picture::new(2, &[[10, 20, 30]; 6], true).unwrap();
        assert_eq!(
            (picture.height, picture.header().as_str()),
            (3, "Pic:2x3C;")
        );
        assert_eq!(picture.line(0), [10, 10, 20, 20, 30, 30]);
        assert!(Picture::new(4, &[[0; 3]; 6], true).is_none());
    }
}
