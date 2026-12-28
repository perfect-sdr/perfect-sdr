// SPDX-License-Identifier: MPL-2.0

//! The tuning bars: two fine ones whose scale is pulled past a mark in the middle, and one for each band with the place
//! of the radio in it. The present band can be spread over several bars.

use gpui::{
    AccessibleAction, Context, KeyDownEvent, MouseDownEvent, Role, ScrollEvent, fill, relative,
    size,
};

use super::*;
use crate::screen::mhz;
use crate::themes::mix;
use crate::transceiver::face::{Band, List, khz, rig_bands};
use crate::transceiver::layout::SPREADS;

/// A round distance between two marks, so that there are at most so many.
fn marks_apart(width: f64, most: f64) -> f64 {
    let wanted = width / most;
    let power = 10f64.powf(wanted.log10().floor());
    let first = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .find(|f| f * power >= wanted * 0.999);
    first.unwrap_or(10.0) * power
}

/// The marks between two frequencies and their part of the way.
fn marks(from: f64, to: f64, step: f64) -> Vec<(f64, f32)> {
    let first = (from / step).ceil() as i64;
    let last = (to / step).floor() as i64;
    (first..=last)
        .map(|n| n as f64 * step)
        .map(|hz| (hz, ((hz - from) / (to - from)) as f32))
        .collect()
}

/// What a bar shows and does.
struct Bar {
    key: String,
    name: String,
    from: f64,
    to: f64,
    /// Where the radio is, if it is on this bar.
    at: Option<f64>,
    /// One press of an arrow key, in Hz.
    step: f64,
}

impl Station {
    pub(super) fn rig_bars(&self, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let hz = self.rig_value(self.rig_tuned())?;
        let layout = self.rig_layout();
        let columns_of = match width {
            w if w >= wide(1080.0) => 3,
            w if w >= wide(700.0) => 2,
            _ => 1,
        };
        let bands = rig_bands();
        let present = bands.iter().find(|b| (b.from..=b.to).contains(&hz));
        let spreads = SPREADS.map(|parts| {
            let name = match parts {
                1 => "Off".to_string(),
                n => n.to_string(),
            };
            chip(("spread", parts), name, layout.spread == parts)
                .named(match parts {
                    1 => "Band spread off".to_string(),
                    n => format!("Band in {n} parts"),
                })
                .h(px(tight(30.0)))
                .px(px(tight(10.0)))
                .on_click(Self::act(cx, move |s| {
                    s.change_layout(|l| l.spread = parts)
                }))
        });
        let second = layout.second;
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(headline("Tuning"))
            .children(self.info("Tuning bars", cx))
            .when(self.face.alt, |d| d.child(dim("Second frequency")))
            .child(div().flex_1())
            .child(
                chip("second fine bar", "Second fine bar", second)
                    .h(px(tight(30.0)))
                    .on_click(Self::act(cx, move |s| {
                        s.change_layout(|l| l.second = !second)
                    })),
            )
            .child(dim("Band spread"))
            .children(spreads)
            .child(
                chip("hide the bars", "Hide", false)
                    .named("Hide the tuning bars")
                    .h(px(tight(30.0)))
                    .on_click(Self::act(cx, |s| s.show_rig_part(BARS, false))),
            );
        let fine = (0..if second { 2 } else { 1 }).map(|bar| self.fine_bar(bar, hz, &bands, cx));
        let fine: Vec<_> = fine.collect();
        let fine = match columns_of {
            1 => column().gap(px(tight(8.0))),
            _ => row().items_end().gap(px(tight(14.0))),
        }
        .children(fine);
        let spread = present.filter(|_| layout.spread > 1).map(|band| {
            let parts = layout.spread;
            let wide = (band.to - band.from) / parts as f64;
            let bars = (0..parts).map(|n| {
                let from = band.from + wide * n as f64;
                let to = from + wide;
                let bar = Bar {
                    key: format!("spread {n}"),
                    name: format!("{}/{parts}", n + 1),
                    from,
                    to,
                    at: Some(hz).filter(|hz| (from..=to).contains(hz)),
                    step: marks_apart(wide, 100.0),
                };
                self.band_bar(bar, cx).id(("part of the band", n))
            });
            columns_apart(columns_of.min(2), 18.0, bars.collect::<Vec<_>>())
        });
        // On a phone all of them would take the whole screen.
        let few = columns_of == 1 && !self.unfolded.contains(BARS);
        let shown = bands.iter().filter(|b| !few || Some(*b) == present);
        let shown: Vec<_> = shown
            .map(|band| {
                let bar = Bar {
                    key: format!("band {}", band.name),
                    name: band.name.to_string(),
                    from: band.from,
                    to: band.to,
                    at: Some(hz).filter(|hz| (band.from..=band.to).contains(hz)),
                    step: marks_apart(band.to - band.from, 100.0),
                };
                self.band_bar(bar, cx)
                    .id(SharedString::from(format!("line of {}", band.name)))
            })
            .collect();
        let more = (columns_of == 1).then(|| {
            let label = if few { "All bands" } else { "Only this band" };
            row().child(
                chip("all band bars", label, false).on_click(Self::act(cx, |s| {
                    if !s.unfolded.remove(BARS) {
                        s.unfolded.insert(BARS);
                    }
                })),
            )
        });
        let card = card()
            .id("tuning bars")
            .flex_none()
            .px(px(tight(16.0)))
            .child(head)
            .child(fine)
            .children(spread)
            .child(columns_apart(columns_of, 18.0, shown))
            .children(more);
        Some(card.into_any_element())
    }

