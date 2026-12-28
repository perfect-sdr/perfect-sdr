// SPDX-License-Identifier: MPL-2.0

//! The chart of a pass: how high the satellite is, a second curve, and a mark for the moment that the map and the numbers
//! show too.

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::ActionData;
use gpui::{
    AccessibleAction, Context, CursorStyle, Div, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, TextAlign, px, rgb,
};

use super::super::*;
use crate::draw::{Brush, drawing};
use crate::orbit::Pass;
use crate::sat::axes::times;
use crate::sat::tables::{CHART, CURVE, SWAP, Spot, span};
use crate::words::prelude::*;

/// Space around the curves for the scales: left, right, top and bottom.
const LEFT: f32 = 42.0;
const RIGHT: f32 = 50.0;
const TOP: f32 = 20.0;
const BOTTOM: f32 = 20.0;
/// Height of the card with the chart below a map, and that of a window that has room for it.
pub const STRIP: f32 = 164.0;
const ROOM: f32 = 780.0;
/// One press of an arrow key, in percent of the pass.
const STEP: f32 = 1.0;

/// The part of the pass at this place in the window, from 0 to 1.
fn part_at(x: Pixels, area: Bounds<Pixels>) -> f32 {
    let (from, width) = (area.left() + px(LEFT), area.size.width - px(LEFT + RIGHT));
    if width <= px(1.0) {
        return 0.0;
    }
    ((x - from) / width).clamp(0.0, 1.0)
}

impl Station {
    /// Whether the chart is shown below a map.
    pub(in crate::tablet) fn has_chart_strip(&self) -> bool {
        self.is_on(CHART) && self.window.1 >= ROOM && self.pass_in_view().is_some()
    }

    fn hold_moment(&mut self, part: f32) {
        self.set_value(Slider::PassTime, part * 100.0);
    }

