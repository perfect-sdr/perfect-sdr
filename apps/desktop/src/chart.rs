// SPDX-License-Identifier: MPL-2.0

//! The maps of the world as the settings want them: how the earth lies, day and night at any time, the grid squares, an
//! own picture as the ground, and the place that was clicked. `world.rs` draws them.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{ClickEvent, Context, Div, px, rgb};
use perfect_sdr_orbit::Location;
use perfect_sdr_propagation::around::{Around, bearing};
use perfect_sdr_propagation::{Point, distance, sun, way};

use crate::draw::Brush;
use crate::records::FileWish;
use crate::station::*;
use crate::theme::*;
use crate::units;
use crate::words::prelude::*;
use crate::world::{self, FACE, FACES, Face, Picture};

/// The switches.
pub const NIGHT: &str = "Night";
pub const GREY: &str = "Grey line";
pub const SUN: &str = "Place of the sun";
pub const SQUARES: &str = "Grid squares";
/// On the map of the contacts, in this order.
pub const SWITCHES: [&str; 4] = [NIGHT, GREY, SUN, SQUARES];

/// How far the grey line goes to each side, as the height of the sun.
pub const LIGHT: &str = "Grey line by day";
pub const DARK: &str = "Grey line by night";
pub const LIGHTS: [&str; 7] = ["0°", "1°", "2°", "3°", "6°", "9°", "12°"];
pub const DARKS: [&str; 6] = ["0°", "3°", "6°", "9°", "12°", "18°"];

pub const OPTIONS: [(&str, &str); 3] = [(FACE, FACES[0]), (LIGHT, LIGHTS[3]), (DARK, DARKS[2])];

/// The setting with the picture.
pub const PICTURE: &str = "Map picture";

pub const HELP: &[(&str, &str)] = &[
    (
        FACE,
        "Flat is the usual map. Around me has your station in the middle: every straight line from there is the way that radio waves take, and its direction is that of the antenna. The edge is the opposite side of the earth. It needs your grid locator.",
    ),
    (
        GREY,
        "The band between day and night (terminator). Low shortwave bands often reach very far along it, for a short time. How wide it is can be chosen in Settings, Propagation.",
    ),
    (
        LIGHT,
        "How far the grey line reaches into the day, as the height of the sun above the horizon.",
    ),
    (
        DARK,
        "How far the grey line reaches into the night. The sun is 6° below the horizon at the end of civil twilight, 12° at the end of the nautical one and 18° at the end of the astronomical one.",
    ),
    (
        SUN,
        "The place on the earth where the sun is straight above.",
    ),
    (
        SQUARES,
        "The fields of the grid locator, such as JO. Make the flat map larger to see the squares in them, such as JO40.",
    ),
    (
        PICTURE,
        "An own picture of the earth as the ground of the maps, for example Blue Marble from NASA. It has to show the whole earth, twice as wide as high, with the same width for every degree.",
    ),
    (
        "Map time",
        "The maps show day and night, the grey line and the forecast for this time. Who was heard, the aurora and the absorption are only known for now.",
    ),
];

/// What belongs to the maps and is not kept.
#[derive(Default)]
pub struct Chart {
    /// Another time than now.
    time: Option<f64>,
    /// The place that was clicked.
    picked: Option<Point>,
    /// The last ways to many places, because a long logbook has thousands of them.
    ways: RefCell<Option<Ways>>,
    /// The own picture, once it was looked for.
    picture: RefCell<Option<Option<Rc<Picture>>>>,
}

struct Ways {
    face: Face,
    ends: Vec<(Point, Point)>,
    lines: Rc<Vec<Vec<(f32, f32)>>>,
}

/// Everything below and above what a map is about. It can be moved into the function that draws.
#[derive(Clone)]
pub struct Scene {
    pub face: Face,
    time: f64,
    night: bool,
    grey: Option<(f64, f64)>,
    sun: bool,
    squares: bool,
    picture: Option<Rc<Picture>>,
}

