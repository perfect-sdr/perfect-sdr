// SPDX-License-Identifier: MPL-2.0

//! The view Forecast of the Propagation screen on a computer and an iPad.

use gpui::{Context, Div, div, px, rgb};
use perfect_sdr_propagation::forecast::REGIONS;
use perfect_sdr_propagation::reports::BANDS;

use super::*;
use crate::forecast::{
    ANTENNA, GOAL, Goal, MODE, NOISE, Outlook, POWER, ahead, grade, percent, shade,
};
use crate::words::prelude::*;

/// The names of the bands at the left of a table.
const NAMES: f32 = 52.0;

/// One place of a table, colored by the chance.
fn cell(chance: f64, strong: bool) -> Div {
    let weak = chance < 0.08;
    row()
        .flex_1()
        .min_w_0()
        .justify_center()
        .h(px(tight(28.0)))
        .rounded(px(4.0))
        .bg(shade(chance))
        .text_size(px(letters(13.0)))
        .text_color(rgb(match weak {
            true => hue().text_faint,
            false => hue().text_strong,
        }))
        .when(strong, |d| {
            d.border_1().border_color(rgb(hue().text_strong))
        })
}

fn name(band: usize) -> Div {
    bold(BANDS[band].name)
        .flex_none()
        .w(px(wide(NAMES)))
        .whitespace_nowrap()
        .text_color(rgb(hue().text_strong))
}

