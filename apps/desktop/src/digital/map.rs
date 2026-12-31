// SPDX-License-Identifier: MPL-2.0

//! The map of the Digital screen, and which parts that screen shows.
//!
//! The map answers one question at a time: whom the receiver hears right now, or which grid squares the logbook still
//! lacks. It is off until somebody chooses a view with it, so that the screen stays as plain as it was.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use gpui::{Context, Div, Stateful, TextAlign, div, px, rgb};
use perfect_sdr_entity::{Kind, Status, grid_place};
use perfect_sdr_propagation::way;
use serde_json::{Value, json};

use super::jobs::Job;
use super::kit::{card, heading, small_chip};
use crate::award_grid::{AMBER, GREEN};
use crate::awards::Log;
use crate::draw::Brush;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;
use crate::words::prelude::*;
use crate::words::{raw, t};

/// The switches of the parts. All but the map are on at the start.
pub const WATER: &str = "Waterfall part of Digital";
pub const LIST: &str = "Stations part of Digital";
pub const TALK: &str = "Contact part of Digital";
pub const MAP: &str = "Map part of Digital";
pub const PARTS: [(&str, &str); 4] = [
    (WATER, "Waterfall"),
    (LIST, "Who is on the air"),
    (TALK, "Contact"),
    (MAP, "Map"),
];
/// The line of the View menu for the list with every message.
pub const MESSAGES: &str = "All messages";

/// What the map answers.
pub const SHOWS: &str = "Map of Digital shows";
pub const HEARD: &str = "Heard now";
pub const NEEDED: &str = "Still needed";
pub const HEARS: &str = "Hears me";
pub const OPEN: &str = "Open bands";
pub const SHOWS_CHOICES: &[&str] = &[HEARD, HEARS, NEEDED, OPEN];

/// So many stations have their callsign beside the dot. More would lie over each other.
pub(super) const NAMED: usize = 30;
/// The room a callsign takes, in pixels. Another one this close has only its dot.
pub(super) const NAME: (f32, f32) = (64.0, 15.0);
/// A square of the logbook is never drawn smaller than this, in pixels.
const SMALLEST: f32 = 5.0;

pub const HELP: &[(&str, &str)] = &[
    (
        MAP,
        "A map of the world beside the list. Heard now draws a line to every station that said where it is; press a dot to choose the station. Still needed colors the grid squares of your logbook and frames those that are on the air now and missing.",
    ),
    (
        SHOWS,
        "Heard now: the stations of the list, each at the grid square it sent. Still needed: the squares you have worked are filled, confirmed ones brighter, and a station in a square you lack has a frame.",
    ),
    (
        HEARS,
        "Shows who received your signal during the last 15 minutes, as PSK Reporter collected it. Stations on the band of this screen are bright, the others pale. For that the app asks PSK Reporter for your callsign every five minutes, so their server sees your callsign. That is why nobody is asked until you press Ask PSK Reporter. It is the same choice as Who hears me in the DX spots.",
    ),
    (
        OPEN,
        "Shows where the band of this screen reaches from your area right now, from reports that receivers around the world send in. A brighter line means more reports. The line below names the other bands that reach far. Your callsign is not sent for this.",
    ),
    (
        SAVED,
        "Your own views. Show the parts you want and choose what the map answers, type a name and press Save this view. A press on the name brings that screen back, the bin deletes it. Saving under a name that exists replaces it.",
    ),
    (
        "Digital view",
        "Simple is the screen without a map. With map puts the map beside the list. Large map leaves the waterfall out. Like WSJT-X lists every message with its time and tone. Below it every part can be shown or hidden by itself.",
    ),
];

/// A choice of parts with a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Simple,
    WithMap,
    LargeMap,
    Messages,
}

impl View {
    pub const ALL: [(View, &str); 4] = [
        (View::Simple, "Simple"),
        (View::WithMap, "With map"),
        (View::LargeMap, "Large map"),
        (View::Messages, "Like WSJT-X"),
    ];

    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|v| v.0 == self).map_or("", |v| v.1)
    }

    /// Waterfall, list, contact and map, and whether the list has every message.
    fn parts(self) -> ([bool; 4], bool) {
        match self {
            View::Simple => ([true, true, true, false], false),
            View::WithMap => ([true, true, true, true], false),
            View::LargeMap => ([false, true, true, true], false),
            View::Messages => ([true, true, true, false], true),
        }
    }
}

