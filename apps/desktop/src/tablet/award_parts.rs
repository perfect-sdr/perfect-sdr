// SPDX-License-Identifier: MPL-2.0

//! The parts of the open award: totals, its things, their contacts, and the matrix.

use gpui::{AnyElement, Context, Div, Stateful, div, px, rgb, uniform_list};
use perfect_sdr_entity::{Award, BANDS, Class, Kind, SATELLITE, Status};

use super::*;
use crate::award_grid::{Wide, legend, stage_mark, thin_bar};
use crate::award_lists::*;
use crate::award_marks::{Mark, has_credits};
use crate::award_reports::Form;
use crate::awards::{MISSING, SHOWN};
use crate::print::table::Side;
use crate::reader::Rows;
use crate::records::plural;
use crate::words::prelude::*;

/// Width of a number in the totals and of a mark in the matrix.
const NUMBER: f32 = 78.0;
const MARK: f32 = 42.0;

fn line_height() -> f32 {
    sized(44.0, 30.0)
}

/// Room for so many letters.
fn letters_wide(count: f32) -> f32 {
    count * normal() * 0.56
}

/// The columns that have room, the least important ones left out first. The name needs a part of it too.
fn fitting(
    all: &[(&'static str, Side, f32)],
    leave_out: &[&str],
    room: f32,
) -> Vec<(&'static str, Side, f32)> {
    let mut all = all.to_vec();
    let need = |all: &[(&str, Side, f32)]| all.iter().map(|c| letters_wide(c.2) + 8.0).sum::<f32>();
    for name in leave_out {
        if need(&all) + letters_wide(20.0) <= room {
            break;
        }
        all.retain(|c| c.0 != *name);
    }
    all
}

/// Puts what is in a column into its place.
fn cell(width: f32, side: Side, content: Div) -> Div {
    let content = content.min_w_0().truncate();
    let cell = row().flex_none().px(px(4.0)).child(content);
    let cell = match side {
        Side::Left => cell,
        Side::Right => cell.justify_end(),
        Side::Center => cell.justify_center(),
    };
    match width {
        0.0 => cell.flex_1().min_w_0(),
        width => cell.w(px(letters_wide(width) + 8.0)),
    }
}

impl Station {
    /// The width of the card with the open award.
    fn award_room(&self) -> f32 {
        let list = if self.is_upright() {
            0.0
        } else {
            wide(330.0) + tight(10.0)
        };
        self.window.0 - RAIL - list - 2.0 * tight(12.0) - 2.0 * tight(14.0)
    }

    pub(super) fn award_parts_bar(&self, cx: &mut Context<Self>) -> Div {
        let files = chip("award files", "", false).child(format!("Save or print {DOWN}"));
        row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(self.option_segments(PART, cx))
            .children(self.info(PART, cx))
            .child(div().flex_1())
            .child(self.sheet_button("award files", Sheet::AwardFiles, files, cx))
    }

    pub(super) fn award_part_shown(&mut self, award: &Award, cx: &mut Context<Self>) -> Div {
        match self.option(PART) {
            LIST => self.award_list_part(award, cx),
            CONTACTS => self.award_contacts_part(award, cx),
            MATRIX => self.award_matrix_part(award, cx),
            MAP => self.award_map_part(award, cx),
            _ => self.award_totals_part(award, cx),
        }
    }

    // Totals

    fn award_totals_part(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        let rows = self.award_rows(award, self.award_filter());
        let name_width = letters_wide(13.0);
        let height = line_height();
        let number = || {
            row()
                .flex_1()
                .min_w(px(wide(NUMBER) * 0.75))
                .justify_end()
                .px(px(4.0))
        };
        let last = || {
            column()
                .flex_none()
                .w(px(letters_wide(16.0)))
                .pl(px(tight(14.0)))
        };
        let head = row()
            .flex_none()
            .pb(px(tight(6.0)))
            .items_end()
            .text_size(px(small()))
            .line_height(px(wide(17.0)))
            .text_color(rgb(hue().text_dim))
            .child(div().flex_none().w(px(name_width)))
            .children(COLUMNS.map(|c| number().text_right().child(div().min_w_0().child(c))))
            .child(last().child("Next class"));
        let mut lines: Vec<AnyElement> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let is_class = Class::ALL.iter().any(|c| c.label() == r.label);
            let is_band = BANDS.contains(&r.label.as_str()) || r.label == SATELLITE;
            // A bit of space before the bands.
            let first_band = i > 0 && is_band && !BANDS.contains(&rows[i - 1].label.as_str());
            let t = r.totals;
            let numbers = self.award_counts(r).into_iter().skip(1).map(|(shown, n)| {
                let known = shown != MISSING || t.missing.is_some();
                let label = r.label.clone();
                let text = match known {
                    true => n.to_string(),
                    false => String::new(),
                };
                let color = match (n, shown) {
                    (0, _) => hue().text_faint,
                    (_, "Confirmed" | "Granted") => hue().text_strong,
                    _ => hue().text,
                };
                number()
                    .id(SharedString::from(format!("{} {shown}", r.label)))
                    .h_full()
                    .rounded(px(tight(8.0)))
                    .text_color(rgb(color))
                    .when(i == 0, |d| d.font_weight(BOLD))
                    .when(known, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(rgb(hue().button)))
                            .named(format!("{label}, {shown}, {n}"))
                            .on_click(Self::act(cx, move |s| s.open_award_number(&label, shown)))
                    })
                    .child(text)
            });
            let numbers: Vec<_> = numbers.collect();
            let class = self.class_of_row(award, r).map(|(words, part)| {
                column()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(small()))
                            .line_height(px(wide(15.0)))
                            .whitespace_nowrap()
                            .child(words),
                    )
                    .child(thin_bar(part))
            });
            lines.push(
                row()
                    .flex_none()
                    .h(px(height))
                    .when(first_band, |d| d.mt(px(tight(10.0))))
                    .border_b_1()
                    .border_color(rgb(hue().line))
                    .child(
                        div()
                            .flex_none()
                            .w(px(name_width))
                            .truncate()
                            .when(i == 0 || is_class, |d| d.font_weight(BOLD))
                            .child(r.label.clone()),
                    )
                    .children(numbers)
                    .child(last().children(class))
                    .into_any_element(),
            );
        }
        let list = column()
            .id("award totals")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines);
        column()
            .flex_1()
            .min_h_0()
            .child(head)
            .child(self.scrolls("award totals", list, cx))
    }

    // What the lists have in common

    /// The line of the totals, the choice of lines with their counts, and the search.
    fn award_list_head(
        &self,
        award: &Award,
        view: &View,
        part: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let row_name = self.row_named(award, view.base, &view.row).label;
        let picker = chip("award row", "", row_name != MIXED)
            .child(row_name)
            .child(DOWN);
        let picker = self.sheet_button("award row", Sheet::AwardRow, picker, cx);
        let counts = self.award_line_counts(award, view, part);
        let shown = counts.iter().map(|(choice, count)| {
            let choice = *choice;
            chip(choice, "", view.shown == choice)
                .px(px(tight(10.0)))
                .gap(px(tight(5.0)))
                .child(choice)
                .child(
                    div()
                        .text_size(px(small()))
                        .opacity(0.75)
                        .child(count.to_string()),
                )
                .on_click(Self::act(cx, move |s| s.set_option(SHOWN, choice)))
        });
        let shown: Vec<_> = shown.collect();
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(6.0)))
            .children((part != MATRIX).then_some(picker))
            .children(shown)
            .child(self.search_field(FIND, "Search", 180.0, cx))
    }

    /// The names of columns. A press sorts by one.
    fn sorted_head(
        &self,
        columns: &[(&'static str, Side, f32)],
        sort: Sort,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        columns
            .iter()
            .map(|(name, side, width)| {
                let (name, on) = (*name, sort.column == *name);
                let arrow = on.then_some(if sort.down { "\u{25be}" } else { "\u{25b4}" });
                cell(
                    *width,
                    *side,
                    row().gap(px(3.0)).child(name).children(arrow),
                )
                .id(name)
                .h(px(tight(34.0)))
                .cursor_pointer()
                .text_size(px(small()))
                .text_color(rgb(if on {
                    hue().text_strong
                } else {
                    hue().text_dim
                }))
                .named(format!("Sort by {name}"))
                .on_click(Self::act(cx, move |s| s.sort_award(name)))
            })
            .collect()
    }

    // Things

    fn award_list_part(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        let view = self.award_view();
        let list = self.award_things(award, &view);
        let of_bands = award.counts_cells();
        let columns: Vec<_> = THING_COLUMNS
            .into_iter()
            .filter(|c| match c.0 {
                "Band" => of_bands,
                "Bands" => !of_bands,
                "Prefix" => award.counts == Kind::Entity,
                _ => true,
            })
            .collect();
        let columns = fitting(&columns, &["Bands", "First", "Last"], self.award_room());
        let head = row()
            .flex_none()
            .children(self.sorted_head(&columns, view.sort, cx));
        let empty = list
            .is_empty()
            .then(|| self.nothing_here().p(px(tight(6.0))));
        let rows = Rows::of("award things", list.len());
        let handle = rows.scroll();
        let lines = uniform_list(
            "award things",
            list.len(),
            cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, _, cx| {
                rows.lines(&list, range, |i, thing| {
                    Self::thing_line(i, thing, &columns, cx)
                })
            }),
        )
        .track_scroll(&handle);
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(6.0)))
            .child(self.award_list_head(award, &view, LIST, cx))
            .child(head)
            .children(empty)
            .child(lines.flex_1().min_h_0())
    }

    fn thing_line(
        index: usize,
        thing: &Thing,
        columns: &[(&'static str, Side, f32)],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cells = columns.iter().map(|(name, side, width)| {
            let content = match *name {
                "Number" => dim(thing.key.clone()),
                "Prefix" => dim(thing.prefix.clone()),
                "Name" => div().child(thing.name.clone()),
                "Band" => div().child(thing.band),
                "State" => div().child(thing.state()),
                "Contacts" => dim(match thing.contacts.len() {
                    0 => String::new(),
                    n => n.to_string(),
                }),
                "First" => dim(day_words(thing.first)),
                "Last" => dim(day_words(thing.last)),
                _ => dim(thing.bands.join(", ")),
            };
            cell(*width, *side, content)
        });
        let key = thing.key.clone();
        row()
            .id(("award thing", index))
            .w_full()
            .h(px(line_height()))
            .border_b_1()
            .border_color(rgb(hue().line))
            .text_color(rgb(match thing.status {
                Status::New => hue().text_dim,
                _ => hue().text,
            }))
            .children(cells)
            .when(!thing.contacts.is_empty(), |d| {
                d.cursor_pointer()
                    .hover(|d| d.bg(rgb(hue().button)))
                    .on_click(Self::act(cx, move |s| s.open_award_thing(&key)))
            })
            .into_any_element()
    }

    // Contacts

    fn award_contacts_part(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        let view = self.award_view();
        let list = self.award_contacts(award, &view);
        let columns = fitting(
            &CONTACT_COLUMNS,
            &["Number", "UTC", "Confirmed by"],
            self.award_room() - wide(34.0),
        );
        let chosen = self.awards.look.chosen.clone();
        let count = list.iter().filter(|m| chosen.contains(&m.id)).count();
        let every = count > 0 && count == list.len();
        let head = row()
            .flex_none()
            .child(
                Self::small_tick("all contacts", every)
                    .named("Choose all")
                    .on_click(Self::act(cx, Self::choose_all_award_contacts)),
            )
            .children(self.sorted_head(&columns, view.sort, cx));
        let thing = view.thing.as_ref().map(|key| {
            let names = award.list.and_then(|l| self.names_of(l));
            let name = award.name_of(key, &self.countries(), names.as_deref());
            let name = if name.is_empty() { key.clone() } else { name };
            chip("one thing", "", true)
                .gap(px(tight(6.0)))
                .named(format!("Only {name}"))
                .child(name)
                .child(icon("close", wide(14.0), hue().selected_text))
                .on_click(Self::act(cx, |s| s.awards.look.thing = None))
        });
        let each = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .children(thing)
            .child(self.option_segments(EACH, cx))
            .children(self.info(EACH, cx))
            .child(dim(plural(list.len(), "contact")));
        let empty = list
            .is_empty()
            .then(|| self.nothing_here().p(px(tight(6.0))));
        let rows = Rows::of("award contacts", list.len());
        let handle = rows.scroll();
        let lines = uniform_list(
            "award contacts",
            list.len(),
            cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, _, cx| {
                rows.lines(&list, range, |i, made| {
                    Self::made_line(i, made, chosen.contains(&made.id), &columns, cx)
                })
            }),
        )
        .track_scroll(&handle);
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(6.0)))
            .child(self.award_list_head(award, &view, CONTACTS, cx))
            .child(each)
            .child(head)
            .children(empty)
            .child(lines.flex_1().min_h_0())
            .child(self.award_deeds(award, count, cx))
    }

    /// A box to tick that is as low as a line.
    fn small_tick(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
        let color = if on { hue().selected } else { hue().text_faint };
        row()
            .id(id)
            .flex_none()
            .w(px(wide(34.0)))
            .h(px(line_height()))
            .justify_center()
            .cursor_pointer()
            .pressed(on)
            .child(
                row()
                    .size(px(sized(20.0, 15.0)))
                    .justify_center()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(rgb(color))
                    .when(on, |d| {
                        d.bg(rgb(color)).child(icon(
                            "check",
                            sized(16.0, 12.0),
                            hue().selected_text,
                        ))
                    }),
            )
    }

    fn made_line(
        index: usize,
        made: &Made,
        chosen: bool,
        columns: &[(&'static str, Side, f32)],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cells = columns.iter().map(|(name, side, width)| {
            let content = match *name {
                "Date" => div().child(made.date()),
                "UTC" => dim(made.time()),
                "Callsign" => bold(crate::words::raw(&made.call)),
                "Band" => div().child(made.band),
                "Mode" => div().child(made.mode.clone()),
                "Number" => dim(made.key.clone()),
                "Name" => dim(match made.name.is_empty() {
                    true => made.key.clone(),
                    false => made.name.clone(),
                }),
                "Confirmed by" => dim(made.proof_words()),
                _ => div().child(made.state()),
            };
            cell(*width, *side, content)
        });
        let cells: Vec<_> = cells.collect();
        let (id, same) = (made.id.clone(), made.id.clone());
        row()
            .w_full()
            .h(px(line_height()))
            .border_b_1()
            .border_color(rgb(hue().line))
            .when(chosen, |d| d.bg(rgb(hue().row_selected)))
            .child(
                Self::small_tick(("choose contact", index), chosen)
                    .named(format!("Choose {}", crate::words::raw(&made.call)))
                    .on_click(Self::act(cx, move |s| s.choose_award_contact(&id))),
            )
            .child(
                row()
                    .id(("award contact", index))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .cursor_pointer()
                    .children(cells)
                    .on_click(Self::act(cx, move |s| s.show_award_contact(&same))),
            )
            .into_any_element()
    }

    /// What can be done with the contacts that are ticked.
    fn award_deeds(&self, award: &Award, count: usize, cx: &mut Context<Self>) -> Div {
        let none = count == 0;
        let deed = |id: &'static str, label: &'static str| {
            chip(id, label, false).when(none, |d| d.opacity(0.55))
        };
        let marks = has_credits(award).then(|| {
            [
                deed("mark submitted", "Mark as submitted")
                    .on_click(Self::act(cx, |s| s.mark_chosen(Mark::Submitted))),
                deed("mark granted", "Mark as granted")
                    .on_click(Self::act(cx, |s| s.mark_chosen(Mark::Granted))),
                deed("mark nothing", "Take the mark back")
                    .on_click(Self::act(cx, |s| s.mark_chosen(Mark::Nothing))),
            ]
        });
        let credits = deed("one contact", "Credits");
        let undo = self.award_undo().map(|what| {
            chip("undo marks", format!("Undo: {what}"), false)
                .on_click(Self::act(cx, Self::undo_marks))
        });
        row()
            .flex_none()
            .flex_wrap()
            .pt(px(tight(6.0)))
            .gap(px(tight(7.0)))
            .child(dim(match count {
                0 => "Tick contacts to".to_string(),
                n => format!("{n} chosen"),
            }))
            .children(marks.into_iter().flatten())
            .child(self.sheet_button("one contact", Sheet::Credits, credits, cx))
            .child(deed("cards of award", "Cards").on_click(Self::act(cx, Self::cards_of_chosen)))
            .child(deed("labels of award", "Labels").on_click(Self::label_chosen_now(cx)))
            .child(
                deed("show in logbook", "Show in logbook")
                    .on_click(Self::act(cx, Self::show_chosen_in_logbook)),
            )
            .children(undo)
            .children(self.info("Award marks", cx))
    }

    // Matrix

    pub(super) fn award_matrix_part(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        let view = self.award_view();
        let matrix = self.award_matrix(award, &view);
        let (name_width, mark) = (letters_wide(26.0), wide(MARK));
        let need = name_width + matrix.columns.len() as f32 * (mark + 4.0);
        let head = matrix.columns.iter().map(|c| {
            row()
                .flex_none()
                .w(px(mark + 4.0))
                .justify_center()
                .whitespace_nowrap()
                .text_size(px(letters(12.0)))
                .child(match *c {
                    SATELLITE => "Sat",
                    "Digital" => "Digi",
                    c => c,
                })
        });
        let head = row()
            .relative()
            .flex_none()
            .h(px(tight(34.0)))
            .text_color(rgb(hue().text_dim))
            .child(div().flex_none().w(px(name_width)))
            .children(head)
            .child(self.stays_left(Wide::Matrix, name_width, hue().panel));
        let empty = matrix
            .lines
            .is_empty()
            .then(|| self.nothing_here().p(px(tight(6.0))));
        let rows = Rows::of("award matrix", matrix.lines.len());
        let handle = rows.scroll();
        let count = matrix.lines.len();
        let shown = matrix.clone();
        let lines = uniform_list(
            "award matrix",
            count,
            cx.processor(move |s: &mut Self, range: std::ops::Range<usize>, _, cx| {
                rows.lines(&shown.lines, range, |i, line| {
                    s.matrix_line(i, line, &shown.columns, (name_width, mark), cx)
                })
            }),
        )
        .track_scroll(&handle);
        let table = column()
            .size_full()
            .child(head)
            .child(lines.flex_1().min_h_0());
        let (left, right) = self.hidden_aside(Wide::Matrix);
        let mut arrow =
            |id: &'static str, sign: &'static str, name: &'static str, on: bool, to: bool| {
                chip(id, sign, false)
                    .named(name)
                    .when(!on, |d| d.opacity(0.4))
                    .on_click(Self::act(cx, move |s| s.move_aside(Wide::Matrix, to)))
            };
        let arrows = (left || right).then(|| {
            [
                arrow("bands before", "\u{2039}", "Bands before", left, false),
                arrow("more bands", "\u{203a}", "More bands", right, true),
            ]
        });
        let legend = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(14.0)))
            .children(legend())
            .child(div().flex_1())
            .children(arrows.into_iter().flatten());
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(6.0)))
            .child(self.award_list_head(award, &view, MATRIX, cx))
            .child(legend)
            .children(empty)
            .child(self.sideways(Wide::Matrix, need, table))
    }

    /// The places of what the list shows, and what is known of the one that was chosen.
    fn award_map_part(&mut self, award: &Award, cx: &mut Context<Self>) -> Div {
        let map = self.award_globe(award, cx);
        let view = self.award_view();
        let (who, about) = self.award_map_words(award);
        let chosen = self.chosen_on_award_map(award);
        let contacts = chosen.map(|key| {
            chip("contacts on map", "Contacts", false)
                .on_click(Self::act(cx, move |s| s.open_award_thing(&key)))
        });
        let earth = chip("award in earth", "Google Earth", false)
            .on_click(Self::act(cx, Self::award_in_earth));
        let below = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(12.0)))
            .child(
                column()
                    .flex_1()
                    .min_w(px(wide(180.0)))
                    .child(bold(who))
                    .child(dim(about)),
            )
            .children(contacts)
            .child(earth);
        let legend = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(14.0)))
            .children(crate::award_map::map_legend());
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(6.0)))
            .child(self.award_list_head(award, &view, MAP, cx))
            .child(legend)
            .child(map.rounded(px(theme().radius)))
            .child(below)
    }

    fn matrix_line(
        &self,
        index: usize,
        line: &Line,
        columns: &[&'static str],
        (name_width, mark): (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let height = line_height();
        let words = match (line.name.is_empty(), line.key.parse::<u32>().is_ok()) {
            (true, _) => line.key.clone(),
            (_, true) => line.name.clone(),
            _ => format!("{}  {}", line.key, line.name),
        };
        let cells = line.cells.iter().zip(columns).enumerate();
        let cells = cells.map(|(i, (stage, column))| {
            let (stage, column, key) = (*stage, *column, line.key.clone());
            row()
                .id(("column", i))
                .flex_none()
                .w(px(mark + 4.0))
                .h_full()
                .justify_center()
                .when_some(stage, |d, stage| {
                    d.cursor_pointer()
                        .named(format!(
                            "{column}, {}",
                            crate::award_grid::stage_words(stage)
                        ))
                        .on_click(Self::act(cx, move |s| s.open_award_cell(column, &key)))
                        .child(stage_mark(stage, mark, height - 8.0))
                })
        });
        let cells: Vec<_> = cells.collect();
        let missing = line.cells.iter().all(Option::is_none);
        let name = self
            .stays_left(Wide::Matrix, name_width, hue().panel)
            .child(div().truncate().child(words));
        row()
            .id(("matrix line", index))
            .relative()
            .w_full()
            .h(px(height))
            .border_b_1()
            .border_color(rgb(hue().line))
            .when(missing, |d| d.text_color(rgb(hue().text_dim)))
            .child(div().flex_none().w(px(name_width)))
            .children(cells)
            .child(name)
            .into_any_element()
    }

    // Sheets

    /// The lines of the totals, to list another one.
    pub(super) fn award_row_sheet(&self, cx: &mut Context<Self>) -> Div {
        let Some(award) = self.open_award() else {
            return column();
        };
        let view = self.award_view();
        let now = self.row_named(&award, view.base, &view.row).label;
        let rows = self.award_rows(&award, view.base);
        let chips = rows.iter().map(|r| {
            let label = r.label.clone();
            chip(
                SharedString::from(format!("row {label}")),
                label.clone(),
                label == now,
            )
            .on_click(Self::act(cx, move |s| {
                s.look_at_row(&label);
                s.tablet.close();
            }))
        });
        let chips: Vec<_> = chips.collect();
        column()
            .child(self.sheet_head("Bands and modes", cx))
            .child(wrap(chips))
    }

    /// Files and prints of what is shown.
    pub(super) fn award_files_sheet(&self, cx: &mut Context<Self>) -> Div {
        let print = line()
            .id("print award")
            .cursor_pointer()
            .child(two_lines(
                "Print",
                "Pages for paper, with colors in the matrix",
            ))
            .on_click(Self::print_award_now(cx));
        let forms = Form::ALL.map(|form| {
            line()
                .id(form.label())
                .cursor_pointer()
                .child(two_lines(form.label(), form.about()))
                .on_click(Self::act(cx, move |s| {
                    s.tablet.close();
                    s.save_award(form);
                }))
        });
        let of = format!("Saves the part that is open: {}", self.option(PART));
        column()
            .child(self.sheet_head("Save or print", cx))
            .child(
                row()
                    .child(dim(of).flex_1())
                    .children(self.info("Award files", cx)),
            )
            .child(column().child(print).children(forms))
    }
}
