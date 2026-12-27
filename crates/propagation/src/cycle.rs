// SPDX-License-Identifier: MPL-2.0

//! The eleven years in which the sun gets busy and quiet again, from the files of NOAA's Space Weather Prediction Center.

use serde_json::Value;

use crate::space::day;

/// Sunspots of one month.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Month {
    /// Start of the month.
    pub time: f64,
    pub spots: f64,
    /// The average of a year around it, known half a year later.
    pub smoothed: Option<f64>,
}

/// What is expected for a month: the smoothed number, and the range in which it is most likely.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Expected {
    pub time: f64,
    pub median: f64,
    pub high: f64,
    pub low: f64,
}

/// Begin of solar cycle 25 in December 2019.
pub const CYCLE_25: f64 = 1_575_158_400.0;

fn months<T>(json: &str, read: impl Fn(f64, &dyn Fn(&str) -> Option<f64>) -> Option<T>) -> Vec<T> {
    let all: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    all.iter()
        .filter_map(|entry| {
            let (year, month) = entry.get("time-tag")?.as_str()?.split_once('-')?;
            let time = day(year.parse().ok()?, month.parse().ok()?, 1);
            // What is not known is negative.
            read(time, &|name| {
                entry.get(name)?.as_f64().filter(|v| *v >= 0.0)
            })
        })
        .collect()
}

/// Reads `observed-solar-cycle-indices.json`, from 1749 on, the oldest first.
pub fn read_observed(json: &str) -> Vec<Month> {
    months(json, |time, value| {
        Some(Month {
            time,
            spots: value("ssn")?,
            smoothed: value("smoothed_ssn"),
        })
    })
}

/// Reads `predicted-solar-cycle.json`, the oldest first.
pub fn read_expected(json: &str) -> Vec<Expected> {
    months(json, |time, value| {
        Some(Expected {
            time,
            median: value("predicted_ssn")?,
            high: value("high_ssn")?,
            low: value("low_ssn")?,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_was_and_what_is_expected() {
        let json = r#"[{"time-tag": "1749-01", "ssn": 96.7, "smoothed_ssn": -1.0, "f10.7": -1.0},
            {"time-tag": "2019-12", "ssn": 1.5, "smoothed_ssn": 1.8, "f10.7": 70.0},
            {"time-tag": "2026-11", "ssn": -1.0, "smoothed_ssn": -1.0}]"#;
        let months = read_observed(json);
        assert_eq!(months.len(), 2);
        assert_eq!((months[0].spots, months[0].smoothed), (96.7, None));
        assert!(months[0].time < 0.0);
        assert_eq!((months[1].time, months[1].smoothed), (CYCLE_25, Some(1.8)));
        assert!(read_observed("<html>").is_empty());

        let json = r#"[{"time-tag": "2026-06", "predicted_ssn": 84.5, "high25_ssn": 89.7, "high_ssn": 92.4,
            "low_ssn": 74.8, "low75_ssn": 70.0}]"#;
        let all = read_expected(json);
        assert_eq!((all[0].median, all[0].high, all[0].low), (84.5, 92.4, 74.8));
    }
}
