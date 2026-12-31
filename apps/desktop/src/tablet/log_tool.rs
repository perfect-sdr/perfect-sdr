// SPDX-License-Identifier: MPL-2.0

//! One part of the logbook tools as a page in place of the contacts, like the pages under More: changing several
//! contacts, cards and labels, the logbooks, what a new contact begins with, and the others. Each heading of the
//! part has a card.

use gpui::{AnyElement, Context, div, px};

use super::*;
use crate::log_tools::TABS;
use crate::words::prelude::*;

/// Width of the page at most, so that the cards do not become long lines on a wide screen.
const WIDE: f32 = 1100.0;

/// What a part is for, below its name.
fn about(tab: usize) -> &'static str {
    match tab {
        1 => "Everything that is written down about the selected contact.",
        2 => "One change for all contacts in the list, or for those that are chosen.",
        3 => "Running numbers and exchanges while a contest is on.",
        6 => "Which columns the list of contacts has.",
        7 => "Which contacts the list shows, and views of your own.",
        9 => "What a new contact begins with.",
        10 => "A logbook of its own for a callsign, a trip or a contest.",
        11 => "QSL cards and address labels for the contacts in the list.",
        _ => "Contacts that WSJT-X, JTDX and other programs send to this app.",
    }
}

fn picture(tab: usize) -> &'static str {
    match tab {
        1 => "log",
        2 => "copy",
        3 => "plan",
        6 | 7 => "stack",
        9 => "dsp",
        10 => "log",
        11 => "qsl",
        _ => "net",
    }
}

impl Station {
    pub(super) fn log_tool_page(&mut self, tab: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let name = TABS[tab];
        let head = self.page_head("\u{2039} Logbook", Screen::Logbook, name, cx);
        let what = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(10.0)))
            .px(px(tight(14.0)))
            .py(px(tight(12.0)))
            .rounded(px(tight(14.0)))
            .bg(rgb(hue().header))
            .child(icon(picture(tab), wide(20.0), hue().text_strong))
            .child(div().child(about(tab)).text_color(rgb(hue().text_strong)));
        let parts = self.log_tool_parts(tab, cx);
        let cards = parts
            .into_iter()
            .map(|part| card().flex_none().w_full().child(part));
        let page = column()
            .id("logbook tool")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                column()
                    .w_full()
                    .max_w(px(wide(WIDE)))
                    .gap(px(tight(10.0)))
                    .child(what)
                    .children(cards),
            );
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .text_size(px(normal()))
            .child(self.scrolls("logbook tool", page, cx));
        vec![head.into_any_element(), body.into_any_element()]
    }
}
