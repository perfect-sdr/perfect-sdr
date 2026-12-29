// SPDX-License-Identifier: MPL-2.0

//! To choose which radio it is: every maker with its models and a drawing of each.

use gpui::{Context, Div, SharedString, div, px, rgb};

use super::*;
use crate::handheld::{ANOTHER, FIND, family_of, models_like, picture};

impl Station {
    pub(super) fn handheld_models_sheet(&mut self, cx: &mut Context<Self>) -> Div {
        let now = self.chosen_handheld().map(|radio| radio.kind());
        let kinds = models_like(self.text(FIND));
        let tile = |kind: &'static str, name: &'static str, cx: &mut Context<Self>| {
            let on = now == Some(kind);
            column()
                .id(SharedString::from(format!("model {kind}")))
                .flex_none()
                .w(px(wide(122.0)))
                .items_center()
                .gap(px(tight(6.0)))
                .p(px(tight(8.0)))
                .rounded(px(tight(11.0)))
                .cursor_pointer()
                .named(kind)
                .pressed(on)
                .when(on, |d| d.bg(rgb(hue().button)))
                .hover(|d| d.bg(rgb(hue().button)))
                .child(picture(kind, 158.0))
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .text_size(px(small()))
                        .line_height(px(wide(17.0)))
                        .child(name),
                )
                .children(family_of(kind).map(|_| {
                    div()
                        .text_size(px(small()))
                        .text_color(rgb(hue().text_dim))
                        .child("With cable")
                }))
                .on_click(Self::act(cx, move |s| s.take_handheld_kind(kind)))
        };
        let maker = |kind: &'static str| kind.split_once(' ').unwrap_or((kind, kind));
        let mut parts: Vec<Div> = Vec::new();
        for of_one in kinds.chunk_by(|a, b| maker(a).0 == maker(b).0) {
            let (name, _) = maker(of_one[0]);
            let other = of_one[0] == ANOTHER;
            let tiles = of_one
                .iter()
                .map(|kind| tile(kind, if other { ANOTHER } else { maker(kind).1 }, cx));
            let tiles: Vec<_> = tiles.collect();
            parts.push(
                column()
                    .flex_none()
                    .gap(px(tight(4.0)))
                    .child(above(if other { "Not in the list" } else { name }))
                    .child(row().flex_wrap().items_start().children(tiles)),
            );
        }
        let list = column()
            .id("handheld models")
            .flex_1()
            .min_h_0()
            .pr(px(tight(8.0)))
            .gap(px(tight(12.0)))
            .overflow_y_scroll()
            .children(parts);
        let height = (self.window.1 - 300.0).clamp(240.0, 720.0);
        column()
            .gap(px(tight(10.0)))
            .child(self.sheet_head("Maker and model", cx))
            .child(self.named_field(FIND, FIND, "Yaesu FT-60", cx))
            .child(div().flex().flex_col().h(px(height)).child(self.scrolls(
                "handheld models",
                list,
                cx,
            )))
    }
}
