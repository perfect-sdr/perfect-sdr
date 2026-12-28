// SPDX-License-Identifier: MPL-2.0

//! The DX spots screen: sources and filters on the left, who is on the air in the middle, the band map on the right.

use gpui::{Context, Div, div, px, rgb};

use super::*;
use crate::choice::At;
use crate::cluster::list;
use crate::cluster::{
    ADDRESS, AGE, ALARM, BAND, COMMANDS, COUNTRIES, FIND, HAMQTH, LINE, MODE, NODES, ON_SCOPE,
    POTA, PROGRAM, REPORTER, SET, SKIMMERS, SOURCE, SWITCH, WEB, WORTH, WWFF, age,
};
use crate::screen::mhz;
use crate::words::prelude::*;

/// So many lines of the node are shown.
const LINES: usize = 14;

impl Station {
    pub(super) fn spots_wide(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let count = self.cluster.spots.len();
        let tunes = self.seen_at(At::On(Screen::Receive), |s| {
            s.current().map(|r| (r.name(), r.color()))
        });
        let head = self
            .head(Some("DX spots"), cx)
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(tight(8.0)))
                    .overflow_hidden()
                    .children(tunes.map(|(name, color)| {
                        row()
                            .gap(px(tight(8.0)))
                            .child(square(color, 11.0).rounded(px(2.0)))
                            .child(dim(format!("A click tunes {name}")))
                    })),
            )
            .child(self.sheet_button(
                "send spot",
                Sheet::SendSpot,
                pictured("send spot", "out", "Send a spot", false),
                cx,
            ))
            .child(
                pictured("clear", "trash", format!("Clear {count}"), false)
                    .on_click(Self::act(cx, |s| s.cluster.spots.clear())),
            )
            .child(
                pictured("listen", "listen", "Listen", false)
                    .on_click(Self::act(cx, |s| s.show(Screen::Receive))),
            );
        let list = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(tight(10.0)))
            .child(self.spot_list(cx))
            .children(self.asks_who_hears().then(|| self.heard_by_card(cx)));
        let map = card()
            .flex_none()
            .min_h_0()
            .w(px(wide(230.0)))
            .child(self.band_map_head(cx))
            .child(self.band_map(cx));
        let upper = row()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .gap(px(tight(10.0)))
            .child(list)
            .child(map);
        let controls = self.spots_card(cx);
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .map(|d| match self.is_upright() {
                true => d
                    .flex_col()
                    .child(upper)
                    .child(controls.w_full().h(gpui::relative(0.4))),
                false => d.child(controls.w(px(wide(322.0)))).child(upper.min_w_0()),
            });
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// What a source does at the moment, below its switch.
    fn source_words((words, wrong): (String, bool)) -> Div {
        div()
            .flex_none()
            .text_size(px(small()))
            .text_color(rgb(if wrong {
                hue().transmit_text
            } else {
                hue().text_dim
            }))
            .child(words)
    }

    fn spots_card(&self, cx: &mut Context<Self>) -> Div {
        let mut parts: Vec<AnyElement> = vec![
            above("Sources").into_any_element(),
            self.switch_row(SWITCH, SWITCH, cx).into_any_element(),
        ];
        if self.is_on(SWITCH) {
            parts.push(Self::source_words(self.cluster_words()).into_any_element());
            parts.push(self.switch_row(SKIMMERS, SKIMMERS, cx).into_any_element());
        }
        let connection = line()
            .id("connection")
            .relative()
            .cursor_pointer()
            .child(div().flex_1().child("Node and commands"))
            .child(
                dim(format!("{} {MORE}", self.text(ADDRESS)))
                    .min_w_0()
                    .truncate(),
            );
        parts.push(
            self.sheet_button("connection", Sheet::Cluster, connection, cx)
                .into_any_element(),
        );
        parts.push(self.switch_row(POTA, POTA, cx).into_any_element());
        if self.is_on(POTA) {
            parts.push(Self::source_words(self.pota_words()).into_any_element());
        }
        for name in [WWFF, WEB] {
            parts.push(self.switch_row(name, name, cx).into_any_element());
            if self.is_on(name) {
                parts.push(Self::source_words(self.list_words(name)).into_any_element());
            }
        }
        if self.is_on(WEB) {
            parts.push(Self::source_words((HAMQTH.into(), false)).into_any_element());
        }
        parts.push(self.option_row(REPORTER, REPORTER, cx).into_any_element());
        if self.option(REPORTER) != "Off" {
            parts.push(Self::source_words(self.reporter_words()).into_any_element());
        }
        parts.push(above("Show only").into_any_element());
        parts.push(self.option_row("Filter", SET, cx).into_any_element());
        let own = line()
            .id("own filters")
            .relative()
            .cursor_pointer()
            .child(self.label("Own filters", "Own filters", cx).flex_1())
            .child(dim(format!("{} {MORE}", self.cluster.kept.filters.len())));
        parts.push(
            self.sheet_button("own filters", Sheet::SpotFilters, own, cx)
                .into_any_element(),
        );
        for (name, key) in [
            ("Band", BAND),
            ("Mode", MODE),
            ("Activity", PROGRAM),
            ("For the logbook", WORTH),
            ("Continent", list::CONTINENT),
            ("Heard in", list::HEARD_IN),
            ("Source", SOURCE),
            ("Not older than", AGE),
        ] {
            parts.push(self.option_row(name, key, cx).into_any_element());
        }
        parts.push(
            self.named_field("Find", FIND, "Callsign, country, park", cx)
                .into_any_element(),
        );
        parts.push(
            self.named_field("Leave out", list::LEFT_OUT, "Q2XYZ, Q3*", cx)
                .into_any_element(),
        );
        let doubtful = self.switch_row(list::NO_DOUBTFUL, list::NO_DOUBTFUL, cx);
        parts.push(doubtful.into_any_element());
        let new = self.label("New for the logbook", list::WANTS, cx);
        parts.push(new.pt(px(tight(4.0))).into_any_element());
        parts.push(self.quick_wants_grid(cx));
        parts.push(above(list::CLICK).into_any_element());
        parts.push(self.option_chips(list::CLICK, cx).into_any_element());
        for name in [list::KEEP_MODE, list::TURNS, list::SPLITS] {
            parts.push(self.switch_row(name, name, cx).into_any_element());
        }
        parts.push(above("Alarm").into_any_element());
        parts.push(
            self.named_field("Tell me about", ALARM, "Q1ABC, 3Y*, DE-0001", cx)
                .into_any_element(),
        );
        let rare = self.switch_row("New countries", COUNTRIES, cx);
        parts.push(rare.into_any_element());
        parts.push(above("Listen screen").into_any_element());
        parts.push(self.switch_row(ON_SCOPE, ON_SCOPE, cx).into_any_element());
        let list = column()
            .id("spot controls")
            .pr(px(tight(10.0)))
            .flex_1()
            .min_h_0()
            .gap(px(tight(9.0)))
            .overflow_y_scroll()
            .children(parts);
        card()
            .flex_none()
            .min_h_0()
            .child(self.scrolls("spot controls", list, cx))
    }

    /// Who received the user.
    fn heard_by_card(&self, cx: &mut Context<Self>) -> Div {
        let now = now();
        let heard = &self.cluster.spots.heard_by;
        let line = |cells: [String; 6]| {
            let [time, hz, call, mode, grid, level] = cells;
            let cell = |width: f32, t: String| div().flex_none().w(px(wide(width))).child(t);
            row()
                .w_full()
                .flex_none()
                .min_h(px(tight(32.0)))
                .px(px(tight(10.0)))
                .gap(px(tight(12.0)))
                .whitespace_nowrap()
                .child(cell(48.0, time))
                .child(cell(76.0, hz))
                .child(cell(98.0, call))
                .child(cell(44.0, mode))
                .child(cell(80.0, grid))
                .child(cell(60.0, level))
        };
        let rows = heard.iter().take(100).map(|r| {
            let level = r.level.map_or(String::new(), |l| format!("{l} dB"));
            let (hz, grid) = (mhz(r.frequency), r.receiver_grid.clone());
            line([
                age(now - r.time),
                hz,
                r.receiver.clone(),
                r.mode.clone(),
                grid,
                level,
            ])
        });
        let list = column()
            .id("heard by")
            .pr(px(tight(8.0)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows)
            .when(heard.is_empty(), |d| {
                d.child(dim("Nobody reported you in the last minutes.").p(px(tight(10.0))))
            });
        let title = format!("Who hears me, {}", heard.len());
        card()
            .flex_none()
            .h(gpui::relative(0.32))
            .px(px(tight(8.0)))
            .child(
                self.label(title, "Who hears me", cx)
                    .px(px(tight(10.0)))
                    .font_weight(BOLD),
            )
            .child(self.scrolls("heard by", list, cx))
    }

    /// The node one is connected to, and what it says.
    pub(super) fn cluster_sheet(&self, cx: &mut Context<Self>) -> Div {
        let used = self.text(ADDRESS).trim();
        let nodes = NODES.map(|(name, address)| {
            chip(address, name, used == address)
                .on_click(Self::act(cx, move |s| s.choose_node(address)))
        });
        let mut lines = self.cluster_lines();
        let said = lines.split_off(lines.len().saturating_sub(LINES));
        let on = self.is_on(SWITCH);
        column()
            .child(self.sheet_head("Connection to the cluster", cx))
            .child(self.switch_row(SWITCH, SWITCH, cx))
            .child(Self::source_words(self.cluster_words()))
            .child(wrap(nodes))
            .child(self.named_field("Address of the node", ADDRESS, "name:port", cx))
            .child(self.named_field("Commands after signing in", COMMANDS, "None", cx))
            .when(!said.is_empty(), |d| {
                d.child(
                    column()
                        .p(px(tight(10.0)))
                        .rounded(px(tight(10.0)))
                        .bg(rgb(hue().input))
                        .overflow_hidden()
                        .text_size(px(small()))
                        .children(said.into_iter().map(|l| div().whitespace_nowrap().child(l))),
                )
            })
            .when(on, |d| {
                d.child(self.named_field("Send a command", LINE, "sh/dx 20", cx))
                    .child(
                        chip("send line", "Send command", false)
                            .on_click(Self::act(cx, Self::send_typed_line)),
                    )
            })
    }

    pub(super) fn send_spot_sheet(&self, cx: &mut Context<Self>) -> Div {
        column()
            .child(self.sheet_head("Send a spot", cx))
            .children(self.own_spot_part(cx))
    }

    pub fn choose_node(&mut self, address: &'static str) {
        self.texts.insert(ADDRESS, address.into());
        self.unsaved = true;
    }
}
