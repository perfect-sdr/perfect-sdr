// SPDX-License-Identifier: MPL-2.0

//! The colors of the waterfall from weak to strong: those of the app, those of the person's own files and the ones that
//! are being put together in the settings.
//!
//! A file has a `name` and a `palette` as in a theme, and lies in the folder `colors` beside the themes. A whole theme can
//! lie there too, then only its waterfall counts.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use toml::{Table, Value};

use super::Palette;
use crate::themes::{self, keep, mix};

/// Place from 0 to 1, and the color as `0xrrggbb`.
pub type Step = (f32, u32);

/// The colors that are put together in the settings.
pub const OWN: &str = "My colors";
/// So many steps have own colors.
pub const STEPS: usize = 6;
/// What the editor begins with.
pub const FIRST: &str = "0 #000000, 20 #0a1c40, 45 #156078, 65 #3fae7a, 85 #f0c84a, 100 #fff6da";

/// Made for this app, each for another taste or another light.
pub const MADE: [(&str, &[Step]); 22] = [
    (
        "Dawn",
        &[
            (0.0, 0x000000),
            (0.22, 0x1b1440),
            (0.45, 0x6a2a6e),
            (0.65, 0xd0586a),
            (0.83, 0xf7a868),
            (1.0, 0xfff2c8),
        ],
    ),
    (
        "Ember",
        &[
            (0.0, 0x000000),
            (0.25, 0x2a0a06),
            (0.5, 0x8c1c0c),
            (0.72, 0xe2511a),
            (0.88, 0xffa438),
            (1.0, 0xfff0b4),
        ],
    ),
    (
        "Copper",
        &[
            (0.0, 0x000000),
            (0.25, 0x2c1710),
            (0.5, 0x7a4226),
            (0.75, 0xc98350),
            (0.9, 0xf0c090),
            (1.0, 0xfff4e4),
        ],
    ),
    (
        "Rust",
        &[
            (0.0, 0x000000),
            (0.2, 0x1c2420),
            (0.42, 0x4a4a36),
            (0.65, 0xa6602c),
            (0.85, 0xe8a050),
            (1.0, 0xfff0d2),
        ],
    ),
    (
        "Honey",
        &[
            (0.0, 0x000000),
            (0.25, 0x241a04),
            (0.5, 0x7a560a),
            (0.75, 0xdca014),
            (0.9, 0xffd24a),
            (1.0, 0xfffbe0),
        ],
    ),
    (
        "Lemon",
        &[
            (0.0, 0x000000),
            (0.25, 0x1e2208),
            (0.5, 0x6c7414),
            (0.75, 0xc8cc28),
            (1.0, 0xffffd0),
        ],
    ),
    (
        "Moss",
        &[
            (0.0, 0x000000),
            (0.25, 0x131c0c),
            (0.5, 0x3c5424),
            (0.75, 0x86a044),
            (0.9, 0xc8d880),
            (1.0, 0xfafff0),
        ],
    ),
    (
        "Forest",
        &[
            (0.0, 0x000000),
            (0.25, 0x06200f),
            (0.5, 0x0f5c2c),
            (0.72, 0x36a24c),
            (0.88, 0x9adc7a),
            (1.0, 0xf6ffe2),
        ],
    ),
    (
        "Mint",
        &[
            (0.0, 0x000000),
            (0.25, 0x04221e),
            (0.5, 0x0e6a5a),
            (0.75, 0x44c8a0),
            (0.9, 0xaaf0d2),
            (1.0, 0xffffff),
        ],
    ),
    (
        "Lagoon",
        &[
            (0.0, 0x000000),
            (0.2, 0x06183a),
            (0.42, 0x0c5a80),
            (0.65, 0x18a8a0),
            (0.85, 0x90e4b4),
            (1.0, 0xfffff0),
        ],
    ),
    (
        "Ocean",
        &[
            (0.0, 0x000000),
            (0.25, 0x041a34),
            (0.5, 0x0a4a88),
            (0.72, 0x2a90d0),
            (0.88, 0x8ccdf4),
            (1.0, 0xffffff),
        ],
    ),
    (
        "Midnight",
        &[
            (0.0, 0x000000),
            (0.3, 0x0c1030),
            (0.55, 0x2c3a8c),
            (0.78, 0x7088e0),
            (1.0, 0xf0f4ff),
        ],
    ),
    (
        "Violet",
        &[
            (0.0, 0x000000),
            (0.25, 0x1a0c34),
            (0.5, 0x50309a),
            (0.75, 0x9c78e0),
            (0.9, 0xd4c0fa),
            (1.0, 0xffffff),
        ],
    ),
    (
        "Orchid",
        &[
            (0.0, 0x000000),
            (0.25, 0x280a2c),
            (0.5, 0x86267e),
            (0.75, 0xdc6cc4),
            (0.9, 0xf8bce8),
            (1.0, 0xffffff),
        ],
    ),
    (
        "Rose",
        &[
            (0.0, 0x000000),
            (0.25, 0x2a0c1a),
            (0.5, 0x90304e),
            (0.75, 0xe87a8c),
            (0.9, 0xfcc4c4),
            (1.0, 0xfffafa),
        ],
    ),
    (
        "Cherry",
        &[
            (0.0, 0x000000),
            (0.3, 0x2c0410),
            (0.58, 0xa00c28),
            (0.8, 0xf0405a),
            (1.0, 0xffe6ea),
        ],
    ),
    (
        "Coffee",
        &[
            (0.0, 0x000000),
            (0.3, 0x20160f),
            (0.58, 0x6a4e38),
            (0.8, 0xb89a7c),
            (1.0, 0xfff8ee),
        ],
    ),
    (
        "Moonlight",
        &[
            (0.0, 0x000000),
            (0.25, 0x12181e),
            (0.5, 0x3e4e5e),
            (0.75, 0x94a8b8),
            (1.0, 0xfbfdff),
        ],
    ),
    (
        "Paper",
        &[
            (0.0, 0xffffff),
            (0.25, 0xe6e8ea),
            (0.5, 0xa4aab2),
            (0.75, 0x4c5460),
            (1.0, 0x000000),
        ],
    ),
    (
        "Sunlight",
        &[
            (0.0, 0xfffcf2),
            (0.25, 0xe4ecd8),
            (0.45, 0x88bcb0),
            (0.65, 0x2c78a4),
            (0.85, 0x5a2a86),
            (1.0, 0x7c0424),
        ],
    ),
    (
        "Night red",
        &[
            (0.0, 0x000000),
            (0.3, 0x200000),
            (0.65, 0x8a0000),
            (1.0, 0xff2a1a),
        ],
    ),
    (
        "Bands",
        &[
            (0.0, 0x000000),
            (0.2, 0x102048),
            (0.21, 0x1c4fa0),
            (0.4, 0x1c4fa0),
            (0.41, 0x1ea078),
            (0.6, 0x1ea078),
            (0.61, 0xd8c030),
            (0.8, 0xd8c030),
            (0.81, 0xe85c24),
            (1.0, 0xffe8e0),
        ],
    ),
];

