// SPDX-License-Identifier: MPL-2.0

//! The Weather screen: the picture of the satellite, and beside it the signal, the controls and the saved pictures.

use gpui::{Context, Div, Stateful, div, px, rgb};

use super::*;
use crate::borders::{Border, Part};
use crate::sstv::{fitted, name, time_label};
use crate::weather::{PLACES, TURN, VIEW};
use crate::words::prelude::*;

impl Station {
    pub(super) fn weather_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = self.shown_weather();
        let head = self
            .shared_head("Pictures", super::set_up::PICTURES, cx)
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(tight(10.0)))
                    .pl(px(tight(6.0)))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(bold(shown.title).text_color(rgb(hue().text_strong)))
                    .child(dim(shown.about).min_w_0().truncate()),
            )
            .child(
                pictured("folder", "folder", "Open folder", false)
                    .on_click(Self::act(cx, |s| s.open_recordings = true)),
            )
            .children(self.can_save_weather().then(|| {
                pictured("save", "save", "Save picture", MAIN)
                    .on_click(Self::act(cx, Self::save_this_weather))
            }))
            .child(self.picture_radio(cx));
        let picture = column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(hue().well))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p(px(tight(6.0)))
                    .child(shown.picture),
            )
            .child(rounded_off(tight(14.0), None));
        let gap = px(tight(10.0));
        let signal = column().min_w_0().min_h_0().child(self.panes(cx));
        let controls = self.weather_controls(cx);
        let saved = self.saved_weather_card(cx);
        let frame = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)));
        let body = if self.is_upright() {
            let left = column()
                .flex_1()
                .min_w_0()
                .gap(gap)
                .child(controls)
                .child(saved);
            let below = div()
                .flex()
                .flex_none()
                .h(px(tight(460.0)))
                .gap(gap)
                .child(left)
                .child(signal.flex_1());
            frame.flex_col().gap(gap).child(picture).child(below)
        } else {
            let side = column()
                .flex_none()
                .w(px(self.extent(Part::Picture)))
                .min_h_0()
                .gap(gap)
                .child(signal.flex_1())
                .child(controls)
                .child(saved);
            frame
                .child(picture)
                .child(self.border(Border::Part(Part::Picture), cx))
                .child(side)
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    fn weather_controls(&self, cx: &mut Context<Self>) -> Div {
        let tuned = self.receiver().map(|r| r.frequency);
        let places = PLACES.iter().map(|&(place, hz)| {
            let on = tuned.is_some_and(|t| (t - hz).abs() < 5_000.0);
            chip(place, format!("{place} {:.1} MHz", hz / 1e6), on)
                .on_click(Self::act(cx, move |s| s.receive_weather_at(hz)))
        });
        let places = wrap(places.collect::<Vec<_>>());
        let views = self.weather_views().into_iter().map(|view| {
            chip(view, view, self.option(VIEW) == view)
                .on_click(Self::act(cx, move |s| s.set_option(VIEW, view)))
        });
        let views = wrap(views.collect::<Vec<_>>());
        let volume = self.receiver().map_or(0.0, |r| r.volume);
        let title = |text: &'static str, help: &'static str, cx: &mut Context<Self>| {
            self.label(text, help, cx)
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
        };
        card()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(title(
                "Frequency of the satellites",
                "Weather frequencies",
                cx,
            ))
            .child(places)
            .child(title("Show", VIEW, cx))
            .child(views)
            .child(self.switch_row(TURN, TURN, cx))
            .child(self.slide_row("Volume", Slider::Volume, format!("{volume:.0} %"), cx))
    }

    /// The pictures that were saved, the newest first.
    fn weather_tiles(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let today = date();
        let all = self.weather.saved.iter().enumerate();
        all.map(|(i, saved)| {
            let path = saved.path.clone();
            let open = self.weather.open.as_ref().is_some_and(|o| o.0 == path);
            column()
                .id(("saved weather", i))
                .flex_none()
                .w(px(wide(112.0)))
                .gap(px(tight(4.0)))
                .cursor_pointer()
                .child(
                    div()
                        .h(px(tight(84.0)))
                        .rounded(px(tight(8.0)))
                        .bg(rgb(hue().well))
                        .border_2()
                        .border_color(rgb(if open { hue().text_strong } else { hue().panel }))
                        .overflow_hidden()
                        .children(saved.image.clone().map(fitted)),
                )
                .child(dim(time_label(name(&saved.path), &today)).text_size(px(small())))
                .on_click(Self::act(cx, move |s| {
                    // Once more goes back to the present picture.
                    s.weather.wanted = Some((!open).then(|| path.clone()));
                }))
        })
        .collect()
    }

    fn saved_weather_card(&self, cx: &mut Context<Self>) -> Div {
        let tiles = self.weather_tiles(cx);
        let content = match tiles.is_empty() {
            true => dim("None yet. Pictures are saved by themselves when the satellite is gone.")
                .into_any_element(),
            false => div()
                .id("saved weather pictures")
                .flex()
                .gap(px(tight(9.0)))
                .overflow_x_scroll()
                .children(tiles)
                .into_any_element(),
        };
        card()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                self.label("Saved pictures", "Saved weather pictures", cx)
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(content)
    }
}
