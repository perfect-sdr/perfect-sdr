// SPDX-License-Identifier: MPL-2.0

//! The band maps: a band as a scale from top to bottom, with the callsigns beside it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, Pixels, ScrollEvent, Stateful, TextAlign, canvas,
    div, px, rgb,
};
use perfect_sdr_cluster::{BANDS, Spot};

use crate::choice::At;
use crate::draw::drawing;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

use super::{BAND, SET};

#[derive(Default)]
pub struct Maps {
    /// The band on the map and the part of it that is shown, from and to in Hz.
    part: Option<(usize, f64, f64)>,
    /// Where the map was drawn last.
    place: Rc<Cell<Bounds<Pixels>>>,
}

#[cfg(test)]
impl Maps {
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.place.get()
    }
}

/// Moves lines that want to stand at these heights apart, so that none covers another. The heights are sorted.
fn apart(wanted: &[f32], gap: f32, height: f32) -> Vec<f32> {
    let mut all: Vec<f32> = Vec::with_capacity(wanted.len());
    for y in wanted {
        let least = all.last().map_or(gap / 2.0, |last| last + gap);
        all.push(y.max(least));
    }
    let mut most = height - gap / 2.0;
    for y in all.iter_mut().rev() {
        *y = y.min(most);
        most = *y - gap;
    }
    all
}

/// A distance for the lines of a scale of which about `count` fit.
fn step_for(span: f64, count: f64) -> f64 {
    let least = span / count.max(1.0);
    let ten = 10f64.powf(least.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0].map(|n| n * ten);
    steps
        .into_iter()
        .find(|s| *s >= least)
        .unwrap_or(10.0 * ten)
}

impl Station {
    /// The band on the map: the chosen one, or that of the receiver.
    pub fn mapped_band(&self) -> usize {
        let chosen = BANDS.iter().position(|b| b.name == self.option(BAND));
        let usual = || BANDS.iter().position(|b| b.name == "20 m").unwrap_or(0);
        chosen
            .or_else(|| self.received_band())
            .unwrap_or_else(usual)
    }

    /// The part of the band on the map, from and to in Hz.
    fn mapped_part(&self) -> (f64, f64) {
        let band = self.mapped_band();
        match self.cluster.maps.part {
            Some((of, low, high)) if of == band => (low, high),
            _ => (BANDS[band].low, BANDS[band].high),
        }
    }

    /// Shows less or more of the band. This place stays where it is, 0 at the lower end and 1 at the upper one.
    pub fn zoom_map(&mut self, place: f64, factor: f64) {
        let band = self.mapped_band();
        let (least, most) = (BANDS[band].low, BANDS[band].high);
        let (low, high) = self.mapped_part();
        let span = ((high - low) * factor).clamp(5e3_f64.min(most - least), most - least);
        let still = low + (high - low) * place;
        let low = (still - span * place).clamp(least, most - span);
        self.cluster.maps.part = (span < most - least).then_some((band, low, low + span));
    }

