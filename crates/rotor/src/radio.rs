// SPDX-License-Identifier: MPL-2.0

//! A rotator that is plugged into a transceiver of Yaesu, turned with the command RO of the "CAT Operation Reference Book"
//! of the FT-2000, FTDX5000 and FTDX9000.
//!
//! The radio only knows left, right and stop, so this watches the direction and stops at the right moment. It also stops
//! when the connection ends, or when the antenna does not go where it should.

use std::time::{Duration, Instant};

use crate::line::Line;
use crate::text::{PATIENCE, first, silence, surely};
use crate::{Aim, Limits, Link, Reading, Result};

const STOP: &[u8] = b"RO0;";
const LEFT: &[u8] = b"RO1;";
const RIGHT: &[u8] = b"RO2;";

/// It stops when it is this close, in degrees.
const NEAR: f64 = 1.0;
/// Something is wrong if it has not come closer for this long.
const STUCK: Duration = Duration::from_secs(8);

struct Goal {
    azimuth: f64,
    right: bool,
    /// The closest it has been, and since when.
    closest: (f64, Instant),
}

pub struct Radio {
    line: Line,
    /// As the radio counts.
    limits: Limits,
    at: Option<f64>,
    goal: Option<Goal>,
    fault: Option<String>,
}

/// "RO0123050;" says that it stands at 123° and would turn with half speed. Returns whether it turns, and where it is.
fn position(answer: &[u8]) -> Option<(bool, f64)> {
    let text = String::from_utf8_lossy(answer);
    text.split_inclusive(';').rev().find_map(|part| {
        let digits = part.trim().strip_prefix("RO")?.strip_suffix(';')?;
        if digits.len() != 7 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some((!digits.starts_with('0'), digits[1..4].parse().ok()?))
    })
}

impl Radio {
    pub fn connect(line: Line, limits: Limits) -> Result<Self> {
        let mut link = Self {
            line,
            limits,
            at: None,
            goal: None,
            fault: None,
        };
        first(|| link.look())?.ok_or_else(silence)?;
        Ok(link)
    }

    fn look(&mut self) -> Result<Option<(bool, f64)>> {
        let found = self.line.ask(b"RO;", PATIENCE, position)?;
        Ok(found.map(|(turns, azimuth)| {
            let azimuth = self.limits.counted(azimuth, self.at);
            self.at = Some(azimuth);
            (turns, azimuth)
        }))
    }

    /// Stops if it has arrived or something is wrong.
    fn watch(&mut self, turns: bool, azimuth: f64) -> Result<()> {
        let Some(goal) = &mut self.goal else {
            return Ok(());
        };
        let left = match goal.right {
            true => goal.azimuth - azimuth,
            false => azimuth - goal.azimuth,
        };
        let now = Instant::now();
        if left <= goal.closest.0 - 1.0 {
            goal.closest = (left, now);
        }
        // It needs a moment until it says that it turns.
        let by_hand = !turns && now > goal.closest.1 + Duration::from_secs(2);
        let wrong_way = left > goal.closest.0 + 10.0;
        let stuck = now > goal.closest.1 + STUCK;
        if left > NEAR && (by_hand || wrong_way || stuck) {
            self.fault = Some("it does not turn as it should, so it was stopped".into());
            return self.stop();
        }
        match left <= NEAR {
            true => self.stop(),
            false => Ok(()),
        }
    }
}

impl Link for Radio {
    fn line(&mut self) -> Option<&mut Line> {
        Some(&mut self.line)
    }

    fn read(&mut self) -> Result<Option<Reading>> {
        let (turns, azimuth) = surely(|| self.look())?;
        self.watch(turns, azimuth)?;
        Ok(Some(Reading {
            fault: self.fault.clone(),
            ..Reading::of_azimuth(azimuth)
        }))
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let (_, azimuth) = surely(|| self.look())?;
        self.fault = None;
        let way = to.azimuth - azimuth;
        if way.abs() <= NEAR {
            return self.stop();
        }
        let right = way > 0.0;
        // It must not change its direction at once.
        if self.goal.as_ref().is_some_and(|g| g.right != right) {
            self.line.send(STOP)?;
            std::thread::sleep(Duration::from_millis(500));
        }
        self.goal = Some(Goal {
            azimuth: to.azimuth,
            right,
            closest: (way.abs(), Instant::now()),
        });
        self.line.send(if right { RIGHT } else { LEFT })
    }

    fn stop(&mut self) -> Result<()> {
        // Until this has worked, the end of the connection stops it.
        self.line.send(STOP)?;
        self.goal = None;
        Ok(())
    }

    fn is_steered(&self) -> bool {
        self.goal.is_some()
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        if self.goal.is_some() {
            let _ = self.line.send(STOP);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_answer_of_the_radio() {
        assert_eq!(position(b"RO0123050;"), Some((false, 123.0)));
        assert_eq!(position(b"RO2450100;"), Some((true, 450.0)));
        assert_eq!(position(b"RO0123050;RO1122050;RO11"), Some((true, 122.0)));
        assert_eq!(position(b"?;"), None);
        assert_eq!(position(b"RO1;"), None);
    }
}
