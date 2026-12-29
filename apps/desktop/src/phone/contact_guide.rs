// SPDX-License-Identifier: MPL-2.0

//! The contact guide on a phone, see `contact_guide/pages.rs`.

use gpui::{AnyElement, Context};

use crate::contact_guide::TITLE;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
    pub fn contact_guide_phone(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        column()
            .flex_1()
            .min_h_0()
            .child(self.small_title(TITLE, None, cx))
            .child(self.contact_guide_view(area.0, cx))
            .into_any_element()
    }
}
