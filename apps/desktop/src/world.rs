// SPDX-License-Identifier: MPL-2.0

//! What all maps of the world share: two ways to lay out the earth, the land, night and grey line, the sun and the
//! squares of grid locators.
//!
//! On the flat map one unit is one degree, with 180° west and the north pole at 0, 0. The map around a station has the
//! same size: the station is in the middle at 180, 90, and the edge, the opposite side of the earth, is 180 units away.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use gpui::{RenderImage, TextAlign, rgb};
use perfect_sdr_propagation::around::{Around, beyond};
use perfect_sdr_propagation::{Point, sun};

use crate::draw::{Brush, outline};
use crate::orbit;
use crate::theme::*;

type Spot = (f32, f32);
type Lines = Vec<Vec<Spot>>;

/// The option with the choices for [`Face`].
pub const FACE: &str = "Map view";
pub const FACES: [&str; 2] = ["Flat", "Around me"];
/// Radius of the map around a station.
pub const RADIUS: f32 = 180.0;
const MIDDLE: Spot = (180.0, 90.0);
/// The part of the flat map without the empty ends, and all of the round one, as x, y, width and height.
pub const FLAT: (f32, f32, f32, f32) = (0.0, 6.0, 360.0, 160.0);
pub const ROUND: (f32, f32, f32, f32) = (-4.0, -94.0, 368.0, 368.0);
/// km for a degree along the ground.
const DEGREE: f64 = 6371.0 * std::f64::consts::PI / 180.0;

/// How the earth is laid out.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Face {
    #[default]
    Flat,
    Around(Around),
}

impl Face {
    pub fn is_flat(&self) -> bool {
        *self == Face::Flat
    }

    /// The part of the map that is worth seeing, for [`crate::draw::section`].
    pub fn whole(&self) -> (f32, f32, f32, f32) {
        if self.is_flat() { FLAT } else { ROUND }
    }

    pub fn at(&self, place: Point) -> Spot {
        match self {
            Face::Flat => orbit::spot(place.0, place.1),
            Face::Around(map) => {
                let (x, y) = map.at(place);
                (MIDDLE.0 + x as f32 * RADIUS, MIDDLE.1 + y as f32 * RADIUS)
            }
        }
    }

    /// The place on the earth, unless this is beside the map.
    pub fn place(&self, (x, y): (f64, f64)) -> Option<Point> {
        match self {
            Face::Flat => {
                let longitude = (x - 180.0 + 180.0).rem_euclid(360.0) - 180.0;
                (0.0..=180.0).contains(&y).then_some((90.0 - y, longitude))
            }
            Face::Around(map) => {
                let unit = |v: f64, middle: f32| (v - f64::from(middle)) / f64::from(RADIUS);
                map.place((unit(x, MIDDLE.0), unit(y, MIDDLE.1)))
            }
        }
    }

    /// A line over the ground, cut where the map ends.
    pub fn line(&self, places: &[Point]) -> Lines {
        let spots = places.iter().map(|p| self.at(*p));
        if self.is_flat() {
            return orbit::cut(spots);
        }
        let mut parts: Lines = vec![Vec::new()];
        for spot in spots {
            let part = parts.last_mut().expect("at least one");
            // Past the opposite side it goes on at the other edge.
            let jumps = part
                .last()
                .is_some_and(|l| (l.0 - spot.0).hypot(l.1 - spot.1) > RADIUS);
            match jumps {
                true => parts.push(vec![spot]),
                false => part.push(spot),
            }
        }
        parts
    }

    /// Where the sun is lower than `height`, to be filled so that what is covered twice is left out.
    pub fn dark(&self, time: f64, height: f64) -> Lines {
        let Face::Around(map) = self else {
            return flat_dark(time, height);
        };
        let sun = sun::place(time);
        let middle = (-sun.0, sun.1 + 180.0);
        let radius = (90.0 + height) * DEGREE;
        let ring = (0..360).map(|i| self.at(beyond(middle, f64::from(i), radius)));
        let mut parts = vec![ring.collect()];
        // With the opposite side inside, everything but the ring is meant.
        if sun::height(map.opposite(), time) < height {
            parts.push(edge());
        }
        parts
    }
}