/// A file of the person, as it was when it could last be read.
struct File {
    stamp: Option<(SystemTime, u64)>,
    name: &'static str,
    steps: Vec<Step>,
}

#[derive(Default)]
struct Ramps {
    own: Vec<Step>,
    files: BTreeMap<PathBuf, File>,
    /// Counts the changes, for pictures that must be drawn again.
    version: u32,
}

thread_local! {
    static RAMPS: RefCell<Ramps> = RefCell::new(Ramps {
        own: read_own(FIRST).unwrap_or_default(),
        ..Default::default()
    });
}

pub fn version() -> u32 {
    RAMPS.with_borrow(|r| r.version)
}

impl Palette {
    /// The colors with this name. A file that is not there yet may still come, as from another device.
    pub fn named(name: &str) -> Self {
        let made = || MADE.iter().position(|m| m.0 == name);
        match Self::ALL.into_iter().find(|p| p.label() == name) {
            Some(palette) => palette,
            None if name == OWN => Self::Own,
            None => match made() {
                Some(index) => Self::Made(index),
                None => Self::File(keep(name)),
            },
        }
    }

    /// Everything that can be chosen.
    pub fn names() -> Vec<&'static str> {
        let app = Self::ALL.map(Self::label).into_iter();
        let made = MADE.iter().map(|m| m.0);
        let mut all: Vec<&'static str> = app.chain(made).chain([OWN]).collect();
        RAMPS.with_borrow(|r| {
            for file in r.files.values().filter(|f| !f.steps.is_empty()) {
                if !all.contains(&file.name) {
                    all.push(file.name);
                }
            }
        });
        all
    }

    /// Its steps from weak to strong. Without its file a palette looks like that of the theme.
    pub fn steps(self) -> Vec<Step> {
        let steps = match self {
            Self::Theme => return themes::theme().palette.clone(),
            Self::Made(index) => MADE[index].1.to_vec(),
            Self::Own => RAMPS.with_borrow(|r| r.own.clone()),
            Self::File(name) => RAMPS.with_borrow(|r| {
                let mut files = r.files.values();
                let file = files.find(|f| f.name == name);
                file.map(|f| f.steps.clone()).unwrap_or_default()
            }),
            _ => {
                let packed = |c: &[f32; 3]| c.iter().fold(0, |sum, c| sum << 8 | *c as u32);
                self.stops().iter().map(|(x, c)| (*x, packed(c))).collect()
            }
        };
        match steps.is_empty() {
            true => themes::theme().palette.clone(),
            false => steps,
        }
    }
}

