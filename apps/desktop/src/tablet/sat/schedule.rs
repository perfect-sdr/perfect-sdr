// SPDX-License-Identifier: MPL-2.0

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, TextAlign, px, rgb};

use super::super::*;
use crate::draw::drawing;
use crate::orbit::{Outlook, Pass, SATELLITES};
use crate::sat::axes::times;
use crate::sat::tables::{SPAN, span};
use crate::words::prelude::*;

/// Colors of the bars, which go around if there are more satellites.
const COLORS: [u32; 8] = [
    0x5b9bd5, 0xe0a03c, 0x6bb36b, 0xc96a8e, 0x9a86d0, 0x4fb3ab, 0xd07a50, 0xa8a84e,
];
/// A few pixels beside a bar still count.
const NEAR: f32 = 4.0;
/// Room for the times above the bars.
const AXIS: f32 = 34.0;

/// The time that the schedule shows, and what is drawn behind the bars.
#[derive(Clone)]
struct Scale {
    start: f64,
    whole: f64,
    now: f64,
    /// Place from 0 to 1, what stands there, and whether a day begins.
    lines: Rc<Vec<(f32, String, bool)>>,
    pointer: Option<f32>,
    /// The chosen pass, which is lit through all lines.
    chosen: Option<(f32, f32)>,
}

impl Scale {
    fn place(&self, time: f64) -> f32 {
        ((time - self.start) / self.whole) as f32
    }
}

impl Station {
    /// One line for each satellite with a bar for each pass.
    pub(super) fn sat_schedule(&mut self, cx: &mut Context<Self>) -> Div {
        self.ask_schedule();
        let passes = self.schedule_passes();
        let names = match self.phone.on {
            true => 86.0,
            false => 124.0,
        };
        let room = self.view_room() - names - 24.0;
        let time = self.sky_time();
        let whole = self.schedule_hours() * 3600.0;
        // A pass that is running is seen from a little before now.
        let start = time - whole * 0.02;
        let zone = self.sat_wall(time) - time;
        let chosen = self.pass_in_view();
        let lines = times(start, start + whole, room / 58.0, zone);
        let lines = lines.into_iter().map(|t| {
            let day = (t + zone + 0.5).rem_euclid(86_400.0) < 1.0;
            let words = match day {
                true => format!(
                    "{} {}",
                    self.sat_weekday(t + 0.5),
                    &self.sat_date(t + 0.5)[5..]
                ),
                false => self.sat_minute(t + 0.5),
            };
            (((t - start) / whole) as f32, words, day)
        });
        let mut scale = Scale {
            start,
            whole,
            now: time,
            lines: Rc::new(lines.collect()),
            pointer: None,
            chosen: None,
        };
        scale.pointer = self.sat.tables.pointer.map(|t| scale.place(t));
        scale.chosen = chosen.map(|p| (scale.place(p.rise), scale.place(p.set)));

        let over = self.sat.tables.over.or(chosen);
        let words = over.map_or(String::new(), |p| {
            let also: Vec<&str> = passes
                .iter()
                .filter(|o| o.satellite != p.satellite && o.rise < p.set && p.rise < o.set)
                .map(|o| o.satellite().name)
                .collect();
            match also.is_empty() {
                true => self.pass_words(&p),
                false => format!(
                    "{}. At the same time: {}",
                    self.pass_words(&p),
                    also.join(", ")
                ),
            }
        });
        let busy = self.sat.tables.all.is_busy();
        let count = match (busy, passes.len()) {
            (true, _) => "Calculating the passes.".to_string(),
            (_, 1) => "1 pass".into(),
            (_, n) => format!("{n} passes"),
        };
        let top = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(self.sliding_choice(SPAN, cx))
            .children(self.info("Schedule", cx))
            .child(dim(format!("{count}, {}", self.sat_zone())))
            .child(div().flex_1())
            .child(self.table_buttons(cx));
        let wanted = self.satellites_wanted();
        let rows: Vec<_> = wanted
            .iter()
            .enumerate()
            .map(|(i, satellite)| {
                let own = passes.iter().filter(|p| p.satellite == *satellite);
                let own: Rc<Vec<Pass>> = Rc::new(own.copied().collect());
                self.schedule_line(i, *satellite, own, names, &scale, cx)
            })
            .collect();
        let axis = scale.clone();
        let head = row()
            .flex_none()
            .h(px(AXIS))
            .child(
                dim("Satellite")
                    .flex_none()
                    .w(px(names))
                    .pl(px(8.0))
                    .text_size(px(small())),
            )
            .child(div().flex_1().h_full().child(drawing(1.0, move |b| {
                b.scale = 1.0;
                let (w, h) = b.size;
                // The names of days go first, and take the room of times beside them.
                let mut taken: Vec<f32> = Vec::new();
                for wanted in [true, false] {
                    for (x, words, day) in axis.lines.iter().filter(|l| l.2 == wanted) {
                        let x = (x * w).clamp(22.0, (w - 24.0).max(22.0));
                        if taken.iter().any(|t| (t - x).abs() < 50.0) {
                            continue;
                        }
                        taken.push(x);
                        let color = if *day {
                            hue().text_strong
                        } else {
                            hue().text_dim
                        };
                        b.text(words, (x, h - 9.0), 12.0, TextAlign::Center, color, None);
                    }
                }
            })));
        let list = column()
            .id("schedule")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(px(4.0))
            .children(rows)
            .on_hover(cx.listener(|s, on: &bool, _, cx| {
                if !on {
                    (s.sat.tables.over, s.sat.tables.pointer) = (None, None);
                    cx.notify();
                }
            }));
        let table = card()
            .flex_1()
            .min_h_0()
            .px(px(4.0))
            .py(px(tight(6.0)))
            .gap(px(0.0));
        let table = match self.why_no_schedule(&wanted) {
            Some(()) => table.child(column().p(px(14.0)).child(self.pass_help(cx))),
            None => table.child(head).child(self.scrolls("schedule", list, cx)),
        };
        let strip = self.has_chart_strip().then(|| self.chart_strip(cx));
        column()
            .child(top)
            .child(
                div()
                    .flex_none()
                    .min_h(px(wide(20.0)))
                    .truncate()
                    .text_color(rgb(hue().text_soft))
                    .child(words),
            )
            .child(table)
            .children(strip.flatten())
    }

