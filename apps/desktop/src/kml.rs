// SPDX-License-Identifier: MPL-2.0

//! Places for programs with maps: KML for Google Earth and others, GeoJSON for maps on the web.
//!
//! Both are open standards, <https://www.ogc.org/standards/kml/> and RFC 7946. They write the longitude first.

use std::fmt::Write;
use std::path::PathBuf;

use perfect_sdr_propagation::{Point, way};
use serde_json::{Value, json};

/// A place with a name, and perhaps the station that reached it from somewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    pub name: String,
    /// Lines of text below the name.
    pub about: Vec<String>,
    pub at: Point,
    /// Where a line to it begins.
    pub from: Option<Point>,
    /// When it was, such as 2026-12-24T18:30:00Z.
    pub time: Option<String>,
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            // Not allowed in XML, not even escaped.
            c if c.is_control() && !matches!(c, '\n' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

fn pair((latitude, longitude): Point) -> String {
    format!("{longitude:.5},{latitude:.5}")
}

/// A document for Google Earth and others.
pub fn kml(title: &str, marks: &[Mark]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<kml xmlns=\"http://www.opengis.net/kml/2.2\">\n<Document>\n",
    );
    let _ = writeln!(out, "<name>{}</name>", escape(title));
    out += "<Style id=\"way\"><LineStyle><color>b0ffffff</color><width>1.5</width></LineStyle></Style>\n";
    for mark in marks {
        let _ = write!(out, "<Placemark><name>{}</name>", escape(&mark.name));
        if !mark.about.is_empty() {
            let about = escape(&mark.about.join("\n"));
            let _ = write!(out, "<description>{about}</description>");
        }
        if let Some(time) = &mark.time {
            let _ = write!(out, "<TimeStamp><when>{}</when></TimeStamp>", escape(time));
        }
        let _ = writeln!(
            out,
            "<Point><coordinates>{},0</coordinates></Point></Placemark>",
            pair(mark.at)
        );
        if let Some(from) = mark.from {
            // Google Earth bends long lines over the ground by itself.
            let _ = writeln!(
                out,
                "<Placemark><name>{}</name><styleUrl>#way</styleUrl><LineString><tessellate>1</tessellate>\
                 <coordinates>{},0 {},0</coordinates></LineString></Placemark>",
                escape(&mark.name),
                pair(from),
                pair(mark.at)
            );
        }
    }
    out += "</Document>\n</kml>\n";
    out
}

/// The same for maps on the web.
pub fn geojson(marks: &[Mark]) -> String {
    let place = |(latitude, longitude): Point| {
        let short = |v: f64| (v * 1e5).round() / 1e5;
        json!([short(longitude), short(latitude)])
    };
    let mut features: Vec<Value> = Vec::new();
    for mark in marks {
        let about =
            json!({"name": mark.name, "description": mark.about.join("\n"), "time": mark.time});
        features.push(json!({
            "type": "Feature", "properties": about,
            "geometry": {"type": "Point", "coordinates": place(mark.at)},
        }));
        if let Some(from) = mark.from {
            let points = way(from, mark.at);
            // A line must not cross 180°, so it is cut there.
            let mut parts: Vec<Vec<Value>> = vec![Vec::new()];
            let mut last: Option<f64> = None;
            for point in points {
                if last.is_some_and(|l| (l - point.1).abs() > 180.0) {
                    parts.push(Vec::new());
                }
                last = Some(point.1);
                parts.last_mut().expect("at least one").push(place(point));
            }
            parts.retain(|p| p.len() > 1);
            features.push(json!({
                "type": "Feature", "properties": {"name": mark.name},
                "geometry": {"type": "MultiLineString", "coordinates": parts},
            }));
        }
    }
    let all = json!({"type": "FeatureCollection", "features": features});
    serde_json::to_string_pretty(&all).expect("only texts and numbers")
}

/// Writes places into a file of its own that a program for maps can open. The caller opens it with the system.
pub fn write(title: &str, marks: &[Mark]) -> Result<PathBuf, String> {
    let folder = crate::config::folder()
        .ok_or("There is no home folder")?
        .join("maps");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let name: String = title
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let path = folder.join(format!("{name}.kml"));
    std::fs::write(&path, kml(title, marks)).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks() -> Vec<Mark> {
        vec![
            Mark {
                name: "Q1ABC".into(),
                about: vec!["20 m <FT8> & more".into()],
                at: (35.68, 139.7),
                from: Some((50.1, 8.7)),
                time: Some("2026-12-24T18:30:00Z".into()),
            },
            Mark {
                name: "Q9\u{1}Z".into(),
                at: (-41.3, 174.8),
                ..Mark::default()
            },
        ]
    }

    #[test]
    fn writes_what_google_earth_reads() {
        let text = kml("My \"log\"", &marks());
        assert!(text.contains("<name>My &quot;log&quot;</name>"));
        assert!(text.contains("20 m &lt;FT8&gt; &amp; more"));
        assert!(text.contains("<coordinates>139.70000,35.68000,0</coordinates>"));
        assert!(
            text.contains("<coordinates>8.70000,50.10000,0 139.70000,35.68000,0</coordinates>")
        );
        assert!(text.contains("<name>Q9Z</name>"));
        assert_eq!(text.matches("<Placemark>").count(), 3);
        assert_eq!(
            text.matches("<Placemark>").count(),
            text.matches("</Placemark>").count()
        );
    }

    #[test]
    fn a_web_map_gets_lines_that_do_not_cross_the_edge() {
        let mut marks = marks();
        marks[1].from = Some((40.0, -120.0));
        let all: Value = serde_json::from_str(&geojson(&marks)).unwrap();
        let features = all["features"].as_array().unwrap();
        assert_eq!(features.len(), 4);
        assert_eq!(
            features[0]["geometry"]["coordinates"],
            json!([139.7, 35.68])
        );
        assert_eq!(
            features[1]["geometry"]["coordinates"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            features[3]["geometry"]["coordinates"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
}
