// SPDX-License-Identifier: MPL-2.0

//! The page for a remote station on a phone, see `crate::remote`.

use gpui::{Context, Div, div, px, rgb};

use super::kit::*;
use crate::remote::{ABOUT, ADDRESS, AMOUNTS, DATA, PASSWORD};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::{sharing, tailscale};

impl Station {
    pub(super) fn remote_page(&self, cx: &mut Context<Self>) -> Div {
        let attempt = self.attempt();
        let mut content = Vec::new();
        content.push(caption(self.distant.words()).into_any_element());
        for (i, station) in self.distant.stations().into_iter().enumerate() {
            let address = station.address.clone();
            content.push(
                entry(("found station", i))
                    .cursor_default()
                    .child(two_lines(station.name.clone(), station.address.clone()))
                    .child(
                        chip(("choose station", i), "Choose", false)
                            .on_click(Self::act(cx, move |s| s.choose_remote(&address))),
                    )
                    .into_any_element(),
            );
        }
        content.push(self.deed_line("Look again", "", cx, Self::find_remote));
        content.push(self.switch_line(tailscale::ON, tailscale::ON, cx));
        if self.is_on(tailscale::ON) {
            content.push(remark(self.tailscale_words()).into_any_element());
            content.extend(
                self.tailscale_deed()
                    .map(|(label, deed)| self.deed_line(label, "", cx, deed)),
            );
            content.push(
                self.typing_line("Server", tailscale::SERVER, "That of Tailscale", cx)
                    .into_any_element(),
            );
        }
        content.push(caption("Station").into_any_element());
        let fields = [
            self.typing_line("Address", ADDRESS, "192.168.1.20", cx)
                .into_any_element(),
            self.typing_line("Password", PASSWORD, "", cx)
                .into_any_element(),
        ];
        content.extend(fields);
        if let Some(problem) = attempt.clone().flatten() {
            content.push(
                div()
                    .flex_none()
                    .px(px(SIDES))
                    .pt(px(8.0))
                    .text_color(rgb(hue().transmit_text))
                    .child(problem)
                    .into_any_element(),
            );
        }
        content.push(caption(DATA).into_any_element());
        let amounts = AMOUNTS.iter().enumerate().map(|(i, amount)| {
            chip(("amount", i), *amount, self.option(DATA) == *amount)
                .on_click(Self::act(cx, move |s| s.set_option(DATA, amount)))
        });
        content.push(
            row()
                .flex_none()
                .px(px(SIDES))
                .gap(px(8.0))
                .children(amounts)
                .into_any_element(),
        );
        if !crate::MOBILE {
            content.push(caption("This computer as a station").into_any_element());
            content.push(self.switch_line(sharing::ON, sharing::ON, cx));
            if self.is_on(sharing::ON) {
                content.push(remark(self.sharing_words()).into_any_element());
                content.push(
                    entry(sharing::PASSWORD)
                        .cursor_default()
                        .child(two_lines(sharing::PASSWORD, self.sharing_password()))
                        .into_any_element(),
                );
                content.push(self.switch_line(sharing::MAY_SEND, sharing::MAY_SEND, cx));
                content.extend(
                    self.sharing_deed()
                        .map(|(label, deed)| self.deed_line(label, "", cx, deed)),
                );
            }
        }
        content.push(remark(ABOUT).into_any_element());
        let list = self.rolls("remote page", div(), content, cx);
        let back = large_button("back", "Back", false).on_click(Self::act(cx, |s| {
            s.give_up();
            s.editing = None;
            s.distant.open = false;
        }));
        let label = match attempt {
            Some(None) => "Connecting",
            _ => "Connect",
        };
        let connect = large_button("connect remote", label, true)
            .on_click(Self::act(cx, Self::connect_remote));
        column()
            .flex_1()
            .min_h_0()
            .child(self.with_foot(list, [back, connect], cx))
    }
}