/// The views that somebody saved: a line for each, with name, parts, list of all messages and what the map answers.
pub const SAVED: &str = "Saved Digital views";
/// The field for the name of a new one.
pub const NAME_OF_VIEW: &str = "Name of the Digital view";
/// So many can be saved, and so long is a name.
const MOST: usize = 12;
const LONGEST: usize = 24;

/// A view that somebody saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub name: String,
    parts: [bool; 4],
    messages: bool,
    shows: String,
}

impl Saved {
    fn line(&self) -> String {
        let bits: String = self
            .parts
            .iter()
            .chain([&self.messages])
            .map(|on| if *on { '1' } else { '0' })
            .collect();
        format!("{}|{bits}|{}", self.name, self.shows)
    }

    fn read(line: &str) -> Option<Self> {
        let mut fields = line.split('|');
        let (name, bits, shows) = (fields.next()?, fields.next()?, fields.next()?);
        let bits: Vec<bool> = bits.bytes().map(|b| b == b'1').collect();
        let [water, list, talk, map, messages] = bits[..] else {
            return None;
        };
        // A view without a part would be an empty screen.
        let parts = [water, list, talk, map];
        (!name.is_empty() && parts.contains(&true)).then(|| Self {
            name: name.into(),
            parts,
            messages,
            shows: shows.into(),
        })
    }
}

/// Why a station stands out on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    ForMe,
    Needed,
    Calls,
    Talks,
}

impl Why {
    fn label(self) -> &'static str {
        match self {
            Why::ForMe => "for me",
            Why::Needed => "needed",
            Why::Calls => "calls",
            Why::Talks => "talks",
        }
    }
}

/// A station with a place.
#[derive(Clone, Debug)]
pub struct Placed {
    pub id: u64,
    pub call: String,
    pub grid: String,
    pub place: (f64, f64),
    pub why: Why,
    /// Whether the logbook lacks its grid square.
    pub new_grid: bool,
}

/// The south-west corners of the squares of the logbook, with whether they are confirmed.
type Squares = Rc<Vec<((f64, f64), bool)>>;

#[derive(Default)]
pub struct Map {
    /// Which station each mark of the map is.
    pub(super) on_map: Vec<u64>,
    /// The squares, as long as the logbook is the same.
    kept: RefCell<Option<(Rc<Log>, Squares)>>,
}

/// The corner of a square of four letters.
/// Where the map lies when nobody has moved it: the middle and the width.
pub(super) fn usual_view(face: &crate::world::Face, home: Option<(f32, f32)>) -> ((f32, f32), f32) {
    match face.is_flat() {
        true => ((home.map_or(190.0, |h| h.0), 78.0), 340.0),
        false => {
            let (x, y, w, h) = face.whole();
            ((x + w / 2.0, y + h / 2.0), w)
        }
    }
}

fn corner(grid: &str) -> Option<(f64, f64)> {
    let (latitude, longitude) = grid_place(grid.get(..4)?)?;
    Some((latitude - 0.5, longitude - 1.0))
}

impl Station {
    /// Whether a part of the Digital screen is shown. The map belongs to the quick contacts.
    pub fn has_digital_part(&self, name: &'static str) -> bool {
        match name {
            // In its own window it is not on the screen too.
            MAP => {
                let here = self.is_on(MAP) && !self.is_out(Module::DigitalMap);
                here && self.job() == Job::Quick && !phone()
            }
            // A phone has pages instead.
            _ => phone() || self.is_on(name),
        }
    }

    /// Shows or hides a part. One of them always stays.
    pub fn toggle_digital_part(&mut self, name: &'static str) {
        let left = PARTS.iter().filter(|p| p.0 != name && self.is_on(p.0));
        if self.is_on(name) && left.count() == 0 {
            return self.say("One part has to stay");
        }
        self.toggle(name);
    }

