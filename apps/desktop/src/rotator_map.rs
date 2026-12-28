// SPDX-License-Identifier: MPL-2.0

//! The two maps of the rotator: the whole world, and the earth around the own station, on which every direction is right.
//!
//! [`RotatorMap`] remembers how a map is moved, enlarged and turned, the picture on it, and what was drawn. [`map`] shows
//! it with what is on it now, a [`Scene`]. It tells which place is under the pointer and which one was chosen; what
//! follows from that is up to the screen around it.

mod ground;
mod view;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Corners, Div, KeyDownEvent, LongPressEvent,
    MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels,
    Point, RenderImage, ScrollEvent, ScrollSource, Stateful, TextAlign, TouchPhase, Window, canvas,
    div, point, px, rgb, size,
};
use perfect_sdr_orbit::Location;

use crate::draw::{Brush, drawing};
use crate::rotor::bearing;
use crate::theme::*;
use crate::words::{prelude::*, raw};
use ground::{Ground, Look, Part, Shapes};
use view::{Spot, View, beyond, far, km, lobe, sun, unrolled};

pub use ground::Picture;
pub use view::Kind;

/// How much larger or smaller one step of the wheel's click or of a key makes the map.
const STEP: f64 = 1.25;
/// The great-circle map turns in steps of so many degrees.
pub const TURN: f64 = 30.0;
/// How far the arrow keys move the cross, alone and with Shift.
const MOVES: (f64, f64) = (8.0, 60.0);
/// The sun on the map.
const SUN: u32 = 0xf5b82e;

/// A place with a name on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub place: Location,
    /// Shown as it is, without a translation. It can be empty.
    pub name: String,
    pub color: u32,
}

/// Where the antenna sends to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    /// The direction in which the antenna looks, in degrees.
    pub direction: f64,
    /// Its opening angle in degrees, if the area it covers is to be shown.
    pub width: Option<f64>,
    /// It sends the same to the back.
    pub both_ways: bool,
}

/// What is on the map now.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// The own station. Without it there are no directions, and the great-circle map cannot be right.
    pub home: Option<Location>,
    pub beam: Option<Beam>,
    /// The direction the antenna is turning to.
    pub aim: Option<f64>,
    /// The other station.
    pub target: Option<Mark>,
    /// Other places, such as spots.
    pub marks: Vec<Mark>,
    /// With the locator fields and their names.
    pub fields: bool,
    /// With the night at this time in seconds since 1970.
    pub night: Option<f64>,
}

/// A place on the map, and how one gets there from the own station.
#[derive(Clone, Debug, PartialEq)]
pub struct Pointed {
    pub place: Location,
    /// Six characters, such as JO40ab.
    pub grid: String,
    /// The direction in degrees and the distance in km on the short way.
    pub way: Option<(f64, f64)>,
}

impl Pointed {
    pub fn new(place: Location, home: Option<&Location>) -> Self {
        Self {
            place,
            grid: place.grid(),
            way: home.map(|home| (bearing(home, &place), km(far(home, &place)))),
        }
    }

    /// Everything about it in one line, such as `JO40ab, 309°, 1863 km, 50.1° N 8.7° E`.
    pub fn text(&self) -> String {
        let side = |value: f64, names: [&str; 2]| {
            format!("{:.1}° {}", value.abs(), names[usize::from(value < 0.0)])
        };
        let mut parts = vec![self.grid.clone()];
        if let Some((direction, km)) = self.way {
            parts.push(format!("{:.0}°", direction.round() % 360.0));
            parts.push(format!("{km:.0} km"));
        }
        let north = side(self.place.latitude, ["N", "S"]);
        let east = side(self.place.longitude, ["E", "W"]);
        parts.push(format!("{north} {east}"));
        parts.join(", ")
    }
}

/// How one of the maps is moved and enlarged.
#[derive(Clone, Copy)]
struct Moved {
    zoom: f64,
    middle: Spot,
}

struct State {
    kind: Kind,
    /// The world map, and the great-circle map.
    moved: [Moved; 2],
    turn: f64,
    home: Location,
    /// Where it was drawn last.
    bounds: Bounds<Pixels>,
    /// The mouse holds the map, and was here last.
    held: Option<Point<Pixels>>,
    /// The cross that the arrow keys move.
    cross: Option<Spot>,
    picture: Option<Picture>,
    /// The picture on the great-circle map, and for which one it was made.
    round: Option<(View, Arc<RenderImage>)>,
    shapes: Option<Rc<Shapes>>,
    ground: Option<Rc<Ground>>,
    /// How often the ground was made.
    #[cfg(test)]
    made: usize,
}

/// A map that remembers how it was left. A copy of it is the same map.
#[derive(Clone)]
pub struct RotatorMap(Rc<RefCell<State>>);