/// The edge of the map around a station.
fn edge() -> Vec<Spot> {
    (0..180)
        .map(|i| {
            let (sin, cos) = (i as f32 * std::f32::consts::PI / 90.0).sin_cos();
            (MIDDLE.0 + RADIUS * sin, MIDDLE.1 - RADIUS * cos)
        })
        .collect()
}

fn flat_dark(time: f64, height: f64) -> Lines {
    let rows = sun::dark(time, height);
    let parts = [-360.0, 0.0, 360.0].map(|shift| {
        let x = |longitude: f64| (longitude + 180.0 + shift).clamp(0.0, 360.0) as f32;
        let y = |latitude: f64| (90.0 - latitude) as f32;
        let west = rows.iter().map(|r| (x(r.1), y(r.0)));
        let east = rows.iter().rev().map(|r| (x(r.2), y(r.0)));
        west.chain(east).collect::<Vec<_>>()
    });
    let wide = |part: &Vec<Spot>| {
        let first = part.first().map_or(0.0, |p| p.0);
        part.iter().any(|p| (p.0 - first).abs() > 0.01)
    };
    parts.into_iter().filter(wide).collect()
}

/// A picture of the whole earth, twice as wide as high, with a degree of longitude as wide as one of latitude.
pub struct Picture {
    image: image::RgbImage,
    flat: Arc<RenderImage>,
    /// The same around a station, for the last one.
    round: RefCell<Option<(Around, Arc<RenderImage>)>>,
}

impl Picture {
    /// Width and height of what is kept. A map on a screen shows no more.
    const SIZE: (u32, u32) = (3600, 1800);

    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let image = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
        let (w, h) = (image.width(), image.height());
        if h < 90 || (f64::from(w) / f64::from(h) - 2.0).abs() > 0.02 {
            return Err(format!(
                "A map picture is twice as wide as high, this one has {w} x {h} points"
            ));
        }
        let image = match w > Self::SIZE.0 {
            true => image.resize_exact(Self::SIZE.0, Self::SIZE.1, image::imageops::Triangle),
            false => image,
        };
        let image = image.to_rgb8();
        Ok(Self {
            flat: crate::sstv::rendered(image.clone()),
            image,
            round: RefCell::default(),
        })
    }

    fn color(&self, (latitude, longitude): Point) -> [u8; 3] {
        let (w, h) = self.image.dimensions();
        let part = |v: f64, all: u32| ((v * f64::from(all)) as u32).min(all - 1);
        let x = part((longitude + 180.0).rem_euclid(360.0) / 360.0, w);
        self.image
            .get_pixel(x, part((90.0 - latitude) / 180.0, h))
            .0
    }

    fn around(&self, map: Around) -> Arc<RenderImage> {
        const SIDE: u32 = 1200;
        let mut kept = self.round.borrow_mut();
        if let Some((_, image)) = kept.as_ref().filter(|k| k.0 == map) {
            return image.clone();
        }
        let unit = |v: u32| (f64::from(v) + 0.5) / f64::from(SIDE) * 2.0 - 1.0;
        let mut image = image::RgbaImage::new(SIDE, SIDE);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            if let Some(place) = map.place((unit(x), unit(y))) {
                let [r, g, b] = self.color(place);
                // Blue first, as the window wants it.
                pixel.0 = [b, g, r, 255];
            }
        }
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(image)]));
        *kept = Some((map, image.clone()));
        image
    }
}

