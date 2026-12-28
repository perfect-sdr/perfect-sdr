// SPDX-License-Identifier: MPL-2.0

//! The list of DX spots as a table, the menu of a spot, and what is known about the chosen one.

use std::ops::Range;

use gpui::{
    ClickEvent, Context, CursorStyle, Div, MouseButton, MouseDownEvent, Point, Stateful, Window,
    div, px, rgb, uniform_list,
};

use super::*;
use crate::cluster::deeds::{Deed, SpotFile};
use crate::cluster::list::{BELOW_LISTEN, BELOW_LOG, COLORED, Column, Row, STRIPES, Shown};
use crate::reader::Rows;
use crate::words::prelude::*;

/// Between two columns.
const GAP: f32 = 10.0;
/// Room for the button with the menu of a spot, and for the one that turns the antenna.
const BUTTON: f32 = 34.0;
const TURN_BUTTON: f32 = 56.0;

impl Station {
    /// Everybody who was spotted and fits the filters.
    pub fn spot_list(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.chosen_spot_bar(true, cx);
        self.spot_table(cx).children(chosen)
    }

    /// The same as a part of another screen, if it is wanted there.
    pub(super) fn spots_below(&self, switch: &'static str, cx: &mut Context<Self>) -> Option<Div> {
        self.is_on(switch).then(|| {
            let chosen = self.chosen_spot_bar(false, cx);
            self.spot_table(cx)
                .children(chosen)
                .flex_none()
                .h(gpui::relative(0.36))
                .mt(px(tight(8.0)))
        })
    }

    /// Shows or hides it.
    pub(super) fn below_button(
        &self,
        switch: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let on = self.is_on(switch);
        let there = on || self.has_module(Screen::Spots);
        there.then(|| {
            let button = match desk() && switch == BELOW_LOG {
                true => pictured(switch, "tag", "DX spots", on),
                false => round(switch, "tag", on).named("DX spots"),
            };
            button.on_click(Self::act(cx, move |s| s.toggle(switch)))
        })
    }

    /// The same among the parts of the Listen screen.
    pub(super) fn below_waterfall(&self) -> (&'static str, &'static str, &'static str, bool) {
        ("DX spots", "tag", BELOW_LISTEN, self.is_on(BELOW_LISTEN))
    }

    /// Tells the others about the station in the line of the logbook.
    pub(super) fn spot_this(&self, height: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.has_module(Screen::Spots).then(|| {
            let button = pictured("spot this", "out", "Spot", false)
                .h(px(tight(height)))
                .bg(rgb(hue().button));
            self.opens("spot this", button).on_click(Self::act(cx, |s| {
                s.fill_own_spot(None);
                s.tablet.opener = "spot this";
                s.tablet.open(Sheet::SendSpot);
            }))
        })
    }

