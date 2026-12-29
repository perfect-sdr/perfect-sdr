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
mod set_up;
mod tools;

use gpui::Context;

use super::*;
use crate::transceiver::{PAGE, SET_UP, SWITCH};
use crate::words::prelude::*;

/// What one does with the radio. Setting it up is beside them, at the right.
const TABS: [(&str, &str); 4] = [
    ("Radio", "Operate"),
    ("Macros", "Macros"),
    ("Tools", "Tools"),
    ("Menu", "Menu of the radio"),
];

impl Station {
    pub(super) fn rig_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.settle_rig_page();
        let on = self.is_on(SWITCH);
        let setting_up = self.is_setting_up(SET_UP);
        let chosen = (!setting_up).then(|| self.option(PAGE));
        let head = self
            .head(Some("Transceiver"), cx)
            .child(Self::segments(PAGE, TABS, chosen, cx, |s, page| {
                s.set_up(SET_UP, false);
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
            )
            .child(self.set_up_button(SET_UP, cx));
        let radios = self.rig_tabs(cx);
        let body = match setting_up {
            true => {
                let subjects = self.rig_subjects();
                column()
                    .flex_1()
                    .min_h_0()
                    .px(px(tight(12.0)))
                    .pb(px(tight(12.0)))
                    .gap(px(tight(10.0)))
                    .children(radios)
                    .child(self.set_up_page(SET_UP, subjects, cx))
                    .into_any_element()
            }
            false => column()
                .id("transceiver page")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(tight(12.0)))
                .pb(px(tight(12.0)))
                .gap(px(tight(10.0)))
                .children(radios)
                .children(self.rig_parts(cx))
                .into_any_element(),
        };
        vec![head.into_any_element(), body]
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
