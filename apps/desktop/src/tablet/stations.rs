// SPDX-License-Identifier: MPL-2.0

//! The Stations screen of a computer and an iPad, see `stations.rs`.

use gpui::{Context, px};

use super::*;
use crate::manage_kit::PARTS;
use crate::public_view::Managed;
use crate::words::prelude::*;

impl Station {
    pub(super) fn stations_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(open) = self.open_screen(cx) {
            return self.managed_page(open, cx);
        }
        let head = self
            .head(Some("Stations"), cx)
            .child(div().flex_1())
            .child(
                pictured("find stations", "hist", "Look again", false)
                    .on_click(Self::act(cx, Self::find_remote)),
            )
            .child(
                pictured("add station", "plus", "Add a station", MAIN)
                    .on_click(Self::act(cx, |s| s.show_new_station(""))),
            );
        let list = column()
            .id("station tiles")
            .flex_none()
            .w(px(self.station_list_width()))
            .h_full()
            .overflow_y_scroll()
            .pr(px(tight(6.0)))
            .child(self.station_tiles(cx));
        let chosen = column()
            .id("station cards")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .children(self.station_cards(cx));
        let chosen = self.scrolls("station cards", chosen, cx);
        let body = row()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .px(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .child(list)
            .child(chosen);
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// A station or its public page: the facts on top, the parts at the left, the chosen one beside them.
    fn managed_page(&self, open: Managed, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Managed {
            back,
            title,
            deeds,
            facts,
            problems,
            parts,
            cards,
            bar,
        } = open;
        let head = self
            .head(None, cx)
            .child(
                pictured("leave station part", "before", back.clone(), false)
                    .named(back)
                    .on_click(Self::act(cx, Self::leave_station_part)),
            )
            .child(
                bold(title)
                    .flex_shrink(1.0)
                    .min_w_0()
                    .truncate()
                    .mx(px(tight(8.0)))
                    .text_size(px(letters(24.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(div().flex_1())
            .children(deeds);
        let top = column()
            .flex_none()
            .px(px(tight(12.0)))
            .pb(px(tight(10.0)))
            .gap(px(8.0))
            .child(facts)
            .children(problems);
        let list = column()
            .id("station parts")
            .flex_none()
            .w(px(PARTS))
            .h_full()
            .overflow_y_scroll()
            .gap(px(2.0))
            .children(parts);
        let chosen = column()
            .id("station cards")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .gap(px(10.0))
            .children(cards);
        let chosen = self.scrolls("station cards", chosen, cx);
        let right = column()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(8.0))
            .child(chosen)
            .children(bar);
        let body = row()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .child(list)
            .child(right);
        vec![
            head.into_any_element(),
            top.into_any_element(),
            body.into_any_element(),
        ]
    }
}
