// SPDX-License-Identifier: MPL-2.0

//! The sun and the moon, good to a few hundredths of a degree: Meeus, Astronomical Algorithms, chapters 25 and 47, with the
//! largest terms.

use crate::{Motion, Orbit, Position, sidereal};

/// An astronomical unit in km.
const UNIT: f64 = 149_597_870.7;

/// Length in units of 0.000001 degrees and distance in m: how often the four angles go in, and what for.
const LENGTH: [([i32; 4], f64, f64); 27] = [
    ([0, 0, 1, 0], 6_288_774.0, -20_905_355.0),
    ([2, 0, -1, 0], 1_274_027.0, -3_699_111.0),
    ([2, 0, 0, 0], 658_314.0, -2_955_968.0),
    ([0, 0, 2, 0], 213_618.0, -569_925.0),
    ([0, 1, 0, 0], -185_116.0, 48_888.0),
    ([0, 0, 0, 2], -114_332.0, -3_149.0),
    ([2, 0, -2, 0], 58_793.0, 246_158.0),
    ([2, -1, -1, 0], 57_066.0, -152_138.0),
    ([2, 0, 1, 0], 53_322.0, -170_733.0),
    ([2, -1, 0, 0], 45_758.0, -204_586.0),
    ([0, 1, -1, 0], -40_923.0, -129_620.0),
    ([1, 0, 0, 0], -34_720.0, 108_743.0),
    ([0, 1, 1, 0], -30_383.0, 104_755.0),
    ([2, 0, 0, -2], 15_327.0, 10_321.0),
    ([0, 0, 1, 2], -12_528.0, 0.0),
    ([0, 0, 1, -2], 10_980.0, 79_661.0),
    ([4, 0, -1, 0], 10_675.0, -34_782.0),
    ([0, 0, 3, 0], 10_034.0, -23_210.0),
    ([4, 0, -2, 0], 8_548.0, -21_636.0),
    ([2, 1, -1, 0], -7_888.0, 24_208.0),
    ([2, 1, 0, 0], -6_766.0, 30_824.0),
    ([1, 0, -1, 0], -5_163.0, -8_379.0),
    ([1, 1, 0, 0], 4_987.0, -16_675.0),
    ([2, -1, 1, 0], 4_036.0, -12_831.0),
    ([2, 0, 2, 0], 3_994.0, -10_445.0),
    ([4, 0, 0, 0], 3_861.0, -11_650.0),
    ([2, 0, -3, 0], 3_665.0, 14_403.0),
];

/// The same for the height over the ecliptic.
const HEIGHT: [([i32; 4], f64); 13] = [
    ([0, 0, 0, 1], 5_128_122.0),
    ([0, 0, 1, 1], 280_602.0),
    ([0, 0, 1, -1], 277_693.0),
    ([2, 0, 0, -1], 173_237.0),
    ([2, 0, -1, 1], 55_413.0),
    ([2, 0, -1, -1], 46_271.0),
    ([2, 0, 0, 1], 32_573.0),
    ([0, 0, 2, 1], 17_198.0),
    ([2, 0, 1, -1], 9_266.0),
    ([0, 0, 2, -1], 8_822.0),
    ([2, -1, 0, -1], 8_216.0),
    ([2, 0, -2, -1], 4_324.0),
    ([2, 0, 1, 1], 4_200.0),
];

/// Centuries since noon on 1 January 2000. The clocks of the earth are about 70 s behind the even time that this wants.
fn centuries(time: f64) -> f64 {
    (time + 70.0 - 946_728_000.0) / 86_400.0 / 36_525.0
}

/// Length and height over the ecliptic in degrees and the distance in km.
pub(crate) fn sun(time: f64) -> [f64; 3] {
    let t = centuries(time);
    let mean = 280.466_46 + 36_000.769_83 * t;
    let anomaly = (357.529_11 + 35_999.050_29 * t).to_radians();
    let center = (1.914_602 - 0.004_817 * t) * anomaly.sin()
        + 0.019_993 * (2.0 * anomaly).sin()
        + 0.000_289 * (3.0 * anomaly).sin();
    let eccentricity = 0.016_708_634 - 0.000_042_037 * t;
    let angle = anomaly + center.to_radians();
    let distance =
        1.000_001_018 * (1.0 - eccentricity * eccentricity) / (1.0 + eccentricity * angle.cos());
    // Its light is on the way for eight minutes.
    [mean + center - 0.005_69, 0.0, distance * UNIT]
}

