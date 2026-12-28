// SPDX-License-Identifier: MPL-2.0

//! Aurora and weakened shortwave as clouds over a map of the world, flat or around a station.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::RenderImage;
use perfect_sdr_propagation::grid::Grid;

use crate::draw::Brush;
use crate::station::*;
use crate::theme::*;
use crate::world::{Face, RADIUS};

/// The switches.
pub const AURORA: &str = "Aurora";
pub const ABSORPTION: &str = "Absorption";

/// How strong a cloud is at most, so that the map stays visible.
const MOST: f32 = 150.0;

/// What the map of now shows besides the bands. It can be moved into the function that draws.
#[derive(Clone, Default)]
pub struct Layers {
    aurora: Option<Rc<Grid>>,
    absorption: Option<Rc<Grid>>,
}

impl Layers {
    pub fn paint(&self, b: &mut Brush, face: &Face) {
        if let Some(grid) = &self.absorption {
            absorption(b, face, grid);
        }
        if let Some(grid) = &self.aurora {
            aurora(b, face, grid);
        }
    }
}

impl Station {
    /// The layers that are switched on and known.
    pub fn solar_layers(&self) -> Layers {
        let (time, p) = (now(), &self.propagation);
        // Nobody knows them for another time.
        let shown = |name| self.is_on(name) && !self.is_other_time();
        let on = |name, grid: Option<Rc<Grid>>| grid.filter(|_| shown(name));
        Layers {
            aurora: on(AURORA, p.aurora(time)),
            absorption: on(ABSORPTION, p.absorption(time)),
        }
    }
}

/// Where there is aurora now. A few percent are measured everywhere and mean nothing.
pub fn aurora(b: &mut Brush, face: &Face, grid: &Rc<Grid>) {
    cloud(b, face, grid, hue().accent, |percent| {
        (percent - 4.0) / 46.0
    });
}

/// Where flares and storms weaken shortwave, up to how many MHz.
pub fn absorption(b: &mut Brush, face: &Face, grid: &Rc<Grid>) {
    cloud(b, face, grid, hue().text_strong, |mhz| mhz / 25.0);
}

struct Kept {
    grid: Rc<Grid>,
    face: Face,
    color: u32,
    image: Arc<RenderImage>,
}

/// Pictures of the last clouds, because each has more than a hundred thousand points.
pub fn cloud(b: &mut Brush, face: &Face, grid: &Rc<Grid>, color: u32, strength: fn(f32) -> f32) {
    thread_local! {
        static KEPT: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
    }
    if grid.values.is_empty() {
        return;
    }
    let known = KEPT.with_borrow(|kept| {
        let same = |k: &&Kept| Rc::ptr_eq(&k.grid, grid) && k.face == *face && k.color == color;
        kept.iter().find(same).map(|k| k.image.clone())
    });
    let image = known.unwrap_or_else(|| {
        let picture = drawn(face, grid, color, strength);
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(picture)]));
        let new = Kept {
            grid: grid.clone(),
            face: *face,
            color,
            image: image.clone(),
        };
        // Three clouds on each of two maps.
        let old = KEPT.with_borrow_mut(|kept| {
            kept.push(new);
            (kept.len() > 6).then(|| kept.remove(0))
        });
        if let Some(old) = old {
            b.forget(old.image);
        }
        image
    });
    let (from, size) = match face {
        Face::Flat => ((0.0, 0.0), (360.0, 180.0)),
        Face::Around(_) => (
            (180.0 - RADIUS, 90.0 - RADIUS),
            (2.0 * RADIUS, 2.0 * RADIUS),
        ),
    };
    b.picture(from, size, image);
}

/// One color everywhere, more or less of it.
fn drawn(face: &Face, grid: &Grid, color: u32, strength: fn(f32) -> f32) -> image::RgbaImage {
    // As many units as `cloud` covers, each two points wide.
    let (left, top, wide, high) = match face {
        Face::Flat => (0.0, 0.0, 720, 360),
        Face::Around(_) => (
            180.0 - f64::from(RADIUS),
            90.0 - f64::from(RADIUS),
            720,
            720,
        ),
    };
    let [_, red, green, blue] = color.to_be_bytes();
    image::RgbaImage::from_fn(wide, high, |x, y| {
        let unit = |v: u32| (f64::from(v) + 0.5) / 2.0;
        let opacity = face
            .place((left + unit(x), top + unit(y)))
            .map_or(0.0, |place| strength(grid.at(place)).clamp(0.0, 1.0));
        // Blue first, as the window wants it.
        image::Rgba([blue, green, red, (opacity * MOST) as u8])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use perfect_sdr_propagation::around::Around;

    #[test]
    fn a_cloud_is_where_it_was_measured() {
        // Only the row at 60° north, from 0° to 90° east.
        let mut grid = Grid {
            time: 0.0,
            south: -90.0,
            west: 0.0,
            step: (1.0, 1.0),
            columns: 360,
            values: vec![0.0; 360 * 181],
        };
        for latitude in 145..=155 {
            for longitude in 0..=90 {
                grid.values[latitude * 360 + longitude] = 100.0;
            }
        }
        for face in [Face::Flat, Face::Around(Around::new((41.0, 29.0)))] {
            let image = drawn(&face, &grid, 0x112233, |v| v / 100.0);
            let top = if face.is_flat() { 0.0 } else { 90.0 };
            let at = |place| {
                let (x, y) = face.at(place);
                image
                    .get_pixel((x * 2.0) as u32, ((y + top) * 2.0) as u32)
                    .0
            };
            assert_eq!(at((60.0, 45.0)), [0x33, 0x22, 0x11, MOST as u8], "{face:?}");
            for beside in [(30.0, 45.0), (60.0, -20.0), (-60.0, 45.0)] {
                assert_eq!(at(beside)[3], 0, "{face:?} {beside:?}");
            }
        }
    }
}
