// SPDX-License-Identifier: MPL-2.0

//! What lies under the beam on the maps of the rotator: land or a picture, the night, locator fields and distances. It is
//! made once and stays until the map is moved, turned or enlarged, or the shadow of the night has moved on.

use std::f64::consts::PI;
use std::io::Cursor;
use std::path::Path as File;
use std::sync::Arc;

use gpui::{Path, PathBuilder, Pixels, Point, RenderImage, SharedString, point, px};
use image::{Frame, ImageReader, RgbImage, RgbaImage, imageops};
use perfect_sdr_orbit::Location;

use super::view::{
    Kind, Spot, View, bend, beyond, far, km, night, on_disc, other_side, place, sun,
};
use crate::atlas;
use crate::card::art;
use crate::words::raw;

/// Pixels for a degree from which on borders are drawn, and the squares inside of the locator fields.
const BORDERS: f64 = 4.0;
const SQUARES: f64 = 16.0;
/// How far apart two points of a round line are, in parts of the radius.
const STEP: f64 = 0.02;
/// Width of a picture at most. More would not be seen.
const WIDEST: u32 = 4096;
/// Width of a picture on the great-circle map.
const ROUND: u32 = 2048;

/// A picture of the whole world that somebody chose as the ground of the maps.
#[derive(Clone)]
pub struct Picture {
    pixels: Arc<RgbImage>,
    image: Arc<RenderImage>,
}

impl Picture {
    /// Reads a PNG or JPEG file. This takes a moment, so it is made for a thread of its own.
    pub fn read(file: &File) -> Result<Self, String> {
        let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        Self::of(&bytes)
    }

    fn of(bytes: &[u8]) -> Result<Self, String> {
        let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format();
        let picture = reader.map_err(|e| e.to_string())?.decode();
        let picture = picture.map_err(|_| "Only JPEG and PNG pictures can be a map")?;
        let (w, h) = (picture.width(), picture.height());
        if h == 0 || (f64::from(w) / f64::from(h) - 2.0).abs() > 0.04 {
            return Err(
                "The picture has to show the whole world, twice as wide as high, with Greenwich in the middle"
                    .into(),
            );
        }
        let pixels = match w > WIDEST {
            true => picture.resize_exact(WIDEST, WIDEST / 2, imageops::FilterType::Triangle),
            false => picture,
        };
        let pixels = pixels.to_rgb8();
        Ok(Self {
            image: crate::sstv::rendered(pixels.clone()),
            pixels: Arc::new(pixels),
        })
    }

    pub fn image(&self) -> Arc<RenderImage> {
        self.image.clone()
    }

    pub fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pixels, &other.pixels)
    }

    /// The color at a place, blended from the pixels around it.
    fn color(&self, to: &Location) -> [f32; 3] {
        let (w, h) = self.pixels.dimensions();
        let x = (to.longitude + 180.0) / 360.0 * f64::from(w) - 0.5;
        let y = ((90.0 - to.latitude) / 180.0 * f64::from(h) - 0.5).clamp(0.0, f64::from(h - 1));
        let (left, top) = (x.floor(), y.floor());
        let (across, down) = ((x - left) as f32, (y - top) as f32);
        let pixel = |dx: i64, dy: u32| {
            // It goes on at the other edge.
            let x = (left as i64 + dx).rem_euclid(i64::from(w)) as u32;
            self.pixels.get_pixel(x, (top as u32 + dy).min(h - 1)).0
        };
        let corners = [pixel(0, 0), pixel(1, 0), pixel(0, 1), pixel(1, 1)];
        std::array::from_fn(|i| {
            let [a, b, c, d] = corners.map(|p| f32::from(p[i]));
            let (above, below) = (a + (b - a) * across, c + (d - c) * across);
            above + (below - above) * down
        })
    }

    /// The same picture on the great-circle map around a place, so many pixels wide. Outside of the earth it is clear.
    pub fn around(&self, home: &Location, turn: f64, side: u32) -> Arc<RenderImage> {
        let mut pixels = vec![0u8; side as usize * side as usize * 4];
        let line = side as usize * 4;
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        let lines = (side as usize).div_ceil(threads);
        std::thread::scope(|scope| {
            for (part, rows) in pixels.chunks_mut(lines * line).enumerate() {
                scope.spawn(move || {
                    for (i, row) in rows.chunks_exact_mut(line).enumerate() {
                        let y = part * lines + i;
                        self.row(home, turn, y, side, row);
                    }
                });
            }
        });
        let image = RgbaImage::from_raw(side, side, pixels).expect("same size");
        Arc::new(RenderImage::new(vec![Frame::new(image)]))
    }

    fn row(&self, home: &Location, turn: f64, y: usize, side: u32, row: &mut [u8]) {
        let half = f64::from(side) / 2.0;
        let y = (y as f64 + 0.5 - half) / half;
        for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
            let x = (x as f64 + 0.5 - half) / half;
            let r = x.hypot(y);
            // Soft at the edge.
            let shown = ((1.0 - r) * half + 0.5).clamp(0.0, 1.0);
            if shown == 0.0 {
                continue;
            }
            let direction = x.atan2(-y).to_degrees() - turn;
            let color = self.color(&beyond(home, r.min(1.0) * 180.0, direction));
            // The screen wants blue first.
            pixel[0] = color[2].round() as u8;
            pixel[1] = color[1].round() as u8;
            pixel[2] = color[0].round() as u8;
            pixel[3] = (shown * 255.0).round() as u8;
        }
    }
}

