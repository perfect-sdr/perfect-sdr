// SPDX-License-Identifier: MPL-2.0

//! How far a rotator can turn. Its azimuth counts on beyond north: a rotator that turns from 0° to 450° reaches 30° in
//! two places, and one with its stop in the south goes from -180° to 180°.

/// Where a rotator points or has to point, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    /// As the rotator counts, within its [`Limits`].
    pub azimuth: f64,
    /// Above 90° the antenna looks backwards over the top. `None` for a rotator without elevation.
    pub elevation: Option<f64>,
}

impl Aim {
    /// The direction in which the antenna looks: azimuth from 0 to 360 and elevation up to 90.
    pub fn looks(&self) -> (f64, f64) {
        match self.elevation {
            Some(e) if e > 90.0 => ((self.azimuth + 180.0).rem_euclid(360.0), 180.0 - e),
            e => (self.azimuth.rem_euclid(360.0), e.unwrap_or(0.0)),
        }
    }

    /// How far each axis has to turn to get there.
    pub(crate) fn turn_to(&self, other: &Self) -> (f64, f64) {
        let up = other.elevation.unwrap_or(0.0) - self.elevation.unwrap_or(0.0);
        (other.azimuth - self.azimuth, up)
    }

    /// Whether both axes are closer than this.
    pub fn is_near(&self, other: &Self, degrees: f64) -> bool {
        let (across, up) = self.turn_to(other);
        across.abs() < degrees && up.abs() < degrees
    }
}

/// The ends of a rotator in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub left: f64,
    pub right: f64,
    /// Lowest and highest elevation, `None` without this axis.
    pub elevation: Option<(f64, f64)>,
}

impl Limits {
    /// Says what is wrong with them.
    pub fn check(&self) -> Result<(), String> {
        let turn = self.right - self.left;
        if !(-360.0..=720.0).contains(&self.left) || !(-360.0..=720.0).contains(&self.right) {
            return Err("The ends of the rotator must be between -360° and 720°".into());
        }
        // Two full turns are more than any rotator with a cable has.
        if turn <= 0.0 || turn > 720.0 {
            return Err("The right end of the rotator must be beyond the left one".into());
        }
        match self.elevation {
            Some((low, high)) if !(low < high && low >= -90.0 && high <= 180.0) => Err(
                "The lowest elevation must be below the highest one, which can be up to 180°"
                    .into(),
            ),
            _ => Ok(()),
        }
    }

    /// Whether the antenna can go over the top and look backwards.
    pub fn flips(&self) -> bool {
        self.elevation.is_some_and(|e| e.1 >= 170.0)
    }

    /// The places of the rotator that look into this direction, from left to right.
    pub fn places(&self, azimuth: f64) -> impl Iterator<Item = f64> + use<> {
        let first = self.left + (azimuth - self.left).rem_euclid(360.0);
        let right = self.right;
        (0..3)
            .map(move |i| first + f64::from(i) * 360.0)
            .take_while(move |a| *a <= right + 1e-9)
    }

    /// The place for this direction with the shortest way from where the rotator is.
    pub fn nearest(&self, azimuth: f64, from: Option<f64>) -> Option<f64> {
        // Without knowing better the middle leaves the most room to both sides.
        let from = from.unwrap_or((self.left + self.right) / 2.0);
        let way = |a: &f64| (a - from).abs();
        self.places(azimuth)
            .min_by(|a, b| way(a).total_cmp(&way(b)))
    }

    /// The same for an antenna that works to both sides: the place for this direction or for the opposite one, whichever is
    /// nearer.
    pub fn nearest_of_both(&self, azimuth: f64, from: Option<f64>) -> Option<f64> {
        let front = self.nearest(azimuth, from);
        let back = self.nearest(azimuth + 180.0, from);
        // Without knowing where it is there is no nearer one.
        let Some(from) = from.or(front) else {
            return back;
        };
        let way = |a: f64| (a - from).abs();
        match (front, back) {
            (Some(front), Some(back)) if way(back) < way(front) - 1e-9 => Some(back),
            (front, back) => front.or(back),
        }
    }

    /// The end that is closest to a direction that the rotator does not reach.
    pub(crate) fn closest_end(&self, azimuth: f64) -> f64 {
        let beside = |end: f64| ((azimuth - end + 180.0).rem_euclid(360.0) - 180.0).abs();
        match beside(self.left) <= beside(self.right) {
            true => self.left,
            false => self.right,
        }
    }

    /// Where to turn for a direction, and why that cannot be. The elevation is left out by a rotator without one.
    pub fn aim(
        &self,
        azimuth: f64,
        elevation: Option<f64>,
        from: Option<Aim>,
    ) -> Result<Aim, String> {
        if !azimuth.is_finite() || elevation.is_some_and(|e| !e.is_finite()) {
            return Err("This is no direction".into());
        }
        let azimuth = self
            .nearest(azimuth, from.map(|f| f.azimuth))
            .ok_or_else(|| {
                format!(
                    "The rotator does not reach {:.0}°",
                    azimuth.rem_euclid(360.0)
                )
            })?;
        let elevation = match (self.elevation, elevation) {
            (None, _) => None,
            (Some((low, high)), Some(e)) => {
                if !(low..=high).contains(&e) {
                    return Err(format!(
                        "The rotator does not reach an elevation of {e:.0}°"
                    ));
                }
                Some(e)
            }
            // Only the direction was asked for, so the elevation stays.
            (Some((low, high)), None) => {
                let now = from.and_then(|f| f.elevation).unwrap_or(0.0);
                Some(now.clamp(low, high))
            }
        };
        Ok(Aim { azimuth, elevation })
    }

