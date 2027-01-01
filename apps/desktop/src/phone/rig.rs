// SPDX-License-Identifier: MPL-2.0

//! The transceiver on a phone. The pages are those of the larger screens, see `tablet/rig.rs`.

use gpui::{AnyElement, Context, div, px};

use super::Page;
use super::kit::*;
use crate::station::*;
use crate::theme::*;
use crate::transceiver::{PAGE, PAGES, SWITCH};
use crate::words::prelude::*;
use crate::words::t;

/// The part that the screen begins with.
const OPERATE: &str = "Radio";

impl Station {
    pub fn rig_phone(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // The first page is for operating. Another part has a page of its own: it opens when it is chosen, here or
        // from somewhere else such as the search, and coming back from it leads to operating again.
        let now = self.option(PAGE);
        let before = std::mem::replace(&mut self.phone.rig_seen, now);
        if now != OPERATE && before == now {
            self.set_option(PAGE, OPERATE);
            self.phone.rig_seen = OPERATE;
        } else if now != OPERATE {
            self.open_page(Page::RigPart);
            return self.rig_part_page(cx);
        }
        let on = self.is_on(SWITCH);
        let connect = chip(
            "connect transceiver",
            if on { "Disconnect" } else { "Connect" },
            !on,
        )
        .on_click(Self::act(cx, Self::press_connect));
        let title = self.small_title("Transceiver", Some(connect), cx);
        let words = div()
            .flex_none()
            .px(px(SIDES))
            .py(px(6.0))
            .child(self.transceiver_words());
        let radios = column()
            .flex_none()
            .px(px(SIDES))
            .pb(px(6.0))
            .children(self.rig_tabs(cx));
        let others: Vec<_> = PAGES.iter().filter(|p| **p != OPERATE).collect();
        let names: Vec<_> = others.iter().map(|p| t(Self::rig_part_name(p))).collect();
        let more_parts = entry("more of the transceiver")
            .min_h(px(60.0))
            .child(two_lines("More", crate::words::raw(names.join(", "))))
            .child(more(""))
            .on_click(Self::act(cx, |s| s.open_page(Page::RigList)));
        let parts = column()
            .flex_none()
            .px(px(SIDES))
            .pt(px(10.0))
            .gap(px(10.0))
            .children(self.rig_parts(cx));
        let content = [
            words.into_any_element(),
            radios.into_any_element(),
            more_parts.into_any_element(),
            parts.into_any_element(),
        ];
        self.rolls("transceiver", title, content, cx)
    }

    /// The parts of the transceiver beside operating it. Each has the whole page once it is open.
    pub(super) fn rig_list_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("More", None, cx);
        let mut content = Vec::new();
        for page in PAGES.iter().copied().filter(|p| *p != OPERATE) {
            content.push(
                entry(page)
                    .min_h(px(60.0))
                    .child(div().flex_1().min_w_0().child(Self::rig_part_name(page)))
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| {
                        s.set_option(PAGE, page);
                        s.phone.rig_seen = page;
                        s.open_page(Page::RigPart);
                    }))
                    .into_any_element(),
            );
        }
        self.rolls("transceiver parts", title, content, cx)
    }

    /// The same names as on a computer, where the last two are subjects of Set up.
    fn rig_part_name(page: &'static str) -> &'static str {
        match page {
            "Radio" => "Operate",
            "Menu" => "Menu of the radio",
            "Connections" => crate::set_up::TAB,
            "Programs" => crate::transceiver::PROGRAMS,
            page => page,
        }
    }

    /// One part of the transceiver on a page of its own.
    pub(super) fn rig_part_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.phone.rig_seen = self.option(PAGE);
        let title = self.small_title(Self::rig_part_name(self.option(PAGE)), None, cx);
        let parts = column()
            .flex_none()
            .px(px(SIDES))
            .pt(px(6.0))
            .gap(px(10.0))
            .children(self.rig_parts(cx));
        self.rolls("transceiver part", title, [parts.into_any_element()], cx)
    }
}
