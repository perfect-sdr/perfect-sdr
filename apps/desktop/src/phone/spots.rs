// SPDX-License-Identifier: MPL-2.0

//! DX spots on a phone: the list, the band map, and the sources and filters on a page of their own.

use gpui::{AnyElement, Context, div, px, rgb};

use super::Page;
use super::kit::*;
use crate::cluster::{
    ADDRESS, AGE, ALARM, BAND, CALL, COMMANDS, COMMENT, COUNTRIES, FIND, LINE, LISTED, MODE, NODES,
    ON_SCOPE, POTA, PROGRAM, REPORTER, SKIMMERS, SOURCE, SWITCH, WORTH, age,
};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
    /// Listens to a station and shows it.
    fn spot_touched(&mut self, spot: &perfect_sdr_cluster::Spot) {
        self.show(Screen::Receive);
        self.take_spot(spot);
    }

    pub fn spots_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let options = chip_icon("spot options", "dsp", false)
            .on_click(Self::act(cx, |s| s.open_page(Page::SpotOptions)));
        let title = self.small_title("DX spots", Some(options), cx);
        let sources = [
            (self.is_on(SWITCH), "Cluster"),
            (self.is_on(POTA), "POTA"),
            (self.option(REPORTER) != "Off", REPORTER),
        ];
        let on: Vec<_> = sources.iter().filter(|s| s.0).map(|s| s.1).collect();
        let on = if on.is_empty() {
            "None".into()
        } else {
            on.join(", ")
        };
        let mut content = vec![
            self.page_line("Sources and filters", on, Page::SpotOptions, cx),
            self.page_line("Band map", "", Page::SpotMap, cx),
        ];
        if self.asks_who_hears() {
            let heard = &self.cluster.spots.heard_by;
            content.push(caption(format!("Who hears me, {}", heard.len())).into_any_element());
            content.extend(heard.iter().take(20).map(|r| {
                let level = r.level.map_or(String::new(), |l| format!(", {l} dB"));
                let about = format!(
                    "{} MHz {}, {}{level}",
                    mhz(r.frequency),
                    r.mode,
                    r.receiver_grid
                );
                entry(gpui::SharedString::from(format!(
                    "by {} {}",
                    r.receiver, r.frequency
                )))
                .cursor_default()
                .child(two_lines(r.receiver.clone(), about))
                .child(dim(age(now() - r.time)))
                .into_any_element()
            }));
        }
        content.push(caption("On the air").into_any_element());
        let shown = self.shown_spots();
        if shown.is_empty() {
            content.push(remark(self.why_no_spots()).into_any_element());
        }
        for spot in shown.into_iter().take(LISTED.min(120)) {
            let worked = self.worked(spot);
            let more = self.about_spot(spot);
            let comma = if more.is_empty() { "" } else { ", " };
            let below = format!("{} {}{comma}{more}", spot.mode, spot.band_name());
            let taken = spot.clone();
            content.push(
                entry(gpui::SharedString::from(format!(
                    "{} {}",
                    spot.call, spot.frequency
                )))
                .child(two_lines(spot.call.clone(), below).text_color(rgb(worked.color())))
                .child(
                    column()
                        .flex_none()
                        .items_end()
                        .child(bold(mhz(spot.frequency)).text_size(px(16.0)))
                        .child(dim(format!(
                            "{}, {}",
                            age(now() - spot.time),
                            worked.label()
                        ))),
                )
                .children(self.turn_button(spot, cx).map(|b| b.flex_none()))
                .on_click(Self::act(cx, move |s| s.spot_touched(&taken)))
                .into_any_element(),
            );
        }
        self.rolls("spots", title, content, cx)
    }

    /// One band with everybody on it.
    pub fn spot_map(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Band map", None, cx);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(self.band_map_box(cx))
            .into_any_element()
    }

    /// Where spots come from and which are shown.
    pub fn spot_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Sources and filters", None, cx);
        let words = |text: String| remark(text).into_any_element();
        let mut content = vec![
            caption("Sources").into_any_element(),
            self.switch_line(SWITCH, SWITCH, cx),
        ];
        if self.is_on(SWITCH) {
            content.push(words(self.cluster_words().0));
        }
        content.push(self.switch_line(SKIMMERS, SKIMMERS, cx));
        content.push(self.switch_line(POTA, POTA, cx));
        if self.is_on(POTA) {
            content.push(words(self.pota_words().0));
        }
        content.push(self.option_line(REPORTER, REPORTER, cx));
        if self.option(REPORTER) != "Off" {
            content.push(words(self.reporter_words().0));
        }
        content.push(caption("Show only").into_any_element());
        for (name, key) in [
            ("Band", BAND),
            ("Mode", MODE),
            ("Activity", PROGRAM),
            ("For the logbook", WORTH),
            ("Source", SOURCE),
            ("Not older than", AGE),
        ] {
            content.push(self.option_line(name, key, cx));
        }
        content.push(
            self.typing_line("Find", FIND, "Callsign, country, park", cx)
                .into_any_element(),
        );
        content.push(
            self.typing_line("Alarm for", ALARM, "Q1ABC, 3Y*", cx)
                .into_any_element(),
        );
        content.push(self.switch_line("Alarm for new countries", COUNTRIES, cx));
        content.push(self.switch_line(ON_SCOPE, ON_SCOPE, cx));
        content.push(caption("Send a spot").into_any_element());
        content.push(
            self.typing_line("Callsign you hear", CALL, "", cx)
                .into_any_element(),
        );
        content.push(
            self.typing_line("Comment", COMMENT, "", cx)
                .into_any_element(),
        );
        content.push(self.deed_line("Send to everybody", "", cx, Self::send_typed_spot));
        content.push(caption("Connection to the cluster").into_any_element());
        let used = self.text(ADDRESS).trim();
        let nodes = NODES.map(|(name, address)| {
            chip(address, name, used == address)
                .on_click(Self::act(cx, move |s| s.choose_node(address)))
        });
        content.push(strip("nodes", nodes).into_any_element());
        content.push(
            self.typing_line("Node", ADDRESS, "name:port", cx)
                .into_any_element(),
        );
        content.push(
            self.typing_line("After signing in", COMMANDS, "None", cx)
                .into_any_element(),
        );
        content.push(
            self.typing_line("Command", LINE, "sh/dx 20", cx)
                .into_any_element(),
        );
        content.push(self.deed_line("Send command", "", cx, Self::send_typed_line));
        let mut lines = self.cluster_lines();
        let said = lines.split_off(lines.len().saturating_sub(12));
        content.extend(said.into_iter().map(|l| {
            div()
                .px(px(SIDES))
                .text_size(px(13.0))
                .text_color(rgb(hue().text_dim))
                .child(l)
                .into_any_element()
        }));
        content.push(caption("").into_any_element());
        self.rolls("spot options", title, content, cx)
    }

    /// Opens the page where a spot can be sent and the node is chosen.
    pub fn open_cluster(&mut self) {
        self.show(Screen::Spots);
        match self.tablet.on {
            true => self.tablet.open(crate::tablet::Sheet::Cluster),
            false => self.open_page(Page::SpotOptions),
        }
    }

    pub fn open_send_spot(&mut self) {
        self.show(Screen::Spots);
        match self.tablet.on {
            true => self.tablet.open(crate::tablet::Sheet::SendSpot),
            false => self.open_page(Page::SpotOptions),
        }
        self.edit(CALL);
    }
}
