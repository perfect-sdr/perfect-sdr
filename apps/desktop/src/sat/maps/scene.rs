// SPDX-License-Identifier: MPL-2.0

//! What is on a map of the satellites. Every map of them draws the same, whatever size it has: that on the screen, that in
//! a window of its own, that on a phone, and that of one more satellite.

use gpui::{Div, TextAlign, div, px, rgb, rgba};
use perfect_sdr_orbit::{Location, View};

use super::{ANGLES, BODIES, FAR, LABELS, PICTURE, POSITION, RELIEF, Ways};
use crate::draw::Brush;
use crate::orbit::{self, MOON, SATELLITES, SUN};
use crate::sat::together;
use crate::satellites::{grid, home};
use crate::station::Station;
use crate::theme::*;
use crate::words::{prelude::*, raw};

/// How much of the map lies under the night. On a computer the land is still seen well below it.
const NIGHT: u32 = 0x0000006b;
const NIGHT_ON_DESK: u32 = 0x00000050;

/// A satellite with its track.
struct Plot {
    name: &'static str,
    about: Option<String>,
    color: u32,
    dot: Option<(f32, f32)>,
    foot: Option<Vec<Vec<(f32, f32)>>>,
    ways: Ways,
}

/// Everything on one map at one time.
pub struct Scene {
    /// The one the map is about comes first.
    plots: Vec<Plot>,
    /// The others are only points.
    points: Vec<(&'static str, (f32, f32))>,
    /// Sun and moon.
    bodies: Vec<(bool, (f32, f32))>,
    night: Option<Vec<(f32, f32)>>,
    home: Option<Location>,
    stations: Vec<(String, (f32, f32))>,
    names: bool,
    relief: bool,
    /// Letters and points grow with a window that is read from far away.
    pub large: f32,
}

fn apart(a: u32, b: u32) -> bool {
    let part = |c: u32, shift: u32| (c >> shift & 0xff) as i32;
    let by = [16, 8, 0].map(|s| (part(a, s) - part(b, s)).abs());
    by.iter().sum::<i32>() > 90
}

/// Colors of the theme that are easy to tell from the first and from each other.
pub fn colors(first: u32, count: usize) -> Vec<u32> {
    let theme = theme();
    let more = [
        theme.color.rare,
        theme.color.selected,
        theme.color.text_dim,
        theme.color.accent,
        theme.color.wanted,
    ];
    let mut found = vec![first];
    for color in theme.radios.iter().copied().chain(more) {
        if found.iter().all(|f| apart(*f, color)) {
            found.push(color);
        }
    }
    // A theme with few colors has to repeat them, paler.
    for i in 0..count {
        if found.len() > count {
            break;
        }
        let paler = crate::themes::mix(found[i], theme.color.text_strong, 0.5);
        found.push(paler);
    }
    found.truncate(count);
    found
}

/// The sun as a point with rays, the moon as a sickle.
pub fn body(b: &mut Brush, sun: bool, (x, y): (f32, f32), size: f32) {
    let color = hue().text_strong;
    if sun {
        b.circle((x, y), size * 0.55, None, rgb(color));
        for i in 0..8 {
            let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            let ray = [
                (x + cos * size * 0.8, y + sin * size * 0.8),
                (x + cos * size * 1.2, y + sin * size * 1.2),
            ];
            b.shape(&ray, Some(1.3), rgb(color));
        }
        return;
    }
    let edge = |i: i32, wide: f32| {
        let (sin, cos) = (f32::from(i as i16) * 0.1571).sin_cos();
        (x + sin * size * wide, y - cos * size)
    };
    let outer = (0..=20).map(|i| edge(i, 1.0));
    let inner = (0..=20).rev().map(|i| edge(i, 0.35));
    let sickle: Vec<_> = outer.chain(inner).collect();
    b.shape(&sickle, None, rgb(color));
}

impl Station {
    /// What a map shows at a time: these satellites with their tracks, the first one in this color.
    pub fn sat_scene(&self, plotted: &[usize], time: f64, color: u32) -> Scene {
        let spot = |i: usize| {
            let p = self.sky.at(i, time)?;
            Some(orbit::spot(p.latitude, p.longitude))
        };
        let footprint = self.is_on("Footprint");
        let colors = colors(color, plotted.len());
        let plots = plotted.iter().zip(colors).map(|(i, color)| Plot {
            name: SATELLITES[*i].name,
            about: self.map_label(*i, time),
            color,
            dot: spot(*i),
            foot: self
                .sky
                .at(*i, time)
                .filter(|_| footprint)
                .map(|p| orbit::footprint(&p)),
            ways: self.sat_ways(*i, time),
        });
        let plots: Vec<Plot> = plots.collect();
        let body = |i: usize| [SUN, MOON].contains(&SATELLITES[i].number);
        let points = self
            .satellites_wanted()
            .into_iter()
            .chain([self.tracked])
            .filter(|i| !plotted.contains(i) && !body(*i));
        let mut points: Vec<usize> = points.collect();
        points.dedup();
        let bodies = match self.is_on(BODIES) {
            true => vec![(true, SUN), (false, MOON)],
            false => Vec::new(),
        };
        let bodies = bodies.into_iter().filter_map(|(sun, number)| {
            let i = SATELLITES.iter().position(|s| s.number == number)?;
            (!plotted.contains(&i)).then_some((sun, spot(i)?))
        });
        let stations = match self.is_on(together::SHOWN) {
            true => self.stations_ticked(),
            false => Vec::new(),
        };
        Scene {
            plots,
            points: points
                .into_iter()
                .filter_map(|i| Some((SATELLITES[i].name, spot(i)?)))
                .collect(),
            bodies: bodies.collect(),
            night: self.is_on("Night").then(|| orbit::night(time)),
            home: self.sky.home(),
            stations: stations
                .into_iter()
                .filter_map(|s| {
                    let place = s.location()?;
                    Some((s.name, orbit::spot(place.latitude, place.longitude)))
                })
                .collect(),
            names: self.is_on("Names"),
            relief: self.option(PICTURE) == RELIEF,
            large: 1.0,
        }
    }

