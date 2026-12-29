// SPDX-License-Identifier: MPL-2.0

//! The list of DX spots on a phone, and the pages around it. What is on these pages is the same as on the sheets of a
//! larger screen, see `tablet/spot_parts.rs`.

use gpui::{AnyElement, Context, SharedString, rgb};

use super::Page;
use super::kit::*;
use crate::cluster::Worked;
use crate::cluster::deeds::SpotPart;
use crate::cluster::easy::{chance, what_words};
use crate::cluster::list::{Column, Row};
use crate::cluster::plain;
use crate::digital::kit::bars;
use crate::screen::mhz;
use crate::station::*;
use crate::tablet::Sheet;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// So many spots have a line.
const LINES: usize = 120;

impl Station {
    /// Opens a part of the DX spots where it has its place: a sheet over a large screen or a page of a phone.
    pub fn open_spot_part(&mut self, part: SpotPart) {
        if self.tablet.on {
            let sheet = match part {
                SpotPart::Filters => Sheet::SpotFilters,
                SpotPart::Columns => Sheet::SpotColumns,
                SpotPart::Earlier => Sheet::EarlierSpots,
                SpotPart::Park => Sheet::ParkSpot,
                SpotPart::Send => Sheet::SendSpot,
                // It stands below the list.
                SpotPart::Chosen => return,
            };
            return self.tablet.open_alone(sheet);
        }
        if self.screen != Screen::Spots {
            self.show(Screen::Spots);
        }
        self.open_page(match part {
            SpotPart::Filters => Page::SpotFilters,
            SpotPart::Columns => Page::SpotColumns,
            SpotPart::Earlier => Page::EarlierSpots,
            SpotPart::Park => Page::ParkSpot,
            SpotPart::Send => Page::SendSpot,
            SpotPart::Chosen => Page::Spot,
        });
    }

    /// The spot for the park is on its way, so its sheet or page closes.
    pub fn close_park(&mut self) {
        if self.tablet.sheet == Some(Sheet::ParkSpot) {
            self.tablet.sheet = None;
        }
        if self.phone.on && self.phone.page == Page::ParkSpot {
            self.go_back();
        }
    }

