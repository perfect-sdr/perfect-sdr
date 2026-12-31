// SPDX-License-Identifier: MPL-2.0

//! The screen for the designs of QSL cards: all of them as pictures, and with what a new one can begin. It has nothing
//! to do with single contacts; their cards are in the logbook. The editor is in `card_editor.rs`.

use std::sync::Arc;

use gpui::{AnyElement, Context, Div, Stateful, div, px, rgb};

use super::*;
use crate::card::{self, Design, Shelf};
use crate::words::prelude::*;
use crate::words::raw;

/// Room between the cards.
const GAP: f32 = 16.0;
/// No card is wider than this, and so many stand beside each other that none is much smaller.
const WIDEST: f32 = 460.0;

/// How many cards stand beside each other, and how wide each of them is.
fn sizes(room: f32) -> (usize, f32) {
    let count = ((room + GAP) / (WIDEST * 0.75 + GAP)).floor().max(1.0);
    let width = (room - GAP * (count - 1.0)) / count;
    (count as usize, width.min(WIDEST).floor())
}

/// Only the names supplied with the app are translated.
fn design_name(design: &Design) -> SharedString {
    if design.is_built_in() {
        design.name.clone().into()
    } else {
        raw(&design.name)
    }
}

impl Station {
    pub(super) fn qsl_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let starting = self.cards.starting;
        let head = self
            .page_head("\u{2039} Logbook", Screen::Logbook, "Card designs", cx)
            .when(desk() && !starting, |d| {
                let active = self.card_design();
                d.child(icon("check", wide(18.0), hue().text_strong))
                    .child(dim("Active"))
                    .child(bold(design_name(&active)).min_w_0().truncate())
            })
            .child(div().flex_1())
            .child(match starting {
                true => pill("cancel", "Cancel", false)
                    .on_click(Self::act(cx, |s| s.cards.starting = false)),
                false => pictured("design folder", "folder", "Open folder", false)
                    .on_click(Self::act(cx, |s| s.cards.open_folder = true)),
            })
            .children((!starting && !desk()).then(|| self.new_design_button(cx)));
        let side = tight(14.0);
        let content = self.card_gallery(self.window.0 - RAIL - 2.0 * side - 12.0, cx);
        let body = self.scrolls(
            "card designs",
            div()
                .id("card designs")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(content.px(px(side)).pb(px(side))),
            cx,
        );
        vec![head.into_any_element(), body.into_any_element()]
    }

    pub(crate) fn new_design_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        pictured("new design", "plus", "New design", MAIN)
            .on_click(Self::act(cx, |s| s.cards.starting = true))
    }

    /// All designs, or what a new one can begin with, in so many pixels.
    pub(crate) fn card_gallery(&self, room: f32, cx: &mut Context<Self>) -> Div {
        let (count, width) = sizes(room);
        let lines = |tiles: Vec<Div>| {
            let mut tiles = tiles.into_iter().peekable();
            let mut lines = Vec::new();
            while tiles.peek().is_some() {
                let line: Vec<_> = tiles.by_ref().take(count).collect();
                lines.push(row().items_start().gap(px(GAP)).children(line));
            }
            column().gap(px(tight(18.0))).children(lines)
        };
        let about = |words: &'static str| dim(words).max_w(px(wide(760.0)));
        let page = column().flex_none().gap(px(tight(12.0)));
        if self.cards.starting {
            let mut tiles = vec![self.start_tile(&card::plain(), None, width, cx)];
            tiles.extend(Shelf::Cards.designs().iter().map(|design| {
                let name = design.name.clone();
                self.start_tile(design, Some(name), width, cx)
            }));
            return page
                .child(headline("With what should your new design begin?"))
                .child(about(
                    "Choose one. It becomes a design of your own, and you can change everything on it.",
                ))
                .child(lines(tiles));
        }
        let (built_in, own): (Vec<_>, Vec<_>) = Shelf::Cards
            .designs()
            .into_iter()
            .partition(|d| d.is_built_in());
        let tiles = |designs: Vec<Arc<Design>>, cx: &mut Context<Self>| {
            let tiles = designs.iter().map(|d| self.design_tile(d, width, cx));
            lines(tiles.collect())
        };
        let page = page
            .children(self.shown_as(cx))
            .when(!desk() || self.config.help, |d| d.child(about(
                "Every design works for all your callsigns. The callsign, its place and the contact are filled in by the logbook.",
            )));
        let page = if desk() {
            page.child(
                row()
                    .bg(rgb(hue().panel))
                    .rounded(px(tight(12.0)))
                    .px(px(tight(16.0)))
                    .py(px(tight(10.0)))
                    .child(headline("My designs"))
                    .child(div().flex_1())
                    .child(self.new_design_button(cx)),
            )
        } else {
            page
        };
        page.when(!own.is_empty(), |d| {
            d.when(!desk(), |d| d.child(headline("My designs")))
                .child(tiles(own, cx))
        })
        .child(headline("Templates").pt(px(tight(8.0))))
        .when(self.config.help, |d| {
            d.child(about(
                "These stay as they are. If you edit one, it becomes a design of your own.",
            ))
        })
        .child(tiles(built_in, cx))
    }

    /// The own callsigns, to see the designs with each of them.
    fn shown_as(&self, cx: &mut Context<Self>) -> Option<Div> {
        let shown = self.shown_own().id;
        self.has_several_callsigns().then(|| {
            let calls = self.own_callsigns().into_iter().map(|own| {
                let id = own.id.clone();
                let name = SharedString::from(format!("shown as {id}"));
                chip(name, raw(&own.call().to_uppercase()), own.id == shown)
                    .on_click(Self::act(cx, move |s| s.cards.shown_as = Some(id.clone())))
            });
            let calls: Vec<_> = calls.collect();
            row()
                .items_center()
                .gap(px(tight(10.0)))
                .child(dim("Preview as").flex_none())
                .child(wrap(calls).flex_1())
        })
    }

    fn design_picture(&self, design: &Arc<Design>, width: f32, on: bool) -> Div {
        div()
            .flex_none()
            .p(px(1.0))
            .border_2()
            .border_color(rgb(if on { hue().selected } else { hue().line }))
            .child(self.card_in(design, width - 6.0, &crate::cards::example()))
    }

    /// Something that a new design can begin with.
    fn start_tile(
        &self,
        design: &Arc<Design>,
        name: Option<String>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = match &name {
            Some(name) => name.clone(),
            None => "Almost empty".into(),
        };
        div().child(
            column()
                .id(SharedString::from(format!("begin with {label}")))
                .w(px(width))
                .flex_none()
                .gap(px(tight(6.0)))
                .cursor_pointer()
                .child(self.design_picture(design, width, false))
                .child(bold(label).truncate())
                .on_click(Self::act(cx, move |s| s.start_design(name.as_deref()))),
        )
    }

    /// A design with everything that can be done with it. A press on the picture opens the editor.
    fn design_tile(&self, design: &Arc<Design>, width: f32, cx: &mut Context<Self>) -> Div {
        let name = design.name.clone();
        let shown = design_name(design);
        let edit_label = if design.is_built_in() {
            "Edit a copy"
        } else {
            "Edit"
        };
        let used = self.card_design().name == name;
        let id = |what: &str| SharedString::from(format!("{what} {name}"));
        let deed = |what: &'static str, picture: &'static str, label: &'static str| {
            chip(id(what), "", false)
                .gap(px(tight(6.0)))
                .child(icon(picture, wide(16.0), hue().text))
                .child(label)
        };
        let (open, edit, copy) = (name.clone(), name.clone(), name.clone());
        let mut deeds = vec![
            deed("edit", "edit", edit_label).on_click(Self::act(cx, move |s| s.edit_design(&edit))),
        ];
        if !design.is_built_in() {
            let gone = design.clone();
            deeds.push(
                deed("copy", "copy", "Copy").on_click(Self::act(cx, move |s| s.copy_card(&copy))),
            );
            deeds.push(
                deed("delete", "trash", "Delete")
                    .on_click(Self::act(cx, move |s| s.ask_delete(&gone))),
            );
        }
        if !used {
            let name = name.clone();
            deeds.push(
                chip(id("use"), "Use", false)
                    .named("Use for my cards")
                    .on_click(Self::act(cx, move |s| s.choose_card(&name))),
            );
        }
        let actions = wrap(deeds).flex_none();
        let inline = desk() && design.is_built_in() && width >= wide(380.0);
        let mut footer = row()
            .gap(px(tight(8.0)))
            .child(bold(shown.clone()).flex_1().min_w_0().truncate())
            .when(used, |d| {
                d.child(
                    row()
                        .flex_none()
                        .gap(px(4.0))
                        .py(px(4.0))
                        .px(px(8.0))
                        .rounded(px(8.0))
                        .bg(rgb(hue().selected))
                        .text_color(rgb(hue().selected_text))
                        .text_size(px(small()))
                        .child(icon("check", wide(16.0), hue().selected_text))
                        .child("Active"),
                )
            });
        let below = if inline {
            footer = footer.child(actions);
            None
        } else {
            Some(actions)
        };
        column()
            .w(px(width))
            .flex_none()
            .bg(rgb(hue().panel))
            .rounded(px(tight(12.0)))
            .overflow_hidden()
            .child(
                div()
                    .id(id("open"))
                    .named(shown)
                    .cursor_pointer()
                    .child(self.design_picture(design, width, used))
                    .on_click(Self::act(cx, move |s| s.edit_design(&open))),
            )
            .child(
                column()
                    .p(px(tight(10.0)))
                    .gap(px(tight(8.0)))
                    .child(footer)
                    .children(below),
            )
    }
}
