// SPDX-License-Identifier: MPL-2.0

//! The contact guide on an iPad, or in the main window of a computer, see `contact_guide/pages.rs`.

use gpui::{AnyElement, Context};

use super::RAIL;
use crate::contact_guide::TITLE;
use crate::station::*;
use crate::windows::Module;
use crate::words::prelude::*;

impl Station {
    pub(super) fn contact_guide_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let head = self
            .head(Some(TITLE), cx)
            .child(gpui::div().flex_1())
            .children(self.out_button(Module::Guide, cx));
        let body = match self.is_out(Module::Guide) {
            true => self.away(vec![Module::Guide], cx),
            false => self.contact_guide_view(self.window.0 - RAIL, cx),
        };
        vec![head.into_any_element(), body.into_any_element()]
    }
}
