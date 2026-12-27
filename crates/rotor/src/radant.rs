// SPDX-License-Identifier: MPL-2.0

//! The controllers AZ and AZV of Radant, after the descriptions of their protocol at <http://www.povorotka.ru>: versions
//! 1.0 to 1.4, 1.5 and 7.

use crate::line::Line;
use crate::text::{PATIENCE, first, silence, surely};
use crate::{Aim, Link, Reading, Result, compass};

pub struct Radant {
    line: Line,
    elevation: bool,
}

/// "OK120.5 45.0". The newest ones add the polarization.
fn position(answer: &[u8], elevation: bool) -> Option<Reading> {
    let text = String::from_utf8_lossy(answer);
    let whole = &text[..text.rfind('\r')?];
    let last = whole
        .split('\r')
        .rev()
        .find_map(|l| l.trim().strip_prefix("OK"))?;
    let mut numbers = last.split_whitespace().map(str::parse::<f64>);
    Some(Reading {
        azimuth: numbers.next()?.ok()?,
        elevation: match elevation {
            true => Some(numbers.next()?.ok()?),
            false => None,
        },
        fault: None,
    })
}

impl Radant {
    pub fn connect(line: Line, elevation: bool) -> Result<Self> {
        let mut link = Self { line, elevation };
        first(|| link.look())?.ok_or_else(silence)?;
        Ok(link)
    }

    fn look(&mut self) -> Result<Option<Reading>> {
        let elevation = self.elevation;
        self.line.ask(b"Y\r", PATIENCE, |a| position(a, elevation))
    }
}

impl Link for Radant {
    fn line(&mut self) -> Option<&mut Line> {
        Some(&mut self.line)
    }

    fn read(&mut self) -> Result<Option<Reading>> {
        surely(|| self.look()).map(Some)
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let azimuth = compass(to.azimuth);
        let command = match to.elevation.filter(|_| self.elevation) {
            Some(e) => format!("Q{azimuth:.1} {e:.1}\r"),
            // The one with a single axis wants the space too.
            None => format!("Q{azimuth:.1} \r"),
        };
        self.line.tell(command.as_bytes(), |a| {
            String::from_utf8_lossy(a).contains("ERR")
        })
    }

    fn stop(&mut self) -> Result<()> {
        self.line.send(b"S\r")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_all_versions() {
        let read = |text: &str, elevation| {
            let found = position(text.as_bytes(), elevation)?;
            Some((found.azimuth, found.elevation))
        };
        assert_eq!(read("OK120.5 45.0\r", true), Some((120.5, Some(45.0))));
        assert_eq!(read("OK120.5\r", false), Some((120.5, None)));
        assert_eq!(
            read("ACK\rOK120.50 -5.00 0.00\r", true),
            Some((120.5, Some(-5.0)))
        );
        assert_eq!(read("OK120.5 4", true), None);
        assert_eq!(read("OK120.5\r", true), None);
    }
}
