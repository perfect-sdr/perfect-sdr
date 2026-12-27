// SPDX-License-Identifier: MPL-2.0

//! The DCU-1 of Hy-Gain and the controllers that took over its commands.
//!
//! Sources: the manuals of the Hy-Gain DCU-1 and DCU-3, which cannot tell where the antenna is; the "Rotor-EZ Rotator
//! Control Protocol" of Idiom Press; the manuals of the RC1-H and YRC-1; appendix 4 of the ERC-DUO manual; and appendix F
//! of the manual of the Green Heron RT-21, which adds tenths of a degree. The RC2800PRKX2SU of M2 has commands of the same
//! kind, described in its manual under "Software commands".

use crate::line::Line;
use crate::text::{PATIENCE, first, silence, surely};
use crate::{Aim, Link, Protocol, Reading, Result};

pub struct Dcu {
    line: Line,
    protocol: Protocol,
    /// It has told where it is at least once.
    tells: bool,
}

/// The three digits of a direction. Idiom Press and ERC answer ";120", Green Heron "120;".
fn whole(answer: &[u8]) -> Option<f64> {
    let digits = |part: &&[u8]| part.len() == 3 && part.iter().all(u8::is_ascii_digit);
    let mut parts = answer.split(|b| !b.is_ascii_digit());
    let found = std::str::from_utf8(parts.find(digits)?).ok()?;
    found.parse().ok()
}

/// The last answer that is over, without its semicolon.
fn last_answer(answer: &[u8]) -> Option<&str> {
    let end = answer.iter().rposition(|b| *b == b';')?;
    let start = answer[..end].iter().rposition(|b| *b == b';');
    std::str::from_utf8(&answer[start.map_or(0, |s| s + 1)..end]).ok()
}

/// "120.5;", with a mark before it.
fn tenths(answer: &[u8]) -> Option<Reading> {
    let text = last_answer(answer)?;
    let text = text.trim_matches(|c: char| c.is_control() || c == ' ');
    let azimuth: f64 = text.parse().ok()?;
    // Without the point it is the end of something else.
    text.contains('.').then(|| Reading::of_azimuth(azimuth))
}

/// The name of the controller, how it is, and the direction, such as "0S-12.5;".
fn m2(answer: &[u8]) -> Option<Reading> {
    let text: String = last_answer(answer)?
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control() && *c != ',')
        .collect();
    let state = text.chars().nth(1)?;
    let fault = match state {
        'S' | 'R' => None,
        'C' => Some("it is being calibrated"),
        'O' => Some("it is set to be used by hand"),
        'E' => Some("it reports a fault"),
        _ => return None,
    };
    Some(Reading {
        fault: fault.map(Into::into),
        ..Reading::of_azimuth(text.get(2..)?.parse().ok()?)
    })
}

/// Tells to turn. Some only turn with the second command, and all others know it too.
fn command(protocol: Protocol, azimuth: f64) -> String {
    match protocol {
        Protocol::GreenHeron => {
            let tenth = (azimuth * 10.0).round().rem_euclid(3600.0) / 10.0;
            format!("AP1{tenth:05.1};AM1;")
        }
        // This one counts to the left of 0 if its middle is in the north.
        Protocol::M2Prkx => {
            let sign = if azimuth <= -0.05 { "-" } else { "" };
            format!("AP1{sign}{:05.1}\r;", azimuth.abs())
        }
        _ => format!("AP1{:03.0};AM1;", azimuth.round().rem_euclid(360.0)),
    }
}

impl Dcu {
    pub fn connect(line: Line, protocol: Protocol) -> Result<Self> {
        let mut link = Self {
            line,
            protocol,
            tells: false,
        };
        link.tells = first(|| link.look())?.is_some();
        match link.tells || protocol == Protocol::Dcu1 {
            true => Ok(link),
            false => Err(silence()),
        }
    }

    fn look(&mut self) -> Result<Option<Reading>> {
        let line = &mut self.line;
        match self.protocol {
            Protocol::GreenHeron => line.ask(b"BI1;", PATIENCE, tenths),
            Protocol::M2Prkx => line.ask(b"BI1;", PATIENCE, m2),
            _ => line.ask(b"AI1;", PATIENCE, |a| whole(a).map(Reading::of_azimuth)),
        }
    }
}

impl Link for Dcu {
    fn line(&mut self) -> Option<&mut Line> {
        Some(&mut self.line)
    }

    fn read(&mut self) -> Result<Option<Reading>> {
        match self.tells {
            true => surely(|| self.look()).map(Some),
            false => Ok(None),
        }
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let command = command(self.protocol, to.azimuth);
        self.line.send(command.as_bytes())
    }

    fn stop(&mut self) -> Result<()> {
        self.line.send(b";")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_the_manuals_say() {
        let write = |protocol, azimuth| command(protocol, azimuth);
        // "009" and not "9".
        assert_eq!(write(Protocol::Dcu1, 9.0), "AP1009;AM1;");
        assert_eq!(write(Protocol::Dcu1, 359.7), "AP1000;AM1;");
        assert_eq!(write(Protocol::Dcu1, -90.0), "AP1270;AM1;");
        assert_eq!(write(Protocol::GreenHeron, 80.25), "AP1080.3;AM1;");
        assert_eq!(write(Protocol::GreenHeron, 359.97), "AP1000.0;AM1;");
        assert_eq!(write(Protocol::M2Prkx, -45.0), "AP1-045.0\r;");
        assert_eq!(write(Protocol::M2Prkx, 5.5), "AP1005.5\r;");
    }

    #[test]
    fn reads_every_kind_of_answer() {
        assert_eq!(whole(b";120"), Some(120.0));
        assert_eq!(whole(b"005;"), Some(5.0));
        assert_eq!(whole(b"AI1;\r\n;359"), Some(359.0));
        assert_eq!(whole(b";12"), None);
        let at = |r: Option<Reading>| r.map(|r| r.azimuth);
        assert_eq!(at(tenths(b"\x01120.5;")), Some(120.5));
        assert_eq!(at(tenths(b"120.5;")), Some(120.5));
        assert_eq!(at(tenths(b"120.")), None);
        assert_eq!(at(m2(b"0S180.0;")), Some(180.0));
        assert_eq!(at(m2(b"A, R, -12.5;")), Some(-12.5));
        assert_eq!(at(m2(b"0X180.0;")), None);
        assert!(m2(b"0E10.0;").unwrap().fault.is_some());
    }
}
