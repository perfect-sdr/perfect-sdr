// SPDX-License-Identifier: MPL-2.0

//! Where the sun stands, when it rises and sets, and where on the earth it is twilight.
//!
//! The place of the sun follows the low precision formulas of the Astronomical Almanac, right to about a hundredth of a
//! degree between 1950 and 2050. A grey line opening is timed in minutes, so the equation of time matters here.

use crate::Point;

const DAY: f64 = 86_400.0;
/// Noon of 1 January 2000 in seconds since 1970.
const J2000: f64 = 946_728_000.0;
/// Height of the middle of the sun when its upper edge is seen on the horizon: half of its width, and the air bends
/// its light.
pub const RISING: f64 = -0.833;
/// Height below which each twilight ends: civil, nautical and astronomical.
pub const TWILIGHTS: [f64; 3] = [-6.0, -12.0, -18.0];

fn wrapped(degrees: f64) -> f64 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

/// The place where the sun is straight above.
pub fn place(time: f64) -> Point {
    let days = (time - J2000) / DAY;
    let mean = 280.460 + 0.985_647_4 * days;
    let anomaly = (357.528 + 0.985_600_3 * days).to_radians();
    let along = (mean + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin()).to_radians();
    let tilt = (23.439 - 0.000_000_4 * days).to_radians();
    let latitude = (tilt.sin() * along.sin()).asin().to_degrees();
    let ascension = (tilt.cos() * along.sin()).atan2(along.cos()).to_degrees();
    // How far the earth has turned.
    let turn = 280.460_618_37 + 360.985_647_366_29 * days;
    (latitude, wrapped(ascension - turn))
}

/// Height of the sun above the horizon in degrees, without the bending of the air.
pub fn height(at: Point, time: f64) -> f64 {
    90.0 - crate::angle(at, place(time)).to_degrees()
}

/// What the sun does on a day. Nothing where it stays up or down, as it does near the poles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Day {
    /// When it is highest.
    pub noon: f64,
    pub rise: Option<f64>,
    pub set: Option<f64>,
    /// Begin of the first and end of the last light: the sun is 6° below the horizon.
    pub dawn: Option<f64>,
    pub dusk: Option<f64>,
    /// Whether it is above the horizon at noon. Without `rise` it is up all day then.
    pub up: bool,
}

/// The day whose noon is closest to this time.
pub fn day(at: Point, time: f64) -> Day {
    // 240 seconds for a degree. The second time removes what the sun has moved meanwhile.
    let mut noon = time;
    for _ in 0..2 {
        noon += wrapped(place(noon).1 - at.1) * 240.0;
    }
    let half = DAY / 2.0;
    let crossing = |low: f64, before: bool| {
        let night = if before { noon - half } else { noon + half };
        if height(at, noon) <= low || height(at, night) >= low {
            return None;
        }
        let (mut dark, mut light) = (night, noon);
        while (dark - light).abs() > 0.5 {
            let middle = (dark + light) / 2.0;
            match height(at, middle) < low {
                true => dark = middle,
                false => light = middle,
            }
        }
        Some(light)
    };
    Day {
        noon,
        rise: crossing(RISING, true),
        set: crossing(RISING, false),
        dawn: crossing(TWILIGHTS[0], true),
        dusk: crossing(TWILIGHTS[0], false),
        up: height(at, noon) > RISING,
    }
}

/// How bright it is somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Day,
    /// Around sunrise, where low bands reach far.
    Morning,
    Evening,
    Night,
}

impl Light {
    pub fn label(self) -> &'static str {
        match self {
            Light::Day => "Day",
            Light::Morning => "Sunrise",
            Light::Evening => "Sunset",
            Light::Night => "Night",
        }
    }

    pub fn is_grey(self) -> bool {
        matches!(self, Light::Morning | Light::Evening)
    }
}

/// How bright it is, if the grey line begins with the sun `above` the horizon and ends with it `below`.
pub fn light_within(at: Point, time: f64, above: f64, below: f64) -> Light {
    match height(at, time) {
        h if h > above => Light::Day,
        h if h < -below => Light::Night,
        // The sun goes to the west: a place east of it has the evening.
        _ if wrapped(at.1 - place(time).1) > 0.0 => Light::Evening,
        _ => Light::Morning,
    }
}

