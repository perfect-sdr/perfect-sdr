// SPDX-License-Identifier: MPL-2.0

//! The answers of the services on the web, and the questions for them.
//!
//! - Parks on the Air lists the stations that are in a park now.
//! - PSK Reporter collects what thousands of stations decode by themselves. It wants to be asked no more than once in
//!   five minutes (<https://pskreporter.info/pskdev.html>).

use roxmltree::Document;
use serde_json::Value;

use crate::line::days;
use crate::{Program, Source, Spot, is_call};

pub const POTA: &str = "https://api.pota.app";
pub const REPORTER: &str = "https://retrieve.pskreporter.info";

/// The shortest time between two questions, in seconds.
pub const POTA_EVERY: f64 = 120.0;
pub const REPORTER_EVERY: f64 = 300.0;
/// How far back PSK Reporter is asked, in seconds.
const BACK: u32 = 900;

pub fn pota_address(server: &str) -> String {
    format!("{server}/spot/activator")
}

/// Who was heard in the large square of a grid locator, such as JO40. Nothing smaller is asked for, so the place of the
/// user stays vague.
pub fn heard_around(server: &str, grid: &str) -> Option<String> {
    let square = grid.trim().get(..4)?.to_ascii_uppercase();
    let bytes = square.as_bytes();
    let letters = bytes[..2].iter().all(|b| (b'A'..=b'R').contains(b));
    let digits = bytes[2..].iter().all(u8::is_ascii_digit);
    (letters && digits).then(|| {
        format!(
            "{server}/query?receiverCallsign={square}&modify=grid&rronly=1&flowStartSeconds=-{BACK}"
        )
    })
}

/// Who heard this callsign.
pub fn who_heard(server: &str, call: &str) -> Option<String> {
    let call = call.trim().to_ascii_uppercase();
    is_call(&call).then(|| {
        let call = call.replace('/', "%2F");
        format!("{server}/query?senderCallsign={call}&rronly=1&flowStartSeconds=-{BACK}")
    })
}