/// The color at a place from 0 to 1.
pub fn color_at(steps: &[Step], x: f32) -> u32 {
    let upper = steps.iter().position(|s| x <= s.0);
    let upper = upper.unwrap_or(steps.len() - 1).max(1);
    let ((from, a), (to, b)) = (steps[upper - 1], steps[upper]);
    mix(a, b, (x - from) / (to - from))
}

/// Exactly [`STEPS`] steps that look like the given ones as well as they can.
pub fn six(steps: &[Step]) -> Vec<Step> {
    let mut six = steps.to_vec();
    while six.len() < STEPS {
        // Into the widest gap, where it changes nothing yet.
        let gap = |i: &usize| six[*i].0 - six[*i - 1].0;
        let widest = (1..six.len()).max_by(|a, b| gap(a).total_cmp(&gap(b)));
        let at = widest.unwrap_or(1);
        let x = ((six[at - 1].0 + six[at].0) * 50.0).round() / 100.0;
        six.insert(at, (x, color_at(steps, x)));
    }
    if six.len() > STEPS {
        let even = |i: usize| i as f32 / (STEPS - 1) as f32;
        return (0..STEPS)
            .map(|i| (even(i), color_at(steps, even(i))))
            .collect();
    }
    six
}

/// As they are kept in the settings: `0 #000000, 20 #102030`, with the places in percent.
pub fn write_own(steps: &[Step]) -> String {
    let step = |(x, color): &Step| format!("{:.0} #{color:06x}", x * 100.0);
    steps.iter().map(step).collect::<Vec<_>>().join(", ")
}

pub fn read_own(text: &str) -> Result<Vec<Step>, String> {
    let step = |part: &str| {
        let (place, color) = part.trim().split_once(' ')?;
        let color = color.trim().strip_prefix('#').filter(|c| c.len() == 6)?;
        let place: f32 = place.parse().ok()?;
        Some((place / 100.0, u32::from_str_radix(color, 16).ok()?))
    };
    let steps: Option<Vec<Step>> = text.split(',').map(step).collect();
    let steps = steps.ok_or("Write the colors like this: 0 #000000, 50 #1e90ff, 100 #ffffff")?;
    let rises = steps.windows(2).all(|s| s[0].0 < s[1].0);
    let ends = (steps.first().map(|s| s.0), steps.last().map(|s| s.0));
    if ends != (Some(0.0), Some(1.0)) || !rises || !(2..=STEPS).contains(&steps.len()) {
        return Err("Own colors have two to six steps, which begin at 0 and end at 100".into());
    }
    Ok(six(&steps))
}