    /// The table with its head, and what can be done with all of it.
    fn spot_table(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.spot_rows();
        let columns = self.spot_columns();
        let turns = self.may_turn();
        let scale = self.column_scale();
        let grows = growing(&columns);
        let gap = tight(GAP);
        let widths: f32 = columns.iter().map(|c| c.1 * scale + gap).sum();
        let least = widths + wide(BUTTON) + if turns { wide(TURN_BUTTON) + gap } else { 0.0 };
        let least = least + 2.0 * tight(10.0);

        let text = self.spot_size();
        let list = Rows::of("spot rows", rows.len());
        let handle = list.scroll();
        let empty = rows.is_empty().then(|| self.why_no_spots());
        let head = self.spot_head(&columns, grows, turns, cx);
        let chosen = self.chosen_spot().map(|s| (s.call.clone(), s.frequency));
        let shown = rows.clone();
        let lines = uniform_list(
            "spot rows",
            rows.len(),
            cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
                let now = now();
                list.lines(&shown, range, |i, row| {
                    let on = chosen
                        .as_ref()
                        .is_some_and(|(c, hz)| *c == row.spot.call && *hz == row.spot.frequency);
                    this.spot_row(i, row, &columns, grows, on, now, cx)
                })
            }),
        )
        .track_scroll(&handle);
        let table = column()
            .id("spot table")
            .flex_1()
            .min_h_0()
            .overflow_x_scroll()
            .map(gpui::StatefulInteractiveElement::restrict_scroll_to_axis)
            .child(
                column()
                    .h_full()
                    .w_full()
                    .min_w(px(least))
                    .child(head)
                    .children(empty.map(|t| dim(t).p(px(tight(10.0)))))
                    .child(
                        lines
                            .flex_1()
                            .min_h_0()
                            .text_size(px(normal() * text))
                            .line_height(px(wide(20.0) * text)),
                    ),
            );
        card()
            .flex_1()
            .min_h_0()
            .px(px(tight(8.0)))
            .py(px(tight(4.0)))
            .gap(px(0.0))
            .child(self.spot_tools(rows.len(), cx))
            .child(table)
    }

    /// How many are shown, and what can be done with the whole list.
    fn spot_tools(&self, shown: usize, cx: &mut Context<Self>) -> Div {
        let tool = |id: &'static str, picture: &'static str, name: &'static str| {
            pictured(id, picture, name, false)
                .h(px(tight(34.0)))
                .px(px(tight(10.0)))
                .bg(rgb(hue().panel))
                .text_size(px(small()))
        };
        let known = self.cluster.spots.len();
        row()
            .flex_none()
            .h(px(tight(40.0)))
            .px(px(tight(10.0)))
            .gap(px(tight(4.0)))
            .overflow_hidden()
            .whitespace_nowrap()
            .child(
                dim(format!("{shown} of {known} spots"))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(small())),
            )
            // Its sheet lies over the main window.
            .when(self.inside.is_none(), |d| {
                d.child(
                    tool("look of list", "dsp", "Columns")
                        .on_click(Self::act(cx, |s| s.tablet.open_alone(Sheet::SpotColumns))),
                )
            })
            .child(
                tool("fit widths", "side", "Fit widths").on_click(Self::act(cx, Self::fit_columns)),
            )
            .child(
                tool("copy spots", "copy", "Copy list").on_click(Self::act(cx, Self::copy_spots)),
            )
            .child(
                tool("save spots", "save", "Save list")
                    .on_click(Self::act(cx, |s| s.wish_spot_file(SpotFile::List))),
            )
    }

    /// The names of the columns. A click sorts, the right edge changes the width.
    fn spot_head(
        &self,
        columns: &[Shown],
        grows: Option<Column>,
        turns: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let (sorted, down) = self.spot_order();
        let scale = self.column_scale();
        let cells = columns.iter().map(|&(column, width)| {
            let on = sorted == column;
            let name = column.name();
            let edge = div()
                .id("edge")
                .absolute()
                .top_0()
                .h_full()
                .right(px(-tight(GAP)))
                .w(px(tight(GAP)))
                .cursor(CursorStyle::ResizeLeftRight)
                .hover(|d| d.bg(rgb(hue().mark)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        s.hold_column(column, event.position.x, width);
                    }),
                )
                .child(Self::finger(cx, move |s, position| {
                    s.hold_column(column, position.x, width);
                    true
                }));
            let words = div()
                .id("sort")
                .flex_1()
                .min_w_0()
                .truncate()
                .cursor_pointer()
                .when(on, |d| d.font_weight(BOLD).text_color(rgb(hue().text)))
                .child(name)
                .on_click(Self::act(cx, move |s| s.sort_spots_by(column)));
            let arrow = on.then(|| icon(if down { "up" } else { "down" }, 11.0, hue().text));
            let help = Some(column.help()).filter(|h| !h.is_empty());
            row()
                .id(SharedString::from(format!("head {name}")))
                .relative()
                .h_full()
                .gap(px(3.0))
                .child(words)
                .children(arrow)
                .children(help.and_then(|h| self.info(h, cx)))
                .child(edge)
                .map(|d| sized_cell(d, column, width * scale, grows))
        });
        let cells: Vec<_> = cells.collect();
        table_line()
            .h(px(tight(34.0)))
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim))
            .border_b_1()
            .border_color(rgb(hue().line))
            .children(cells)
            .children(grows.is_none().then(|| div().flex_1()))
            .when(turns, |d| {
                d.child(div().flex_none().w(px(wide(TURN_BUTTON))))
            })
            .child(div().flex_none().w(px(wide(BUTTON))))
    }

    #[allow(clippy::too_many_arguments)]
    fn spot_row(
        &self,
        i: usize,
        row: &Row,
        columns: &[Shown],
        grows: Option<Column>,
        on: bool,
        now: f64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let scale = self.column_scale();
        let whole = self.is_on(COLORED);
        let cells = columns.iter().map(|&(column, width)| {
            let cell = self.spot_cell(column, row, whole, now);
            sized_cell(cell.id(column.name()), column, width * scale, grows)
        });
        let cells: Vec<_> = cells.collect();
        let (pressed, asked, held, more) = (
            row.spot.clone(),
            row.spot.clone(),
            row.spot.clone(),
            row.spot.clone(),
        );
        let turn = self.may_turn().then(|| {
            let button = self.turn_button(&row.spot, cx);
            div()
                .flex_none()
                .w(px(wide(TURN_BUTTON)))
                .children(button.map(|b| b.h(px(tight(28.0)))))
        });
        let menu = round("spot menu", "more", false)
            .size(px(wide(BUTTON)))
            .h(px(tight(28.0)))
            .bg(gpui::transparent_black())
            .named("What to do with it")
            .on_click(cx.listener(move |s, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                s.open_spot_menu(&more, event.position());
                cx.notify();
            }));
        table_line()
            .id(("spot", i))
            .relative()
            .h(px(tight(36.0) * self.spot_size().max(0.9)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .cursor_pointer()
            .when(i % 2 == 1 && self.is_on(STRIPES), |d| {
                d.bg(clear(hue().button, 0x55))
            })
            .when(self.has_rung(&row.spot), |d| {
                d.bg(clear(hue().wanted, 0x22))
            })
            .when(on, |d| d.bg(rgb(hue().button)).pressed(true))
            .when(row.spot.doubtful, |d| d.opacity(0.55))
            .hover(|d| d.bg(rgb(hue().button)))
            .when(whole, |d| d.text_color(rgb(row.worked.color())))
            .children(cells)
            .children(grows.is_none().then(|| div().flex_1()))
            .child(Self::long_press(cx, move |s, position| {
                s.open_spot_menu(&held, position)
            }))
            .children(turn)
            // Only where it is needed, a dot in every line would be too much.
            .child(match on {
                true => menu.into_any_element(),
                false => div().flex_none().w(px(wide(BUTTON))).into_any_element(),
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    s.open_spot_menu(&asked, event.position);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |s, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                (s.editing, s.popup) = (None, None);
                s.press_spot(&pressed, event.click_count());
                cx.notify();
            }))
    }

    fn spot_cell(&self, column: Column, row: &Row, whole: bool, now: f64) -> Div {
        if let Column::Marks(thing) = column {
            let marks = self.worked_marks(&row.spot, &row.facts, thing);
            return super::spot_parts::three_marks(marks);
        }
        let words = div().child(raw(self.spot_text(column, row, now)));
        let color = match column {
            _ if whole => row.worked.color(),
            Column::Call | Column::Log => row.worked.color(),
            Column::Ago | Column::By | Column::ByGrid | Column::ByCountry | Column::Source => {
                hue().text_dim
            }
            Column::About | Column::Comment | Column::Place | Column::Country => hue().text_soft,
            _ => hue().text,
        };
        words
            .text_color(rgb(color))
            .when(matches!(column, Column::Call | Column::Mhz), |d| {
                d.font_weight(BOLD)
            })
    }

    pub fn open_spot_menu(&mut self, spot: &perfect_sdr_cluster::Spot, position: Point<Pixels>) {
        self.choose_spot(spot);
        (self.popup, self.menu, self.hint) = (None, None, None);
        self.cluster.list.menu = Some((spot.clone(), position));
    }

    /// What can be done with a spot, where it was pressed.
    pub fn spot_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (spot, position) = self.cluster.list.menu.clone()?;
        let deeds = self.spot_deeds(&spot);
        let high = tight(38.0);
        let (width, height) = (wide(250.0), high * (deeds.len() as f32 + 1.0) + tight(20.0));
        let area = window.viewport_size();
        let x = f32::from(position.x).min(f32::from(area.width) - width - 8.0);
        let y = f32::from(position.y).min(f32::from(area.height) - height - 8.0);
        let title = format!("{} {}", spot.call, crate::screen::mhz(spot.frequency));
        let lines = deeds.into_iter().map(|deed| {
            let spot = spot.clone();
            row()
                .id(deed.label())
                .h(px(high))
                .px(px(tight(10.0)))
                .gap(px(tight(10.0)))
                .rounded(px(tight(8.0)))
                .cursor_pointer()
                .whitespace_nowrap()
                .hover(|d| d.bg(rgb(hue().button)))
                .child(icon(picture_of(deed), wide(17.0), hue().text_soft))
                .child(deed.label())
                .on_click(Self::act(cx, move |s| s.do_deed(deed, &spot)))
        });
        let lines: Vec<_> = lines.collect();
        let menu = column()
            .id("spot deeds")
            .occlude()
            .absolute()
            .left(px(x.max(8.0)))
            .top(px(y.max(8.0)))
            .w(px(width))
            .max_h(area.height - px(16.0))
            .overflow_y_scroll()
            .p(px(tight(6.0)))
            .rounded(px(tight(12.0)))
            .bg(rgb(hue().section))
            .border_1()
            .border_color(rgb(hue().popup))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .h(px(high))
                    .px(px(tight(10.0)))
                    .child(bold(raw(title)).truncate()),
            )
            .children(lines);
        let cover = Self::cover("spot menu cover", "Spot", cx, |s| {
            s.cluster.list.menu = None
        });
        Some(cover.child(menu))
    }

    /// Who the chosen station is, and with `deeds` everything that can be done with it.
    fn chosen_spot_bar(&self, deeds: bool, cx: &mut Context<Self>) -> Option<Div> {
        let spot = self.chosen_spot()?.clone();
        let words = self.chosen_words(&spot);
        let buttons = deeds.then(|| {
            let all = self.spot_deeds(&spot).into_iter().map(|deed| {
                let spot = spot.clone();
                chip(deed.label(), deed.label(), false)
                    .h(px(tight(32.0)))
                    .px(px(tight(10.0)))
                    .text_size(px(small()))
                    .on_click(Self::act(cx, move |s| s.do_deed(deed, &spot)))
            });
            let all: Vec<_> = all.collect();
            wrap(all).gap(px(tight(6.0)))
        });
        Some(
            column()
                .flex_none()
                .px(px(tight(10.0)))
                .py(px(tight(8.0)))
                .gap(px(tight(6.0)))
                .border_t_1()
                .border_color(rgb(hue().line))
                .child(
                    row()
                        .gap(px(tight(10.0)))
                        .whitespace_nowrap()
                        .child(bold(raw(&spot.call)).flex_none())
                        .child(dim(raw(words)).flex_1().min_w_0().truncate())
                        .child(
                            close("not chosen")
                                .on_click(Self::act(cx, |s| s.cluster.list.chosen = None)),
                        ),
                )
                .children(buttons),
        )
    }
}

