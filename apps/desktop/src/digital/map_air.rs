// SPDX-License-Identifier: MPL-2.0

//! Two answers of the Digital map that come from the internet: who hears the own signal, and how far the band reaches
//! right now.
//!
//! Who hears the signal is what PSK Reporter collects. That question names the callsign, so it is only asked after
//! somebody has pressed the button for it. How far the band reaches comes from the reports the Propagation screen
//! uses, which name nobody.

use gpui::{Context, Div, Stateful, TextAlign, rgb};
use perfect_sdr_cluster::band_at;
use perfect_sdr_entity::grid_place;
use perfect_sdr_propagation::reports::{BANDS, Condition, Opening};
use perfect_sdr_propagation::{Point, distance, way};
use serde_json::{Value, json};

use super::jobs;
use super::kit::small_chip;
use super::map::{HEARS, MAP, NAME, NAMED, OPEN, SHOWS, usual_view};
use crate::cluster::{REPORTER, WHO};
use crate::draw::Brush;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;
use crate::words::prelude::*;
use crate::words::t;

/// Somebody who reported the own signal.
#[derive(Clone, Debug, PartialEq)]
pub struct Hearer {
    pub call: String,
    pub grid: String,
    pub place: Point,
    pub km: Option<f64>,
    /// Above the noise there, in dB.
    pub level: Option<i32>,
    /// Whether that was on the band of the Digital screen.
    pub here: bool,
}

/// An end of a line on the map: where, how strong from 0 to 1, and a name beside it.
type End = (Point, f64, Option<String>);

impl Station {
    /// Whether the map of the Digital screen asks how far the band reaches.
    pub fn shows_open_bands(&self) -> bool {
        let shown = (jobs::is_digital(self.screen) && self.has_digital_part(MAP))
            || self.is_out(Module::DigitalMap);
        shown && self.option(SHOWS) == OPEN
    }

    /// The band of the Digital screen as the reports name it.
    pub fn digital_band(&self) -> Option<usize> {
        let band = band_at(self.ft8_dial()?)?;
        let name = perfect_sdr_cluster::BANDS[band].name;
        BANDS.iter().position(|b| b.name == name)
    }

    /// Who reported the own signal lately, every station once, the newest report of each.
    pub fn hearers_on_map(&self) -> Vec<Hearer> {
        if !self.asks_who_hears() {
            return Vec::new();
        }
        let home = self.home_point();
        let band = self.ft8_dial().and_then(band_at);
        let mut all: Vec<Hearer> = Vec::new();
        for report in self.hearers().iter() {
            let Some(place) = grid_place(&report.receiver_grid) else {
                continue;
            };
            if all.iter().any(|h| h.call == report.receiver) {
                continue;
            }
            all.push(Hearer {
                call: report.receiver.clone(),
                grid: report.receiver_grid.clone(),
                place,
                km: home.map(|home| distance(home, place)),
                level: report.level,
                here: band.is_some() && band_at(report.frequency) == band,
            });
        }
        all
    }

    /// The band of the Digital screen as it is around the user.
    pub fn open_band(&self) -> Option<(usize, &Opening)> {
        let band = self.digital_band()?;
        let openings = self.propagation.openings(now())?;
        Some((band, openings.bands.get(band)?))
    }

