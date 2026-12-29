// SPDX-License-Identifier: MPL-2.0

//! The transceiver on a phone. The pages are those of the larger screens, see `tablet/rig.rs`.

use gpui::{AnyElement, Context, div, px};

use super::kit::*;
use crate::station::*;
use crate::theme::*;
use crate::transceiver::{PAGE, PAGES, SWITCH};
use crate::words::prelude::*;

impl Station {
    pub fn rig_phone(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.is_on(SWITCH);
        let connect = chip(
            "connect transceiver",
            if on { "Disconnect" } else { "Connect" },
            !on,
        )
        .on_click(Self::act(cx, Self::press_connect));
        let title = self.small_title("Transceiver", Some(connect), cx);
        // The same names as on a computer, where the last two are subjects of Set up.
        let pages = PAGES.iter().map(|page| {
            let label = match *page {
                "Radio" => "Operate",
                "Menu" => "Menu of the radio",
                "Connections" => crate::set_up::TAB,
                "Programs" => crate::transceiver::PROGRAMS,
                page => page,
            };
            chip(*page, label, self.option(PAGE) == *page)
                .on_click(Self::act(cx, move |s| s.set_option(PAGE, page)))
        });
        let pages = strip("transceiver pages", pages.collect::<Vec<_>>());
        let words = div()
            .flex_none()
            .px(px(SIDES))
            .py(px(6.0))
            .child(self.transceiver_words());
        let parts = column()
            .flex_none()
            .px(px(SIDES))
            .gap(px(10.0))
            .children(self.rig_tabs(cx))
            .children(self.rig_parts(cx));
        let content = [
            pages.into_any_element(),
            words.into_any_element(),
            parts.into_any_element(),
        ];
        self.rolls("transceiver", title, content, cx)
    }
}
