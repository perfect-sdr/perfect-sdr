// SPDX-License-Identifier: MPL-2.0

//! The satellites in Google Earth: a small file that is opened there once, and beside it one that the app writes again
//! every few seconds and that the first one loads.

use std::path::{Path, PathBuf};

use perfect_sdr_logbook::write_safely;
use serde_json::{Value, json};

use super::scene::colors;
use crate::config;
use crate::orbit::{self, SATELLITES};
use crate::sat::together;
use crate::station::{Station, now};

pub const SWITCH: &str = "Google Earth file";
pub const OPEN: &str = "Open in Google Earth";
pub const TILT: &str = "Google Earth tilt";
pub const TURN: &str = "Google Earth direction";
pub const FOLLOWS: &str = "Google Earth follows the satellite";
pub const DIRECTIONS: [&str; 8] = [
    "North",
    "North-east",
    "East",
    "South-east",
    "South",
    "South-west",
    "West",
    "North-west",
];

/// Seconds between two versions.
const EVERY: u32 = 5;
/// The file that a person opens, and the one that changes.
const LINK: &str = "Perfect SDR satellites.kml";
const DATA: &str = "satellites.kml";

#[derive(Default)]
pub struct Earth {
    written: f64,
    /// Why the file could not be written.
    problem: Option<String>,
    /// A file that is to be opened with the program of the system for it.
    pub open: Option<PathBuf>,
}

fn escaped(text: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// KML has the opacity first and red last.
fn color(rgb: u32, opacity: u32) -> String {
    let part = |shift: u32| rgb >> shift & 0xff;
    format!(
        "{opacity:02x}{:02x}{:02x}{:02x}",
        part(0),
        part(8),
        part(16)
    )
}

fn document(content: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<kml xmlns=\"http://www.opengis.net/kml/2.2\">\n{content}</kml>\n"
    )
}

/// The file that loads the other one again and again. With `follows` the camera goes where that one says.
fn link(follows: bool) -> String {
    document(&format!(
        "<NetworkLink>\n<name>Perfect SDR</name>\n<open>1</open>\n<flyToView>{}</flyToView>\n<Link>\n<href>{DATA}</href>\n\
         <refreshMode>onInterval</refreshMode>\n<refreshInterval>{EVERY}</refreshInterval>\n</Link>\n</NetworkLink>\n",
        u8::from(follows)
    ))
}

/// Places as KML wants them: east, north and the height in m.
fn places(points: impl Iterator<Item = (f64, f64, f64)>) -> String {
    let place = |(latitude, longitude, height): (f64, f64, f64)| {
        format!("{longitude:.4},{latitude:.4},{:.0}", height * 1e3)
    };
    points.map(place).collect::<Vec<_>>().join(" ")
}

fn style(color_of_line: &str, width: f32) -> String {
    format!(
        "<Style><LineStyle><color>{color_of_line}</color><width>{width}</width></LineStyle></Style>\n"
    )
}

fn mark(name: &str, about: &str, style: &str, place: (f64, f64, f64), high: bool) -> String {
    // A line leads from a satellite down to the ground.
    let mode = match high {
        true => "<extrude>1</extrude><altitudeMode>absolute</altitudeMode>",
        false => "",
    };
    format!(
        "<Placemark>\n<name>{}</name>\n<description>{}</description>\n{style}<Point>{mode}<coordinates>{}</coordinates></Point>\n</Placemark>\n",
        escaped(name),
        escaped(about),
        places(std::iter::once(place))
    )
}

fn way(name: &str, style: &str, high: bool, places: &str) -> String {
    let mode = match high {
        true => "<altitudeMode>absolute</altitudeMode>",
        false => "<tessellate>1</tessellate>",
    };
    format!(
        "<Placemark>\n<name>{}</name>\n{style}<LineString>{mode}<coordinates>{places}</coordinates></LineString>\n</Placemark>\n",
        escaped(name)
    )
}

fn folder() -> Result<PathBuf, String> {
    let folder = config::folder().ok_or("There is no folder for the file")?;
    Ok(folder.join("google-earth"))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Cannot write {}: {e}", path.display());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    write_safely(path, text.as_bytes()).map_err(failed)
}

