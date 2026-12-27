// SPDX-License-Identifier: MPL-2.0

//! The sheet for a remote station, see `crate::remote`.

use gpui::{Context, Div, div, px, rgb};

use super::*;
use crate::remote::{ABOUT, ADDRESS, DATA, PAGE, PASSWORD};
use crate::words::prelude::*;
use crate::{sharing, tailscale};

impl Station {
    /// This computer as the station.
    fn sharing_part(&self, cx: &mut Context<Self>) -> Div {
        let deed = self.sharing_deed().map(|(label, deed)| {
            chip("shared radio", label, false)
                .h(px(tight(44.0)))
                .on_click(Self::act(cx, deed))
        });
        column()
            .child(self.switch_row(sharing::ON, sharing::ON, cx))
            .when(self.is_on(sharing::ON), |d| {
                d.child(
                    line()
                        .child(two_lines(sharing::STATE, self.sharing_words()))
                        .children(deed),
                )
                .child(line().child(two_lines(sharing::PASSWORD, self.sharing_password())))
                .child(self.switch_row(sharing::MAY_SEND, sharing::MAY_SEND, cx))
            })
    }

    /// The own account, through which stations somewhere else are found and reached.
    fn tailscale_part(&self, cx: &mut Context<Self>) -> Div {
        let deed = self.tailscale_deed().map(|(label, deed)| {
            chip("tailscale account", label, false)
                .h(px(tight(44.0)))
                .on_click(Self::act(cx, deed))
        });
        let account = line()
            .child(two_lines(tailscale::ACCOUNT, self.tailscale_words()))
            .children(deed);
        let server = self.named_field(
            "Server",
            tailscale::SERVER,
            "Empty for that of Tailscale",
            cx,
        );
        column()
            .gap(px(tight(8.0)))
            .child(self.switch_row(tailscale::ON, tailscale::ON, cx))
            .when(self.is_on(tailscale::ON), |d| {
                d.child(account).child(server)
            })
    }

    pub(super) fn remote_sheet(&self, cx: &mut Context<Self>) -> Div {
        let attempt = self.attempt();
        let label = match attempt {
            Some(None) => "Connecting",
            _ => "Connect",
        };
        let head = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(headline(PAGE).flex_1())
            .child(
                chip("cancel", "Cancel", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| {
                        s.give_up();
                        s.tablet.sheet = None;
                        s.editing = None;
                    })),
            )
            .child(
                chip("connect", label, MAIN)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, Self::connect_remote)),
            );
        let rows: Vec<Div> = self
            .distant
            .stations()
            .iter()
            .enumerate()
            .map(|(i, station)| {
                let address = station.address.clone();
                line()
                    .min_h(px(tight(58.0)))
                    .child(two_lines(station.name.clone(), station.address.clone()))
                    .child(
                        chip(("found station", i), "Choose", false)
                            .h(px(tight(44.0)))
                            .on_click(Self::act(cx, move |s| s.choose_remote(&address))),
                    )
            })
            .collect();
        let again = chip("find stations", "Look again", false)
            .h(px(tight(36.0)))
            .on_click(Self::act(cx, Self::find_remote));
        column()
            .child(head)
            .child(dim(ABOUT))
            .child(
                row()
                    .child(above(self.distant.words()).flex_1())
                    .child(again),
            )
            .child(column().children(rows))
            .child(self.tailscale_part(cx))
            .child(self.named_field("Address", ADDRESS, "Such as 192.168.1.20", cx))
            .child(self.named_field("Password", PASSWORD, "The one the station shows", cx))
            .children(
                attempt
                    .flatten()
                    .map(|problem| div().text_color(rgb(hue().transmit_text)).child(problem)),
            )
            .child(
                column()
                    .gap(px(tight(6.0)))
                    .child(self.label("Data", DATA, cx))
                    .child(row().child(self.option_segments(DATA, cx))),
            )
            .when(!crate::MOBILE, |d| d.child(self.sharing_part(cx)))
    }
}