    /// Whether there is nothing to show because the place or all orbits are missing.
    fn why_no_schedule(&self, wanted: &[usize]) -> Option<()> {
        let missing = |i: &usize| {
            let outlook = self.sky.outlook(*i, now());
            matches!(outlook, Outlook::NoData | Outlook::NoLocation)
        };
        wanted.iter().all(missing).then_some(())
    }

    fn schedule_line(
        &self,
        i: usize,
        satellite: usize,
        passes: Rc<Vec<Pass>>,
        names: f32,
        scale: &Scale,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let color = COLORS[i % COLORS.len()];
        let current = self.pass_in_view();
        let up = matches!(self.sky.outlook(satellite, now()), Outlook::Fixed(true));
        let bars: Vec<(f32, f32, f32, bool)> = passes
            .iter()
            .map(|p| {
                let chosen = current.is_some_and(|c| c.is_same(p));
                let high = (p.highest / 90.0) as f32;
                (scale.place(p.rise), scale.place(p.set), high, chosen)
            })
            .collect();
        let back = scale.clone();
        let picture = drawing(1.0, move |b| {
            b.scale = 1.0;
            let (w, h) = b.size;
            for (x, _, day) in back.lines.iter() {
                let (wide, color) = if *day {
                    (2.0, hue().mark)
                } else {
                    (1.0, hue().line)
                };
                b.rect(x * w, 0.0, wide, h, rgb(color));
            }
            if let Some((from, to)) = back.chosen {
                let (from, to) = (from.max(0.0) * w, to.min(1.0) * w);
                if from < to {
                    b.rect(
                        from,
                        0.0,
                        (to - from).max(2.0),
                        h,
                        clear(hue().text_strong, 0x18),
                    );
                }
            }
            if up {
                b.rect(0.0, h - 5.0, w, 4.0, rgb(color));
            }
            for (from, to, high, chosen) in bars {
                let (from, to) = (from.max(0.0) * w, to.min(1.0) * w);
                let tall = (h - 4.0) * (0.25 + 0.75 * high);
                b.rect(from, h - 1.0 - tall, (to - from).max(2.5), tall, rgb(color));
                if chosen {
                    b.rect(
                        from,
                        h - 1.0 - tall,
                        (to - from).max(2.5),
                        2.0,
                        rgb(hue().text_strong),
                    );
                }
            }
            if let Some(x) = back.pointer {
                b.rect(x * w, 0.0, 1.0, h, rgb(hue().text_dim));
            }
            b.rect(
                back.place(back.now) * w,
                0.0,
                2.0,
                h,
                rgb(hue().text_strong),
            );
        });
        let area = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let (noted, moved) = (area.clone(), area.clone());
        let (start, whole) = (scale.start, scale.whole);
        let find = {
            let passes = passes.clone();
            move |x: Pixels, area: Bounds<Pixels>| -> (f64, Option<Pass>) {
                let width = area.size.width.max(px(1.0));
                let time = start + f64::from((x - area.left()) / width) * whole;
                let near = whole * f64::from(px(NEAR) / width);
                let far = |p: &Pass| (p.rise - time).max(time - p.set).max(0.0);
                let nearest = passes.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
                (time, nearest.filter(|p| far(p) <= near).copied())
            }
        };
        let look = find.clone();
        let time = self.sky_time();
        let about = match passes.first() {
            _ if up => "always in view".to_string(),
            Some(p) if p.rise <= time => format!("sets in {}", span(p.set - time)),
            Some(p) => format!("rises in {}", span(p.rise - time)),
            None => "no pass".into(),
        };
        let name = format!("{}, {about}", SATELLITES[satellite].name);
        row()
            .id(("line", satellite))
            .flex_none()
            .h(px(sized(34.0, 30.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(
                row()
                    .id("name")
                    .flex_none()
                    .w(px(names))
                    .h_full()
                    .px(px(8.0))
                    .cursor_pointer()
                    .when(satellite == self.tracked, |d| {
                        d.bg(rgb(hue().button)).rounded(px(7.0))
                    })
                    .child(bold(SATELLITES[satellite].name).truncate())
                    .named(name)
                    .pressed(satellite == self.tracked)
                    .on_click(Self::act(cx, move |s| {
                        s.track(satellite);
                        s.tablet.ahead = false;
                    })),
            )
            .child(
                div()
                    .id("bars")
                    .relative()
                    .flex_1()
                    .h_full()
                    .cursor_pointer()
                    .overflow_hidden()
                    .child(
                        canvas(move |bounds, _, _| noted.set(bounds), |_, (), _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(picture)
                    .on_mouse_move(cx.listener(move |s, event: &MouseMoveEvent, _, cx| {
                        let (time, pass) = look(event.position.x, moved.get());
                        (s.sat.tables.pointer, s.sat.tables.over) = (Some(time), pass);
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                            if let (_, Some(pass)) = find(event.position.x, area.get()) {
                                s.choose_sat_pass(&pass);
                                cx.notify();
                            }
                        }),
                    ),
            )
    }
}
