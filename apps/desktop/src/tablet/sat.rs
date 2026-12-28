// SPDX-License-Identifier: MPL-2.0

//! The views of the Satellites screen beside the map, each in a file of its own. They fit any width from that of a phone.
//! What they are about is in `crate::sat`.

mod alarms;
mod chart;
mod choices;
mod details;
mod editor;
mod elements;
mod groups;
mod now;
mod passes;
mod radio;
mod schedule;
mod table;
mod time;
mod together;
mod window;

pub(super) use chart::STRIP;

use gpui::{Context, Div, px};

use super::*;
use crate::sat::View;
use crate::words::prelude::*;

impl Station {
    /// The buttons that choose the view.
    pub(super) fn sat_views(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let all = View::ALL.into_iter().map(|v| (v, v.label()));
        let views = Self::segments(
            "satellite views",
            all,
            Some(self.sat.view),
            cx,
            |s, view| {
                s.sat.view = view;
            },
        );
        row()
            .id("views")
            .flex_none()
            .gap(px(tight(8.0)))
            .overflow_x_scroll()
            .child(views.flex_1())
            .child(self.time_pill(cx))
    }

    /// Everything but the map, which every layout draws in its own way.
    pub fn sat_view(&mut self, cx: &mut Context<Self>) -> Div {
        let view = match self.sat.view {
            View::Map => column(),
            View::Now => self.sat_now(cx),
            View::Passes => self.sat_passes(cx),
            View::Schedule => self.sat_schedule(cx),
            View::Together => self.sat_together(cx),
            View::Details => self.sat_details(cx),
            View::Radio => self.sat_radio(cx),
        };
        let bar = self.time_bar(cx);
        column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(tight(8.0)))
            .children(bar)
            .child(view.flex_1().min_w_0().min_h_0().gap(px(tight(8.0))))
    }
}
