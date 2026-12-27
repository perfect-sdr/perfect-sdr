// SPDX-License-Identifier: MPL-2.0

//! The answers of the services on the web, and the questions for them.
//!
//! - Parks on the Air lists the stations that are in a park now.
//! - PSK Reporter collects what thousands of stations decode by themselves. It wants to be asked no more than once in
//!   five minutes (<https://pskreporter.info/pskdev.html>).
//! - HamQTH has the spots of the DX cluster, for networks that let nothing but the web through. It wants to be asked no
//!   more than once in 15 seconds, and that the user is told "Data provided by HamQTH.com"
//!   (<https://www.hamqth.com/developers.php>).
//! - World Wide Flora and Fauna lists the stations in its areas. It wants to be asked no more than once in 30 seconds,
//!   by a program that says in its User-Agent what it is and how to reach its makers (<https://spots.wwff.co/info>).

use roxmltree::Document;
use serde_json::{Value, json};

use crate::line::days;
use crate::{Program, Source, Spot, guess_mode, is_call, read_line};

pub const POTA: &str = "https://api.pota.app";
pub const REPORTER: &str = "https://retrieve.pskreporter.info";
pub const HAMQTH: &str = "https://www.hamqth.com";
pub const WWFF: &str = "https://spots.wwff.co";

/// The shortest time between two questions, in seconds.
pub const POTA_EVERY: f64 = 120.0;
pub const REPORTER_EVERY: f64 = 300.0;
pub const HAMQTH_EVERY: f64 = 60.0;
pub const WWFF_EVERY: f64 = 60.0;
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
        Some(Spot {
            call,
            frequency,
            mode: mode(word("mode"), frequency),
            spotter: word("spotter").to_ascii_uppercase(),
            comment: tidy(word("comments")),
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
    let spots = all.as_array()?.iter().filter_map(read);
    Some(spots.filter(|s| !ended(s)).collect())
}

/// Whoever has closed the station says so in the comment.
fn ended(spot: &Spot) -> bool {
    let mut words = spot.comment.split(|c: char| !c.is_alphanumeric());
    words.any(|w| w.eq_ignore_ascii_case("QRT"))
}

/// As in ADIF. If nobody said it, it is guessed.
fn mode(text: &str, hz: f64) -> String {
    match text.trim().to_ascii_uppercase() {
        m if m.is_empty() || m == "OTHER" => guess_mode(hz).into(),
        m if m == "USB" || m == "LSB" => "SSB".into(),
        m => m,
    }
}

fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where a spot is sent to Parks on the Air, with the body of [`pota_spot`] in a POST.
pub fn pota_spot_address(server: &str) -> String {
    format!("{server}/spot")
}

/// The body that tells Parks on the Air about a station in a park, also about oneself. Everybody sees it. If something is
/// missing, the answer says what.
pub fn pota_spot(spot: &Spot) -> Result<String, &'static str> {
    let call = |text: &str| Some(text.trim().to_ascii_uppercase()).filter(|c| is_call(c));
    let activator = call(&spot.call).ok_or("The callsign of the station is missing")?;
    let spotter = call(&spot.spotter).ok_or("Your callsign is missing")?;
    let Some((Program::Pota, reference)) = &spot.reference else {
        return Err("The number of the park is missing");
    };
    if spot.band().is_none() {
        return Err("The frequency is outside the amateur bands");
    }
    // To the hertz, without zeros at the end.
    let khz = (spot.frequency.round() / 1e3).to_string();
    let body = json!({
        "activator": activator,
        "spotter": spotter,
        "frequency": khz,
        "reference": reference,
        "mode": mode(&spot.mode, spot.frequency),
        "source": "Perfect SDR",
        "comments": tidy(&spot.comment),
    });
    Ok(body.to_string())
}

/// Whether Parks on the Air took a spot. It answers with the list of all spots, or says what was wrong. An answer with
/// another status than 200 is a refusal too, whatever it says.
pub fn read_pota_spot(text: &str) -> Result<(), String> {
    let answer: Value = serde_json::from_str(text).unwrap_or_default();
    if answer.is_array() {
        return Ok(());
    }
    let said = ["message", "error"].map(|name| answer[name].as_str());
    let said = said.into_iter().flatten().next().map(tidy);
    Err(said.unwrap_or_else(|| "Parks on the Air did not confirm the spot".into()))
}

/// The newest spots of the DX cluster at HamQTH.
pub fn hamqth_address(server: &str) -> String {
    format!("{server}/api/v2/spots?limit=200")
}