    /// One band as a scale from top to bottom, with the callsigns beside it.
    pub fn band_map(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let gap = tap(20.0);
        let bounds = self.cluster.maps.place.get();
        let height = f32::from(bounds.size.height).max(gap);
        let band = self.mapped_band();
        let (low, high) = self.mapped_part();
        let y_of = move |hz: f64| ((hz - low) / (high - low)) as f32 * height;
        let (now, mut quick) = (now(), self.spot_filter());
        quick.bands = vec![band];
        let named = self.named_filter(self.option(SET));
        // The newest ones get the places that there are.
        let mut spots: Vec<&Spot> = Vec::new();
        let shown = |s: &&Spot| self.is_shown(s, &[&quick, &named], now);
        for spot in self.cluster.spots.iter().filter(shown) {
            let inside = (low..=high).contains(&spot.frequency);
            if inside && !spots.iter().any(|s| s.call == spot.call) {
                spots.push(spot);
            }
        }
        spots.truncate((height / gap) as usize);
        spots.sort_by(|a, b| a.frequency.total_cmp(&b.frequency));
        let wanted: Vec<f32> = spots.iter().map(|s| y_of(s.frequency)).collect();
        let places = apart(&wanted, gap, height);
        let lines: Vec<(f32, f32, u32)> = spots
            .iter()
            .zip(wanted.iter().zip(&places))
            .map(|(s, (from, to))| (*from, *to, self.worked(s).color()))
            .collect();
        let tuned = self.seen_at(At::On(Screen::Receive), |s| Some(s.on_air(s.receiver()?)));
        let tuned = tuned.filter(|hz| (low..=high).contains(hz)).map(y_of);
        let color = self.seen_at(At::On(Screen::Receive), |s| s.current().map(Radio::color));
        let step = step_for(high - low, f64::from(height) / 46.0);
        let decimals = if step < 1e3 { 4 } else { 3 };
        let ticks: Vec<(f32, String)> = ((low / step).ceil() as i64..=(high / step).floor() as i64)
            .map(|n| n as f64 * step)
            .map(|hz| (y_of(hz), format!("{:.decimals$}", hz / 1e6)))
            .collect();
        let scale = letters(56.0);
        let start = scale + 26.0;
        let place = self.cluster.maps.place.clone();
        let picture = drawing(1.0, move |b| {
            let unit = 1.0 / b.size.0;
            let x = |pixels: f32| pixels * unit;
            b.rect(x(scale), 0.0, unit, b.size.1 * unit, rgb(hue().mark));
            for (y, text) in &ticks {
                b.rect(x(scale - 5.0), y * unit, x(5.0), unit, rgb(hue().mark));
                // The first and last number would be cut off.
                if *y > 6.0 && *y < b.size.1 - 6.0 {
                    let at = (x(scale - 8.0), (y + 4.0) * unit);
                    b.text(text, at, small(), TextAlign::Right, hue().text_dim, None);
                }
            }
            for (from, to, color) in &lines {
                let points = [
                    (x(scale), from * unit),
                    (x(scale + 8.0), from * unit),
                    (x(start - 3.0), to * unit),
                ];
                b.shape(&points, Some(1.0), rgb(*color));
            }
            if let Some(y) = tuned {
                let color = rgb(color.unwrap_or(hue().text_strong));
                b.rect(x(scale - 5.0), (y - 1.0) * unit, x(16.0), 3.0 * unit, color);
            }
        });
        let labels: Vec<_> = spots
            .iter()
            .zip(places)
            .map(|(spot, y)| {
                let taken = (*spot).clone();
                row()
                    .id(gpui::SharedString::from(format!(
                        "{} {}",
                        spot.call, spot.frequency
                    )))
                    .absolute()
                    .top(px(y - gap / 2.0))
                    .left(px(start))
                    .right_0()
                    .h(px(gap))
                    .px(px(4.0))
                    .gap(px(6.0))
                    .rounded(px(4.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(hue().button)))
                    .child(
                        bold(spot.call.clone())
                            .flex_none()
                            .text_color(rgb(self.worked(spot).color())),
                    )
                    .child(dim(spot.mode.clone()).text_size(px(small())))
                    .on_click(Self::act(cx, move |s| s.hear_spot(&taken)))
            })
            .collect();
        div()
            .id("band map")
            .picture("Band map")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .cursor_pointer()
            .child(
                canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(div().absolute().size_full().child(picture))
            .children(labels)
            .on_click(cx.listener(|s, event: &ClickEvent, _, cx| {
                let place = s.map_place(event.position().y);
                let (low, high) = s.mapped_part();
                // Nobody hits a single Hz.
                let hz = ((low + (high - low) * place) / 100.0).round() * 100.0;
                s.at(At::On(Screen::Receive), |s| {
                    match s.reaches(s.at_radio(hz)) {
                        true => s.jump(hz),
                        false => s.say(format!("This radio does not reach {} MHz", mhz(hz))),
                    }
                });
                cx.notify();
            }))
            .on_scroll(cx.listener(|s, event: &ScrollEvent, _, cx| {
                let steps = s.scroll_steps(&event.delta);
                if steps != 0.0 {
                    s.zoom_map(s.map_place(event.position.y), 0.8f64.powf(steps));
                    cx.notify();
                }
            }))
    }

    /// 0 at the upper end of the map and 1 at the lower one.
    fn map_place(&self, y: Pixels) -> f64 {
        let bounds = self.cluster.maps.place.get();
        let height = f32::from(bounds.size.height).max(1.0);
        f64::from(f32::from(y - bounds.origin.y) / height).clamp(0.0, 1.0)
    }

    /// Name of the band and buttons to see less or more of it.
    pub fn band_map_head(&self, cx: &mut Context<Self>) -> Div {
        let whole = self
            .cluster
            .maps
            .part
            .is_none_or(|p| p.0 != self.mapped_band());
        row()
            .flex_none()
            .gap(px(4.0))
            .whitespace_nowrap()
            .child(
                self.label(BANDS[self.mapped_band()].name, "Band map", cx)
                    .flex_1()
                    .font_weight(BOLD),
            )
            .child(
                button("map closer", "+", false)
                    .named("Zoom in")
                    .on_click(Self::act(cx, |s| s.zoom_map(0.5, 0.5))),
            )
            .child(
                button("map wider", "\u{2212}", false)
                    .named("Zoom out")
                    .on_click(Self::act(cx, |s| s.zoom_map(0.5, 2.0))),
            )
            .child(
                button("map whole", "Whole", whole)
                    .on_click(Self::act(cx, |s| s.cluster.maps.part = None)),
            )
    }

    /// The map with its head, for its own window and for a phone.
    pub fn band_map_box(&self, cx: &mut Context<Self>) -> AnyElement {
        column()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(10.0))
            .gap(px(8.0))
            .child(self.band_map_head(cx))
            .child(self.band_map(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callsigns_do_not_cover_each_other() {
        assert_eq!(apart(&[50.0, 52.0, 54.0], 10.0, 200.0), [50.0, 60.0, 70.0]);
        // At the lower end they move up.
        assert_eq!(
            apart(&[190.0, 199.0, 200.0], 10.0, 200.0),
            [175.0, 185.0, 195.0]
        );
        assert_eq!(apart(&[0.0], 10.0, 200.0), [5.0]);
        assert!(apart(&[], 10.0, 200.0).is_empty());
    }

    #[test]
    fn a_scale_has_round_numbers() {
        assert_eq!(step_for(350e3, 10.0), 50e3);
        assert_eq!(step_for(10e3, 10.0), 1e3);
        assert_eq!(step_for(60e6, 20.0), 5e6);
    }
}