    /// The named view that is on the screen, if it is one of them.
    pub fn digital_view(&self) -> Option<View> {
        let now = PARTS.map(|p| self.is_on(p.0));
        let all = View::ALL.iter().map(|v| v.0);
        all.into_iter()
            .find(|v| v.parts() == (now, self.digital.all_messages))
    }

    pub fn set_digital_view(&mut self, view: View) {
        let (parts, messages) = view.parts();
        for ((name, _), on) in PARTS.into_iter().zip(parts) {
            if self.is_on(name) != on {
                self.toggle(name);
            }
        }
        self.digital.all_messages = messages;
    }

    /// The same by its name, for other programs.
    pub fn name_digital_view(&mut self, name: &str) -> Result<(), String> {
        if self
            .saved_digital_views()
            .iter()
            .any(|v| v.name == name.trim())
        {
            return self.use_saved_view(name.trim());
        }
        let all = View::ALL.iter().copied();
        let view = crate::commands::find("view", name, all, |v| v.1)?;
        self.set_digital_view(view.0);
        Ok(())
    }

    // Views of one's own

    /// The views that were saved, in the order in which they were made.
    pub fn saved_digital_views(&self) -> Vec<Saved> {
        let lines = self.text(SAVED).lines().map(str::to_string);
        lines.filter_map(|line| Saved::read(&line)).collect()
    }

    fn keep_saved_views(&mut self, views: &[Saved]) {
        let lines: Vec<_> = views.iter().map(Saved::line).collect();
        self.texts.insert(SAVED, lines.join("\n"));
        self.unsaved = true;
    }