impl Station {
    pub(super) fn forecast_view(&mut self, cx: &mut Context<Self>) -> Div {
        let upright = self.is_upright();
        let question = self.forecast_question(cx);
        let answer = self.forecast_answer(cx);
        let wide_enough = !upright && self.window.0 > 900.0;
        let part = |id: &'static str, content: Vec<Div>| {
            column()
                .id(id)
                .flex_1()
                .min_h_0()
                .gap(px(tight(10.0)))
                .pr(px(tight(12.0)))
                .overflow_y_scroll()
                .children(content)
        };
        if wide_enough {
            let left = card()
                .flex_none()
                .w(px(wide(320.0)))
                .min_h_0()
                .child(self.scrolls("forecast question", part("forecast question", question), cx));
            let right = card().flex_1().min_w_0().min_h_0().child(self.scrolls(
                "forecast answer",
                part("forecast answer", answer),
                cx,
            ));
            return row()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .gap(px(tight(10.0)))
                .child(left)
                .child(right);
        }
        let content = question.into_iter().chain(answer).collect();
        let all = part("forecast answer", content);
        card()
            .flex_1()
            .min_h_0()
            .child(self.scrolls("forecast answer", all, cx))
    }

    /// Where to, and with what.
    fn forecast_question(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let typed = !self.text(GOAL).trim().is_empty();
        let chips = [
            chip("forecast spot", "From DX spots", false)
                .on_click(Self::act(cx, Self::forecast_to_spot)),
            chip("forecast log", "From the log line", false)
                .on_click(Self::act(cx, Self::forecast_to_log)),
        ];
        let clear = typed.then(|| {
            chip("forecast clear", "Clear", false).on_click(Self::act(cx, Self::clear_goal))
        });
        let field = self.named_field(GOAL, GOAL, "Q1ABC, JA or JO40", cx);
        let rows = [
            ("Power", POWER),
            ("Mode", MODE),
            ("Antenna", ANTENNA),
            ("Noise where you are", NOISE),
        ];
        vec![
            column().flex_none().child(field),
            wrap(chips.into_iter().chain(clear)).flex_none(),
            column()
                .flex_none()
                .child(self.option_segments(crate::forecast::WAY, cx)),
            column().flex_none().children(rows.map(|(name, key)| {
                // The list with the choices needs a place to stand.
                self.option_row(name, key, cx)
            })),
        ]
    }

    fn forecast_answer(&self, cx: &mut Context<Self>) -> Vec<Div> {
        if self.home_point().is_none() {
            return vec![
                headline("Where are you?"),
                div().child("Enter your grid locator, and you see what shortwave does from there."),
                row().child(
                    chip("own place", "Enter your place", MAIN)
                        .on_click(Self::act(cx, |s| s.open_settings("Station"))),
                ),
            ];
        }
        let goal = self.forecast_goal();
        let typed = !self.text(GOAL).trim().is_empty();
        let Some(goal) = goal else {
            let wrong = typed.then(|| {
                div()
                    .flex_none()
                    .text_color(rgb(hue().wanted))
                    .child("This is no callsign and no grid locator.")
            });
            return wrong
                .into_iter()
                .chain(self.forecast_overview(cx))
                .collect();
        };
        let outlook = self.forecast_to(goal.at, self.is_long_way());
        let outlook = outlook.expect("the own place is known");
        let mut parts = self.forecast_result(&goal, &outlook, cx);
        parts.push(self.forecast_table(&outlook));
        parts.push(row().flex_none().child(self.label(
            "Highest and lowest frequency, MHz",
            "Highest and lowest frequency",
            cx,
        )));
        parts.push(
            div()
                .flex_none()
                .h(px(tight(170.0)))
                .child(self.muf_chart(&outlook)),
        );
        parts.push(self.forecast_note(cx));
        parts
    }

    /// What it means, the direction and the sun.
    fn forecast_result(&self, goal: &Goal, outlook: &Outlook, cx: &mut Context<Self>) -> Vec<Div> {
        let (title, text) = self.outlook_words(outlook);
        let place = match goal.country.is_empty() {
            true => goal.name.clone(),
            false => format!("{}, {}", goal.name, goal.country),
        };
        let turn = self.is_on(crate::rotor::SWITCH).then(|| {
            chip("turn to goal", "Turn antenna", false).on_click(Self::act(cx, Self::turn_to_goal))
        });
        let facts = self
            .sun_words(&outlook.path)
            .into_iter()
            .map(|(name, text)| column().child(dim(name).text_size(px(small()))).child(text));
        vec![
            row()
                .flex_none()
                .flex_wrap()
                .gap(px(tight(12.0)))
                .child(
                    column()
                        .flex_1()
                        .min_w(px(240.0))
                        .child(headline(title))
                        .child(div().text_color(rgb(hue().text_soft)).child(text)),
                )
                .child(
                    column()
                        .items_end()
                        .child(bold(place))
                        .child(dim(self.way_words(&outlook.path))),
                )
                .children(turn),
            row()
                .flex_none()
                .flex_wrap()
                .gap_x(px(tight(28.0)))
                .gap_y(px(tight(6.0)))
                .children(facts),
        ]
    }

    /// Bands and hours.
    fn forecast_table(&self, outlook: &Outlook) -> Div {
        let shift = ahead(now()) / 3600.0;
        let hours = |title: &'static str, shift: f64| {
            row()
                .gap(px(2.0))
                .text_size(px(letters(12.0)))
                .text_color(rgb(hue().text_dim))
                .child(
                    div()
                        .flex_none()
                        .w(px(wide(NAMES)))
                        .whitespace_nowrap()
                        .child(title),
                )
                .children((0..24).map(move |h| {
                    let hour = (f64::from(h) + shift).rem_euclid(24.0).floor();
                    row()
                        .flex_1()
                        .min_w_0()
                        .justify_center()
                        .when(h as usize == outlook.now, |d| {
                            d.font_weight(BOLD).text_color(rgb(hue().text_strong))
                        })
                        .child(format!("{hour:02}"))
                }))
        };
        let bands = (0..BANDS.len()).map(|band| {
            row()
                .gap(px(2.0))
                .child(name(band))
                .children((0..24).map(|hour| {
                    let chance = outlook.chance(band, hour);
                    cell(chance, hour == outlook.now).child(percent(chance))
                }))
        });
        column()
            .flex_none()
            .gap(px(2.0))
            .child(hours("UTC", 0.0))
            .child(hours("Local", shift))
            .children(bands)
    }

    /// Without a place: how the bands are around the station, and to every part of the world.
    fn forecast_overview(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let near = self.bands_around().expect("the own place is known");
        let far = self.bands_far().expect("the own place is known");
        let title = |text: &'static str, help: &'static str, cx: &mut Context<Self>| {
            row()
                .flex_none()
                .child(self.label(text, help, cx).font_weight(BOLD))
        };
        let head = |names: Vec<&'static str>| {
            let names = names
                .into_iter()
                .map(|n| div().flex_1().min_w_0().text_center().truncate().child(n));
            row()
                .gap(px(3.0))
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
                .child(div().flex_none().w(px(wide(NAMES))))
                .children(names)
        };
        let around = BANDS.iter().enumerate().map(|(i, _)| {
            let word = |chance: f64| cell(chance, false).child(grade(chance));
            row()
                .gap(px(3.0))
                .child(name(i))
                .child(word(near[i].day))
                .child(word(near[i].night))
        });
        let world = BANDS.iter().enumerate().map(|(i, _)| {
            let regions = far.iter().map(|h| {
                let chance = h.bands[i].chance;
                cell(chance, false).child(percent(chance))
            });
            row().gap(px(3.0)).child(name(i)).children(regions)
        });
        vec![
            title("Bands around you", "Bands around you", cx),
            column()
                .flex_none()
                .gap(px(3.0))
                .child(head(vec!["By day", "At night"]))
                .children(around),
            title("Around the world now, in percent", "Around the world", cx),
            column()
                .flex_none()
                .gap(px(3.0))
                .child(head(REGIONS.map(|r| r.0).to_vec()))
                .children(world),
            self.forecast_note(cx),
        ]
    }

    fn forecast_note(&self, cx: &mut Context<Self>) -> Div {
        row().flex_none().child(
            self.label(
                "An estimate from the sun and the magnetic field, not a promise.",
                "Forecast",
                cx,
            )
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim)),
        )
    }
}
