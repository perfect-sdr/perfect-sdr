// SPDX-License-Identifier: MPL-2.0

use gpui::{Context, Div, px, rgb, uniform_list};

use super::super::*;
use super::table::Fit;
use crate::orbit::SATELLITES;
use crate::reader::Rows;
use crate::sat::tables::{ALL, Here, SHOWS};
use crate::words::prelude::*;

impl Station {
    /// Where all satellites are at the moment, one line each.
    pub(super) fn sat_now(&mut self, cx: &mut Context<Self>) -> Div {
        self.ask_schedule();
        let rows = self.sky_rows();
        let up = rows.iter().filter(|h| h.is_up()).count();
        let about = match up {
            0 => "None in view".to_string(),
            n => format!("{n} in view"),
        };
        let time = self.sky_time();
        let clock = format!("{} {}", self.sat_second(time), self.sat_zone());
        let top = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(self.sliding_choice(SHOWS, cx))
            .children(self.info("In the sky now", cx))
            .child(dim(format!("{about}, {clock}")))
            .child(div().flex_1())
            .child(self.table_buttons(cx));
        let fit = Fit::into(self.sky_columns(), self.view_room() - 24.0);
        let sort = self.sat.tables.sort;
        let head = fit
            .line(|i, c| {
                let arrow = match sort {
                    Some((column, down)) if column == i => {
                        if down {
                            " \u{25be}"
                        } else {
                            " \u{25b4}"
                        }
                    }
                    _ => "",
                };
                let name = if i == 0 { "In view" } else { c.name };
                row()
                    .id(("sort", i))
                    .min_w(px(20.0))
                    .h_full()
                    .cursor_pointer()
                    .child(match i {
                        0 => dot(false),
                        _ => div().child(c.head()),
                    })
                    .children((!arrow.is_empty()).then_some(arrow))
                    .named(name)
                    .on_click(Self::act(cx, move |s| s.sort_sky(i)))
                    .into_any_element()
            })
            .flex_none()
            .h(px(tight(30.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim));
        let empty = rows.is_empty().then(|| {
            let words = match self.option(SHOWS) {
                ALL => "No satellite is in the list yet. Add some at the left.",
                _ => "No satellite now. Choose All satellites to see where they are.",
            };
            dim(words).p(px(14.0)).whitespace_normal()
        });
        let list = Rows::of("sky now", rows.len());
        let handle = list.scroll();
        let count = rows.len();
        let lines = uniform_list(
            "sky now",
            count,
            cx.processor(move |s: &mut Self, range: std::ops::Range<usize>, _, cx| {
                list.lines(&rows, range, |_, here| s.sky_line(&fit, here, cx))
            }),
        )
        .track_scroll(&handle);
        column().child(top).child(
            card()
                .flex_1()
                .min_h_0()
                .px(px(4.0))
                .py(px(tight(6.0)))
                .gap(px(0.0))
                .child(head)
                .children(empty)
                .child(lines.flex_1().min_h_0()),
        )
    }

    fn sky_line(&self, fit: &Fit, here: &Here, cx: &mut Context<Self>) -> AnyElement {
        let cells = self.sky_cells(here);
        let (index, up) = (here.satellite, here.is_up());
        let chosen = index == self.tracked;
        let color = match up {
            true => hue().text_strong,
            false => hue().text_soft,
        };
        fit.line(|i, _| match i {
            0 => dot(up).into_any_element(),
            1 => bold(SATELLITES[index].name).truncate().into_any_element(),
            _ => div()
                .truncate()
                .child(minus(cells[i].clone()))
                .into_any_element(),
        })
        .id(("here", index))
        .h(px(Self::pass_height()))
        .rounded(px(7.0))
        .cursor_pointer()
        .text_color(rgb(color))
        .when(chosen, |d| d.bg(rgb(hue().button)))
        .pressed(chosen)
        .on_click(Self::act(cx, move |s| {
            s.track(index);
            s.tablet.ahead = false;
            if s.phone.on {
                s.open_satellite(index);
            }
        }))
        .into_any_element()
    }
}

/// Filled for a satellite above the horizon.
fn dot(up: bool) -> Div {
    let part = div().flex_none().size(px(9.0)).rounded(px(4.5));
    match up {
        true => part.bg(rgb(0x4aa657)),
        false => part.border_1().border_color(rgb(hue().mark)),
    }
}
