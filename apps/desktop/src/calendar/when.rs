// SPDX-License-Identifier: MPL-2.0

//! The time in UTC and at the place where the person is.
//!
//! When summer time begins somewhere is in the database of the IANA. It is a part of the app, because not every system has
//! one that an app may read.

use std::sync::OnceLock;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

#[cfg(test)]
thread_local! {
    /// Where the person of a test lives.
    pub static HERE: std::cell::RefCell<Option<TimeZone>> = const { std::cell::RefCell::new(None) };
}

fn system_zone() -> TimeZone {
    if let Ok(zone) = TimeZone::try_system() {
        return zone;
    }
    #[cfg(target_vendor = "apple")]
    if let Some(zone) = iana_time_zone::get_timezone()
        .ok()
        .and_then(|name| TimeZone::get(&name).ok())
    {
        return zone;
    }
    log::warn!(target: "app", "The system does not say in which time zone it is, so local time is UTC");
    TimeZone::UTC
}

/// The rules of the place where the person is.
pub fn zone() -> TimeZone {
    #[cfg(test)]
    if let Some(zone) = HERE.with_borrow(Clone::clone) {
        return zone;
    }
    static ZONE: OnceLock<TimeZone> = OnceLock::new();
    ZONE.get_or_init(system_zone).clone()
}

/// Date and time there at a time in seconds since 1970.
pub fn there(time: f64, zone: &TimeZone) -> DateTime {
    let stamp = Timestamp::from_second(time.floor() as i64).unwrap_or(Timestamp::UNIX_EPOCH);
    zone.to_datetime(stamp)
}

/// Seconds since 1970. A time that is left out when summer time begins is an hour later, and of one that comes twice when
/// it ends the first is meant.
pub fn moment(at: DateTime, zone: &TimeZone) -> f64 {
    let stamp = zone.to_ambiguous_timestamp(at).compatible();
    stamp.map_or(0.0, |s| s.as_second() as f64)
}

/// A date as 2026-12-24.
pub fn read_date(text: &str) -> Result<Date, String> {
    let wrong = || format!("\"{}\" is no date such as 2026-12-24", text.trim());
    let parts: Vec<&str> = text.trim().split('-').collect();
    let &[year, month, day] = &parts[..] else {
        return Err(wrong());
    };
    let number = |t: &str| t.parse::<i16>().ok().filter(|_| t.len() <= 4);
    let (Some(year), Some(month), Some(day)) = (number(year), number(month), number(day)) else {
        return Err(wrong());
    };
    let (Ok(month), Ok(day)) = (month.try_into(), day.try_into()) else {
        return Err(wrong());
    };
    Date::new(year, month, day)
        .ok()
        .filter(|_| (1970..=9000).contains(&year))
        .ok_or_else(wrong)
}

/// A time as 19:30.
pub fn read_time(text: &str) -> Result<Time, String> {
    let wrong = || format!("\"{}\" is no time such as 19:30", text.trim());
    let (hour, minute) = text.trim().split_once(':').ok_or_else(wrong)?;
    let number = |t: &str| t.parse::<i8>().ok().filter(|n| *n >= 0);
    let (Some(hour), Some(minute)) = (number(hour), number(minute)) else {
        return Err(wrong());
    };
    Time::new(hour, minute, 0, 0).map_err(|_| wrong())
}

/// `19:30`
pub fn hours(at: DateTime) -> String {
    format!("{:02}:{:02}", at.hour(), at.minute())
}

/// How the time there is called, such as CET. Some places have only a number.
pub fn zone_name(time: f64, zone: &TimeZone) -> String {
    let stamp = Timestamp::from_second(time.floor() as i64).unwrap_or(Timestamp::UNIX_EPOCH);
    zone.to_offset_info(stamp).abbreviation().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::station::{clock_at, date_at};

    fn berlin() -> TimeZone {
        TimeZone::get("Europe/Berlin").unwrap()
    }

    #[test]
    fn knows_summer_time() {
        let zone = berlin();
        let at = |date: &str, time: &str| {
            let at = read_date(date)
                .unwrap()
                .to_datetime(read_time(time).unwrap());
            date_at(moment(at, &zone)) + " " + &clock_at(moment(at, &zone))[..5]
        };
        assert_eq!(at("2026-12-24", "19:30"), "2026-12-24 18:30");
        assert_eq!(at("2026-07-01", "19:30"), "2026-07-01 17:30");
        // 02:30 is left out on this day, and comes twice on the other.
        assert_eq!(at("2026-03-29", "02:30"), "2026-03-29 01:30");
        assert_eq!(at("2026-10-25", "02:30"), "2026-10-25 00:30");
    }

    #[test]
    fn refuses_what_is_no_date_or_time() {
        for wrong in [
            "2026-02-29",
            "24.12.2026",
            "2026-13-01",
            "",
            "2026-1",
            "99999-01-01",
        ] {
            assert!(read_date(wrong).is_err(), "{wrong}");
        }
        for wrong in ["24:00", "7", "", "12:60", "-1:00", "12:-5"] {
            assert!(read_time(wrong).is_err(), "{wrong}");
        }
        assert!(read_date("2028-02-29").is_ok() && read_time("0:05").is_ok());
    }
}