impl Scene {
    /// Sea and land. Comes first.
    pub fn ground(&self, b: &mut Brush) {
        world::ground(b, &self.face, self.picture.as_deref());
    }

    /// Night, grey line, sun and squares. What the map is about comes after them.
    pub fn sky(&self, b: &mut Brush) {
        if self.night {
            world::night(b, &self.face, self.time);
        }
        if let Some(width) = self.grey {
            world::grey_line(b, &self.face, self.time, width);
        }
        if self.squares {
            world::squares(b, &self.face);
        }
        if self.sun {
            world::sun_mark(b, &self.face, self.time);
        }
    }
}

fn degrees(text: &str) -> f64 {
    text.trim_end_matches('°').parse().unwrap_or(0.0)
}

/// The file with the own picture.
fn picture_file() -> Option<PathBuf> {
    Some(crate::config::folder()?.join("maps").join("ground"))
}

/// "2026-12-28 14:00 UTC".
fn moment(time: f64) -> String {
    format!("{} {} UTC", date_at(time), &clock_at(time)[..5])
}

/// The time from "2026-12-28 14:00".
fn read_moment(text: &str) -> Option<f64> {
    let text = text.trim().trim_end_matches("UTC").trim_end();
    let time = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").ok()?;
    let time = time.and_utc().timestamp();
    // As far as the place of the sun is right.
    (-2_208_988_800..=4_102_444_800)
        .contains(&time)
        .then_some(time as f64)
}

/// Where the sun is at a place, in words.
pub fn light_words(at: Point, time: f64) -> String {
    let day = sun::day(at, time);
    let hour = |t: f64| clock_at(t)[..5].to_string();
    match (day.rise, day.set) {
        (Some(rise), Some(set)) => format!("Sunrise {}, sunset {} UTC", hour(rise), hour(set)),
        _ if day.up => "The sun does not set".into(),
        _ => "The sun does not rise".into(),
    }
}

/// What is known about a place on the map.
pub struct Picked {
    pub at: Point,
    pub grid: String,
    /// Distance and direction the short way, if the own place is known.
    pub way: Option<(f64, f64)>,
    pub sun: String,
    /// The next time within a day at which the grey line goes over both ends.
    pub both: Option<(f64, f64)>,
}

impl Picked {
    /// A headline and a line below it.
    pub fn words(&self) -> (String, String) {
        let head = match self.way {
            Some((km, degrees)) => {
                format!("{}, {}, {degrees:.0}°", self.grid, units::about(km))
            }
            None => self.grid.clone(),
        };
        let mut about = self.sun.clone();
        if let Some((from, to)) = self.both {
            let hour = |t: f64| clock_at(t)[..5].to_string();
            about += &format!(", grey line at both ends {} to {}", hour(from), hour(to));
        }
        (head, about)
    }
}

impl Station {
    /// How the earth lies on the maps. Without an own place there is nothing to put into the middle.
    pub fn face(&self) -> Face {
        match self.home_point() {
            Some(home) if self.option(FACE) == FACES[1] => Face::Around(Around::new(home)),
            _ => Face::Flat,
        }
    }

    /// The other way to lay out the earth.
    pub fn turn_map(&mut self) {
        let around = self.option(FACE) == FACES[1];
        self.set_option(FACE, FACES[usize::from(!around)]);
        if !around && self.home_point().is_none() {
            self.say("Enter the grid locator of your station first");
        }
    }

    /// The time that the maps show.
    pub fn map_time(&self) -> f64 {
        self.chart.time.unwrap_or_else(now)
    }

    pub fn is_other_time(&self) -> bool {
        self.chart.time.is_some()
    }

    /// Now, or another time that stays until it is set back.
    pub fn set_map_time(&mut self, time: Option<f64>) {
        self.chart.time = time;
    }

    pub fn shift_map_time(&mut self, hours: f64) {
        self.chart.time = Some(self.map_time() + hours * 3600.0);
    }

    pub fn map_time_words(&self) -> String {
        self.chart.time.map_or("Now".into(), moment)
    }

