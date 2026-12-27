// SPDX-License-Identifier: MPL-2.0

//! The card of somebody whose callsign was looked up.

use gpui::{AnyElement, Context, Div, div, px};

use super::*;
use crate::lookup::PAGE;
use crate::phone::log::joined;
use crate::words::prelude::*;
use crate::words::raw;

impl Station {
    /// Everything about a callsign.
    pub(super) fn person_card(&self, call: &str, cx: &mut Context<Self>) -> Div {
        let facts = self.facts_of(call);
        let person = facts.person.as_deref();
        let who = person.map_or(String::new(), |p| {
            joined([raw(&p.name).to_string(), raw(&p.city).to_string()])
        });
        let title = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(headline(facts.call.clone()).flex_none())
            .child(div().flex_1().truncate().child(who))
            .child(
                chip("log looked up", "Log contact", false)
                    .on_click(Self::act(cx, Self::log_looked_up)),
            )
            .children(person.filter(|p| !p.page.is_empty()).map(|_| {
                chip("page of person", "Open page", false)
                    .on_click(Self::act(cx, Self::open_person))
            }))
            .child(
                chip("close person", "Close", false).on_click(Self::act(cx, Self::close_lookup)),
            );
        let worth = self.worth_words(&facts.standing);
        let facts_shown = self.fact_words(&facts).into_iter().map(|(name, text)| {
            row()
                .flex_none()
                .w(px(wide(300.0)))
                .min_h(px(tight(32.0)))
                .gap(px(tight(8.0)))
                .child(dim(name).flex_none().w(px(wide(116.0))))
                .child(div().flex_1().min_w_0().truncate().child(text))
        });
        let source = match person {
            Some(_) => format!("Data provided by {}", self.option(crate::lookup::WAY)),
            None => facts.words.clone(),
        };
        let settings = (person.is_none() && !facts.words.is_empty()).then(|| {
            chip("callbook settings", "Callbook settings", false)
                .on_click(Self::act(cx, |s| s.open_settings(PAGE)))
        });
        let earlier: Vec<AnyElement> = facts
            .earlier
            .iter()
            .filter_map(|id| self.contact_by_id(id))
            .map(|c| {
                let id = c.id.clone();
                let about = joined([c.date.clone(), c.band.clone(), c.mode.clone()]);
                line()
                    .id(gpui::SharedString::from(format!("earlier {id}")))
                    .cursor_pointer()
                    .child(div().flex_1().child(about))
                    .child(dim(c.card).flex_none())
                    .on_click(Self::act(cx, move |s| s.show_award_contact(&id)))
                    .into_any_element()
            })
            .collect();
        let count = match earlier.len() {
            0 => "No contact yet".into(),
            1 => "1 contact".to_string(),
            n => format!("{n} contacts"),
        };
        let content = column()
            .id("person")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(tight(10.0)))
            .children((!worth.is_empty()).then(|| bold(worth).flex_none()))
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap_x(px(tight(24.0)))
                    .children(facts_shown),
            )
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(10.0)))
                    .child(dim(source).text_size(px(small())))
                    .children(settings),
            )
            .child(above(count))
            .children(earlier);
        card()
            .min_h_0()
            .child(title)
            .child(self.scrolls("person", content, cx))
    }
}