    /// The other bands that reach far now.
    fn other_open_bands(&self) -> Vec<&'static str> {
        let band = self.digital_band();
        let openings = self.propagation.openings(now());
        let bands = openings.iter().flat_map(|o| o.bands.iter().enumerate());
        bands
            .filter(|(i, b)| Some(*i) != band && b.condition() >= Condition::Good)
            .map(|(i, _)| BANDS[i].name)
            .collect()
    }

    /// One line below the map.
    pub fn digital_air_words(&self) -> String {
        if self.option(SHOWS) == HEARS {
            let heard = self.hearers_on_map();
            return match () {
                _ if !self.asks_who_hears() => t("Nobody is asked yet").to_string(),
                _ if self.text("Callsign").trim().is_empty() => {
                    t("Enter your callsign in the settings first.").to_string()
                }
                _ if heard.is_empty() => t("Nobody has reported you in the last 15 minutes").into(),
                _ => {
                    let here = heard.iter().filter(|h| h.here).count();
                    let far = heard.iter().filter_map(|h| h.km).fold(0.0, f64::max);
                    format!(
                        "{} {}, {here} {}, {} {}",
                        heard.len(),
                        t("stations hear you"),
                        t("on this band"),
                        t("farthest"),
                        crate::units::exactly(far)
                    )
                }
            };
        }
        let others = self.other_open_bands();
        let others = match others.is_empty() {
            true => String::new(),
            false => format!(". {}: {}", t("Also open"), others.join(", ")),
        };
        match self.open_band() {
            _ if self.home_point().is_none() => {
                t("Enter your location to see who is heard").to_string()
            }
            _ if self.propagation.openings(now()).is_none() => t("No band reports yet").to_string(),
            None => format!("{}{others}", t("No reports for this band")),
            Some((band, opening)) => {
                let name = BANDS[band].name;
                let state = t(opening.condition().label());
                match opening.farthest() {
                    Some(far) => format!(
                        "{name}: {state}, {} {}{others}",
                        t("farthest"),
                        crate::units::about(far)
                    ),
                    None => format!("{name}: {state}{others}"),
                }
            }
        }
    }

    /// What can be pressed so that the map has something to show.
    pub fn digital_air_deed(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let shows = self.option(SHOWS);
        if shows == HEARS && !self.asks_who_hears() {
            let ask = Self::act(cx, |s| s.set_option(REPORTER, WHO));
            return Some(small_chip("ask who hears me", "Ask PSK Reporter", true).on_click(ask));
        }
        if shows == OPEN && self.propagation.openings(now()).is_none() {
            let busy = self.propagation.is_loading();
            let label = if busy { "Loading" } else { "Load" };
            let load = Self::act(cx, |s| s.update_propagation());
            return Some(small_chip("load band reports", label, !busy).on_click(load));
        }
        None
    }

    /// The ends of the lines for what the map answers now.
    fn air_ends(&self) -> Vec<End> {
        if self.option(SHOWS) == HEARS {
            let heard = self.hearers_on_map().into_iter();
            // Those of the band last, so that they lie above the others.
            let mut ends: Vec<End> = heard
                .map(|h| (h.place, if h.here { 1.0 } else { 0.3 }, Some(h.call)))
                .collect();
            ends.sort_by(|a, b| a.1.total_cmp(&b.1));
            return ends;
        }
        let heard = self.open_band().map_or(&[][..], |(_, o)| &o.heard[..]);
        let most = heard.first().map_or(1.0, |h| f64::from(h.count)).ln_1p();
        let ends = heard.iter().rev();
        ends.map(|h| (h.at, f64::from(h.count).ln_1p() / most, None))
            .collect()
    }

    /// The map for both answers.
    pub(super) fn air_globe(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.lay_globe();
        let scene = self.scene();
        let face = scene.face;
        self.digital.map.on_map.clear();
        let home = self.home_point();
        let ways: Vec<_> = self
            .air_ends()
            .into_iter()
            .map(|(at, strength, name)| {
                let line = home.map(|home| face.line(&way(home, at)));
                (line, face.at(at), strength, name)
            })
            .collect();
        let home = home.map(|h| face.at(h));
        let paint = move |b: &mut Brush| {
            scene.ground(b);
            scene.sky(b);
            let pixel = 1.0 / b.scale;
            let color = |strength: f64| match strength >= 1.0 {
                true => rgb(hue().accent),
                false => clear(hue().text_strong, 0x30 + (strength * 150.0) as u32),
            };
            for (line, _, strength, _) in &ways {
                if let Some(line) = line {
                    b.lines(line, 1.2, color(*strength));
                }
            }
            let mut named: Vec<(f32, f32)> = Vec::new();
            for (_, at, strength, name) in ways.iter().rev() {
                b.circle(*at, 4.0 * pixel, None, rgb(theme().sea));
                b.circle(*at, 3.0 * pixel, None, color(*strength));
                let near = |n: &(f32, f32)| {
                    (n.0 - at.0).abs() < NAME.0 * pixel && (n.1 - at.1).abs() < NAME.1 * pixel
                };
                let Some(name) = name.as_ref().filter(|_| named.len() < NAMED) else {
                    continue;
                };
                if !named.iter().any(near) {
                    named.push(*at);
                    let text = match *strength >= 1.0 {
                        true => hue().text_strong,
                        false => hue().text_dim,
                    };
                    let at = (at.0 + 8.0 * pixel, at.1 + 4.0 * pixel);
                    b.text(name, at, 11.0, TextAlign::Left, text, Some(theme().sea));
                }
            }
            if let Some(home) = home {
                b.circle(home, 4.0 * pixel, None, rgb(hue().text_strong));
            }
        };
        let usual = usual_view(&face, home);
        self.globe_view(usual, Vec::new(), Self::choose_on_digital_map, paint, cx)
    }

    /// For other programs.
    pub fn digital_air_state(&self) -> Value {
        let hearers: Vec<_> = self
            .hearers_on_map()
            .iter()
            .map(|h| {
                json!({
                    "callsign": h.call, "grid": h.grid, "latitude": h.place.0, "longitude": h.place.1,
                    "km": h.km.map(f64::round), "snr_db": h.level, "on_this_band": h.here,
                })
            })
            .collect();
        let band = self.open_band().map(|(band, opening)| {
            json!({
                "band": BANDS[band].name, "condition": opening.condition().label(),
                "fields_reached": opening.heard.len(), "farthest_km": opening.farthest().map(f64::round),
            })
        });
        json!({
            "asks_who_hears_me": self.asks_who_hears(),
            "hears_me": hearers,
            "open_band": band,
            "also_open": self.other_open_bands(),
        })
    }
}