    /// The same place counted as this rotator counts. Some controllers only tell the compass direction.
    pub(crate) fn counted(&self, azimuth: f64, before: Option<f64>) -> f64 {
        if (self.left - 5.0..=self.right + 5.0).contains(&azimuth) {
            return azimuth;
        }
        self.nearest(azimuth, before).unwrap_or(azimuth)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAESU: Limits = Limits {
        left: 0.0,
        right: 450.0,
        elevation: Some((0.0, 180.0)),
    };
    const FULL: Limits = Limits {
        left: 0.0,
        right: 360.0,
        elevation: None,
    };
    const SOUTH: Limits = Limits {
        left: -180.0,
        right: 180.0,
        elevation: None,
    };

    fn at(azimuth: f64) -> Option<Aim> {
        Some(Aim {
            azimuth,
            elevation: None,
        })
    }

    #[test]
    fn takes_the_shorter_way() {
        let turn = |from, to| YAESU.aim(to, None, at(from)).unwrap().azimuth;
        assert_eq!(turn(350.0, 30.0), 390.0);
        assert_eq!(turn(100.0, 30.0), 30.0);
        // There is no place beyond 450°.
        assert_eq!(turn(440.0, 100.0), 100.0);
        assert_eq!(SOUTH.aim(270.0, None, at(0.0)).unwrap().azimuth, -90.0);
        assert_eq!(SOUTH.aim(180.0, None, at(90.0)).unwrap().azimuth, 180.0);
        assert_eq!(SOUTH.aim(180.0, None, at(-90.0)).unwrap().azimuth, -180.0);
    }

    #[test]
    fn stays_within_the_limits() {
        let narrow = Limits {
            left: 20.0,
            right: 200.0,
            elevation: Some((5.0, 80.0)),
        };
        assert!(narrow.aim(300.0, None, None).is_err());
        assert!(narrow.aim(100.0, Some(2.0), None).is_err());
        assert!(narrow.aim(100.0, Some(85.0), None).is_err());
        assert!(narrow.aim(f64::NAN, None, None).is_err());
        assert_eq!(
            narrow.aim(100.0, None, None).unwrap().elevation,
            Some(5.0),
            "only the direction was asked for"
        );
        assert_eq!(SOUTH.aim(10.0, Some(50.0), None).unwrap().elevation, None);
        assert_eq!(narrow.closest_end(350.0), 20.0);
        assert_eq!(narrow.closest_end(230.0), 200.0);
    }

    #[test]
    fn an_antenna_that_works_to_both_sides_turns_less() {
        let turn = |from: f64, to| FULL.nearest_of_both(to, Some(from));
        assert_eq!(turn(10.0, 200.0), Some(20.0));
        assert_eq!(turn(10.0, 90.0), Some(90.0));
        assert_eq!(turn(20.0, 109.0), Some(109.0));
        assert_eq!(turn(350.0, 100.0), Some(280.0));
        // Both are the same way, so the front it is.
        assert_eq!(turn(180.0, 90.0), Some(90.0));
        assert_eq!(FULL.nearest_of_both(200.0, None), Some(200.0));
        // One of them is out of reach.
        let half = Limits {
            right: 180.0,
            ..FULL
        };
        assert_eq!(half.nearest_of_both(300.0, None), Some(120.0));
        assert_eq!(half.nearest_of_both(300.0, Some(10.0)), Some(120.0));
    }

    #[test]
    fn wrong_limits_are_refused() {
        let with = |left, right, elevation| Limits {
            left,
            right,
            elevation,
        };
        assert!(with(0.0, 360.0, None).check().is_ok());
        assert!(with(-180.0, 540.0, Some((-10.0, 180.0))).check().is_ok());
        for wrong in [
            with(90.0, 90.0, None),
            with(200.0, 100.0, None),
            with(-1000.0, 0.0, None),
            with(f64::NAN, 360.0, None),
            with(0.0, 360.0, Some((90.0, 0.0))),
            with(0.0, 360.0, Some((0.0, 200.0))),
        ] {
            assert!(wrong.check().is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn an_antenna_over_the_top_looks_backwards() {
        let aim = |azimuth, e| Aim {
            azimuth,
            elevation: Some(e),
        };
        assert_eq!(aim(30.0, 170.0).looks(), (210.0, 10.0));
        assert_eq!(aim(400.0, 20.0).looks(), (40.0, 20.0));
    }

    #[test]
    fn counts_like_the_rotator() {
        assert_eq!(SOUTH.counted(270.0, None), -90.0);
        assert_eq!(YAESU.counted(400.0, None), 400.0);
        assert_eq!(YAESU.counted(-90.0, None), 270.0);
    }
}
