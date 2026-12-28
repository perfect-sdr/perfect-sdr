// SPDX-License-Identifier: MPL-2.0

//! The spots on a map of the world: a dot for each station in the color of what it is worth, night and day, and the way to
//! the chosen one.

use std::collections::HashSet;

use gpui::{Context, Div, Stateful, TextAlign, px, rgb};
use perfect_sdr_cluster::Spot;
use perfect_sdr_propagation::way;

use super::mhz;
use crate::draw::Brush;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// So many stations have a dot, the first ones of the list.
const DOTS: usize = 500;
/// So many of them have their callsign beside it. More would lie over each other.
const NAMED: usize = 40;

type Place = (f64, f64);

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
        self.lay_globe();
        let scene = self.scene();
        let face = scene.face;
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
        let paint = move |b: &mut Brush| {
            scene.ground(b);
            scene.sky(b);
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
        let usual = match face.is_flat() {
            true => ((home.map_or(190.0, |h| h.0), 78.0), 300.0),
            false => {
                let (x, y, w, h) = face.whole();
                ((x + w / 2.0, y + h / 2.0), w)
            }
        };
        let choose = |s: &mut Self, i: usize| {
            let spot = s.cluster.list.on_map.get(i).cloned();
            s.cluster.list.chosen = spot.or(s.cluster.list.chosen.take());
        };
        self.globe_view(usual, marks, choose, paint, cx)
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
