// SPDX-License-Identifier: MPL-2.0

//! The lines of a DX cluster.
//!
//! A new spot has the same form on every kind of node, a list of earlier ones begins with the frequency:
//!
//! ```text
//! DX de Q2XYZ-#:   14025.0  Q1ABC        CW    24 dB  22 WPM  CQ      0333Z
//!  14025.0 Q1ABC       27-Dec-2026 0333Z  up 2                <Q2XYZ>
//! ```

use crate::{Source, Spot, guess_mode, is_call, reference_in};

const DAY: f64 = 86_400.0;
/// The clock of a node may be ahead of ours by this much.
const AHEAD: f64 = 1800.0;

/// Words in a comment that name a mode, and what ADIF calls it.
const MODES: [(&str, &str); 24] = [
    ("CW", "CW"),
    ("FT8", "FT8"),
    ("FT-8", "FT8"),
    ("FT4", "FT4"),
    ("FT-4", "FT4"),
    ("SSB", "SSB"),
    ("USB", "SSB"),
    ("LSB", "SSB"),
    ("PHONE", "SSB"),
    ("FM", "FM"),
    ("AM", "AM"),
    ("RTTY", "RTTY"),
    ("PSK", "PSK"),
    ("PSK31", "PSK"),
    ("BPSK", "PSK"),
    ("PSK63", "PSK"),
    ("JS8", "JS8"),
    ("JT65", "JT65"),
    ("JT9", "JT9"),
    ("Q65", "Q65"),
    ("MSK144", "MSK144"),
    ("OLIVIA", "OLIVIA"),
    ("SSTV", "SSTV"),
    ("WSPR", "WSPR"),
];

/// Reads a line of a cluster. `now` is needed because a new spot only says the time of day.
pub fn read_line(line: &str, now: f64) -> Option<Spot> {
    // Some nodes ring a bell with every spot.
    let line: String = line
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line = line.trim();
    match line.get(..6) {
        Some(start) if start.eq_ignore_ascii_case("DX de ") => fresh(&line[6..], now),
        _ => earlier(line),
    }
}

/// Q2XYZ:   14025.0  Q1ABC   comment   0333Z KN41
fn fresh(line: &str, now: f64) -> Option<Spot> {
    let (spotter, rest) = line.split_once(':')?;
    let (khz, rest) = word(rest)?;
    let (call, rest) = word(rest)?;
    let mut comment = rest.trim();
    let mut time = now;
    // Behind the time there can be the grid locator of whoever heard it.
    let mut place = String::new();
    for _ in 0..2 {
        let (before, last) = comment
            .rsplit_once(char::is_whitespace)
            .unwrap_or(("", comment));
        if let Some(minutes) = clock(last) {
            comment = before.trim_end();
            time = latest(minutes, now);
            break;
        }
        // Only if the time is there too, otherwise it belongs to the comment.
        let next = before.trim_end().rsplit(char::is_whitespace).next();
        if !is_grid(last) || next.and_then(clock).is_none() {
            break;
        }
        place = last.to_string();
        comment = before.trim_end();
    }
    let mut spot = spot(khz, call, spotter.trim(), comment, time)?;
    spot.spotter_grid = place;
    Some(spot)
}

/// 14025.0 Q1ABC 27-Dec-2026 0333Z comment <Q2XYZ>
fn earlier(line: &str) -> Option<Spot> {
    let (khz, rest) = word(line)?;
    let (call, rest) = word(rest)?;
    let (date, rest) = word(rest)?;
    let (time, rest) = word(rest)?;
    let (comment, spotter) = rest.trim().strip_suffix('>')?.rsplit_once('<')?;
    let time = day(date)? + f64::from(clock(time)?) * 60.0;
    spot(khz, call, spotter.trim(), comment.trim(), time)
}

fn word(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    (end > 0).then(|| text.split_at(end))
}

fn spot(khz: &str, call: &str, spotter: &str, comment: &str, time: f64) -> Option<Spot> {
    let khz: f64 = khz.parse().ok()?;
    let call = call.to_ascii_uppercase();
    if !(100.0..=300e6).contains(&khz) || !is_call(&call) {
        return None;
    }
    let frequency = (khz * 1e3).round();
    let skimmer = spotter.ends_with("-#");
    let words = || comment.split(|c: char| c.is_whitespace() || c == ',');
    let named = words().find_map(|w| {
        let w = w.to_ascii_uppercase();
        MODES.iter().find(|m| m.0 == w).map(|m| m.1)
    });
    // 24 dB
    let level = comment.split_whitespace().collect::<Vec<_>>();
    let level = level
        .windows(2)
        .find(|w| w[1].eq_ignore_ascii_case("dB"))
        .and_then(|w| w[0].parse().ok());
    Some(Spot {
        call,
        frequency,
        mode: named.unwrap_or_else(|| guess_mode(frequency)).to_string(),
        spotter: spotter.to_ascii_uppercase(),
        comment: comment.split_whitespace().collect::<Vec<_>>().join(" "),
        time,
        source: match skimmer {
            true => Source::Skimmer,
            false => Source::Cluster,
        },
        reference: reference_in(comment),
        level,
        ..Spot::default()
    })
}