    /// The scale around the frequency. It is pulled past the mark in the middle, for as long as one likes.
    fn fine_bar(&self, bar: usize, hz: f64, bands: &[Band], cx: &mut Context<Self>) -> Div {
        let whole = self.fine_width(bar);
        let (from, to) = (hz - whole / 2.0, hz + whole / 2.0);
        let apart = marks_apart(whole, 5.0);
        let small_apart = apart / 5.0;
        let labels = marks(from, to, apart)
            .into_iter()
            .filter(|(_, p)| (0.06..=0.94).contains(p));
        let labels = labels.map(|(hz, part)| {
            div()
                .absolute()
                .left(relative(part))
                .w(px(wide(90.0)))
                .ml(px(-wide(45.0)))
                .text_center()
                .silent(Self::rig_scale(hz, apart))
        });
        let lines = marks(from, to, small_apart);
        let inside: Vec<(f32, f32)> = bands
            .iter()
            .filter(|b| b.to > from && b.from < to)
            .map(|b| {
                let part = |hz: f64| ((hz - from) / whole).clamp(0.0, 1.0) as f32;
                (part(b.from), part(b.to))
            })
            .collect();
        let picture = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                let (w, h) = (bounds.size.width, bounds.size.height);
                let mut rect = |x: f32, top: f32, width: Pixels, color: u32| {
                    let at = point(bounds.origin.x + w * x, bounds.origin.y + h * top);
                    let area = Bounds::new(at, size(width, h * (1.0 - top)));
                    window.paint_quad(fill(area, rgb(color)));
                };
                let band = mix(hue().well, hue().text, 0.12);
                for (a, b) in &inside {
                    rect(*a, 0.0, w * (b - a), band);
                }
                for (hz, part) in &lines {
                    let large = (hz / apart).fract().abs();
                    let large = large < 0.01 || large > 0.99;
                    let (top, color) = match large {
                        true => (0.62, hue().text_soft),
                        false => (0.8, hue().mark),
                    };
                    rect(*part, top, px(1.0), color);
                }
            },
        )
        .absolute()
        .size_full();
        let name = if bar == 0 {
            "Fine tuning"
        } else {
            "Fine tuning, wider"
        };
        let width = chip(
            ("width of the bar", bar),
            format!("{} {DOWN}", khz(whole)),
            false,
        )
        .named(format!("Width of the bar {}", bar + 1))
        .h(px(tight(34.0)))
        .px(px(tight(10.0)))
        .min_w(px(wide(88.0)));
        let key = format!("width of fine bar {bar}");
        let width = self.rig_list_button(&key, List::Fine(bar), width, cx);
        let step = self.fine_step(bar);
        let line = self
            .bar_keys(
                Bar {
                    key: format!("fine {bar}"),
                    name: name.into(),
                    from,
                    to,
                    at: Some(hz),
                    step,
                },
                cx,
            )
            .h(px(tight(48.0)))
            .child(picture)
            .child(
                div()
                    .absolute()
                    .top(px(tight(5.0)))
                    .left_0()
                    .w_full()
                    .text_size(px(small()))
                    .line_height(px(wide(15.0)))
                    .text_color(rgb(hue().text_soft))
                    .children(labels),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(relative(0.5))
                    .ml(px(-1.0))
                    .w(px(2.0))
                    .h_full()
                    .bg(rgb(theme().radios[0])),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                    s.grab_fine(bar, event.position);
                    cx.notify();
                }),
            )
            .child(Self::finger(cx, move |s, position| {
                s.grab_fine(bar, position);
                true
            }))
            .when(desk(), |d| {
                d.on_scroll(cx.listener(move |s, event: &ScrollEvent, _, cx| {
                    cx.stop_propagation();
                    let steps = s.scroll_steps(&event.delta);
                    if steps != 0.0 {
                        s.turn_rig(s.rig_tuned(), steps * step);
                        cx.notify();
                    }
                }))
            });
        row()
            .flex_1()
            .min_w_0()
            .gap(px(tight(8.0)))
            .child(line)
            .child(width)
    }

    /// A band from its beginning to its end. A click goes to that place.
    fn band_bar(&self, bar: Bar, cx: &mut Context<Self>) -> Div {
        let (from, to, here) = (bar.from, bar.to, bar.at.is_some());
        let part = bar.at.map(|hz| ((hz - from) / (to - from)) as f32);
        let label = |hz: f64| div().silent(crate::transceiver::face::short_mhz(hz));
        let lines = marks(from, to, marks_apart(to - from, 10.0));
        let picture = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                let (w, h) = (bounds.size.width, bounds.size.height);
                for (_, part) in &lines {
                    let at = point(bounds.origin.x + w * *part, bounds.origin.y + h * 0.75);
                    let area = Bounds::new(at, size(px(1.0), h * 0.25));
                    window.paint_quad(fill(area, rgb(hue().mark)));
                }
            },
        )
        .absolute()
        .size_full();
        let name = match here {
            true => bold(bar.name.clone()).text_color(rgb(hue().text_strong)),
            false => dim(bar.name.clone()),
        };
        let key = bar.key.clone();
        let touched = key.clone();
        let line = self
            .bar_keys(bar, cx)
            .h(px(sized(34.0, 24.0)))
            .when(here, |d| d.bg(rgb(mix(hue().well, hue().text, 0.12))))
            .child(picture)
            .child(
                row()
                    .absolute()
                    .size_full()
                    .px(px(tight(8.0)))
                    .justify_between()
                    .text_size(px(small()))
                    .text_color(rgb(if here {
                        hue().text_soft
                    } else {
                        hue().text_faint
                    }))
                    .child(label(from))
                    .child(label(to)),
            )
            .children(part.map(|part| {
                div()
                    .absolute()
                    .top_0()
                    .left(relative(part.min(0.995)))
                    .ml(px(-1.0))
                    .w(px(3.0))
                    .h_full()
                    .bg(rgb(theme().radios[0]))
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                    s.grab_rig_band(&key, from, to, event.position);
                    cx.notify();
                }),
            )
            .child(Self::finger(cx, move |s, position| {
                s.grab_rig_band(&touched, from, to, position);
                true
            }));
        row()
            .gap(px(tight(8.0)))
            .child(name.flex_none().w(px(wide(48.0))).whitespace_nowrap())
            .child(line)
    }

    /// A bar as the keyboard and a screen reader know it.
    fn bar_keys(&self, bar: Bar, cx: &mut Context<Self>) -> Stateful<Div> {
        let (from, to, step) = (bar.from, bar.to, bar.step);
        let middle = from + (to - from) / 2.0;
        let turn = move |s: &mut Self, steps: f64| {
            let name = s.rig_tuned();
            match s.rig_value(name) {
                Some(hz) if (from..=to).contains(&hz) => s.tune_rig(name, hz + steps * step),
                // From another band one lands in the middle.
                _ => s.tune_rig(name, (middle / step).round() * step),
            }
        };
        let by = |steps: f64| {
            cx.listener(move |s, _: &(), _, cx| {
                turn(s, steps);
                cx.notify();
            })
        };
        let (less, more) = (by(-1.0), by(1.0));
        let part = bar.at.map_or(0.0, |hz| (hz - from) / (to - from) * 100.0);
        let value = match bar.at {
            Some(hz) => format!("{} MHz", mhz(hz)),
            None => "Not here".into(),
        };
        div()
            .id(SharedString::from(bar.key.clone()))
            .control(Role::Slider)
            .named(format!("Tuning bar {}", bar.name))
            .valued(value)
            .percent(part as f32, 1.0)
            .on_reader(AccessibleAction::Decrement, move |_, window, cx| {
                less(&(), window, cx)
            })
            .on_reader(AccessibleAction::Increment, move |_, window, cx| {
                more(&(), window, cx)
            })
            .on_key_down(cx.listener(move |s, event: &KeyDownEvent, _, cx| {
                let steps = match event.keystroke.key.as_str() {
                    _ if event.keystroke.modifiers.modified() => return,
                    "left" | "down" => -1.0,
                    "right" | "up" => 1.0,
                    "pagedown" => -10.0,
                    "pageup" => 10.0,
                    _ => return,
                };
                turn(s, steps);
                cx.stop_propagation();
                cx.notify();
            }))
            .relative()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(tight(6.0)))
            .bg(rgb(hue().well))
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .child(self.rig_place(bar.key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_have_round_marks() {
        assert_eq!(marks_apart(10e3, 5.0), 2e3);
        assert_eq!(marks_apart(350e3, 10.0), 50e3);
        let all = marks(14_195_000.0, 14_205_000.0, 2e3);
        assert_eq!(all.len(), 5);
        assert_eq!(all[0], (14_196_000.0, 0.1));
    }
}
