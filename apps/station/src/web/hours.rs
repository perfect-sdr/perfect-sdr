// SPDX-License-Identifier: MPL-2.0

//! Times that come again, as the owner writes them: `"18:00-06:00"`, `"Sun 09:00-10:30"`, `"Mon-Fri 8:00-16:00"`,
//! `"sunset-sunrise"` or `"2027-01-03 09:00-10:30"`. They are in the time of the station's computer, or with `UTC` at the end in UTC.

use std::f64::consts::TAU;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use perfect_sdr_orbit::Location;

/// Days in which the next time is looked for.
const AHEAD: u64 = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edge {
    Clock(NaiveTime),
    Sunrise,
    Sunset,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Day {
    /// For each day of the week, Monday first.
    Week([bool; 7]),
    Date(NaiveDate),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hours {
    day: Day,
    from: Edge,
    to: Edge,
    is_utc: bool,
    /// Needed for sunrise and sunset.
    place: Option<Location>,
}

impl Hours {
    /// `place` is where the station is.
    pub fn read(text: &str, place: Option<Location>) -> Result<Self, String> {
        let wrong = || {
            format!(
                "\"{text}\" is no time such as \"18:00-06:00\", \"Sun 09:00-10:30\", \"sunset-sunrise\" or \"2027-01-03 09:00-10:30 UTC\""
            )
        };
        let mut words: Vec<&str> = text.split_whitespace().collect();
        let is_utc = words.last().is_some_and(|w| w.eq_ignore_ascii_case("utc"));
        if is_utc {
            words.pop();
        }
        let (day, times) = match words[..] {
            [times] => (Day::Week([true; 7]), times),
            [day, times] => (read_day(day).ok_or_else(wrong)?, times),
            _ => return Err(wrong()),
        };
        let (from, to) = times.split_once('-').ok_or_else(wrong)?;
        let edge = |word: &str| read_edge(word).ok_or_else(wrong);
        let (from, to) = (edge(from)?, edge(to)?);
        let needs_place = |edge| !matches!(edge, Edge::Clock(_));
        if place.is_none() && (needs_place(from) || needs_place(to)) {
            return Err("Sunrise and sunset need the locator of the station".into());
        }
        Ok(Self {
            day,
            from,
            to,
            is_utc,
            place,
        })
    }

    /// The time that runs now or comes next, in seconds since 1970.
    pub fn next(&self, now: f64) -> Option<(f64, f64)> {
        let today = match self.is_utc {
            true => date(&Utc, now)?,
            false => date(&Local, now)?,
        };
        let days: Vec<NaiveDate> = match self.day {
            Day::Date(day) => vec![day],
            // One that began yesterday may still run.
            Day::Week(week) => (0..=AHEAD + 1)
                .filter_map(|i| {
                    today
                        .checked_sub_days(Days::new(1))?
                        .checked_add_days(Days::new(i))
                })
                .filter(|day| week[day.weekday().num_days_from_monday() as usize])
                .collect(),
        };
        let mut times = days.into_iter().filter_map(|day| self.on(day));
        times.find(|(_, to)| *to > now)
    }

    pub fn is_now(&self, now: f64) -> bool {
        self.next(now).is_some_and(|(from, _)| from <= now)
    }

    /// When it begins on this day, and when that ends.
    fn on(&self, day: NaiveDate) -> Option<(f64, f64)> {
        let from = self.at(day, self.from)?;
        let to = self.at(day, self.to)?;
        if to > from {
            return Some((from, to));
        }
        let to = self.at(day.checked_add_days(Days::new(1))?, self.to)?;
        Some((from, to))
    }

    fn at(&self, day: NaiveDate, edge: Edge) -> Option<f64> {
        let time = match edge {
            Edge::Clock(time) => time,
            Edge::Sunrise => return sun(day, self.place?, true),
            Edge::Sunset => return sun(day, self.place?, false),
        };
        let time = day.and_time(time);
        let seconds = match self.is_utc {
            true => time.and_utc().timestamp(),
            // When the clocks go forward an hour is missing. The next one counts then.
            false => (Local.from_local_datetime(&time).earliest())
                .or_else(|| {
                    let later = time.checked_add_signed(chrono::TimeDelta::hours(1))?;
                    Local.from_local_datetime(&later).earliest()
                })?
                .timestamp(),
        };
        Some(seconds as f64)
    }
}

fn date<Z: TimeZone>(zone: &Z, now: f64) -> Option<NaiveDate> {
    let now = DateTime::<Utc>::from_timestamp(now as i64, 0)?;
    Some(now.with_timezone(zone).date_naive())
}

fn read_day(word: &str) -> Option<Day> {
    if let Ok(date) = word.parse() {
        return Some(Day::Date(date));
    }
    let number = |name: &str| -> Option<usize> {
        let day: Weekday = name.parse().ok()?;
        Some(day.num_days_from_monday() as usize)
    };
    let mut week = [false; 7];
    for part in word.split(',') {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let (mut day, to) = (number(from)?, number(to)?);
        week[day] = true;
        while day != to {
            day = (day + 1) % 7;
            week[day] = true;
        }
    }
    Some(Day::Week(week))
}

fn read_edge(word: &str) -> Option<Edge> {
    match word.to_ascii_lowercase().as_str() {
        "sunrise" => return Some(Edge::Sunrise),
        "sunset" => return Some(Edge::Sunset),
        _ => {}
    }
    let (hour, minute) = word.split_once(':')?;
    // "24:00" is written for the end of a day.
    let hour = hour.parse::<u32>().ok().filter(|h| *h <= 24)? % 24;
    NaiveTime::from_hms_opt(hour, minute.parse().ok()?, 0).map(Edge::Clock)
}

/// When the sun rises or sets there, in seconds since 1970, right within a few minutes. `None` where it does not on this day.
///
/// From the equations of the Global Monitoring Laboratory of NOAA for sunrise and sunset.
fn sun(day: NaiveDate, place: Location, rises: bool) -> Option<f64> {
    let turn = TAU / 365.0 * f64::from(day.ordinal0());
    let wave = |n: f64| ((n * turn).sin(), (n * turn).cos());
    let ((s1, c1), (s2, c2), (s3, c3)) = (wave(1.0), wave(2.0), wave(3.0));
    // How far a sundial is from the clock, in minutes.
    let ahead =
        229.18 * (0.000_075 + 0.001_868 * c1 - 0.032_077 * s1 - 0.014_615 * c2 - 0.040_849 * s2);
    let height = 0.006_918 - 0.399_912 * c1 + 0.070_257 * s1 - 0.006_758 * c2 + 0.000_907 * s2
        - 0.002_697 * c3
        + 0.001_48 * s3;
    let latitude = place.latitude.to_radians();
    let turned = 90.833_f64.to_radians().cos() / (latitude.cos() * height.cos())
        - latitude.tan() * height.tan();
    if turned.abs() > 1.0 {
        return None;
    }
    let turned = turned.acos().to_degrees() * if rises { 1.0 } else { -1.0 };
    let minutes = 720.0 - 4.0 * (place.longitude + turned) - ahead;
    let midnight = day.and_time(NaiveTime::MIN).and_utc().timestamp() as f64;
    Some(midnight + (minutes * 60.0).round())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> f64 {
        let time = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap();
        time.and_utc().timestamp() as f64
    }

    fn next(text: &str, now: &str) -> Option<(f64, f64)> {
        let berlin = Location::from_grid("JO62");
        Hours::read(text, berlin).unwrap().next(at(now))
    }

    #[test]
    fn finds_the_next_time() {
        let nights = "18:00-06:00 UTC";
        // 2026-12-27 is a Sunday.
        let night = Some((at("2026-12-27 18:00"), at("2026-12-28 06:00")));
        assert_eq!(next(nights, "2026-12-27 12:00"), night);
        assert_eq!(next(nights, "2026-12-28 05:59"), night);
        assert_ne!(next(nights, "2026-12-28 06:00"), night);
        let net = "Sun 09:00-10:30 UTC";
        let sunday = Some((at("2027-01-03 09:00"), at("2027-01-03 10:30")));
        assert_eq!(next(net, "2026-12-27 10:30"), sunday);
        assert_eq!(
            next("2027-01-03 09:00-10:30 utc", "2026-12-01 00:00"),
            sunday
        );
        assert_eq!(next("2027-01-03 09:00-10:30 utc", "2027-01-03 10:30"), None);
        let work = next("Mon-Wed,Fri 22:00-24:00 UTC", "2026-12-31 01:00");
        assert_eq!(work, Some((at("2027-01-01 22:00"), at("2027-01-02 00:00"))));
    }

    #[test]
    fn knows_the_sun() {
        // In Berlin the sun sets at 15:58 and rises at 8:17 in the time there.
        let (from, to) = next("sunset-sunrise", "2026-12-27 12:00").unwrap();
        assert!((from - at("2026-12-27 14:58")).abs() < 600.0, "{from}");
        assert!((to - at("2026-12-28 07:17")).abs() < 600.0, "{to}");
        let north = Location::from_grid("JQ78").unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        assert_eq!(sun(day, north, true), None);
    }

    #[test]
    fn times_of_the_computer_are_a_day_long() {
        let (from, to) = next("Sat 00:00-24:00", "2026-12-27 12:00").unwrap();
        assert_eq!(to - from, 86_400.0);
        let hours = Hours::read("08:00-07:59", None).unwrap();
        let (from, to) = hours.next(at("2026-12-27 12:00")).unwrap();
        assert_eq!(to - from, 86_340.0);
        assert!(hours.is_now(from) && !hours.is_now(from - 30.0));
    }

    #[test]
    fn refuses_what_is_no_time() {
        for text in [
            "",
            "18:00",
            "25:00-26:00",
            "Son 9:00-10:00",
            "a b c-d",
            "9-10",
            "2027-13-01 9:00-10:00",
        ] {
            assert!(Hours::read(text, None).is_err(), "{text}");
        }
        assert!(Hours::read("sunset-sunrise", None).is_err());
    }
}