    /// From "2026-12-28 14:00", or "now".
    pub fn read_map_time(&mut self, text: &str) -> Result<(), String> {
        let text = text.trim();
        self.chart.time = match text.eq_ignore_ascii_case("now") || text.is_empty() {
            true => None,
            false => Some(read_moment(text).ok_or("Write the time like 2026-12-28 14:00, in UTC")?),
        };
        Ok(())
    }

    /// Ground and sky of a map for the time that was chosen.
    pub fn scene(&self) -> Scene {
        self.scene_at(self.map_time())
    }

    pub fn scene_at(&self, time: f64) -> Scene {
        let width = || (degrees(self.option(LIGHT)), degrees(self.option(DARK)));
        Scene {
            face: self.face(),
            time,
            night: self.is_on(NIGHT),
            grey: self.is_on(GREY).then(width),
            sun: self.is_on(SUN),
            squares: self.is_on(SQUARES),
            picture: self.map_picture(),
        }
    }

    fn map_picture(&self) -> Option<Rc<Picture>> {
        let mut kept = self.chart.picture.borrow_mut();
        kept.get_or_insert_with(|| {
            let bytes = std::fs::read(picture_file()?).ok()?;
            Picture::read(&bytes).ok().map(Rc::new)
        })
        .clone()
    }

    pub fn has_map_picture(&self) -> bool {
        self.map_picture().is_some()
    }

    /// Takes a copy, so that it stays when the file is moved.
    pub fn use_map_picture(&mut self, path: &Path) -> Result<String, String> {
        let bytes =
            std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        let picture = Picture::read(&bytes)?;
        let own = picture_file().ok_or("There is no home folder")?;
        let write = || {
            std::fs::create_dir_all(own.parent().expect("it is in a folder"))?;
            std::fs::write(&own, &bytes)
        };
        write().map_err(|e| format!("Cannot write {}: {e}", own.display()))?;
        *self.chart.picture.borrow_mut() = Some(Some(Rc::new(picture)));
        Ok("The maps show your picture".into())
    }

    /// Goes back to land and sea in the colors of the theme.
    pub fn drop_map_picture(&mut self) {
        if let Some(own) = picture_file().filter(|f| f.exists())
            && let Err(e) = std::fs::remove_file(&own)
        {
            return self.say(format!("Cannot delete {}: {e}", own.display()));
        }
        *self.chart.picture.borrow_mut() = Some(None);
    }

    pub fn map_picture_words(&self) -> String {
        match self.has_map_picture() {
            true => "Your own picture".into(),
            false => "Land and sea in the colors of the theme".into(),
        }
    }

    pub fn map_picture_deed(&self) -> Option<crate::dialogs::Deed> {
        Some(match self.has_map_picture() {
            true => ("Remove", Station::drop_map_picture),
            false => ("Choose a file", |s| {
                s.file_wish = Some(FileWish::MapPicture)
            }),
        })
    }

    /// Lines along the ground from one place to another, as radio waves go.
    pub fn ways(&self, face: &Face, ends: Vec<(Point, Point)>) -> Rc<Vec<Vec<(f32, f32)>>> {
        let mut kept = self.chart.ways.borrow_mut();
        if let Some(ways) = kept.as_ref().filter(|w| w.face == *face && w.ends == ends) {
            return ways.lines.clone();
        }
        let lines = ends.iter().flat_map(|(a, b)| face.line(&way(*a, *b)));
        let lines = Rc::new(lines.collect());
        *kept = Some(Ways {
            face: *face,
            ends,
            lines: Rc::clone(&lines),
        });
        lines
    }

    pub fn pick_place(&mut self, place: Option<Point>) {
        self.chart.picked = place;
    }

    /// What is known about the place that was clicked, for the time of the map.
    pub fn picked(&self) -> Option<Picked> {
        let at = self.chart.picked?;
        let time = self.map_time();
        let mut place = Location::from_grid("JJ00").expect("a locator");
        (place.latitude, place.longitude) = at;
        let home = self.home_point();
        Some(Picked {
            at,
            grid: place.grid().get(..4).unwrap_or_default().to_string(),
            way: home.map(|h| (distance(h, at), bearing(h, at))),
            sun: light_words(at, time),
            both: home.and_then(|h| sun::both_grey(h, at, time)),
        })
    }

