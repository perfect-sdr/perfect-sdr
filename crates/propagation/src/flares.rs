// SPDX-License-Identifier: MPL-2.0

//! X-rays of the sun, measured by the GOES satellites. A flare takes shortwave away on the day side of the earth within
//! minutes.

use serde_json::Value;

use crate::space::moment;

/// The five classes, and the flux in W/m² at which each begins.
pub const CLASSES: [(char, f64); 5] = [
    ('A', 1e-8),
    ('B', 1e-7),
    ('C', 1e-6),
    ('M', 1e-5),
    ('X', 1e-4),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Flare {
    pub begin: f64,
    /// When it was strongest.
    pub most: f64,
    /// Its class then, such as M1.4.
    pub class: String,
    pub end: Option<f64>,
}

/// The class of a flux, such as C1.3.
pub fn class(flux: f64) -> String {
    let found = CLASSES.iter().rev().find(|c| flux >= c.1);
    let (letter, start) = found.copied().unwrap_or(CLASSES[0]);
    format!("{letter}{:.1}", (flux / start * 10.0 + 1e-6).floor() / 10.0)
}

/// Reads a file such as `xrays-3-day.json`: time and flux from 0.1 to 0.8 nm, the oldest first.
pub fn read(json: &str) -> Vec<(f64, f64)> {
    let all: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    all.iter()
        .filter(|e| e.get("energy").and_then(Value::as_str) == Some("0.1-0.8nm"))
        .filter_map(|e| {
            let flux = e.get("flux")?.as_f64().filter(|f| *f > 0.0)?;
            Some((moment(e.get("time_tag")?.as_str()?)?, flux))
        })
        .collect()
}

/// Reads `xray-flares-latest.json`: the last flare.
pub fn read_flare(json: &str) -> Option<Flare> {
    let all: Value = serde_json::from_str(json).ok()?;
    let entry = all.get(0)?;
    let time = |name: &str| moment(entry.get(name)?.as_str()?);
    Some(Flare {
        begin: time("begin_time")?,
        most: time("max_time")?,
        class: entry.get("max_class")?.as_str()?.to_string(),
        end: time("end_time"),
    })
}

/// Puts newer values behind older ones.
pub fn joined(old: &[(f64, f64)], new: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let start = new.first().map_or(f64::INFINITY, |n| n.0);
    let before = old.iter().filter(|o| o.0 < start);
    before.chain(new).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_classes() {
        for (flux, name) in [
            (4.316e-7, "B4.3"),
            (1e-6, "C1.0"),
            (2.5e-5, "M2.5"),
            (1.2e-3, "X12.0"),
            (5e-9, "A0.5"),
        ] {
            assert_eq!(class(flux), name);
        }
    }

    #[test]
    fn reads_the_long_waves_and_the_last_flare() {
        let json = r#"[{"time_tag": "2026-12-24T00:01:00Z", "flux": 1.0e-08, "energy": "0.05-0.4nm"},
            {"time_tag": "2026-12-24T00:01:00Z", "flux": 5.9e-07, "energy": "0.1-0.8nm"},
            {"time_tag": "2026-12-24T00:02:00Z", "flux": 0.0, "energy": "0.1-0.8nm"}]"#;
        assert_eq!(read(json), [(1_798_070_460.0, 5.9e-7)]);
        let json = r#"[{"time_tag": "2026-12-27T18:30:00Z", "current_class": "B4.3", "begin_time": "2026-12-24T00:00:00Z",
            "max_time": "2026-12-24T00:06:00Z", "max_class": "M1.4", "end_time": null}]"#;
        let flare = read_flare(json).unwrap();
        assert_eq!((flare.class.as_str(), flare.end), ("M1.4", None));
        assert_eq!(flare.most - flare.begin, 360.0);
        assert_eq!(read_flare("[]"), None);
    }

    #[test]
    fn newer_values_replace_older_ones() {
        let old = [(1.0, 0.1), (2.0, 0.1), (3.0, 0.1)];
        assert_eq!(joined(&old, &[(3.0, 0.5), (4.0, 0.5)]).len(), 4);
        assert_eq!(joined(&old, &[]), old);
    }
}
