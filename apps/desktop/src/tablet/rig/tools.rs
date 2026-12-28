// SPDX-License-Identifier: MPL-2.0

//! The page Tools: what one does with a radio now and then.

use gpui::Context;

use super::*;
use crate::words::prelude::*;

impl Station {
    pub(super) fn rig_tools(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let _ = cx;
        vec![card().child(dim("Tools")).into_any_element()]
    }
}
