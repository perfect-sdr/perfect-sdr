// SPDX-License-Identifier: MPL-2.0

//! The Digital screen of a phone: first who is on the air, then the talk with one station.

use gpui::{AnyElement, Context, IntoElement, div, px, rgb};

use super::kit::*;
use crate::digital::jobs::Job;
use crate::digital::kit as parts;
use crate::digital::parts::Page as Part;
use crate::ft8::{PROTOCOL, PROTOCOLS, READ};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
    pub(super) fn digital_phone(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let page = self.digital.page;
        match page {
            Part::List => self.digital_list_page(area, cx),
            Part::Talk => {
                let title = self.small_title(self.talk_title(), None, cx);
                column()
                    .flex_1()
                    .min_h_0()
                    .child(title)
                    .children(self.notes_of_job(cx))
                    .child(self.talk_part(cx))
                    .into_any_element()
            }
            page => {
                let title = self.small_title(page.title(), None, cx);
                let content = self.digital_more(page, cx);
                let content = parts::card().children(content).into_any_element();
                self.rolls("digital more", title, [content], cx)
            }
        }
    }

    /// The kind of contact, the band, the waterfall, and everybody who is heard. Lying down the waterfall is beside the
    /// list.
    fn digital_list_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let lies = area.0 > area.1;
        let view = flat("view", "View").on_click(Self::act(cx, Self::open_view));
        let title = self.small_title("Digital", Some(view), cx);
        let tiles = row()
            .flex_none()
            .px(px(12.0))
            .py(px(5.0))
            .gap(px(6.0))
            .children(self.job_tiles(cx));
        let is_quick = self.job() == Job::Quick;
        let first: Vec<_> = match is_quick {
            true => {
                let one = |p: &&'static str| {
                    let p = *p;
                    parts::small_chip(p, p, self.option(PROTOCOL) == p)
                        .on_click(Self::act(cx, move |s| s.set_ft8_protocol(p)))
                };
                PROTOCOLS.iter().map(one).collect()
            }
            false => vec![self.mode_opener(cx), self.tuning_opener(cx)],
        };
        let places = self.places_of_job(cx);
        let bar = strip("digital places", first.into_iter().chain(places));
        let bar = row()
            .flex_none()
            .child(bar.flex_1().min_w_0())
            .when(!is_quick, |d| {
                let reads = self.reads_digital();
                d.pr(px(8.0)).child(
                    chip("read digital", if reads { "Stop" } else { "Read" }, !reads)
                        .on_click(Self::act(cx, Self::toggle_digital_reading)),
                )
            });
        let water = div()
            .relative()
            .flex_none()
            .overflow_hidden()
            .bg(rgb(theme().plot))
            .map(|d| match lies {
                true => d.w(px(area.0 * 0.42)).h_full(),
                false => d.w_full().h(px((area.1 * 0.2).max(110.0))),
            })
            .child(self.water_of_job(cx))
            .when(!is_quick, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(4.0))
                        .left(px(6.0))
                        .child(self.reading_badge()),
                )
            });
        let more = parts::dots("list more", Part::MoreList.title());
        let more = self.digital_opener(Part::MoreList, more, cx);
        let choice = self.stations_choice(Some(more), cx);
        let list = self.stations_part(area.0, choice, cx);
        let words = is_quick.then(|| {
            dim(self.ft8_words())
                .flex_none()
                .px(px(SIDES))
                .py(px(4.0))
                .text_size(px(small()))
        });
        let above = column()
            .flex_none()
            .child(tiles)
            .child(bar)
            .children(self.notes_of_job(cx));
        let rest = column().flex_1().min_w_0().min_h_0();
        let page = match lies {
            true => column().flex_1().min_h_0().child(title).child(
                row()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .child(water)
                    .child(rest.child(above).children(words).child(list)),
            ),
            false => rest
                .child(title)
                .child(above)
                .child(water)
                .children(words)
                .child(list),
        };
        let page = page.into_any_element();
        match is_quick {
            true => self.with_foot(page, self.quick_foot(cx), cx),
            false => page,
        }
    }

    /// What does not fit to the mode, and a station that says in which one it sends.
    fn notes_of_job(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.job() == Job::Quick {
            return Vec::new();
        }
        let notes = [self.wrong_receiver(cx), self.announced_row(cx)];
        let notes = notes.into_iter().flatten();
        notes
            .map(|n| parts::card().child(n).into_any_element())
            .collect()
    }

    /// The large buttons below the list of FT8.
    fn quick_foot(&self, cx: &mut Context<Self>) -> Vec<gpui::Stateful<gpui::Div>> {
        if self.is_ft8_sending() {
            let stop = large_button("call ft8", "Stop sending", true)
                .bg(rgb(hue().transmit))
                .text_color(rgb(ON_RED));
            return vec![stop.on_click(Self::act(cx, Self::press_ft8_call))];
        }
        let reads = self.is_on(READ);
        let read = large_button(READ, if reads { "Stop" } else { "Read" }, !reads)
            .on_click(Self::act(cx, Self::read_ft8));
        let call = large_button("call ft8", "Call everybody", false).on_click(Self::act(cx, |s| {
            s.press_ft8_call();
            s.digital.page = Part::Talk;
        }));
        match reads {
            true => vec![read, call],
            false => vec![read],
        }
    }
}
