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
    lit: impl Into<Lit>,
) -> Stateful<Div> {
    let (id, label) = (id.into(), label.into());
    match phone() {
        true => crate::phone::kit::chip(id, label, lit),
        false => crate::tablet::chip(id, label, lit),
    }
}

/// The same for places with many of them.
pub fn small_chip(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    lit: impl Into<Lit>,
) -> Stateful<Div> {
    let chip = chip(id, label, lit);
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

/// So many of the four bars are lit.
pub fn bars(lit: usize) -> Div {
    let color = theme().levels[if lit > 1 { 1 } else { 0 }];
    row()
        .flex_none()
        .items_end()
        .gap(px(2.0))
        .h(px(wide(14.0)))
        .children((0..4).map(|i| {
            div()
                .w(px(wide(4.0)))
                .h(px(wide(5.0 + 3.0 * i as f32)))
                .rounded(px(1.0))
                .bg(rgb(if i < lit { color } else { hue().mark }))
        }))
}

/// Something short that is known about a station.
pub fn mark(text: impl Into<SharedString>, color: u32) -> Div {
    div()
        .flex_none()
        .px(px(tight(8.0)))
        .rounded(px(wide(10.0)))
        .bg(rgb(hue().button))
        .text_color(rgb(color))
        .text_size(px(small()))
        .line_height(px(wide(20.0)))
        .whitespace_nowrap()
        .child(text.into())
}

/// The name of a part of the screen.
pub fn heading(text: impl Into<SharedString>) -> Div {
    bold(text)
        .flex_none()
        .whitespace_nowrap()
        .text_size(px(normal() + 2.0))
        .line_height(px(wide(22.0)))
        .text_color(rgb(hue().text_strong))
}

/// The button that opens what is needed less often.
pub fn dots(id: &'static str, name: &'static str) -> Stateful<Div> {
    small_chip(id, "\u{22ef}", false).named(name)
}

/// Whose words are in a bubble.
#[derive(Clone, Copy, PartialEq)]
pub enum Whose {
    Theirs,
    Own,
    /// On its way to the antenna now.
    Sending,
    /// What comes by itself.
    Next,
}

/// One message of a talk: who and when in small letters, and below it what was said.
pub fn bubble(side: Whose, head: impl Into<SharedString>, body: impl IntoElement + 'static) -> Div {
    let (back, text) = match side {
        Whose::Theirs => (Some(hue().button), hue().text_strong),
        Whose::Own => (Some(hue().selected), hue().selected_text),
        Whose::Sending => (Some(hue().transmit), ON_RED),
        Whose::Next => (None, hue().text_dim),
    };
    let is_right = matches!(side, Whose::Own | Whose::Sending);
    let content = column()
        .min_w_0()
        .max_w(gpui::relative(0.88))
        .px(px(tight(11.0)))
        .py(px(tight(6.0)))
        .rounded(px(tight(11.0)))
        .text_color(rgb(text))
        .map(|d| match back {
            Some(back) => d.bg(rgb(back)),
            None => d.border_1().border_dashed().border_color(rgb(hue().mark)),
        })
        .child(
            div()
                .text_size(px(small()))
                .line_height(px(wide(17.0)))
                .opacity(0.72)
                .child(head.into()),
        )
        .child(body);
    div()
        .flex()
        .flex_none()
        .w_full()
        .when(is_right, |d| d.justify_end())
        .child(content)
}

/// The same without a ground, where somebody chose the colors of the letters.
pub fn plain_bubble(
    is_own: bool,
    soft: u32,
    head: impl Into<SharedString>,
    body: impl IntoElement + 'static,
) -> Div {
    let content = column()
        .min_w_0()
        .max_w(gpui::relative(0.88))
        .child(
            div()
                .text_size(px(small()))
                .line_height(px(wide(17.0)))
                .text_color(rgb(soft))
                .child(head.into()),
        )
        .child(body);
    div()
        .flex()
        .flex_none()
        .w_full()
        .when(is_own, |d| d.justify_end())
        .child(content)
}

/// The dark ground on which a talk stands. The newest message is always at its lower end.
pub fn talk_ground() -> Div {
    let paper = match crate::themes::is_bright() {
        true => hue().input,
        false => hue().well,
    };
    column()
        .flex_1()
        .min_h(px(70.0))
        .overflow_hidden()
        .rounded(px(tight(10.0)))
        .bg(rgb(paper))
}

impl Station {
    /// Name, info button and switch in a line of a list.
    pub fn switch_item(
        &self,
        label: &'static str,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let tick = checkbox(key, self.is_on(key))
            .named(label)
            .on_click(Self::act(cx, move |s| s.toggle(key)));
        self.item_with(label, key, tick, cx)
    }

    /// The same with something else at the right.
    pub fn item_with(
        &self,
        label: &'static str,
        help: &'static str,
        right: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            .flex_none()
            .min_h(px(tap(30.0)))
            .gap(px(tight(8.0)))
            .child(self.label(label, help, cx).flex_1().min_w_0())
            .child(right)
    }
}
