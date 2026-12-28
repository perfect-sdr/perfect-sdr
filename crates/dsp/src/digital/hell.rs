// SPDX-License-Identifier: MPL-2.0

//! Hellschreiber: letters are sent as pictures, column by column from below, and read by eye.

use num_complex::Complex32;

use super::front::Tuner;

/// Points of a column, of which a sender uses 14 or fewer.
pub const ROWS: usize = 28;
/// Columns that are kept.
pub(super) const COLUMNS: usize = 1_200;
/// Rows in which letters are sent, and columns of a letter with the gap after it.
pub(super) const HEIGHT: usize = 7;
const WIDE: usize = 7;

/// How the points are sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Way {
    /// The carrier is there for black points.
    Carrier,
    /// The frequency is so much higher for white points, in Hz.
    Shift(f64),
    /// As the Siemens Hell 80: nine rows, and black is 300 Hz above white. From "Hell Formats" by ZL1BPU and the page about
    /// the machine at hellschreiber.com.
    Machine,
}

impl Way {
    /// From black to white in Hz, if the frequency changes.
    pub fn shift(self) -> Option<f64> {
        match self {
            Self::Carrier => None,
            Self::Shift(shift) => Some(shift),
            Self::Machine => Some(-300.0),
        }
    }

    /// Points that are sent for a column.
    pub fn rows(self) -> usize {
        match self {
            Self::Machine => HEIGHT + 2,
            _ => HEIGHT,
        }
    }
}

/// One column, the lowest point first, from white (0) to black (255).
pub type Column = [u8; ROWS];

pub(super) struct Hell {
    /// Columns per second.
    speed: f64,
    way: Way,
    tuner: Tuner,
    fresh: Vec<Complex32>,
    last: Complex32,
    top: f32,
    column: Vec<f32>,
    pub columns: Vec<Column>,
    /// Columns since the start, of which only the newest are kept.
    pub total: usize,
    contrast: f32,
}

impl Hell {
    /// `speed` is in columns per second.
    pub fn new(from: f64, hz: f64, speed: f64, way: Way) -> Self {
        let rate = speed * ROWS as f64;
        // A point takes two of our rows.
        let half = match way.shift() {
            None => 0.55 * rate / 2.0,
            Some(shift) => 0.4 * rate / 2.0 + shift.abs() / 2.0,
        };
        Self {
            speed,
            way,
            tuner: Tuner::new(from, hz, half as f32, rate),
            fresh: Vec::new(),
            last: Complex32::default(),
            top: 0.0,
            column: Vec::new(),
            columns: Vec::new(),
            total: 0,
            contrast: 0.0,
        }
    }

    pub fn process(&mut self, input: &[Complex32]) {
        self.fresh.clear();
        self.tuner.process(input, &mut self.fresh);
        for x in &self.fresh {
            let level = x.norm();
            let speed = if level > self.top { 0.2 } else { 0.0005 };
            self.top += speed * (level - self.top);
            let black = match self.way.shift() {
                None => (level / self.top.max(1e-9) - 0.15) / 0.7,
                Some(shift) => {
                    let turn = (x * self.last.conj()).arg() / std::f32::consts::TAU;
                    let hz = turn * (self.speed * ROWS as f64) as f32;
                    0.5 - hz / shift as f32
                }
            };
            self.last = *x;
            self.column.push(black.clamp(0.0, 1.0));
            if self.column.len() == ROWS {
                let column = std::array::from_fn(|i| (self.column[i] * 255.0) as u8);
                // A sender leaves most points either black or white, noise is gray.
                let clear = self
                    .column
                    .iter()
                    .filter(|b| **b < 0.1 || **b > 0.9)
                    .count();
                self.contrast += (clear as f32 / ROWS as f32 - self.contrast) / 60.0;
                self.column.clear();
                self.columns.push(column);
                self.total += 1;
                if self.columns.len() > COLUMNS + 200 {
                    self.columns.drain(..200);
                }
            }
        }
    }

    pub fn quality(&self) -> f32 {
        ((self.contrast - 0.4) / 0.4).clamp(0.0, 1.0)
    }
}

