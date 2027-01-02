// SPDX-License-Identifier: MPL-2.0

//! The stations on a phone: the list, the chosen one with its parts, or one part. See `stations.rs`.

use gpui::{AnyElement, Context, div, px};

use super::kit::*;
use crate::public_view::Managed;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
    pub fn stations_phone(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(open) = self.open_screen(cx) {
            return self.managed_phone(open, cx);
        }
        let deed =
            chip("find stations", "Look again", false).on_click(Self::act(cx, Self::find_remote));
        // The steps for a new station have a page of their own.
        if self.tablet.station_new {
            let head = row()
                .flex_none()
                .h(px(50.0))
                .px(px(8.0))
                .gap(px(6.0))
                .child(
                    chip_icon("leave new station", "before", false)
                        .named("My stations")
                        .on_click(Self::act(cx, |s| s.tablet.station_new = false)),
                )
                .child(bold("Add a station").flex_1().text_size(px(19.0)));
            let cards = column()
                .flex_none()
                .px(px(8.0))
                .pt(px(6.0))
                .children(self.station_cards(cx));
            return self.rolls("new station", head, [cards.into_any_element()], cx);
        }
        let title = self.small_title("My stations", Some(deed), cx);
        let parts = column()
            .flex_none()
            .px(px(8.0))
            .pt(px(6.0))
            .gap(px(10.0))
            .child(self.station_tiles(cx));
        self.rolls("stations", title, [parts.into_any_element()], cx)
    }

    /// A station, or one page of it: the way back and the name, its tabs in a line that is moved sideways, then the
    /// chosen one as cards below each other.
    fn managed_phone(&self, open: Managed, cx: &mut Context<Self>) -> AnyElement {
        let Managed {
            back,
            title,
            state,
            deeds,
            problems,
            parts,
            cards,
            bar,
            ..
        } = open;
        let head = row()
            .flex_none()
            .h(px(50.0))
            .px(px(8.0))
            .gap(px(6.0))
            .child(
                chip_icon("leave station part", "before", false)
                    .named(back)
                    .on_click(Self::act(cx, Self::leave_station_part)),
            )
            .child(
                bold(title)
                    .flex_shrink(1.0)
                    .min_w_0()
                    .truncate()
                    .text_size(px(19.0)),
            )
            .children(state.map(|(word, color)| {
                row()
                    .flex_none()
                    .gap(px(6.0))
                    .child(square(color, 9.0).rounded_full())
                    .child(dim(word).text_size(px(14.0)))
            }))
            .child(div().flex_1())
            .children(deeds);
        let tabs = (!parts.is_empty()).then(|| {
            row()
                .id("station parts")
                .flex_none()
                .w_full()
                .overflow_x_scroll()
                .px(px(10.0))
                .pb(px(8.0))
                .gap(px(6.0))
                .children(parts)
        });
        let head = column().flex_none().child(head).children(tabs);
        let content = column()
            .flex_none()
            .w_full()
            .px(px(10.0))
            .pt(px(4.0))
            .gap(px(10.0))
            .children(problems)
            .children(cards)
            .children(bar);
        self.rolls("stations", head, [content.into_any_element()], cx)
    }
}