    /// Everybody who fits the filters, below each other.
    pub(super) fn spot_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (rows, now) = (self.spot_rows(), now());
        let count = format!("{} of {} spots", rows.len(), self.cluster.spots.len());
        let mut lines = vec![caption(count).into_any_element()];
        if rows.is_empty() {
            lines.push(remark(self.why_no_spots()).into_any_element());
        }
        let shown = rows.iter().take(LINES);
        lines.extend(shown.map(|r| self.spot_on_phone(r, now, cx)));
        if rows.len() > LINES {
            let more = rows.len() - LINES;
            let words = format!("{more} more are not shown. Choose a band or a mode.");
            lines.push(remark(words).into_any_element());
        }
        lines
    }

    /// The same in plain words: who, where to find them, and how near they were heard.
    pub(super) fn easy_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (rows, now) = (self.spot_rows(), now());
        let mut lines = vec![caption(plain::TITLE).into_any_element()];
        let about = self.aim_words();
        if !about.is_empty() && !rows.is_empty() {
            lines.push(remark(about).py(gpui::px(4.0)).into_any_element());
        }
        if rows.is_empty() {
            lines.push(remark(self.why_no_easy_spots()).into_any_element());
        }
        let shown = rows.iter().take(LINES);
        lines.extend(shown.map(|r| self.easy_spot_on_phone(r, now, cx)));
        if rows.len() > LINES {
            let more = rows.len() - LINES;
            let words = format!("{more} more are not shown. Choose a band or a mode.");
            lines.push(remark(words).into_any_element());
        }
        if self.is_on(crate::cluster::WEB) {
            lines.push(remark(crate::cluster::HAMQTH).into_any_element());
        }
        lines
    }

    fn easy_spot_on_phone(&self, row: &Row, _now: f64, cx: &mut Context<Self>) -> AnyElement {
        let spot = &row.spot;
        let id = SharedString::from(format!("easy {} {}", spot.call, spot.frequency));
        let opened = spot.clone();
        let country = self.spot_country(spot);
        let name = crate::theme::row()
            .gap(gpui::px(8.0))
            .child(
                bold(raw(self.zeros(&spot.call)))
                    .flex_none()
                    .text_size(gpui::px(16.0))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(dim(country).min_w_0().truncate());
        let heard = self.spot_heard_words(row);
        let about = match heard.is_empty() {
            true => what_words(spot),
            false => format!("{} \u{b7} {heard}", what_words(spot)),
        };
        let lit = chance(row.near);
        // What is in the logbook already needs no mark in so little room.
        let mark = self.mark_cell(row).filter(|_| row.worked <= Worked::New);
        entry(id)
            .relative()
            .when(spot.doubtful, |d| d.opacity(0.55))
            .when(self.has_rung(spot), |d| d.bg(clear(hue().wanted, 0x22)))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .py(gpui::px(9.0))
                    .gap(gpui::px(1.0))
                    .child(name)
                    .child(dim(about).truncate().text_size(gpui::px(14.0))),
            )
            .children(mark)
            .children((lit > 0).then(|| bars(lit)))
            .on_click(Self::act(cx, move |s| {
                s.choose_spot(&opened);
                s.open_page(Page::Spot);
            }))
            .into_any_element()
    }

    fn spot_on_phone(&self, row: &Row, now: f64, cx: &mut Context<Self>) -> AnyElement {
        let spot = &row.spot;
        let size = self.spot_size();
        let id = SharedString::from(format!("{} {}", spot.call, spot.frequency));
        let (taken, held, opened) = (spot.clone(), spot.clone(), spot.clone());
        let words = |column| raw(self.spot_text(column, row, now));
        let color = rgb(row.worked.color());
        let name = two_lines(words(Column::Call), raw(self.spot_line(row, now)));
        entry(id)
            .relative()
            .when(spot.doubtful, |d| d.opacity(0.55))
            .when(self.has_rung(spot), |d| d.bg(clear(hue().wanted, 0x22)))
            .child(name.text_size(gpui::px(16.0 * size)).text_color(color))
            .child(
                column()
                    .flex_none()
                    .items_end()
                    .child(bold(mhz(spot.frequency)).text_size(gpui::px(16.0 * size)))
                    .child(dim(format!(
                        "{}, {}",
                        crate::cluster::age(now - spot.time),
                        row.worked.label()
                    ))),
            )
            .child(Self::long_press(cx, move |s, _| {
                s.choose_spot(&held);
                s.open_page(Page::Spot);
            }))
            .child(
                flat("more", "")
                    .flex_none()
                    .child(icon("more", 20.0, hue().text_dim))
                    .named("More")
                    .on_click(Self::act(cx, move |s| {
                        s.choose_spot(&opened);
                        s.open_page(Page::Spot);
                    })),
            )
            .on_click(cx.listener(move |s, event: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                s.editing = None;
                s.press_spot(&taken, event.click_count());
                cx.notify();
            }))
            .into_any_element()
    }

    fn spot_part_page(
        &mut self,
        name: &'static str,
        title: impl Into<SharedString>,
        content: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self.small_title(title, None, cx);
        self.rolls(name, title, content, cx)
    }

    /// The chosen spot with everything that can be done with it.
    pub(super) fn spot_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.chosen_spot().map(|s| s.call.clone());
        let content = self.chosen_part(cx);
        self.spot_part_page(
            "spot",
            title.map_or("Spot".into(), |call| raw(&call)),
            content,
            cx,
        )
    }

    pub(super) fn spot_filters_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let content = self.filters_part(cx);
        self.spot_part_page("own filters", "Own filters", content, cx)
    }

    pub(super) fn spot_columns_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let content = self.spot_columns_part(cx);
        self.spot_part_page("spot columns", "Look of the list", content, cx)
    }

    pub(super) fn earlier_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let content = self.earlier_spots_part(cx);
        self.spot_part_page("earlier spots", "Earlier spots", content, cx)
    }

    pub(super) fn park_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let content = self.park_part(cx);
        self.spot_part_page("park spot", "Spot in the park", content, cx)
    }

    pub(super) fn send_spot_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let content = self.own_spot_part(cx);
        self.spot_part_page("send spot page", "Send a spot", content, cx)
    }
}