/// 2026-12-27T03:13:35, in UTC.
fn moment(text: &str) -> Option<f64> {
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let day = days(number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let seconds = number(11, 13)? * 3600 + number(14, 16)? * 60 + number(17, 19)?;
    Some(day * 86_400.0 + seconds as f64)
}

/// The stations in parks, or `None` if the answer is something else.
pub fn read_pota(text: &str) -> Option<Vec<Spot>> {
    let all: Value = serde_json::from_str(text).ok()?;
    let read = |entry: &Value| {
        let word = |name: &str| entry[name].as_str().unwrap_or_default().trim();
        let call = word("activator").to_ascii_uppercase();
        // In kHz, as a text.
        let khz: f64 = word("frequency").parse().ok()?;
        let wrong = entry["invalid"].as_bool().unwrap_or(false) || !is_call(&call);
        if wrong || !(100.0..=300e6).contains(&khz) {
            return None;
        }
        let frequency = (khz * 1e3).round();
        let mode = match word("mode").to_ascii_uppercase() {
            m if m.is_empty() => crate::guess_mode(frequency).into(),
            m if m == "USB" || m == "LSB" => "SSB".into(),
            m => m,
        };
        Some(Spot {
            call,
            frequency,
            mode,
            spotter: word("spotter").to_ascii_uppercase(),
            comment: word("comments")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            time: moment(word("spotTime"))?,
            source: Source::Pota,
            reference: Some((Program::Pota, word("reference").to_ascii_uppercase())),
            place: word("name").into(),
            grid: match word("grid6") {
                "" => word("grid4"),
                six => six,
            }
            .into(),
            ..Spot::default()
        })
    };
    // Whoever has closed the station says so in the comment.
    let ended = |s: &Spot| {
        let mut words = s.comment.split(|c: char| !c.is_alphanumeric());
        words.any(|w| w.eq_ignore_ascii_case("QRT"))
    };
    let spots = all.as_array()?.iter().filter_map(read);
    Some(spots.filter(|s| !ended(s)).collect())
}

/// One station heard another.
#[derive(Clone, PartialEq, Debug)]
pub struct Report {
    pub sender: String,
    pub sender_grid: String,
    pub receiver: String,
    pub receiver_grid: String,
    pub frequency: f64,
    pub mode: String,
    pub time: f64,
    pub level: Option<i32>,
}

impl From<Report> for Spot {
    fn from(report: Report) -> Self {
        Spot {
            call: report.sender,
            frequency: report.frequency,
            mode: report.mode,
            spotter: report.receiver,
            time: report.time,
            source: Source::Reporter,
            grid: report.sender_grid,
            spotter_grid: report.receiver_grid,
            level: report.level,
            ..Spot::default()
        }
    }
}

/// The answer of PSK Reporter, the newest first, or `None` if it is something else.
pub fn read_reports(text: &str) -> Option<Vec<Report>> {
    let all = Document::parse(text).ok()?;
    let root = all.root_element();
    if !root.has_tag_name("receptionReports") {
        return None;
    }
    let reports = root
        .children()
        .filter(|n| n.has_tag_name("receptionReport"));
    let mut reports: Vec<Report> = reports
        .filter_map(|n| {
            let word = |name: &str| n.attribute(name).unwrap_or_default().trim().to_string();
            let sender = word("senderCallsign").to_ascii_uppercase();
            let frequency: f64 = word("frequency").parse().ok()?;
            (is_call(&sender) && frequency > 0.0).then_some(())?;
            Some(Report {
                sender,
                sender_grid: word("senderLocator"),
                receiver: word("receiverCallsign").to_ascii_uppercase(),
                receiver_grid: word("receiverLocator"),
                frequency,
                mode: word("mode").to_ascii_uppercase(),
                time: word("flowStartSeconds").parse().ok()?,
                level: word("sNR").parse().ok(),
            })
        })
        .collect();
    reports.sort_by(|a, b| b.time.total_cmp(&a.time));
    Some(reports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_parks() {
        let entry = |call: &str, khz: &str, mode: &str, comment: &str| {
            format!(
                r#"{{"spotId": 1, "activator": "{call}", "frequency": "{khz}", "mode": "{mode}", "reference": "DE-0001",
                "parkName": null, "spotTime": "2026-12-27T03:13:35", "spotter": "Q2XYZ", "comments": "{comment}",
                "invalid": null, "name": "Made-up Forest", "grid4": "JO40", "expire": 600}}"#
            )
        };
        let all = [
            entry("Q1ABC/P", "14285.5", "SSB", "cq  pota"),
            entry("Q3ABC", "7074", "", "[app] QRT, thanks"),
            entry("Q3ABC", "", "CW", ""),
            entry("Q4ABC", "14062", "", ""),
        ];
        let spots = read_pota(&format!("[{}]", all.join(","))).unwrap();
        assert_eq!(spots.len(), 2);
        let spot = &spots[0];
        assert_eq!(
            (spot.call.as_str(), spot.frequency),
            ("Q1ABC/P", 14_285_500.0)
        );
        assert_eq!(spot.time, 1_798_341_215.0);
        assert_eq!(spot.place, "Made-up Forest");
        assert_eq!(
            (spot.comment.as_str(), spot.grid.as_str()),
            ("cq pota", "JO40")
        );
        assert_eq!(spot.reference, Some((Program::Pota, "DE-0001".into())));
        assert_eq!(spots[1].mode, "CW");
        assert_eq!(read_pota("[]"), Some(Vec::new()));
        assert_eq!(read_pota("<html>"), None);
        assert_eq!(read_pota("{}"), None);
    }

    #[test]
    fn reads_reports() {
        let text = r#"<?xml version="1.0"?>
<receptionReports >
  <lastSequenceNumber value="1"/>
  <receptionReport receiverCallsign="Q2XYZ" receiverLocator="JO40ht" senderCallsign="Q1ABC" senderLocator="KN41"
    frequency="14074500" flowStartSeconds="1798342000" mode="FT8" sNR="-13" />
  <receptionReport receiverCallsign="Q2XYZ" senderCallsign="Q3ABC" frequency="7074500" flowStartSeconds="1798342100" />
  <receptionReport receiverCallsign="Q2XYZ" senderCallsign="Q3ABC" flowStartSeconds="1798342100" />
</receptionReports>"#;
        let reports = read_reports(text).unwrap();
        assert_eq!(reports.len(), 2);
        assert_eq!(
            (reports[0].sender.as_str(), reports[0].level),
            ("Q3ABC", None)
        );
        let spot = Spot::from(reports[1].clone());
        assert_eq!((spot.call.as_str(), spot.level), ("Q1ABC", Some(-13)));
        assert_eq!((spot.grid.as_str(), spot.band_name()), ("KN41", "20 m"));
        assert_eq!(read_reports("<html></html>"), None);
        assert_eq!(read_reports("Too many requests"), None);
    }

    #[test]
    fn asks_for_no_more_than_a_large_square() {
        let address = heard_around(REPORTER, "jo40ht85").unwrap();
        assert!(address.contains("receiverCallsign=JO40&"), "{address}");
        for wrong in ["", "JO", "J040", "ZZ40", "äö40"] {
            assert_eq!(heard_around(REPORTER, wrong), None, "{wrong}");
        }
        let address = who_heard(REPORTER, "dl/q1abc").unwrap();
        assert!(address.contains("senderCallsign=DL%2FQ1ABC&"), "{address}");
        assert_eq!(who_heard(REPORTER, "me&x=1"), None);
    }
}
