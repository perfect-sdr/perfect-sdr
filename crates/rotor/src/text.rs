// SPDX-License-Identifier: MPL-2.0

//! Controllers that are spoken to in letters: the GS-232 of Yaesu, as its manual describes it, and EasyComm.
//!
//! EasyComm 1 and 2 are written down at <https://www.amsat.org/amsat/ftp/software/win32/wisp/easycomm.txt>. What is
//! called EasyComm 3 are the commands that the firmware of the SatNOGS rotators has besides.

use std::time::{Duration, Instant};

use crate::line::Line;
use crate::{Aim, Error, Link, Protocol, Reading, Result, lost};

/// How long a controller may take to answer.
const PATIENCE: Duration = Duration::from_millis(900);
/// Many controllers start anew when their serial port is opened, and hear nothing meanwhile.
const START: Duration = Duration::from_secs(4);

/// All numbers behind one of these marks. The two series of Yaesu answer "+0120+0045" and "AZ=120EL=045".
fn numbers(text: &str, marks: &[char]) -> Vec<f64> {
    let mut found = Vec::new();
    for part in text.split(marks).skip(1) {
        let end = part
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(part.len());
        if let Ok(number) = part[..end].parse() {
            found.push(number);
        }
    }
    found
}

pub struct Yaesu {
    line: Line,
    elevation: bool,
}

/// Position in the answer of a GS-232, once it is complete.
fn yaesu_position(answer: &[u8], elevation: bool) -> Option<Result<Reading>> {
    let text = String::from_utf8_lossy(answer);
    if text.contains('?') {
        return Some(Err(Error::Rejected));
    }
    // The line has to be over, otherwise the last number may be cut.
    let whole = &text[..text.rfind(['\r', '\n'])?];
    let found = numbers(whole, &['+', '=']);
    let azimuth = *found.first()?;
    let up = match elevation {
        true => Some(*found.get(1)?),
        false => None,
    };
    Some(Ok(Reading {
        azimuth,
        elevation: up,
        fault: None,
    }))
}

/// Angles have three digits and start at 0. A rotator with its stop in the south is told the compass direction.
fn yaesu_angle(azimuth: f64) -> u32 {
    let whole = azimuth.round();
    match whole < 0.0 {
        true => (whole + 360.0) as u32,
        false => whole as u32,
    }
}

impl Yaesu {
    pub fn connect(line: Line, elevation: bool) -> Result<Self> {
        let mut link = Self { line, elevation };
        let end = Instant::now() + START;
        loop {
            match link.look()? {
                Some(_) => return Ok(link),
                None if Instant::now() > end => {
                    return Err(lost("the controller does not answer"));
                }
                None => {}
            }
        }
    }

    fn look(&mut self) -> Result<Option<Reading>> {
        let elevation = self.elevation;
        let question: &[u8] = if elevation { b"C2\r" } else { b"C\r" };
        let read = |a: &[u8]| yaesu_position(a, elevation);
        match self.line.ask(question, PATIENCE, read)? {
            Some(Ok(reading)) => Ok(Some(reading)),
            // It had something else in its buffer.
            Some(Err(_)) | None => Ok(None),
        }
    }

    fn tell(&mut self, command: &str) -> Result<()> {
        let refused = |a: &[u8]| a.contains(&b'?').then_some(());
        let command = format!("{command}\r");
        // The answer to a command that worked is nothing but the end of a line, and not all give it.
        let wait = Duration::from_millis(150);
        match self.line.ask(command.as_bytes(), wait, refused)? {
            Some(()) => Err(Error::Rejected),
            None => Ok(()),
        }
    }
}

impl Link for Yaesu {
    fn read(&mut self) -> Result<Option<Reading>> {
        for _ in 0..3 {
            if let Some(reading) = self.look()? {
                return Ok(Some(reading));
            }
        }
        Err(lost("the controller does not answer"))
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let azimuth = yaesu_angle(to.azimuth);
        match to.elevation {
            Some(e) => {
                let e = e.round().max(0.0);
                self.tell(&format!("W{azimuth:03} {e:03.0}"))
            }
            None => self.tell(&format!("M{azimuth:03}")),
        }
    }

    fn stop(&mut self) -> Result<()> {
        self.tell("S")
    }

    fn park(&mut self) -> Result<()> {
        Err(Error::Rejected)
    }
}

pub struct EasyComm {
    line: Line,
    protocol: Protocol,
    elevation: bool,
    /// It has told where it is at least once.
    tells: bool,
    /// Unanswered questions since the last answer.
    silent: u32,
}

/// The values of the words of an answer that begin with these letters. Only complete words count.
fn word(text: &str, name: &str) -> Option<f64> {
    let whole = &text[..text.rfind(char::is_whitespace)?];
    let mut words = whole.split_whitespace().rev();
    // Some say "AZnan" when a sensor fails, which is no direction.
    let number = |w: &str| w.strip_prefix(name)?.trim_start_matches('=').parse().ok();
    words.find_map(|w| number(w).filter(|n: &f64| n.is_finite()))
}

fn easycomm_position(answer: &[u8], elevation: bool) -> Option<Reading> {
    let text = String::from_utf8_lossy(answer);
    let up = word(&text, "EL");
    if elevation && up.is_none() {
        return None;
    }
    Some(Reading {
        azimuth: word(&text, "AZ")?,
        elevation: up.filter(|_| elevation),
        fault: None,
    })
}