/// 0333Z in minutes.
fn clock(text: &str) -> Option<u32> {
    let digits = text.strip_suffix(['Z', 'z'])?;
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (hours, minutes): (u32, u32) = (digits[..2].parse().ok()?, digits[2..].parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// The last time it was so late. A spot from just before midnight belongs to yesterday.
fn latest(minutes: u32, now: f64) -> f64 {
    let time = (now / DAY).floor() * DAY + f64::from(minutes) * 60.0;
    match time - now {
        apart if apart > AHEAD => time - DAY,
        apart if apart < AHEAD - DAY => time + DAY,
        _ => time,
    }
    .min(now)
}

fn is_grid(text: &str) -> bool {
    let bytes = text.as_bytes();
    matches!(bytes.len(), 4 | 6)
        && bytes[..2].iter().all(u8::is_ascii_alphabetic)
        && bytes[2..4].iter().all(u8::is_ascii_digit)
        && bytes[4..].iter().all(u8::is_ascii_alphabetic)
}

/// 27-Dec-2026
fn day(text: &str) -> Option<f64> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let mut parts = text.split('-');
    let day: i64 = parts.next()?.parse().ok()?;
    let month = parts.next()?.to_ascii_lowercase();
    let month = MONTHS.iter().position(|m| *m == month)? as i64 + 1;
    let year: i64 = parts.next()?.parse().ok()?;
    ((1..=31).contains(&day) && (1970..3000).contains(&year)).then(|| days(year, month, day) * DAY)
}

/// Days since 1970.
pub(crate) fn days(year: i64, month: i64, day: i64) -> f64 {
    // The year begins in March, so that the day of a leap year is its last one.
    let (year, month) = match month {
        1 | 2 => (year - 1, month + 9),
        _ => (year, month - 3),
    };
    let leaps = year / 4 - year / 100 + year / 400;
    (year * 365 + leaps + (month * 306 + 5) / 10 + day - 1 - 719_468) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-27 03:35 UTC.
    const NOW: f64 = 1_798_342_500.0;

    #[test]
    fn reads_a_spot() {
        let line =
            "DX de Q2XYZ:     14195.0  q1abc/p      SSB POTA DE-0001 loud          0333Z\x07\x07";
        let spot = read_line(line, NOW).unwrap();
        assert_eq!(spot.call, "Q1ABC/P");
        assert_eq!(spot.frequency, 14_195_000.0);
        assert_eq!((spot.mode.as_str(), spot.band_name()), ("SSB", "20 m"));
        assert_eq!(spot.comment, "SSB POTA DE-0001 loud");
        assert_eq!(
            (spot.spotter.as_str(), spot.source),
            ("Q2XYZ", Source::Cluster)
        );
        assert_eq!(spot.reference.unwrap().1, "DE-0001");
        assert_eq!(spot.time, NOW - 120.0);
    }

    #[test]
    fn reads_what_a_skimmer_found() {
        let line = "DX de Q2XYZ-#:14025.0  Q1ABC          CW    24 dB  22 WPM  CQ      0335Z KN41";
        let spot = read_line(line, NOW).unwrap();
        assert_eq!(spot.source, Source::Skimmer);
        assert_eq!((spot.level, spot.mode.as_str()), (Some(24), "CW"));
        assert_eq!(spot.comment, "CW 24 dB 22 WPM CQ");
        assert_eq!(
            (spot.spotter_grid.as_str(), spot.place.as_str()),
            ("KN41", "")
        );
        // The grid belongs to the comment if there is no time before it.
        let line = "DX de Q2XYZ: 14025.0 Q1ABC in KN41";
        assert_eq!(read_line(line, NOW).unwrap().comment, "in KN41");
    }

    #[test]
    fn reads_a_list_of_earlier_spots() {
        let line = " 14074.5 Q1ABC       26-Dec-2026 2359Z  up < 2               <Q2XYZ>";
        let spot = read_line(line, NOW).unwrap();
        assert_eq!(spot.time, NOW - 215.0 * 60.0 - 60.0);
        assert_eq!(
            (spot.comment.as_str(), spot.mode.as_str()),
            ("up < 2", "FT8")
        );
        assert_eq!(spot.spotter, "Q2XYZ");
    }

    #[test]
    fn a_time_belongs_to_the_day_that_fits() {
        let midnight = (NOW / DAY).floor() * DAY;
        assert_eq!(latest(1439, midnight + 60.0), midnight - 60.0);
        // Its clock is a little ahead.
        assert_eq!(latest(3, midnight + 60.0), midnight + 60.0);
        assert_eq!(latest(0, midnight - 60.0), midnight - 60.0);
    }

    #[test]
    fn leaves_out_the_rest() {
        for line in [
            "",
            "login: ",
            "Hello Q1ABC, this is Q0NODE in Nowhere",
            "To ALL de Q2XYZ: net on 3650",
            "WWV de Q2XYZ <00Z> : SFI=88, A=5, K=1",
            "DX de Q2XYZ: high Q1ABC",
            "DX de Q2XYZ: 14025.0 -",
            "DX de Q2XYZ: -5 Q1ABC",
            "DX de Q2XYZ: NaN Q1ABC",
            "DX de Q2XYZ",
            "DX de",
            "DX dé ü",
            "14025.0 Q1ABC 99-Dec-2026 0333Z x <Q2XYZ>",
        ] {
            assert_eq!(read_line(line, NOW), None, "{line}");
        }
    }
}