struct Outline {
    points: Vec<Spot>,
    /// Left, top, right and bottom.
    edges: [f64; 4],
}

impl Outline {
    fn new(points: Vec<Spot>) -> Self {
        let start = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let edges = points.iter().fold(start, |[l, t, r, b], p| {
            [l.min(p.0), t.min(p.1), r.max(p.0), b.max(p.1)]
        });
        Self { points, edges }
    }
}

/// Land and borders on one of the maps, in degrees on the world map and as in [`on_disc`] on the other one.
pub struct Shapes {
    /// The kind of map, and for the great-circle map what is in its middle and how it is turned.
    of: (Kind, Option<(Location, f64)>),
    land: Vec<Outline>,
    borders: Vec<Outline>,
}

/// The whole edge of the great-circle map.
fn rim() -> Vec<Spot> {
    let around = (0..=180).map(|i| f64::from(i) * PI / 90.0);
    around.map(|a| (a.sin(), -a.cos())).collect()
}

/// A line of the flat map on the great-circle map, where it is bent.
fn bent(points: &[Spot], closed: bool, home: &Location, turn: f64) -> Vec<Spot> {
    let mut all = Vec::with_capacity(points.len() + 1);
    let next = points
        .iter()
        .skip(1)
        .chain(points.first().filter(|_| closed));
    for (a, b) in points.iter().zip(next) {
        let at = |part: f64| {
            let (longitude, latitude) = (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part);
            on_disc(home, turn, &place(latitude, longitude))
        };
        bend(0.0, 1.0, STEP, &at, &mut all);
    }
    all
}

impl Shapes {
    fn key(view: &View) -> (Kind, Option<(Location, f64)>) {
        let round = view.kind == Kind::GreatCircle;
        (view.kind, round.then_some((view.home, view.turn)))
    }

    pub fn fits(&self, view: &View) -> bool {
        self.of == Self::key(view)
    }

    pub fn new(view: &View) -> Self {
        let [land, borders] = atlas::outlines();
        let of = Self::key(view);
        let Some((home, turn)) = of.1 else {
            return Self {
                of,
                land: land.into_iter().map(Outline::new).collect(),
                borders: borders.into_iter().map(Outline::new).collect(),
            };
        };
        // The outlines are cut along 180° and end at the south pole. Some steps beside a station at a pole or in Greenwich
        // the opposite side of the earth is not on the cut.
        let home = place(home.latitude * 0.999_99, home.longitude + 0.0007);
        let other = other_side(&home);
        let mut round = Vec::with_capacity(land.len());
        for ring in &land {
            round.push(Outline::new(bent(ring, true, &home, turn)));
            // The land at the opposite side of the earth lies around the edge, outside of its own outline.
            if art::is_inside(ring, (other.longitude, other.latitude)) {
                round.push(Outline::new(rim()));
            }
        }
        let borders = borders.iter().map(|b| bent(b, false, &home, turn));
        Self {
            of,
            land: round,
            borders: borders.map(Outline::new).collect(),
        }
    }
}

/// What the ground looks like besides its view. If this or the view changes, it is made again.
#[derive(Clone, PartialEq)]
pub struct Look {
    /// Where the area is in the window.
    pub origin: Point<Pixels>,
    /// With a picture there is no land to draw.
    pub picture: bool,
    pub fields: bool,
    /// Seconds since 1970, in whole minutes.
    pub night: Option<i64>,
}

