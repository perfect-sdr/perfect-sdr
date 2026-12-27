// SPDX-License-Identifier: MPL-2.0

//! The view Broadcast of the Propagation screen on a computer and an iPad: which shortwave stations send now, and the
//! state of their bands. The same list has a window of its own. What it shows is chosen in [`crate::broadcast`].

use gpui::{Context, Div, uniform_list};

use super::*;
use crate::broadcast::{BAND, FIND, HERE, LANGUAGE, ON_NOW, ON_SCOPE, ORDER, TITLE};
use crate::reader::Rows;
use crate::units;
use crate::windows::Module;
use crate::words::raw;

fn line_height() -> f32 {
    sized(46.0, 34.0)
}

impl Station {
    pub(super) fn broadcast_view(&mut self, cx: &mut Context<Self>) -> Div {
        let part = match self.is_out(Module::Schedule) {
            true => self.away(vec![Module::Schedule], cx),
            false => self.broadcast_part(cx),
        };
        div().flex().flex_1().min_w_0().min_h_0().child(part)
    }

    /// The filters and the list.
    pub fn broadcast_part(&mut self, cx: &mut Context<Self>) -> Div {
        // A window of its own has its own shape.
        let upright = self.inside.is_none() && self.is_upright();
        let list = self.broadcast_list(cx);
        let controls = self.broadcast_controls(cx);
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(tight(10.0)))
            .map(|d| match upright {
                true => d
                    .flex_col()
                    .child(list)
                    .child(controls.w_full().h(gpui::relative(0.4))),
                false => d.child(controls.w(px(wide(300.0)))).child(list),
            })
    }

    fn broadcast_controls(&self, cx: &mut Context<Self>) -> Div {
        // Lists of choices open over the main window only.
        let choice =
            |name: &'static str, key: &'static str, cx: &mut Context<Self>| match self.inside {
                None => self.option_row(name, key, cx).into_any_element(),
                Some(_) => column()
                    .flex_none()
                    .gap(px(tight(5.0)))
                    .child(self.label(name, key, cx))
                    .child(self.option_chips(key, cx))
                    .into_any_element(),
            };
        let mut parts: Vec<AnyElement> = vec![
            self.named_field("Find", FIND, "Station, language, country, kHz", cx)
                .into_any_element(),
            self.switch_row("On the air now", ON_NOW, cx)
                .into_any_element(),
            self.switch_row("On my frequency", HERE, cx)
                .into_any_element(),
            choice("Sorted by", ORDER, cx),
            choice("Band", BAND, cx),
            choice("Language", LANGUAGE, cx),
            above("Listen screen").into_any_element(),
            self.switch_row("Names on the waterfall", ON_SCOPE, cx)
                .into_any_element(),
        ];
        parts.push(
            self.label("Broadcast bands", "Shortwave broadcast", cx)
                .pt(px(tight(9.0)))
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
                .into_any_element(),
        );
        parts.extend(self.broadcast_rows().into_iter().map(Div::into_any_element));
        let list = column()
            .id("broadcast controls")
            .pr(px(tight(10.0)))
            .flex_1()
            .min_h_0()
            .gap(px(tight(6.0)))
            .overflow_y_scroll()
            .children(parts);
        card()
            .flex_none()
            .min_h_0()
            .child(self.scrolls("broadcast controls", list, cx))
    }

    /// The columns: frequency, station, language, time, target where there is room, transmitter, distance, state.
    fn broadcast_cells(&self, cells: [Div; 8]) -> Div {
        let [khz, station, language, time, target, site, far, state] = cells;
        // What the menu at the left and the filters leave of the window.
        let beside = match (self.inside.is_some(), self.is_upright()) {
            (true, _) => wide(300.0),
            (_, true) => 90.0,
            _ => 90.0 + wide(300.0),
        };
        let target = (self.window.0 - beside > wide(860.0)).then_some(target);
        row()
            .w_full()
            .flex_none()
            .px(px(tight(10.0)))
            .gap(px(tight(12.0)))
            .whitespace_nowrap()
            .child(khz.flex_none().w(px(wide(62.0))))
            .child(station.flex_1().min_w(px(wide(130.0))).truncate())
            .child(language.flex_none().w(px(wide(92.0))).truncate())
            .child(time.flex_none().w(px(wide(124.0))).truncate())
            .children(target.map(|t| t.flex_none().w(px(wide(98.0))).truncate()))
            .child(site.flex_1().min_w_0().truncate())
            .child(far.flex_none().w(px(wide(74.0))).truncate())
            .child(state.flex_none().w(px(wide(90.0))).truncate())
    }

    fn broadcast_list(&mut self, cx: &mut Context<Self>) -> Div {
        let shown = self.shown_broadcasts();
        let count = shown.len();
        let empty = (count == 0).then(|| self.why_no_broadcasts());
        let list = Rows::of("broadcasts", count);
        let handle = list.scroll();
        let rows = uniform_list(
            "broadcasts",
            count,
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    list.lines(&shown, range, |_, i| this.broadcast_line(*i, cx))
                },
            ),
        )
        .track_scroll(&handle);
        let text = |t: &'static str| div().child(t);
        let head = self.broadcast_cells([
            text("kHz"),
            text("Station"),
            text("Language"),
            text("Time, UTC"),
            text("Target"),
            text("Transmitter"),
            text("Distance"),
            text("Now"),
        ]);
        let words = match count {
            1 => "1 program".into(),
            _ => format!("{count} programs"),
        };
        let update = match self.broadcasts.is_loading() {
            true => dim("Loading").into_any_element(),
            false => chip("update broadcasts", "Update", false)
                .on_click(Self::act(cx, Self::update_broadcasts))
                .into_any_element(),
        };
        card()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .px(px(tight(8.0)))
            .py(px(tight(6.0)))
            .gap(px(0.0))
            .child(
                row()
                    .flex_none()
                    .px(px(tight(10.0)))
                    .gap(px(tight(10.0)))
                    .whitespace_nowrap()
                    .child(self.label(TITLE, TITLE, cx).flex_none().font_weight(BOLD))
                    .child(dim(words).flex_none())
                    .child(div().flex_1())
                    .child(dim(self.broadcast_source()).min_w_0().truncate())
                    .child(update)
                    .children(self.out_button(Module::Schedule, cx)),
            )
            .child(
                head.h(px(tight(34.0)))
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .children(empty.map(|t| dim(t).p(px(tight(10.0)))))
            .child(rows.flex_1().min_h_0())
    }

    fn broadcast_line(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = self.broadcasts.entries.get(i) else {
            return div().h(px(line_height())).into_any_element();
        };
        let (site, far) = self.broadcast_way(entry);
        let (state, on) = self.broadcast_state(i);
        let soft = |text: String| div().text_color(rgb(hue().text_soft)).child(text);
        let days = match entry.days_text.as_str() {
            "" => String::new(),
            days => format!(" {days}"),
        };
        self.broadcast_cells([
            bold(entry.khz.to_string()),
            bold(raw(&entry.station)).text_color(rgb(hue().text_strong)),
            soft(entry.languages()),
            soft(raw(format!("{}{days}", entry.times())).to_string()),
            soft(entry.target_name()),
            soft(site),
            soft(far.map_or(String::new(), units::about)),
            match on {
                true => div().text_color(rgb(hue().accent)),
                false => div().text_color(rgb(hue().text_dim)),
            }
            .child(state),
        ])
        .id(("broadcast", i))
        .h(px(line_height()))
        .border_b_1()
        .border_color(rgb(hue().line))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(hue().button)))
        .on_click(Self::act(cx, move |s| s.hear_broadcast(i)))
        .into_any_element()
    }
}
