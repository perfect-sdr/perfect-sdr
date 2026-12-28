// SPDX-License-Identifier: MPL-2.0

//! The stations on a phone: the list, or the chosen one. See `stations.rs`.

use gpui::{AnyElement, Context, px};

use super::kit::*;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
    pub fn stations_phone(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let is_open = self.manage.open.is_some();
        let deed = match is_open {
            true => chip("all stations", "All stations", false)
                .on_click(Self::act(cx, |s| s.show_new_station(""))),
            false => chip("find stations", "Look again", false)
                .on_click(Self::act(cx, Self::find_remote)),
        };
        let title = self.small_title("Stations", Some(deed), cx);
        let parts = column()
            .flex_none()
            .px(px(8.0))
            .pt(px(6.0))
            .gap(px(10.0))
            .children((!is_open).then(|| self.station_tiles(cx)))
            .children(self.station_cards(cx));
        self.rolls("stations", title, [parts.into_any_element()], cx)
    }
}