    /// The curves of a pass. It fills what is around it, and a click or a drag chooses the moment.
    pub fn pass_chart(&self, pass: &Pass, cx: &mut Context<Self>) -> Stateful<Div> {
        let spots = self.curve(pass);
        let chart = self.chart_of(&spots);
        let moment = self.moment_of(pass);
        let here = moment.and_then(|time| self.spot_at(pass.satellite, time));
        let ahead = self.sat_wall(chart.from) - chart.from;
        let color = self.mark_color();
        let whole = (chart.to - chart.from).max(1.0);
        let mark = here.map(|spot| {
            let part = ((spot.time - chart.from) / whole).clamp(0.0, 1.0) as f32;
            let line = &chart.main;
            let main = line.axis.place(self.on_curve(line.curve, &spot));
            let second = chart.second.as_ref();
            let second = second.map(|l| l.axis.place(self.on_curve(l.curve, &spot)));
            let words = line.label(self.on_curve(line.curve, &spot));
            (part, main, second, words)
        });
        // As many as there can be; the drawing leaves out what has no room.
        let labels = times(
            chart.from,
            chart.to,
            (self.window.0 / 90.0).clamp(4.0, 12.0),
            ahead,
        );
        let labels: Vec<(f32, String)> = labels
            .into_iter()
            .map(|t| (((t - chart.from) / whole) as f32, self.sat_minute(t + 0.5)))
            .collect();
        let paint = move |b: &mut Brush| {
            b.scale = 1.0;
            let (width, height) = b.size;
            let (w, h) = (width - LEFT - RIGHT, height - TOP - BOTTOM);
            if w < 40.0 || h < 20.0 {
                return;
            }
            let to = |(x, y): (f32, f32)| (LEFT + x * w, TOP + (1.0 - y.clamp(0.0, 1.0)) * h);
            for part in &chart.main.parts {
                let (Some(first), Some(last)) = (part.first(), part.last()) else {
                    continue;
                };
                let mut hill: Vec<_> = part.iter().map(|p| to(*p)).collect();
                hill.extend([to((last.0, 0.0)), to((first.0, 0.0))]);
                b.shape(&hill, None, clear(color, 0x38));
            }
            let text = hue().text_dim;
            for value in chart.main.axis.steps() {
                let (_, y) = to((0.0, chart.main.axis.place(value)));
                b.rect(LEFT, y, w, 1.0, rgb(hue().line));
                let label = chart.main.label(value);
                b.text(
                    &label,
                    (LEFT - 6.0, y + 4.0),
                    11.0,
                    TextAlign::Right,
                    text,
                    None,
                );
            }
            // A label needs this much with the space beside it.
            let every = (46.0 * labels.len() as f32 / w).ceil().max(1.0) as usize;
            for (x, label) in labels.iter().step_by(every) {
                let (x, y) = to((*x, 0.0));
                b.rect(x, TOP, 1.0, h, rgb(hue().line));
                b.text(label, (x, y + 15.0), 11.0, TextAlign::Center, text, None);
            }
            let name = chart.main.name();
            b.text(&name, (LEFT, TOP - 6.0), 11.0, TextAlign::Left, color, None);
            if let Some(second) = &chart.second {
                let points = |p: &Vec<(f32, f32)>| p.iter().map(|p| to(*p)).collect();
                let parts: Vec<Vec<_>> = second.parts.iter().map(points).collect();
                b.shapes(&parts, Some(1.5), Some(4.0), rgb(hue().text_soft));
                for value in second.axis.steps() {
                    let (x, y) = to((1.0, second.axis.place(value)));
                    let label = second.label(value);
                    b.text(
                        &label,
                        (x + 6.0, y + 4.0),
                        11.0,
                        TextAlign::Left,
                        text,
                        None,
                    );
                }
                let at = (LEFT + w, TOP - 6.0);
                b.text(
                    &second.name(),
                    at,
                    11.0,
                    TextAlign::Right,
                    hue().text_soft,
                    None,
                );
            }
            for part in &chart.main.parts {
                let points: Vec<_> = part.iter().map(|p| to(*p)).collect();
                b.shape(&points, Some(2.0), rgb(color));
            }
            let Some((part, main, second, words)) = mark else {
                return;
            };
            let strong = hue().text_strong;
            let (x, y) = to((part, main));
            b.rect(x - 0.75, TOP, 1.5, h, rgb(strong));
            if let Some(second) = second {
                b.circle(to((part, second)), 3.0, None, rgb(hue().text_soft));
            }
            b.circle((x, y), 4.5, None, rgb(color));
            let (x, align) = match part > 0.8 {
                true => (x - 8.0, TextAlign::Right),
                false => (x + 8.0, TextAlign::Left),
            };
            let y = (y - 6.0).max(TOP + 13.0);
            b.text(&words, (x, y), 13.0, align, strong, Some(hue().panel));
        };
        let area = Rc::new(Cell::new(Bounds::default()));
        let noted = area.clone();
        let (pressed, moved) = (area.clone(), area);
        let percent = match self.tablet.ahead {
            true => self.value(Slider::PassTime),
            false => mark_part(moment, pass),
        };
        let step =
            move |s: &mut Self, by: f32| s.hold_moment((percent + by).clamp(0.0, 100.0) / 100.0);
        let change = |by: f32| {
            cx.listener(move |s, _: &(), _, cx| {
                step(s, by);
                cx.notify();
            })
        };
        let (less, more) = (change(-STEP), change(STEP));
        let set = cx.listener(|s, to: &f64, _, cx| {
            s.hold_moment((*to as f32).clamp(0.0, 100.0) / 100.0);
            cx.notify();
        });
        let words = self.spot_words(pass).join(", ");
        div()
            .id("chart")
            .control(Role::Slider)
            .named(Slider::PassTime.name())
            .valued(words)
            .percent(percent, STEP)
            .on_reader(AccessibleAction::Decrement, move |_, window, cx| {
                less(&(), window, cx)
            })
            .on_reader(AccessibleAction::Increment, move |_, window, cx| {
                more(&(), window, cx)
            })
            .on_reader(AccessibleAction::SetValue, move |data, window, cx| {
                if let Some(ActionData::NumericValue(value)) = &data {
                    set(value, window, cx)
                }
            })
            .on_key_down(cx.listener(move |s, event: &KeyDownEvent, _, cx| {
                let by = match event.keystroke.key.as_str() {
                    _ if event.keystroke.modifiers.modified() => return,
                    "left" | "down" => -STEP,
                    "right" | "up" => STEP,
                    "pagedown" => -10.0 * STEP,
                    "pageup" => 10.0 * STEP,
                    "home" => -100.0,
                    "end" => 100.0,
                    _ => return,
                };
                step(s, by);
                cx.stop_propagation();
                cx.notify();
            }))
            .relative()
            .size_full()
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                canvas(move |bounds, _, _| noted.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(drawing(1.0, paint))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                    s.sat.tables.holds = true;
                    s.hold_moment(part_at(event.position.x, pressed.get()));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |s, event: &MouseMoveEvent, _, cx| {
                s.sat.tables.holds &= event.pressed_button == Some(MouseButton::Left);
                if s.sat.tables.holds {
                    s.hold_moment(part_at(event.position.x, moved.get()));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _: &MouseUpEvent, _, _| s.sat.tables.holds = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _: &MouseUpEvent, _, _| s.sat.tables.holds = false),
            )
    }

    /// Time, place in the sky, height, distance and Doppler at the moment of the chart, or at the highest point of a pass
    /// that does not run.
    pub fn spot_words(&self, pass: &Pass) -> Vec<String> {
        let time = self.moment_of(pass).unwrap_or(pass.top);
        let Some(spot) = self.spot_at(pass.satellite, time) else {
            return Vec::new();
        };
        let Spot {
            azimuth,
            elevation,
            height,
            distance,
            ..
        } = spot;
        let mut all = vec![
            format!("{} {}", self.sat_second(time), self.sat_zone()),
            format!("Azimuth {azimuth:.0}°"),
            format!("Elevation {elevation:.0}°"),
            format!("Height {}", self.sat_far(height)),
            format!("Distance {}", self.sat_far(distance)),
        ];
        let seen = self.sky.view(pass.satellite, time);
        if let Some(shift) = seen.and_then(|v| self.doppler_of(pass.satellite, &v)) {
            all.push(minus(format!("Doppler {:+.1} kHz", tenths(shift))));
        }
        all
    }

    /// The buttons to the passes before and after, which pass it is, and the numbers of its moment.
    pub(super) fn chart_head(&self, pass: &Pass, cx: &mut Context<Self>) -> Div {
        let way = |id: &'static str, name: &'static str, by: isize, cx: &mut Context<Self>| {
            chip(id, "", false)
                .w(px(tight(34.0)))
                .h(px(tight(30.0)))
                .px(px(0.0))
                .child(if by < 0 { "\u{2039}" } else { MORE })
                .named(name)
                .on_click(Self::act(cx, move |s| s.step_pass(by)))
        };
        let title = format!(
            "{}, {} {}, {} to {}, up to {:.0}°",
            pass.satellite().name,
            self.sat_weekday(pass.rise),
            self.sat_date(pass.rise),
            self.sat_minute(pass.rise),
            self.sat_minute(pass.set),
            pass.highest
        );
        let ahead = self.tablet.ahead;
        let words = self.spot_words(pass).into_iter().enumerate();
        let words = words.map(|(i, w)| match i {
            0 => bold(w).text_color(rgb(hue().text_strong)),
            _ => dim(w).text_color(rgb(hue().text_soft)),
        });
        row()
            .flex_none()
            .flex_wrap()
            .gap_x(px(tight(12.0)))
            .gap_y(px(tight(4.0)))
            .child(
                row()
                    .max_w_full()
                    .gap(px(tight(6.0)))
                    .child(way("pass before", "Previous pass", -1, cx))
                    .child(way("pass after", "Next pass", 1, cx))
                    .child(
                        headline(title)
                            .ml(px(tight(4.0)))
                            .min_w_0()
                            .whitespace_normal(),
                    )
                    .children(self.info(CHART, cx)),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap_x(px(tight(12.0)))
                    .text_size(px(small()))
                    .whitespace_nowrap()
                    .children(words)
                    .when(ahead, |d| {
                        d.child(
                            chip("chart now", "Back to now", MAIN)
                                .h(px(tight(28.0)))
                                .on_click(Self::act(cx, |s| s.tablet.ahead = false)),
                        )
                    }),
            )
    }

    /// What the second curve shows, and which of the two is the large one.
    pub(super) fn chart_choices(&self, cx: &mut Context<Self>) -> Div {
        let curves = self.option_segments(CURVE, cx);
        let swapped = self.is_on(SWAP);
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(
                self.label(CURVE, CURVE, cx)
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(curves)
            .child(chip("swap", SWAP, swapped).on_click(Self::act(cx, |s| s.toggle(SWAP))))
    }

    /// The chart of the chosen pass in a card, to put below a map.
    pub(in crate::tablet) fn chart_strip(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let pass = self.pass_in_view()?;
        Some(self.chart_card(&pass, STRIP, cx))
    }

    /// The same with this height.
    pub fn chart_card(&self, pass: &Pass, height: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        card()
            .id("pass chart")
            .flex_none()
            .h(px(height))
            .px(px(tight(12.0)))
            .py(px(tight(8.0)))
            .gap(px(tight(2.0)))
            .child(self.chart_head(pass, cx))
            .child(div().flex_1().min_h_0().child(self.pass_chart(pass, cx)))
    }

    /// How long the pass is and how it goes, for the line above the schedule.
    pub(super) fn pass_words(&self, pass: &Pass) -> String {
        let [rise, _, set] = pass.azimuths.map(crate::orbit::compass);
        format!(
            "{}, {} {}, {} to {}, up to {:.0}°, {rise} to {set}, {}",
            pass.satellite().name,
            self.sat_weekday(pass.rise),
            &self.sat_date(pass.rise)[5..],
            self.sat_minute(pass.rise),
            self.sat_minute(pass.set),
            pass.highest,
            span(pass.set - pass.rise),
        )
    }
}

/// How far a pass is at this moment, in percent.
fn mark_part(moment: Option<f64>, pass: &Pass) -> f32 {
    moment.map_or(0.0, |t| {
        ((t - pass.rise) / (pass.set - pass.rise) * 100.0).clamp(0.0, 100.0) as f32
    })
}

/// Rounded, so that nothing is written as less than zero that is shown as zero.
fn tenths(value: f64) -> f64 {
    (value * 10.0).round() / 10.0 + 0.0
}
