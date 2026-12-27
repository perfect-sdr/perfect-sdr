// SPDX-License-Identifier: MPL-2.0

//! Where to turn the antenna.

/// The way from one place to another over the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    pub km: f64,
    /// Degrees from north over east.
    pub bearing: f64,
}

impl Way {
    /// The other way around the world.
    pub fn long(self) -> Self {
        Self {
            km: 40_030.0 - self.km,
            bearing: (self.bearing + 180.0) % 360.0,
        }
    }
}

/// The short way between two places with latitude and longitude in degrees, north and east positive.
pub fn way(from: (f64, f64), to: (f64, f64)) -> Way {
    let (a, b) = (from.0.to_radians(), to.0.to_radians());
    let east = (to.1 - from.1).to_radians();
    let y = east.sin() * b.cos();
    let x = a.cos() * b.sin() - a.sin() * b.cos() * east.cos();
    let up = a.sin() * b.sin() + a.cos() * b.cos() * east.cos();
    Way {
        km: y.hypot(x).atan2(up) * 6371.0,
        bearing: (y.atan2(x).to_degrees() + 360.0) % 360.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_both_ways() {
        let (berlin, new_york) = ((52.5, 13.4), (40.7, -74.0));
        let short = way(berlin, new_york);
        assert!((short.km - 6385.0).abs() < 20.0, "{short:?}");
        assert!((short.bearing - 296.0).abs() < 1.0, "{short:?}");
        let long = short.long();
        assert!((long.bearing - 116.0).abs() < 1.0 && long.km > 33_000.0);
        assert_eq!(way(berlin, berlin).km, 0.0);
        assert!((way((0.0, 0.0), (0.0, 180.0)).km - 20_015.0).abs() < 1.0);
    }
}
