// SPDX-License-Identifier: MPL-2.0

//! Times as somebody wants to read them: UTC or the time on the wall. Distances are in the unit of the whole app, see
//! [`crate::units`].

use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::Part;
use crate::dialogs::Item;
use crate::station::{Station, clock_at, date_at, now};
use crate::units::{exactly, length};
use crate::words::Language;

pub const TIMES: &str = "Satellite times";
pub const UTC: &str = "UTC";
pub const LOCAL: &str = "Local time";

pub const PART: Part = Part {
    help: &[(
        TIMES,
        "Whether the times on the Satellites screen are in UTC, as in the logbook, or in the time of this device.",
    )],
    options: &[(TIMES, UTC)],
    switches: &[],
    texts: &[],
    typed: &[],
    entries: |name| match name {
        TIMES => Some(vec![UTC, LOCAL]),
        _ => None,
    },
    settings: || vec![("Clock", Item::Heading), (TIMES, Item::Options)],
    functions: &[],
    follow: |_, _| (),
};

/// Seconds that the time on the wall is ahead of UTC at a moment.
pub fn ahead(time: f64) -> f64 {
    let moment = Timestamp::from_second(time as i64).unwrap_or_default();
    f64::from(TimeZone::system().to_offset(moment).seconds())
}

impl Station {
    /// The time that is written, in seconds as if it were UTC.
    pub fn sat_wall(&self, time: f64) -> f64 {
        match self.option(TIMES) {
            LOCAL => time + ahead(time),
            _ => time,
        }
    }

    /// Hours and minutes, such as 19:30.
    pub fn sat_minute(&self, time: f64) -> String {
        self.sat_second(time)[..5].to_string()
    }

    /// Hours, minutes and seconds.
    pub fn sat_second(&self, time: f64) -> String {
        clock_at(self.sat_wall(time))
    }

    /// Year, month and day.
    pub fn sat_date(&self, time: f64) -> String {
        date_at(self.sat_wall(time))
    }

    /// The day of the week in the language of the app. The translations cannot tell Sat and Sun from a satellite and
    /// the sun.
    pub fn sat_weekday(&self, time: f64) -> &'static str {
        // 1970 began on a Thursday.
        let days = match crate::words::language() {
            Language::German => ["Do", "Fr", "Sa", "So", "Mo", "Di", "Mi"],
            Language::Turkish => ["Per", "Cum", "Cmt", "Paz", "Pzt", "Sal", "Çar"],
            _ => ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"],
        };
        days[(self.sat_wall(time) / 86_400.0) as usize % 7]
    }

    /// What stands behind times: UTC or local.
    pub fn sat_zone(&self) -> &'static str {
        match self.option(TIMES) {
            LOCAL => "local",
            _ => "UTC",
        }
    }

    /// The same in a sentence.
    pub fn sat_zone_words(&self) -> &'static str {
        match self.option(TIMES) {
            LOCAL => "the time of this device",
            _ => "UTC",
        }
    }

    /// A distance or a height from km, such as "812 km" or "505 mi".
    pub fn sat_far(&self, km: f64) -> String {
        exactly(km)
    }

    /// The same without its unit, for a table that has that at the top.
    pub fn sat_length(&self, km: f64) -> f64 {
        length(km).0
    }

    pub fn sat_length_unit(&self) -> &'static str {
        length(0.0).1
    }

    pub fn sat_speed_unit(&self) -> &'static str {
        match self.sat_length_unit() {
            "mi" => "mi/s",
            _ => "km/s",
        }
    }

    /// Day and time, the day only if it is another one than today.
    pub fn sat_moment(&self, time: f64) -> String {
        match self.sat_date(time) == self.sat_date(now()) {
            true => self.sat_minute(time),
            false => format!("{} {}", &self.sat_date(time)[5..], self.sat_minute(time)),
        }
    }

    /// A speed from km/s.
    pub fn sat_speed(&self, speed: f64) -> String {
        format!("{:+.2} {}", self.sat_length(speed), self.sat_speed_unit())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::{Device, Running};
    use serde_json::json;

    #[gpui::test]
    fn writes_times_and_distances(cx: &mut gpui::TestAppContext) {
        let mut app = Running::start(cx, Device::Computer);
        // 24 December 2026, 12:34:56 UTC, a Thursday.
        let time = 1_798_115_696.0;
        app.look(|s| {
            assert_eq!(s.sat_minute(time), "12:34");
            assert_eq!(s.sat_second(time), "12:34:56");
            assert_eq!(s.sat_weekday(time), "Thu");
            assert_eq!(
                (s.sat_far(1609.344).as_str(), s.sat_zone()),
                ("1609 km", "UTC")
            );
        });
        let values = json!({"Satellite times": "Local time", "Distances": "Miles"});
        app.tool("set", json!({"values": values}));
        app.look(|s| {
            assert_eq!(s.sat_far(1609.344), "1000 mi");
            assert_eq!(s.sat_speed(-1.609_344), "-1.00 mi/s");
            assert_eq!(s.sat_wall(time), time + ahead(time));
            assert_eq!(s.sat_zone(), "local");
        });
    }
}
