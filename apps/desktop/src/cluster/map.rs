// SPDX-License-Identifier: MPL-2.0

//! How a band map looks: a band as a scale from top to bottom, with the callsigns beside it. What is on it is in
//! `maps.rs`.

use gpui::{
    AnyElement, ClickEvent, Context, Div, MouseButton, MouseDownEvent, Pixels, Point, ScrollEvent,
    ScrollSource, SharedString, Stateful, TextAlign, canvas, div, px, rgb,
};
use perfect_sdr_cluster::{BANDS, Source as From, Spot};

use crate::choice::At;
use crate::draw::drawing;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;
use crate::words::prelude::*;
use crate::words::raw;

use super::maps::{self, OWN};

/// So long a spot is new and stands in bold letters, in seconds.
const FRESH: f64 = 600.0;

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

/// The color of a callsign, which grows pale while nobody spots it again.
fn faded(color: u32, age: f64) -> gpui::Rgba {
    clear(
        color,
        match age {
            a if a < FRESH => 255,
            a if a < 1800.0 => 220,
            a if a < 3600.0 => 180,
            _ => 140,
        },
    )
}

/// Where a station listens, such as `up 2`, or the frequency if that is far away.
fn split_words(spot: &Spot) -> Option<String> {
    let khz = (spot.qsx? - spot.frequency) / 1e3;
    let amount = |khz: f64| {
        let text = format!("{khz:.1}");
        text.trim_end_matches(".0").to_string()
    };
    Some(match khz {
        k if k.abs() < 0.05 => return None,
        k if k.abs() > 60.0 => format!("QSX {}", amount(spot.qsx? / 1e3)),
        k if k > 0.0 => format!("up {}", amount(k)),
        k => format!("dn {}", amount(-k)),
    })
}

/// A small button that shares its line with others.
fn slim(id: &'static str, label: &'static str) -> Stateful<Div> {
    button(id, label, false).flex_1().min_w(px(0.0)).px(px(2.0))
}

impl Station {
    /// Listens to a frequency that was pressed on a map.
    pub(super) fn tune_on_map(&mut self, hz: f64) {
        // Nobody hits a single Hz.
        let hz = (hz / 100.0).round() * 100.0;
        self.at(At::On(Screen::Receive), |s| {
            match s.reaches(s.at_radio(hz)) {
                true => s.jump(hz),
                false => s.say(format!("This radio does not reach {} MHz", mhz(hz))),
            }
        });
    }

    /// Where the receiver and the transceiver are: the frequency, the color of the mark and what stands beside it.
    fn marks_on_map(&self) -> Vec<(f64, u32, &'static str)> {
        let mut marks = Vec::new();
        let color = self.seen_at(At::On(Screen::Receive), |s| s.current().map(Radio::color));
        if let Some(hz) = self.tuned_hz() {
            marks.push((hz, color.unwrap_or(hue().text_strong), ""));
        }
        if let Some((receives, second, split)) = self.rig_places() {
            marks.push((receives, hue().text_strong, "RX"));
            let sends = second.filter(|_| split);
            marks.extend(sends.map(|hz| (hz, hue().transmit, "TX")));
        }
        marks
    }