/// What a line or an area is, which decides about its color.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Sea,
    Land,
    Border,
    Night,
    Dusk,
    /// Lines of the locator squares, of the fields, and directions with distances.
    Square,
    Field,
    Scale,
    Rim,
}

/// A text of the ground.
pub struct Name {
    pub text: SharedString,
    /// The middle of its lower edge in the area.
    pub at: Spot,
    pub kind: Part,
}

pub struct Ground {
    pub key: (View, Look),
    pub parts: Vec<(Part, Path)>,
    pub names: Vec<Name>,
}

/// Collects lines and areas in pixels of the area.
struct Pen<'a> {
    view: &'a View,
    origin: Point<Pixels>,
    parts: Vec<(Part, Path)>,
}

impl Pen<'_> {
    fn at(&self, (x, y): Spot) -> Point<Pixels> {
        self.origin + point(px(x as f32), px(y as f32))
    }

    /// `line` is a width in pixels; without one it is an area.
    fn add(&mut self, part: Part, line: Option<f32>, shapes: &[Vec<Spot>]) {
        let mut path = line.map_or_else(PathBuilder::fill, |w| PathBuilder::stroke(px(w)));
        for shape in shapes.iter().filter(|s| s.len() > 1) {
            let points: Vec<_> = shape.iter().map(|p| self.at(*p)).collect();
            path.add_polygon(&points, line.is_none());
        }
        if let Ok(path) = path.build() {
            self.parts.push((part, path));
        }
    }

    /// Those of the outlines that can be seen, in pixels. The world map goes on beside itself.
    fn seen(&self, outlines: &[Outline], closed: bool) -> Vec<Vec<Spot>> {
        // A bit more, so that the cut is not seen.
        const MORE: f64 = 6.0;
        let (w, h) = self.view.size;
        let room = [-MORE, -MORE, w + MORE, h + MORE];
        let mut all = Vec::new();
        let copies: &[f64] = match self.view.kind {
            Kind::World => &[-360.0, 0.0, 360.0],
            Kind::GreatCircle => &[0.0],
        };
        for outline in outlines {
            for shift in copies {
                let to = |p: Spot| match self.view.kind {
                    Kind::World => self.view.flat(p.0 + shift, p.1),
                    Kind::GreatCircle => self.view.round(p),
                };
                let [l, t, r, b] = outline.edges;
                let ((x1, y1), (x2, y2)) = (to((l, t)), to((r, b)));
                let (top, bottom) = (y1.min(y2), y1.max(y2));
                if x2 < room[0] || x1 > room[2] || bottom < room[1] || top > room[3] {
                    continue;
                }
                let points: Vec<_> = outline.points.iter().map(|p| to(*p)).collect();
                let points: Vec<_> = points.iter().map(|p| (p.0 as f32, p.1 as f32)).collect();
                let mut points = atlas::thinned(&points, 0.6);
                let within = x1 >= room[0] && x2 <= room[2] && top >= room[1] && bottom <= room[3];
                if closed && !within {
                    points = atlas::clipped(&points, room.map(|v| v as f32));
                }
                if points.len() > if closed { 2 } else { 1 } {
                    let points = points.iter().map(|p| (p.0.into(), p.1.into()));
                    all.push(points.collect());
                }
            }
        }
        all
    }
}

/// How many km there are between two rings around the station, so that they are not too close together.
fn ring_step(radius: f64) -> f64 {
    let pixels = |step: &f64| step / km(180.0) * radius;
    let steps = [250.0, 500.0, 1000.0, 2000.0, 5000.0];
    steps
        .into_iter()
        .find(|s| pixels(s) >= 62.0)
        .unwrap_or(5000.0)
}

