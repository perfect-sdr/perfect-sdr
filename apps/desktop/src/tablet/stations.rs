// SPDX-License-Identifier: MPL-2.0

//! The Stations screen of a computer and an iPad, see `stations.rs`.

use gpui::{Context, px};

use super::*;
use crate::words::prelude::*;

impl Station {
    pub(super) fn stations_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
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
}