impl Default for RotatorMap {
    fn default() -> Self {
        let whole = Moved {
            zoom: 1.0,
            middle: (0.0, 0.0),
        };
        Self(Rc::new(RefCell::new(State {
            kind: Kind::default(),
            moved: [whole; 2],
            turn: 0.0,
            home: view::place(0.0, 0.0),
            bounds: Bounds::default(),
            held: None,
            cross: None,
            picture: None,
            round: None,
            shapes: None,
            ground: None,
            #[cfg(test)]
            made: 0,
        })))
    }
}

impl State {
    fn view(&self) -> View {
        let moved = self.moved[self.kind as usize];
        let size = self.bounds.size;
        View {
            kind: self.kind,
            size: (
                f64::from(f32::from(size.width)),
                f64::from(f32::from(size.height)),
            ),
            home: self.home,
            turn: self.turn,
            zoom: moved.zoom,
            middle: moved.middle,
        }
        .fit()
    }

    fn take(&mut self, view: View) {
        self.moved[self.kind as usize] = Moved {
            zoom: view.zoom,
            middle: view.middle,
        };
    }

    /// A place of the window, counted from the corner of the map.
    fn within(&self, at: Point<Pixels>) -> Spot {
        let from = at - self.bounds.origin;
        (f32::from(from.x).into(), f32::from(from.y).into())
    }

    fn zoom_at(&mut self, factor: f64, at: Point<Pixels>) {
        let (view, at) = (self.view(), self.within(at));
        self.take(view.zoom_to(view.zoom * factor, at));
    }

    /// What has to be painted, made anew only if something has changed.
    fn ground(&mut self, look: Look) -> Rc<Ground> {
        let view = self.view();
        if !self.shapes.as_ref().is_some_and(|s| s.fits(&view)) {
            self.shapes = Some(Rc::new(Shapes::new(&view)));
        }
        let key = (view, look);
        if let Some(ground) = self.ground.as_ref().filter(|g| g.key == key) {
            return ground.clone();
        }
        let shapes = self.shapes.clone().expect("made above");
        let ground = Rc::new(Ground::new(&key.0, &key.1, &shapes));
        self.ground = Some(ground.clone());
        #[cfg(test)]
        {
            self.made += 1;
        }
        ground
    }

    /// The picture for the great-circle map as it is turned now.
    fn round(&mut self, view: &View) -> Option<Arc<RenderImage>> {
        let picture = self.picture.as_ref()?;
        if let Some((of, image)) = &self.round
            && (of.home, of.turn) == (view.home, view.turn)
        {
            return Some(image.clone());
        }
        let image = ground::round_picture(picture, view);
        self.round = Some((*view, image.clone()));
        Some(image)
    }
}

impl RotatorMap {
    pub fn kind(&self) -> Kind {
        self.0.borrow().kind
    }

    pub fn set_kind(&self, kind: Kind) {
        let mut state = self.0.borrow_mut();
        state.kind = kind;
        (state.held, state.cross) = (None, None);
    }

    /// 100 is the whole world, up to 1000.
    pub fn percent(&self) -> f64 {
        self.0.borrow().view().zoom * 100.0
    }

    /// Enlarges around the own station if it can be seen, and otherwise around the middle.
    pub fn set_percent(&self, percent: f64) {
        if !percent.is_finite() {
            return;
        }
        let mut state = self.0.borrow_mut();
        let view = state.view();
        let (x, y) = view.spot(&view.home);
        let (w, h) = view.size;
        let seen = (0.0..=w).contains(&x) && (0.0..=h).contains(&y);
        let around = if seen { (x, y) } else { (w / 2.0, h / 2.0) };
        state.take(view.zoom_to(percent / 100.0, around));
    }

    /// One step larger or smaller, for buttons.
    pub fn zoom(&self, larger: bool) {
        let step = if larger { STEP } else { 1.0 / STEP };
        self.set_percent(self.percent() * step);
    }

    /// Two fingers around this place of the window. Returns whether it is on the map.
    pub fn pinch(&self, at: Point<Pixels>, factor: f64) -> bool {
        let mut state = self.0.borrow_mut();
        let here = state.bounds.contains(&at);
        if here && factor.is_finite() && factor > 0.0 {
            state.zoom_at(factor, at);
        }
        here
    }

    /// How far the great-circle map is turned clockwise, in degrees. With 180 the south is at the top.
    pub fn turned(&self) -> f64 {
        self.0.borrow().turn
    }

    /// Turns it to the closest step of [`TURN`].
    pub fn set_turned(&self, degrees: f64) {
        if degrees.is_finite() {
            self.0.borrow_mut().turn = ((degrees / TURN).round() * TURN).rem_euclid(360.0);
        }
    }