impl Ground {
    pub fn new(view: &View, look: &Look, shapes: &Shapes) -> Self {
        let mut pen = Pen {
            view,
            origin: look.origin,
            parts: Vec::new(),
        };
        let mut names = Vec::new();
        let round = view.kind == Kind::GreatCircle;
        let whole_rim = || rim().into_iter().map(|p| view.round(p)).collect::<Vec<_>>();
        if !look.picture {
            let [l, t, r, b] = view.edges();
            let sea = match round {
                true => whole_rim(),
                false => vec![(l, t), (r, t), (r, b), (l, b)],
            };
            pen.add(Part::Sea, None, &[sea]);
            let land = pen.seen(&shapes.land, true);
            pen.add(Part::Land, None, &land);
            if view.scale() >= BORDERS {
                let borders = pen.seen(&shapes.borders, false);
                pen.add(Part::Border, Some(1.0), &borders);
            }
        }
        if let Some(minute) = look.night {
            shade(&mut pen, &sun(minute as f64 * 60.0));
        }
        if look.fields {
            fields(&mut pen, &mut names);
        }
        if round {
            let to = |direction: f64, r: f64| {
                let (sin, cos) = (direction + view.turn).to_radians().sin_cos();
                view.round((r * sin, -r * cos))
            };
            let mut lines = Vec::new();
            for i in 0..12 {
                let direction = f64::from(i) * 30.0;
                lines.push(vec![to(direction, 0.0), to(direction, 1.0)]);
                let text = match i {
                    0 => "N".to_string(),
                    3 => "E".to_string(),
                    6 => "S".to_string(),
                    9 => "W".to_string(),
                    _ => format!("{direction}°"),
                };
                let (x, y) = to(direction, 1.0 + 13.0 / view.radius());
                names.push(Name {
                    text: raw(text),
                    at: (x, y + 5.0),
                    kind: Part::Rim,
                });
            }
            let step = ring_step(view.radius());
            let mut distance = step;
            while distance < km(180.0) - step * 0.2 {
                let r = distance / km(180.0);
                let ring = rim().into_iter().map(|(x, y)| view.round((x * r, y * r)));
                lines.push(ring.collect());
                // Always to the right, whichever way the map is turned.
                let (x, y) = to(75.0 - view.turn, r);
                names.push(Name {
                    text: raw(format!("{distance} km")),
                    at: (x, y + 4.0),
                    kind: Part::Scale,
                });
                distance += step;
            }
            pen.add(Part::Scale, Some(1.0), &lines);
            pen.add(Part::Rim, Some(1.5), &[whole_rim()]);
        }
        Self {
            key: (*view, look.clone()),
            parts: pen.parts,
            names,
        }
    }
}

/// The night, and the line where the sun rises or sets now.
fn shade(pen: &mut Pen, sun: &Location) {
    let view = pen.view;
    if view.kind == Kind::GreatCircle {
        let midnight = other_side(sun);
        let at = |direction: f64| {
            let edge = beyond(&midnight, 90.0, direction);
            on_disc(&view.home, view.turn, &edge)
        };
        let mut edge = Vec::new();
        for i in 0..12 {
            let from = f64::from(i) * 30.0;
            bend(from, from + 30.0, STEP, &at, &mut edge);
        }
        let mut areas = vec![edge.into_iter().map(|p| view.round(p)).collect()];
        let line = areas.clone();
        // As with land: what is at the other side of the earth lies outside of its outline.
        if far(sun, &other_side(&view.home)) > 90.0 {
            areas.push(rim().into_iter().map(|p| view.round(p)).collect());
        }
        pen.add(Part::Night, None, &areas);
        pen.add(Part::Dusk, Some(1.5), &line);
        return;
    }
    let ring = night(sun);
    let copy = |shift: f64| -> Vec<Spot> {
        let points = ring.iter().map(|p| view.flat(p.0 + shift, p.1));
        points.collect()
    };
    let areas = [-360.0, 0.0, 360.0].map(copy);
    pen.add(Part::Night, None, &areas);
    let lines = areas.map(|a| a[1..a.len() - 1].to_vec());
    pen.add(Part::Dusk, Some(1.5), &lines);
}

/// The locator fields, such as JO, and the squares inside of them, such as JO40, when there is room for them.
fn fields(pen: &mut Pen, names: &mut Vec<Name>) {
    let small = pen.view.scale() >= SQUARES;
    if small {
        squares(pen, (2.0, 1.0), Part::Square, 36.0, Some(&mut *names));
    }
    // As long as there is no room for the names of the squares, those of the fields stay.
    let named = names.iter().all(|n| n.kind != Part::Square);
    let named = named.then_some(names);
    squares(pen, (20.0, 10.0), Part::Field, 22.0, named);
}

