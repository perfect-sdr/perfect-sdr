// SPDX-License-Identifier: MPL-2.0

//! The controllers Rot2Prog and MD-01 of SPID, after their "ROT2PROG Protocol Documentation" version 2.0.
//!
//! Every command has 13 bytes and every answer 12. Older controllers do not answer when they are told to turn.

use std::time::Duration;

use crate::line::Line;
use crate::{Aim, Error, Link, Reading, Result, lost};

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
    elevation: bool,
    steps: [u8; 2],
}

impl Spid {
    pub fn connect(line: Line, elevation: bool) -> Result<Self> {
        let mut link = Self {
            line,
            elevation,
            steps: [10; 2],
        };
        // The first look also tells the steps, without which it would turn to a wrong place.
        link.read()?;
        Ok(link)
    }
}

impl Link for Spid {
    fn read(&mut self) -> Result<Option<Reading>> {
        for _ in 0..3 {
            let question = command([0; 10], POSITION);
            let Some(found) = self.line.ask(&question, PATIENCE, answer)? else {
                continue;
            };
            for (steps, new) in self.steps.iter_mut().zip(found.steps) {
                if (1..=10).contains(&new) {
                    *steps = new;
                }
            }
            return Ok(Some(Reading {
                azimuth: found.azimuth,
                elevation: self.elevation.then_some(found.elevation),
                fault: None,
            }));
        }
        Err(lost("the controller does not answer"))
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let mut angles = [0; 10];
        angles[..5].copy_from_slice(&angle(to.azimuth, self.steps[0]));
        angles[5..].copy_from_slice(&angle(to.elevation.unwrap_or(0.0), self.steps[1]));
        self.line.send(&command(angles, TURN))
    }

    fn stop(&mut self) -> Result<()> {
        self.line.send(&command([0; 10], STOP))
    }

    fn park(&mut self) -> Result<()> {
        Err(Error::Rejected)
    }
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
}
