// SPDX-License-Identifier: MPL-2.0

//! The page Macros: commands and steps kept under a name.

use gpui::Context;

use super::*;
use crate::words::prelude::*;

impl Station {
    pub(super) fn rig_macros(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let _ = cx;
        vec![card().child(dim("Macros")).into_any_element()]
    }
}