/// What the error register of a SatNOGS rotator says.
fn fault(register: u32) -> &'static str {
    match register {
        2 => "its sensor fails",
        4 => "it does not find its home position",
        8 => "its motor fails",
        12 => "it is too hot",
        16 => "it was started anew",
        _ => "it reports a fault",
    }
}

impl EasyComm {
    pub fn connect(line: Line, protocol: Protocol, elevation: bool) -> Result<Self> {
        let mut link = Self {
            line,
            protocol,
            elevation,
            tells: false,
            silent: 0,
        };
        if protocol != Protocol::EasyComm1 {
            let end = Instant::now() + START;
            while !link.tells && Instant::now() < end {
                link.look()?;
            }
            // The third version always answers. The second need not, so it may still turn.
            if !link.tells && protocol == Protocol::EasyComm3 {
                return Err(lost("the controller does not answer"));
            }
        }
        Ok(link)
    }

    fn look(&mut self) -> Result<Option<Reading>> {
        let elevation = self.elevation;
        let question: &[u8] = if elevation { b"AZ EL\n" } else { b"AZ\n" };
        let read = |a: &[u8]| easycomm_position(a, elevation);
        let answer = self.line.ask(question, PATIENCE, read)?;
        self.tells |= answer.is_some();
        Ok(answer)
    }

    fn register(&mut self, name: &str) -> Result<Option<u32>> {
        let question = format!("{name}\n");
        let read = |a: &[u8]| word(&String::from_utf8_lossy(a), name);
        let answer = self.line.ask(question.as_bytes(), PATIENCE, read)?;
        Ok(answer.map(|n| n as u32))
    }
}

impl Link for EasyComm {
    fn read(&mut self) -> Result<Option<Reading>> {
        if !self.tells {
            return Ok(None);
        }
        let Some(mut reading) = self.look()? else {
            self.silent += 1;
            return match self.silent {
                0..3 => Ok(None),
                _ => Err(lost("the controller does not answer any more")),
            };
        };
        self.silent = 0;
        if self.protocol == Protocol::EasyComm3
            && self.register("GS")?.is_some_and(|status| status & 8 != 0)
        {
            reading.fault = Some(fault(self.register("GE")?.unwrap_or(0)).into());
        }
        Ok(Some(reading))
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let azimuth = to.azimuth;
        let words = match (self.protocol, to.elevation) {
            // The first version is one line in which nothing may be missing. There are no frequencies to tell.
            (Protocol::EasyComm1, e) => {
                format!("AZ{azimuth:.1} EL{:.1} UP0 FM DN0 FM", e.unwrap_or(0.0))
            }
            (_, Some(e)) => format!("AZ{azimuth:.1} EL{e:.1}"),
            (_, None) => format!("AZ{azimuth:.1}"),
        };
        self.line.send(format!("{words}\n").as_bytes())
    }

    fn stop(&mut self) -> Result<()> {
        match self.protocol {
            Protocol::EasyComm1 => Err(Error::Rejected),
            _ if self.elevation => self.line.send(b"SA SE\n"),
            _ => self.line.send(b"SA\n"),
        }
    }

    fn park(&mut self) -> Result<()> {
        match self.protocol {
            Protocol::EasyComm3 => self.line.send(b"PARK\n"),
            _ => Err(Error::Rejected),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yaesu(text: &str, elevation: bool) -> Option<(f64, Option<f64>)> {
        let reading = yaesu_position(text.as_bytes(), elevation)?.ok()?;
        Some((reading.azimuth, reading.elevation))
    }

    #[test]
    fn reads_both_series_of_yaesu() {
        assert_eq!(yaesu("+0120+0045\r\n", true), Some((120.0, Some(45.0))));
        assert_eq!(yaesu("AZ=120EL=045\r\n", true), Some((120.0, Some(45.0))));
        assert_eq!(yaesu("AZ=120  EL=045\r\n", true), Some((120.0, Some(45.0))));
        assert_eq!(yaesu("+0435\r\n", false), Some((435.0, None)));
        assert_eq!(yaesu("C2\r+0120+0045\r\n", true), Some((120.0, Some(45.0))));
        // The end is still missing.
        assert_eq!(yaesu("+0120+00", true), None);
        assert_eq!(yaesu("\r", true), None);
        assert!(yaesu_position(b"?>\r\n", true).unwrap().is_err());
    }

    #[test]
    fn angles_for_yaesu() {
        assert_eq!(yaesu_angle(-90.0), 270);
        assert_eq!(yaesu_angle(449.6), 450);
        assert_eq!(yaesu_angle(-0.3), 0);
    }

    #[test]
    fn reads_easycomm() {
        let read = |text: &str| easycomm_position(text.as_bytes(), true);
        let reading = read("AZ120.5 EL45.0\n").unwrap();
        assert_eq!((reading.azimuth, reading.elevation), (120.5, Some(45.0)));
        assert_eq!(read("AZ=12.0 EL=3.0\r\n").unwrap().azimuth, 12.0);
        assert_eq!(read("AZ-20.0\nEL-1.0\n").unwrap().azimuth, -20.0);
        assert!(read("AZ120.5 EL4").is_none());
        assert!(read("ALhot\n").is_none());
        // The last one is the newest.
        assert_eq!(read("AZ1.0 EL1.0\nAZ2.0 EL1.0\n").unwrap().azimuth, 2.0);
    }
}
