// SPDX-License-Identifier: MPL-2.0

//! The spots on a map of the world: a dot for each station in the color of what it is worth, night and day, and the way to
//! the chosen one.

use std::collections::HashSet;

use gpui::{Context, Div, Stateful, TextAlign, px, rgb};
use perfect_sdr_cluster::Spot;

use super::mhz;
use crate::draw::Brush;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;
use crate::world::{self, Face};

/// So many stations have a dot, the first ones of the list.
const DOTS: usize = 500;
/// So many of them have their callsign beside it. More would lie over each other.
const NAMED: usize = 40;

type Place = (f64, f64);

/// The shortest way over the ground.
fn way(from: Place, to: Place) -> Vec<Place> {
    const STEPS: usize = 48;
    let point = |(latitude, longitude): Place| {
        let (latitude, longitude) = (latitude.to_radians(), longitude.to_radians());
        let flat = latitude.cos();
        [
            flat * longitude.cos(),
            flat * longitude.sin(),
            latitude.sin(),
        ]
    };
    let (a, b) = (point(from), point(to));
    let angle = (0..3).map(|i| a[i] * b[i]).sum::<f64>().clamp(-1.0, 1.0);
    let angle = angle.acos();
    // Beside each other it is a point, and to the other side of the earth every way is the shortest.
    if !(1e-6..std::f64::consts::PI - 1e-6).contains(&angle) {
        return vec![from, to];
    }
    let at = |i: usize| {
        let part = i as f64 / STEPS as f64;
        let (p, q) = (((1.0 - part) * angle).sin(), (part * angle).sin());
        let [x, y, z] = [0, 1, 2].map(|i| (p * a[i] + q * b[i]) / angle.sin());
        let latitude = z.atan2(x.hypot(y)).to_degrees();
        (latitude, y.atan2(x).to_degrees())
    };
    (0..=STEPS).map(at).collect()
}

impl Station {
    /// Where the stations of the list are, each one once. Those of whom nobody knows where they are have no dot.
    pub fn spots_on_map(&self) -> Vec<(Place, Spot, u32)> {
        let rows = self.spot_rows();
        let mut seen = HashSet::new();
        let all = rows.iter().filter(|r| seen.insert(&r.spot.call));
        all.filter_map(|r| {
            let (place, _) = self.spot_place(&r.spot)?;
            Some((place, r.spot.clone(), r.worked.color()))
        })
        .take(DOTS)
        .collect()
    }

    pub fn world_of_spots(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let face = Face::Flat;
        let all = self.spots_on_map();
        let calls = all.iter().map(|s| (s.1.call.clone(), s.1.frequency));
        self.cluster.list.on_map = calls.collect();
        let places = all.iter().map(|s| face.at(s.0));
        let marks: Vec<_> = places.enumerate().collect();
        let chosen = self.chosen_spot().cloned();
        let chosen = chosen.and_then(|s| Some((self.spot_place(&s)?.0, s)));
        let home = self.sky.home().map(|h| (h.latitude, h.longitude));
        let line = home
            .zip(chosen.as_ref())
            .map(|(home, (place, _))| face.line(&way(home, *place)));
        let chosen = chosen.map(|(place, spot)| (face.at(place), spot.call));
        let home = home.map(|h| face.at(h));
        // Many are in the middle of the same country. One name is enough there.
        let mut taken = HashSet::new();
        let named = all.iter().zip(&marks).filter(|(_, (_, at))| {
            let near = |v: f32| (v / 4.0).round() as i32;
            taken.insert((near(at.0), near(at.1)))
        });
        let names: Vec<_> = named
            .take(NAMED)
            .map(|((_, spot, _), (_, at))| (*at, spot.call.clone()))
            .collect();
        let dots: Vec<_> = marks.iter().zip(&all).map(|(m, s)| (m.1, s.2)).collect();
        let time = now();
        let paint = move |b: &mut Brush| {
            world::ground(b, &face, None);
            world::night(b, &face, time);
            let pixel = 1.0 / b.scale;
            if let Some(line) = &line {
                b.lines(line, 2.0, rgb(hue().text_strong));
            }
            // The first ones of the list lie above the others.
            for (at, color) in dots.iter().rev() {
                b.circle(*at, 5.0 * pixel, None, rgb(theme().sea));
                b.circle(*at, 4.0 * pixel, None, rgb(*color));
            }
            let mut name = |at: (f32, f32), text: &str, size: f32| {
                let at = (at.0 + 8.0 * pixel, at.1 + 4.0 * pixel);
                let color = hue().text_strong;
                b.text(text, at, size, TextAlign::Left, color, Some(theme().sea));
            };
            for (at, call) in &names {
                if chosen.as_ref().is_none_or(|c| c.1 != *call) {
                    name(*at, call, 11.0);
                }
            }
            if let Some((at, call)) = &chosen {
                name(*at, call, 15.0);
                b.circle(*at, 7.0 * pixel, Some(2.0), rgb(hue().text_strong));
            }
            if let Some(home) = home {
                b.circle(home, 5.0 * pixel, None, rgb(hue().text_strong));
            }
        };
        let middle = home.map_or(190.0, |h| h.0);
        let choose = |s: &mut Self, i: usize| {
            let spot = s.cluster.list.on_map.get(i).cloned();
            s.cluster.list.chosen = spot.or(s.cluster.list.chosen.take());
        };
        self.globe_view(((middle, 78.0), 300.0), marks, choose, paint, cx)
    }

    /// What stands below the map: the chosen station, or what can be done there.
    pub fn spot_on_world(&self, cx: &mut Context<Self>) -> Option<Div> {
        let Some(spot) = self.chosen_spot().cloned() else {
            let empty = self.cluster.list.on_map.is_empty();
            let words = match empty {
                true => self.why_no_spots(),
                false => "Press a dot to see who it is.",
            };
            return Some(row().flex_none().child(dim(words)));
        };
        let about = format!("{} MHz {}", mhz(spot.frequency), spot.mode);
        let words = column()
            .flex_1()
            .min_w_0()
            .child(bold(raw(format!("{}, {about}", spot.call))))
            .child(dim(raw(self.chosen_words(&spot))));
        let listen = button("listen on map", "Listen there", false)
            .flex_none()
            .on_click(Self::act(cx, move |s| s.hear_spot(&spot)));
        Some(
            row()
                .flex_none()
                .gap(px(tight(10.0)))
                .child(words)
                .child(listen),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_goes_over_the_north() {
        let all = way((50.0, 10.0), (36.0, 140.0));
        assert_eq!(all.len(), 49);
        let (first, last) = (all[0], all[48]);
        assert!((first.0 - 50.0).abs() < 1e-6 && (last.1 - 140.0).abs() < 1e-6);
        assert!(all.iter().any(|p| p.0 > 60.0));
        assert_eq!(way((1.0, 1.0), (1.0, 1.0)).len(), 2);
    }
}
