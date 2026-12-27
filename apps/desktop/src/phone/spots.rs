// SPDX-License-Identifier: MPL-2.0

//! DX spots on a phone: the list, the band map, and the sources and filters on a page of their own.

use gpui::{AnyElement, Context, div, px, rgb};

use super::Page;
use super::kit::*;
use crate::cluster::deeds::SpotPart;
use crate::cluster::list;
use crate::cluster::{
    ADDRESS, AGE, ALARM, BAND, CALL, COMMANDS, COUNTRIES, FIND, HAMQTH, LINE, MODE, NODES,
    ON_SCOPE, POTA, PROGRAM, REPORTER, SET, SKIMMERS, SOURCE, SWITCH, WEB, WORTH, WWFF, age,
};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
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
            self.page_line("Look of the list", "", Page::SpotColumns, cx),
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
        content.extend(self.spot_lines(cx));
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
        for name in [WWFF, WEB] {
            content.push(self.switch_line(name, name, cx));
            if self.is_on(name) {
                content.push(words(self.list_words(name).0));
            }
        }
        if self.is_on(WEB) {
            content.push(words(HAMQTH.into()));
        }
        content.push(self.option_line(REPORTER, REPORTER, cx));
        if self.option(REPORTER) != "Off" {
            content.push(words(self.reporter_words().0));
        }
        content.push(caption("Show only").into_any_element());
        content.push(self.option_line("Filter", SET, cx));
        let own = self.cluster.kept.filters.len().to_string();
        content.push(self.page_line("Own filters", own, Page::SpotFilters, cx));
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
            content.push(self.option_line(name, key, cx));
        }
        content.push(
            self.typing_line("Find", FIND, "Callsign, country, park", cx)
                .into_any_element(),
        );
        content.push(
            self.typing_line("Leave out", list::LEFT_OUT, "Q2XYZ, Q3*", cx)
                .into_any_element(),
        );
        content.push(self.switch_line(list::NO_DOUBTFUL, list::NO_DOUBTFUL, cx));
        let new = self.label("New for the logbook", list::WANTS, cx);
        content.push(new.px(px(SIDES)).pt(px(12.0)).into_any_element());
        content.push(self.quick_wants_grid(cx));
        content.push(self.option_line(list::CLICK, list::CLICK, cx));
        for name in [list::KEEP_MODE, list::TURNS, list::SPLITS] {
            content.push(self.switch_line(name, name, cx));
        }
        content.push(
            self.typing_line("Alarm for", ALARM, "Q1ABC, 3Y*", cx)
                .into_any_element(),
        );
        content.push(self.switch_line("Alarm for new countries", COUNTRIES, cx));
        content.push(self.switch_line(ON_SCOPE, ON_SCOPE, cx));
        content.push(self.deed_line("Send a spot", "", cx, Self::open_send_spot));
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

    /// Stays on a screen that has a button for it.
    pub fn open_send_spot(&mut self) {
        let here = [Screen::Spots, Screen::Receive, Screen::Logbook].contains(&self.screen);
        if !here || self.phone.on {
            self.fill_own_spot(None);
            self.show(Screen::Spots);
        }
        self.fill_own_spot(None);
        self.open_spot_part(SpotPart::Send);
        self.edit(CALL);
    }
}