    /// The whole map again, with the north at the top.
    pub fn reset(&self) {
        let mut state = self.0.borrow_mut();
        let kind = state.kind as usize;
        state.moved[kind] = Moved {
            zoom: 1.0,
            middle: (0.0, 0.0),
        };
        state.turn = 0.0;
        state.cross = None;
    }

    /// Whether [`Self::reset`] would change something.
    #[cfg(test)]
    pub fn is_moved(&self) -> bool {
        let state = self.0.borrow();
        let moved = state.moved[state.kind as usize];
        moved.zoom != 1.0 || moved.middle != (0.0, 0.0) || state.turn != 0.0
    }

    /// Puts a picture under both maps, or the usual land.
    pub fn set_picture(&self, picture: Option<Picture>) {
        let mut state = self.0.borrow_mut();
        let same = match (&state.picture, &picture) {
            (Some(old), Some(new)) => old.is(new),
            (None, None) => true,
            _ => false,
        };
        if !same {
            state.picture = picture;
            state.round = None;
        }
    }

    pub fn has_picture(&self) -> bool {
        self.0.borrow().picture.is_some()
    }

    /// The place at a point of the window.
    pub fn place_at(&self, at: Point<Pixels>) -> Option<Location> {
        let state = self.0.borrow();
        state.view().place(state.within(at))
    }

    /// Where a place is in the window, as the map was drawn last.
    #[cfg(test)]
    pub fn point_of(&self, place: &Location) -> Point<Pixels> {
        let state = self.0.borrow();
        let (x, y) = state.view().spot(place);
        state.bounds.origin + point(px(x as f32), px(y as f32))
    }

    fn picked(&self, at: Point<Pixels>, home: Option<&Location>) -> Option<Pointed> {
        self.place_at(at).map(|place| Pointed::new(place, home))
    }
}

/// Whether the mouse was moved between pressing and letting go.
fn is_drag(event: &ClickEvent) -> bool {
    let ClickEvent::Mouse(e) = event else {
        return false;
    };
    let way = e.down.position - e.up.position;
    f32::from(way.x).hypot(f32::from(way.y)) > 4.0
}

fn color(part: Part, picture: bool) -> gpui::Rgba {
    let dark = is_dark();
    // Lines have to be seen on any picture.
    let line = |opacity: u32| match picture {
        true => clear(0xffffff, opacity + 0x18),
        false => clear(hue().text_strong, opacity),
    };
    match part {
        Part::Sea => rgb(theme().sea),
        Part::Land => rgb(theme().land),
        Part::Border => rgb(hue().mark),
        Part::Night => clear(0x000000, if dark { 0x6b } else { 0x38 }),
        Part::Dusk => clear(SUN, 0x90),
        Part::Square => line(0x28),
        Part::Field => line(0x30),
        Part::Scale => line(0x3c),
        Part::Rim => line(0xa0),
    }
}

/// Whether the sea of the theme is dark.
fn is_dark() -> bool {
    let [_, r, g, b] = theme().sea.to_be_bytes().map(u32::from);
    r * 3 + g * 6 + b < 1280
}

/// Everything that stays while the antenna turns.
fn paint_ground(map: &RotatorMap, scene: &Scene, bounds: Bounds<Pixels>, window: &mut Window) {
    let (view, ground, picture, round) = {
        let mut state = map.0.borrow_mut();
        let view = state.view();
        let look = Look {
            origin: bounds.origin,
            picture: state.picture.is_some(),
            fields: scene.fields,
            night: scene.night.map(|t| (t / 60.0).floor() as i64),
        };
        let ground = state.ground(look);
        let round = (view.kind == Kind::GreatCircle)
            .then(|| state.round(&view))
            .flatten();
        let picture = state.picture.as_ref().map(Picture::image);
        (view, ground, picture, round)
    };
    let mut image = |(x, y): Spot, (w, h): Spot, image: Arc<RenderImage>| {
        let place = Bounds {
            origin: bounds.origin + point(px(x as f32), px(y as f32)),
            size: size(px(w as f32), px(h as f32)),
        };
        let _ = window.paint_image(place, place, Corners::default(), image, 0, false);
    };
    let has_picture = picture.is_some();
    if let Some(round) = round {
        let ((x, y), r) = (view.center(), view.radius());
        image((x - r, y - r), (2.0 * r, 2.0 * r), round);
    } else if let Some(picture) = picture {
        let scale = view.scale();
        for shift in [-360.0, 0.0, 360.0] {
            let (x, y) = view.flat(shift - 180.0, 90.0);
            if x < view.size.0 && x + 360.0 * scale > 0.0 {
                image((x, y), (360.0 * scale, 180.0 * scale), picture.clone());
            }
        }
    }
    for (part, path) in &ground.parts {
        window.paint_path(path.clone(), color(*part, has_picture));
    }
}

