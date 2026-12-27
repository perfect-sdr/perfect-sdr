// SPDX-License-Identifier: MPL-2.0

//! Controllers that are spoken to in letters: the GS-232 of Yaesu, as its manual describes it, and EasyComm.
//!
//! EasyComm 1 and 2 are written down at <https://www.amsat.org/amsat/ftp/software/win32/wisp/easycomm.txt>. What is
//! called EasyComm 3 are the commands that the firmware of the SatNOGS rotators has besides.

use std::time::{Duration, Instant};

use crate::line::Line;
use crate::{Aim, Axes, Error, Link, Protocol, Reading, Result, lost};

/// How long a controller may take to answer.
pub(crate) const PATIENCE: Duration = Duration::from_millis(900);
/// Many controllers start anew when their serial port is opened, and hear nothing meanwhile.
pub(crate) const START: Duration = Duration::from_secs(4);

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

/// Asks again and again until a controller that has just begun to work answers.
pub(crate) fn first<T>(mut look: impl FnMut() -> Result<Option<T>>) -> Result<Option<T>> {
    let end = Instant::now() + START;
    loop {
        match look()? {
            None if Instant::now() < end => {}
            found => return Ok(found),
        }
    }
}

/// A position from a controller that has to answer. One lost answer is no reason to give up.
pub(crate) fn surely<T>(mut look: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    for _ in 0..3 {
        if let Some(found) = look()? {
            return Ok(found);
        }
    }
    Err(silence())
}

pub(crate) fn silence() -> Error {
    lost("the controller does not answer")
}

pub struct Yaesu {
    line: Line,
    elevation: bool,
    /// It has no wire back, or an old one that only listens.
    silent: bool,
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
    pub fn connect(line: Line, elevation: bool, silent: bool) -> Result<Self> {
        let mut link = Self {
            line,
            elevation,
            silent,
        };
        if !silent {
            first(|| link.look())?.ok_or_else(silence)?;
        }
        Ok(link)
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
        // The answer to a command that worked is nothing but the end of a line, and not all give it.
        self.line
            .tell(format!("{command}\r").as_bytes(), |a| a.contains(&b'?'))
    }
}

impl Link for Yaesu {
    fn line(&mut self) -> Option<&mut Line> {
        Some(&mut self.line)
    }

    fn read(&mut self) -> Result<Option<Reading>> {
        if self.silent {
            return Ok(None);
        }
        surely(|| self.look()).map(Some)
    }

    /// Only the direction has speeds.
    fn set_speed(&mut self, step: u8) -> Result<()> {
        self.tell(&format!("X{step}"))
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let azimuth = yaesu_angle(to.azimuth);
        match to.elevation.filter(|_| self.elevation) {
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
}

pub struct EasyComm {
    line: Line,
    protocol: Protocol,
    axes: Axes,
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

fn easycomm_position(answer: &[u8], axes: Axes) -> Option<Reading> {
    let text = String::from_utf8_lossy(answer);
    Some(Reading {
        azimuth: match axes {
            Axes::Elevation => 0.0,
            _ => word(&text, "AZ")?,
        },
        elevation: match axes {
            Axes::Azimuth => None,
            _ => Some(word(&text, "EL")?),
        },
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
    pub fn connect(line: Line, protocol: Protocol, axes: Axes) -> Result<Self> {
        let mut link = Self {
            line,
            protocol,
            axes,
            tells: false,
            silent: 0,
        };
        if protocol != Protocol::EasyComm1 {
            first(|| link.look())?;
            // The third version always answers. The second need not, so it may still turn.
            if !link.tells && protocol == Protocol::EasyComm3 {
                return Err(silence());
            }
        }
        Ok(link)
    }

    fn look(&mut self) -> Result<Option<Reading>> {
        let axes = self.axes;
        let question: &[u8] = match axes {
            Axes::Azimuth => b"AZ\n",
            Axes::Elevation => b"EL\n",
            Axes::Both => b"AZ EL\n",
        };
        let read = |a: &[u8]| easycomm_position(a, axes);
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
    fn line(&mut self) -> Option<&mut Line> {
        Some(&mut self.line)
    }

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
            (_, Some(e)) if self.axes == Axes::Elevation => format!("EL{e:.1}"),
            (_, Some(e)) => format!("AZ{azimuth:.1} EL{e:.1}"),
            (_, None) => format!("AZ{azimuth:.1}"),
        };
        self.line.send(format!("{words}\n").as_bytes())
    }

    fn stop(&mut self) -> Result<()> {
        match self.protocol {
            Protocol::EasyComm1 => Err(Error::Rejected),
            _ => self.line.send(match self.axes {
                Axes::Azimuth => b"SA\n",
                Axes::Elevation => b"SE\n",
                Axes::Both => b"SA SE\n",
            }),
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
        let read = |text: &str| easycomm_position(text.as_bytes(), Axes::Both);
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
