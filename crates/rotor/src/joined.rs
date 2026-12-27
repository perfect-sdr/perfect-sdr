// SPDX-License-Identifier: MPL-2.0

//! One or two controllers, used as one that counts real compass directions.

use crate::log::Log;
use crate::{Aim, Axes, Link, Reading, Result, Setup, open_link};

/// What has to be added to what the controller of the direction says, so that it counts from the left end to the right
/// one. For a controller that begins with 0 in the south, at the left end of -180°, that is -180° and not 180°.
fn shift(offset: f64, left: f64) -> f64 {
    let begins = |shift: f64| (left - shift).abs() < 45.0;
    let turns = [0.0, -360.0, 360.0, -720.0, 720.0];
    match offset == 0.0 {
        // It counts as the limits do, or tells the compass direction.
        true => 0.0,
        false => turns
            .map(|t| offset + t)
            .into_iter()
            .find(|s| begins(*s))
            .unwrap_or(offset),
    }
}

/// An elevation from a controller that counts like a compass.
fn below_the_horizon(elevation: f64) -> f64 {
    match elevation > 200.0 {
        true => elevation - 360.0,
        false => elevation,
    }
}

pub(crate) struct Joined {
    first: Box<dyn Link>,
    /// The controller of the elevation, if it is another one.
    second: Option<Box<dyn Link>>,
    offset: (f64, f64),
}

impl Joined {
    pub fn connect(setup: &Setup, log: &Log) -> Result<Self> {
        let limits = setup.limits;
        let offset = (shift(setup.offset.0, limits.left), setup.offset.1);
        let second = setup.second_address();
        let axes = match limits.elevation {
            Some(_) if second.is_none() => Axes::Both,
            _ => Axes::Azimuth,
        };
        // Some drivers have to count as their controller does.
        let shifted = crate::Limits {
            left: limits.left - offset.0,
            right: limits.right - offset.0,
            ..limits
        };
        Ok(Self {
            first: open_link(setup, &setup.address, axes, shifted, log.clone())?,
            second: match second {
                Some(address) => {
                    let (low, high) = limits.elevation.unwrap_or_default();
                    let shifted = crate::Limits {
                        left: low - offset.1,
                        right: high - offset.1,
                        elevation: None,
                    };
                    let log = log.of_elevation();
                    Some(open_link(setup, address, Axes::Elevation, shifted, log)?)
                }
                None => None,
            },
            offset,
        })
    }

    pub fn read(&mut self) -> Result<Option<Reading>> {
        let Some(mut reading) = self.first.read()? else {
            // The other one may still have to be steered.
            if let Some(second) = &mut self.second {
                second.read()?;
            }
            return Ok(None);
        };
        if let Some(second) = &mut self.second {
            let Some(up) = second.read()? else {
                return Ok(None);
            };
            reading.elevation = Some(below_the_horizon(up.elevation.unwrap_or(up.azimuth)));
            reading.fault = reading.fault.or(up.fault);
        }
        reading.azimuth += self.offset.0;
        reading.elevation = reading.elevation.map(|e| e + self.offset.1);
        Ok(Some(reading))
    }

    pub fn turn(&mut self, to: Aim) -> Result<()> {
        let elevation = to.elevation.map(|e| e - self.offset.1);
        let azimuth = to.azimuth - self.offset.0;
        match (&mut self.second, elevation) {
            (Some(second), Some(e)) => {
                let across = self.first.turn(Aim {
                    azimuth,
                    elevation: None,
                });
                // Most controllers that turn one thing call it the direction.
                across.and(second.turn(Aim {
                    azimuth: e,
                    elevation: Some(e),
                }))
            }
            _ => self.first.turn(Aim { azimuth, elevation }),
        }
    }

    /// The one also has to stop when the other cannot.
    fn both(&mut self, what: impl Fn(&mut dyn Link) -> Result<()>) -> Result<()> {
        let first = what(self.first.as_mut());
        let second = self.second.as_mut().map(|s| what(s.as_mut()));
        first.and(second.unwrap_or(Ok(())))
    }

    pub fn stop(&mut self) -> Result<()> {
        self.both(|link| link.stop())
    }

    pub fn park(&mut self) -> Result<()> {
        self.both(|link| link.park())
    }

    pub fn set_speed(&mut self, step: u8) -> Result<()> {
        self.both(|link| link.set_speed(step))
    }

    pub fn raw(&mut self, bytes: &[u8], to_second: bool) -> Result<()> {
        match &mut self.second {
            Some(second) if to_second => second.raw(bytes),
            _ => self.first.raw(bytes),
        }
    }

    pub fn is_steered(&self) -> bool {
        self.first.is_steered() || self.second.as_ref().is_some_and(|s| s.is_steered())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_where_the_controller_begins() {
        // Without an offset nothing changes, whatever the ends are.
        assert_eq!(shift(0.0, -180.0), 0.0);
        assert_eq!(shift(0.0, -360.0), 0.0);
        // It has 0 in the south, which is its left end.
        assert_eq!(shift(180.0, -180.0), -180.0);
        assert_eq!(shift(180.0, 180.0), 180.0);
        assert_eq!(shift(-180.0, -180.0), -180.0);
        // An antenna that sits a little askew.
        assert_eq!(shift(5.0, 0.0), 5.0);
        assert_eq!(shift(-5.0, 0.0), -5.0);
        assert_eq!(shift(5.0, -180.0), 5.0);
        assert_eq!(shift(-90.0, -90.0), -90.0);
        assert_eq!(shift(90.0, -270.0), -270.0);
    }
}
