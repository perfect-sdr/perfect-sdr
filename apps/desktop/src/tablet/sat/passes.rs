// SPDX-License-Identifier: MPL-2.0

use gpui::{Context, Div, px, rgb, uniform_list};

use super::super::*;
use super::table::Fit;
use crate::orbit::{Outlook, Pass, SATELLITES};
use crate::reader::Rows;
use crate::sat::tables::COUNT;
use crate::words::prelude::*;

/// Where the tick to record a pass and its bell are among the columns.
const RECORD: usize = 10;
const ALARM: usize = 11;

impl Station {
    /// The passes of the followed satellite, with a chart of the chosen one.
    pub(super) fn sat_passes(&mut self, cx: &mut Context<Self>) -> Div {
        self.ask_next_passes();
        let passes = self.next_passes();
        let busy = self.sat.tables.next.is_busy();
        let shown = self.pass_in_view().or(passes.first().copied());
        let tall = self.window.1 >= 780.0;
        let chart = shown.map(|p| {
            let height = match tall {
                true => (self.window.1 * 0.3).clamp(220.0, 330.0),
                false => 190.0,
            };
            self.chart_card(&p, height, cx).max_h(px(height))
        });
        let count = match busy {
            true => format!("{} passes, still calculating", passes.len()),
            false => match passes.len() {
                1 => "1 pass".to_string(),
                n => format!("{n} passes"),
            },
        };
        let small_label = |key: &'static str, cx: &mut Context<Self>| {
            self.label(key, key, cx)
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
        };
        let top = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(small_label(COUNT, cx))
            .child(self.sliding_choice(COUNT, cx))
            .child(small_label("Lowest pass", cx))
            .child(self.sliding_choice("Lowest pass", cx));
        let second = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(dim(format!("{count}, {}", self.sat_zone())))
            .children(self.info("Next passes", cx))
            .child(div().flex_1())
            .child(self.table_buttons(cx));
        let doubt = self.doubt(&passes).map(|words| {
            dim(words)
                .flex_none()
                .whitespace_normal()
                .text_size(px(small()))
                .text_color(rgb(hue().text_soft))
        });
        let content = match passes.is_empty() {
            true => self.no_passes(busy, cx),
            false => self.pass_lines(passes, shown, cx),
        };
        let list = card()
            .flex_1()
            .min_h_0()
            .px(px(4.0))
            .py(px(tight(6.0)))
            .gap(px(0.0));
        let chosen = self.chooser(cx);
        column()
            .child(chosen)
            .children(chart)
            .child(self.chart_choices(cx))
            .child(top)
            .child(second)
            .children(doubt)
            .child(list.child(content))
    }

    /// The satellites of the list side by side, of which one is followed.
    pub(super) fn chooser(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut all = self.satellites_wanted();
        if !all.contains(&self.tracked) {
            all.push(self.tracked);
        }
        let chips = all.into_iter().map(|i| {
            chip(("choose", i), SATELLITES[i].name, i == self.tracked)
                .h(px(tight(34.0)))
                .on_click(Self::act(cx, move |s| {
                    s.track(i);
                    s.tablet.ahead = false;
                }))
        });
        row()
            .id("which satellite")
            .flex_none()
            .overflow_x_scroll()
            .gap(px(tight(6.0)))
            .children(chips.collect::<Vec<_>>())
    }

    fn no_passes(&self, busy: bool, cx: &mut Context<Self>) -> Div {
        let words = match self.sky.outlook(self.tracked, now()) {
            Outlook::NoLocation | Outlook::NoData => {
                return column().p(px(14.0)).child(self.pass_help(cx));
            }
            Outlook::Fixed(true) => "It stands still in the sky and is always in view.",
            Outlook::Fixed(false) => "It stands still in the sky and is never in view from here.",
            _ if busy => "Calculating the passes.",
            _ => "No pass gets as high as chosen under Lowest pass.",
        };
        column().p(px(14.0)).child(dim(words).whitespace_normal())
    }

    fn pass_lines(&self, passes: Vec<Pass>, shown: Option<Pass>, cx: &mut Context<Self>) -> Div {
        let fit = Fit::into(self.pass_columns(false), self.view_room() - 24.0);
        let head = fit.head();
        let list = Rows::of("next passes", passes.len());
        let handle = list.scroll();
        let lines = uniform_list(
            "next passes",
            passes.len(),
            cx.processor(move |s: &mut Self, range: std::ops::Range<usize>, _, cx| {
                list.lines(&passes, range, |i, pass| {
                    let chosen = shown.is_some_and(|p| p.is_same(pass));
                    s.pass_line(&fit, i, *pass, chosen, cx)
                })
            }),
        )
        .track_scroll(&handle);
        column()
            .size_full()
            .min_h_0()
            .child(head)
            .child(lines.flex_1().min_h_0())
    }

    fn pass_line(
        &self,
        fit: &Fit,
        i: usize,
        pass: Pass,
        chosen: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cells = self.pass_cells(&pass, false);
        let runs = pass.rise <= self.sky_time();
        // Doubtful times are less bright.
        let color = match (self.is_doubtful(pass.satellite, pass.rise), runs) {
            (true, _) => hue().text_dim,
            (_, true) => hue().text_strong,
            _ => hue().text,
        };
        fit.line(|c, _| match c {
            RECORD => self
                .record_mark(self.will_record(&pass))
                .mr(px(tight(4.0)))
                .on_click(Self::act(cx, move |s| {
                    let number = s.sky.keep(&pass);
                    s.toggle_pass(number);
                }))
                .into_any_element(),
            ALARM => self.pass_bell(&pass, cx).into_any_element(),
            _ => div().truncate().child(cells[c].clone()).into_any_element(),
        })
        .id(("coming", i))
        .h(px(Self::pass_height()))
        .rounded(px(7.0))
        .cursor_pointer()
        .text_color(rgb(color))
        .when(chosen, |d| d.bg(rgb(hue().button)))
        .pressed(chosen)
        .on_click(Self::act(cx, move |s| s.choose_sat_pass(&pass)))
        .into_any_element()
    }
}
