// SPDX-License-Identifier: MPL-2.0

//! The page Menu: the settings that the radio has in its own menu.

use gpui::Context;

use super::*;
use crate::transceiver::menu::{FIND, NUMBER, VALUE};
use crate::words::prelude::*;
use crate::words::raw;

impl Station {
    pub(super) fn rig_menu(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.rig_is_there() {
            return vec![self.rig_missing(cx).into_any_element()];
        }
        let portrait = &self.transceiver.status.portrait;
        let head = self.title("Menu of the radio", FIND, cx);
        let card = card().flex_none().child(head);
        if !portrait.menu {
            let words = "The menu of this radio cannot be read from the computer";
            return vec![card.child(dim(words)).into_any_element()];
        }
        let shelf = &self.transceiver.menu;
        let known = !portrait.menu_items.is_empty();
        let field = |label, name, empty, cx: &mut Context<Self>| {
            self.named_field(label, name, empty, cx)
                .flex_1()
                .min_w(px(wide(200.0)))
                .max_w(px(wide(420.0)))
        };
        let above = row()
            .flex_wrap()
            .items_end()
            .gap(px(tight(8.0)))
            .children(known.then(|| field(FIND, FIND, "Name or number", cx)))
            .children((!known).then(|| field(NUMBER, NUMBER, "As in the manual", cx)))
            .child(match known {
                true => {
                    let reads = shelf.reads_all();
                    chip(
                        "read the menu",
                        if reads { "Stop" } else { "Read all" },
                        false,
                    )
                    .on_click(Self::act(cx, Self::read_whole_menu))
                }
                false => chip("read a setting", "Read", MAIN)
                    .on_click(Self::act(cx, Self::read_typed_menu)),
            });
        let mut lines = Vec::new();
        for item in self.menu_shown() {
            let number = item.number;
            let open = shelf.open == Some(number);
            let line = line()
                .id(("menu setting", number as usize))
                .pressed(open)
                .cursor_pointer()
                .child(
                    dim(number.to_string())
                        .flex_none()
                        .w(px(wide(48.0)))
                        .text_right(),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .line_height(px(wide(20.0)))
                        .child(raw(&item.label)),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(hue().text_strong))
                        .child(raw(&shelf.words(number))),
                )
                .on_click(Self::act(cx, move |s| s.open_menu_setting(number)));
            lines.push(line.into_any_element());
            if open {
                lines.push(self.menu_setting(number, &item.values, cx));
            }
        }
        let alone = shelf.open.filter(|_| !known);
        let alone = alone.map(|number| self.menu_setting(number, "", cx));
        let nothing = (known && lines.is_empty()).then(|| dim("Nothing found"));
        vec![
            card.child(above)
                .children(alone)
                .children(nothing)
                .child(column().max_w(px(wide(900.0))).children(lines))
                .into_any_element(),
        ]
    }

    /// The field for a new value, and what the manual says about it.
    fn menu_setting(&self, number: u32, values: &str, cx: &mut Context<Self>) -> AnyElement {
        let refused = self.transceiver.menu.value(number);
        let refused = refused.and_then(|v| v.as_ref().err());
        column()
            .flex_none()
            .py(px(tight(8.0)))
            .gap(px(tight(8.0)))
            .children((!values.is_empty()).then(|| {
                dim(raw(values))
                    .text_size(px(small()))
                    .line_height(px(wide(18.0)))
            }))
            .child(
                row()
                    .flex_wrap()
                    .items_end()
                    .gap(px(tight(8.0)))
                    .child(
                        self.named_field("New value", VALUE, "As in the manual", cx)
                            .flex_1()
                            .min_w(px(wide(160.0)))
                            .max_w(px(wide(420.0))),
                    )
                    .child(
                        chip("write the setting", "Change", MAIN)
                            .on_click(Self::act(cx, Self::write_typed_menu)),
                    ),
            )
            .children(refused.cloned())
            .into_any_element()
    }
}
