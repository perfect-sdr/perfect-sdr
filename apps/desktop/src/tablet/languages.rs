// SPDX-License-Identifier: MPL-2.0

//! The choice of the language, on its page in the settings and at the first start. Every language is called what its
//! speakers call it, whatever the app speaks at the moment.

use gpui::Context;

use super::*;
use crate::words::{self, CHOICE, CHOICES, Language, SYSTEM, language, raw};

impl Station {
    /// All languages below each other, and the one of the device.
    pub fn language_list(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.option(CHOICE);
        let lines = CHOICES.into_iter().map(|name| {
            let on = name == chosen;
            let (label, about) = match name {
                SYSTEM => (name.into(), Some(raw(Language::of_system().name()))),
                _ => (raw(name), None),
            };
            row()
                .id(SharedString::from(format!("language {name}")))
                .min_h(px(54.0))
                .px(px(18.0))
                .py(px(8.0))
                .gap(px(14.0))
                .rounded(px(12.0))
                .border_2()
                .border_color(rgb(if on { hue().selected } else { hue().line }))
                .cursor_pointer()
                .when(!on, |d| d.hover(|d| d.bg(rgb(hue().button_hover))))
                .role(Role::RadioButton)
                .pressed(on)
                .named(label.clone())
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(bold(label).text_color(rgb(hue().text_strong)))
                        .children(about.map(|a| dim(a).text_size(px(small())))),
                )
                .when(on, |d| d.child(icon("check", 20.0, hue().text_strong)))
                .on_click(Self::act(cx, move |s| s.set_option(CHOICE, name)))
        });
        let lines: Vec<_> = lines.collect();
        column()
            .w_full()
            .max_w(px(560.0))
            .gap(px(8.0))
            .children(lines)
    }

    /// The languages beside each other, for the opening picture. The one of the device is chosen already.
    pub(super) fn language_row(&self, cx: &mut Context<Self>) -> Div {
        let names = CHOICES.into_iter().filter(|name| *name != SYSTEM);
        let buttons = names.map(|name| {
            let on = name == language().name();
            row()
                .id(SharedString::from(format!("language {name}")))
                .flex_none()
                .h(px(44.0))
                .px(px(either(12.0, 16.0)))
                .rounded(px(10.0))
                .cursor_pointer()
                .text_color(rgb(if on {
                    hue().text_strong
                } else {
                    hue().text_soft
                }))
                .when(on, |d| d.bg(rgb(hue().button_lit)).font_weight(BOLD))
                .when(!on, |d| d.hover(|d| d.bg(rgb(hue().button))))
                .role(Role::RadioButton)
                .pressed(on)
                .named(raw(name))
                .child(raw(name))
                .on_click(Self::act(cx, move |s| s.set_option(CHOICE, name)))
        });
        let buttons: Vec<_> = buttons.collect();
        row()
            .flex_wrap()
            .gap(px(4.0))
            .child(
                div()
                    .flex_none()
                    .mr(px(8.0))
                    .child(icon("globe", 24.0, hue().text_soft)),
            )
            .children(buttons)
    }
}
