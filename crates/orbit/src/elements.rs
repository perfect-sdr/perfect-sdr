// SPDX-License-Identifier: MPL-2.0

//! Reads orbital elements.

use std::sync::Arc;

use sgp4::{Classification, Constants, Elements, chrono::NaiveDateTime};

use crate::{Motion, Orbit};

/// Orbital elements as they are published. Angles in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kepler {
    pub inclination: f64,
    /// Right ascension of the ascending node.
    pub node: f64,
    pub eccentricity: f64,
    pub perigee: f64,
    pub anomaly: f64,
    /// Turns per day, and by how much half of that changes in a day.
    pub motion: f64,
    pub change: f64,
    pub drag: f64,
}

/// One satellite of a file, and the lines about it.
pub struct Source {
    pub orbit: Orbit,
    /// A table with one line or a TLE, which [`Orbit::from_text`] reads again.
    pub text: String,
}

impl Orbit {
    /// Reads a table whose first line names the columns, as CelesTrak sends it. Lines that make no sense are left out.
    pub fn from_csv(text: &str) -> Vec<Self> {
        let mut lines = text.lines().map(cells);
        let Some(head) = lines.next() else {
            return Vec::new();
        };
        lines
            .filter_map(|line| {
                let text = |name: &str| {
                    let column = head.iter().position(|h| h == name)?;
                    line.get(column).map(|cell| cell.trim())
                };
                let number = |name: &str| text(name)?.parse::<f64>().ok().filter(|n| n.is_finite());
                Self::new(Elements {
                    object_name: text("OBJECT_NAME").map(String::from),
                    international_designator: None,
                    norad_id: text("NORAD_CAT_ID")?.parse().ok()?,
                    classification: Classification::Unclassified,
                    datetime: NaiveDateTime::parse_from_str(text("EPOCH")?, "%Y-%m-%dT%H:%M:%S%.f")
                        .ok()?,
                    mean_motion_dot: number("MEAN_MOTION_DOT")?,
                    mean_motion_ddot: number("MEAN_MOTION_DDOT")?,
                    drag_term: number("BSTAR")?,
                    element_set_number: 0,
                    inclination: number("INCLINATION")?,
                    right_ascension: number("RA_OF_ASC_NODE")?,
                    eccentricity: number("ECCENTRICITY")?,
                    argument_of_perigee: number("ARG_OF_PERICENTER")?,
                    mean_anomaly: number("MEAN_ANOMALY")?,
                    mean_motion: number("MEAN_MOTION")?,
                    revolution_number: 0,
                    ephemeris_type: 0,
                })
            })
            .collect()
    }

    /// Reads the two lines of a TLE. Satellites with a number above 339999 have none.
    pub fn from_tle(name: &str, first: &str, second: &str) -> Option<Self> {
        let elements = Elements::from_tle(Some(name.into()), first.as_bytes(), second.as_bytes());
        Self::new(elements.ok()?)
    }

    /// Reads a whole file: a table as CSV, or TLEs of two or three lines each. What makes no sense is left out, and lines
    /// that begin with # are remarks.
    pub fn from_text(text: &str) -> Vec<Source> {
        let head = text.lines().next().unwrap_or_default();
        if head.contains("NORAD_CAT_ID") {
            let one = |line: &str| {
                let text = format!("{head}\n{line}");
                let orbit = Self::from_csv(&text).pop()?;
                Some(Source { orbit, text })
            };
            return text.lines().skip(1).filter_map(one).collect();
        }
        let mut lines = text
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .peekable();
        let mut name = "";
        let mut all = Vec::new();
        while let Some(line) = lines.next() {
            let second = lines.peek().filter(|l| l.starts_with("2 ")).copied();
            let (true, Some(second)) = (line.starts_with("1 "), second) else {
                name = line.strip_prefix("0 ").unwrap_or(line).trim();
                continue;
            };
            lines.next();
            if let Some(mut orbit) = Self::from_tle(name, line, second) {
                if orbit.name.is_empty() {
                    orbit.name = orbit.number.to_string();
                }
                let text = format!("{}\n{line}\n{second}", orbit.name);
                all.push(Source { orbit, text });
            }
            name = "";
        }
        all
    }

    fn new(elements: Elements) -> Option<Self> {
        // The elements are made with the older model of the earth (WGS 72), so they only fit to that one.
        let constants = Constants::from_elements_afspc_compatibility_mode(&elements).ok()?;
        let epoch = elements.datetime.and_utc();
        Some(Self {
            number: elements.norad_id,
            name: elements.object_name.unwrap_or_default(),
            epoch: epoch.timestamp() as f64 + f64::from(epoch.timestamp_subsec_nanos()) / 1e9,
            period: 86_400.0 / elements.mean_motion,
            stationary: (0.99..1.02).contains(&elements.mean_motion)
                && elements.inclination < 3.0
                && elements.eccentricity < 0.02,
            kepler: Some(Kepler {
                inclination: elements.inclination,
                node: elements.right_ascension,
                eccentricity: elements.eccentricity,
                perigee: elements.argument_of_perigee,
                anomaly: elements.mean_anomaly,
                motion: elements.mean_motion,
                change: elements.mean_motion_dot,
                drag: elements.drag_term,
            }),
            motion: Motion::Elements(Arc::new(constants)),
        })
    }
}

