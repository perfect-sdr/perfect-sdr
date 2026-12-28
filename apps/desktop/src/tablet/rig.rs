// SPDX-License-Identifier: MPL-2.0

//! The Transceiver screen: the radio beside the computer as if one stood in front of it, and everything around it.
//!
//! Each page has a file of its own in `rig/`. They are also what a phone shows, one below the other, so they are made of
//! parts that become narrow.

mod connections;
mod macros;
mod menu;
mod programs;
mod radio;
mod tools;

use gpui::Context;

use super::*;
use crate::transceiver::{PAGE, PAGES, SWITCH};
use crate::words::prelude::*;

impl Station {
    pub(super) fn rig_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let on = self.is_on(SWITCH);
        let pages = PAGES.iter().map(|p| (*p, *p));
        let chosen = Some(self.option(PAGE));
        let head = self
            .head(Some("Transceiver"), cx)
            .child(Self::segments(PAGE, pages, chosen, cx, |s, page| {
                s.set_option(PAGE, page)
            }))
            .child(
                dim(self.transceiver_words())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .pl(px(tight(6.0))),
            )
            .children(self.info("Connect transceiver", cx))
            .child(
                pictured(
                    "connect transceiver",
                    "own",
                    if on { "Disconnect" } else { "Connect" },
                    !on,
                )
                .on_click(Self::act(cx, Self::press_connect)),
            );
        let body = column()
            .id("transceiver page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .children(self.rig_tabs(cx))
            .children(self.rig_parts(cx));
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// What is on the open page, one part below the other.
    pub fn rig_parts(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match self.option(PAGE) {
            "Menu" => self.rig_menu(cx),
            "Macros" => self.rig_macros(cx),
            "Connections" => self.rig_connections(cx),
            "Programs" => self.rig_programs(cx),
            "Tools" => self.rig_tools(cx),
            _ => self.rig_radio(cx),
        }
    }
}
