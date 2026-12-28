// SPDX-License-Identifier: MPL-2.0

//! The buttons that show the sky at another time, above every view of the satellites.

use gpui::{Context, Div, FontWeight};

use super::*;
use crate::sat::maps::{AT, SPEEDS, STEPS};

/// From this width on everything is in one line.
const ONE_LINE: f32 = 1010.0;
/// Below this width the steps are in a line of their own.
const NARROW: f32 = 560.0;

impl Station {
    /// Width that a view of the satellites has.
    pub(super) fn sat_width(&self) -> f32 {
        let window = self.window.0;
        match () {
            _ if phone() => window - 20.0,
            _ if desk() => window - RAIL - 320.0 - 28.0,
            _ if self.is_upright() => window - RAIL - 24.0,
            _ if window < wide(1250.0) => window - RAIL - 344.0,
            _ => window - RAIL - 384.0,
        }
    }

    /// Opens the buttons for another time. Its words say which time the views show.
    pub(in crate::tablet) fn time_pill(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let elsewhen = self.is_sky_elsewhen();
        let words = match elsewhen {
            true => self.sat_minute(self.sky_time()),
            false => crate::words::t("Now").to_string(),
        };
        pill("sky time", format!("{words} {DOWN}"), elsewhen)
            .flex_none()
            .named(AT)
            .on_click(Self::act(cx, |s| s.sat.maps.open = !s.sat.maps.open))
    }

    pub fn has_time_bar(&self) -> bool {
        self.sat.maps.open || self.is_sky_elsewhen()
    }

    fn time_lines(&self) -> usize {
        match self.sat_width() {
            w if w >= ONE_LINE => 1,
            w if w >= NARROW => 2,
            _ => 3,
        }
    }

    /// How much lower a map on a computer has to be for the bar and the gap below it.
    pub(in crate::tablet) fn time_bar_height(&self) -> f32 {
        match self.has_time_bar() {
            true => 48.0 + 40.0 * (self.time_lines() - 1) as f32,
            false => 0.0,
        }
    }

    pub(in crate::tablet) fn time_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.has_time_bar().then(|| self.time_buttons(cx))
    }

    pub fn time_buttons(&self, cx: &mut Context<Self>) -> Div {
        let time = self.sky_time();
        let elsewhen = self.is_sky_elsewhen();
        let high = px(sized(38.0, 30.0));
        let words = format!(
            "{} {} {}",
            self.sat_weekday(time),
            self.sat_date(time),
            self.sat_second(time)
        );
        let shown = row()
            .flex_none()
            .gap(px(6.0))
            .whitespace_nowrap()
            .child(
                bold(words)
                    .font_weight(match elsewhen {
                        true => BOLD,
                        false => FontWeight::NORMAL,
                    })
                    .text_color(rgb(match elsewhen {
                        true => hue().text_strong,
                        false => hue().text_soft,
                    })),
            )
            .child(dim(self.sat_zone()));
        let step = |seconds: f64, words: &'static str, later: bool, cx: &mut Context<Self>| {
            let (sign, by) = match later {
                true => ("+", seconds),
                false => ("\u{2212}", -seconds),
            };
            let label = format!("{sign}{}", crate::words::t(words));
            chip(SharedString::from(format!("step {by}")), label, false)
                .flex_none()
                .h(high)
                .px(px(tight(10.0)))
                .on_click(Self::act(cx, move |s| s.step_sky(by)))
        };
        let back: Vec<_> = STEPS
            .map(|(by, words, _)| step(by, words, false, cx))
            .into();
        let on = STEPS.into_iter().rev();
        let on: Vec<_> = on.map(|(by, words, _)| step(by, words, true, cx)).collect();
        let steps = row()
            .id("time steps")
            .gap(px(tight(6.0)))
            .overflow_x_scroll()
            .children(back)
            .children(on);
        let speed = elsewhen.then(|| self.sky_speed());
        let speeds = Self::segments("sky speeds", SPEEDS, speed, cx, |s, speed| {
            s.set_sky_speed(speed)
        });
        let field = row()
            .flex_none()
            .w(px(sized(180.0, 150.0)))
            .child(self.field(AT, "19:30 or +3 h", cx).flex_1().min_w_0());
        let typed = row().flex_none().gap(px(tight(6.0))).child(field).child(
            chip("go to time", "Go", false)
                .h(high)
                .on_click(Self::act(cx, Self::go_to_typed_time)),
        );
        let leave = match elsewhen {
            true => chip("back to now", "Back to now", MAIN),
            false => chip("back to now", "Close", false),
        };
        let leave = leave
            .flex_none()
            .h(high)
            .on_click(Self::act(cx, Self::back_to_now));
        let far = self
            .is_sky_too_far(self.tracked)
            .then(|| dim("Far from the date of the orbit data, only roughly right"));
        let line = || row().flex_none().gap(px(tight(10.0)));
        let space = || div().flex_1();
        let info = self.info(AT, cx);
        let lines = match self.time_lines() {
            1 => vec![
                line()
                    .child(shown)
                    .children(info)
                    .child(steps)
                    .child(speeds)
                    .child(space())
                    .child(typed)
                    .child(leave),
            ],
            2 => vec![
                line()
                    .child(shown)
                    .children(info)
                    .child(space())
                    .child(typed)
                    .child(leave),
                line().child(steps.flex_1().min_w_0()).child(speeds),
            ],
            _ => vec![
                line()
                    .child(shown)
                    .children(info)
                    .child(space())
                    .child(leave),
                line().child(steps.flex_1().min_w_0()),
                line().child(speeds).child(space()).child(typed),
            ],
        };
        card()
            .flex_none()
            .px(px(tight(12.0)))
            .py(px(sized(8.0, 5.0)))
            .gap(px(sized(8.0, 6.0)))
            .children(lines)
            .children(far.map(|t| t.text_size(px(small())).truncate()))
    }
}
