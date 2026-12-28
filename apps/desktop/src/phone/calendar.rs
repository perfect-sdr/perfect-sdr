// SPDX-License-Identifier: MPL-2.0

//! The calendar on a phone, with the parts of the larger screens, see `tablet/calendar.rs`.

use gpui::{AnyElement, Context, px};

use super::kit::*;
use crate::calendar::{VIEW, VIEWS};
use crate::records::FileWish;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
    pub fn calendar_phone(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let new =
            chip("new appointment", "New", MAIN).on_click(Self::act(cx, Self::new_appointment));
        let title = self.small_title("Calendar", Some(new), cx);
        let views = VIEWS.iter().map(|view| {
            chip(*view, *view, self.option(VIEW) == *view)
                .on_click(Self::act(cx, move |s| s.set_option(VIEW, view)))
        });
        let mut views: Vec<_> = views.collect();
        views.push(
            chip("import calendar", "Import", false)
                .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::Calendar))),
        );
        views.push(
            chip("export calendar", "Export", false).on_click(Self::act(cx, Self::export_calendar)),
        );
        let parts = column()
            .flex_none()
            .px(px(8.0))
            .pt(px(6.0))
            .gap(px(8.0))
            .children(self.calendar_parts(cx));
        let content = [
            strip("calendar views", views).into_any_element(),
            parts.into_any_element(),
        ];
        self.rolls("calendar", title, content, cx)
    }
}
