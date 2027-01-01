// SPDX-License-Identifier: MPL-2.0

//! DX spots on a phone: what one looks for and who could be heard, and the sources and filters on a page of their own.

use gpui::{AnyElement, Context, div, px, rgb};

use super::Page;
use super::kit::*;
use crate::cluster::console::{TABLE, VIEW};
use crate::cluster::deeds::SpotPart;
use crate::cluster::easy::SOURCES;
use crate::cluster::list;
use crate::cluster::plain;
use crate::cluster::{
    AGE, ALARM, BAND, CALL, COUNTRIES, FIND, HAMQTH, MODE, ON_SCOPE, POTA, PROGRAM, REPORTER, SET,
    SKIMMERS, SOURCE, SWITCH, WEB, WORTH, age,
};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

impl Station {
    pub fn spots_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(instead) = self.spots_instead_phone(cx) {
            return instead;
        }
        let options = chip_icon("spot options", "dsp", false)
            .named("Sources and filters")
            .on_click(Self::act(cx, |s| s.open_page(Page::SpotOptions)));
        let alarms = chip_icon("spot alarm settings", "sound", false)
            .named("Alarms")
            .on_click(Self::act(cx, |s| {
                s.open_settings(crate::cluster::ways::PAGE)
            }));
        let title = self.large_title("DX spots", [alarms, options], cx);
        if self.is_new_to_spots() {
            let content = self.first_look_lines(cx);
            return self.rolls("spots", title, content, cx);
        }
        let inside = || row().flex_none().px(px(12.0)).py(px(5.0)).gap(px(6.0));
        let mut content = vec![
            inside()
                .children(self.aim_tiles(false, cx))
                .into_any_element(),
            self.band_strip(cx),
            self.spot_mode_strip(cx),
        ];
        content.extend(self.silence_words().map(|w| remark(w).into_any_element()));
        if self.shows_who_hears() {
            let heard = self.hearers();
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
        content.extend(match self.option(VIEW) {
            TABLE => self.spot_lines(cx),
            _ => self.easy_lines(cx),
        });
        self.rolls("spots", title, content, cx)
    }

    /// What a spot is and one button to begin with, for somebody who never turned on a source.
    fn first_look_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let text = |words: &'static str| {
            div()
                .flex_none()
                .px(px(SIDES))
                .py(px(6.0))
                .text_size(px(16.0))
                .line_height(px(23.0))
                .text_color(rgb(hue().text_soft))
                .child(words)
                .into_any_element()
        };
        let begin = large_button("begin spots", plain::BEGIN, true)
            .on_click(Self::act(cx, Self::begin_spots));
        vec![
            bold(plain::WELCOME)
                .flex_none()
                .px(px(SIDES))
                .pt(px(8.0))
                .text_size(px(22.0))
                .line_height(px(28.0))
                .text_color(rgb(hue().text_strong))
                .into_any_element(),
            text(plain::WHAT),
            text(plain::HOW),
            div()
                .flex_none()
                .px(px(12.0))
                .py(px(8.0))
                .child(self.example_spot())
                .into_any_element(),
            row()
                .flex_none()
                .px(px(SIDES))
                .pt(px(10.0))
                .child(begin)
                .into_any_element(),
            remark(plain::HARMLESS).into_any_element(),
            self.page_line("Sources and filters", "", Page::SpotOptions, cx),
        ]
    }

    /// The bands with how much is going on there.
    fn band_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.option(BAND);
        let all = chip("all bands", "All bands", chosen == "All")
            .on_click(Self::act(cx, |s| s.set_option(BAND, "All")));
        let bands = self.action().into_iter().filter(|b| b.1 > 0);
        let bands = bands.map(|(band, count)| {
            let name = perfect_sdr_cluster::BANDS[band].name;
            let on = chosen == name;
            let color = match on {
                true => hue().selected_text,
                false => hue().text_dim,
            };
            chip(("spot band", band), name, on)
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::NORMAL)
                        .text_color(rgb(color))
                        .child(count.to_string()),
                )
                .named(format!("{name}, {count} spots"))
                .on_click(Self::act(cx, move |s| s.choose_band(band)))
        });
        let bands: Vec<_> = std::iter::once(all).chain(bands).collect();
        strip("spot bands", bands).into_any_element()
    }

    /// Voice, Morse code or what a computer reads.
    fn spot_mode_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.option(MODE);
        let modes = Self::entries(MODE)
            .into_iter()
            .enumerate()
            .map(|(i, mode)| {
                let label = crate::cluster::easy::mode_choice_words(mode);
                chip(("spot mode", i), label, mode == chosen)
                    .on_click(Self::act(cx, move |s| s.set_option(MODE, mode)))
            });
        let modes: Vec<_> = modes.collect();
        strip("spot modes", modes).into_any_element()
    }

    /// Where spots come from and which are shown.
    pub fn spot_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Sources and filters", None, cx);
        let words = |text: String| remark(text).into_any_element();
        let mut content = vec![
            caption("Show as").into_any_element(),
            self.view_strip(cx),
            caption("Sources").into_any_element(),
        ];
        for (key, name, about) in SOURCES {
            content.push(self.switch_line(name, key, cx));
            let state = match (self.is_on(key), key) {
                (false, _) => vec![about.to_string()],
                (_, SWITCH) => self.node_states().into_iter().map(|s| s.0).collect(),
                (_, POTA) => vec![self.pota_words().0],
                (_, WEB) => vec![self.spot_list_words(key).0, HAMQTH.into()],
                _ => vec![self.spot_list_words(key).0],
            };
            content.extend(state.into_iter().map(words));
        }
        content.extend(self.connection_heading().map(words));
        content.push(self.nodes_line(cx));
        content.push(self.switch_line(SKIMMERS, SKIMMERS, cx));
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
        content.push(self.alarms_line(cx));
        content.push(self.switch_line(ON_SCOPE, ON_SCOPE, cx));
        content.extend(self.map_lines(cx));
        content.push(self.page_line("Band map", "", Page::SpotMap, cx));
        content.push(self.page_line("Look of the list", "", Page::SpotColumns, cx));
        content.push(self.deed_line("Send a spot", "", cx, Self::open_send_spot));
        content.push(caption("").into_any_element());
        self.rolls("spot options", title, content, cx)
    }

    /// Opens the page where a spot can be sent and the node is chosen.
    pub fn open_cluster(&mut self) {
        self.show(Screen::Spots);
        match self.tablet.on {
            true => self.tablet.open(crate::tablet::Sheet::Cluster),
            false => self.open_page(Page::SpotNodes),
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
