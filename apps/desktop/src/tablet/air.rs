// SPDX-License-Identifier: MPL-2.0

//! The views of the Propagation screen on a computer and an iPad.

use gpui::{Context, Div, Stateful};

use super::*;
use crate::propagation::{VIEW, VIEWS};

impl Station {
    pub(super) fn view_segments(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = self.option(VIEW);
        let views = VIEWS.map(|name| (name, name));
        Self::segments("view", views, Some(chosen), cx, |s, name| {
            s.set_option(VIEW, name)
        })
    }

    /// What is shown instead of the map.
    pub(super) fn air_view(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        match self.option(VIEW) {
            "Forecast" => Some(self.forecast_view(cx)),
            "Sun" => Some(self.sun_view(cx)),
            "Broadcast" => Some(self.broadcast_view(cx)),
            "Beacons" => Some(self.beacons_view(cx)),
            _ => None,
        }
    }
}
