// SPDX-License-Identifier: MPL-2.0

//! Buttons and lines of the Digital screen, which look like the others of the layout they are in.

use gpui::{Context, Div, SharedString, Stateful, div, px, rgb};

use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// A button in the style of the layout.
pub fn chip(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let (id, label) = (id.into(), label.into());
    match phone() {
        true => crate::phone::kit::chip(id, label, on),
        false => crate::tablet::chip(id, label, on),
    }
}

/// The same for places with many of them.
pub fn small_chip(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let chip = chip(id, label, on);
    match phone() {
        true => chip.px(px(11.0)),
        false => chip.h(px(sized(38.0, 24.0))).px(px(sized(12.0, 8.0))),
    }
}

/// A box with a background of its own. On a phone it reaches from edge to edge.
pub fn card() -> Div {
    match phone() {
        true => column()
            .flex_none()
            .bg(rgb(hue().panel))
            .px(px(crate::phone::kit::SIDES))
            .py(px(10.0))
            .gap(px(8.0)),
        false => crate::tablet::card().p(px(tight(10.0))).gap(px(tight(8.0))),
    }
}

/// Buttons beside each other, in as many lines as they need.
pub fn wrapped(all: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    row()
        .flex_none()
        .flex_wrap()
        .gap(px(tight(6.0)))
        .children(all)
}

/// The same with parts of any kind. Where a finger is used there is one line, which can be moved.
pub fn flowing(id: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .w_full()
        .gap(px(tight(10.0)))
        .map(|d| match touch() {
            true => d.overflow_x_scroll(),
            false => d.flex_wrap(),
        })
}

/// The name of what follows.
pub fn above(text: impl Into<SharedString>) -> Div {
    dim(text)
        .flex_none()
        .text_size(px(small()))
        .line_height(px(wide(17.0)))
}

/// One entry of a list that can be pressed.
pub fn entry(id: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let (back, text) = match on {
        true => (hue().selected, hue().selected_text),
        false => (hue().panel, hue().text),
    };
    row()
        .id(id.into())
        .flex_none()
        .min_h(px(tap(26.0)))
        .px(px(tight(8.0)))
        .gap(px(tight(8.0)))
        .rounded(px(tight(7.0)))
        .cursor_pointer()
        .text_color(rgb(text))
        .when(on, |d| d.bg(rgb(back)).pressed(true))
}

impl Station {
    /// A switch as a button that is lit while it is on.
    pub fn switch_chip(
        &self,
        key: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        small_chip(key, label, self.is_on(key)).on_click(Self::act(cx, move |s| s.toggle(key)))
    }

    /// A slider with its name and what it is set to.
    pub fn named_slider(
        &self,
        name: &'static str,
        slider: Slider,
        words: String,
        cx: &mut Context<Self>,
    ) -> Div {
        let short = |d: Div| d.flex_none().whitespace_nowrap().text_size(px(small()));
        row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(short(self.label(name, name, cx)))
            .child(div().w(px(wide(90.0))).child(self.slider(slider, cx)))
            .child(short(dim(words)).min_w(px(wide(34.0))))
    }
}