/// The land as it lies around a station.
fn round_land(map: Around) -> Rc<Lines> {
    thread_local! {
        static LAND: RefCell<Vec<(Around, Rc<Lines>)>> = const { RefCell::new(Vec::new()) };
    }
    LAND.with_borrow_mut(|kept| {
        if let Some((_, land)) = kept.iter().find(|k| k.0 == map) {
            return land.clone();
        }
        let face = Face::Around(map);
        let opposite = orbit::spot(map.opposite().0, map.opposite().1);
        let mut land: Lines = Vec::new();
        // What lies across the edge of the flat map is there twice, once at each side.
        let once = |r: &&Vec<Spot>| r.iter().map(|p| p.0).sum::<f32>() >= 0.0;
        for ring in outline().iter().filter(once).chain(antarctica()) {
            let place = |(x, y): Spot| (90.0 - f64::from(y), f64::from(x) - 180.0);
            land.push(dense(ring).map(|p| face.at(place(p))).collect());
            let shifts = [-360.0, 0.0, 360.0];
            if shifts
                .iter()
                .any(|s| is_inside(ring, (opposite.0 + s, opposite.1)))
            {
                land.push(edge());
            }
        }
        let land = Rc::new(land);
        if kept.len() > 3 {
            kept.remove(0);
        }
        kept.push((map, land.clone()));
        land
    })
}

/// The flat map ends above it, but here it lies around the pole like all other land.
fn antarctica() -> &'static [Vec<Spot>] {
    static LAND: OnceLock<Vec<Vec<Spot>>> = OnceLock::new();
    LAND.get_or_init(|| crate::draw::rings(include_str!("../assets/antarctica.txt")))
}

/// Points between the corners, so that a straight line of the flat map can bend.
fn dense(ring: &[Spot]) -> impl Iterator<Item = Spot> + '_ {
    ring.iter().enumerate().flat_map(|(i, &a)| {
        let b = ring[(i + 1) % ring.len()];
        let count = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) / 1.5)
            .ceil()
            .max(1.0) as usize;
        (0..count).map(move |n| {
            let part = n as f32 / count as f32;
            (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part)
        })
    })
}

fn is_inside(ring: &[Spot], (x, y): Spot) -> bool {
    let mut inside = false;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
    }
    inside
}

/// Sea and land, or the picture, with faint lines that help the eye.
pub fn ground(b: &mut Brush, face: &Face, picture: Option<&Picture>) {
    let faint = clear(hue().text_strong, 0x12);
    let thin = 1.0 / b.scale;
    match face {
        Face::Flat => {
            match picture {
                Some(p) => b.picture((0.0, 0.0), (360.0, 180.0), p.flat.clone()),
                None => b.land(theme().land, None),
            }
            for i in 1..6 {
                b.rect(i as f32 * 60.0, 0.0, thin, 180.0, faint);
                b.rect(0.0, i as f32 * 30.0, 360.0, thin, faint);
            }
        }
        Face::Around(map) => {
            let corner = (MIDDLE.0 - RADIUS, MIDDLE.1 - RADIUS);
            match picture {
                Some(p) => b.picture(corner, (2.0 * RADIUS, 2.0 * RADIUS), p.around(*map)),
                None => {
                    b.circle(MIDDLE, RADIUS, None, rgb(theme().sea));
                    b.kept_areas(&round_land(*map), rgb(theme().land));
                }
            }
            for i in 1..4 {
                b.circle(MIDDLE, RADIUS * i as f32 / 4.0, Some(1.0), faint);
            }
            for i in 0..6 {
                let (sin, cos) = (i as f32 * 30.0).to_radians().sin_cos();
                let (x, y) = (RADIUS * sin, RADIUS * cos);
                let ends = [(MIDDLE.0 - x, MIDDLE.1 + y), (MIDDLE.0 + x, MIDDLE.1 - y)];
                b.shape(&ends, Some(1.0), faint);
            }
            b.circle(MIDDLE, RADIUS, Some(1.0), rgb(hue().line));
        }
    }
}

/// The night, darker with every step of the twilight.
pub fn night(b: &mut Brush, face: &Face, time: f64) {
    for height in [0.0, -6.0, -12.0, -18.0] {
        b.areas(&face.dark(time, height), night_shade(0x2a));
    }
}

/// A light band from `above` to `below` the horizon, in degrees.
pub fn grey_line(b: &mut Brush, face: &Face, time: f64, (above, below): (f64, f64)) {
    if above + below <= 0.0 {
        return;
    }
    let mut parts = face.dark(time, above);
    parts.extend(face.dark(time, -below));
    // On a bright map only a color is lighter than the night.
    let light = match is_bright() {
        true => clear(0xf5b82e, 0x48),
        false => clear(hue().text_strong, 0x2c),
    };
    b.areas(&parts, light);
}