/// The answer of HamQTH, or `None` if it is something else.
pub fn read_hamqth(text: &str) -> Option<Vec<Spot>> {
    let all: Value = serde_json::from_str(text).ok()?;
    let read = |entry: &Value| {
        let word = |name: &str| entry[name].as_str().unwrap_or_default().trim();
        let (spotter, call) = (word("spotter"), word("dxcall"));
        let time = moment(word("time"))?;
        // It is the same as on a line of a cluster, so that everything in the comment is found in the same way.
        let (khz, comment) = (entry["freq"].as_f64()?, word("comment"));
        let line = format!("DX de {spotter}: {khz} {call} {comment} 0000Z");
        let mut spot = read_line(&line, time)?;
        spot.time = time;
        spot.source = Source::Web;
        spot.raw = String::new();
        match (word("mode"), spot.mode.as_str()) {
            (said @ ("CW" | "SSB"), _) => spot.mode = said.into(),
            // It does not say which one.
            ("DIGI", "CW" | "SSB" | "AM" | "FM" | "") => spot.mode = "DATA".into(),
            _ => {}
        }
        Some(spot)
    };
    Some(all["spots"].as_array()?.iter().filter_map(read).collect())
}

pub fn wwff_address(server: &str) -> String {
    format!("{server}/static/spots.json")
}

/// The stations in the areas of World Wide Flora and Fauna, or `None` if the answer is something else.
pub fn read_wwff(text: &str) -> Option<Vec<Spot>> {
    let all: Value = serde_json::from_str(text).ok()?;
    let read = |entry: &Value| {
        let word = |name: &str| entry[name].as_str().unwrap_or_default().trim();
        let call = word("activator").to_ascii_uppercase();
        let khz = entry["frequency_khz"].as_f64()?;
        let reference = word("reference").to_ascii_uppercase();
        if !is_call(&call) || !(100.0..=300e6).contains(&khz) || reference.is_empty() {
            return None;
        }
        let frequency = (khz * 1e3).round();
        let place = (entry["latitude"].as_f64()).zip(entry["longitude"].as_f64());
        Some(Spot {
            call,
            frequency,
            mode: mode(word("mode"), frequency),
            spotter: word("spotter").to_ascii_uppercase(),
            comment: tidy(word("remarks")),
            time: entry["spot_time"].as_f64()?,
            source: Source::Wwff,
            reference: Some((Program::Wwff, reference)),
            place: word("reference_name").into(),
            grid: place
                .and_then(|(lat, lon)| grid(lat, lon))
                .unwrap_or_default(),
            ..Spot::default()
        })
    };
    let spots = all.as_array()?.iter().filter_map(read);
    Some(spots.filter(|s| !ended(s)).collect())
}

