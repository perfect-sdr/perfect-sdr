// SPDX-License-Identifier: MPL-2.0

//! The page Programs: how other programs use the radio through this one.

use gpui::Context;

use super::*;
use crate::words::prelude::*;

impl Station {
    pub(super) fn rig_programs(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let _ = cx;
        vec![card().child(dim("Programs")).into_any_element()]
    }
}
