// SPDX-License-Identifier: MPL-2.0

//! The forecast for shortwave on a phone.

use gpui::{AnyElement, Context, div, px, rgb};
use perfect_sdr_propagation::forecast::REGIONS;
use perfect_sdr_propagation::reports::BANDS;

use super::Page;
use super::kit::*;
use crate::forecast::{
    ANTENNA, GOAL, MODE, NOISE, OPTIONS, POWER, WAY, ahead, grade, percent, shade,
};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

fn cell(chance: f64) -> gpui::Div {
    row()
        .flex_1()
        .min_w_0()
        .justify_center()
        .h(px(32.0))
        .rounded(px(5.0))
        .bg(shade(chance))
        .text_size(px(14.0))
        .when(chance < 0.08, |d| d.text_color(rgb(hue().text_faint)))
}

fn name(band: usize) -> gpui::Div {
    bold(BANDS[band].name)
        .flex_none()
        .w(px(54.0))
        .whitespace_nowrap()
}

impl Station {
    /// Opens a view of the Propagation screen. On a phone Forecast and Beacons are pages of their own.
    pub fn show_air(&mut self, view: &'static str) {
        self.show(Screen::Propagation);
        self.set_option(crate::propagation::VIEW, view);
        match view {
            "Forecast" if self.phone.on => self.open_page(Page::AirForecast),
            "Beacons" if self.phone.on => self.open_page(Page::AirBeacons),
            _ => {}
        }
    }

    pub fn air_forecast(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let clear = (!self.text(GOAL).trim().is_empty())
            .then(|| flat("forecast clear", "Clear").on_click(Self::act(cx, Self::clear_goal)));
        let title = self.small_title("Forecast", clear, cx);
        let mut content = vec![
            self.typing_line(GOAL, GOAL, "Callsign or locator", cx)
                .into_any_element(),
            self.deed_line("From DX spots", "", cx, Self::forecast_to_spot),
        ];
        content.extend(self.forecast_parts(cx));
        content.push(caption("Your station").into_any_element());
        let names = [
            (WAY, "Path"),
            (POWER, "Power"),
            (MODE, "Mode"),
            (ANTENNA, "Antenna"),
            (NOISE, "Noise where you are"),
        ];
        debug_assert_eq!(names.len(), OPTIONS.len());
        content.extend(names.map(|(key, name)| self.option_line(name, key, cx)));
        content.push(
            remark("An estimate from the sun and the magnetic field, not a promise.")
                .into_any_element(),
        );
        self.rolls("forecast", title, content, cx)
    }

    fn forecast_parts(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let table = || column().flex_none().px(px(SIDES)).gap(px(3.0));
        let head = |names: Vec<String>| {
            row()
                .gap(px(3.0))
                .text_size(px(12.0))
                .text_color(rgb(hue().text_dim))
                .child(div().flex_none().w(px(54.0)))
                .children(
                    names
                        .into_iter()
                        .map(|n| div().flex_1().min_w_0().text_center().truncate().child(n)),
                )
        };
        let Some((near, far)) = self.bands_around().zip(self.bands_far()) else {
            return vec![
                remark("Enter your grid locator, and you see what shortwave does from there.")
                    .into_any_element(),
                self.deed_line("Enter your place", "", cx, |s| s.open_settings("Station")),
            ];
        };
        let typed = !self.text(GOAL).trim().is_empty();
        let Some(goal) = self.forecast_goal() else {
            let around = (0..BANDS.len()).map(|i| {
                let word = |chance: f64| cell(chance).child(grade(chance));
                row()
                    .gap(px(3.0))
                    .child(name(i))
                    .child(word(near[i].day))
                    .child(word(near[i].night))
            });
            // Seven columns are too many for a phone, so the best band says it.
            let world = REGIONS.iter().zip(far.iter()).map(|(region, hour)| {
                let best = (0..BANDS.len())
                    .max_by(|a, b| hour.bands[*a].chance.total_cmp(&hour.bands[*b].chance));
                let best = best.expect("there are bands");
                let chance = hour.bands[best].chance;
                let text = match chance >= 0.08 {
                    true => format!("{}, {} %", BANDS[best].name, percent(chance)),
                    false => "Closed".into(),
                };
                self.fact_line(region.0, "", text, cx)
            });
            let world: Vec<_> = world.collect();
            let wrong = typed.then(|| remark("This is no callsign and no grid locator."));
            let mut parts: Vec<AnyElement> =
                wrong.map(|w| w.into_any_element()).into_iter().collect();
            parts.push(caption("Bands around you").into_any_element());
            parts.push(
                table()
                    .child(head(vec!["By day".into(), "At night".into()]))
                    .children(around)
                    .into_any_element(),
            );
            parts.push(caption("Best band now").into_any_element());
            parts.extend(world);
            return parts;
        };
        let outlook = self.forecast_to(goal.at, self.is_long_way());
        let outlook = outlook.expect("the own place is known");
        let (title, text) = self.outlook_words(&outlook);
        let place = match goal.country.is_empty() {
            true => goal.name.clone(),
            false => format!("{}, {}", goal.name, goal.country),
        };
        let mut parts = vec![
            card()
                .gap(px(3.0))
                .child(bold(title).text_size(px(17.0)))
                .child(div().text_color(rgb(hue().text_soft)).child(text))
                .child(dim(place))
                .child(dim(self.way_words(&outlook.path)))
                .into_any_element(),
        ];
        // Every third hour, from now on.
        let hours: Vec<usize> = (0..8).map(|i| (outlook.now + i * 3) % 24).collect();
        let shift = ahead(now()) / 3600.0;
        let names = |shift: f64| {
            let hour = |h: &usize| format!("{:02}", (*h as f64 + shift).rem_euclid(24.0).floor());
            hours.iter().map(hour).collect::<Vec<_>>()
        };
        let bands = (0..BANDS.len()).map(|band| {
            row()
                .gap(px(3.0))
                .child(name(band))
                .children(hours.iter().map(|h| {
                    let chance = outlook.chance(band, *h);
                    cell(chance).child(percent(chance))
                }))
        });
        parts.push(caption("Chance in percent, from now on").into_any_element());
        let named = |title: &'static str, shift: f64| {
            head(names(shift)).child(div().absolute().left_0().child(title))
        };
        parts.push(
            table()
                .child(named("UTC", 0.0).relative())
                .child(named("Local", shift).relative())
                .children(bands)
                .into_any_element(),
        );
        parts.push(caption("Highest and lowest frequency, MHz").into_any_element());
        parts.push(
            div()
                .flex_none()
                .mx(px(SIDES))
                .h(px(160.0))
                .child(self.muf_chart(&outlook))
                .into_any_element(),
        );
        let facts = self.sun_words(&outlook.path);
        parts.extend(
            facts
                .into_iter()
                .map(|(name, value)| self.fact_line(name, "", value, cx)),
        );
        if self.is_on(crate::rotor::SWITCH) {
            parts.push(self.deed_line("Turn antenna", "", cx, Self::turn_to_goal));
        }
        parts
    }
}