/// The place where the sun is straight above.
pub fn sun_mark(b: &mut Brush, face: &Face, time: f64) {
    let (x, y) = face.at(sun::place(time));
    let pixel = 1.0 / b.scale;
    let color = rgb(hue().text_strong);
    b.circle((x, y), 5.0 * pixel, None, color);
    for i in 0..8 {
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        let end = |r: f32| (x + r * pixel * sin, y + r * pixel * cos);
        b.shape(&[end(7.5), end(11.0)], Some(1.5), color);
    }
}

/// The fields of grid locators with their two letters, and the squares where there is room for them.
pub fn squares(b: &mut Brush, face: &Face) {
    let faint = clear(hue().text_dim, 0x50);
    let letter = |i: i32| char::from(b'A' + i as u8);
    let seen = b.seen();
    let is_seen = |(x, y): Spot| x > seen[0] && x < seen[2] && y > seen[1] && y < seen[3];
    let name = |b: &mut Brush, text: &str, at: Spot, size: f32| {
        let at = (at.0, at.1 + size * 0.4 / b.scale);
        b.text(text, at, size, TextAlign::Center, hue().text_dim, None);
    };
    if face.is_flat() {
        let thin = 1.0 / b.scale;
        for i in 0..=18 {
            b.rect(i as f32 * 20.0, 0.0, thin, 180.0, faint);
            b.rect(0.0, i as f32 * 10.0, 360.0, thin, faint);
        }
        // Squares of 2° by 1°.
        if b.scale > 22.0 {
            let range = |low: f32, high: f32, step: f32, most: i32| {
                (low / step).floor().max(0.0) as i32..((high / step).ceil() as i32).min(most)
            };
            for i in range(seen[0], seen[2], 2.0, 180) {
                b.rect(i as f32 * 2.0, 0.0, thin, 180.0, faint);
                for j in range(seen[1], seen[3], 1.0, 180) {
                    // Rows count from the south.
                    let up = 179 - j;
                    let text =
                        format!("{}{}{}{}", letter(i / 10), letter(up / 10), i % 10, up % 10);
                    name(b, &text, (i as f32 * 2.0 + 1.0, j as f32 + 0.5), 11.0);
                }
            }
            for j in range(seen[1], seen[3], 1.0, 180) {
                b.rect(0.0, j as f32, 360.0, thin, faint);
            }
            return;
        }
    } else {
        for i in 0..18 {
            let west = f64::from(i) * 20.0 - 180.0;
            let line: Vec<Point> = (-18..=18).map(|n| (f64::from(n) * 5.0, west)).collect();
            b.lines(&face.line(&line), 1.0, faint);
            let north = f64::from(i) * 10.0 - 90.0;
            let line: Vec<Point> = (0..=72)
                .map(|n| (north, f64::from(n) * 5.0 - 180.0))
                .collect();
            b.lines(&face.line(&line), 1.0, faint);
        }
    }
    if b.scale < 1.5 {
        return;
    }
    let size = (8.0 + b.scale).min(13.0);
    for i in 0..18 {
        for j in 0..18 {
            let middle = (f64::from(j) * 10.0 - 85.0, f64::from(i) * 20.0 - 170.0);
            let at = face.at(middle);
            // Near the poles and the edge they would lie over each other.
            let crowded = !face.is_flat() && (middle.0.abs() > 70.0 || far_out(at));
            if is_seen(at) && !crowded {
                name(b, &format!("{}{}", letter(i), letter(j)), at, size);
            }
        }
    }
}

fn far_out(at: Spot) -> bool {
    (at.0 - MIDDLE.0).hypot(at.1 - MIDDLE.1) > RADIUS * 0.8
}