/// Lines and areas on the map that change all the time.
struct Over<'a, 'b> {
    b: &'a mut Brush<'b>,
    view: View,
    scene: &'a Scene,
    picture: bool,
}

fn near((x, y): Spot) -> (f32, f32) {
    (x as f32, y as f32)
}

impl Over<'_, '_> {
    /// Longitudes and latitudes that go on beyond the edge, once for each time the world is seen.
    fn copies(&self, line: &[Spot]) -> Vec<Vec<(f32, f32)>> {
        let mut all = Vec::new();
        for i in -2..=2 {
            let shift = f64::from(i) * 360.0;
            let points = line.iter().map(|p| self.view.flat(p.0 + shift, p.1));
            let points: Vec<_> = points.map(near).collect();
            let left = points.iter().map(|p| p.0).fold(f32::MAX, f32::min);
            let right = points.iter().map(|p| p.0).fold(f32::MIN, f32::max);
            if right >= 0.0 && f64::from(left) <= self.view.size.0 {
                all.push(points);
            }
        }
        all
    }

    /// The great circle from the station in this direction, as far as this.
    fn way(&self, home: &Location, direction: f64, far: f64) -> Vec<Vec<(f32, f32)>> {
        if self.view.kind == Kind::GreatCircle {
            let (sin, cos) = (direction + self.view.turn).to_radians().sin_cos();
            let r = far / 180.0;
            let end = self.view.round((r * sin, -r * cos));
            return vec![vec![near(self.view.center()), near(end)]];
        }
        let count = far.ceil().max(1.0) as u32;
        let part = |i| beyond(home, far * f64::from(i) / f64::from(count), direction);
        self.copies(&unrolled((0..=count).map(part)))
    }

    fn cover(&mut self, home: &Location, direction: f64, width: f64, color: gpui::Rgba) {
        if self.view.kind == Kind::World {
            for area in self.copies(&lobe(home, direction, width)) {
                self.b.shape(&area, None, color);
            }
            return;
        }
        let half = width.clamp(1.0, 360.0) / 2.0;
        let mut area = vec![near(self.view.center())];
        let count = half.ceil().max(2.0) as i32;
        area.extend((-count..=count).map(|i| {
            let by = half * f64::from(i) / f64::from(count);
            let (sin, cos) = (direction + self.view.turn + by).to_radians().sin_cos();
            near(self.view.round((sin, -cos)))
        }));
        self.b.shape(&area, None, color);
    }

    fn beam(&mut self, home: &Location, beam: &Beam) {
        let color = hue().accent;
        let back = beam.direction + 180.0;
        if let Some(width) = beam.width {
            self.cover(home, beam.direction, width, clear(color, 0x3c));
            if beam.both_ways {
                self.cover(home, back, width, clear(color, 0x3c));
            }
        }
        let long = self.way(home, back, 180.0);
        match beam.both_ways {
            true => self.b.shapes(&long, Some(2.5), None, rgb(color)),
            false => self
                .b
                .shapes(&long, Some(1.3), Some(5.0), clear(color, 0xb0)),
        }
        let short = self.way(home, beam.direction, 180.0);
        self.b.shapes(&short, Some(2.5), None, rgb(color));
    }

    /// Names that do not lie on each other, the first ones first.
    fn names(&mut self) {
        let (ink, edge) = match self.picture {
            true => (0xffffff, 0x101010),
            false => (hue().text, theme().sea),
        };
        let scene = self.scene;
        let marks = scene.target.iter().chain(&scene.marks);
        let mut taken: Vec<[f64; 4]> = Vec::new();
        if let Some(home) = &scene.home {
            let (x, y) = self.view.spot(home);
            taken.push([x - 8.0, y - 8.0, x + 8.0, y + 8.0]);
        }
        for (i, mark) in marks.enumerate() {
            let target = i == 0 && scene.target.is_some();
            let (x, y) = self.view.spot(&mark.place);
            let (w, h) = self.view.size;
            if x < 0.0 || y < 0.0 || x > w || y > h {
                continue;
            }
            let at = near((x, y));
            let r = if target { 6.0 } else { 3.5 };
            self.b.circle(at, r + 1.5, None, rgb(edge));
            self.b.circle(at, r, None, rgb(mark.color));
            if mark.name.is_empty() {
                continue;
            }
            let height = if target { 15.0 } else { 12.0 };
            let wide = mark.name.chars().count() as f64 * height * 0.62;
            // To the left where there is no room.
            let left = x + wide + 14.0 > w;
            let start = if left { x - wide - 10.0 } else { x + 10.0 };
            let place = [start, y - height * 0.6, start + wide, y + height * 0.6];
            let hit = |t: &[f64; 4]| {
                t[0] < place[2] && place[0] < t[2] && t[1] < place[3] && place[1] < t[3]
            };
            if !target && taken.iter().any(hit) {
                continue;
            }
            taken.push(place);
            let (at, align) = match left {
                true => ((x - 10.0, y + height * 0.36), TextAlign::Right),
                false => ((x + 10.0, y + height * 0.36), TextAlign::Left),
            };
            let name = raw(&mark.name);
            let height = height as f32;
            self.b.text(&name, near(at), height, align, ink, Some(edge));
        }
    }

