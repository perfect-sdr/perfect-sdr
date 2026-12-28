// SPDX-License-Identifier: MPL-2.0

//! What the forecast paints on the map of the Propagation screen: lines of the highest usable frequency, the frequency
//! that comes back from straight above, and how far a band reaches from the own station.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::TextAlign;
use perfect_sdr_propagation::forecast::{Grid, coverage, critical_grid, muf_grid};
use perfect_sdr_propagation::grid::Grid as Cloud;

use crate::draw::Brush;
use crate::solar_layers;
use crate::station::*;
use crate::theme::*;
use crate::world::{Face, RADIUS};

pub const MUF: &str = "Highest frequency";
pub const ABOVE: &str = "Frequency for nearby";
pub const COVERAGE: &str = "Coverage";
/// Switches for the map. All are off at first.
pub const LAYERS: [&str; 3] = [MUF, ABOVE, COVERAGE];

pub const HELP: &[(&str, &str)] = &[
    (
        MUF,
        "Lines with the highest frequency, in MHz, that still comes back to the ground over 3000 km (its name is MUF). Read it in the middle of the way to the other station. An own estimate of this app. Measured values are at prop.kc2g.com, see Web pages.",
    ),
    (
        ABOVE,
        "Lines with the highest frequency, in MHz, that comes back from straight above (its name is foF2). Below it, stations in your own country can be heard without a gap.",
    ),
    (
        COVERAGE,
        "How likely a contact is from your place on the chosen band, with the power, antenna and mode of the forecast. The stronger the color, the better the chance. An own estimate of this app.",
    ),
];

/// Seconds that a picture stays good.
const LASTS: f64 = 600.0;
/// Lines are drawn for these, in MHz.
const LEVELS: [f64; 11] = [
    4.0, 5.0, 7.0, 10.0, 14.0, 18.0, 21.0, 24.0, 28.0, 35.0, 50.0,
];
/// Degrees between two values of the coverage. In between it is a straight line.
const FINE: f64 = 1.0;

type Spots = Vec<Vec<(f32, f32)>>;

/// What is ready to be painted.
#[derive(Default)]
struct Picture {
    /// The chance of a contact everywhere, 0 to 1.
    ground: Option<Rc<Cloud>>,
    lines: Vec<Contour>,
}

struct Contour {
    mhz: f64,
    parts: Spots,
    /// Where its number stands.
    names: Vec<(f32, f32)>,
}

type Key = (u64, bool, String);

/// The picture that was made last.
#[derive(Default)]
pub struct Cache(RefCell<Option<(Key, Rc<Picture>)>>);

/// The lines of a grid on this map.
fn contours(grid: &Grid, face: &Face) -> Vec<Contour> {
    let mut lines = Vec::new();
    for mhz in LEVELS {
        let cut = grid.contour(mhz).into_iter().map(|l| l.map(|p| face.at(p)));
        // What jumps from one edge of the map to the other is no line.
        let parts: Spots = cut
            .filter(|[a, b]| (a.0 - b.0).hypot(a.1 - b.1) < RADIUS / 3.0)
            .map(Vec::from)
            .collect();
        let mut names: Vec<(f32, f32)> = Vec::new();
        for spot in parts.iter().map(|p| p[0]) {
            let is_free = |n: &(f32, f32)| (n.0 - spot.0).hypot(n.1 - spot.1) > 75.0;
            if names.iter().all(is_free) {
                names.push(spot);
            }
        }
        if !parts.is_empty() {
            lines.push(Contour { mhz, parts, names });
        }
    }
    lines
}

/// The same grid with values between those that were worked out, for a soft picture.
fn cloud_of(grid: &Grid, time: f64) -> Cloud {
    let columns = (360.0 / FINE) as usize;
    let rows = (180.0 / FINE) as usize + 1;
    let value = |row: f64, column: f64| {
        let (r, c) = (row.floor() as usize, column.floor() as usize);
        let at = |r: usize, c: usize| {
            let row = &grid.rows[r.min(grid.rows.len() - 1)];
            row[c.min(row.len() - 1)]
        };
        let (down, right) = (row.fract(), column.fract());
        let upper = at(r, c) * (1.0 - right) + at(r, c + 1) * right;
        let lower = at(r + 1, c) * (1.0 - right) + at(r + 1, c + 1) * right;
        (upper * (1.0 - down) + lower * down) as f32
    };
    let values = (0..rows).flat_map(|j| {
        // The first row of a cloud is the south pole, that of the forecast the north pole.
        let row = (180.0 - j as f64 * FINE) / grid.step;
        (0..columns).map(move |i| value(row, i as f64 * FINE / grid.step))
    });
    Cloud {
        time,
        south: -90.0,
        west: -180.0,
        step: (FINE, FINE),
        columns,
        values: values.collect(),
    }
}