/// The cells of a line; a cell in quotes may contain commas.
fn cells(line: &str) -> Vec<String> {
    let mut cells = vec![String::new()];
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => cells.push(String::new()),
            _ => cells.last_mut().expect("at least one cell").push(c),
        }
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,\
        ARG_OF_PERICENTER,MEAN_ANOMALY,EPHEMERIS_TYPE,CLASSIFICATION_TYPE,NORAD_CAT_ID,ELEMENT_SET_NO,REV_AT_EPOCH,\
        BSTAR,MEAN_MOTION_DOT,MEAN_MOTION_DDOT";

    #[test]
    fn a_table_gives_the_same_as_a_tle() {
        let line = "ISS (ZARYA),1998-067A,2026-12-23T06:03:40.942080,15.49963127,.0006709,51.6325,84.3206,158.3556,\
            201.7718,0,U,25544,999,60106,.92815E-4,.4839E-4,0";
        let tle = Orbit::from_tle(
            "ISS (ZARYA)",
            "1 25544U 98067A   26357.25255720  .00004839  00000-0  92815-4 0  9994",
            "2 25544  51.6325  84.3206 0006709 158.3556 201.7718 15.49963127601068",
        )
        .unwrap();
        let all = Orbit::from_csv(&format!("{HEAD}\r\n{line}\r\n"));
        let [csv] = all.as_slice() else {
            panic!("{} orbits", all.len());
        };
        assert_eq!(
            (csv.number, csv.name.as_str(), csv.stationary),
            (25544, "ISS (ZARYA)", false)
        );
        assert!((csv.epoch - tle.epoch).abs() < 1e-4);
        let (a, b) = (
            csv.at(csv.epoch + 9e4).unwrap(),
            tle.at(csv.epoch + 9e4).unwrap(),
        );
        assert!((a.latitude - b.latitude).abs() < 1e-5 && (a.height - b.height).abs() < 1e-3);
    }

    #[test]
    fn reads_whole_files() {
        let lines = "1 25544U 98067A   26357.25255720  .00004839  00000-0  92815-4 0  9994\n\
            2 25544  51.6325  84.3206 0006709 158.3556 201.7718 15.49963127601068";
        let text =
            format!("# from a friend\r\n0 ISS (ZARYA)\r\n{lines}\r\n\n{lines}\nbroken\n1 2\n");
        let all = Orbit::from_text(&text);
        let names: Vec<&str> = all.iter().map(|s| s.orbit.name.as_str()).collect();
        assert_eq!(names, ["ISS (ZARYA)", "25544"]);
        let kepler = all[0].orbit.kepler.unwrap();
        assert_eq!(
            (kepler.inclination, kepler.eccentricity),
            (51.6325, 0.0006709)
        );

        let line = "\"NEW, ONE\",,2026-12-23T06:03:40,14.2,.001,98.0,84.3,158.3,201.7,0,U,100123,1,1,.1E-4,0,0";
        let table = format!("{HEAD}\n{line}\nbroken\n{line}\n");
        let all = Orbit::from_text(&table);
        assert_eq!(all.len(), 2);
        for source in all {
            let again = Orbit::from_text(&source.text);
            assert_eq!(again[0].orbit.epoch, source.orbit.epoch);
        }
        assert!(Orbit::from_text("").is_empty());
        assert!(Orbit::from_text("<html>No").is_empty());
    }

    #[test]
    fn survives_nonsense() {
        let high = "\"NEW, ONE\",,2026-12-23T06:03:40,14.2,.001,98.0,84.3,158.3,201.7,0,U,100123,1,1,.1E-4,0,0";
        for (text, count) in [
            ("", 0),
            ("No GP data found", 0),
            (HEAD, 0),
            (&format!("{HEAD}\nISS,,yesterday,15.5"), 0),
            (
                &format!("{HEAD}\nISS,,2026-12-23T06:03:40,NaN,2,1,1,1,1,0,U,1,1,1,0,0,0"),
                0,
            ),
            // Numbers with six digits have no TLE any more.
            (&format!("{HEAD}\nbroken\n{high}"), 1),
        ] {
            let all = Orbit::from_csv(text);
            assert_eq!(all.len(), count, "{text}");
            assert!(
                all.iter()
                    .all(|o| o.name == "NEW, ONE" && o.number == 100_123)
            );
        }
    }
}