    fn paint(&mut self, ground: Option<&Ground>, cross: Option<Spot>) {
        let (view, scene) = (self.view, self.scene);
        let (soft, edge) = match self.picture {
            true => (0xffffff, 0x101010),
            false => (hue().text_dim, theme().sea),
        };
        for name in ground.iter().flat_map(|g| &g.names) {
            // The names of the fields lie on land and sea.
            let edge = match name.kind {
                Part::Rim => None,
                Part::Scale => Some(edge),
                _ => self.picture.then_some(edge),
            };
            let color = match name.kind {
                Part::Rim => hue().text_soft,
                _ => soft,
            };
            let height = if name.kind == Part::Rim { 13.0 } else { 11.0 };
            let at = near(name.at);
            self.b
                .text(&name.text, at, height, TextAlign::Center, color, edge);
        }
        if let Some(time) = scene.night {
            let at = near(view.spot(&sun(time)));
            self.b.circle(at, 8.0, None, clear(SUN, 0x50));
            self.b.circle(at, 5.0, None, rgb(SUN));
        }
        if let Some(home) = &scene.home {
            if let Some(beam) = &scene.beam {
                self.beam(home, beam);
            }
            if let Some(aim) = scene.aim {
                let line = self.way(home, aim, 180.0);
                self.b
                    .shapes(&line, Some(1.5), Some(3.0), rgb(hue().wanted));
            }
            if let Some(target) = &scene.target {
                let direction = bearing(home, &target.place);
                let line = self.way(home, direction, far(home, &target.place));
                self.b.shapes(&line, Some(2.0), None, rgb(target.color));
            }
        }
        self.names();
        if let Some(home) = &scene.home {
            let at = near(view.spot(home));
            self.b.circle(at, 6.5, None, rgb(edge));
            self.b.circle(at, 5.0, None, rgb(hue().text_strong));
            self.b.circle(at, 2.0, None, rgb(hue().accent));
        }
        if let Some((x, y)) = cross {
            for (color, line) in [(edge, 4.0), (hue().text_strong, 1.5)] {
                for (dx, dy) in [(12.0, 0.0), (0.0, 12.0)] {
                    let ends = [(x - dx, y - dy), (x + dx, y + dy)].map(near);
                    self.b.shape(&ends, Some(line), rgb(color));
                }
            }
        }
        // What the lines drew beside the world.
        let [l, t, r, b] = view.edges().map(|v| v as f32);
        let (w, h) = near(view.size);
        for (x, y, w, h) in [
            (0.0, 0.0, w, t),
            (0.0, b, w, h - b),
            (0.0, 0.0, l, h),
            (r, 0.0, w - r, h),
        ] {
            if w > 0.1 && h > 0.1 {
                self.b.rect(x, y, w, h, rgb(hue().background));
            }
        }
    }
}

