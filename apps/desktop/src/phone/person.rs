// SPDX-License-Identifier: MPL-2.0

//! The page of somebody whose callsign was looked up, on a phone.

use gpui::{AnyElement, Context, div, px};

use super::Page;
use super::kit::*;
use crate::lookup::FIND;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
    /// Opens the page about the callsign that was looked up. It can be opened from every other one.
    pub fn show_person(&mut self) {
        self.open_page(Page::Person);
    }

    pub fn person_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let call = self.lookup.shown.clone();
        let title = self.small_title(call.clone().unwrap_or("Look up".into()), None, cx);
        let field = self.typing_line("Callsign", FIND, "Look up", cx);
        let mut content = vec![field.into_any_element()];
        if let Some(call) = call {
            let blocks = self.person_blocks(&call, self.window.0 - 2.0 * SIDES, cx);
            content.extend(blocks.into_iter().map(|block| {
                div()
                    .flex_none()
                    .w_full()
                    .px(px(SIDES))
                    .pt(px(16.0))
                    .child(block)
                    .into_any_element()
            }));
        }
        self.rolls("person", title, content, cx)
    }

    /// Who is behind the callsign that is being typed for a contact. A touch opens the page about them.
    pub fn who_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let call = self.typed_call()?;
        let words = match self.is_asking(&call) {
            true => "Asking the callbook".into(),
            false => self.who_words(&call),
        };
        Some(
            entry("who is it")
                .child(two_lines("Look up", words))
                .child(more(""))
                .on_click(Self::act(cx, Self::look_up_entry))
                .into_any_element(),
        )
    }
}
