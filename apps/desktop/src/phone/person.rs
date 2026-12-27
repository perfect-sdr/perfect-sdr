// SPDX-License-Identifier: MPL-2.0

//! The page of somebody whose callsign was looked up, on a phone.

use gpui::{AnyElement, Context};

use super::Page;
use super::kit::*;
use super::log::joined;
use crate::lookup::PAGE;
use crate::station::*;
use crate::words::prelude::*;
use crate::words::raw;

impl Station {
    /// Opens the page about the callsign that was looked up.
    pub fn show_person(&mut self) {
        self.open_page(Page::Person);
    }

    pub fn person_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let call = self.lookup.shown.clone().unwrap_or_default();
        let facts = self.facts_of(&call);
        let title = self.small_title(call, None, cx);
        let mut content = Vec::new();
        if let Some(p) = facts.person.as_deref() {
            let who = two_lines(raw(&p.name), raw(&p.city));
            content.push(entry("person").child(who).into_any_element());
        }
        let worth = self.worth_words(&facts.standing);
        if !worth.is_empty() {
            content.push(remark(worth).into_any_element());
        }
        for (name, text) in self.fact_words(&facts) {
            content.push(self.fact_line(name, name, text, cx));
        }
        if facts.person.is_some() {
            let source = format!("Data provided by {}", self.option(crate::lookup::WAY));
            content.push(self.deed_line("Open page", "", cx, Self::open_person));
            content.push(remark(source).into_any_element());
        } else if !facts.words.is_empty() {
            content.push(remark(facts.words.clone()).into_any_element());
            content.push(self.deed_line("Callbook settings", "", cx, |s| s.open_settings(PAGE)));
        }
        content.push(self.deed_line("Log contact", "", cx, Self::log_looked_up));
        for id in &facts.earlier {
            let Some(c) = self.contact_by_id(id) else {
                continue;
            };
            let id = id.clone();
            let about = joined([c.band.clone(), c.mode.clone()]);
            content.push(
                entry(gpui::SharedString::from(format!("earlier {id}")))
                    .child(two_lines(c.date.clone(), about))
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| s.open_logged(&id)))
                    .into_any_element(),
            );
        }
        self.rolls("person", title, content, cx)
    }
}
