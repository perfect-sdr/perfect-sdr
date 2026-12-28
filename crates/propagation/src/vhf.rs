// SPDX-License-Identifier: MPL-2.0

//! What the sun and the season mean for 6 m and 2 m: aurora, and sporadic E.

use crate::reports::Condition;
use crate::space::day;
use crate::{Point, angle};

/// How likely signals come back from an aurora.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Chance {
    Unlikely,
    Possible,
    Likely,
}

impl Chance {
    pub fn label(self) -> &'static str {
        match self {
            Chance::Unlikely => "Unlikely",
            Chance::Possible => "Possible",
            Chance::Likely => "Likely",
        }
    }
}

/// The magnetic north pole of a simple bar magnet in the earth, 2025.
const POLE: Point = (80.8, -72.8);
/// Signals come back from an aurora that is so many degrees closer to the pole.
const BESIDE: f64 = 5.0;

/// Latitude in the magnetic field of the earth.
pub fn magnetic_latitude(at: Point) -> f64 {
    90.0 - angle(at, POLE).to_degrees()
}

/// Aurora near a place, from the disturbance of the magnetic field. Its edge is at 66.5° when all is quiet and comes 2°
/// closer with every step of Kp, the rule that NOAA gives.
pub fn aurora(at: Point, kp: f64) -> Chance {
    let edge = 66.5 - 2.05 * kp;
    match magnetic_latitude(at).abs() {
        // On the other side of the ring around the pole there is less of it, but it is close.
        l if l >= edge => Chance::Likely,
        l if l >= edge - BESIDE => Chance::Possible,
        _ => Chance::Unlikely,
    }
}

/// Clouds in the E layer reflect 6 m and sometimes 2 m, mostly in early summer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Season {
    Main,
    /// A short one in the middle of winter.
    Small,
    Out,
}

pub fn season(at: Point, time: f64) -> Season {
    let days = (time / 86_400.0).floor();
    let year = 1970 + (days / 365.2425) as i64;
    let begin = |y: i64| day(y, 1, 1) / 86_400.0;
    let start = if begin(year) > days {
        begin(year - 1)
    } else {
        begin(year)
    };
    // The south has its summer half a year later.
    let shift = if at.0 < 0.0 { 183.0 } else { 0.0 };
    match (days - start + shift).rem_euclid(365.0) {
        // May to August, and the middle of December to the middle of January.
        d if (125.0..235.0).contains(&d) => Season::Main,
        d if !(15.0..=349.0).contains(&d) => Season::Small,
        _ => Season::Out,
    }
}

/// What can be said about sporadic E. `open` is the state of 6 m from reports, and nothing measures 2 m.
pub fn sporadic_e(at: Point, time: f64, open: Option<Condition>) -> &'static str {
    match (open, season(at, time)) {
        (Some(c), _) if c >= Condition::Fair => {
            "6 m is open by the reports. If short ways come in strongly there, try 2 m too."
        }
        (_, Season::Main) => {
            "It is the main season of sporadic E. 6 m can open at any time, most often before noon and in the early evening."
        }
        (_, Season::Small) => {
            "It is the small season of sporadic E. Short openings of 6 m are possible, 2 m hardly ever opens."
        }
        (_, Season::Out) => "Sporadic E is rare at this time of the year.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::moment;

    const BERLIN: Point = (52.5, 13.4);
    const TROMSO: Point = (69.65, 18.96);
    const ISTANBUL: Point = (41.0, 29.0);

    #[test]
    fn aurora_comes_south_in_a_storm() {
        assert!((magnetic_latitude(BERLIN) - 52.0).abs() < 1.5);
        assert_eq!(aurora(TROMSO, 1.0), Chance::Likely);
        for (kp, chance) in [
            (2.0, Chance::Unlikely),
            (6.0, Chance::Possible),
            (8.0, Chance::Likely),
        ] {
            assert_eq!(aurora(BERLIN, kp), chance, "{kp}");
        }
        assert_eq!(aurora(ISTANBUL, 7.0), Chance::Unlikely);
        // Hobart sees it more often than Istanbul.
        assert!(aurora((-42.9, 147.3), 7.0) > Chance::Unlikely);
    }

    #[test]
    fn knows_the_season() {
        for (date, north, south) in [
            ("2026-06-20", Season::Main, Season::Small),
            ("2026-12-24", Season::Small, Season::Main),
            ("2027-01-05", Season::Small, Season::Main),
            ("2026-10-10", Season::Out, Season::Out),
        ] {
            let time = moment(&format!("{date}T12:00")).unwrap();
            assert_eq!(season(BERLIN, time), north, "{date}");
            assert_eq!(season((-33.9, 151.2), time), south, "{date}");
        }
        let time = moment("2026-10-10T12:00").unwrap();
        assert!(sporadic_e(BERLIN, time, Some(Condition::Good)).contains("try 2 m"));
        assert!(sporadic_e(BERLIN, time, Some(Condition::Closed)).contains("rare"));
    }
}
