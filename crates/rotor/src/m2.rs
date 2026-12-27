// SPDX-License-Identifier: MPL-2.0

//! The RC2800PX and RC2800PRKX of M2, after "Advanced operations, software commands" in their manuals.
//!
//! A letter chooses the direction (A) or the elevation (E), and what follows belongs to it. While it turns it tells its
//! position all the time, in lines such as "A=155.0 S=1 M".

use crate::line::Line;
use crate::text::{PATIENCE, first, silence, surely};
use crate::{Aim, Axes, Link, Reading, Result, compass};

pub struct M2 {
    line: Line,
    axes: Axes,
    letters: Vec<char>,
}

/// The number behind this letter in the last whole line that has it, and what is broken.
fn found(answer: &[u8], letter: char) -> Option<(f64, Option<String>)> {
    let text = String::from_utf8_lossy(answer);
    let whole = &text[..text.rfind(['\r', '\n'])?];
    whole.split(['\r', '\n']).rev().find_map(|line| {
        let (_, rest) = line.split_once(&format!("{letter}="))?;
        let number = rest.split_whitespace().next()?.parse().ok()?;
        let low = line.contains("ERR=05");
        Some((number, low.then(|| "its supply voltage is too low".into())))
    })
}

fn refused(answer: &[u8]) -> bool {
    let text = String::from_utf8_lossy(answer);
    text.contains("ERR=03") || text.contains("ERR=04")
}

impl M2 {
    pub fn connect(line: Line, axes: Axes) -> Result<Self> {
        let mut link = Self {
            line,
            axes,
            letters: match axes {
                Axes::Azimuth => vec!['A'],
                Axes::Both => vec!['A', 'E'],
                Axes::Elevation => vec!['E'],
            },
        };
        first(|| link.look())?.ok_or_else(silence)?;
        Ok(link)
    }

    fn look(&mut self) -> Result<Option<Reading>> {
        let mut angles = Vec::new();
        for letter in self.letters.clone() {
            // An empty line asks for the position of what was chosen.
            let question = format!("{letter}\r\r");
            let read = |a: &[u8]| found(a, letter);
            match self.line.ask(question.as_bytes(), PATIENCE, read)? {
                Some(angle) => angles.push(angle),
                None => return Ok(None),
            }
        }
        Ok(Some(Reading {
            azimuth: angles[0].0,
            elevation: match self.axes {
                Axes::Azimuth => None,
                Axes::Both => Some(angles[1].0),
                Axes::Elevation => Some(angles[0].0),
            },
            fault: angles.into_iter().find_map(|a| a.1),
        }))
    }

    /// Does the same with everything that turns.
    fn each(&mut self, command: &str) -> Result<()> {
        let all: String = self
            .letters
            .iter()
            .map(|letter| format!("{letter}\r{command}\r"))
            .collect();
        self.line.tell(all.as_bytes(), refused)
    }
}

impl Link for M2 {
    fn line(&mut self) -> Option<&mut Line> {
        Some(&mut self.line)
    }

    fn read(&mut self) -> Result<Option<Reading>> {
        surely(|| self.look()).map(Some)
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let mut command = String::new();
        if self.axes != Axes::Elevation {
            command += &format!("A{:.1}\r", compass(to.azimuth));
        }
        if let (true, Some(e)) = (self.axes != Axes::Azimuth, to.elevation) {
            command += &format!("E{e:.1}\r");
        }
        self.line.tell(command.as_bytes(), refused)
    }

    fn stop(&mut self) -> Result<()> {
        self.each("S")
    }

    fn set_speed(&mut self, step: u8) -> Result<()> {
        self.each(&format!("S{step}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_examples() {
        let at = |text: &str, letter| found(text.as_bytes(), letter).map(|f| f.0);
        assert_eq!(at("A=180.00 S=9 S\n\r", 'A'), Some(180.0));
        assert_eq!(at("E=45.0   S=9 S\n\r", 'E'), Some(45.0));
        assert_eq!(
            at("A=160.0 S=3 M\n\rA=165.0 S=5 M\n\rA=17", 'A'),
            Some(165.0)
        );
        assert_eq!(at("A=180.00 S=9 S\n\r", 'E'), None);
        let last = found(b"A=180.0 / E=90.0 ERR=05\n\r", 'E').unwrap();
        assert_eq!(last.0, 90.0);
        assert!(last.1.is_some());
        assert!(refused(b"ERR=03\n\r"));
    }
}
