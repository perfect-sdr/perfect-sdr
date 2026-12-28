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
    let mut spot = match is_fresh(line) {
        true => fresh(&line[6..], now),
        false => earlier(line),
    }?;
    spot.raw = line.into();
    let partner = locator_in(&spot.comment, &spot.spotter_grid);
    spot.grid = partner.unwrap_or_default();
    Some(spot)
}

/// Whether a line has the form of a new spot, not that of a list of earlier ones.
pub(crate) fn is_fresh(line: &str) -> bool {
    line.get(..6)
        .is_some_and(|start| start.eq_ignore_ascii_case("DX de "))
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

pub(crate) fn word(text: &str) -> Option<(&str, &str)> {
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
    let mode = named.unwrap_or_else(|| guess_mode(frequency));
    Some(Spot {
        call,
        frequency,
        qsx: qsx_in(comment, frequency, mode),
        mode: mode.to_string(),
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
pub(crate) fn clock(text: &str) -> Option<u32> {
    let digits = text.strip_suffix(['Z', 'z'])?;
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (hours, minutes): (u32, u32) = (digits[..2].parse().ok()?, digits[2..].parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// The last time it was so late. A spot from just before midnight belongs to yesterday.
pub(crate) fn latest(minutes: u32, now: f64) -> f64 {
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

/// A station listens at most this far from where it sends. In Hz.
const APART: f64 = 100e3;
/// "up 599" is a report, and so is "up 59".
const MOST_UP: f64 = 40.0;

/// Where a station listens if the comment says so, in Hz: "up 2", "dn 1", "QSX 7205", "listening 200-210".
///
/// "up" alone is what is usual for the mode: 1 kHz for Morse code, 5 for voices. Of a range the nearest end counts.
/// A comment that can be meant in another way gives nothing, because somebody may send on this frequency.
pub fn qsx_in(comment: &str, frequency: f64, mode: &str) -> Option<f64> {
    let text = comment.to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '!' | ':' | '='))
        .filter(|w| !w.is_empty())
        .collect();
    let found = (0..words.len()).find_map(|i| qsx_at(&words, i, frequency, mode))?;
    let apart = (found - frequency).abs();
    (10.0..=APART).contains(&apart).then_some(found.round())
}

fn qsx_at(words: &[&str], i: usize, frequency: f64, mode: &str) -> Option<f64> {
    let word = words[i];
    // "up2" is the same as "up 2".
    let split = word
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(word.len());
    let (name, glued) = word.split_at(split);
    let mut next = i + 1;
    if glued.is_empty() {
        while matches!(words.get(next), Some(&("on" | "by" | "about" | "abt"))) {
            next += 1;
        }
    }
    let number = match glued {
        "" => words.get(next).copied().unwrap_or_default(),
        glued => glued,
    };
    let after = words.get(if glued.is_empty() { next + 1 } else { i + 1 });
    let values = range(number).filter(|_| !after.is_some_and(|w| is_other_unit(w)));
    match name {
        "up" | "dn" | "down" => {
            let Some((first, last)) = values else {
                let plain = name == "up" && glued.is_empty() && is_plain_up(words, i);
                return match mode {
                    "CW" if plain => Some(frequency + 1e3),
                    "SSB" | "AM" if plain => Some(frequency + 5e3),
                    _ => None,
                };
            };
            if first.value >= 1000.0 {
                return nearest(first, last, frequency);
            }
            let khz = match last {
                Some(last) => first.value.min(last.value),
                None => first.value,
            };
            let way = if name == "up" { 1.0 } else { -1.0 };
            (khz > 0.0 && khz <= MOST_UP).then_some(frequency + way * khz * 1e3)
        }
        "qsx" | "listening" | "listen" | "listens" | "lsn" | "lstn" | "split" => {
            let (first, last) = values?;
            nearest(first, last, frequency)
        }
        _ => None,
    }
}

/// Whether "up" stands for itself, and is not a part of something like "tnx up" or "up to now".
fn is_plain_up(words: &[&str], i: usize) -> bool {
    const BEFORE: [&str; 12] = [
        "cw",
        "ssb",
        "usb",
        "lsb",
        "am",
        "cq",
        "split",
        "qsx",
        "listening",
        "lsn",
        "loud",
        "strong",
    ];
    const BEHIND: [&str; 14] = [
        "cw", "ssb", "usb", "lsb", "cq", "split", "qsx", "up", "tnx", "tu", "73", "loud", "strong",
        "only",
    ];
    let before = i == 0 || BEFORE.contains(&words[i - 1]);
    before && words.get(i + 1).is_none_or(|w| BEHIND.contains(w))
}

/// "up 10 dB" is no frequency.
fn is_other_unit(word: &str) -> bool {
    const UNITS: [&str; 16] = [
        "db", "dbm", "hz", "wpm", "w", "watts", "watt", "kw", "m", "min", "mins", "h", "hrs",
        "hours", "days", "qsos",
    ];
    UNITS.contains(&word)
}

#[derive(Clone, Copy)]
struct Number {
    value: f64,
    /// Digits before the point.
    digits: usize,
    point: bool,
}

/// "2", "1-3", "200/210", "5+", "2khz"
fn range(text: &str) -> Option<(Number, Option<Number>)> {
    let (first, rest) = number(text)?;
    let rest = rest.trim_start_matches("khz").trim_start_matches('k');
    if matches!(rest, "" | "+" | "." | "-" | "/" | "mhz") {
        return Some((first, None));
    }
    let (last, rest) = number(rest.strip_prefix(['-', '/'])?)?;
    matches!(rest, "" | "k" | "khz" | "mhz" | "+" | ".").then_some((first, Some(last)))
}

fn number(text: &str) -> Option<(Number, &str)> {
    let count = |t: &str| t.bytes().take_while(u8::is_ascii_digit).count();
    let digits = count(text);
    let behind = match text[digits..].strip_prefix('.') {
        Some(rest) => count(rest),
        None => 0,
    };
    let point = behind > 0;
    let end = digits + if point { behind + 1 } else { 0 };
    let value = text[..end].parse().ok()?;
    let number = Number {
        value,
        digits,
        point,
    };
    (digits > 0).then_some((number, &text[end..]))
}

/// A frequency as people write it next to `frequency`: 7205, 14.205 or 205. The nearest end of a range.
fn nearest(first: Number, last: Option<Number>, frequency: f64) -> Option<f64> {
    let hz = |n: Number| {
        let megahertz = (frequency / 1e6).floor();
        let near = |hz: f64| (hz - frequency).abs() <= APART;
        [
            (n.value >= 1000.0).then_some(n.value * 1e3),
            n.point.then_some(n.value * 1e6),
            (n.digits == 3 && n.value < 1000.0).then_some(megahertz * 1e6 + n.value * 1e3),
        ]
        .into_iter()
        .flatten()
        .find(|hz| near(*hz))
    };
    let apart = |hz: &f64| (hz - frequency).abs();
    [hz(first), last.and_then(hz)]
        .into_iter()
        .flatten()
        .min_by(|a, b| apart(a).total_cmp(&apart(b)))
}

/// The locator of the station that was heard, if the comment says it as people on VHF write it: "JO40<>KN41",
/// "JO40<ES>KN41", "JO40 -> KN41" or "loc KN41". The own one comes first, unless it is known to be the other.
fn locator_in(comment: &str, own: &str) -> Option<String> {
    let text = comment.to_ascii_uppercase();
    let is_word = |c: char| c.is_ascii_alphanumeric();
    if let Some((left, right)) = text.rsplit_once('>') {
        // What is between < and > says how the signal came.
        let left = match left.rsplit_once('<') {
            Some((before, way)) if way.len() <= 4 && way.chars().all(is_word) => before,
            _ => left.trim_end_matches(['-', '=']),
        };
        let left = left.trim_end().rsplit(|c| !is_word(c)).next()?;
        let right = right.trim_start().split(|c| !is_word(c)).next()?;
        if is_locator(left) && is_locator(right) {
            let same = !own.is_empty() && right.get(..4) == own.to_ascii_uppercase().get(..4);
            return Some(if same { left } else { right }.into());
        }
        return None;
    }
    let mut words = text.split(|c| !is_word(c)).filter(|w| !w.is_empty());
    words.find(|w| matches!(*w, "LOC" | "LOCATOR" | "GRID"))?;
    words.next().filter(|w| is_locator(w)).map(Into::into)
}

/// Stricter than [`is_grid`], for a text that can be anything.
fn is_locator(text: &str) -> bool {
    let bytes = text.as_bytes();
    is_grid(text)
        && bytes[..2].iter().all(|b| (b'A'..=b'R').contains(b))
        && bytes[4..].iter().all(|b| (b'A'..=b'X').contains(b))
}

/// 27-Dec-2026
pub(crate) fn day(text: &str) -> Option<f64> {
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
    fn finds_where_a_station_listens() {
        let of = |comment: &str, khz: f64, mode| {
            qsx_in(comment, khz * 1e3, mode).map(|hz| (hz - khz * 1e3) / 1e3)
        };
        for (comment, khz, up) in [
            ("up 2", 14_025.0, 2.0),
            ("UP2", 14_025.0, 2.0),
            ("up 1-3 loud", 14_025.0, 1.0),
            ("up 1.5", 14_025.0, 1.5),
            ("split up 5", 14_195.0, 5.0),
            ("up 5-10khz", 14_195.0, 5.0),
            ("up 5 khz", 14_195.0, 5.0),
            ("dn 1", 7010.0, -1.0),
            ("down 1", 7010.0, -1.0),
            ("QSX 7205", 7150.0, 55.0),
            ("QSX 14.205", 14_195.0, 10.0),
            ("qsx: 14205.5", 14_195.0, 10.5),
            ("QSX 205", 14_195.0, 10.0),
            ("QSX 805", 3795.0, 10.0),
            ("listening 200-210", 14_195.0, 5.0),
            ("listening on 14205", 14_195.0, 10.0),
            ("qsx up 5", 14_195.0, 5.0),
            ("up 14205", 14_195.0, 10.0),
            ("CW up", 14_025.0, 1.0),
            ("up tnx", 14_025.0, 1.0),
        ] {
            assert_eq!(of(comment, khz, "CW"), Some(up), "{comment}");
        }
        assert_eq!(of("up", 14_195.0, "SSB"), Some(5.0));
        assert_eq!(of("up", 14_074.0, "FT8"), None);
        for comment in [
            "",
            "CQ up 599",
            "up 59",
            "tnx up",
            "up to now",
            "up < 2",
            "sigs up 10 dB",
            "up 5nn",
            "QSX 21205",
            "QSX 14.195",
            "QSX 5",
            "QSX via QRZ",
            "split 5",
            "upper 5",
            "band down",
            "up 0",
            "up 2 min",
            "up ü 2",
            "QSX 14.205.5.",
            "up 99999999999999999999999999",
        ] {
            assert_eq!(of(comment, 14_195.0, "SSB"), None, "{comment}");
        }
        let line = "DX de Q2XYZ: 14025.0 Q1ABC CW up 2 0333Z\x07";
        let spot = read_line(line, NOW).unwrap();
        assert_eq!(spot.qsx, Some(14_027_000.0));
        assert_eq!(spot.raw, "DX de Q2XYZ: 14025.0 Q1ABC CW up 2 0333Z");
    }

    #[test]
    fn finds_the_locator_of_the_station() {
        let grid = |comment: &str, own: &str| {
            let line = format!("DX de Q2XYZ: 144174.0 Q1ABC {comment} 0333Z {own}");
            read_line(&line, NOW).unwrap().grid
        };
        assert_eq!(grid("JO40<>KN41", ""), "KN41");
        assert_eq!(grid("JO40 -> KN41 loud", ""), "KN41");
        assert_eq!(grid("jo40ab<ES>kn41cd", ""), "KN41CD");
        assert_eq!(grid("KN41<>JO40", "JO40"), "KN41");
        assert_eq!(grid("FT8 loc: KN41", ""), "KN41");
        for unsure in [
            "in KN41",
            "-7 dB > KN41",
            "JO40<>",
            "loc nice",
            "<>",
            "ZZ99<>KN41",
        ] {
            assert_eq!(grid(unsure, "JO40"), "", "{unsure}");
        }
        let line = " 144174.0 Q1ABC 26-Dec-2026 2359Z JO40<MS>KN41 <Q2XYZ>";
        let spot = read_line(line, NOW).unwrap();
        assert_eq!(
            (spot.grid.as_str(), spot.spotter.as_str()),
            ("KN41", "Q2XYZ")
        );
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