impl Station {
    fn forecast_picture(&self, face: &Face) -> Rc<Picture> {
        let shown = LAYERS.map(|l| self.is_on(l));
        if shown == [false; 3] {
            return Rc::default();
        }
        let (time, setup, home) = (self.map_time(), self.forecast_setup(), self.home_point());
        let slot = (time / LASTS) as u64;
        let band = self.map_band();
        let key = (
            slot,
            face.is_flat(),
            format!("{shown:?} {setup:?} {home:?} {band}"),
        );
        if let Some((_, picture)) = self.air.layers.0.borrow().as_ref().filter(|k| k.0 == key) {
            return picture.clone();
        }
        let time = slot as f64 * LASTS;
        let mut picture = Picture::default();
        if let Some(home) = home.filter(|_| shown[2]) {
            let grid = coverage(home, band, time, &setup);
            picture.ground = Some(Rc::new(cloud_of(&grid, time)));
        }
        if shown[0] {
            let grid = muf_grid(time, setup.spots, setup.kp);
            picture.lines.extend(contours(&grid, face));
        }
        if shown[1] {
            let grid = critical_grid(time, setup.spots, setup.kp);
            picture.lines.extend(contours(&grid, face));
        }
        let picture = Rc::new(picture);
        *self.air.layers.0.borrow_mut() = Some((key, picture.clone()));
        picture
    }

    /// How many lines and grounds there are to paint.
    #[cfg(test)]
    pub fn has_layers(&self, face: &Face) -> usize {
        let picture = self.forecast_picture(face);
        let ground = picture.ground.as_ref().filter(|g| g.most() > 0.0);
        picture.lines.len() + usize::from(ground.is_some())
    }

    /// What paints the chosen layers. Call it for the ground, before anything else is drawn on it.
    pub fn forecast_layers(&self, face: &Face) -> impl Fn(&mut Brush) + 'static + use<> {
        let (picture, face) = (self.forecast_picture(face), *face);
        move |b: &mut Brush| {
            if let Some(ground) = &picture.ground {
                solar_layers::cloud(b, &face, ground, hue().accent, |chance| chance);
            }
            for line in &picture.lines {
                b.lines(&line.parts, 1.2, clear(hue().text_strong, 0x90));
                for at in &line.names {
                    b.text(
                        &format!("{:.0}", line.mhz),
                        (at.0, at.1 + b.mark(1.7)),
                        b.letters(),
                        TextAlign::Center,
                        hue().text_strong,
                        Some(theme().sea),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use perfect_sdr_propagation::around::Around;

    use super::*;

    #[test]
    fn stays_on_the_map() {
        let time = 1_798_070_400.0;
        let grid = muf_grid(time, 80.0, None);
        for face in [Face::Flat, Face::Around(Around::new((41.0, 29.0)))] {
            let lines = contours(&grid, &face);
            assert!(lines.len() > 3);
            assert!(lines.iter().all(|l| !l.names.is_empty()));
            let all = lines.iter().flat_map(|l| &l.parts);
            for (x, y) in all.flatten() {
                assert!((-1.0..=361.0).contains(x), "{x}");
                assert!((-91.0..=271.0).contains(y), "{y}");
            }
        }
    }

    #[test]
    fn the_soft_picture_has_the_same_values() {
        let grid = Grid::fill(5.0, |(latitude, longitude)| latitude + longitude / 10.0);
        let cloud = cloud_of(&grid, 0.0);
        for (latitude, longitude) in [(90.0, -180.0), (40.0, 30.0), (-90.0, 170.0), (12.0, 33.0)] {
            let expected = (latitude + longitude / 10.0) as f32;
            assert!((cloud.at((latitude, longitude)) - expected).abs() < 0.01);
        }
    }
}
