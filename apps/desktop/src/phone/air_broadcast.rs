// SPDX-License-Identifier: MPL-2.0

//! The shortwave stations on a phone: the filters, the state of their bands and the list. What it shows is chosen in
//! [`crate::broadcast`].

use gpui::{AnyElement, Context, div, px, rgb, uniform_list};
use perfect_sdr_propagation::reports::BROADCAST;

use super::Page;
use super::air::open_line;
use super::kit::*;
use crate::broadcast::{BAND, FIND, HERE, LANGUAGE, ON_NOW, ON_SCOPE, ORDER, TITLE};
use crate::reader::Rows;
use crate::station::*;
use crate::theme::*;
use crate::units;
use crate::words::prelude::*;
use crate::words::raw;

const LINE: f32 = 62.0;

impl Station {
    /// Listens to a station and shows it.
    fn broadcast_touched(&mut self, i: usize) {
        self.show(Screen::Receive);
        self.hear_broadcast(i);
    }

    pub fn open_broadcast_page(&mut self) {
        self.show(Screen::Propagation);
        self.open_page(Page::AirBroadcast);
    }

    pub fn air_broadcast(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title(TITLE, None, cx);
        let options = self.phone.broadcast_filters;
        let views = [("Stations", false), ("Filters and bands", true)];
        let views = segments(views.map(|(name, on)| {
            chip(name, name, options == on)
                .on_click(Self::act(cx, move |s| s.phone.broadcast_filters = on))
        }));
        let views = div().flex_none().px(px(SIDES)).pb(px(8.0)).child(views);
        if options {
            let content = self.broadcast_options(cx);
            let page = self.rolls("broadcast", title.child(views), content, cx);
            return page;
        }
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
                    list.lines(&shown, range, |_, i| this.broadcast_entry(*i, cx))
                },
            ),
        )
        .track_scroll(&handle);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(views)
            .child(
                self.typing_line("Find", FIND, "Station, language, kHz", cx)
                    .flex_none(),
            )
            .children(empty.map(remark))
            .child(rows.flex_1().min_h_0())
            .into_any_element()
    }

    fn broadcast_entry(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(about) = self.broadcasts.entries.get(i) else {
            return div().h(px(LINE)).into_any_element();
        };
        let (site, far) = self.broadcast_way(about);
        let (state, on) = self.broadcast_state(i);
        let far = far.map(units::about);
        let below: Vec<String> = [about.languages(), about.target_name(), site]
            .into_iter()
            .chain(far)
            .filter(|t| !t.is_empty())
            .collect();
        entry(("broadcast", i))
            .h(px(LINE))
            .child(two_lines(raw(&about.station), below.join(", ")))
            .child(
                column()
                    .flex_none()
                    .items_end()
                    .child(bold(format!("{} kHz", about.khz)).text_size(px(16.0)))
                    .child(
                        div()
                            .text_color(rgb(if on { hue().accent } else { hue().text_dim }))
                            .child(match on {
                                true => about.times(),
                                false => state.into(),
                            }),
                    ),
            )
            .on_click(Self::act(cx, move |s| s.broadcast_touched(i)))
            .into_any_element()
    }

    fn broadcast_options(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let count = self.shown_broadcasts().len();
        let words = match count {
            1 => "1 program".into(),
            _ => format!("{count} programs"),
        };
        let mut content = vec![
            self.switch_line("On the air now", ON_NOW, cx),
            self.switch_line("On my frequency", HERE, cx),
            self.option_line("Sorted by", ORDER, cx),
            // Both have a choice called All, and the bands are listed below once more.
            div()
                .id("band")
                .child(self.option_line("Band", BAND, cx))
                .into_any_element(),
            div()
                .id("language")
                .child(self.option_line("Language", LANGUAGE, cx))
                .into_any_element(),
            self.switch_line("Names on the waterfall", ON_SCOPE, cx),
            self.deed_line("Update now", words, cx, |s| s.update_broadcasts()),
            remark(self.broadcast_source()).into_any_element(),
            caption("Broadcast bands").into_any_element(),
            remark("MHz. How open they are follows from the closest amateur band.")
                .into_any_element(),
        ];
        let openings = self.propagation.openings(now());
        content.extend(BROADCAST.map(|(name, low, high, band)| {
            let condition = openings.map(|o| o.bands[band].condition());
            open_line(name, condition, format!("{low:.2} to {high:.2}"))
                .cursor_default()
                .into_any_element()
        }));
        content
    }
}
