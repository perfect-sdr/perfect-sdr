// SPDX-License-Identifier: MPL-2.0

//! The controllers Rot2Prog and MD-01 of SPID, after their "ROT2PROG Protocol Documentation" version 2.0.
//!
//! Every command has 13 bytes and every answer 12. Older controllers do not answer when they are told to turn.
//!
//! The older Rot1Prog only knows the direction, in whole degrees, and its answers have 5 bytes. It is written down in "SPID
//! Rot1Prog and Rot2Prog Protocol" at <https://ryeng.name/blog/3>.

use std::time::Duration;

use crate::line::Line;
use crate::text::{first, silence, surely};
use crate::{Aim, Axes, Link, Reading, Result};

/// The port of an MD-01 in the network.
pub const PORT: u16 = 23;

const PATIENCE: Duration = Duration::from_millis(900);

const STOP: u8 = 0x0f;
const POSITION: u8 = 0x1f;
const TURN: u8 = 0x2f;

/// Everything counts from -360°.
const FIRST: f64 = 360.0;

fn command(angles: [u8; 10], what: u8) -> [u8; 13] {
    let mut bytes = [0; 13];
    bytes[0] = b'W';
    bytes[1..11].copy_from_slice(&angles);
    bytes[11] = what;
    bytes[12] = b' ';
    bytes
}

/// Four digits and how many of its steps are a degree.
fn angle(degrees: f64, steps: u8) -> [u8; 5] {
    let value = ((degrees + FIRST) * f64::from(steps)).round() as u32;
    let digit = |place: u32| b'0' + (value / place % 10) as u8;
    [digit(1000), digit(100), digit(10), digit(1), steps]
}

struct Answer {
    azimuth: f64,
    elevation: f64,
    /// Steps per degree of both axes, as it wants them in commands.
    steps: [u8; 2],
}

/// The last whole answer.
fn answer(bytes: &[u8]) -> Option<Answer> {
    let digit = |b: u8| match b {
        0..=9 => Some(b),
        b'0'..=b'9' => Some(b - b'0'),
        _ => None,
    };
    let read = |part: &[u8]| {
        let mut value = 0.0;
        for b in part {
            value = value * 10.0 + f64::from(digit(*b)?);
        }
        // The last digit are tenths, whatever the steps are.
        Some(value / 10.0 - FIRST)
    };
    bytes.windows(12).rev().find_map(|w| {
        if w[0] != b'W' || w[11] != b' ' {
            return None;
        }
        Some(Answer {
            azimuth: read(&w[1..5])?,
            elevation: read(&w[6..10])?,
            steps: [w[5], w[10]],
        })
    })
}

pub struct Spid {
    line: Line,
    axes: Axes,
    steps: [u8; 2],
    /// Where the direction is, which a command for the elevation has to repeat.
    azimuth: f64,
}

impl Spid {
    pub fn connect(line: Line, axes: Axes) -> Result<Self> {
        let mut link = Self {
            line,
            axes,
            steps: [10; 2],
            azimuth: 0.0,
        };
        // The first look also tells the steps, without which it would turn to a wrong place.
        link.read()?;
        Ok(link)
    }

    fn look(&mut self) -> Result<Option<Reading>> {
        let question = command([0; 10], POSITION);
        let Some(found) = self.line.ask(&question, PATIENCE, answer)? else {
            return Ok(None);
        };
        for (steps, new) in self.steps.iter_mut().zip(found.steps) {
            if (1..=10).contains(&new) {
                *steps = new;
            }
        }
        self.azimuth = found.azimuth;
        Ok(Some(Reading {
            azimuth: found.azimuth,
            elevation: (self.axes != Axes::Azimuth).then_some(found.elevation),
            fault: None,
        }))
    }
}

impl Link for Spid {
    fn line(&mut self) -> Option<&mut Line> {
        Some(&mut self.line)
    }

    fn read(&mut self) -> Result<Option<Reading>> {
        surely(|| self.look()).map(Some)
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let azimuth = match self.axes {
            Axes::Elevation => self.azimuth,
            _ => to.azimuth,
        };
        let mut angles = [0; 10];
        angles[..5].copy_from_slice(&angle(azimuth, self.steps[0]));
        angles[5..].copy_from_slice(&angle(to.elevation.unwrap_or(0.0), self.steps[1]));
        self.line.send(&command(angles, TURN))
    }

    fn stop(&mut self) -> Result<()> {
        self.line.send(&command([0; 10], STOP))
    }
}