/// Shows these as [`OWN`] from now on.
pub fn use_own(steps: Vec<Step>) {
    RAMPS.with_borrow_mut(|r| {
        if r.own != steps {
            r.own = steps;
            r.version += 1;
        }
    });
}

/// Where the files are.
pub fn folder() -> Option<PathBuf> {
    Some(themes::folder()?.join("colors"))
}

/// What a file says.
pub fn read(text: &str, stem: &str) -> Result<(String, Vec<Step>), String> {
    let table: Table = text
        .parse()
        .map_err(|e: toml::de::Error| e.message().to_string())?;
    let inside = table.get("waterfall").and_then(|w| w.get("palette"));
    let palette = table.get("palette").or(inside);
    let steps = themes::steps(palette.ok_or("There are no waterfall colors in this file")?)?;
    let name = table.get("name").and_then(Value::as_str).map(str::trim);
    let name = name.filter(|n| !n.is_empty()).unwrap_or(stem);
    Ok((name.to_string(), steps))
}

/// A file with these colors, in a form that people can change.
pub fn write(name: &str, steps: &[Step]) -> String {
    let mut text = String::from(
        "# Colors of the waterfall for Perfect SDR, from weak at 0.0 to strong at 1.0.\n\
         # The app follows a change of this file within a second.\n",
    );
    text += &format!("name = {}\n\npalette = [\n", Value::String(name.into()));
    for (x, color) in steps {
        text += &format!("  [{x:?}, \"#{color:06x}\"],\n");
    }
    text + "]\n"
}

/// A name for a file that every system can write.
pub fn file_name(name: &str) -> String {
    let sign = |c: char| match c.is_alphanumeric() {
        true => c.to_ascii_lowercase(),
        false => '-',
    };
    let stem: String = name.trim().chars().take(60).map(sign).collect();
    format!("{stem}.toml")
}

/// Whether the app itself has colors with this name.
pub fn is_taken(name: &str) -> bool {
    let mut own = Palette::ALL.into_iter().map(Palette::label).chain([OWN]);
    let mut made = MADE.iter().map(|m| m.0);
    own.any(|n| n.eq_ignore_ascii_case(name)) || made.any(|n| n.eq_ignore_ascii_case(name))
}

/// Reads files that are new or changed. Returns what is wrong with them, or `None` if nothing changed.
pub fn reload() -> Option<Vec<String>> {
    RAMPS.with_borrow_mut(|r| r.scan(&folder()?))
}