    /// The way to the place that was clicked, and a ring around it.
    pub fn picked_way(&self) -> impl Fn(&mut Brush) + 'static + use<> {
        let face = self.face();
        let at = self.chart.picked;
        let line = at.zip(self.home_point());
        let line = line.map(|(to, home)| face.line(&way(home, to)));
        move |b: &mut Brush| {
            let Some(at) = at else { return };
            if let Some(line) = &line {
                b.lines(line, 2.0, rgb(hue().accent));
            }
            let pixel = 1.0 / b.scale;
            b.circle(face.at(at), 6.0 * pixel, Some(2.0), rgb(hue().accent));
        }
    }

    /// A click on a map of the world: the place it was, and with the second click the antenna turns there.
    pub fn click_map(&mut self, event: &ClickEvent) {
        let Some(spot) = self.place_on_globe(event) else {
            return;
        };
        let Some(place) = self.face().place(spot) else {
            return self.pick_place(None);
        };
        self.pick_place(Some(place));
        if event.click_count() == 2 {
            self.turn_to_picked();
        }
    }

    /// The map with its bands, on a phone the page with the map alone.
    pub fn show_the_map(&mut self) {
        self.show_air("Map");
        if self.phone.on {
            self.open_page(crate::phone::Page::AirMap);
        }
    }

    pub fn turn_to_picked(&mut self) {
        let Some(picked) = self.picked() else {
            return self.say("Click a place on the map first");
        };
        let Some((_, degrees)) = picked.way else {
            return self.say("Enter the grid locator of your station first");
        };
        let done = format!("The antenna turns to {degrees:.0}°");
        let result = self.turn_antenna(degrees, None);
        self.tell(result.map(|()| done));
    }

    pub fn forecast_to_picked(&mut self) {
        let Some(picked) = self.picked() else {
            return self.say("Click a place on the map first");
        };
        self.forecast_at(picked.at);
        self.show_air("Forecast");
    }

    /// Buttons that move the time of the maps.
    pub fn map_time_buttons(
        &self,
        make: fn(&'static str, &'static str, bool) -> gpui::Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let step = |id, label, hours: f64, cx: &mut Context<Self>| {
            make(id, label, false)
                .on_click(Self::act(cx, move |s: &mut Self| s.shift_map_time(hours)))
        };
        let now = make("map now", "Now", !self.is_other_time())
            .on_click(Self::act(cx, |s| s.set_map_time(None)));
        row()
            .flex_wrap()
            .gap(px(6.0))
            .child(step("map day before", "\u{2212}1 day", -24.0, cx))
            .child(step("map hour before", "\u{2212}1 h", -1.0, cx))
            .child(now)
            .child(step("map hour after", "+1 h", 1.0, cx))
            .child(step("map day after", "+1 day", 24.0, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_the_time_of_the_map() {
        let time = read_moment("2026-12-28 14:05").unwrap();
        assert_eq!(moment(time), "2026-12-28 14:05 UTC");
        assert_eq!(read_moment("2026-12-28 14:05 UTC"), Some(time));
        assert!(read_moment("14:05").is_none() && read_moment("9999-01-01 00:00").is_none());
    }

    #[test]
    fn says_when_the_sun_stays_away() {
        let winter = read_moment("2026-12-28 12:00").unwrap();
        assert_eq!(light_words((78.0, 15.0), winter), "The sun does not rise");
        assert_eq!(light_words((-78.0, 15.0), winter), "The sun does not set");
        let here = light_words((41.0, 29.0), winter);
        assert!(
            here.starts_with("Sunrise 05:2") && here.contains("sunset 14:4"),
            "{here}"
        );
    }

    #[test]
    fn every_width_is_a_number() {
        for text in LIGHTS.iter().chain(&DARKS).filter(|t| **t != "0°") {
            assert!(degrees(text) > 0.0, "{text}");
        }
    }
}