    /// What stands below the name of a satellite on the map.
    fn map_label(&self, satellite: usize, time: f64) -> Option<String> {
        let (at, view) = (
            self.sky.at(satellite, time)?,
            self.sky.view(satellite, time),
        );
        let far = |v: View| {
            format!(
                "{}, {} high",
                self.sat_far(v.distance),
                self.sat_far(at.height)
            )
        };
        let text = match self.option(LABELS) {
            ANGLES => {
                let v = view?;
                format!("Az {:.0}°, el {:.0}°", v.azimuth, v.elevation)
            }
            FAR => view.map_or_else(|| format!("{} high", self.sat_far(at.height)), far),
            POSITION => place_words(at.latitude, at.longitude),
            _ => return None,
        };
        Some(text.replace('-', "\u{2212}"))
    }

    /// Sun and moon for a sky plot of 180 units, if they are up.
    pub fn sky_bodies(&self, time: f64) -> Vec<(bool, (f32, f32))> {
        if !self.is_on(BODIES) || SATELLITES[self.tracked].is_body() {
            return Vec::new();
        }
        let seen = |(sun, number)| {
            let i = SATELLITES.iter().position(|s| s.number == number)?;
            let view = self.sky.view(i, time).filter(|v| v.elevation > 0.0)?;
            Some((sun, orbit::sky(&view, 74.0, 90.0)))
        };
        [(true, SUN), (false, MOON)]
            .into_iter()
            .filter_map(seen)
            .collect()
    }

    /// Which color belongs to which satellite, if there are several on the map.
    pub fn map_legend(&self, plotted: &[usize], color: u32) -> Option<Div> {
        if plotted.len() < 2 {
            return None;
        }
        let lines = plotted.iter().zip(colors(color, plotted.len()));
        let lines = lines.map(|(i, color)| {
            row()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(14.0))
                        .h(px(3.0))
                        .rounded(px(1.5))
                        .bg(rgb(color)),
                )
                .child(SATELLITES[*i].name)
        });
        Some(
            column()
                .absolute()
                .px(px(10.0))
                .py(px(6.0))
                .gap(px(3.0))
                .rounded(px(tight(12.0)))
                .bg(clear(hue().panel, 0xd9))
                .text_size(px(small()))
                .line_height(px((small() * 1.35).round()))
                .whitespace_nowrap()
                .children(lines),
        )
    }
}

/// Such as "50.45° N, 9.10° E".
pub fn place_words(latitude: f64, longitude: f64) -> String {
    let part = |value: f64, names: [&str; 2]| {
        format!("{:.2}° {}", value.abs(), names[usize::from(value < 0.0)])
    };
    format!(
        "{}, {}",
        part(latitude, ["N", "S"]),
        part(longitude, ["E", "W"])
    )
}

impl Scene {
    /// Where the satellite is that the map is about.
    pub fn dot(&self) -> Option<(f32, f32)> {
        self.plots.first()?.dot
    }

    pub fn home(&self) -> Option<(f32, f32)> {
        self.home.map(|h| orbit::spot(h.latitude, h.longitude))
    }

