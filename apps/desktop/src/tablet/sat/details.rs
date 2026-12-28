// SPDX-License-Identifier: MPL-2.0

//! The table of satellites, and beside, below or behind it what is known of the chosen one.

use std::ops::Range;
use std::rc::Rc;

use gpui::{Context, Div, div, px, rgb, uniform_list};

use super::*;
use crate::catalog::Only;
use crate::orbit::SATELLITES;
use crate::reader::Rows;
use crate::sat::lists::{self, CALLED, Column, NUMBER, Row, Scope, age_words};

/// Narrower than this there is one thing at a time, and from the second one on they stand side by side.
const NARROW: f32 = 640.0;
const BESIDE: f32 = 920.0;
/// Width of the chosen satellite beside the table.
const CHOSEN: f32 = 400.0;
/// Room for the star, and for the name at least.
const STAR: f32 = 34.0;
const NAMED: f32 = 128.0;

/// The columns, those that say most first, and how wide they are.
const WIDTHS: [(Column, f32); 7] = [
    (Column::Number, 62.0),
    (Column::Frequencies, 148.0),
    (Column::Age, 88.0),
    (Column::State, 124.0),
    (Column::Source, 92.0),
    (Column::Groups, 120.0),
    (Column::Links, 48.0),
];

/// Chips in one line, which can be moved if there are too many.
pub(super) fn strip(
    id: &'static str,
    chips: impl IntoIterator<Item = Stateful<Div>>,
) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .gap(px(tight(7.0)))
        .overflow_x_scroll()
        .children(chips)
}

/// The columns that fit, in their usual order.
fn fitting(width: f32) -> Vec<(Column, f32)> {
    let mut room = width - STAR - NAMED;
    let mut shown: Vec<(Column, f32)> = Vec::new();
    for (column, wide) in WIDTHS.map(|(c, w)| (c, wide(w))) {
        if wide + 8.0 <= room {
            room -= wide + 8.0;
            shown.push((column, wide));
        }
    }
    let place = |c: Column| Column::ALL.iter().position(|o| *o == c);
    shown.sort_by_key(|(c, _)| place(*c));
    shown
}

impl Station {
    /// The width that this view has.
    fn data_width(&self) -> f32 {
        let window = self.window.0;
        match () {
            _ if self.phone.on => window - 20.0,
            _ if desk() => window - RAIL - 350.0,
            _ if self.is_upright() => window - RAIL - 24.0,
            _ => window - RAIL - 384.0,
        }
    }

    pub(super) fn sat_details(&mut self, cx: &mut Context<Self>) -> Div {
        let width = self.data_width();
        if width < NARROW {
            return match self.sat.lists.open {
                true => column()
                    .child(
                        row().flex_none().child(
                            chip("to the table", "All satellites and groups", false)
                                .on_click(Self::act(cx, |s| s.sat.lists.open = false)),
                        ),
                    )
                    .child(self.chosen_data(cx).flex_1()),
                false => column().child(self.data_table(width, cx).flex_1()),
            };
        }
        if width < BESIDE {
            return column()
                .child(
                    self.data_table(width, cx)
                        .flex_grow(1.0)
                        .flex_basis(px(0.0)),
                )
                .child(self.chosen_data(cx).flex_grow(1.1).flex_basis(px(0.0)));
        }
        let table = self.data_table(width - CHOSEN - 8.0, cx);
        div()
            .flex()
            .child(table.flex_1().min_w_0())
            .child(self.chosen_data(cx).flex_none().w(px(CHOSEN)))
    }

