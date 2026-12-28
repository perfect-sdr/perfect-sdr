// SPDX-License-Identifier: MPL-2.0

//! The designs of QSL cards on a phone. What is shown is in `tablet/qsl.rs`.

use gpui::{AnyElement, Context, px};

use super::kit::*;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
    pub fn cards_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let button = match self.cards.starting {
            true => chip("cancel", "Cancel", false)
                .on_click(Self::act(cx, |s| s.cards.starting = false)),
            false => chip("new design", "New design", MAIN)
                .on_click(Self::act(cx, |s| s.cards.starting = true)),
        };
        let title = self.small_title("QSL cards", Some(button.mr(px(8.0))), cx);
        let designs = self
            .card_gallery(self.window.0 - 2.0 * SIDES, cx)
            .px(px(SIDES))
            .pt(px(8.0));
        self.rolls("card designs", title, [designs.into_any_element()], cx)
    }
}
