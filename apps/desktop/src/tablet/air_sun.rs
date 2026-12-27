// SPDX-License-Identifier: MPL-2.0

//! The view Sun of the Propagation screen on a computer and an iPad.

use gpui::{Context, Div};

use super::*;

impl Station {
    pub(super) fn sun_view(&mut self, _cx: &mut Context<Self>) -> Div {
        card().flex_1().min_h_0()
    }
}