impl Station {
    /// The satellites of the map as KML.
    pub fn earth_file(&self) -> String {
        let time = self.sky_time();
        let plotted = self.plotted();
        let colors = colors(self.mark_color(), plotted.len());
        let mut parts = String::new();
        let look = |place: (f64, f64, f64)| {
            let turn = DIRECTIONS.iter().position(|d| *d == self.option(TURN));
            let tilt = self.option(TILT).trim_end_matches('°');
            // Far enough away that a good part of its footprint is seen.
            let range = (place.2 * 4.0).clamp(1500.0, 30_000.0) * 1e3;
            format!(
                "<LookAt><longitude>{:.4}</longitude><latitude>{:.4}</latitude><altitude>0</altitude>\
                 <heading>{}</heading><tilt>{tilt}</tilt><range>{range:.0}</range></LookAt>\n",
                place.1,
                place.0,
                turn.unwrap_or(0) * 45
            )
        };
        let mut camera = String::new();
        for (i, line) in plotted.iter().zip(colors) {
            let (name, Some(at)) = (SATELLITES[*i].name, self.sky.at(*i, time)) else {
                continue;
            };
            let place = (at.latitude, at.longitude, at.height);
            if *i == self.tracked && self.is_on(FOLLOWS) {
                camera = look(place);
            }
            let about = match self.sky.view(*i, time) {
                Some(v) => format!(
                    "Azimuth {:.0}°, elevation {:.0}°, {} away, {} high",
                    v.azimuth,
                    v.elevation,
                    self.sat_far(v.distance),
                    self.sat_far(at.height)
                ),
                None => format!("{} high", self.sat_far(at.height)),
            };
            parts += &format!("<Folder>\n<name>{}</name>\n", escaped(name));
            let line_style = style(&color(line, 0xff), 2.0);
            parts += &mark(name, &about, &line_style, place, true);
            if self.is_on("Footprint") {
                let ring = orbit::footprint(&at).concat().into_iter();
                let ring = ring.map(|(x, y)| (90.0 - f64::from(y), f64::from(x) - 180.0, 0.0));
                parts += &way("Footprint", &line_style, false, &places(ring));
            }
            let [before, after] = self.track_seconds(*i);
            for (name, from, to, opacity) in [
                ("Before", time - before, time, 0x70),
                ("After", time, time + after, 0xff),
            ] {
                let step = ((to - from) / 200.0).max(30.0);
                let steps = ((to - from) / step) as usize;
                if steps == 0 {
                    continue;
                }
                let points = (0..=steps).filter_map(|n| {
                    let p = self.sky.at(*i, from + n as f64 * step)?;
                    Some((p.latitude, p.longitude, p.height))
                });
                let track = style(&color(line, opacity), 2.0);
                parts += &way(name, &track, true, &places(points));
            }
            parts += "</Folder>\n";
        }
        if let Some(home) = self.sky.home() {
            let call = match self.text("Callsign").trim() {
                "" => "My station",
                call => call,
            };
            let place = (home.latitude, home.longitude, 0.0);
            parts += &mark(call, "", "", place, false);
        }
        if self.is_on(together::SHOWN) {
            for station in self.stations_ticked() {
                if let Some(place) = station.location() {
                    let place = (place.latitude, place.longitude, 0.0);
                    parts += &mark(&station.name, &station.place, "", place, false);
                }
            }
        }
        let when = format!(
            "{} {} {}",
            self.sat_date(time),
            self.sat_second(time),
            self.sat_zone()
        );
        document(&format!(
            "<Document>\n<name>Satellites, {when}</name>\n<open>1</open>\n{camera}{parts}</Document>\n"
        ))
    }

    fn write_earth(&mut self) -> Result<PathBuf, String> {
        let folder = folder()?;
        write(&folder.join(DATA), &self.earth_file())?;
        let path = folder.join(LINK);
        let text = link(self.is_on(FOLLOWS));
        // Google Earth looks at this one only when it is opened.
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            write(&path, &text)?;
        }
        Ok(path)
    }

    /// Writes the file again while it is switched on.
    pub(super) fn follow_earth(&mut self, now: f64) {
        let due = !(0.0..f64::from(EVERY)).contains(&(now - self.sat.maps.earth.written));
        if crate::MOBILE || !self.is_on(SWITCH) || !due {
            return;
        }
        self.sat.maps.earth.written = now;
        let problem = self.write_earth().err();
        if let Some(problem) = &problem
            && self.sat.maps.earth.problem.as_ref() != Some(problem)
        {
            self.complain("satellites", problem.clone());
        }
        self.sat.maps.earth.problem = problem;
    }

    /// Switches the file on and gives it to the program that shows such files.
    pub fn open_earth(&mut self) {
        if crate::MOBILE {
            return self.say("Google Earth works together with this app only on a computer");
        }
        if !self.is_on(SWITCH) {
            self.toggle(SWITCH);
        }
        self.sat.maps.earth.written = now();
        match self.write_earth() {
            Ok(path) => {
                self.sat.maps.earth.open = Some(path);
                self.say("Opening the satellites. Google Earth Pro has to be installed");
            }
            Err(e) => self.say(e),
        }
    }

    pub fn earth_words(&self) -> String {
        match (&self.sat.maps.earth.problem, self.is_on(SWITCH)) {
            (Some(problem), true) => problem.clone(),
            (_, true) => "The file is kept up to date".into(),
            _ => "Needs Google Earth Pro on this computer".into(),
        }
    }

    pub fn earth_state(&self) -> Value {
        json!({
            "on": self.is_on(SWITCH),
            "file": folder().ok().map(|f| f.join(LINK)),
            "problem": self.sat.maps.earth.problem,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_google_earth_reads() {
        assert_eq!(color(0xe6c63c, 0x7f), "7f3cc6e6");
        assert_eq!(escaped("A & <B>\n"), "A &amp; &lt;B&gt;");
        assert_eq!(
            places([(50.5, -9.0, 0.42)].into_iter()),
            "-9.0000,50.5000,420"
        );
        let link = link(true);
        assert!(link.contains("<href>satellites.kml</href>") && link.contains("<flyToView>1<"));
        let mark = mark("Q1ABC & co", "", "", (1.0, 2.0, 3.0), true);
        assert!(mark.contains("<name>Q1ABC &amp; co</name>"));
        assert!(mark.contains("<coordinates>2.0000,1.0000,3000</coordinates>"));
    }
}
