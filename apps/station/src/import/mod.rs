// SPDX-License-Identifier: MPL-2.0

//! Moving in from another program that shows a radio in the browser: reads the settings of WebSDR or OpenWebRX and makes a public
//! page of them. Nothing of the other program is changed, so its owner can go back at any time.
//!
//! What cannot come along is said, see [`Note`]. The page stays off until its owner switches it on, because the other program
//! still holds the radios.

mod openwebrx;
mod websdr;

use std::path::{Path, PathBuf};

use perfect_sdr_engine::{Mode, usb};
use serde_json::{Map, Value, json};

use crate::config::{ALL, Config, LABELS};
use crate::save;
use crate::setup::{changed, page_changed};
use crate::web::labels::Label;
use crate::web::{Ranges, picture_kind, start_in};

/// Largest file with settings in bytes.
const LARGEST: u64 = 8 << 20;
/// Most folders in a home that are looked into.
const MOST_FOLDERS: usize = 300;

/// Something the owner should know. The text is always the same, so that the app can translate it.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// With `{}` in the place of `with`.
    text: &'static str,
    with: String,
}

impl Note {
    fn new(text: &'static str, with: impl Into<String>) -> Self {
        let with = with.into();
        Self { text, with }
    }

    fn json(&self) -> Value {
        json!({"text": self.text, "with": self.with})
    }
}

/// A band as the other program has it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Band {
    name: String,
    /// Address of the radio.
    radio: String,
    /// In Hz.
    center: f64,
    width: f64,
    gain_db: Option<f64>,
    correction_ppm: f64,
    start: Option<(f64, Option<Mode>)>,
    antenna: String,
    /// Where visitors begin who have not chosen.
    is_first: bool,
}

impl Band {
    fn edges(&self) -> (f64, f64) {
        (
            self.center - self.width / 2.0,
            self.center + self.width / 2.0,
        )
    }
}

/// What was found in the settings of the other program.
#[derive(Clone, Debug, Default)]
pub struct Found {
    program: &'static str,
    file: PathBuf,
    /// Settings of the page, called as in ours.
    about: Map<String, Value>,
    bands: Vec<Band>,
    labels: Vec<Label>,
    logo: Option<PathBuf>,
    notes: Vec<Note>,
}

impl Found {
    /// Reads the settings. `path` is the file or the folder of the other program.
    pub fn read(path: &Path) -> Result<Self, String> {
        let file = settings_in(path).ok_or_else(|| {
            format!(
                "{}: there are no settings of WebSDR (websdr.cfg) or OpenWebRX (settings.json)",
                path.display()
            )
        })?;
        let text = read(&file)?;
        let mut found = match text.trim_start().starts_with('{') {
            true => openwebrx::read(&text, &file, &usb::list())?,
            false => websdr::read(&text, &file)?,
        };
        if found.bands.is_empty() && found.notes.is_empty() {
            return Err(format!("{}: there is no band in it", file.display()));
        }
        found.file = file;
        Ok(found)
    }