/// The grid locator of a place in degrees, with six letters.
fn grid(latitude: f64, longitude: f64) -> Option<String> {
    let on_earth = (-90.0..90.0).contains(&latitude) && (-180.0..180.0).contains(&longitude);
    // Zero and zero is what services write if they do not know.
    if !on_earth || (latitude, longitude) == (0.0, 0.0) {
        return None;
    }
    // In small squares of 5 by 2.5 minutes, 24 to a square and 240 to a field.
    let (x, y) = ((longitude + 180.0) * 12.0, (latitude + 90.0) * 24.0);
    let (x, y) = (x as u32, y as u32);
    let letter = |first: u8, n: u32| char::from(first + n as u8);
    Some(String::from_iter([
        letter(b'A', x / 240),
        letter(b'A', y / 240),
        letter(b'0', x / 24 % 10),
        letter(b'0', y / 24 % 10),
        letter(b'a', x % 24),
        letter(b'a', y % 24),
    ]))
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
    fn reads_the_cluster_of_hamqth() {
        let text = r#"{"spots": [
            {"spotter": "Q2XYZ", "dxcall": "Q1ABC", "freq": 28003.6, "band": "10M", "mode": "CW",
             "comment": "loud DLFF-0001  tnx", "time": "2026-12-27T03:13:35Z", "dxcc": 376, "country": "Nowhere",
             "continent": "AS", "lotw": true, "eqsl": true},
            {"spotter": "Q2XYZ", "dxcall": "Q3ABC", "freq": 14090, "mode": "DIGI", "comment": "RTTY", "time": "2026-12-27T03:13:00Z"},
            {"spotter": "Q2XYZ", "dxcall": "Q3ABC", "freq": 14200.0, "mode": "DIGI", "comment": null, "time": "2026-12-27T03:13:00Z"},
            {"spotter": "Q2XYZ", "dxcall": "Q3ABC", "freq": 14205.0, "mode": null, "comment": "", "time": "2026-12-27T03:13:00Z"},
            {"spotter": "Q2XYZ", "dxcall": "Q3ABC", "freq": 14205.0, "mode": null, "comment": "", "time": "soon"},
            {"spotter": "Q2XYZ", "dxcall": "nobody", "freq": 14205.0, "time": "2026-12-27T03:13:00Z"},
            {"spotter": "Q2XYZ", "dxcall": "Q3ABC", "freq": "high", "time": "2026-12-27T03:13:00Z"},
            7]}"#;
        let spots = read_hamqth(text).unwrap();
        let modes: Vec<_> = spots.iter().map(|s| &*s.mode).collect();
        assert_eq!(modes, ["CW", "RTTY", "DATA", "SSB"]);
        let spot = &spots[0];
        assert_eq!((&*spot.call, &*spot.spotter), ("Q1ABC", "Q2XYZ"));
        assert_eq!((spot.frequency, spot.time), (28_003_600.0, 1_798_341_215.0));
        assert_eq!((spot.source, &*spot.raw), (Source::Web, ""));
        assert_eq!(spot.comment, "loud DLFF-0001 tnx");
        assert_eq!(spot.reference, Some((Program::Wwff, "DLFF-0001".into())));
        assert_eq!(read_hamqth(r#"{"spots": []}"#), Some(Vec::new()));
        for wrong in ["<html>", "[]", "{}", r#"{"detail": "limit"}"#] {
            assert_eq!(read_hamqth(wrong), None, "{wrong}");
        }
        assert!(hamqth_address(HAMQTH).starts_with("https://www.hamqth.com/api/v2/spots?"));
    }

    #[test]
    fn reads_flora_and_fauna() {
        let entry = |call: &str, khz: &str, mode: &str, remarks: &str| {
            format!(
                r#"{{"id": 1, "activator": "{call}", "frequency_khz": {khz}, "mode": "{mode}", "reference": "DLFF-0001",
                "reference_name": "Made-up Forest", "remarks": "{remarks}", "spotter": "q2xyz", "latitude": 50.1,
                "longitude": 8.7, "spot_time": 1798341215, "spot_time_formatted": "2026-12-27 03:13:35"}}"#
            )
        };
        let all = [
            entry("Q1ABC/P", "14285.5", "SSB", "cq  cq"),
            entry("Q3ABC", "7024", "OTHER", ""),
            entry("Q3ABC", "7024", "CW", "QRT tnx"),
            entry("nobody", "7024", "CW", ""),
            entry("Q3ABC", "null", "CW", ""),
        ];
        let spots = read_wwff(&format!("[{}]", all.join(","))).unwrap();
        assert_eq!(spots.len(), 2);
        let spot = &spots[0];
        assert_eq!((spot.frequency, spot.time), (14_285_500.0, 1_798_341_215.0));
        assert_eq!(
            (&*spot.grid, &*spot.place, &*spot.comment, &*spot.spotter),
            ("JO40ic", "Made-up Forest", "cq cq", "Q2XYZ")
        );
        assert_eq!(spot.reference, Some((Program::Wwff, "DLFF-0001".into())));
        assert_eq!((spot.source, &*spots[1].mode), (Source::Wwff, "CW"));
        assert_eq!(read_wwff("[]"), Some(Vec::new()));
        assert_eq!((read_wwff("{}"), read_wwff("Blocked")), (None, None));
    }

    #[test]
    fn finds_the_locator() {
        assert_eq!(grid(41.0, 29.0).unwrap(), "KN41ma");
        assert_eq!(grid(-89.99, -179.99).unwrap(), "AA00aa");
        assert_eq!(grid(89.99, 179.99).unwrap(), "RR99xx");
        for (lat, lon) in [(0.0, 0.0), (90.0, 0.0), (1.0, 180.0), (f64::NAN, 1.0)] {
            assert_eq!(grid(lat, lon), None);
        }
    }

    #[test]
    fn tells_of_a_station_in_a_park() {
        let good = Spot {
            call: "q1abc/p".into(),
            spotter: "Q2XYZ".into(),
            frequency: 14_285_500.0,
            reference: Some((Program::Pota, "DE-0001".into())),
            comment: " \"loud\"  here".into(),
            ..Spot::default()
        };
        let body: Value = serde_json::from_str(&pota_spot(&good).unwrap()).unwrap();
        assert_eq!(
            body,
            json!({
                "activator": "Q1ABC/P", "spotter": "Q2XYZ", "frequency": "14285.5", "reference": "DE-0001",
                "mode": "SSB", "source": "Perfect SDR", "comments": "\"loud\" here"
            })
        );
        type Change = fn(&mut Spot);
        let changes: [(Change, &str); 4] = [
            (|s| s.call = "nobody".into(), "The callsign of the station"),
            (|s| s.spotter.clear(), "Your callsign"),
            (
                |s| s.reference = Some((Program::Sota, "OE/TI-001".into())),
                "park",
            ),
            (|s| s.frequency = 1e6, "frequency"),
        ];
        for (change, what) in changes {
            let mut wrong = good.clone();
            change(&mut wrong);
            assert!(pota_spot(&wrong).unwrap_err().contains(what), "{what}");
        }
        assert_eq!(pota_spot_address(POTA), "https://api.pota.app/spot");
    }

    #[test]
    fn knows_whether_a_spot_was_taken() {
        assert_eq!(read_pota_spot(r#"[{"spotId": 1}]"#), Ok(()));
        let said = |text: &str| read_pota_spot(text).unwrap_err();
        assert_eq!(said(r#"{"message": "Invalid  park"}"#), "Invalid park");
        assert!(said("").contains("did not confirm"));
        assert!(said("<html>").contains("did not confirm"));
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