/// The map with what is on it, as large as there is room.
///
/// `on_move` gets the place under the pointer, the place that was clicked, tapped or reached with the arrow keys, and
/// nothing when the pointer leaves. `on_pick` gets a place that was chosen: with a double click, a finger that rests, or
/// Enter at the cross of the arrow keys. After a tap a screen can offer a button for that place itself.
///
/// The wheel or two fingers enlarge it, the mouse or a finger moves it.
pub fn map<V: 'static>(
    map: &RotatorMap,
    scene: Scene,
    on_move: impl Fn(Option<Pointed>, &mut V, &mut Context<V>) + 'static,
    on_pick: impl Fn(Location, &mut V, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> Stateful<Div> {
    let home = scene.home;
    if let Some(home) = home {
        // At sea level, so that a height that is typed does not make a new map.
        map.0.borrow_mut().home = view::place(home.latitude, home.longitude);
    }
    let name = match map.kind() {
        Kind::World => "Map of the world",
        Kind::GreatCircle => "Map around your station",
    };
    let cross = map.0.borrow().cross;
    let said = cross.and_then(|at| {
        let place = map.0.borrow().view().place(at)?;
        Some(raw(Pointed::new(place, home.as_ref()).text()))
    });
    let (on_move, on_pick) = (Rc::new(on_move), Rc::new(on_pick));
    let view = cx.entity();
    let scene = Rc::new(scene);

    let under = canvas(
        {
            let map = map.clone();
            move |bounds, _, _| map.0.borrow_mut().bounds = bounds
        },
        {
            let (map, scene) = (map.clone(), scene.clone());
            move |bounds, (), window, _| {
                paint_ground(&map, &scene, bounds, window);
                follow(&map, view, window);
            }
        },
    )
    .absolute()
    .size_full();
    let over = {
        let map = map.clone();
        drawing(1.0, move |b| {
            // Pixels, whatever size it has.
            b.scale = 1.0;
            let state = map.0.borrow();
            let mut over = Over {
                view: state.view(),
                scene: &scene,
                picture: state.picture.is_some(),
                b,
            };
            over.paint(state.ground.as_deref(), state.cross);
        })
    };
    let press = {
        let (map, on_pick) = (map.clone(), on_pick.clone());
        long_press(cx, move |at, this, cx| {
            if let Some(place) = map.place_at(at) {
                on_pick(place, this, cx);
            }
        })
    };

    let (keys, pointer, clicked) = (map.clone(), map.clone(), map.clone());
    let (wheel, pinched, held) = (map.clone(), map.clone(), map.clone());
    let (moves, tells) = (on_move.clone(), on_move.clone());
    let leaves = on_move.clone();
    div()
        .id("rotator map")
        .named(name)
        .valued(said.unwrap_or_default())
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(rgb(hue().background))
        .child(under)
        .child(div().absolute().size_full().child(over))
        .child(press)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                let mut state = held.0.borrow_mut();
                state.held = Some(event.position);
                if state.cross.take().is_some() {
                    cx.notify();
                }
            }),
        )
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            if pointer.0.borrow().held.is_none() {
                moves(pointer.picked(event.position, home.as_ref()), this, cx);
            }
        }))
        .on_hover(cx.listener(move |this, here: &bool, _, cx| {
            if !here {
                leaves(None, this, cx);
            }
        }))
        .on_scroll(cx.listener(move |_, event: &ScrollEvent, _, cx| {
            let delta = event.delta.pixel_delta(px(18.0));
            let (x, y) = (f32::from(delta.x).into(), f32::from(delta.y).into());
            let mut state = wheel.0.borrow_mut();
            if event.source == ScrollSource::Touch {
                let view = state.view().pan((x, y));
                state.take(view);
            } else {
                state.zoom_at((y / 200.0).exp(), event.position);
            }
            // The page around the map must not move as well.
            cx.stop_propagation();
            cx.notify();
        }))
        .on_pinch(cx.listener(move |_, event: &PinchEvent, _, cx| {
            pinched.pinch(event.position, f64::from(1.0 + event.delta));
            cx.stop_propagation();
            cx.notify();
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            let key = &event.keystroke;
            let other = key.modifiers.control || key.modifiers.alt || key.modifiers.platform;
            if other {
                return;
            }
            let step = if key.modifiers.shift {
                MOVES.1
            } else {
                MOVES.0
            };
            match key.key.as_str() {
                "left" => keys.step((-step, 0.0)),
                "right" => keys.step((step, 0.0)),
                "up" => keys.step((0.0, -step)),
                "down" => keys.step((0.0, step)),
                "+" | "=" => keys.zoom(true),
                "-" => keys.zoom(false),
                "home" => keys.reset(),
                _ => return,
            }
            let cross = {
                let state = keys.0.borrow();
                state.cross.and_then(|at| state.view().place(at))
            };
            if let Some(place) = cross {
                tells(Some(Pointed::new(place, home.as_ref())), this, cx);
            }
            cx.stop_propagation();
            cx.notify();
        }))
        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
            if is_drag(event) || event.is_right_click() {
                return;
            }
            if matches!(event, ClickEvent::Keyboard(_)) {
                let state = clicked.0.borrow();
                let place = state.cross.and_then(|at| state.view().place(at));
                drop(state);
                if let Some(place) = place {
                    on_pick(place, this, cx);
                    cx.notify();
                }
                return;
            }
            let Some(pointed) = clicked.picked(event.position(), home.as_ref()) else {
                return;
            };
            let place = pointed.place;
            on_move(Some(pointed), this, cx);
            if event.click_count() == 2 {
                on_pick(place, this, cx);
            }
            cx.notify();
        }))
}

