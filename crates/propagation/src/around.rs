// SPDX-License-Identifier: MPL-2.0

//! The map around a station: every direction and distance from it is right, so it shows where to turn an antenna.
//!
//! Places on the map count from its middle. The edge, one unit away, is the opposite side of the earth.

use std::f64::consts::PI;

use crate::{Point, angle};

/// Direction in which one starts for the shortest way, 0 to 360, north is 0.
pub fn bearing(from: Point, to: Point) -> f64 {
    let (a, b) = (from.0.to_radians(), to.0.to_radians());
    let turn = (to.1 - from.1).to_radians();
    let east = turn.sin() * b.cos();
    let north = a.cos() * b.sin() - a.sin() * b.cos() * turn.cos();
    east.atan2(north).to_degrees().rem_euclid(360.0)
}

/// The place one reaches so many km away in this direction.
pub fn beyond(from: Point, bearing: f64, km: f64) -> Point {
    let (far, bearing) = (km / crate::EARTH, bearing.to_radians());
    let a = from.0.to_radians();
    let latitude = (a.sin() * far.cos() + a.cos() * far.sin() * bearing.cos())
        .clamp(-1.0, 1.0)
        .asin();
    let turn = (bearing.sin() * far.sin() * a.cos()).atan2(far.cos() - a.sin() * latitude.sin());
    let longitude = (from.1 + turn.to_degrees() + 540.0).rem_euclid(360.0) - 180.0;
    (latitude.to_degrees(), longitude)
}

/// Points on the way in this direction, up to so many km. Beyond 20 015 km it comes back on the other side.
pub fn beam(from: Point, bearing: f64, km: f64) -> Vec<Point> {
    let steps = (km / 300.0).ceil().max(1.0) as usize;
    (0..=steps)
        .map(|i| beyond(from, bearing, km * i as f64 / steps as f64))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Around {
    pub home: Point,
    /// What is at the top, in degrees. North is 0, and 180 suits the south of the earth.
    pub top: f64,
}

impl Around {
    pub fn new(home: Point) -> Self {
        Self { home, top: 0.0 }
    }

    /// Where a place is: to the right and down, at most 1 from the middle.
    pub fn at(&self, place: Point) -> (f64, f64) {
        let far = angle(self.home, place) / PI;
        let (sin, cos) = (bearing(self.home, place) - self.top)
            .to_radians()
            .sin_cos();
        (far * sin, -far * cos)
    }

    /// The place there, or nothing outside of the map.
    pub fn place(&self, (x, y): (f64, f64)) -> Option<Point> {
        let far = x.hypot(y);
        let bearing = self.bearing((x, y));
        (far <= 1.0).then(|| beyond(self.home, bearing, far * PI * crate::EARTH))
    }

    /// The direction of something on the map.
    pub fn bearing(&self, (x, y): (f64, f64)) -> f64 {
        (x.atan2(-y).to_degrees() + self.top).rem_euclid(360.0)
    }

    /// The opposite side of the earth, which is the whole edge of the map.
    pub fn opposite(&self) -> Point {
        let longitude = (self.home.1 + 360.0).rem_euclid(360.0) - 180.0;
        (-self.home.0, longitude)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distance;

    const FRANKFURT: Point = (50.03, 8.57);

    #[test]
    fn knows_directions() {
        for (to, expected) in [
            ((60.0, 8.57), 0.0),
            ((40.0, 8.57), 180.0),
            ((35.76, 140.39), 37.0),
            ((40.64, -73.78), 294.0),
        ] {
            let found = bearing(FRANKFURT, to);
            assert!((found - expected).abs() < 1.5, "{to:?}: {found}");
            let there = beyond(FRANKFURT, found, distance(FRANKFURT, to));
            assert!(distance(there, to) < 0.1, "{there:?}");
        }
    }

    #[test]
    fn finds_a_place_again() {
        for top in [0.0, 30.0, 180.0] {
            for home in [FRANKFURT, (-33.9, 151.2), (0.0, 179.0)] {
                let map = Around { home, top };
                for place in [(10.0, 20.0), (-60.0, -170.0), (89.0, 0.0), (51.0, 9.0)] {
                    let at = map.at(place);
                    assert!(at.0.hypot(at.1) <= 1.0);
                    assert!(distance(map.place(at).unwrap(), place) < 0.1);
                    let turn = map.bearing(at) - bearing(home, place);
                    assert!((turn + 180.0).rem_euclid(360.0) - 180.0 < 1e-6);
                }
            }
        }
        let map = Around::new(FRANKFURT);
        assert_eq!(map.place((0.9, 0.9)), None);
        assert!((distance(map.opposite(), FRANKFURT) - 20_015.0).abs() < 1.0);
        // North is up, east is right.
        assert!(map.at((70.0, 8.57)).1 < 0.0 && map.at((50.0, 40.0)).0 > 0.0);
    }

    #[test]
    fn a_beam_goes_around_the_earth() {
        let way = beam(FRANKFURT, 37.0, 40_030.0);
        assert!(distance(way[way.len() - 1], FRANKFURT) < 5.0);
        assert!(way.iter().any(|p| distance(*p, (35.76, 140.39)) < 300.0));
    }
}