    /// Saves the parts that are shown now and what the map answers under a name. The same name is replaced.
    pub fn save_digital_view(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the view a name first".into());
        }
        if name.contains(['|', '\n']) || name.chars().count() > LONGEST {
            return Err(format!("A name has up to {LONGEST} characters and no |"));
        }
        if View::ALL.iter().any(|v| v.1.eq_ignore_ascii_case(name)) {
            return Err(format!(
                "\"{name}\" is one of the ready views, choose another name"
            ));
        }
        let mut views = self.saved_digital_views();
        if views.len() >= MOST && views.iter().all(|v| v.name != name) {
            return Err(format!("There is room for {MOST} views, delete one first"));
        }
        let view = Saved {
            name: name.into(),
            parts: PARTS.map(|p| self.is_on(p.0)),
            messages: self.digital.all_messages,
            shows: self.option(SHOWS).into(),
        };
        match views.iter_mut().find(|v| v.name == name) {
            Some(old) => *old = view,
            None => views.push(view),
        }
        self.keep_saved_views(&views);
        Ok(())
    }

    pub fn use_saved_view(&mut self, name: &str) -> Result<(), String> {
        let views = self.saved_digital_views();
        let view = views.iter().find(|v| v.name == name);
        let view = view.ok_or_else(|| format!("There is no view \"{name}\""))?;
        for ((part, _), on) in PARTS.into_iter().zip(view.parts) {
            if self.is_on(part) != on {
                self.toggle(part);
            }
        }
        self.digital.all_messages = view.messages;
        if let Some(shows) = SHOWS_CHOICES.iter().find(|c| **c == view.shows) {
            self.set_option(SHOWS, shows);
        }
        Ok(())
    }

    pub fn delete_saved_view(&mut self, name: &str) -> Result<(), String> {
        let mut views = self.saved_digital_views();
        let before = views.len();
        views.retain(|v| v.name != name);
        if views.len() == before {
            return Err(format!("There is no view \"{name}\""));
        }
        self.keep_saved_views(&views);
        Ok(())
    }

    /// The saved view that is on the screen now, if it is one.
    pub fn saved_view_now(&self) -> Option<String> {
        let now = (PARTS.map(|p| self.is_on(p.0)), self.digital.all_messages);
        let shows = self.option(SHOWS);
        let views = self.saved_digital_views();
        let same = |v: &&Saved| (v.parts, v.messages) == now && v.shows == shows;
        views.iter().find(same).map(|v| v.name.clone())
    }

    /// The button beside the field: saves under the name that was typed.
    pub fn press_save_view(&mut self) {
        let name = self.text(NAME_OF_VIEW).to_string();
        match self.save_digital_view(&name) {
            Ok(()) => {
                self.texts.insert(NAME_OF_VIEW, String::new());
            }
            Err(why) => self.say(why),
        }
    }

    /// The stations of the list that said where they are, each once.
    pub fn heard_on_map(&self) -> Vec<Placed> {
        let log = self.award_log();
        let mut seen = HashSet::new();
        if self.is_wspr() {
            // A beacon tells its place itself.
            let all = self.wspr_heard().filter_map(|heard| {
                let place = grid_place(&heard.grid)?;
                let status = log.worked.status(Kind::Grid, &heard.grid, None, None);
                seen.insert(heard.call.clone()).then(|| Placed {
                    id: heard.id,
                    call: heard.call.clone(),
                    grid: heard.grid.clone(),
                    place,
                    why: Why::Talks,
                    new_grid: status == Status::New,
                })
            });
            return all.collect();
        }
        let all = self.ft8_stations().into_iter().filter_map(|heard| {
            let call = heard.call.clone()?;
            let grid = self.ft8_grid(&call);
            let place = grid_place(&grid)?;
            let new_grid = grid
                .get(..4)
                .is_some_and(|g| log.worked.status(Kind::Grid, g, None, None) == Status::New);
            let why = match (heard.for_me, heard.worth.needed().is_some(), heard.cq) {
                (true, ..) => Why::ForMe,
                (_, true, _) => Why::Needed,
                (_, _, true) => Why::Calls,
                _ => Why::Talks,
            };
            seen.insert(call.clone()).then_some(Placed {
                id: heard.id,
                call,
                grid,
                place,
                why,
                new_grid,
            })
        });
        all.collect()
    }

    /// The squares of the logbook.
    fn worked_squares(&self) -> Squares {
        let log = self.award_log();
        let kept = &self.digital.map.kept;
        if let Some((of, squares)) = kept.borrow().as_ref()
            && Rc::ptr_eq(of, &log)
        {
            return squares.clone();
        }
        let all = log.worked.all(Kind::Grid);
        let all = all.filter(|(_, status)| *status != Status::New);
        let mut squares: Vec<_> = all
            .filter_map(|(grid, status)| Some((corner(grid)?, status == Status::Confirmed)))
            .collect();
        // The confirmed ones lie above the others.
        squares.sort_by_key(|s| s.1);
        let squares = Rc::new(squares);
        *kept.borrow_mut() = Some((log, squares.clone()));
        squares
    }

    /// Worked and confirmed squares, and the new ones that are on the air.
    pub fn squares_count(&self) -> (usize, usize, usize) {
        let squares = self.worked_squares();
        let confirmed = squares.iter().filter(|s| s.1).count();
        let heard = self.heard_on_map();
        let new = heard.iter().filter(|h| h.new_grid);
        let new: HashSet<_> = new.filter_map(|h| h.grid.get(..4)).collect();
        (squares.len(), confirmed, new.len())
    }

    /// What the map is about, in one line below it.
    pub fn digital_map_words(&self) -> String {
        let heard = self.heard_on_map();
        match self.option(SHOWS) {
            HEARS | OPEN => self.digital_air_words(),
            NEEDED => {
                let (worked, confirmed, new) = self.squares_count();
                let first = match new {
                    0 => t("No new grid on the air now").to_string(),
                    1 => t("1 new grid on the air now").to_string(),
                    n => format!("{n} {}", t("new grids on the air now")),
                };
                let rest = format!("{worked} {}, {confirmed} {}", t("worked"), t("confirmed"));
                format!("{first}. {rest}")
            }
            _ if heard.is_empty() && (self.is_wspr() || self.ft8_stations().is_empty()) => {
                t("Nobody yet").to_string()
            }
            _ if heard.is_empty() => t("Nobody has said where they are yet").to_string(),
            _ => {
                let far: Vec<f64> = match self.is_wspr() {
                    true => self.wspr_heard().filter_map(|h| h.km).collect(),
                    false => {
                        let all = self.ft8_stations().into_iter();
                        all.filter_map(|h| h.km).collect()
                    }
                };
                let far = far.into_iter().fold(0.0, f64::max);
                format!(
                    "{} {}, {} {}",
                    heard.len(),
                    t("stations on the map"),
                    t("farthest"),
                    crate::units::exactly(far)
                )
            }
        }
    }

    /// The map itself.
    fn digital_globe(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        if [HEARS, OPEN].contains(&self.option(SHOWS)) {
            return self.air_globe(cx);
        }
        self.lay_globe();
        let scene = self.scene();
        let face = scene.face;
        let needed = self.option(SHOWS) == NEEDED;
        let heard = self.heard_on_map();
        self.digital.map.on_map = heard.iter().map(|h| h.id).collect();
        let home = self.sky.home().map(|h| (h.latitude, h.longitude));
        let chosen = self.ft8_partner();
        let spots: Vec<_> = heard.iter().map(|h| face.at(h.place)).collect();
        let marks: Vec<_> = spots.iter().copied().enumerate().collect();
        let lines: Vec<_> = heard
            .iter()
            .map(|h| home.map(|home| face.line(&way(home, h.place))))
            .collect();
        let squares = needed.then(|| self.worked_squares());
        // A square is two degrees wide and one high. On the round map only its middle is known.
        let middle = |(latitude, longitude): (f64, f64)| face.at((latitude + 0.5, longitude + 1.0));
        let boxes: Vec<_> = squares
            .iter()
            .flat_map(|all| all.iter())
            .map(|(corner, confirmed)| (middle(*corner), *confirmed))
            .collect();
        let new = heard.iter().filter(|h| h.new_grid);
        let frames: Vec<_> = new.filter_map(|h| corner(&h.grid)).map(middle).collect();
        let home = home.map(|h| face.at(h));
        let flat = face.is_flat();
        let paint = move |b: &mut Brush| {
            scene.ground(b);
            scene.sky(b);
            let pixel = 1.0 / b.scale;
            let strong = hue().text_strong;
            // On the whole world a square would be too small to see, so it never gets smaller than this.
            let (w, h) = match flat {
                true => ((SMALLEST * pixel).max(2.0), (SMALLEST * pixel).max(1.0)),
                false => (SMALLEST * pixel, SMALLEST * pixel),
            };
            for (middle, confirmed) in &boxes {
                let color = rgb(if *confirmed { GREEN } else { AMBER });
                b.rect(middle.0 - w / 2.0, middle.1 - h / 2.0, w, h, color);
            }
            for (x, y) in &frames {
                let (w, h) = (w + 6.0 * pixel, h + 6.0 * pixel);
                let (left, top) = (x - w / 2.0, y - h / 2.0);
                let frame = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h), (0.0, 0.0)];
                let frame = frame.map(|(right, down)| (left + right, top + down));
                b.shape(&frame, Some(2.0), rgb(strong));
            }
            let color = |h: &Placed| match h.why {
                Why::ForMe => hue().accent,
                Why::Needed => hue().rare,
                Why::Calls => strong,
                Why::Talks => hue().text_dim,
            };
            let is_chosen = |h: &Placed| chosen.as_deref() == Some(h.call.as_str());
            // The lines lie below every dot, the chosen station above all.
            for (h, line) in heard.iter().zip(&lines) {
                let Some(line) = line.as_ref().filter(|_| !needed) else {
                    continue;
                };
                let width = if is_chosen(h) { 2.5 } else { 1.0 };
                b.lines(line, width, rgb(color(h)));
            }
            let shown = heard.iter().zip(&spots);
            let shown = shown.filter(|(h, _)| !needed || h.new_grid || is_chosen(h));
            let mut shown: Vec<_> = shown.collect();
            // The chosen one first, so that its name is the one that stays where many are close together.
            shown.sort_by_key(|(h, _)| !is_chosen(h));
            let mut named: Vec<(f32, f32)> = Vec::new();
            for (h, at) in shown.iter().rev() {
                b.circle(**at, 5.0 * pixel, None, rgb(theme().sea));
                b.circle(**at, 4.0 * pixel, None, rgb(color(h)));
            }
            for (h, at) in shown {
                if is_chosen(h) {
                    b.circle(*at, 8.0 * pixel, Some(2.0), rgb(strong));
                }
                let near = |n: &(f32, f32)| {
                    (n.0 - at.0).abs() < NAME.0 * pixel && (n.1 - at.1).abs() < NAME.1 * pixel
                };
                if named.len() < NAMED && !named.iter().any(near) {
                    named.push(*at);
                    let size = if is_chosen(h) { 14.0 } else { 11.0 };
                    let at = (at.0 + 9.0 * pixel, at.1 + 4.0 * pixel);
                    b.text(
                        &h.call,
                        at,
                        size,
                        TextAlign::Left,
                        color(h),
                        Some(theme().sea),
                    );
                }
            }
            if let Some(home) = home {
                b.circle(home, 4.0 * pixel, None, rgb(strong));
            }
        };
        let usual = usual_view(&face, home);
        self.globe_view(usual, marks, Self::choose_on_digital_map, paint, cx)
    }

    /// Chooses the station of a mark of the map, as a press on it does.
    pub fn choose_on_digital_map(&mut self, mark: usize) {
        if let Some(id) = self.digital.map.on_map.get(mark).copied() {
            self.choose_station(id);
        }
    }

    /// The map with its head, as a part of the Digital screen.
    pub fn digital_map_part(&mut self, cx: &mut Context<Self>) -> Div {
        let shows = self.option(SHOWS);
        let choices = SHOWS_CHOICES.iter().map(|c| {
            small_chip(format!("map shows {c}"), *c, shows == *c)
                .on_click(Self::act(cx, move |s| s.set_option(SHOWS, c)))
        });
        let choices: Vec<_> = choices.collect();
        let flat = self.face().is_flat();
        let turn = small_chip("turn map", if flat { "Flat" } else { "Around me" }, false)
            .named("Map view")
            .on_click(Self::act(cx, |s| {
                s.turn_map();
                s.center_globe();
            }));
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(6.0)))
            .child(heading("Map").mr(px(tight(6.0))))
            .children(choices)
            .children(self.info(SHOWS, cx))
            .child(div().flex_1())
            .child(turn)
            .children(self.out_button(Module::DigitalMap, cx));
        let map = column()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(self.digital_globe(cx))
            .child(crate::tablet::rounded_off(tight(12.0), None));
        card()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(head)
            .child(map)
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(8.0)))
                    .child(
                        dim(raw(self.digital_map_words()))
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .children(self.digital_air_deed(cx)),
            )
    }

    /// For other programs.
    pub fn digital_map_state(&self) -> Value {
        let heard = self.heard_on_map();
        let stations: Vec<_> = heard
            .iter()
            .map(|h| {
                json!({
                    "callsign": h.call, "grid": h.grid, "latitude": h.place.0, "longitude": h.place.1,
                    "why": h.why.label(), "new_grid": h.new_grid,
                })
            })
            .collect();
        let (worked, confirmed, new) = self.squares_count();
        let parts: serde_json::Map<_, _> = PARTS
            .iter()
            .map(|p| (p.1.to_string(), json!(self.is_on(p.0))))
            .collect();
        json!({
            "view": self.digital_view().map(View::label),
            "saved_view": self.saved_view_now(),
            "saved_views": self.saved_digital_views().into_iter().map(|v| v.name).collect::<Vec<_>>(),
            "map_in_own_window": self.is_out(Module::DigitalMap),
            "parts": parts,
            "all_messages": self.digital.all_messages,
            "map_shows": self.option(SHOWS),
            "stations": stations,
            "grids": { "worked": worked, "confirmed": confirmed, "new_on_the_air": new },
            "air": self.digital_air_state(),
            "words": self.digital_map_words(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_begins_at_its_south_west_corner() {
        let (latitude, longitude) = corner("JO62qm").expect("a grid");
        assert!((latitude - 52.0).abs() < 1e-9 && (longitude - 12.0).abs() < 1e-9);
        assert_eq!(corner("JO"), None);
    }

    #[test]
    fn every_view_is_told_apart() {
        let all: HashSet<_> = View::ALL.iter().map(|v| v.0.parts()).collect();
        assert_eq!(all.len(), View::ALL.len());
        assert!(View::ALL.iter().all(|v| !v.0.label().is_empty()));
    }
}