/// A cross where a station is.
pub fn cross(b: &mut Brush, (x, y): Spot) {
    let arm = b.mark(3.0);
    let color = rgb(hue().text_strong);
    b.shape(&[(x - arm, y), (x + arm, y)], Some(2.0), color);
    b.shape(&[(x, y - arm), (x, y + arm)], Some(2.0), color);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISTANBUL: Point = (41.0, 29.0);
    /// 21 June 2026, 08:24 UTC, and 20 March 2026, 02:00 UTC.
    const TIMES: [f64; 2] = [1_782_030_240.0, 1_773_972_000.0];

    /// Covered an odd number of times.
    fn covers(parts: &Lines, at: Spot) -> bool {
        parts.iter().filter(|p| is_inside(p, at)).count() % 2 == 1
    }

    #[test]
    fn both_maps_find_a_place_again() {
        for face in [Face::Flat, Face::Around(Around::new(ISTANBUL))] {
            for place in [(52.0, 13.0), (-33.0, 151.0), (0.5, -120.0)] {
                let (x, y) = face.at(place);
                let back = face.place((x.into(), y.into())).unwrap();
                assert!(
                    perfect_sdr_propagation::distance(back, place) < 5.0,
                    "{back:?}"
                );
            }
        }
        let round = Face::Around(Around::new(ISTANBUL));
        assert_eq!(round.at(ISTANBUL), MIDDLE);
        assert_eq!(round.place((1.0, -80.0)), None);
    }

    #[test]
    fn it_is_dark_where_the_sun_is_down() {
        for face in [
            Face::Flat,
            Face::Around(Around::new(ISTANBUL)),
            Face::Around(Around::new((-35.0, 149.0))),
        ] {
            for (time, low) in TIMES.into_iter().flat_map(|t| [(t, 0.0), (t, -12.0)]) {
                let dark = face.dark(time, low);
                for latitude in (-85..=85).step_by(10) {
                    for longitude in (-175..180).step_by(15) {
                        let place = (f64::from(latitude), f64::from(longitude));
                        let height = sun::height(place, time);
                        // At the edge itself a pixel does not matter.
                        if (height - low).abs() > 2.0 {
                            let found = covers(&dark, face.at(place));
                            assert_eq!(found, height < low, "{face:?} {place:?} {height}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_land_is_where_it_belongs() {
        for home in [ISTANBUL, (-35.0, 149.0), (40.0, -100.0)] {
            let map = Around::new(home);
            let land = round_land(map);
            for (place, is_land) in [
                ((50.0, 10.0), true),
                ((60.0, 100.0), true),
                ((-25.0, 135.0), true),
                ((-10.0, -55.0), true),
                ((-80.0, 60.0), true),
                ((30.0, -40.0), false),
                ((0.0, -140.0), false),
                ((-40.0, 80.0), false),
            ] {
                let found = covers(&land, Face::Around(map).at(place));
                assert_eq!(found, is_land, "{home:?} {place:?}");
            }
        }
    }

    #[test]
    fn a_way_past_the_opposite_side_is_cut() {
        let face = Face::Around(Around::new(ISTANBUL));
        let way = perfect_sdr_propagation::around::beam(ISTANBUL, 90.0, 30_000.0);
        assert_eq!(face.line(&way).len(), 2);
        assert_eq!(face.line(&way[..40]).len(), 1);
    }

    #[test]
    fn a_picture_has_the_shape_of_a_map() {
        let png = |w, h| {
            let mut file = std::io::Cursor::new(Vec::new());
            // The north is white and the south black.
            let image = image::RgbImage::from_fn(w, h, |_, y| {
                image::Rgb([if y < h / 2 { 255 } else { 0 }; 3])
            });
            image.write_to(&mut file, image::ImageFormat::Png).unwrap();
            file.into_inner()
        };
        assert!(Picture::read(&png(300, 300)).is_err());
        assert!(Picture::read(b"nothing").is_err());
        let picture = Picture::read(&png(360, 180)).unwrap();
        assert_eq!(picture.color((40.0, 170.0)), [255; 3]);
        assert_eq!(picture.color((-40.0, -170.0)), [0; 3]);
        let round = picture.around(Around::new(ISTANBUL));
        assert!(Arc::ptr_eq(&round, &picture.around(Around::new(ISTANBUL))));
    }
}