/// Squares of this size in degrees. They are named if there is so much room.
fn squares(
    pen: &mut Pen,
    (wide, high): Spot,
    kind: Part,
    room: f64,
    mut names: Option<&mut Vec<Name>>,
) {
    let view = pen.view;
    let (w, h) = view.size;
    let count = ((360.0 / wide) as i32, (180.0 / high) as i32);
    let mut name = |latitude: f64, longitude: f64, at: Spot| {
        let Some(names) = names.as_deref_mut() else {
            return;
        };
        let grid = place(latitude, longitude).grid();
        let text = &grid[..if wide > 10.0 { 2 } else { 4 }];
        names.push(Name {
            text: raw(text),
            at: (at.0, at.1 + 4.0),
            kind,
        });
    };
    let mut lines: Vec<Vec<Spot>> = Vec::new();
    if view.kind == Kind::World {
        let [left, top, right, bottom] = view.edges();
        let scale = view.scale();
        let first = ((view.middle.0 - (w / 2.0 - left) / scale) / wide).floor() as i32;
        let last = ((view.middle.0 + (right - w / 2.0) / scale) / wide).ceil() as i32;
        for i in first..=last {
            let (x, _) = view.flat(f64::from(i) * wide, 0.0);
            lines.push(vec![(x, top), (x, bottom)]);
        }
        for j in 0..=count.1 {
            let (_, y) = view.flat(0.0, f64::from(j) * high - 90.0);
            if (top..=bottom).contains(&y) {
                lines.push(vec![(left, y), (right, y)]);
            }
            let middle = y - high * scale / 2.0;
            if wide * scale < room || !(top..=bottom).contains(&middle) || j == count.1 {
                continue;
            }
            for i in first..last {
                let longitude = (f64::from(i) + 0.5) * wide;
                let (x, _) = view.flat(longitude, 0.0);
                name((f64::from(j) + 0.5) * high - 90.0, longitude, (x, middle));
            }
        }
        return pen.add(kind, Some(1.0), &lines);
    }
    for j in 0..count.1 {
        for i in 0..count.0 {
            let (south, west) = (f64::from(j) * high - 90.0, f64::from(i) * wide - 180.0);
            let middle = (south + high / 2.0, west + wide / 2.0);
            let (x, y) = view.spot(&place(middle.0, middle.1));
            // The largest squares reach far into the map although their middle is outside.
            let around = if wide > 10.0 { f64::MAX } else { 150.0 };
            if x < -around || y < -around || x > w + around || y > h + around {
                continue;
            }
            let mut side = |from: Spot, to: Spot| {
                let bent = bent(&[from, to], false, &view.home, view.turn);
                lines.push(bent.into_iter().map(|p| view.round(p)).collect());
            };
            side((west, south), (west, south + high));
            side((west, south), (west + wide, south));
            let size = |a: Location, b: Location| {
                let (a, b) = (view.spot(&a), view.spot(&b));
                (a.0 - b.0).hypot(a.1 - b.1)
            };
            let across = size(place(middle.0, west), place(middle.0, west + wide));
            let up = size(place(south, middle.1), place(south + high, middle.1));
            if across >= room
                && up >= room * 0.6
                && (0.0..=w).contains(&x)
                && (0.0..=h).contains(&y)
            {
                name(middle.0, middle.1, (x, y));
            }
        }
    }
    pen.add(kind, Some(1.0), &lines);
}

/// The picture for the great-circle map around this place.
pub fn round_picture(picture: &Picture, view: &View) -> Arc<RenderImage> {
    picture.around(&view.home, view.turn, ROUND)
}

#[cfg(test)]
mod tests {
    use super::super::view::LARGEST;
    use super::*;
    use image::Rgb;

    fn view(kind: Kind, latitude: f64, longitude: f64) -> View {
        View {
            kind,
            size: (800.0, 800.0),
            home: place(latitude, longitude),
            turn: 0.0,
            zoom: 1.0,
            middle: (0.0, 0.0),
        }
    }

    /// Whether a place is on land, as the picture is filled: inside of an odd number of outlines.
    fn is_land(shapes: &Shapes, spot: Spot) -> bool {
        let around = shapes.land.iter().filter(|o| o.points.len() > 2);
        around.filter(|o| art::is_inside(&o.points, spot)).count() % 2 == 1
    }

    #[test]
    fn land_is_land_on_both_maps() {
        let land = [
            (50.0, 9.0),
            (-25.0, 133.0),
            (-80.0, 0.0),
            (-89.0, 90.0),
            (67.0, -175.0),
            (40.0, -100.0),
        ];
        let sea = [(30.0, -30.0), (0.0, -140.0), (-50.0, 90.0), (89.0, 0.0)];
        // Two of them have land on the other side of the earth, and the last one is at a pole.
        for (latitude, longitude) in [(41.0, 29.0), (24.0, -50.0), (-40.0, 80.0), (90.0, 0.0)] {
            let view = view(Kind::GreatCircle, latitude, longitude);
            let shapes = Shapes::new(&view);
            assert!(shapes.fits(&view));
            let spot = |(a, b): Spot| on_disc(&view.home, 0.0, &place(a, b));
            for to in land {
                assert!(is_land(&shapes, spot(to)), "{to:?} from {latitude}");
            }
            for to in sea {
                assert!(!is_land(&shapes, spot(to)), "{to:?} from {latitude}");
            }
        }
        let world = view(Kind::World, 41.0, 29.0);
        let shapes = Shapes::new(&world);
        assert!(
            shapes.fits(&view(Kind::World, 0.0, 0.0)),
            "the station does not matter"
        );
        assert!(land.iter().all(|p| is_land(&shapes, (p.1, p.0))));
        assert!(!sea.iter().any(|p| is_land(&shapes, (p.1, p.0))));
    }