    fn note(&mut self, text: &'static str, with: impl Into<String>) {
        let note = Note::new(text, with);
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    /// Leaves out what a page cannot have, and says so.
    fn fit(&mut self, open: &Ranges) {
        let mut bands: Vec<Band> = Vec::new();
        for mut band in std::mem::take(&mut self.bands) {
            let (low, high) = band.edges();
            let start = start_in(open, low, high, band.start);
            if let Some((hz, mode)) = start {
                band.start = Some((hz, Some(mode)));
            }
            if start.is_none() {
                self.note("The band {} is left out, because nothing in it is open to visitors. Open its range first, then move in again", band.name);
            } else if bands.iter().any(|b| b.radio == band.radio) {
                self.note(
                    "The band {} is left out, because its radio already has another one",
                    band.name,
                );
            } else {
                bands.push(band);
            }
        }
        self.bands = bands;
    }

    /// For the app.
    pub fn json(&self) -> Value {
        let bands = self.bands.iter().map(|band| {
            let (hz, mode) = band.start.unwrap_or((band.center, None));
            json!({
                "name": band.name, "radio": band.radio, "center": band.center / 1e3, "width": band.width / 1e3,
                "frequency": hz / 1e3, "mode": mode.map(Mode::label), "antenna": band.antenna,
            })
        });
        json!({
            "program": self.program,
            "file": self.file.display().to_string(),
            "bands": bands.collect::<Vec<_>>(),
            "about": self.about,
            "labels": self.labels.len(),
            "has_logo": self.logo.is_some(),
            "notes": self.notes.iter().map(Note::json).collect::<Vec<_>>(),
        })
    }

    /// The settings of the page, off.
    fn page(&self, logo: Option<&str>) -> Value {
        let mut page = self.about.clone();
        page.insert("on".into(), false.into());
        if let Some(logo) = logo {
            page.insert("logo".into(), logo.into());
        }
        let bands = self.bands.iter().map(|band| {
            let (hz, mode) = band.start.unwrap_or((band.center, None));
            json!({
                "name": band.name,
                "radio": band.radio,
                "center": band.center / 1e3,
                "width": band.width / 1e3,
                "gain": band.gain_db,
                "correction_ppm": (band.correction_ppm != 0.0).then_some(band.correction_ppm),
                "frequency": hz / 1e3,
                "mode": mode.map(Mode::label),
                "antenna": band.antenna,
                "first": band.is_first.then_some(true),
            })
        });
        page.insert("band".into(), bands.collect());
        page.into()
    }

    /// Writes it into the settings of the station. What was there before is kept beside it.
    fn save(&self, settings: &Path) -> Result<(), String> {
        if self.bands.is_empty() {
            return Err("There is no band that could be taken over".into());
        }
        let failed = |e: std::io::Error| format!("{}: {e}", settings.display());
        let old = std::fs::read_to_string(settings).map_err(failed)?;
        let before = |file: &Path| {
            let mut name = file.as_os_str().to_owned();
            name.push(".before-import");
            PathBuf::from(name)
        };
        let logo = self.logo.as_ref().and_then(|from| {
            let bytes = std::fs::read(from).ok()?;
            let kind = picture_kind(&bytes)?.strip_prefix("image/")?;
            let name = format!("station-logo.{kind}");
            Some((name, bytes))
        });
        let folder = settings.parent();
        let radios = self.radios(&old, folder);
        // The old bands would mix with the new ones.
        let text = page_changed(&old, &json!({"on": false, "band": null}), folder)?;
        let text = page_changed(
            &text,
            &self.page(logo.as_ref().map(|l| l.0.as_str())),
            folder,
        )?;
        let text = changed(&text, &json!({"radios": radios}), folder)?;
        save(&before(settings), &old).map_err(failed)?;
        if let Some((name, bytes)) = logo {
            std::fs::write(settings.with_file_name(name), bytes).map_err(failed)?;
        }
        if !self.labels.is_empty() {
            let file = settings.with_file_name(LABELS);
            if let Ok(old) = std::fs::read_to_string(&file) {
                save(&before(&file), &old).map_err(failed)?;
            }
            let lines: Vec<String> = self.labels.iter().map(Label::line).collect();
            save(&file, &(lines.join("\n") + "\n")).map_err(failed)?;
        }
        save(settings, &text).map_err(failed)
    }

    /// The radios of the station with those of the bands. Whoever has named none gets only these: other sticks may belong to
    /// an `rtl_tcp` that goes on.
    fn radios(&self, old: &str, folder: Option<&Path>) -> Vec<String> {
        let mut all = Config::read(old, folder)
            .map(|c| c.radios)
            .unwrap_or_default();
        all.retain(|r| r != ALL);
        for band in &self.bands {
            if !all.contains(&band.radio) {
                all.push(band.radio.clone());
            }
        }
        all
    }
}

/// What there is to take over for a station with these settings, and takes it over if `saves`. Without `from` it looks in the usual
/// places.
pub fn move_in(settings: &Path, from: Option<&Path>, saves: bool) -> Result<Found, String> {
    let from = match from {
        Some(from) => from.to_path_buf(),
        None => usual_places().into_iter().next().ok_or(
            "There is no WebSDR and no OpenWebRX in the usual places of this computer. Name its folder",
        )?,
    };
    let mut found = Found::read(&from)?;
    let config = Config::load(settings)?;
    let open = config.open_to_visitors();
    found.fit(&open);
    if saves {
        found.save(settings)?;
    }
    Ok(found)
}

/// What is said on the command line.
pub fn told(found: &Found, saves: bool) -> String {
    let mut lines = vec![format!("{} in {}", found.program, found.file.display())];
    for band in &found.bands {
        let (low, high) = band.edges();
        lines.push(format!(
            "  Band {}: {} to {} kHz from {}",
            band.name,
            low / 1e3,
            high / 1e3,
            band.radio
        ));
    }
    for (key, value) in &found.about {
        let value = value.as_str().map_or(value.to_string(), String::from);
        lines.push(format!("  {key}: {value}"));
    }
    if !found.labels.is_empty() {
        lines.push(format!("  Names of frequencies: {}", found.labels.len()));
    }
    if let Some(logo) = &found.logo {
        lines.push(format!("  Logo: {}", logo.display()));
    }
    if !found.notes.is_empty() {
        lines.push("\nGood to know:".into());
    }
    for note in &found.notes {
        lines.push(format!("  {}.", note.text.replace("{}", &note.with)));
    }
    lines.push(String::new());
    lines.push(
        match saves {
            true => {
                "It is in the settings of this station now, and the old settings are beside them in a file that ends with .before-import. \
                 Stop the other program, then write on = true below [public] and start the station again, or switch the public page on in the app."
            }
            false => "Nothing is changed yet. Add --save to take it over.",
        }
        .into(),
    );
    lines.join("\n")
}

fn read(file: &Path) -> Result<String, String> {
    let failed = |e: std::io::Error| format!("{}: {e}", file.display());
    let size = std::fs::metadata(file).map_err(failed)?.len();
    if size > LARGEST {
        return Err(format!(
            "{}: this is too large for settings",
            file.display()
        ));
    }
    // Old files are not always in UTF-8.
    let bytes = std::fs::read(file).map_err(failed)?;
    Ok(match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => e.as_bytes().iter().map(|b| char::from(*b)).collect(),
    })
}

