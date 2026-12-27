// SPDX-License-Identifier: MPL-2.0

//! The card of somebody whose callsign was looked up: on the screen for awards, beside a list, and over any screen.

use gpui::{Context, Div, div, px};

use super::*;
use crate::lookup::{BESIDE, FIND};
use crate::words::prelude::*;

/// Of the part beside a list.
const PART: f32 = 372.0;
/// What the rest of a screen needs beside that part.
const REST: f32 = 1000.0;
/// Inside of the window that opens over a screen.
const SHEET: f32 = 620.0;

impl Station {
    /// Everything about a callsign, in place of an award.
    pub(super) fn person_card(&self, call: &str, cx: &mut Context<Self>) -> Div {
        let list = match self.is_upright() {
            true => 0.0,
            false => wide(330.0) + tight(10.0),
        };
        let width = self.window.0 - RAIL - list - tight(24.0) - tight(28.0) - 14.0;
        let close =
            chip("close person", "Close", false).on_click(Self::act(cx, Self::close_lookup));
        let content = column()
            .id("person")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pr(px(14.0))
            .gap(px(tight(14.0)))
            .children(self.person_blocks(call, width.min(900.0), cx));
        card()
            .min_h_0()
            .child(self.scrolls("person", content, cx))
            .child(row().flex_none().justify_end().child(close))
    }

    /// The card with a field for the callsign, so wide on the outside, for a place beside anything.
    pub fn person_part(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let inside = width - tight(28.0) - 14.0;
        let shown = self.lookup.shown.clone();
        let blocks = match &shown {
            Some(call) => self.person_blocks(call, inside, cx),
            None => vec![dim("Type a callsign, or click one in the list.").into_any_element()],
        };
        let content = column()
            .id("person beside")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pr(px(14.0))
            .gap(px(tight(12.0)))
            .children(blocks);
        let field = row()
            .flex_none()
            .gap(px(tight(6.0)))
            .children(self.info(FIND, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.field(FIND, "Look up a callsign", cx)),
            )
            .child(close("close beside").on_click(Self::act(cx, |s| s.toggle(BESIDE))));
        card()
            .flex_none()
            .min_h_0()
            .w(px(width))
            .child(field)
            .child(self.scrolls("person beside", content, cx))
    }

    /// The same if the person wants it beside lists and there is room for it.
    pub fn person_beside(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.has_person_beside()
            .then(|| self.person_part(wide(PART), cx))
    }

    fn has_person_beside(&self) -> bool {
        self.is_on(BESIDE) && !self.is_upright() && self.window.0 - RAIL - wide(PART) >= wide(REST)
    }

    /// The card over the screen that is open.
    pub(super) fn person_sheet(&self, cx: &mut Context<Self>) -> Div {
        // As wide as `stand` makes it, without its edges.
        let width = wide(SHEET + 32.0).min(self.window.0 - RAIL - 28.0) - tight(32.0) - 14.0;
        let blocks = match self.lookup.shown.clone() {
            Some(call) => self.person_blocks(&call, width, cx),
            None => Vec::new(),
        };
        column()
            .pr(px(14.0))
            .child(self.sheet_head("Look up a callsign", cx))
            .child(self.field(FIND, "Callsign, then Enter", cx))
            .children(blocks)
    }

    /// Who somebody is, in the line where contacts are typed. A click opens the card.
    pub(super) fn who_button(&self, call: &str, who: String, cx: &mut Context<Self>) -> AnyElement {
        let call = call.to_string();
        row()
            .id("who")
            .gap(px(tight(6.0)))
            .cursor_pointer()
            .child(icon("zoom", 14.0, hue().text_dim))
            .child(dim(who))
            .named(format!("Look up {call}"))
            .on_click(Self::act(cx, move |s| s.look_up_for_contact(&call)))
            .into_any_element()
    }

    /// Shows the card without leaving the screen: beside the list if it is there, otherwise over it.
    pub fn show_card(&mut self) {
        if self.phone.on {
            return self.show_person();
        }
        let has_place = self.tablet.page.is_none()
            && match self.screen {
                Screen::Awards => true,
                Screen::Spots => self.has_person_beside(),
                _ => false,
            };
        if !has_place {
            self.dialog = None;
            self.tablet.open(Sheet::Person);
        }
    }

    /// Before something else opens that was chosen on the card.
    pub fn close_person_sheet(&mut self) {
        if self.tablet.sheet == Some(Sheet::Person) {
            self.tablet.close();
        }
    }
}