/// Five columns of seven rows for each sign from the space to the underscore; the lowest bit is the upper row.
const FONT: [[u8; 5]; 64] = [
    [0x00, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0x5f, 0x00, 0x00],
    [0x00, 0x03, 0x00, 0x03, 0x00],
    [0x14, 0x7f, 0x14, 0x7f, 0x14],
    [0x24, 0x2a, 0x7f, 0x2a, 0x12],
    [0x23, 0x13, 0x08, 0x64, 0x62],
    [0x36, 0x49, 0x55, 0x22, 0x50],
    [0x00, 0x00, 0x03, 0x00, 0x00],
    [0x00, 0x1c, 0x22, 0x41, 0x00],
    [0x00, 0x41, 0x22, 0x1c, 0x00],
    [0x14, 0x08, 0x3e, 0x08, 0x14],
    [0x08, 0x08, 0x3e, 0x08, 0x08],
    [0x00, 0x40, 0x30, 0x00, 0x00],
    [0x08, 0x08, 0x08, 0x08, 0x08],
    [0x00, 0x60, 0x60, 0x00, 0x00],
    [0x20, 0x10, 0x08, 0x04, 0x02],
    [0x3e, 0x41, 0x41, 0x41, 0x3e],
    [0x00, 0x42, 0x7f, 0x40, 0x00],
    [0x62, 0x51, 0x49, 0x49, 0x46],
    [0x22, 0x41, 0x49, 0x49, 0x36],
    [0x18, 0x14, 0x12, 0x7f, 0x10],
    [0x27, 0x45, 0x45, 0x45, 0x39],
    [0x3e, 0x49, 0x49, 0x49, 0x32],
    [0x01, 0x01, 0x71, 0x0d, 0x03],
    [0x36, 0x49, 0x49, 0x49, 0x36],
    [0x26, 0x49, 0x49, 0x49, 0x3e],
    [0x00, 0x36, 0x36, 0x00, 0x00],
    [0x00, 0x40, 0x36, 0x00, 0x00],
    [0x08, 0x14, 0x22, 0x41, 0x00],
    [0x14, 0x14, 0x14, 0x14, 0x14],
    [0x00, 0x41, 0x22, 0x14, 0x08],
    [0x02, 0x01, 0x59, 0x09, 0x06],
    [0x3e, 0x41, 0x5d, 0x55, 0x1e],
    [0x7c, 0x12, 0x11, 0x12, 0x7c],
    [0x7f, 0x49, 0x49, 0x49, 0x36],
    [0x3e, 0x41, 0x41, 0x41, 0x22],
    [0x7f, 0x41, 0x41, 0x41, 0x3e],
    [0x7f, 0x49, 0x49, 0x49, 0x41],
    [0x7f, 0x09, 0x09, 0x09, 0x01],
    [0x3e, 0x41, 0x49, 0x49, 0x3a],
    [0x7f, 0x08, 0x08, 0x08, 0x7f],
    [0x00, 0x41, 0x7f, 0x41, 0x00],
    [0x20, 0x40, 0x40, 0x40, 0x3f],
    [0x7f, 0x08, 0x14, 0x22, 0x41],
    [0x7f, 0x40, 0x40, 0x40, 0x40],
    [0x7f, 0x02, 0x0c, 0x02, 0x7f],
    [0x7f, 0x04, 0x08, 0x10, 0x7f],
    [0x3e, 0x41, 0x41, 0x41, 0x3e],
    [0x7f, 0x09, 0x09, 0x09, 0x06],
    [0x3e, 0x41, 0x51, 0x21, 0x5e],
    [0x7f, 0x09, 0x19, 0x29, 0x46],
    [0x26, 0x49, 0x49, 0x49, 0x32],
    [0x01, 0x01, 0x7f, 0x01, 0x01],
    [0x3f, 0x40, 0x40, 0x40, 0x3f],
    [0x07, 0x18, 0x60, 0x18, 0x07],
    [0x7f, 0x20, 0x18, 0x20, 0x7f],
    [0x63, 0x14, 0x08, 0x14, 0x63],
    [0x03, 0x04, 0x78, 0x04, 0x03],
    [0x61, 0x51, 0x49, 0x45, 0x43],
    [0x00, 0x7f, 0x41, 0x41, 0x00],
    [0x02, 0x04, 0x08, 0x10, 0x20],
    [0x00, 0x41, 0x41, 0x7f, 0x00],
    [0x04, 0x02, 0x01, 0x02, 0x04],
    [0x40, 0x40, 0x40, 0x40, 0x40],
];

/// The points of a text in the order in which they are sent, with so many rows in every column.
pub(super) fn points(text: &str, rows: usize) -> Vec<bool> {
    let edge = (rows - HEIGHT) / 2;
    let mut points = Vec::new();
    for c in text.chars() {
        let place = (c.to_ascii_uppercase() as usize).wrapping_sub(0x20);
        let letter = FONT.get(place).unwrap_or(&FONT[0]);
        for column in 0..WIDE {
            let bits = letter.get(column).copied().unwrap_or(0);
            // White above and below, if there is room.
            let bits = u16::from(bits) << edge;
            points.extend((0..rows).rev().map(|row| bits >> row & 1 == 1));
        }
    }
    points
}
