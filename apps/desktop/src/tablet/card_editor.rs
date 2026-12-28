// SPDX-License-Identifier: MPL-2.0

//! The window in which people make a QSL card their own: designs, the card, and what is selected on it. What happens
//! to the design is in `cards.rs`.

use gpui::{AnyElement, Bounds, Context, Div, MouseButton, MouseDownEvent, canvas, div, px, rgb};

use super::*;
use crate::card::{Align, Art, Design, FONTS, Kind, Part, Ramp, Shelf, Text};
use crate::cards::{COLOR, DESIGN, NAME, OWN, WORDS, paints, part_name};
use crate::records::FileWish;

/// Colors to begin with, beside those that are on the card already.
const COLORS: [(u32, &str); 14] = [
    (0xffffff, "White"),
    (0xefe4cb, "Cream"),
    (0xb9b6aa, "Light gray"),
    (0x6d6a66, "Dark gray"),
    (0x26211c, "Dark brown"),
    (0x000000, "Black"),
    (0xc2301f, "Red"),
    (0xff7a1a, "Orange"),
    (0xe8b02e, "Yellow"),
    (0x4f7d3a, "Dark green"),
    (0x2c7a78, "Turquoise"),
    (0x2f6db5, "Blue"),
    (0x1f3352, "Dark blue"),
    (0x7a3b69, "Purple"),
];
const LIST: f32 = 210.0;
const SIDE: f32 = 372.0;

/// Where the parts of the window are.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    /// Designs, card and settings beside each other.
    Wide,
    /// The card and one page beside it.
    Flat,
    /// The card above one page.
    Upright,
}

impl Station {
    fn card_layout(&self) -> Shown {
        match self.window {
            (width, height) if width < height * 0.95 => Shown::Upright,
            (width, _) if width < 1000.0 => Shown::Flat,
            _ => Shown::Wide,
        }
    }

    pub fn card_editor_window(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // It is read and not watched, and there is room.
        let _room = roomy();
        let design = self.edited_design();
        let shown = self.card_layout();
        // The other designs are on the screen for QSL cards, one press on Done away.
        let is_card = design.shelf == Shelf::Cards;
        let shape = design.size.0 / design.size.1;
        let (back, again) = self.card_steps();
        let faint = |button: Stateful<Div>, on: bool| button.when(!on, |d| d.opacity(0.4));
        let head = row()
            .flex_none()
            .h(px(head_height()))
            .px(px(tight(14.0)))
            .gap(px(tight(8.0)))
            .whitespace_nowrap()
            .children((shown == Shown::Wide).then(|| {
                bold(match design.shelf {
                    Shelf::Cards => "Card editor",
                    Shelf::Pictures => "Template editor",
                })
                .text_size(px(letters(26.0)))
                .line_height(px(wide(32.0)))
                .text_color(rgb(hue().text_strong))
            }))
            .children(match design.shelf {
                Shelf::Cards => self.info("Card editor", cx),
                Shelf::Pictures => self.info("Template editor", cx),
            })
            .child(div().flex_1())
            .child(faint(
                pictured("undo", "prev", "Undo", false)
                    .on_click(Self::act(cx, |s| s.step_design(true))),
                back,
            ))
            .child(faint(
                pill("redo", "Redo", false).on_click(Self::act(cx, |s| s.step_design(false))),
                again,
            ))
            .child(pill("done", "Done", MAIN).on_click(Self::act(cx, Self::close_card_editor)));
        let (width, height) = self.window;
        let gap = tight(14.0);
        // Below the card is one line of text.
        let room = height - head_height() - gap - 30.0;
        let (wide_card, high) = match shown {
            Shown::Wide if is_card => (width - wide(SIDE) - 3.0 * gap, room),
            Shown::Wide => (width - wide(LIST) - wide(SIDE) - 4.0 * gap, room),
            Shown::Flat => ((width * 0.55).min(room * shape), room),
            Shown::Upright => (width - 2.0 * gap, height * 0.42),
        };
        let wide_card = wide_card.min(high * shape).max(120.0).floor();
        let picture = self.card_canvas(&design, wide_card, cx);
        let content = match shown {
            Shown::Wide => {
                let settings = self.card_settings(&design, wide(SIDE), cx);
                row()
                    .items_stretch()
                    .children((!is_card).then(|| self.design_list(&design, wide(LIST), cx)))
                    .child(column().flex_1().min_w_0().items_center().child(picture))
                    .child(settings.w(px(wide(SIDE))))
            }
            Shown::Flat | Shown::Upright => {
                let upright = shown == Shown::Upright;
                let pages = (!is_card).then(|| {
                    Self::segments(
                        "editor pages",
                        [(0, "Picture"), (1, "Templates")],
                        Some(self.cards.page),
                        cx,
                        |s, page| s.cards.page = page,
                    )
                });
                let side = match upright {
                    true => width - 2.0 * gap,
                    false => width - wide_card - 3.0 * gap,
                };
                let page = match self.cards.page {
                    _ if is_card => self.card_settings(&design, side, cx),
                    0 => self.card_settings(&design, side, cx),
                    _ => self.design_list(&design, side, cx).flex_1(),
                };
                let page = column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .gap(px(tight(8.0)))
                    .children(pages)
                    .child(page);
                match upright {
                    true => column().child(picture).child(page),
                    false => row().items_stretch().child(picture).child(page),
                }
            }
        };
        let content = content
            .flex_1()
            .min_h_0()
            .px(px(gap))
            .pb(px(gap))
            .gap(px(gap));
        // A phone on its side has its camera there.
        let edges = self.tablet.edges;
        let beside = |d: Div| d.ml(edges.left).mr(edges.right).into_any_element();
        let message = match phone() {
            true => self.message(cx).map(IntoElement::into_any_element),
            false => self.toast(cx),
        };
        [beside(head), beside(content)]
            .into_iter()
            .chain(message)
            .collect()
    }