impl Ramps {
    fn scan(&mut self, folder: &Path) -> Option<Vec<String>> {
        let entries = std::fs::read_dir(folder).into_iter().flatten();
        let paths: Vec<PathBuf> = entries
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect();
        let before = self.files.len();
        self.files.retain(|path, _| paths.contains(path));
        let mut changed = self.files.len() != before;
        let mut problems = Vec::new();
        for path in paths {
            let about = std::fs::metadata(&path).ok();
            let stamp = about.and_then(|m| Some((m.modified().ok()?, m.len())));
            if self.files.get(&path).is_some_and(|f| f.stamp == stamp) {
                continue;
            }
            changed = true;
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string());
            let old = self.files.remove(&path);
            let (name, steps) = match text.and_then(|text| read(&text, &stem)) {
                Ok((name, _)) if is_taken(&name) => {
                    problems.push(format!("{stem}: The app has colors named {name} already"));
                    (keep(&stem), Vec::new())
                }
                Ok((name, steps)) => (keep(&name), steps),
                Err(e) => {
                    problems.push(format!("{stem}: {e}"));
                    // Often half saved or in the middle of a change: go on with what it was.
                    old.map_or((keep(&stem), Vec::new()), |f| (f.name, f.steps))
                }
            };
            self.files.insert(path, File { stamp, name, steps });
        }
        self.version += u32::from(changed);
        changed.then_some(problems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ramp_rises_from_quiet_to_loud() {
        let light = |color: u32| {
            let part = |shift: u32| (color >> shift & 0xff) as f32;
            0.3 * part(16) + 0.59 * part(8) + 0.11 * part(0)
        };
        for (name, steps) in MADE {
            assert_eq!((steps[0].0, steps[steps.len() - 1].0), (0.0, 1.0), "{name}");
            assert!(steps.windows(2).all(|s| s[0].0 < s[1].0), "{name}");
            // Weak and strong must be far apart, on a dark ground as on a bright one.
            let (weak, strong) = (light(steps[0].1), light(steps[steps.len() - 1].1));
            assert!((strong - weak).abs() > 80.0, "{name}");
            let table = Palette::named(name).table();
            let first = steps[0].1.to_be_bytes();
            assert_eq!(table[0], [first[3], first[2], first[1], 255], "{name}");
        }
        let mut names = Palette::names();
        let count = names.len();
        assert_eq!(count, Palette::ALL.len() + MADE.len() + 1);
        names.dedup();
        assert_eq!(names.len(), count);
        for name in names {
            assert_eq!(Palette::named(name).label(), name);
        }
    }

    #[test]
    fn own_colors_are_written_and_read() {
        let steps = read_own(FIRST).unwrap();
        assert_eq!(steps.len(), STEPS);
        assert_eq!(write_own(&steps), FIRST);
        assert_eq!(color_at(&steps, 0.0), 0);
        assert_eq!(color_at(&steps, 1.0), 0xfff6da);
        // Fewer steps get more without looking different.
        let two = read_own("0 #000000, 100 #c8c8c8").unwrap();
        assert_eq!(two.len(), STEPS);
        for i in 0..=20 {
            let x = i as f32 / 20.0;
            let gray = color_at(&two, x) & 0xff;
            assert!((gray as f32 - 200.0 * x).abs() <= 1.0, "{x} {gray}");
        }
        assert_eq!(six(&Palette::named("Bands").steps()).len(), STEPS);
        for wrong in [
            "",
            "0 #000000",
            "0 #000000, 50 #ffffff",
            "0 red, 100 #ffffff",
            "0 #000000, 60 #111111, 40 #222222, 100 #ffffff",
        ] {
            assert!(read_own(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn files_come_and_go() {
        let folder =
            std::env::temp_dir().join(format!("perfect-sdr-colors-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut ramps = Ramps::default();
        assert_eq!(ramps.scan(&folder), None);
        let steps = read_own(FIRST).unwrap();
        let text = write("Mine \"too\"", &steps);
        let file = folder.join(file_name("Mine \"too\""));
        std::fs::write(&file, &text).unwrap();
        assert_eq!(ramps.scan(&folder), Some(vec![]));
        assert_eq!(ramps.scan(&folder), None);
        let read_back = ramps.files.values().next().unwrap();
        assert_eq!((read_back.name, &read_back.steps), ("Mine \"too\"", &steps));
        // Half written, it stays as it was.
        std::fs::write(&file, &text[..text.len() - 20]).unwrap();
        assert_eq!(ramps.scan(&folder).unwrap().len(), 1);
        assert_eq!(ramps.files.values().next().unwrap().steps, steps);
        // The colors of a whole theme, and a name that is taken.
        let night = include_str!("../../../../themes/night-station.toml");
        let (name, colors) = read(night, "x").unwrap();
        assert!(name == "Night station" && colors.len() > 2);
        std::fs::write(&file, write("Ocean", &steps)).unwrap();
        assert!(ramps.scan(&folder).unwrap()[0].contains("Ocean"));
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(ramps.scan(&folder), Some(vec![]));
        assert!(ramps.files.is_empty());
    }
}
