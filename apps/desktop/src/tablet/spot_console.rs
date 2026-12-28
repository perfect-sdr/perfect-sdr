// SPDX-License-Identifier: MPL-2.0

//! What the DX spots screen shows in the place of the list: announcements, the sun and the console of a node.

use gpui::{Context, Div, px};

use super::*;
use crate::cluster::LINE;
use crate::cluster::console::{ANNOUNCE, ANNOUNCEMENTS, CONSOLE, SUN, VIEW, WORLD};

impl Station {
    /// What was chosen for the middle of the DX spots screen, if it is not the list.
    pub(super) fn spots_instead(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let content = match self.option(VIEW) {
            ANNOUNCEMENTS => self.announcement_part(cx),
            SUN => {
                let list = column()
                    .id("sun reports")
                    .flex_1()
                    .min_h_0()
                    .pr(px(tight(10.0)))
                    .overflow_y_scroll()
                    .children(self.sun_tables(cx));
                card().child(self.scrolls("sun reports", list, cx))
            }
            WORLD => self.world_part(cx),
            CONSOLE => self.console_part(cx),
            _ => return None,
        };
        Some(content.flex_1().min_h_0())
    }

    fn world_part(&mut self, cx: &mut Context<Self>) -> Div {
        let map = column()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(self.world_of_spots(cx))
            .child(rounded_off(tight(14.0), None));
        column()
            .gap(px(tight(10.0)))
            .child(map)
            .children(self.spot_on_world(cx).map(|d| card().child(d)))
    }

    fn announcement_part(&self, cx: &mut Context<Self>) -> Div {
        let lines = self.announcement_lines();
        let empty = lines.is_empty();
        let list = column()
            .id("announcements")
            .flex_1()
            .min_h_0()
            .pr(px(tight(10.0)))
            .overflow_y_scroll()
            .children(lines)
            .when(empty, |d| {
                d.child(dim("Nobody has announced anything yet."))
            });
        card()
            .children(self.console_nodes(cx))
            .child(self.scrolls("announcements", list, cx))
            .child(self.named_field("Send an announcement", ANNOUNCE, "Your text", cx))
            .child(self.announce_buttons(cx))
    }

    fn console_part(&self, cx: &mut Context<Self>) -> Div {
        let chips = self.console_chips(cx);
        card()
            .children(self.console_nodes(cx))
            .child(self.label("Console", CONSOLE, cx).flex_none())
            .child(self.console_lines(cx))
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(tight(7.0)))
                    .children(chips),
            )
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(8.0)))
                    .child(
                        self.named_field("Send a command", LINE, "sh/dx 20", cx)
                            .flex_1(),
                    )
                    .child(
                        chip("send console", "Send", MAIN)
                            .on_click(Self::act(cx, Self::send_typed_line)),
                    ),
            )
    }
}