    /// The card with what is selected on it.
    fn card_canvas(
        &mut self,
        design: &std::sync::Arc<Design>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let (picture, _) = self.card_with(design, width, self.editor_facts());
        let area = self.cards.area.clone();
        let scale = width / design.size.0;
        let press = cx.listener(|this, event: &MouseDownEvent, _, cx| {
            this.press_card(event.position);
            cx.notify();
        });
        let mark = hue().selected;
        let marked = self.selected_area().map(|(x, y, w, h)| {
            let handle = px(if touch() { 18.0 } else { 11.0 });
            div()
                .absolute()
                .left(px(x * scale - 3.0))
                .top(px(y * scale - 3.0))
                .w(px(w * scale + 6.0))
                .h(px(h * scale + 6.0))
                .border_1()
                .border_color(rgb(0xffffff))
                .child(div().size_full().border_1().border_color(rgb(0x111111)))
                .child(
                    div()
                        .absolute()
                        .right(-handle / 2.0)
                        .bottom(-handle / 2.0)
                        .size(handle)
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(rgb(0x111111))
                        .bg(rgb(mark)),
                )
        });
        let (across, down) = self.cards.guides;
        let guide = || div().absolute().bg(rgb(0xe4351b));
        let height = width * design.size.1 / design.size.0;
        column()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .id("card canvas")
                    .relative()
                    .flex_none()
                    .w(px(width))
                    .h(px(height.round()))
                    .child(picture)
                    .child(
                        canvas(
                            move |bounds: Bounds<Pixels>, _, _| area.set(bounds),
                            |_, (), _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .children(
                        across.map(|x| guide().left(px(x * scale)).top_0().w(px(1.0)).h_full()),
                    )
                    .children(down.map(|y| guide().top(px(y * scale)).left_0().h(px(1.0)).w_full()))
                    .children(marked)
                    .on_mouse_down(MouseButton::Left, press)
                    .child(Self::finger(cx, Self::press_card)),
            )
            .child(
                dim(match self.cards.selected {
                    _ if touch() && design.shelf == Shelf::Pictures => {
                        "Touch something on the picture to move or change it."
                    }
                    _ if touch() => "Touch something on the card to move or change it.",
                    Some(_) => "Drag to move, pull the corner to change the size.",
                    None if design.shelf == Shelf::Pictures => {
                        "Click something on the picture to move or change it."
                    }
                    None => "Click something on the card to move or change it.",
                })
                .truncate()
                .text_size(px(small())),
            )
    }

    /// The names of all designs, and the way to the editor.
    pub(super) fn design_chips(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.card_design();
        let names = Self::entries(DESIGN).into_iter().map(|name| {
            chip(name, name, name == chosen.name)
                .on_click(Self::act(cx, move |s| s.choose_card(name)))
        });
        let names: Vec<_> = names.collect();
        let edit = chip("edit card", "", false)
            .gap(px(tight(7.0)))
            .child(icon("edit", wide(17.0), hue().text))
            .child("Edit card")
            .on_click(Self::act(cx, Self::open_card_editor));
        wrap(names.into_iter().chain([edit]))
    }

    /// Every template as a small picture. A click uses it.
    pub(super) fn design_list(
        &self,
        chosen: &std::sync::Arc<Design>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let count = ((width / 170.0) as usize).max(1);
        let inner = width - 24.0;
        let small_card = ((inner - 10.0 * (count - 1) as f32) / count as f32 - 6.0).floor();
        let facts = self.editor_facts();
        // The own ones first, because a new one has to be seen.
        let mut designs = self.cards.shelf.designs();
        designs.sort_by_key(|d| d.is_built_in());
        let cards = designs.into_iter().map(|design| {
            let on = design.name == chosen.name;
            let name = design.name.clone();
            column()
                .id(SharedString::from(format!("design {name}")))
                .flex_none()
                .gap(px(3.0))
                .pb(px(6.0))
                .cursor_pointer()
                .child(
                    div()
                        .p(px(1.0))
                        .border_2()
                        .border_color(rgb(if on { hue().selected } else { hue().panel }))
                        .child(self.card_with(&design, small_card, facts.clone()).0),
                )
                .child(
                    div()
                        .w(px(small_card + 6.0))
                        .truncate()
                        .text_center()
                        .text_size(px(small()))
                        .when(on, |d| {
                            d.font_weight(BOLD).text_color(rgb(hue().text_strong))
                        })
                        .child(name.clone()),
                )
                .on_click(Self::act(cx, move |s| s.choose_card(&name)))
        });
        let cards: Vec<_> = cards.collect();
        let own = !chosen.is_built_in();
        let deeds = column()
            .flex_none()
            .gap(px(tight(7.0)))
            .children(own.then(|| self.named_field("Name", NAME, "", cx)))
            .child(
                wrap([chip("copy design", "Make a copy", false)
                    .on_click(Self::act(cx, Self::copy_design))])
                .children(own.then(|| {
                    chip("delete design", "Delete", false)
                        .on_click(Self::act(cx, Self::ask_delete_design))
                }))
                .child(
                    chip("design folder", "Open folder", false)
                        .on_click(Self::act(cx, |s| s.cards.open_folder = true)),
                )
                .child(
                    chip("load design", "Load a file", false)
                        .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::Template))),
                )
                .child(
                    chip("save design", "Save as a file", false).on_click(Self::act(cx, |s| {
                        s.file_wish = Some(FileWish::SaveTemplate)
                    })),
                ),
            );
        let list = self.scrolls(
            "designs",
            div()
                .id("designs")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    row()
                        .flex_wrap()
                        .items_start()
                        .gap(px(10.0))
                        .children(cards),
                ),
            cx,
        );
        card()
            .flex_none()
            .min_h_0()
            .w(px(width))
            .p(px(10.0))
            .gap(px(tight(8.0)))
            .child(
                self.label("Templates", crate::sstv_templates::TEMPLATE, cx)
                    .flex_none(),
            )
            .child(column().flex_1().min_h_0().child(list))
            .child(deeds)
    }

    /// What can be changed about the selected part, or about the whole card.
    fn card_settings(&self, design: &Design, width: f32, cx: &mut Context<Self>) -> Div {
        let part = self.cards.selected.and_then(|i| design.parts.get(i));
        let content = match part {
            Some(part) => self.part_settings(design, part, cx),
            None => self.whole_card(design, cx),
        };
        let content = self.scrolls(
            "card settings",
            div()
                .id("card settings")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    column()
                        .gap(px(tight(10.0)))
                        .pb(px(10.0))
                        // The bar for scrolling is there.
                        .pr(px(10.0))
                        .children(content),
                ),
            cx,
        );
        card()
            .flex_1()
            .flex_basis(px(0.0))
            .min_h_0()
            .max_w(px(width))
            .when(self.card_layout() == Shown::Wide, |d| d.flex_none())
            .child(column().flex_1().min_h_0().child(content))
    }

    fn whole_card(&self, design: &Design, cx: &mut Context<Self>) -> Vec<Div> {
        let mut add = |name: &'static str, run: fn(&mut Self)| {
            chip(name, name, false).on_click(Self::act(cx, run))
        };
        let picture = |s: &mut Self| {
            s.cards.picture_for = None;
            s.file_wish = Some(FileWish::CardPicture);
        };
        let is_card = design.shelf == Shelf::Cards;
        // A frame with the same distance to every edge.
        let mut new = vec![
            add("Text", |s| s.add_text("Text")),
            add("Picture", picture),
            add("Line", |s| s.add_shape(None, (600.0, 4.0))),
            add("Area", |s| s.add_shape(None, (500.0, 200.0))),
            add("Frame", |s| {
                let (wide, high) = s.edited_design().size;
                s.add_shape(Some(5.0), (wide - 80.0, high - 80.0));
            }),
            add("Circle", Self::add_circle),
        ];
        if is_card {
            new.extend([
                add("World map", |s| s.add_art(Art::Map)),
                add("Morse code", |s| s.add_art(Art::Morse)),
                add("Earth", |s| s.add_art(Art::Earth)),
            ]);
        } else {
            new.extend([
                add("Received picture", Self::add_received),
                add("Scale of grays", Self::add_grays),
            ]);
        }
        let own = OWN.map(|(name, _, example)| self.named_field(name, name, example, cx));
        let parts = design.parts.iter().enumerate().rev().map(|(i, part)| {
            row()
                .id(("part", i))
                .flex_none()
                .h(px(tap(26.0)))
                .px(px(6.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(hue().header)))
                .child(div().flex_1().min_w_0().truncate().child(part_name(part)))
                .on_click(Self::act(cx, move |s| s.select_part(Some(i))))
        });
        let parts: Vec<_> = parts.collect();
        let mut all: Vec<Div> = Vec::new();
        if !is_card {
            all.extend(self.template_preview(cx).into_iter().flatten());
        } else if design.is_built_in() {
            all.extend([
                headline(design.name.clone()),
                dim("Comes with the app. Your first change makes a design of your own from it."),
            ]);
        } else {
            all.push(div().child(self.named_field("Name of the design", NAME, "", cx)));
        }
        all.extend([
            self.label("Add", "Card parts", cx),
            wrap(new),
            match is_card {
                true => self.label("Add from the contact", "Card fields", cx),
                false => self.label("Add from the contact", "Template fields", cx),
            },
            self.field_chips(cx),
            self.label("Background", COLOR, cx),
            self.color_choice(design, cx),
            self.ramp_choice(design.ramp, cx),
        ]);
        if is_card && self.has_several_callsigns() {
            all.extend([
                self.label("About you", "Card about you", cx),
                dim(
                    "Your place, power and antenna are filled in for the callsign of each contact.",
                ),
                wrap([
                    chip("my callsigns", "My callsigns", false).on_click(Self::act(cx, |s| {
                        s.close_card_editor();
                        s.open_settings("Station");
                    })),
                ]),
            ]);
        } else if is_card {
            all.extend([
                self.label("About you", "Card about you", cx),
                column().gap(px(tight(7.0))).children(own),
            ]);
        }
        all.extend([
            match is_card {
                true => self.label("On this card", "Card list", cx),
                false => self.label("On this picture", "Card list", cx),
            },
            column().children(parts),
        ]);
        all
    }

    /// Whether a surface goes over into a second color, and in which direction.
    fn ramp_choice(&self, ramp: Option<Ramp>, cx: &mut Context<Self>) -> Div {
        let ways = [
            ("one color", "One color", None),
            ("down", "Changes downwards", Some(false)),
            ("across", "Changes sideways", Some(true)),
        ];
        let now = ramp.map(|r| r.across);
        wrap(ways.map(|(id, name, way)| {
            chip(id, name, now == way).on_click(Self::act(cx, move |s| {
                s.change_ramp(|ramp, color| {
                    let to = ramp.map_or(color >> 1 & 0x7f7f7f, |r| r.to);
                    *ramp = way.map(|across| Ramp { to, across });
                })
            }))
        }))
    }

    fn field_chips(&self, cx: &mut Context<Self>) -> Div {
        wrap(self.cards.shelf.fields().iter().map(|&(field, name)| {
            chip(field, name, false)
                .h(px(tight(34.0)))
                .px(px(tight(10.0)))
                .on_click(Self::act(cx, move |s| s.insert_field(field)))
        }))
    }

    /// Minus, the value, plus.
    fn stepper(
        &self,
        name: &'static str,
        value: String,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, bool) + Copy + 'static,
    ) -> Div {
        let mut step = |id: String, sign: &'static str, more: bool| {
            let words = if more { "more" } else { "less" };
            chip(SharedString::from(id), sign, false)
                .named(format!("{name}, {words}"))
                .w(px(tight(44.0)))
                .on_click(Self::act(cx, move |s| run(s, more)))
        };
        row()
            .flex_none()
            .gap(px(tight(7.0)))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(step(format!("{name} less"), "\u{2212}", false))
            .child(
                div()
                    .w(px(wide(48.0)))
                    .text_center()
                    .text_color(rgb(hue().text_strong))
                    .child(value),
            )
            .child(step(format!("{name} more"), "+", true))
    }

    fn part_settings(&self, design: &Design, part: &Part, cx: &mut Context<Self>) -> Vec<Div> {
        let mut all = vec![
            row()
                .gap(px(8.0))
                .child(headline(part_name(part)).flex_1().min_w_0().truncate())
                .child(
                    chip("unselect", "Close", false)
                        .on_click(Self::act(cx, |s| s.select_part(None))),
                ),
        ];
        match &part.kind {
            Kind::Text(text) => all.extend(self.text_settings(text, cx)),
            Kind::Box(shape) => {
                let shape = shape.clone();
                all.push(wrap([
                    chip("fade", "Fades out", shape.fade)
                        .on_click(Self::act(cx, |s| s.change_shape(|b| b.fade = !b.fade))),
                    chip("only frame", "Only a frame", shape.line.is_some()).on_click(Self::act(
                        cx,
                        |s| {
                            s.change_shape(|b| {
                                b.line = if b.line.is_some() { None } else { Some(5.0) }
                            })
                        },
                    )),
                    chip("round", "Round", shape.round)
                        .on_click(Self::act(cx, |s| s.change_shape(|b| b.round = !b.round))),
                ]));
                if shape.line.is_none() && !shape.fade {
                    all.push(self.ramp_choice(shape.ramp, cx));
                }
                if let Some(line) = shape.line {
                    all.push(
                        self.stepper("Thickness", format!("{line:.0}"), cx, |s, more| {
                            let by = if more { 1.0 } else { -1.0 };
                            s.change_shape(|b| b.line = b.line.map(|l| (l + by).clamp(1.0, 60.0)));
                        }),
                    );
                }
                let percent = format!("{:.0} %", shape.opacity * 100.0);
                all.push(self.stepper("Opacity", percent, cx, |s, more| {
                    let by = if more { 0.1 } else { -0.1 };
                    s.change_shape(|b| b.opacity = (b.opacity + by).clamp(0.1, 1.0));
                }));
            }
            Kind::Picture(_) => {
                all.push(wrap([pictured(
                    "other picture",
                    "folder",
                    "Choose a picture",
                    MAIN,
                )
                .on_click(Self::act(cx, |s| {
                    s.cards.picture_for = s.cards.selected;
                    s.file_wish = Some(FileWish::CardPicture);
                }))]));
                all.push(dim(
                    "JPEG or PNG. The picture fills its place; what does not fit is cut off.",
                ));
            }
            Kind::Received => all.push(dim(
                "The picture that was received last stands here, or the saved one that is open. Without one this place stays empty.",
            )),
            Kind::Art(..) => {}
        }
        if !paints(design, self.cards.selected).is_empty() {
            all.push(self.label("Color", COLOR, cx));
            all.push(self.color_choice(design, cx));
        }
        if !part.is_text() {
            let size = format!("{:.0}", part.size.0);
            all.push(self.stepper("Size", size, cx, |s, more| {
                s.scale_part(if more { 1.05 } else { 1.0 / 1.05 })
            }));
        }
        all.push(
            self.stepper("Turned", format!("{:.0}°", part.turn), cx, |s, more| {
                s.turn_part(if more { 2.0 } else { -2.0 });
            }),
        );
        all.push(self.label("Order", "Card order", cx));
        all.push(wrap([
            chip("to front", "To the front", false).on_click(Self::act(cx, |s| s.order_part(true))),
            chip("to back", "To the back", false).on_click(Self::act(cx, |s| s.order_part(false))),
            chip("copy part", "Copy", false).on_click(Self::act(cx, Self::copy_part)),
            chip("delete part", "Delete", false).on_click(Self::act(cx, Self::delete_part)),
        ]));
        if part.is_text() {
            all.push(match design.shelf {
                Shelf::Cards => self.label("Insert from the contact", "Card fields", cx),
                Shelf::Pictures => self.label("Insert from the contact", "Template fields", cx),
            });
            all.push(self.field_chips(cx));
        }
        all
    }

    fn text_settings(&self, text: &Text, cx: &mut Context<Self>) -> Vec<Div> {
        let has = FONTS.iter().find(|f| f.0 == text.font);
        let (can_bold, can_italic) = has.map_or((true, true), |f| (f.1, f.2));
        let fonts = FONTS.map(|(font, bold, italic)| {
            chip(font, font.trim_end_matches(" TT"), text.font == font)
                .font_family(font)
                .font_weight(gpui::FontWeight::NORMAL)
                .on_click(Self::act(cx, move |s| {
                    s.change_text("font", |t| {
                        t.font = font.into();
                        t.weight = if bold { t.weight } else { 400 };
                        t.italic &= italic;
                    })
                }))
        });
        let mut styles = Vec::new();
        if can_bold {
            let on = text.weight >= 600;
            styles.push(chip("bold", "Bold", on).on_click(Self::act(cx, move |s| {
                s.change_text("weight", |t| t.weight = if on { 400 } else { 700 })
            })));
        }
        if can_italic {
            styles.push(
                chip("italic", "Italic", text.italic).on_click(Self::act(cx, |s| {
                    s.change_text("italic", |t| t.italic = !t.italic)
                })),
            );
        }
        let shadow = text.outline.is_some();
        styles.push(
            chip("shadow", "Shadow", shadow).on_click(Self::act(cx, move |s| {
                s.change_text("shadow", |t| {
                    t.outline = if shadow { None } else { Some(0x161616) }
                });
                s.choose_paint(0);
            })),
        );
        let edge = text.edge.is_some();
        styles.push(
            chip("outline", "Outline", edge).on_click(Self::act(cx, move |s| {
                s.change_text("outline", |t| {
                    t.edge = if edge { None } else { Some(0x161616) }
                });
                s.choose_paint(0);
            })),
        );
        let sides = Self::segments(
            "sides",
            [
                (Align::Left, "Left"),
                (Align::Center, "Middle"),
                (Align::Right, "Right"),
            ],
            Some(text.align),
            cx,
            |s, align| s.align_part(align),
        );
        let widest = text.fit.map_or("Any".into(), |f| format!("{f:.0}"));
        vec![
            div().child(self.named_field("Text", WORDS, "Type here", cx)),
            self.label("Font", "Card font", cx),
            wrap(fonts),
            self.stepper("Size", format!("{:.0}", text.size), cx, |s, more| {
                s.scale_part(if more { 1.05 } else { 1.0 / 1.05 })
            }),
            wrap(styles),
            div().child(sides),
            self.stepper(
                "Letter spacing",
                format!("{:.0}", text.spacing),
                cx,
                |s, more| {
                    let by = if more { 1.0 } else { -1.0 };
                    s.change_text("spacing", |t| {
                        t.spacing = (t.spacing + by).clamp(-20.0, 60.0)
                    });
                },
            ),
            self.stepper("Widest", widest, cx, |s, more| {
                let whole = s.edited_design().size.0;
                s.change_text("widest", |t| {
                    t.fit = match (t.fit, more) {
                        (None, true) => None,
                        (None, false) => Some(whole - 40.0),
                        // Wider than the card is no limit.
                        (Some(f), true) if f + 40.0 >= whole => None,
                        (Some(f), true) => Some(f + 40.0),
                        (Some(f), false) => Some((f - 40.0).max(60.0)),
                    }
                });
            }),
        ]
    }

    /// Which color, some to choose from, and a field for any other.
    fn color_choice(&self, design: &Design, cx: &mut Context<Self>) -> Div {
        let paints = paints(design, self.cards.selected);
        let chosen = self.cards.paint.min(paints.len().saturating_sub(1));
        let now = paints.get(chosen).map(|p| p.1);
        let names = (paints.len() > 1).then(|| {
            wrap(paints.iter().enumerate().map(|(i, (name, ..))| {
                chip(("paint", i), *name, i == chosen)
                    .on_click(Self::act(cx, move |s| s.choose_paint(i)))
            }))
        });
        let mut colors = vec![design.background];
        for part in &design.parts {
            match &part.kind {
                Kind::Text(t) => colors.push(t.color),
                Kind::Box(b) => colors.push(b.color),
                Kind::Art(_, own) => colors.extend(own),
                Kind::Picture(_) | Kind::Received => {}
            }
        }
        colors.extend(COLORS.map(|c| c.0));
        let mut seen = std::collections::HashSet::new();
        colors.retain(|c| seen.insert(*c));
        colors.truncate(28);
        let size = px(if touch() { 38.0 } else { 26.0 });
        let swatches = colors.into_iter().map(|color| {
            let on = now == Some(color);
            let known = COLORS.iter().find(|c| c.0 == color);
            div()
                .id(("color", color as usize))
                .named(known.map_or(format!("Color #{color:06x}"), |c| c.1.into()))
                .pressed(on)
                .flex_none()
                .size(size)
                .p(px(2.0))
                .rounded(px(7.0))
                .border_2()
                .border_color(rgb(if on { hue().selected } else { hue().panel }))
                .cursor_pointer()
                .child(
                    div()
                        .size_full()
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(rgb(hue().input_line))
                        .bg(rgb(color)),
                )
                .on_click(Self::act(cx, move |s| s.choose_color(color)))
        });
        let swatches: Vec<_> = swatches.collect();
        column()
            .gap(px(tight(8.0)))
            .children(names)
            .child(row().flex_wrap().gap(px(4.0)).children(swatches))
            .child(self.named_field("Any color", COLOR, "#c2301f", cx))
    }
}