    /// What is above the table, and the table.
    fn data_table(&self, width: f32, cx: &mut Context<Self>) -> Div {
        // The card has an edge.
        let width = width - 2.0 * tight(14.0);
        let narrow = width < 480.0;
        let rows = self.shown_rows();
        card()
            .min_h_0()
            .gap(px(tight(7.0)))
            .child(self.data_scopes(cx))
            .child(
                self.named_field("Name or number", lists::FIND, "Such as AO-91", cx)
                    .min_h(px(tight(50.0))),
            )
            .child(self.data_filters(cx))
            .child(self.data_deeds(cx))
            .children(self.sat.lists.by_hand.then(|| self.by_hand_form(cx)))
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(8.0)))
                    .child(
                        dim(self.data_note(rows.len()))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(small())),
                    )
                    .children(self.info("Satellite table", cx)),
            )
            .child(match narrow {
                true => self.sort_chips(cx).into_any_element(),
                false => self.data_head(width, cx).into_any_element(),
            })
            .child(self.data_lines(rows, width, narrow, cx))
    }

    fn data_note(&self, found: usize) -> String {
        match found {
            _ if self.catalog.is_loading() => "Loading all satellites".into(),
            0 if self.sat.lists.scope != Scope::All && self.text(lists::FIND).trim().is_empty() => {
                "There is no satellite here yet".into()
            }
            _ if self.sat.lists.scope == Scope::All => self.catalog_note(found),
            0 => "No satellite fits.".into(),
            1 => "1 satellite".into(),
            n => format!("{n} satellites"),
        }
    }

    /// Favorites, all satellites, and the groups.
    fn data_scopes(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let now = &self.sat.lists.scope;
        let choice = |id: gpui::ElementId,
                      name: gpui::SharedString,
                      scope: Scope,
                      cx: &mut Context<Self>| {
            let on = *now == scope;
            chip(id, name, on).on_click(Self::act(cx, move |s| s.sat.lists.scope = scope.clone()))
        };
        let mut chips = vec![
            choice("favorites".into(), "Favorites".into(), Scope::Favorites, cx),
            choice("all".into(), "All satellites".into(), Scope::All, cx),
        ];
        for (i, group) in self.sat.lists.groups.iter().enumerate() {
            let scope = Scope::Group(group.id.clone());
            chips.push(choice(("group", i).into(), raw(group.name), scope, cx));
        }
        strip("scopes", chips)
    }

    fn data_filters(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let all = [
            (Only::All, "All"),
            (Only::Working, "Working, amateur"),
            (Only::Talk, "RX+TX"),
            (Only::Pictures, "SSTV"),
            (Only::Weather, "Weather"),
            (Only::Fixed, "Fixed"),
        ];
        let parts = Self::segments(
            "only these",
            all,
            Some(self.sat.lists.only),
            cx,
            |s, only| s.sat.lists.only = only,
        );
        row()
            .id("filters")
            .flex_none()
            .overflow_x_scroll()
            .child(parts.flex_grow(1.0))
    }

    /// What can be done with many satellites at once.
    fn data_deeds(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let undo = self.sat.lists.can_undo().map(|what| {
            chip("undo", format!("Undo: {what}"), false)
                .on_click(Self::act(cx, Self::undo_satellites))
        });
        let deeds = [
            chip("by hand", "+ Add by hand", false).on_click(Self::act(cx, |s| {
                match s.sat.lists.by_hand {
                    true => s.sat.lists.by_hand = false,
                    false => s.begin_by_hand(),
                }
            })),
            chip("working", "All working amateur satellites", false)
                .on_click(Self::act(cx, Self::star_working)),
            chip("star all", "Star all", false).on_click(Self::act(cx, |s| s.star_rows(true))),
            chip("star none", "Star none", false).on_click(Self::act(cx, |s| s.star_rows(false))),
        ];
        strip("deeds", undo.into_iter().chain(deeds))
    }

    /// A satellite that the database lacks.
    fn by_hand_form(&self, cx: &mut Context<Self>) -> Div {
        let number = self.named_field("Catalog number", NUMBER, "Such as 25544", cx);
        let name = self.named_field("Name", CALLED, "Such as ISS", cx);
        let add = |s: &mut Self| {
            let done = s.add_typed_satellite();
            s.tell_wrong(done);
        };
        column()
            .flex_none()
            .gap(px(tight(7.0)))
            .child(
                row()
                    .gap(px(tight(7.0)))
                    .child(number.flex_1().min_w_0())
                    .child(name.flex_1().min_w_0()),
            )
            .child(
                row()
                    .gap(px(tight(7.0)))
                    .child(chip("add by hand", "Add", MAIN).on_click(Self::act(cx, add)))
                    .child(
                        chip("not by hand", "Cancel", false)
                            .on_click(Self::act(cx, |s| s.sat.lists.by_hand = false)),
                    ),
            )
    }

    /// The name of a column with the direction, if the table is sorted by it.
    fn sorted_by(&self, column: Column) -> (String, bool) {
        let (now, back) = self.sat.lists.sort;
        let mark = if back { "\u{25b4}" } else { "\u{25be}" };
        match now == column {
            true => (format!("{} {mark}", crate::words::t(column.label())), true),
            false => (crate::words::t(column.label()).to_string(), false),
        }
    }

    fn sort_chips(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let chips = Column::ALL.map(|column| {
            let (name, on) = self.sorted_by(column);
            chip(("sort", column as usize), raw(name), on)
                .h(px(tight(34.0)))
                .on_click(Self::act(cx, move |s| s.sort_rows(column)))
        });
        strip("sort by", chips)
    }

    fn data_head(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let cell = |column: Column, cx: &mut Context<Self>| {
            let (name, on) = self.sorted_by(column);
            let color = if on {
                hue().text_strong
            } else {
                hue().text_dim
            };
            div()
                .id(("sort", column as usize))
                .cursor_pointer()
                .truncate()
                .text_size(px(small()))
                .text_color(rgb(color))
                .child(raw(name))
                .on_click(Self::act(cx, move |s| s.sort_rows(column)))
        };
        let star = div()
            .id("sort favorites")
            .flex_none()
            .w(px(STAR))
            .cursor_pointer()
            .child(icon("star", 13.0, hue().text_dim))
            .named("Sort by favorites")
            .on_click(Self::act(cx, |s| s.sort_rows(Column::Favorite)));
        let cells = fitting(width);
        row()
            .flex_none()
            .h(px(tight(34.0)))
            .gap(px(8.0))
            .px(px(6.0))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(star)
            .child(cell(Column::Name, cx).flex_1().min_w_0())
            .children(
                cells
                    .into_iter()
                    .map(|(column, wide)| cell(column, cx).flex_none().w(px(wide))),
            )
    }

    fn data_lines(
        &self,
        rows: Rc<Vec<Row>>,
        width: f32,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let list = Rows::of("satellite data", rows.len());
        let handle = list.scroll();
        uniform_list(
            "satellite data",
            rows.len(),
            cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
                list.lines(&rows, range, |_, row| {
                    this.data_line(row, width, narrow, cx)
                })
            }),
        )
        .track_scroll(&handle)
        .flex_1()
        .min_h(px(60.0))
        .into_any_element()
    }

    fn data_line(&self, it: &Row, width: f32, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let chosen = SATELLITES[self.tracked].number == it.number();
        let (open, star) = (it.entry.clone(), it.entry.clone());
        let star = self.star_mark(it.favorite).on_click(cx.listener(
            move |s, _: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                s.star_entry(&star);
                cx.notify();
            },
        ));
        let line = row()
            .id(("satellite", it.number() as usize))
            .w_full()
            .h(px(tight(if narrow { 58.0 } else { 46.0 })))
            .gap(px(8.0))
            .px(px(6.0))
            .border_b_1()
            .border_color(rgb(hue().line))
            .cursor_pointer()
            .when(chosen, |d| {
                d.bg(rgb(hue().button)).rounded(px(7.0)).pressed(true)
            })
            .child(row().flex_none().w(px(STAR)).child(star))
            .on_click(Self::act(cx, move |s| {
                s.open_entry(&open);
                s.tablet.ahead = false;
                s.sat.lists.open = true;
            }));
        if narrow {
            let mut about = format!("{}, {}", it.number(), it.frequencies());
            if it.age.is_some() {
                about = format!("{about}, {}", age_words(it.age));
            }
            return line
                .child(two_lines(it.entry.name.clone(), about))
                .into_any_element();
        }
        let cell = |column: Column| -> gpui::SharedString {
            match column {
                Column::Number => it.number().to_string().into(),
                Column::Frequencies => it.frequencies().into(),
                Column::Age => age_words(it.age).into(),
                Column::State => it.state.into(),
                Column::Source => raw(&it.source),
                Column::Groups => raw(&it.groups),
                Column::Links => it.links.to_string().into(),
                Column::Favorite | Column::Name => "".into(),
            }
        };
        line.whitespace_nowrap()
            .child(
                bold(it.entry.name.clone())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(hue().text_strong)),
            )
            .children(fitting(width).into_iter().map(|(column, wide)| {
                dim(cell(column))
                    .flex_none()
                    .w(px(wide))
                    .truncate()
                    .text_size(px(small()))
            }))
            .into_any_element()
    }

    /// Everything about the followed satellite.
    fn chosen_data(&self, cx: &mut Context<Self>) -> Div {
        let index = self.tracked;
        let satellite = &SATELLITES[index];
        let row_of = self.shown_rows();
        let known = row_of.iter().find(|r| r.number() == satellite.number);
        let mut about = vec![format!("Number {}", satellite.number)];
        if satellite.is_body() {
            about.clear();
        }
        about.extend(known.map(|r| r.state.to_string()));
        let source = self.orbit_source(index);
        if !source.is_empty() {
            about.push(source);
        }
        let head = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(
                        bold(satellite.name)
                            .truncate()
                            .text_size(px(letters(20.0)))
                            .line_height(px(wide(26.0)))
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(dim(about.join(", ")).truncate().text_size(px(small()))),
            )
            .children(self.is_by_hand(index).then(|| {
                chip("delete satellite", "Delete", false)
                    .on_click(Self::act(cx, move |s| s.delete_by_hand(index)))
            }))
            .children(
                crate::handheld::satellites()
                    .contains(&satellite.name)
                    .then(|| {
                        chip("handheld", "Put into handheld", false)
                            .on_click(Self::act(cx, move |s| s.pass_to_handheld(index)))
                    }),
            )
            .child(
                self.star_mark(self.has_satellite(index))
                    .on_click(Self::act(cx, move |s| s.star(index))),
            );
        let list = column()
            .id("satellite details")
            .flex_1()
            .min_h_0()
            .pr(px(tight(10.0)))
            .gap(px(tight(8.0)))
            .overflow_y_scroll()
            .children(self.frequency_parts(index, cx))
            .children(self.satellite_group_parts(index, cx))
            .children(self.link_parts(index, cx))
            .child(self.sat_elements(index, cx).flex_none());
        card()
            .min_h_0()
            .min_w_0()
            .child(head)
            .child(self.scrolls("satellite details", list, cx))
    }
}