impl RotatorMap {
    /// Moves the cross of the keyboard, which begins at the own station. At the edge the map moves instead.
    fn step(&self, (dx, dy): Spot) {
        let mut state = self.0.borrow_mut();
        let view = state.view();
        let [l, t, r, b] = view.edges();
        let (x, y) = state.cross.unwrap_or_else(|| {
            let (x, y) = view.spot(&view.home);
            match (l..=r).contains(&x) && (t..=b).contains(&y) {
                true => (x, y),
                false => ((l + r) / 2.0, (t + b) / 2.0),
            }
        });
        let new = ((x + dx).clamp(l, r), (y + dy).clamp(t, b));
        let rest = (new.0 - x - dx, new.1 - y - dy);
        // On the great-circle map there is nothing beside the earth.
        if view.place(new).is_some() {
            state.cross = Some(new);
        }
        if rest != (0.0, 0.0) {
            state.take(view.pan(rest));
        }
    }
}

/// Follows the mouse that holds the map, wherever it goes.
fn follow<V: 'static>(map: &RotatorMap, view: gpui::Entity<V>, window: &mut Window) {
    let moving = map.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if !phase.bubble() {
            return;
        }
        let mut state = moving.0.borrow_mut();
        let Some(from) = state.held else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            state.held = None;
            return;
        }
        let way = event.position - from;
        let new = state
            .view()
            .pan((f32::from(way.x).into(), f32::from(way.y).into()));
        state.take(new);
        state.held = Some(event.position);
        drop(state);
        view.update(cx, |_, cx| cx.notify());
    });
    let ended = map.clone();
    window.on_mouse_event(move |_: &MouseUpEvent, _, _, _| ended.0.borrow_mut().held = None);
    let gone = map.clone();
    window.on_mouse_event(move |_: &MouseExitEvent, _, _, _| gone.0.borrow_mut().held = None);
}