pub(crate) fn moon(time: f64) -> [f64; 3] {
    let t = centuries(time);
    let mean = 218.316_447_7 + 481_267.881_234_21 * t - 0.001_578_6 * t * t;
    let angles = [
        297.850_192_1 + 445_267.111_403_4 * t - 0.001_881_9 * t * t,
        357.529_109_2 + 35_999.050_290_9 * t - 0.000_153_6 * t * t,
        134.963_396_4 + 477_198.867_505_5 * t + 0.008_741_4 * t * t,
        93.272_095_0 + 483_202.017_523_3 * t - 0.003_653_9 * t * t,
    ];
    // The way of the earth around the sun becomes rounder.
    let rounder = 1.0 - 0.002_516 * t;
    let term = |times: &[i32; 4]| {
        let angle: f64 = times
            .iter()
            .zip(angles)
            .map(|(n, a)| f64::from(*n) * a)
            .sum();
        (angle.to_radians(), rounder.powi(times[1].abs()))
    };
    let (mut length, mut height, mut distance) = (0.0, 0.0, 385_000.56);
    for (times, l, r) in &LENGTH {
        let (angle, part) = term(times);
        length += l * part * angle.sin() / 1e6;
        distance += r * part * angle.cos() / 1e3;
    }
    for (times, b) in &HEIGHT {
        let (angle, part) = term(times);
        height += b * part * angle.sin() / 1e6;
    }
    [mean + length, height, distance]
}

/// A place in km that turns with the earth.
fn place(body: fn(f64) -> [f64; 3], time: f64) -> [f64; 3] {
    let [length, height, distance] = body(time);
    let ((l_sin, l_cos), (b_sin, b_cos)) =
        (length.to_radians().sin_cos(), height.to_radians().sin_cos());
    let (x, y, z) = (b_cos * l_cos, b_cos * l_sin, b_sin);
    // From the ecliptic to the equator.
    let (sin, cos) = (23.439_291 - 0.013_004_2 * centuries(time))
        .to_radians()
        .sin_cos();
    let (y, z) = (y * cos - z * sin, y * sin + z * cos);
    let (sin, cos) = sidereal(time).sin_cos();
    [cos * x + sin * y, cos * y - sin * x, z].map(|n| n * distance)
}

pub(crate) fn turning(body: fn(f64) -> [f64; 3], time: f64) -> Position {
    let (before, after) = (place(body, time - 5.0), place(body, time + 5.0));
    let velocity = std::array::from_fn(|i| (after[i] - before[i]) / 10.0);
    Position::new(place(body, time), velocity)
}

impl Orbit {
    /// The sun, seen like a satellite. It has no number in the catalog and gets that of NASA's navigators, which no satellite
    /// that sends has.
    pub fn sun() -> Self {
        Self::body(10, "Sun", 86_400.0, Motion::Sun)
    }

    pub fn moon() -> Self {
        Self::body(301, "Moon", 89_400.0, Motion::Moon)
    }

    fn body(number: u64, name: &str, period: f64, motion: Motion) -> Self {
        Self {
            number,
            name: name.into(),
            epoch: 0.0,
            period,
            stationary: false,
            kepler: None,
            motion,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Location, passes};

    #[test]
    fn agrees_with_the_examples_of_meeus() {
        // Example 47.a: 12 April 1992, 0h of the even time.
        let [length, height, distance] = moon(703_036_800.0 - 70.0);
        assert!(
            (length.rem_euclid(360.0) - 133.162_655).abs() < 0.02,
            "{length}"
        );
        assert!((height + 3.229_126).abs() < 0.02, "{height}");
        assert!((distance - 368_409.7).abs() < 60.0, "{distance}");
        // Example 25.a: 13 October 1992, 0h; 199.90895 degrees, 0.99766 units.
        let [length, _, distance] = sun(718_934_400.0 - 70.0);
        assert!(
            (length.rem_euclid(360.0) - 199.908_95).abs() < 0.01,
            "{length}"
        );
        assert!((distance / UNIT - 0.997_66).abs() < 1e-4);
    }

    #[test]
    fn the_sun_rises_once_a_day() {
        let place = Location::from_grid("JO40").unwrap();
        // 24 December 2026, 0:00 UTC.
        let start = 1_798_070_400.0;
        let days = passes(&Orbit::sun(), &place, start, start + 3.0 * 86_400.0);
        assert_eq!(days.len(), 3);
        for day in &days {
            // Highest is 90 degrees less the latitude less the tilt, in the south, a day of eight hours.
            assert!((day.highest - (90.0 - 50.5 - 23.4)).abs() < 0.1, "{day:?}");
            assert!((day.azimuths[1] - 180.0).abs() < 1.0);
            assert!((day.set - day.rise - 8.0 * 3600.0).abs() < 900.0, "{day:?}");
        }
        let moons = passes(&Orbit::moon(), &place, start, start + 30.0 * 86_400.0);
        assert!((28..=30).contains(&moons.len()), "{}", moons.len());
    }

    #[test]
    fn the_sun_is_above_the_equator_when_spring_begins() {
        // 20 March 2026, 14:46 UTC. At noon it stands south of Greenwich, give or take the equation of time.
        let at = Orbit::sun().at(1_774_017_960.0).unwrap();
        assert!(at.latitude.abs() < 0.01, "{}", at.latitude);
        assert!(at.northbound());
        assert!(
            (at.longitude - (-41.5 + 1.85)).abs() < 0.3,
            "{}",
            at.longitude
        );
    }
}
