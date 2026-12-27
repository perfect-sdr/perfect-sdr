// SPDX-License-Identifier: MPL-2.0

//! The page Connections: the radios that are saved, and how each is reached.

use gpui::Context;

use super::*;
use crate::words::prelude::*;

impl Station {
    pub(super) fn rig_connections(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            card()
                .child(
                    chip("transceiver settings", "Settings", false)
                        .on_click(Self::act(cx, |s| s.open_settings("Transceiver"))),
                )
                .into_any_element(),
        ]
    }
}