/// Does something where a finger rests for a moment.
fn long_press<V: 'static>(
    cx: &mut Context<V>,
    run: impl Fn(Point<Pixels>, &mut V, &mut Context<V>) + 'static,
) -> AnyElement {
    let view = cx.entity();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                let begins = event.phase == TouchPhase::Started && phase.bubble();
                if begins && !window.default_prevented() && hitbox.is_hovered(window) {
                    view.update(cx, |this, cx| {
                        run(event.position, this, cx);
                        cx.notify();
                    });
                    // Otherwise lifting the finger would be a tap.
                    window.prevent_default();
                }
            });
        },
    )
    .absolute()
    .size_full()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, Render, ScrollDelta, TestAppContext, VisualTestContext};

    use super::*;

    fn location(grid: &str) -> Location {
        Location::from_grid(grid).unwrap()
    }

    struct Shown {
        map: RotatorMap,
        scene: Scene,
        pointed: Option<Pointed>,
        picked: Vec<Location>,
    }

    impl Render for Shown {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::reader::begin(window, cx);
            map(
                &self.map,
                self.scene.clone(),
                |pointed, this: &mut Self, _| this.pointed = pointed,
                |place, this, _| this.picked.push(place),
                cx,
            )
        }
    }

    fn open(
        cx: &mut TestAppContext,
        kind: Kind,
    ) -> (RotatorMap, Entity<Shown>, &mut VisualTestContext) {
        let map = RotatorMap::default();
        map.set_kind(kind);
        let mark = |grid: &str| Mark {
            place: location(grid),
            name: grid.into(),
            color: 0xff8800,
        };
        let scene = Scene {
            home: Some(location("KN41")),
            beam: Some(Beam {
                direction: 5.0,
                width: Some(60.0),
                both_ways: false,
            }),
            aim: Some(120.0),
            target: Some(mark("JO40")),
            marks: vec![mark("PM95"), mark("RE78"), mark("PM96")],
            fields: true,
            night: Some(1_798_100_000.0),
        };
        let shown = map.clone();
        let (view, cx) = cx.add_window_view(|_, _| Shown {
            map: shown,
            scene,
            pointed: None,
            picked: Vec::new(),
        });
        cx.simulate_resize(size(px(900.0), px(600.0)));
        cx.run_until_parked();
        (map, view, cx)
    }

    fn double_click(cx: &mut VisualTestContext, at: Point<Pixels>) {
        for click_count in [1, 2] {
            cx.simulate_event(MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                click_count,
                ..Default::default()
            });
            cx.simulate_event(MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                click_count,
                ..Default::default()
            });
        }
    }

    #[gpui::test]
    fn a_double_click_chooses_the_place_under_it(cx: &mut TestAppContext) {
        let home = location("KN41");
        for kind in [Kind::World, Kind::GreatCircle] {
            let (map, view, cx) = open(cx, kind);
            map.set_turned(60.0);
            for grid in ["JO40", "FN30", "PM95", "GF05"] {
                let place = location(grid);
                let at = map.point_of(&place);
                let none = Modifiers::default();
                cx.simulate_mouse_move(at, None, none);
                let pointed = view.update(cx, |s, _| s.pointed.take()).expect("a place");
                let (direction, km) = pointed.way.unwrap();
                let off = (direction - bearing(&home, &place) + 180.0).rem_euclid(360.0) - 180.0;
                assert!(off.abs() < 0.5, "{kind:?} {grid}: {direction}");
                assert!((km / view::km(far(&home, &place)) - 1.0).abs() < 0.01);
                double_click(cx, at);
                let picked = view.update(cx, |s, _| std::mem::take(&mut s.picked));
                assert_eq!(picked.len(), 1);
                assert!(far(&picked[0], &place) < 0.1, "{kind:?} {grid}");
            }
        }
    }

    #[gpui::test]
    fn the_wheel_enlarges_and_the_mouse_moves(cx: &mut TestAppContext) {
        for kind in [Kind::World, Kind::GreatCircle] {
            let (map, view, cx) = open(cx, kind);
            let place = location("JO40");
            let at = map.point_of(&place);
            for _ in 0..8 {
                cx.simulate_event(ScrollEvent {
                    position: at,
                    delta: ScrollDelta::Pixels(point(px(0.0), px(50.0))),
                    ..Default::default()
                });
            }
            assert!((map.percent() - 738.9).abs() < 1.0, "{}", map.percent());
            // As long as a map is smaller than the window it stays in the middle, so another place comes under the pointer.
            let now = map.place_at(at).unwrap();
            assert!(far(&now, &place) < 12.0, "{now:?}");
            let place = now;

            let to = at + point(px(70.0), px(-30.0));
            let none = Modifiers::default();
            cx.simulate_mouse_down(at, MouseButton::Left, none);
            cx.simulate_mouse_move(to, MouseButton::Left, none);
            cx.simulate_mouse_up(to, MouseButton::Left, none);
            let now = map.place_at(to).unwrap();
            assert!(far(&now, &place) < 0.01, "{kind:?} {now:?}");
            assert!(view.update(cx, |s, _| s.picked.is_empty()), "only moved");
            // Nothing holds it any more.
            cx.simulate_mouse_move(at, None, none);
            assert!(far(&map.place_at(to).unwrap(), &place) < 0.01);
            assert!(map.is_moved());
            map.reset();
            assert_eq!(map.percent(), 100.0);
            assert!(!map.is_moved());
        }
    }

    #[gpui::test]
    fn the_keyboard_chooses_with_a_cross(cx: &mut TestAppContext) {
        let (map, view, cx) = open(cx, Kind::GreatCircle);
        cx.update(|window, cx| window.focus_next(cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("shift-right shift-right +");
        let pointed = view.update(cx, |s, _| s.pointed.take()).expect("a place");
        let (direction, _) = pointed.way.unwrap();
        assert!((direction - 90.0).abs() < 0.1, "{direction}");
        assert!((map.percent() - 125.0).abs() < 1e-6);
        cx.simulate_keystrokes("enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        assert_eq!(view.update(cx, |s, _| s.picked.len()), 1);
    }

    #[gpui::test]
    fn draws_the_ground_only_when_it_changes(cx: &mut TestAppContext) {
        let (map, view, cx) = open(cx, Kind::GreatCircle);
        let made = |map: &RotatorMap| map.0.borrow().made;
        let first = made(&map);
        let turn = |cx: &mut VisualTestContext, change: &dyn Fn(&mut Scene)| {
            view.update(cx, |s, cx| {
                change(&mut s.scene);
                cx.notify();
            });
            cx.run_until_parked();
        };
        for i in 0..5 {
            turn(cx, &|s| {
                s.beam.as_mut().unwrap().direction = f64::from(i) * 50.0;
                s.night = s.night.map(|t| t + 1.0);
            });
        }
        assert_eq!(made(&map), first);
        turn(cx, &|s| s.home = Some(location("JO40")));
        assert_eq!(made(&map), first + 1);
        map.set_turned(95.0);
        assert_eq!(map.turned(), 90.0);
        turn(cx, &|_| {});
        assert_eq!(made(&map), first + 2);
        turn(cx, &|s| s.fields = false);
        assert_eq!(made(&map), first + 3);
    }

    #[test]
    fn says_everything_about_a_place() {
        let text = |home: Option<&Location>| Pointed::new(view::place(-33.9, 151.2), home).text();
        assert_eq!(text(None), "QF56oc, 33.9° S 151.2° E");
        let home = location("KN41");
        assert_eq!(
            text(Some(&home)),
            "QF56oc, 100°, 14955 km, 33.9° S 151.2° E"
        );
    }
}