fn picture_of(deed: Deed) -> &'static str {
    match deed {
        Deed::Listen => "listen",
        Deed::Log => "log",
        Deed::LookUp => "zoom",
        Deed::Page => "own",
        Deed::Turn => "dish",
        Deed::Earlier => "hist",
        Deed::Keep => "sat",
        Deed::Send => "out",
        Deed::Park => "map",
        Deed::Copy | Deed::Raw => "copy",
        Deed::LeaveOut | Deed::LeaveOutSpotter => "cross",
        Deed::Remove => "trash",
    }
}

fn table_line() -> Div {
    row()
        .w_full()
        .flex_none()
        .px(px(tight(10.0)))
        .gap(px(tight(GAP)))
        .whitespace_nowrap()
}

/// The column that takes the room that is left.
fn growing(columns: &[Shown]) -> Option<Column> {
    let wanted = [
        Column::About,
        Column::Comment,
        Column::Place,
        Column::Country,
    ];
    let there = |c: &Column| columns.iter().any(|s| s.0 == *c);
    wanted.into_iter().find(there)
}

fn sized_cell(
    cell: Stateful<Div>,
    column: Column,
    width: f32,
    grows: Option<Column>,
) -> Stateful<Div> {
    let head = cell.flex_none().w(px(width));
    match grows == Some(column) {
        true => head.flex_grow(1.0).min_w(px(width)).overflow_hidden(),
        false => head.overflow_hidden(),
    }
}
