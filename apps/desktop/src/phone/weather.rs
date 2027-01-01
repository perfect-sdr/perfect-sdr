// SPDX-License-Identifier: MPL-2.0

//! The pictures of weather satellites on a phone.

use gpui::{AnyElement, Context, SharedString, div, px, rgb};

use super::Page;
use super::kit::*;
use crate::sstv::{fitted, name, time_label};
use crate::station::*;
use crate::theme::*;
use crate::weather::{PLACES, TURN, VIEW};
use crate::words::prelude::*;

impl Station {
    /// What of a weather picture is shown, one choice in each line.
    pub(super) fn weather_view_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Show", None, cx);
        let chosen = self.option(VIEW);
        let lines = self.weather_views().into_iter().map(|view| {
            entry(view)
                .child(div().flex_1().min_w_0().child(view))
                .children((view == chosen).then(|| icon("check", 20.0, hue().text_strong)))
                .pressed(view == chosen)
                .on_click(Self::act(cx, move |s| {
                    s.set_option(VIEW, view);
                    s.go_back();
                }))
                .into_any_element()
        });
        let lines: Vec<_> = lines.collect();
        self.rolls("weather views", title, lines, cx)
    }

    pub fn weather_phone(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let lies = area.0 > area.1;
        let title = self.small_title("Pictures", None, cx);
        let shown = self.shown_weather();
        let picture = div()
            .relative()
            .flex_none()
            .overflow_hidden()
            .bg(rgb(hue().well))
            .map(|d| match lies {
                true => d.w(px(area.0 * 0.5)).h_full(),
                false => d.w_full().h(px((area.1 * 0.45).max(220.0))),
            })
            .child(shown.picture);
        let tuned = self.receiver().map(|r| r.frequency);
        let places = PLACES.iter().map(|&(place, hz)| {
            let on = tuned.is_some_and(|t| (t - hz).abs() < 5_000.0);
            chip(place, format!("{:.1} MHz", hz / 1e6), on)
                .named(place)
                .on_click(Self::act(cx, move |s| s.receive_weather_at(hz)))
        });
        // One row of choices is enough on a page: the frequency and the view are lines.
        let places = entry("weather places")
            .cursor_default()
            .child(div().flex_1().min_w_0().child("Frequency"))
            .children(places);
        let mut content = vec![
            column()
                .flex_none()
                .px(px(SIDES))
                .pt(px(11.0))
                .pb(px(8.0))
                .child(div().child(shown.title))
                .child(dim(shown.about).text_size(px(14.0)))
                .into_any_element(),
            self.picture_kinds(cx),
            places.into_any_element(),
            self.page_line("Show", self.option(VIEW), Page::WeatherView, cx),
            self.switch_line(TURN, TURN, cx),
            caption("Saved pictures").into_any_element(),
        ];
        let room = if lies { area.0 * 0.5 } else { area.0 };
        content.push(self.saved_weather_grid(room, cx));
        let can_save = self.can_save_weather();
        let save = large_button("save weather", "Save picture", can_save)
            .on_click(Self::act(cx, Self::save_this_weather));
        if !lies {
            content.insert(0, picture.into_any_element());
            let page = self.rolls("weather", title, content, cx);
            return self.with_foot(page, [save], cx);
        }
        let list = self.rolls("weather", div(), content, cx);
        let list = self.with_foot(list, [save], cx);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(
                row()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .child(picture)
                    .child(list),
            )
            .into_any_element()
    }

    fn saved_weather_grid(&self, room: f32, cx: &mut Context<Self>) -> AnyElement {
        if self.weather.saved.is_empty() {
            return remark(
                "None yet. Pictures are saved by themselves when the satellite is gone.",
            )
            .into_any_element();
        }
        let today = date();
        let wide = (room - 24.0 - 16.0) / 3.0;
        let all = self.weather.saved.iter().map(|saved| {
            let path = saved.path.clone();
            let open = self.weather.open.as_ref().is_some_and(|o| o.0 == path);
            column()
                .id(SharedString::from(format!("saved {}", name(&path))))
                .flex_none()
                .w(px(wide))
                .cursor_pointer()
                .child(
                    div()
                        .w_full()
                        .h(px(wide * 0.8))
                        .rounded(px(6.0))
                        .overflow_hidden()
                        .bg(rgb(hue().well))
                        .when(open, |d| d.border_2().border_color(rgb(hue().text_strong)))
                        .children(saved.image.clone().map(fitted)),
                )
                .child(dim(time_label(name(&saved.path), &today)).text_size(px(13.0)))
                // The open one again shows what is received.
                .on_click(Self::act(cx, move |s| {
                    s.weather.wanted = Some((!open).then(|| path.clone()));
                    s.scroll_up("weather");
                }))
        });
        row()
            .flex_none()
            .flex_wrap()
            .items_start()
            .px(px(12.0))
            .gap(px(8.0))
            .children(all.collect::<Vec<_>>())
            .into_any_element()
    }
}
