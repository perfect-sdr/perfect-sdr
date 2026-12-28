// SPDX-License-Identifier: MPL-2.0

//! One more satellite in a window of its own: where it is, its numbers and its next passes. The radio stays with the
//! followed one.

use gpui::{Context, Div};

use super::*;
use crate::draw::section;
use crate::orbit::{Outlook, SATELLITES};
use crate::satellites::minutes;
use crate::theme::theme;

/// Below this width the passes are below the numbers.
const NARROW: f32 = 560.0;

impl Station {
    pub fn satellite_window(&mut self, index: usize, cx: &mut Context<Self>) -> Div {
        let time = self.sky_time();
        let satellite = &SATELLITES[index];
        let (width, height) = self.window;
        let narrow = width < NARROW;
        let color = theme().radios[index % theme().radios.len()];
        let scene = self.sat_scene(&[index], time, color);
        let map = section((0.0, 4.0, 360.0, 168.0), true, move |b| scene.paint(b));
        let clock = format!(
            "{}{} {}",
            match self.is_sky_elsewhen() {
                true => format!("{} ", self.sat_date(time)),
                false => String::new(),
            },
            self.sat_second(time),
            self.sat_zone()
        );
        let map = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px((width * 168.0 / 360.0).min(height * 0.62)))
            .overflow_hidden()
            .bg(rgb(theme().sea))
            .child(map)
            .child(
                div()
                    .absolute()
                    .right(px(8.0))
                    .top(px(6.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(theme().radius))
                    .bg(clear(hue().background, 0xd1))
                    .child(clock),
            );
        let (at, view) = (self.sky.at(index, time), self.sky.view(index, time));
        let pass = self.pass_at(index, time);
        let headline = match pass {
            Some(p) if p.rise <= time => format!("Sets in {}", minutes(p.set - time)),
            Some(p) => format!("Rises in {}", minutes(p.rise - time)),
            None => match self.sky.outlook(index, time) {
                Outlook::NoLocation => "Your location is missing".into(),
                Outlook::Fixed(true) => "Always in view".into(),
                Outlook::Fixed(false) => "Never in view".into(),
                Outlook::NoData => self.orbit_note(index),
                _ => "No pass in ten days".into(),
            },
        };
        let unknown = || "Unknown".to_string();
        let seen = |text: &dyn Fn(perfect_sdr_orbit::View) -> String| {
            view.map_or_else(unknown, |v| minus(text(v)))
        };
        let facts = [
            ("Azimuth", seen(&|v| format!("{:.1}°", v.azimuth))),
            ("Elevation", seen(&|v| format!("{:.1}°", v.elevation))),
            ("Distance", seen(&|v| self.sat_far(v.distance))),
            (
                "Height",
                at.map_or_else(unknown, |p| self.sat_far(p.height)),
            ),
        ];
        let is_followed = index == self.tracked;
        let numbers = column()
            .flex_none()
            .gap(px(3.0))
            .map(|d| match narrow {
                true => d.w_full(),
                false => d.w(px(230.0)),
            })
            .child(
                bold(headline)
                    .text_size(px(normal() + 3.0))
                    .line_height(px(24.0))
                    .text_color(rgb(hue().text_strong)),
            )
            .children(facts.map(|(name, value)| {
                row()
                    .justify_between()
                    .whitespace_nowrap()
                    .child(dim(name))
                    .child(value)
            }))
            .child(match is_followed {
                true => dim("This is the followed satellite").pt(px(4.0)),
                false => div().pt(px(4.0)).child(
                    button("follow", "Follow it with the radio", false)
                        .on_click(Self::act(cx, move |s| s.track(index))),
                ),
            });
        let later = self
            .sky
            .passes(time.max(now()))
            .filter(|p| p.satellite == index && p.set > time);
        let later = later.take(40).map(|p| {
            row()
                .h(px(24.0))
                .gap(px(10.0))
                .whitespace_nowrap()
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(div().w(px(74.0)).child(format!(
                    "{} {}",
                    self.sat_weekday(p.rise),
                    &self.sat_date(p.rise)[8..]
                )))
                .child(format!(
                    "{} to {}",
                    self.sat_minute(p.rise),
                    self.sat_minute(p.set)
                ))
                .child(div().flex_1())
                .child(dim(format!("Up to {:.0}°", p.highest)))
        });
        let later: Vec<_> = later.collect();
        let none = later
            .is_empty()
            .then(|| dim("No later pass is known.").whitespace_normal());
        let list = column()
            .id("window passes")
            .flex_1()
            .min_h_0()
            .pr(px(10.0))
            .overflow_y_scroll()
            .children(later)
            .children(none);
        let passes = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                dim(format!(
                    "Next passes of {}, {}",
                    satellite.name,
                    self.sat_zone()
                ))
                .flex_none()
                .truncate()
                .text_size(px(small())),
            )
            .child(self.scrolls("window passes", list, cx));
        let below = div()
            .flex()
            .flex_1()
            .min_h_0()
            .p(px(10.0))
            .gap(px(if narrow { 8.0 } else { 20.0 }))
            .when(narrow, |d| d.flex_col())
            .child(numbers)
            .child(passes);
        column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(map)
            .child(below)
    }
}
