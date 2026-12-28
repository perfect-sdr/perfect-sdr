// SPDX-License-Identifier: MPL-2.0

//! What the forecast paints on the map of the Propagation screen: lines of the highest usable frequency, the frequency
//! that comes back from straight above, and how far a band reaches from the own station.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::TextAlign;
use perfect_sdr_propagation::forecast::{Grid, coverage, critical_grid, muf_grid};

use crate::draw::Brush;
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
/// From each of these chances on the color gets stronger.
const CHANCES: [f64; 5] = [0.1, 0.25, 0.4, 0.55, 0.7];

type Spots = Vec<Vec<(f32, f32)>>;

/// What is ready to be painted.
#[derive(Default)]
struct Picture {
    /// For each chance the ground where it is reached.
    grounds: Vec<Rc<Spots>>,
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

/// The ground on which a grid reaches a value.
fn grounds(grid: &Grid, face: &Face, value: f64) -> Spots {
    let mut parts = Vec::new();
    let half = 0.5;
    for (j, row) in grid.rows.iter().enumerate() {
        let mut i = 0;
        // The last column is the first one again.
        while i + 1 < row.len() {
            if row[i] < value {
                i += 1;
                continue;
            }
            // On the round map a long strip would be bent.
            let most = if face.is_flat() { row.len() - 1 } else { i + 1 };
            let end = (i..most).find(|n| row[*n] < value).unwrap_or(most);
            let (top, low) = (j as f64 - half, j as f64 + half);
            let rows = (grid.rows.len() - 1) as f64;
            let (top, low) = (top.max(0.0), low.min(rows));
            // Cells begin at their value, so that nothing goes over the edge of the map.
            let corners = [(top, i), (top, end), (low, end), (low, i)];
            let corners: Vec<_> = corners
                .iter()
                .map(|(r, c)| {
                    let mut place = grid.place(*r, *c as f64);
                    if face.is_flat() && *c == row.len() - 1 {
                        // The east edge must not become the west edge.
                        place.1 = 179.999;
                    }
                    face.at(place)
                })
                .collect();
            let first = corners[0];
            let whole = |c: &(f32, f32)| (c.0 - first.0).hypot(c.1 - first.1) < RADIUS / 2.0;
            if face.is_flat() || corners.iter().all(whole) {
                parts.push(corners);
            }
            i = end;
        }
    }
    parts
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
            picture.grounds = CHANCES
                .iter()
                .map(|c| Rc::new(grounds(&grid, face, *c)))
                .collect();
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
        let grounds = picture.grounds.iter().filter(|g| !g.is_empty());
        picture.lines.len() + grounds.count()
    }

    /// What paints the chosen layers. Call it for the ground, before anything else is drawn on it.
    pub fn forecast_layers(&self, face: &Face) -> impl Fn(&mut Brush) + 'static + use<> {
        let picture = self.forecast_picture(face);
        move |b: &mut Brush| {
            for ground in &picture.grounds {
                b.areas(ground, clear(hue().accent, 0x24));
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
            let ground = grounds(&grid, &face, 14.0);
            assert!(!ground.is_empty());
            let all = lines.iter().flat_map(|l| &l.parts).chain(&ground);
            for (x, y) in all.flatten() {
                assert!((-1.0..=361.0).contains(x), "{x}");
                assert!((-91.0..=271.0).contains(y), "{y}");
            }
        }
        // Everything is reached: then the whole flat map is covered.
        let ground = grounds(&grid, &Face::Flat, 0.0);
        assert_eq!(ground.len(), grid.rows.len());
    }
}