    pub fn paint(&self, b: &mut Brush) {
        b.land(theme().land, None);
        if self.relief {
            b.relief();
        }
        grid(b, 1.0);
        if let Some(night) = &self.night {
            b.shape(
                night,
                None,
                rgba(if desk() { NIGHT_ON_DESK } else { NIGHT }),
            );
        }
        // The one that the map is about lies above the others.
        for plot in self.plots.iter().rev() {
            if let Some(foot) = &plot.foot {
                b.shapes(foot, None, None, clear(plot.color, 0x24));
                b.shapes(foot, Some(1.4), None, rgb(plot.color));
            }
        }
        for (i, plot) in self.plots.iter().enumerate().rev() {
            let past = clear(plot.color, 0xb0);
            let wide = if i == 0 { 1.9 } else { 1.4 };
            b.shapes(&plot.ways[0], Some(1.3), Some(3.5), past);
            b.shapes(
                &plot.ways[1],
                Some(wide * self.large),
                None,
                rgb(plot.color),
            );
        }
        home(b, self.home);
        let scale = b.scale;
        let unit = self.large / scale;
        let letters = 13.0 * self.large;
        // Names must not lie above each other. In units: left, right and the line on which the letters stand.
        let mut taken: Vec<(f32, f32, f32)> = Vec::new();
        let mut free = |x: f32, y: f32, count: usize, lines: f32| {
            let wide = count as f32 * letters * 0.56 / scale;
            let high = 15.0 * unit;
            let mut line = y;
            let hits = |line: f32, t: &(f32, f32, f32)| {
                t.0 < x + wide && x < t.1 && (t.2 - line).abs() < high * lines
            };
            for _ in 0..12 {
                if !taken.iter().any(|t| hits(line, t)) {
                    break;
                }
                line += high * 0.5;
            }
            for i in 0..lines as usize {
                taken.push((x, x + wide, line + i as f32 * high));
            }
            line
        };
        let sea = Some(theme().sea);
        // First come those that must stay where they are.
        let mut texts: Vec<(String, (f32, f32), f32, u32)> = Vec::new();
        for (i, plot) in self.plots.iter().enumerate() {
            let Some((x, y)) = plot.dot else { continue };
            b.circle((x, y), 9.0 * unit, None, clear(theme().sea, 0x90));
            b.circle((x, y), 7.0 * unit, None, rgb(plot.color));
            if !self.names {
                continue;
            }
            let about = plot.about.as_deref();
            let count = plot
                .name
                .chars()
                .count()
                .max(about.map_or(0, |a| a.chars().count()));
            let lines = if about.is_some() { 2.0 } else { 1.0 };
            let left = x + 11.0 * unit;
            let line = free(left, y - 4.0 * unit, count, lines);
            let size = if i == 0 { 15.0 } else { 13.5 };
            let strong = hue().text_strong;
            texts.push((plot.name.into(), (left, line), size, strong));
            if let Some(about) = about {
                let below = (left, line + 15.0 * unit);
                texts.push((about.into(), below, 12.5, hue().text_soft));
            }
        }
        for (sun, at) in &self.bodies {
            body(b, *sun, *at, 7.0 * unit);
            if self.names {
                let name = if *sun { "Sun" } else { "Moon" };
                let left = at.0 + 11.0 * unit;
                let line = free(left, at.1 + 5.0 * unit, name.len(), 1.0);
                texts.push((name.into(), (left, line), 12.5, hue().text_soft));
            }
        }
        for (name, (x, y)) in &self.stations {
            let side = 4.0 * unit;
            let square = [
                (x - side, y - side),
                (x + side, y - side),
                (x + side, y + side),
                (x - side, y + side),
                (x - side, y - side),
            ];
            b.shape(&square, Some(1.6), rgb(hue().text_strong));
            let left = x + 9.0 * unit;
            let line = free(left, y + 5.0 * unit, name.chars().count(), 1.0);
            let name = raw(name).to_string();
            texts.push((name, (left, line), 13.0, hue().text_strong));
        }
        for (name, (x, y)) in &self.points {
            b.circle((*x, *y), 3.5 * unit, None, rgb(hue().text_soft));
            if self.names {
                let left = x + 7.0 * unit;
                let line = free(left, y + 5.0 * unit, name.chars().count(), 1.0);
                texts.push(((*name).into(), (left, line), 13.0, hue().text_soft));
            }
        }
        for (text, at, size, color) in texts {
            b.text(&text, at, size * self.large, TextAlign::Left, color, sea);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_satellite_has_a_color_of_its_own() {
        let first = theme().radios[1];
        let all = colors(first, 6);
        assert_eq!((all.len(), all[0]), (6, first));
        for (i, a) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|b| apart(*a, *b)), "{all:06x?}");
        }
    }

    #[test]
    fn writes_places() {
        assert_eq!(place_words(50.451, -9.1), "50.45° N, 9.10° W");
        assert_eq!(place_words(-3.0, 0.0), "3.00° S, 0.00° E");
    }
}
