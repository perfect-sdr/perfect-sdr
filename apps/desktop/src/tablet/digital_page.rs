// SPDX-License-Identifier: MPL-2.0

//! The Digital screen. Above is what one wants to do; below that everything has the same parts: the waterfall, who is on
//! the air, and the talk with one station.

use gpui::{Context, Div, div, px};

use super::*;
use crate::borders::Border;
use crate::digital::jobs::Job;
use crate::digital::kit;
use crate::digital::parts::Page as Part_;
use crate::ft8::{PROTOCOL, PROTOCOLS, READ};
use crate::words::prelude::*;

/// From this width on the choices above say which modes belong to them.
const WORDS: f32 = 1_120.0;

impl Station {
    pub(super) fn digital_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let job = self.job();
        let upright = self.is_upright();
        let room = self.window.0 - RAIL;
        let has_words = room > wide(WORDS);
        let head = self
            .shared_head("Digital", super::set_up::DIGITAL, cx)
            .children(self.job_tiles(has_words, cx))
            .child(div().flex_1())
            .child(self.radio_button(cx).min_w_0().flex_shrink(1.0))
            .child(self.view_button(cx));
        let head = head.child(self.set_up_button("Digital", cx));
        let notes = [self.wrong_receiver(cx), self.announced_row(cx)];
        let notes = notes.into_iter().flatten().filter(|_| job != Job::Quick);
        let notes: Vec<_> = notes.map(|n| kit::card().flex_none().child(n)).collect();
        let water = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(self.extent(Part::Water)))
            .overflow_hidden()
            .rounded(px(tight(12.0)))
            .bg(rgb(theme().plot))
            .child(self.water_of_job(cx))
            .child(rounded_off(tight(12.0), None));
        // The list is the larger part where the talk is short, and the other way around.
        let is_short = matches!(job, Job::Quick | Job::Places);
        let part = if is_short {
            Part::Messages
        } else {
            Part::Stations
        };
        let side = self.extent(part);
        let gaps = tight(24.0) + 10.0;
        let list_width = match (upright, is_short) {
            (true, _) => room - gaps,
            (_, true) => room - side - gaps,
            _ => side,
        };
        let more = kit::dots("list more", Part_::MoreList.title());
        let more = self.digital_opener(Part_::MoreList, more, cx);
        let choice = self.stations_choice(Some(more), cx);
        let list = self.stations_part(list_width, choice, cx);
        let talk = self.talk_part(cx);
        let both = div().flex().flex_1().min_h_0();
        let both = match (upright, is_short) {
            (true, _) => both
                .flex_col()
                .gap(px(tight(10.0)))
                .child(list)
                .child(talk.flex_grow(1.4)),
            (_, true) => both
                .child(list)
                .child(self.border(Border::Part(part), cx))
                .child(talk.flex_none().w(px(side))),
            _ => both
                .child(list.flex_none().w(px(side)))
                .child(self.border(Border::Part(part), cx))
                .child(talk),
        };
        let body = column()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .child(self.digital_bar(job, cx).mb(px(tight(8.0))))
            .children(notes.into_iter().map(|n| n.mb(px(tight(8.0)))))
            .child(water)
            .child(self.border(Border::Part(Part::Water), cx))
            .child(both);
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// Mode, band and frequency.
    fn digital_bar(&self, job: Job, cx: &mut Context<Self>) -> Div {
        let line = row().flex_none().w_full().gap(px(tight(8.0)));
        let places = self.places_of_job(cx);
        let places = |info: Option<Stateful<Div>>| {
            row()
                .id("digital places")
                .flex_1()
                .min_w_0()
                .gap(px(tight(6.0)))
                .overflow_x_scroll()
                .children(places)
                .children(info)
        };
        if job == Job::Quick {
            let reads = self.is_on(READ);
            let protocols = PROTOCOLS.iter().map(|p| (*p, *p));
            let chosen = Some(self.option(PROTOCOL));
            let protocols = Self::segments(PROTOCOL, protocols, chosen, cx, Self::set_ft8_protocol);
            let (picture, label) = match reads {
                true => ("stop", "Stop"),
                false => ("play", "Read"),
            };
            return line
                .child(protocols)
                .child(places(self.info("FT8 bands", cx)))
                .child(dim(self.ft8_words()).flex_none())
                .children(self.info(READ, cx))
                .child(
                    pictured(READ, picture, label, if reads { Lit::No } else { MAIN })
                        .on_click(Self::act(cx, Self::read_ft8)),
                );
        }
        let index = self.selected_on(Screen::Digital);
        let digits = index < self.receivers.len();
        let digits = digits.then(|| self.digits(index, sized(0.8, 0.72), cx));
        line.child(self.mode_opener(cx))
            .child(places(self.info("Usual frequencies", cx)))
            .children(digits)
            .child(self.tuning_opener(cx))
    }
}