/// The three digits of a Rot1Prog. They are whole degrees, and the fourth digit is not used.
fn whole_angle(degrees: f64) -> [u8; 10] {
    let value = (degrees + FIRST).round() as u32;
    let digit = |place: u32| b'0' + (value / place % 10) as u8;
    [digit(100), digit(10), digit(1), b'0', 0, 0, 0, 0, 0, 0]
}

/// The last whole answer of a Rot1Prog.
fn whole_answer(bytes: &[u8]) -> Option<f64> {
    bytes.windows(5).rev().find_map(|w| {
        let digits = &w[1..4];
        let good = w[0] == b'W' && w[4] == b' ' && digits.iter().all(|d| *d < 10);
        good.then(|| {
            let value = digits.iter().fold(0.0, |sum, d| sum * 10.0 + f64::from(*d));
            value - FIRST
        })
    })
}

pub struct Rot1Prog {
    line: Line,
}

impl Rot1Prog {
    pub fn connect(line: Line) -> Result<Self> {
        let mut link = Self { line };
        first(|| link.look())?.ok_or_else(silence)?;
        Ok(link)
    }

    fn look(&mut self) -> Result<Option<Reading>> {
        let question = command([0; 10], POSITION);
        let found = self.line.ask(&question, PATIENCE, whole_answer)?;
        Ok(found.map(Reading::of_azimuth))
    }
}

impl Link for Rot1Prog {
    fn line(&mut self) -> Option<&mut Line> {
        Some(&mut self.line)
    }

    fn read(&mut self) -> Result<Option<Reading>> {
        surely(|| self.look()).map(Some)
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        self.line.send(&command(whole_angle(to.azimuth), TURN))
    }

    fn stop(&mut self) -> Result<()> {
        self.line.send(&command([0; 10], STOP))
    }
}

/// Bytes as a person types them, such as "57 00 1f 20".
pub fn bytes_of(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    for word in text.split([' ', ',']).filter(|w| !w.is_empty()) {
        let word = word.trim_start_matches("0x");
        let good = word.bytes().all(|b| b.is_ascii_hexdigit());
        // One digit alone is a byte, but three are a mistake.
        if !good || (word.len() != 1 && word.len() % 2 == 1) || word.is_empty() {
            return None;
        }
        for start in (0..word.len()).step_by(2) {
            let part = &word[start..word.len().min(start + 2)];
            bytes.push(u8::from_str_radix(part, 16).ok()?);
        }
    }
    (!bytes.is_empty()).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_example_of_the_documentation() {
        let mut angles = [0; 10];
        angles[..5].copy_from_slice(&angle(5.5, 10));
        angles[5..].copy_from_slice(&angle(10.0, 10));
        assert_eq!(&command(angles, TURN), b"W3655\x0a3700\x0a\x2f ");
        assert_eq!(&angle(-180.0, 2), b"0360\x02");
    }

    #[test]
    fn reads_answers_in_letters_and_in_numbers() {
        let found = answer(b"W3823\x0a3605\x0a ").unwrap();
        assert!((found.azimuth - 22.3).abs() < 1e-9 && (found.elevation - 0.5).abs() < 1e-9);
        assert_eq!(found.steps, [10, 10]);
        // An older one, with half degrees, and something in front of it.
        let found = answer(&[7, b'W', 4, 9, 9, 5, 2, 3, 7, 0, 0, 2, b' ']).unwrap();
        assert_eq!((found.azimuth, found.elevation), (139.5, 10.0));
        assert_eq!(found.steps, [2, 2]);
        assert!(answer(b"W3823\x0a3605\x0a").is_none());
        assert!(answer(b"Wxxxx\x0a3605\x0a ").is_none());
    }

    /// The examples of the description of the older controller.
    #[test]
    fn speaks_like_a_rot1prog() {
        assert_eq!(
            command(whole_angle(123.0), TURN),
            [0x57, 0x34, 0x38, 0x33, 0x30, 0, 0, 0, 0, 0, 0, 0x2f, 0x20]
        );
        assert_eq!(whole_answer(&[0x57, 3, 7, 2, 0x20]), Some(12.0));
        assert_eq!(whole_answer(&[0x57, 3, 7, 2]), None);
        // The longer answer of the newer controllers is none.
        assert_eq!(
            whole_answer(b"W\x03\x07\x02\x05\x02\x03\x09\x04\x00\x02 "),
            None
        );
    }

    #[test]
    fn reads_typed_bytes() {
        let there = Some(vec![0x57, 0, 0x1f, 0x20]);
        assert_eq!(bytes_of("57 00 1f 20"), there);
        assert_eq!(bytes_of("0x57,0, 1F20"), there);
        for wrong in ["", "W", "5 7g", "123", "0x"] {
            assert_eq!(bytes_of(wrong), None, "{wrong}");
        }
    }
}
