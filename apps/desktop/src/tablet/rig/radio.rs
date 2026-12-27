// SPDX-License-Identifier: MPL-2.0

//! The page Radio: frequency, meters, buttons and sliders of the connected radio.

use gpui::Context;

use super::*;
use crate::words::prelude::*;

impl Station {
    pub(super) fn rig_radio(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            card()
                .children(self.transceiver_controls(cx))
                .into_any_element(),
        ]
    }
}