/// With the usual grey line, 3° above to 6° below the horizon.
pub fn light(at: Point, time: f64) -> Light {
    light_within(at, time, 3.0, 6.0)
}

/// Next time within a day at which both places are in the grey line, as begin and end.
pub fn both_grey(a: Point, b: Point, time: f64) -> Option<(f64, f64)> {
    let both = |t: &f64| light(a, *t).is_grey() && light(b, *t).is_grey();
    let minute = |i: i32| time + f64::from(i) * 60.0;
    let start = (0..24 * 60).map(minute).find(both)?;
    let mut end = start;
    while both(&(end + 60.0)) && end - start < DAY {
        end += 60.0;
    }
    Some((start, end))
}

/// Part of the earth where the sun is lower than `height`, from north to south: a latitude, and the longitudes where it
/// begins and ends there. They may lie beyond 180°, so that the first is always smaller.
pub fn dark(time: f64, height: f64) -> Vec<(f64, f64, f64)> {
    let sun = place(time);
    // Around the place opposite of the sun.
    let (middle, center) = (-sun.0, sun.1 + 180.0);
    let radius = 90.0 + height;
    // With a pole inside the area goes up to it.
    let top = (middle + radius).min(90.0);
    let bottom = (middle - radius).max(-90.0);
    let steps = 90;
    let mut rows: Vec<f64> = (0..=steps)
        // Closer together near the ends, where the edge runs from west to east.
        .map(|i| {
            let part = f64::from(i) / f64::from(steps) * std::f64::consts::PI;
            (top + bottom) / 2.0 + (top - bottom) / 2.0 * part.cos()
        })
        .collect();
    // Where it begins to reach once around the earth.
    for (full, near) in [
        (180.0 - middle - radius, 1e-6),
        (-180.0 - middle + radius, -1e-6),
    ] {
        if full > bottom && full < top {
            rows.extend([full, full - near]);
        }
    }
    rows.sort_by(|a, b| b.total_cmp(a));
    let (sin_sun, cos_sun) = sun.0.to_radians().sin_cos();
    rows.into_iter()
        .map(|latitude| {
            let (sin, cos) = latitude.to_radians().sin_cos();
            let across = (height.to_radians().sin() - sin * sin_sun) / (cos * cos_sun).max(1e-12);
            // Angle from the sun at which it is as high as `height`; darker beyond.
            let from_sun = across.clamp(-1.0, 1.0).acos().to_degrees();
            let half = 180.0 - from_sun;
            (latitude, center - half, center + half)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Midnight at the start of 1 January 2026.
    const YEAR: f64 = 1_767_225_600.0;
    const GREENWICH: Point = (51.4769, 0.0);
    const ISTANBUL: Point = (41.0, 29.0);

    fn on(day_of_year: f64, hour: f64, minute: f64) -> f64 {
        YEAR + (day_of_year - 1.0) * DAY + hour * 3600.0 + minute * 60.0
    }

    #[test]
    fn stands_above_the_right_place() {
        // Equinoxes and solstices of 2026: 20 March 14:46, 21 June 08:24, 23 September 00:05, 21 December 20:50 UTC.
        for (time, latitude) in [
            (on(79.0, 14.0, 46.0), 0.0),
            (on(172.0, 8.0, 24.0), 23.44),
            (on(266.0, 0.0, 5.0), 0.0),
            (on(355.0, 20.0, 50.0), -23.44),
        ] {
            assert!((place(time).0 - latitude).abs() < 0.02, "{:?}", place(time));
        }
        // The sun is 16 minutes early at the start of November and 14 late in the middle of February.
        assert!((place(on(307.0, 12.0, 0.0)).1 + 4.1).abs() < 0.1);
        assert!((place(on(42.0, 12.0, 0.0)).1 - 3.55).abs() < 0.1);
    }

    #[test]
    fn rises_and_sets_on_time() {
        // Known by symmetry: noon is in the middle, and at an equinox the day is a bit longer than 12 hours.
        for at in [GREENWICH, ISTANBUL, (-33.9, 151.2)] {
            let d = day(at, on(79.0, 12.0, 0.0) - at.1 * 240.0);
            let (rise, set) = (d.rise.unwrap(), d.set.unwrap());
            assert!(((set - d.noon) - (d.noon - rise)).abs() < 90.0);
            let hours = (set - rise) / 3600.0;
            assert!((12.05..12.25).contains(&hours), "{at:?} {hours}");
            assert!(d.dawn.unwrap() < rise && d.dusk.unwrap() > set && d.up);
        }
        // Almanac for Greenwich: 21 June 03:43 to 20:21, 21 December 08:04 to 15:53 UTC.
        for (day_of_year, rise, set) in [(172.0, 3.717, 20.358), (355.0, 8.06, 15.89)] {
            let start = on(day_of_year, 0.0, 0.0);
            let d = day(GREENWICH, start + DAY / 2.0);
            let hour = |t: Option<f64>| (t.unwrap() - start) / 3600.0;
            assert!((hour(d.rise) - rise).abs() < 0.04, "{}", hour(d.rise));
            assert!((hour(d.set) - set).abs() < 0.04, "{}", hour(d.set));
        }
    }

    #[test]
    fn stays_up_or_down_near_the_poles() {
        let tromso = (69.65, 18.96);
        let summer = day(tromso, on(172.0, 11.0, 0.0));
        assert!(summer.up && summer.rise.is_none() && summer.set.is_none());
        let winter = day(tromso, on(355.0, 11.0, 0.0));
        assert!(!winter.up && winter.rise.is_none());
        // There is still some light at noon.
        assert!(winter.dawn.is_some());
        for pole in [90.0, -90.0] {
            let d = day((pole, 0.0), on(172.0, 11.0, 0.0));
            assert_eq!((d.up, d.rise), (pole > 0.0, None));
        }
    }

    #[test]
    fn knows_the_grey_line() {
        let d = day(ISTANBUL, on(100.0, 10.0, 0.0));
        assert_eq!(light(ISTANBUL, d.rise.unwrap()), Light::Morning);
        assert_eq!(light(ISTANBUL, d.set.unwrap()), Light::Evening);
        assert_eq!(light(ISTANBUL, d.noon), Light::Day);
        assert_eq!(light(ISTANBUL, d.noon + DAY / 2.0), Light::Night);
        // New Zealand is about opposite of Spain: morning here, evening there.
        let (spain, zealand) = ((40.0, -4.0), (-41.0, 175.0));
        let time = on(80.0, 0.0, 0.0);
        let (start, end) = both_grey(spain, zealand, time).unwrap();
        assert!(end > start && start - time < DAY);
        assert_ne!(light(spain, start), light(zealand, start));
    }

    #[test]
    fn the_dark_part_is_where_the_sun_is_down() {
        for (time, low) in [
            (on(172.0, 3.0, 0.0), 0.0),
            (on(355.0, 17.0, 0.0), -6.0),
            (on(79.0, 9.0, 0.0), -18.0),
            (on(300.0, 0.0, 0.0), 3.0),
        ] {
            let rows = dark(time, low);
            assert!(rows.windows(2).all(|w| w[0].0 >= w[1].0));
            for &(latitude, west, east) in &rows {
                assert!(east >= west && east - west <= 360.0 + 1e-9);
                let middle = (latitude, (west + east) / 2.0);
                assert!(height(middle, time) <= low + 0.01);
                if (1.0..359.0).contains(&(east - west)) && latitude.abs() < 89.0 {
                    assert!((height((latitude, west), time) - low).abs() < 0.01);
                    assert!((height((latitude, east), time) - low).abs() < 0.01);
                }
            }
        }
        // In June the south pole is dark all day and the north pole is not.
        let rows = dark(on(172.0, 3.0, 0.0), 0.0);
        assert!(rows[0].0 < 70.0 && rows[rows.len() - 1].0 == -90.0);
    }
}
