// SPDX-License-Identifier: MPL-2.0

//! The band maps and the console of the DX cluster on a phone.

use gpui::{AnyElement, Context, px};

use super::Page;
use super::kit::*;
use crate::cluster::LINE;
use crate::cluster::console::{
    ANNOUNCE, ANNOUNCEMENTS, BAND_MAP, CONSOLE, SPOTS, SUN, VIEW, VIEWS, WORLD,
};
use crate::cluster::maps::OWN;
use crate::cluster::overview::HEARD;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
    /// Opens the band maps, which have a page of their own on a phone.
    pub fn open_map_page(&mut self) {
        self.show(Screen::Spots);
        if !self.tablet.on {
            self.open_page(Page::SpotMap);
        }
    }

    /// One band with everybody on it.
    pub fn spot_map(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Band map", None, cx);
        let map = self.front_map();
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(strip("map tabs", self.map_tabs(&[map], cx)))
            .child(self.band_map_box(map, cx))
            .into_any_element()
    }

    /// The choice between spots, announcements, the sun and the console.
    pub(super) fn view_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = match self.option(VIEW) {
            BAND_MAP => SPOTS,
            view => view,
        };
        let views = VIEWS.into_iter().filter(|v| *v != BAND_MAP);
        let chips = views.map(|view| {
            chip(view, view, view == chosen)
                .on_click(Self::act(cx, move |s| s.set_option(VIEW, view)))
        });
        strip("spot views", chips).into_any_element()
    }

    /// The switches for it on the page with the filters.
    pub(super) fn map_lines(&self, cx: &mut Context<Self>) -> [AnyElement; 2] {
        [
            self.switch_line(OWN, OWN, cx),
            self.switch_line(HEARD, HEARD, cx),
        ]
    }

    /// What was chosen instead of the list of spots.
    pub(super) fn spots_instead_phone(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let title = self.small_title("DX spots", None, cx);
        let views = self.view_strip(cx);
        let inside = || column().flex_none().px(px(SIDES)).py(px(6.0));
        let nodes = self.console_nodes(cx).map(|n| inside().child(n));
        Some(match self.option(VIEW) {
            ANNOUNCEMENTS => {
                let lines = self.said_to_all();
                let empty = lines.is_empty();
                let mut content = vec![views];
                content.extend(nodes.map(|n| n.into_any_element()));
                content.push(caption("Send an announcement").into_any_element());
                let text = self.typing_line("Text", ANNOUNCE, "", cx);
                content.push(text.into_any_element());
                let buttons = inside().child(self.announce_buttons(cx));
                content.push(buttons.into_any_element());
                content.push(caption(ANNOUNCEMENTS).into_any_element());
                if empty {
                    let none = remark("Nobody has announced anything yet.");
                    content.push(none.into_any_element());
                }
                content.push(inside().children(lines).into_any_element());
                self.rolls("announcements", title, content, cx)
            }
            SUN => {
                let tables = inside().children(self.sun_tables(cx));
                let content = vec![views, tables.into_any_element()];
                self.rolls("sun reports", title, content, cx)
            }
            WORLD => column()
                .flex_1()
                .min_h_0()
                .child(title)
                .child(views)
                .child(self.world_of_spots(cx))
                .children(self.spot_on_world(cx).map(|d| d.p(px(SIDES))))
                .into_any_element(),
            CONSOLE => column()
                .flex_1()
                .min_h_0()
                .child(title)
                .child(views)
                .children(nodes)
                .child(self.console_lines(cx).mx(px(SIDES)))
                .child(strip("ready commands", self.console_chips(cx)))
                .child(self.typing_line("Command", LINE, "sh/dx 20", cx))
                .child(
                    row().flex_none().p(px(SIDES)).child(
                        large_button("send console", "Send command", false)
                            .on_click(Self::act(cx, Self::send_typed_line)),
                    ),
                )
                .into_any_element(),
            _ => return None,
        })
    }
}