/// The file with the settings, if this is one or a folder that has one.
fn settings_in(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.into());
    }
    let names = [
        "settings.json",
        "websdr.cfg",
        "cfg/websdr.cfg",
        "dist11/websdr.cfg",
    ];
    names.iter().map(|n| path.join(n)).find(|f| f.is_file())
}

/// Folders of this computer that have such settings.
pub fn usual_places() -> Vec<PathBuf> {
    let mut places = vec![PathBuf::from("/var/lib/openwebrx")];
    let own = std::env::home_dir().into_iter();
    let others = std::fs::read_dir("/home").into_iter().flatten().flatten();
    let others = others.map(|e| e.path());
    let homes = own
        .chain(others)
        .chain(["/opt".into(), "/usr/local".into(), "/srv".into()]);
    for home in homes {
        places.push(home.clone());
        let inside = std::fs::read_dir(home).into_iter().flatten().flatten();
        let inside = inside.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
        places.extend(inside.map(|e| e.path()).take(MOST_FOLDERS));
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for place in places {
        // Many programs have a settings.json.
        let file = settings_in(&place).filter(|f| {
            let is_websdr = f.extension().is_some_and(|e| e == "cfg");
            is_websdr || read(f).is_ok_and(|text| text.contains("\"sdrs\""))
        });
        if file.is_some() && !found.contains(&place) {
            found.push(place);
        }
    }
    found
}

/// Text without the marks of a web page.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        let Some(end) = rest[at..].find('>') else {
            break;
        };
        out.push_str(&rest[..at]);
        // Two lines do not become one word.
        out.push(' ');
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    for (mark, sign) in [
        ("&nbsp;", " "),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&deg;", "°"),
        ("&amp;", "&"),
    ] {
        out = out.replace(mark, sign);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leaves_the_marks_out() {
        let text = "A <b>loop</b> &amp; a<br/>dipole, 3 < 4";
        assert_eq!(plain(text), "A loop & a dipole, 3 < 4");
    }

    #[test]
    fn moves_in_and_keeps_what_was_there() {
        let folder = std::env::temp_dir().join(format!("psdr-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let old = folder.join("websdr");
        std::fs::create_dir_all(old.join("cfg")).unwrap();
        std::fs::create_dir_all(old.join("pub2")).unwrap();
        std::fs::write(
            old.join("websdr.cfg"),
            "maxusers 30\ntcpport 8901\norg qth JO62\norg logo own.png\norg description Hill, a trial\ninitial 7090 lsb\n\
             band 80m\ndevice !rtlsdr localhost:1234 2\nsamplerate 1024000\ncenterfreq 3650\n\
             band 40m\ndevice !rtlsdr localhost:1235 0\nsamplerate 2048000\ncenterfreq 7100\nantenna Dipole\n\
             band broadcast\ndevice !rtlsdr localhost:1236 0\nsamplerate 1024000\ncenterfreq 9400\n",
        )
        .unwrap();
        std::fs::write(old.join("cfg/stationinfo.txt"), "7090 Net\n").unwrap();
        std::fs::write(old.join("pub2/own.png"), b"\x89PNG\r\n").unwrap();
        let settings = folder.join("station.toml");
        std::fs::write(
            &settings,
            "name = \"Hill\"\npassword = \"abcd-efgh-ijkm\"\nradio = \"all\"\n[public]\ncallsign = \"Q0ABC\"\n[[public.band]]\ncenter = 145000\nwidth = 960\n",
        )
        .unwrap();
        let shown = move_in(&settings, Some(&old), false).unwrap();
        assert_eq!(shown.bands.len(), 2);
        assert!(!folder.join("station.toml.before-import").exists());
        move_in(&settings, Some(&old), true).unwrap();
        let config = Config::load(&settings).unwrap();
        assert!(config.public.is_none(), "it stays off");
        assert_eq!(config.radios, ["localhost:1234", "localhost:1235"]);
        let text = std::fs::read_to_string(&settings).unwrap();
        let on = page_changed(&text, &json!({"on": true}), None).unwrap();
        let public = Config::read(&on, None).unwrap().public.unwrap();
        assert_eq!((public.port, public.listeners), (8901, 30));
        assert_eq!(public.about.callsign, "Q0ABC");
        assert_eq!(public.about.logo, "station-logo.png");
        let second = &public.bands[1];
        assert_eq!((second.frequency, second.width), (7.09e6, 2.048e6));
        assert!(second.is_first && second.antenna == "Dipole");
        assert!(folder.join("station-logo.png").exists());
        assert!(folder.join("station-labels.txt").exists());
        assert!(folder.join("station.toml.before-import").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
