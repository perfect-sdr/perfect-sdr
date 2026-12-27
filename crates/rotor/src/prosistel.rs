// SPDX-License-Identifier: MPL-2.0

//! The control boxes of Prosistel, after "Controller CBOX 2003", the description of the serial port that belongs to the
//! manuals of the box "D".
//!
//! A command is the byte 2, the letter of the rotator (A for the direction, E for the elevation), the command and the end
//! of the line. The answers look the same, with commas between their parts.

use std::time::Duration;

use crate::line::Line;
use crate::text::{PATIENCE, first, silence, surely};
use crate::{Aim, Axes, Error, Link, Reading, Result};

const HEAD: char = '\x02';

pub struct Prosistel {
    line: Line,
    /// The letters of what it turns, the direction first.
    letters: Vec<char>,
    axes: Axes,
}

/// What follows the letter and the command in the last whole answer to it.
fn found(answer: &[u8], letter: char, command: char) -> Option<String> {
    let text = String::from_utf8_lossy(answer);
    let whole = &text[..text.rfind('\r')? + 1];
    let head = format!("{letter},{command},");
    whole.split(HEAD).rev().find_map(|part| {
        let data = part.split('\r').next()?.strip_prefix(&head)?;
        Some(data.to_string())
    })
}

/// "157,B" is a direction and whether it turns.
fn angle(data: &str) -> Option<f64> {
    data.split(',').next()?.trim().parse().ok()
}

impl Prosistel {
    pub fn connect(line: Line, axes: Axes) -> Result<Self> {
        let mut link = Self {
            line,
            letters: Vec::new(),
            axes,
        };
        // A box that only has the elevation may call it either way.
        let letters: &[&[char]] = match axes {
            Axes::Azimuth => &[&['A']],
            Axes::Both => &[&['A', 'E']],
            Axes::Elevation => &[&['E'], &['A']],
        };
        first(|| {
            for letters in letters {
                link.letters = letters.to_vec();
                if let Some(reading) = link.look()? {
                    return Ok(Some(reading));
                }
            }
            Ok(None)
        })?
        .ok_or_else(silence)?;
        Ok(link)
    }

    fn ask_angle(&mut self, letter: char) -> Result<Option<f64>> {
        let question = format!("{HEAD}{letter}?\r");
        let read = |a: &[u8]| Some(angle(&found(a, letter, '?')?));
        // An answer without a number means that there is no such rotator.
        let answer = self.line.ask(question.as_bytes(), PATIENCE, read)?;
        Ok(answer.flatten())
    }

    fn look(&mut self) -> Result<Option<Reading>> {
        let mut angles = Vec::new();
        for letter in self.letters.clone() {
            match self.ask_angle(letter)? {
                Some(angle) => angles.push(angle),
                None => return Ok(None),
            }
        }
        Ok(Some(Reading {
            azimuth: angles[0],
            elevation: match self.axes {
                Axes::Azimuth => None,
                Axes::Both => Some(angles[1]),
                Axes::Elevation => Some(angles[0]),
            },
            fault: None,
        }))
    }

    /// Angles are whole degrees, and 999 and 977 are commands to stop.
    fn go(&mut self, letter: char, to: u32) -> Result<()> {
        let command = format!("{HEAD}{letter}G{to:03}\r");
        let read = |a: &[u8]| found(a, letter, 'G');
        let wait = Duration::from_millis(300);
        match self.line.ask(command.as_bytes(), wait, read)? {
            Some(data) if data.starts_with('E') => Err(Error::Rejected),
            // While it waits to turn back it hears, but answers later.
            _ => Ok(()),
        }
    }

    /// Does it for every rotator, also when one of them fails.
    fn each(&mut self, mut angle: impl FnMut(usize) -> u32) -> Result<()> {
        let mut done = Ok(());
        for (number, letter) in self.letters.clone().into_iter().enumerate() {
            done = done.and(self.go(letter, angle(number)));
        }
        done
    }
}

impl Link for Prosistel {
    fn line(&mut self) -> Option<&mut Line> {
        Some(&mut self.line)
    }

    fn read(&mut self) -> Result<Option<Reading>> {
        surely(|| self.look()).map(Some)
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let up = to.elevation.unwrap_or(0.0);
        let angles = match self.axes {
            Axes::Elevation => [up, up],
            _ => [to.azimuth, up],
        };
        self.each(|number| angles[number].round().rem_euclid(360.0) as u32)
    }

    /// The motor runs down softly if the box is set so.
    fn stop(&mut self) -> Result<()> {
        self.each(|_| 977)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_examples() {
        assert_eq!(
            found(b"\x02A,?,157,B\r", 'A', '?').as_deref(),
            Some("157,B")
        );
        assert_eq!(angle("157,B"), Some(157.0));
        assert_eq!(angle("E,00002"), None);
        // It also tells its position when nobody asked.
        let mixed = b"\x02A,?,157,B\r\x02A,G,R\r\x02A,?,158,B\r\x02A,?,15";
        assert_eq!(found(mixed, 'A', 'G').as_deref(), Some("R"));
        assert_eq!(found(mixed, 'A', '?').as_deref(), Some("158,B"));
        assert_eq!(found(mixed, 'E', '?'), None);
    }
}