    fn look() -> Look {
        Look {
            origin: Point::default(),
            picture: false,
            fields: true,
            night: Some(29_700_720),
        }
    }

    #[test]
    fn names_the_fields_and_then_the_squares() {
        let names = |view: &View| -> Vec<(String, Spot)> {
            let ground = Ground::new(view, &look(), &Shapes::new(view));
            let named = |n: &&Name| matches!(n.kind, Part::Field | Part::Square);
            let names = ground.names.iter().filter(named);
            names
                .map(|n| (crate::words::t(n.text.clone()).to_string(), n.at))
                .collect()
        };
        for kind in [Kind::World, Kind::GreatCircle] {
            let whole = view(kind, 50.5, 9.0);
            let all = names(&whole);
            let field = all.iter().find(|n| n.0 == "JO").expect("the field");
            let (x, y) = whole.spot(&place(55.0, 10.0));
            assert!(
                (field.1.0 - x).abs() < 0.01 && (field.1.1 - 4.0 - y).abs() < 0.01,
                "{kind:?}: {field:?} at {x} {y}"
            );
            let window = View {
                size: (1600.0, 1600.0),
                ..whole
            };
            let large = window.zoom_to(LARGEST, window.spot(&window.home));
            if large.scale() >= SQUARES {
                let all = names(&large);
                assert!(all.iter().any(|n| n.0 == "JO40"), "{kind:?}: {all:?}");
                assert!(!all.iter().any(|n| n.0 == "JO"));
            }
        }
        assert_eq!(names(&view(Kind::World, 0.0, 0.0)).len(), 324);
    }

    #[test]
    fn rings_keep_their_distance() {
        assert_eq!(ring_step(300.0), 5000.0);
        assert_eq!(ring_step(3000.0), 500.0);
        assert_eq!(ring_step(10.0), 5000.0);
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        // The north is red, the east is green.
        let picture = RgbImage::from_fn(width, height, |x, y| {
            let part = |on: bool| if on { 200 } else { 0 };
            Rgb([part(y < height / 2), part(x >= width / 2), 40])
        });
        let mut file = Cursor::new(Vec::new());
        picture
            .write_to(&mut file, image::ImageFormat::Png)
            .unwrap();
        file.into_inner()
    }

    #[test]
    fn takes_only_pictures_of_the_whole_world() {
        assert!(Picture::of(&png(200, 100)).is_ok());
        let Err(wrong) = Picture::of(&png(100, 100)) else {
            panic!("this is no map")
        };
        assert!(wrong.contains("twice as wide as high"));
        assert!(Picture::of(b"no picture").is_err());
        assert!(Picture::read(File::new("/nowhere/map.png")).is_err());
    }

    #[test]
    fn bends_a_picture_around_the_station() {
        let picture = Picture::of(&png(400, 200)).unwrap();
        let view = view(Kind::GreatCircle, 41.0, 29.0);
        let side = 101;
        let image = picture.around(&view.home, 90.0, side);
        let bytes = image.as_bytes(0).unwrap();
        let at = |to: Location| {
            let (x, y) = on_disc(&view.home, 90.0, &to);
            let pixel = |v: f64| ((v + 1.0) / 2.0 * f64::from(side)) as usize;
            let start = (pixel(y) * side as usize + pixel(x)) * 4;
            <[u8; 4]>::try_from(&bytes[start..start + 4]).unwrap()
        };
        // Blue, green, red and how much of it is there.
        assert_eq!(at(place(50.0, 60.0)), [40, 200, 200, 255]);
        assert_eq!(at(place(45.0, -80.0)), [40, 0, 200, 255]);
        assert_eq!(at(place(-30.0, 130.0)), [40, 200, 0, 255]);
        assert_eq!(at(place(-20.0, -50.0)), [40, 0, 0, 255]);
        assert_eq!(&bytes[..4], [0; 4]);
    }
}
