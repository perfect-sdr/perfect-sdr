// SPDX-License-Identifier: MPL-2.0

//! The Digital screen. Above is what one wants to do; below that everything has the same parts: the waterfall, who is on
//! the air, and the talk with one station.

use gpui::{Context, Div, div, px, rgb};

use super::*;
use crate::borders::Border;
use crate::digital::jobs::Job;
use crate::digital::kit;
use crate::digital::map;
use crate::digital::parts::Page as Part_;
use crate::ft8::{PROTOCOL, PROTOCOLS, READ};
use crate::words::prelude::*;

impl Station {
    pub(super) fn digital_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let job = self.job();
        let upright = self.is_upright();
        let room = self.window.0 - RAIL;
        let narrow = room < sized(1210.0, 1100.0);
        let jobs = row()
            .p(px(4.0))
            .gap(px(3.0))
            .rounded(px(14.0))
            .bg(rgb(hue().header))
            .children(self.job_tiles(cx));
        let mut head = self.shared_head("Digital", super::set_up::DIGITAL, cx);
        let mut below = None;
        if narrow {
            below = Some(jobs.w_full().flex_none().mb(px(tight(8.0))));
            head = head.child(div().flex_1());
        } else {
            head = head.child(
                row()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .child(jobs.flex_1().max_w(px(940.0))),
            );
        }
        let head = head
            .child(self.view_button(cx))
            .child(self.set_up_button("Digital", cx))
            .when(narrow, |d| {
                d.child(self.radio_button(cx).min_w_0().flex_shrink(1.0))
            });
        let notes = [self.wrong_receiver(cx), self.announced_row(cx)];
        let notes = notes.into_iter().flatten().filter(|_| job != Job::Quick);
        let notes: Vec<_> = notes.map(|n| kit::card().flex_none().child(n)).collect();
        let has = |name| self.has_digital_part(name);
        let [has_water, has_list, has_talk, has_map] = map::PARTS.map(|p| has(p.0));
        let water = has_water.then(|| {
            div()
                .relative()
                .flex_none()
                .w_full()
                .h(px(self.extent(Part::Water)))
                .overflow_hidden()
                .rounded(px(tight(12.0)))
                .bg(rgb(theme().plot))
                .child(self.water_of_job(cx))
                .child(rounded_off(tight(12.0), None))
        });
        // The list is the larger part where the talk is short, and the other way around.
        let is_short = matches!(job, Job::Quick | Job::Places);
        let part = if is_short {
            Part::Messages
        } else {
            Part::Stations
        };
        let gaps = tight(24.0) + 10.0;
        // With the map, the right half belongs to it and to the contact below it.
        let side = match (has_map && !upright, has_water) {
            (true, true) => self.extent(Part::WorldMap),
            // Without the waterfall the map is the main thing.
            (true, false) => (self.extent(Part::WorldMap) * 1.4).min(room * 0.64),
            _ => self.extent(part),
        };
        let alone = !(has_talk || has_map) || !has_list;
        let list_width = match (upright || alone, is_short || has_map) {
            (true, _) => room - gaps,
            (_, true) => room - side - gaps,
            _ => side,
        };
        let list = has_list.then(|| {
            let more = kit::dots("list more", Part_::MoreList.title());
            let more = self.digital_opener(Part_::MoreList, more, cx);
            let choice = self.stations_choice(Some(more), cx);
            self.stations_part(list_width, choice, cx)
        });
        let talk = has_talk.then(|| self.talk_part(cx));
        let world = has_map.then(|| self.digital_map_part(cx));
        let stack = || column().flex_1().min_w_0().min_h_0();
        let gap = px(tight(10.0));
        let body = column()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .children(below)
            .child(self.digital_bar(job, narrow, cx).mb(px(tight(8.0))))
            .children(notes.into_iter().map(|n| n.mb(px(tight(8.0)))));
        let body = match (world, upright) {
            // The radio at the left, the world at the right.
            (Some(world), false) => {
                let left = (has_water || has_list).then(|| {
                    let border =
                        (has_water && has_list).then(|| self.border(Border::Part(Part::Water), cx));
                    stack()
                        .children(water)
                        .children(border)
                        .children(list)
                        // Without the list the waterfall has all the room.
                        .when(!has_list, |d| d.justify_start())
                });
                let has_left = left.is_some();
                let border = has_left.then(|| self.border(Border::Part(Part::WorldMap), cx));
                let right = stack()
                    .gap(gap)
                    .child(world.flex_grow(1.2))
                    .children(talk)
                    .when(has_left, |d| d.flex_none().w(px(side)));
                body.child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .children(left)
                        .children(border)
                        .child(right),
                )
            }
            (world, _) => {
                let both = div().flex().flex_1().min_h_0();
                let both = match (list, talk) {
                    (Some(list), Some(talk)) => match (upright, is_short) {
                        (true, _) => both
                            .flex_col()
                            .gap(gap)
                            .child(list)
                            .children(world)
                            .child(talk.flex_grow(1.4)),
                        (_, true) => both
                            .child(list)
                            .child(self.border(Border::Part(part), cx))
                            .child(talk.flex_none().w(px(side))),
                        _ => both
                            .child(list.flex_none().w(px(side)))
                            .child(self.border(Border::Part(part), cx))
                            .child(talk),
                    },
                    (list, talk) => both
                        .flex_col()
                        .gap(gap)
                        .children(list)
                        .children(world)
                        .children(talk),
                };
                let border = water
                    .is_some()
                    .then(|| self.border(Border::Part(Part::Water), cx));
                body.children(water).children(border).child(both)
            }
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// Mode, band and frequency.
    fn digital_bar(&self, job: Job, narrow: bool, cx: &mut Context<Self>) -> Div {
        let quick = job == Job::Quick;
        let reads = if quick {
            self.is_on(READ)
        } else {
            self.reads_digital()
        };
        let (id, toggle): (_, fn(&mut Self)) = if quick {
            (READ, Self::read_ft8)
        } else {
            ("read digital", Self::toggle_digital_reading)
        };
        let (picture, label, lit) = if reads {
            ("stop", "Stop", Lit::No)
        } else {
            ("play", "Read", MAIN)
        };
        let action = pictured(id, picture, label, lit)
            .h(px(sized(44.0, 36.0)))
            .min_w(px(wide(104.0)))
            .font_weight(BOLD)
            .on_click(Self::act(cx, toggle));

        let mut line = row().flex_none().w_full().gap(px(tight(10.0)));
        if quick {
            for &name in PROTOCOLS {
                let on = self.option(PROTOCOL) == name;
                line = line.child(
                    chip(name, name, on)
                        .h(px(sized(44.0, 36.0)))
                        .w(px(wide(68.0)))
                        .font_weight(BOLD)
                        .text_size(px(letters(16.0)))
                        .on_click(Self::act(cx, move |s| s.set_ft8_protocol(name))),
                );
            }
        } else {
            line = line.child(self.mode_opener(cx));
        }
        // Keep all common bands together on smaller displays. Favorites can still scroll.
        let separate = self.window.0 < if desk() { 1560.0 } else { 1450.0 };
        let bands = row()
            .id("digital places")
            .min_w_0()
            .gap(px(tight(6.0)))
            .overflow_x_scroll()
            .children(self.places_of_job(cx))
            .children(self.info(
                if quick {
                    "FT8 bands"
                } else {
                    "Usual frequencies"
                },
                cx,
            ));
        let mut lower = None;
        if separate {
            lower = Some(bands.w_full().flex_none());
            line = line.child(div().flex_1());
        } else {
            line = line.child(bands.flex_1());
        }
        if quick {
            if self.current().is_some_and(|r| r.is_sample()) {
                line = line.child(kit::mark("Sample", hue().text_strong));
            }
            line = line
                .child(dim(self.ft8_words()).min_w_0().max_w(px(wide(280.0))))
                .children(self.info(READ, cx));
        } else {
            let index = self.selected_on(Screen::Digital);
            if index < self.receivers.len() {
                line = line.child(self.digits(index, sized(0.8, 0.72), cx));
            }
            line = line
                .child(self.tuning_opener(cx))
                .child(self.reading_badge());
        }
        column()
            .flex_none()
            .w_full()
            .gap(px(tight(8.0)))
            .bg(rgb(hue().panel))
            .rounded(px(tight(12.0)))
            .p(px(tight(7.0)))
            .child(line.child(action).when(!narrow, |d| {
                d.child(
                    self.radio_button(cx)
                        .w(px(sized(240.0, 216.0)))
                        .overflow_hidden(),
                )
            }))
            .children(lower)
    }
}
