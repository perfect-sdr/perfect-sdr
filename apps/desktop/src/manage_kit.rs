// SPDX-License-Identifier: MPL-2.0

//! What the screen of a station and the screen of its public page are made of: the facts on top, the parts at the left
//! with what they are now, cards with one line for each thing that can be set, and one bar for saving. Nothing of it
//! opens or closes.

use gpui::{AnyElement, Div, ElementId, IntoElement, Role, SharedString, Stateful, div, px, rgb};

use crate::phone::kit::toggle;
use crate::theme::*;
use crate::words::prelude::*;

/// What stands in a fact that is fine, in every theme.
pub const FINE: u32 = 0x7fd487;

/// How wide the parts at the left are.
pub const PARTS: f32 = 252.0;

/// The facts on top, each with its name above it. The first one gets more room, it is mostly an address.
pub fn facts(all: Vec<(&'static str, SharedString, Option<u32>)>) -> Div {
    let all = all
        .into_iter()
        .enumerate()
        .map(|(i, (name, value, color))| {
            column()
                .flex_grow(1.0)
                .flex_shrink(1.0)
                .flex_basis(px(if i == 0 { 240.0 } else { 150.0 }))
                .min_w(px(either(96.0, 130.0)))
                .px(px(either(11.0, 14.0)))
                .py(px(9.0))
                .gap(px(2.0))
                .rounded(px(8.0))
                .bg(rgb(hue().panel))
                .child(dim(name).text_size(px(small())))
                .child(
                    bold(value)
                        .w_full()
                        .truncate()
                        .text_size(px(normal() + 2.0))
                        .text_color(rgb(color.unwrap_or(hue().text_strong))),
                )
        });
    row()
        .flex_none()
        .w_full()
        .flex_wrap()
        .gap(px(8.0))
        .children(all)
}

/// One part in the list at the left, with what it is now below its name.
pub fn part_line(
    id: impl Into<ElementId>,
    picture: &'static str,
    title: &'static str,
    about: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let (text, soft) = match on {
        true => (hue().selected_text, hue().selected_text),
        false => (hue().text, hue().text_dim),
    };
    let about = about.into();
    row()
        .id(id)
        .flex_none()
        .w_full()
        .min_h(px(tap(52.0)))
        .px(px(12.0))
        .py(px(7.0))
        .gap(px(12.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .when(on, |d| d.bg(rgb(hue().selected)))
        .when(!on, |d| d.hover(|d| d.bg(rgb(hue().button))))
        .when(phone(), |d| d.border_b_1().border_color(rgb(hue().line)))
        .child(icon(picture, 21.0, text))
        .child(
            column()
                .flex_1()
                .min_w_0()
                .gap(px(1.0))
                .text_color(rgb(text))
                .child(
                    div()
                        .truncate()
                        .when(on, |d| d.font_weight(gpui::FontWeight::BOLD))
                        .text_size(px(either(16.0, normal() + 1.0)))
                        .child(title),
                )
                .when(!about.is_empty(), |d| {
                    d.child(
                        div()
                            .truncate()
                            .text_size(px(either(13.5, small())))
                            .text_color(rgb(soft))
                            .child(about),
                    )
                }),
        )
        .when(phone(), |d| d.child(icon("after", 14.0, hue().text_dim)))
        .named(title)
        .pressed(on)
}

/// A card with its name on top.
pub fn sheet(title: impl IntoElement + 'static) -> Div {
    column()
        .flex_1()
        .min_w(px(either(240.0, 300.0)))
        .p(px(either(12.0, 16.0)))
        .gap(px(8.0))
        .rounded(px(either(12.0, 8.0)))
        .bg(rgb(hue().panel))
        .child(
            row()
                .w_full()
                .min_h(px(28.0))
                .gap(px(8.0))
                .text_size(px(normal() + 2.0))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(hue().text_strong))
                .child(title),
        )
}

/// The name of a card with buttons at its right.
pub fn sheet_head(title: impl Into<SharedString>, deeds: Vec<AnyElement>) -> Div {
    row()
        .w_full()
        .items_center()
        .gap(px(8.0))
        .child(div().flex_1().min_w_0().truncate().child(title.into()))
        .children(deeds.into_iter().map(|d| {
            div()
                .flex_none()
                .font_weight(gpui::FontWeight::NORMAL)
                .text_size(px(normal()))
                .child(d)
        }))
}

/// Cards side by side. Where there is no room for that, they stand below each other.
pub fn beside_each_other(cards: Vec<Div>) -> Div {
    if phone() {
        // Each as wide as the screen, so that texts break instead of running out of it.
        let cards = cards
            .into_iter()
            .map(|card| card.flex_none().w_full().min_w_0());
        return column().flex_none().w_full().gap(px(10.0)).children(cards);
    }
    row()
        .flex_none()
        .w_full()
        .flex_wrap()
        .items_start()
        .gap(px(10.0))
        .children(cards)
}

/// One thing that is set: its name, a word about it, and what sets it at the right.
pub fn set_line(
    name: impl IntoElement + 'static,
    about: &'static str,
    with: impl IntoElement + 'static,
) -> Div {
    row()
        .w_full()
        .min_h(px(tap(40.0)))
        .py(px(4.0))
        .gap(px(12.0))
        .border_t_1()
        .border_color(rgb(hue().line))
        .child(
            column()
                .flex_1()
                .min_w(px(110.0))
                .text_color(rgb(hue().text_strong))
                .child(name)
                .when(!about.is_empty(), |d| {
                    d.child(dim(about).text_size(px(small())))
                }),
        )
        .child(with)
}

/// The place for a field at the right of a line.
pub fn boxed(width: f32, field: impl IntoElement + 'static) -> Div {
    div()
        .flex_none()
        .w(px(if phone() { width.min(170.0) } else { width }))
        .child(field)
}

/// Something that is on or off, in a line.
pub fn switch(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .child(toggle(on))
        .role(Role::Switch)
        .pressed(on)
        .named(name)
}

/// One of several of which one is chosen.
pub fn choice(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    button(id, label, on)
        .flex_none()
        .h(px(tap(30.0)))
        .pressed(on)
}

/// A small word with a background, such as "Open now".
pub fn mark(text: impl Into<SharedString>, is_good: bool) -> Div {
    let (back, color) = match is_good {
        true => (0x24482a, 0xa6e6ad),
        false => (hue().button_lit, hue().text_soft),
    };
    div()
        .flex_none()
        .px(px(9.0))
        .py(px(2.0))
        .rounded(px(10.0))
        .bg(rgb(back))
        .text_color(rgb(color))
        .text_size(px(small()))
        .whitespace_nowrap()
        .child(text.into())
}

/// The bar that says what is not saved yet. `changed` is empty when everything is.
pub fn save_bar(changed: SharedString, discard: Stateful<Div>, save: Stateful<Div>) -> Div {
    let is_saved = changed.is_empty();
    row()
        .flex_none()
        .w_full()
        .flex_wrap()
        .min_h(px(tap(50.0)))
        .pl(px(16.0))
        .pr(px(10.0))
        .py(px(8.0))
        .gap(px(8.0))
        .rounded(px(8.0))
        .bg(rgb(hue().button))
        .map(|d| match is_saved {
            true => d.child(dim("Everything is saved").flex_1().min_w_0()),
            false => d
                .child(
                    bold("Not saved")
                        .flex_none()
                        .text_color(rgb(hue().text_strong)),
                )
                .child(div().flex_1().min_w(px(80.0)).child(changed)),
        })
        .child(discard.flex_none().when(is_saved, |d| d.opacity(0.4)))
        .child(save.flex_none().when(is_saved, |d| d.opacity(0.4)))
}

/// A note below the lines of a card.
pub fn note(text: impl Into<SharedString>) -> Div {
    dim(text).w_full().text_size(px(small()))
}