    /// One band as a scale from top to bottom, with the callsigns beside it, and below it how many had no room.
    fn band_scale(&self, map: usize, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let gap = tap(20.0);
        let bounds = self.cluster.maps.places[map].get();
        let height = f32::from(bounds.size.height).max(gap);
        let (low, high) = self.part_of_map(map);
        let y_of = move |hz: f64| ((hz - low) / (high - low)) as f32 * height;
        let now = now();
        let logged = self.logged_spots((low, high), now);
        // The newest ones get the places that there are.
        let mut spots = self.spots_on_a_map(map, &logged, now);
        let count = spots.len();
        spots.truncate((height / gap) as usize);
        let left_out = count - spots.len();
        spots.sort_by(|a, b| a.frequency.total_cmp(&b.frequency));
        let wanted: Vec<f32> = spots.iter().map(|s| y_of(s.frequency)).collect();
        let places = apart(&wanted, gap, height);
        let worth: Vec<u32> = spots.iter().map(|s| self.worked(s).color()).collect();
        let lines: Vec<(f32, f32, gpui::Rgba)> = spots
            .iter()
            .zip(&worth)
            .zip(wanted.iter().zip(&places))
            .map(|((s, color), (from, to))| (*from, *to, faded(*color, now - s.time)))
            .collect();
        let inside = |hz: f64| (low..=high).contains(&hz);
        let marks = self.marks_on_map().into_iter().filter(|m| inside(m.0));
        let marks: Vec<_> = marks
            .map(|(hz, color, name)| (y_of(hz), color, name))
            .collect();
        let step = step_for(high - low, f64::from(height) / 46.0);
        let decimals = if step < 1e3 { 4 } else { 3 };
        let ticks: Vec<(f32, String)> = ((low / step).ceil() as i64..=(high / step).floor() as i64)
            .map(|n| n as f64 * step)
            .map(|hz| (y_of(hz), format!("{:.decimals$}", hz / 1e6)))
            .collect();
        let parts = BANDS[self.band_of_map(map)].parts().into_iter();
        let parts = parts.filter(|p| p.1 > low && p.0 < high);
        let parts: Vec<_> = parts
            .map(|(from, to, name)| (y_of(from.max(low)), y_of(to.min(high)), name))
            .collect();
        let pulled = self
            .pulled_part(map)
            .map(|(from, to)| (y_of(from), y_of(to)));
        let scale = letters(70.0);
        let start = scale + 26.0;
        let place = self.cluster.maps.places[map].clone();
        let picture = drawing(1.0, move |b| {
            let unit = 1.0 / b.size.0;
            let x = |pixels: f32| pixels * unit;
            for (i, (from, to, name)) in parts.iter().enumerate() {
                let back = [hue().section, hue().button][i % 2];
                let tall = (to - from - 1.0).max(1.0);
                b.rect(0.0, from * unit, x(scale), tall * unit, rgb(back));
                let free = |y: f32| !(from - 4.0..from + 22.0).contains(&y);
                // The name stands at the beginning of its part, if no number is in the way.
                if tall > 18.0 && ticks.iter().all(|t| free(t.0)) {
                    let at = (x(4.0), (from + 13.0) * unit);
                    b.text(
                        name,
                        at,
                        small() - 1.0,
                        TextAlign::Left,
                        hue().text_soft,
                        None,
                    );
                }
            }
            if let Some((from, to)) = pulled {
                let tall = (to - from) * unit;
                b.rect(0.0, from * unit, 1.0, tall, clear(hue().accent, 90));
            }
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
                b.shape(&points, Some(1.0), *color);
            }
            for (y, color, name) in &marks {
                b.rect(
                    x(scale - 5.0),
                    (y - 1.0) * unit,
                    x(16.0),
                    3.0 * unit,
                    rgb(*color),
                );
                if !name.is_empty() {
                    let at = (x(2.0), (y + 4.0) * unit);
                    b.text(
                        name,
                        at,
                        small(),
                        TextAlign::Left,
                        *color,
                        Some(hue().panel),
                    );
                }
            }
        });
        let labels: Vec<_> = spots
            .iter()
            .zip(worth)
            .zip(places)
            .map(|((spot, color), y)| {
                self.name_on_map(spot, color, now, cx)
                    .top(px(y - gap / 2.0))
                    .left(px(start))
                    .h(px(gap))
            })
            .collect();
        let strip = div()
            .absolute()
            .top_0()
            .left_0()
            .w(px(start - 4.0))
            .h_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, event: &MouseDownEvent, _, _| {
                    s.begin_pull(map, event.position.y, false)
                }),
            )
            .child(Self::finger(cx, move |s, at| {
                s.begin_pull(map, at.y, true);
                true
            }));
        let scale = div()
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
            .child(strip)
            .children(labels)
            .on_click(cx.listener(move |s, event: &ClickEvent, _, cx| {
                // Letting go of a part of the scale is no wish to listen there.
                if s.pulled_part(map).is_none() {
                    s.tune_on_map(s.hz_on_map(map, event.position().y));
                }
                cx.notify();
            }))
            .on_scroll(cx.listener(move |s, event: &ScrollEvent, _, cx| {
                s.scroll_map(map, event);
                cx.notify();
            }));
        let rest = match left_out {
            0 => div(),
            _ => dim(format!("{left_out} callsigns have no room")).text_size(px(small())),
        };
        [
            scale.into_any_element(),
            rest.flex_none().into_any_element(),
        ]
    }

    /// A callsign beside the scale.
    fn name_on_map(
        &self,
        spot: &Spot,
        color: u32,
        now: f64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (taken, meant, held) = (spot.clone(), spot.clone(), spot.clone());
        let age = now - spot.time;
        let doubt = if spot.doubtful { "?" } else { "" };
        let mut about: Vec<SharedString> = vec![spot.mode.clone().into()];
        // Up and down are said like this in every language.
        about.extend(split_words(spot).map(raw));
        if spot.source == From::Own {
            about.push(spot.source.label().into());
        }
        row()
            .id(SharedString::from(format!(
                "{} {}",
                spot.call, spot.frequency
            )))
            .absolute()
            .right_0()
            .px(px(4.0))
            .gap(px(6.0))
            .rounded(px(4.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|d| d.bg(rgb(hue().button)))
            .child(
                div()
                    .flex_none()
                    .when(age < FRESH, |d| d.font_weight(BOLD))
                    .text_color(faded(color, age))
                    .child(raw(format!("{}{doubt}", spot.call))),
            )
            .children(
                about
                    .into_iter()
                    .filter(|t| !t.is_empty())
                    .enumerate()
                    .map(|(i, t)| match dim(t).text_size(px(small())) {
                        mode if i == 0 => mode.flex_none(),
                        more => more.min_w_0().truncate(),
                    }),
            )
            .on_click(Self::act(cx, move |s| s.hear_spot(&taken)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    s.open_spot_menu(&meant, event.position);
                    cx.notify();
                }),
            )
            .when(touch(), |d| {
                d.child(Self::long_press(cx, move |s, at| {
                    s.open_spot_menu(&held, at)
                }))
            })
    }

    /// The wheel shows less or more of the band, a finger moves it.
    fn scroll_map(&mut self, map: usize, event: &ScrollEvent) {
        if event.source == ScrollSource::Touch {
            let height = f32::from(self.cluster.maps.places[map].get().size.height).max(1.0);
            let moved = f32::from(event.delta.pixel_delta(px(18.0)).y);
            if moved != 0.0 && self.dragged_map().is_none() {
                self.pan_map(map, f64::from(-moved / height));
            }
            return;
        }
        let steps = self.scroll_steps(&event.delta);
        if steps != 0.0 {
            let (low, high) = self.part_of_map(map);
            let place = (self.hz_on_map(map, event.position.y) - low) / (high - low);
            self.zoom_one(map, place, 0.8f64.powf(steps));
        }
    }

    // TODO(list): a stub. The menu of a spot is built with the list of spots.
    pub fn open_spot_menu(&mut self, _spot: &Spot, _at: Point<Pixels>) {}

    /// Name of the band, and buttons to see less or more of it and to go from spot to spot.
    fn band_map_head(&self, map: usize, cx: &mut Context<Self>) -> Div {
        let band = &BANDS[self.band_of_map(map)];
        let whole = self.part_of_map(map) == (band.low, band.high);
        let open = self.cluster.maps.open == Some(map);
        let mut step = |id, picture, name: &'static str, up: bool, new: bool| {
            slim(id, "")
                .child(icon(picture, 14.0, hue().text))
                .named(name)
                .on_click(Self::act(cx, move |s| s.step_spot(up, new)))
        };
        let line = || row().flex_none().gap(px(4.0)).whitespace_nowrap();
        let steps = [
            step("new below", "back", "Previous new spot", false, true),
            step("below", "before", "Previous spot", false, false),
            step("above", "after", "Next spot", true, false),
            step("new above", "fwd", "Next new spot", true, true),
        ];
        column()
            .flex_none()
            .gap(px(5.0))
            .child(
                line()
                    .child(
                        self.label(raw(self.map_title(map)), "Band map", cx)
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .font_weight(BOLD),
                    )
                    .children(self.out_button(Module::BandMap(map), cx))
                    .child(
                        button("map settings", "", open)
                            .min_w(px(30.0))
                            .child(icon(
                                "dsp",
                                15.0,
                                if open {
                                    hue().selected_text
                                } else {
                                    hue().text
                                },
                            ))
                            .named("Band, filter and age of this map")
                            .on_click(Self::act(cx, move |s| {
                                let open = s.cluster.maps.open == Some(map);
                                s.cluster.maps.open = (!open).then_some(map);
                            })),
                    ),
            )
            .child(line().children(steps))
            .child(
                line()
                    .child(
                        slim("map closer", "+")
                            .named("Zoom in")
                            .on_click(Self::act(cx, move |s| s.zoom_one(map, 0.5, 0.5))),
                    )
                    .child(
                        slim("map wider", "\u{2212}")
                            .named("Zoom out")
                            .on_click(Self::act(cx, move |s| s.zoom_one(map, 0.5, 2.0))),
                    )
                    .child(
                        button("map whole", "Whole", whole)
                            .flex_1()
                            .min_w(px(0.0))
                            .on_click(Self::act(cx, move |s| s.show_part(map, None))),
                    ),
            )
            .children(self.here_chip(cx))
    }

    /// Offers the callsign that was spotted at the frequency of the receiver. It never gets into the logbook by itself.
    pub fn here_chip(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let spot = self.spot_here().filter(|s| !self.is_in_line(&s.call))?;
        let worked = self.worked(spot);
        let chip = button("callsign here", "", false)
            .flex_none()
            .max_w_full()
            .overflow_hidden()
            .gap(px(5.0))
            .child(bold(raw(&spot.call)).text_color(rgb(worked.color())))
            .child(dim("here"))
            .child(worked.label())
            .named(format!("{} here, {}", spot.call, worked.label()));
        Some(chip.on_click(Self::act(cx, |s| {
            let done = s.take_here();
            s.say(done.unwrap_or_else(|e| e));
        })))
    }

    /// What can be chosen for a map.
    fn map_settings(&self, map: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let maps = self.band_maps();
        let chosen = maps.get(map).cloned().unwrap_or_default();
        let choices = |all: Vec<&'static str>,
                       now: &str,
                       cx: &mut Context<Self>,
                       set: fn(&mut maps::BandMap, &'static str)| {
            let chips = all.into_iter().map(|name| {
                button(name, name, name == now)
                    .on_click(Self::act(cx, move |s| s.change_map(map, |m| set(m, name))))
            });
            row().flex_wrap().gap(px(5.0)).children(chips)
        };
        // Some names are in more than one of the groups.
        let group = |id: &'static str, chips: Div| {
            column()
                .id(id)
                .flex_none()
                .gap(px(5.0))
                .child(dim(id).text_size(px(small())))
                .child(chips)
        };
        let bands = choices(maps::bands(), chosen.band, cx, |m, name| {
            (m.band, m.part) = (name, None)
        });
        let filters = choices(maps::filters(), &chosen.filter, cx, |m, name| {
            m.filter = name.into()
        });
        let ages = choices(maps::ages(), chosen.age, cx, |m, name| m.age = name);
        column()
            .id("map choices")
            .flex_1()
            .min_h_0()
            .gap(px(10.0))
            .overflow_y_scroll()
            .child(group("Band", bands))
            .child(group("Filter", filters))
            .child(group("Not older than", ages))
            .child(
                row()
                    .flex_none()
                    .gap(px(8.0))
                    .child(self.label("My contacts", OWN, cx).flex_1())
                    .child(
                        checkbox(OWN, self.is_on(OWN))
                            .named(OWN)
                            .on_click(Self::act(cx, |s| s.toggle(OWN))),
                    ),
            )
            .children((maps.len() > 1).then(|| {
                button("remove map", "Remove this map", false)
                    .flex_none()
                    .on_click(Self::act(cx, move |s| {
                        let done = s.remove_map(map);
                        s.or_say(done);
                    }))
            }))
            .child(
                button("map done", "Done", MAIN)
                    .flex_none()
                    .on_click(Self::act(cx, |s| s.cluster.maps.open = None)),
            )
    }

    /// The map with its head.
    pub fn band_map(&self, map: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.cluster.maps.open == Some(map);
        let below = match open {
            true => vec![self.map_settings(map, cx).into_any_element()],
            false => self.band_scale(map, cx).into(),
        };
        column()
            .id(("map", map))
            .flex_1()
            .min_h_0()
            .w_full()
            .gap(px(8.0))
            .child(self.band_map_head(map, cx))
            .children(below)
    }

    /// The map for its own window and for a phone.
    pub fn band_map_box(&self, map: usize, cx: &mut Context<Self>) -> AnyElement {
        column()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(10.0))
            .child(self.band_map(map, cx))
            .into_any_element()
    }

    /// The names of all maps, and plus for another one.
    pub fn map_tabs(&self, shown: &[usize], cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let count = self.band_maps().len();
        let mut tabs: Vec<_> = (0..count)
            .map(|map| {
                button(
                    ("map tab", map),
                    raw(self.map_title(map)),
                    shown.contains(&map),
                )
                .flex_none()
                .on_click(Self::act(cx, move |s| {
                    // One in a window of its own comes to the front there.
                    s.cluster.maps.front = map;
                    s.cluster.maps.open = None;
                }))
            })
            .collect();
        if count < maps::MOST {
            let more = button("add map", "+", false)
                .flex_none()
                .min_w(px(34.0))
                .named("Add a band map");
            tabs.push(more.on_click(Self::act(cx, |s| _ = s.add_map())));
        }
        tabs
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
    fn says_where_a_station_listens() {
        let of = |qsx: Option<f64>| {
            split_words(&Spot {
                frequency: 14.025e6,
                qsx,
                ..Spot::default()
            })
        };
        assert_eq!(of(Some(14.027e6)).as_deref(), Some("up 2"));
        assert_eq!(of(Some(14.0235e6)).as_deref(), Some("dn 1.5"));
        assert_eq!(of(Some(14.205e6)).as_deref(), Some("QSX 14205"));
        assert_eq!(of(Some(14.025e6)), None);
        assert_eq!(of(None), None);
    }

    #[test]
    fn a_scale_has_round_numbers() {
        assert_eq!(step_for(350e3, 10.0), 50e3);
        assert_eq!(step_for(10e3, 10.0), 1e3);
        assert_eq!(step_for(60e6, 20.0), 5e6);
    }
}
