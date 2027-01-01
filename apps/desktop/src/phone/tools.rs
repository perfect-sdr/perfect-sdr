// SPDX-License-Identifier: MPL-2.0

//! The lists of tools and settings, and the frame around a tool.

use gpui::{AnyElement, Context, div, px};

use super::kit::*;
use super::{Page, Sheet};
use crate::station::*;
use crate::theme::*;
use crate::words::{self, Language, prelude::*, raw};

/// The groups of the settings, with the page behind each line.
pub const SETTINGS: [(&str, &[(&str, &str)]); 5] = [
    (
        "You",
        &[
            ("Callsign and place", "Station"),
            (words::CHOICE, words::CHOICE),
            ("Sync and backup", "Sync"),
        ],
    ),
    (
        "Radio",
        &[
            ("Correction and radio settings", "Radios"),
            (crate::remote::PAGE, crate::remote::PAGE),
            ("Sound", "Audio"),
            ("Bands", crate::bands::PAGE),
            ("Transmit", "Transmit"),
            ("Digital modes", crate::digital::PAGE),
        ],
    ),
    (
        "App",
        &[
            ("Modules in the menu", crate::modules::PAGE),
            ("Appearance and clock", "Display"),
            (crate::waterfall::PAGE, crate::waterfall::PAGE),
            ("Satellites", "Satellites"),
            ("Orbits of satellites", crate::sat::sources::PAGE),
            ("Propagation", "Propagation"),
            ("Recording", "Recording"),
            ("Alarms", crate::cluster::ways::PAGE),
        ],
    ),
    // What steers the app from outside of its window, and what keeps others out of it.
    (
        "Keys and control",
        &[
            ("Keyboard", "Keyboard"),
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            ("Knobs and pads", crate::knobs::PAGE),
            ("Control by other programs", "Control"),
            ("Program lock", crate::lock::PAGE),
        ],
    ),
    (
        "Help",
        &[
            ("Help", "Help"),
            (crate::tried::PAGE, crate::tried::PAGE),
            ("Error log", crate::journal::PAGE),
            ("About", "About"),
        ],
    ),
];

impl Station {
    /// Opens a tool from the list, which is one step back from it.
    fn open_tool(&mut self, screen: Screen) {
        match screen {
            Screen::Digital => self.show_last_digital(),
            screen => self.show(screen),
        }
        self.phone.back = vec![Page::Tools];
    }

    /// What else there is for listening: it is one step away from Listen, so that the page itself stays calm.
    pub fn tools_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("More for listening", None, cx);
        let tool = |picture, name: &'static str, about: &'static str| {
            entry(name)
                .child(icon(picture, 23.0, hue().text))
                .child(two_lines(name, about))
                .child(more(""))
        };
        let screen = |screen: Screen, picture, name, about, cx: &mut Context<Self>| {
            self.has_module(screen).then(|| {
                tool(picture, name, about)
                    .on_click(Self::act(cx, move |s| s.open_tool(screen)))
                    .into_any_element()
            })
        };
        let sheet = |picture, name, about, sheet: Sheet, cx: &mut Context<Self>| {
            tool(picture, name, about)
                .on_click(Self::act(cx, move |s| {
                    if s.has_receiver() {
                        s.show(Screen::Receive);
                        s.open_sheet(sheet);
                    }
                }))
                .into_any_element()
        };
        let mut content = vec![sheet(
            "star",
            "Memories",
            "Saved frequencies, bands, where you were before",
            Sheet::Saved,
            cx,
        )];
        content.extend(screen(
            Screen::Scan,
            "wf",
            "Scan",
            "Find signals in a band",
            cx,
        ));
        content.push(sheet(
            "hist",
            "Rewind",
            "Hear again what was just received",
            Sheet::Rewind,
            cx,
        ));
        content.push(sheet(
            "view",
            "Spectrum and waterfall",
            "Span, colors, what is drawn",
            Sheet::View,
            cx,
        ));
        content.extend(screen(
            Screen::Rotator,
            "dish",
            "Antenna",
            "Turns the antenna",
            cx,
        ));
        let test = "Nothing goes on the air";
        content.extend(screen(Screen::Transmit, "tx", "Test transmitter", test, cx));
        content.push(caption("Record").into_any_element());
        if self.has_recordings_module() {
            content.extend([
                tool("play", "Recordings", "Listen to them again")
                    .on_click(Self::act(cx, Self::show_recordings))
                    .into_any_element(),
                tool("cal", "Plan a recording", "At a time you choose")
                    .on_click(Self::act(cx, Self::plan_recording))
                    .into_any_element(),
            ]);
        }
        content.push(self.switch_line("Record the whole band now", RECORDINGS[1], cx));
        content.push(caption("Set up").into_any_element());
        content.extend([
            self.deed_line("Bands", "", cx, |s| s.open_settings(crate::bands::PAGE)),
            self.deed_line(crate::waterfall::PAGE, "", cx, |s| {
                s.open_settings(crate::waterfall::PAGE)
            }),
            self.deed_line("Transmit", self.setting_value("Transmit"), cx, |s| {
                s.open_settings("Transmit")
            }),
            self.deed_line("Recording", self.setting_value("Recording"), cx, |s| {
                s.open_settings("Recording")
            }),
        ]);
        if self.modules_left_out() > 0 {
            content.extend([
                caption("More").into_any_element(),
                tool("plus", "Other modules", "Those that you left out")
                    .on_click(Self::act(cx, |s| s.open_settings(crate::modules::PAGE)))
                    .into_any_element(),
            ]);
        }
        self.rolls("tools", title, content, cx)
    }

    /// A line in the list of the settings. The one for the language has its English name too, for somebody who cannot read
    /// the others.
    pub fn page_label(name: &'static str) -> gpui::SharedString {
        match name {
            words::CHOICE if words::language() != Language::English => {
                raw(format!("{} ({name})", words::t(name)))
            }
            _ => name.into(),
        }
    }

    /// What a page of the settings is set to.
    pub fn setting_value(&self, page: &str) -> String {
        match page {
            "Station" => {
                let parts = [self.text("Callsign"), self.text("Grid locator")];
                let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
                parts.join(", ")
            }
            words::CHOICE => words::language().name().into(),
            "Sync" => self.sync_short().0,
            crate::cluster::ways::PAGE => self.alarm_count(),
            "Online logs" => self.online_short(),
            "Display" => self.option("Theme").into(),
            crate::modules::PAGE => match self.modules_left_out() {
                0 => "All".into(),
                n => format!("{n} left out"),
            },
            "Recording" => self.option("Audio format").into(),
            "Transmit" => self.microphone_name(),
            "Transceiver" => match self.is_on(crate::transceiver::SWITCH) {
                true => "On".into(),
                false => "Off".into(),
            },
            crate::remote::PAGE => match self.remote_in_use() {
                0 => String::new(),
                _ => "Connected".into(),
            },
            crate::rotor::PAGE => match self.is_on(crate::rotor::SWITCH) {
                true => "On".into(),
                false => "Off".into(),
            },
            crate::knobs::PAGE => match self.is_on(crate::knobs::SWITCH) {
                true => "On".into(),
                false => "Off".into(),
            },
            _ => String::new(),
        }
    }

    pub fn settings_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let search = chip_icon("search", "zoom", false)
            .w(px(HIGH))
            .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                this.open_search(cx);
                cx.notify();
            }));
        let title = self.small_title("You and the app", Some(search), cx);
        let mut content = Vec::new();
        for (group, lines) in SETTINGS {
            // What belongs to a screen is set up there.
            let here = |line: &&(&str, &str)| !super::places::ELSEWHERE.contains(&line.1);
            let lines: Vec<_> = lines.iter().filter(here).collect();
            if lines.is_empty() {
                continue;
            }
            // The sound is the only line of its group that is for the whole app.
            let group = if group == "Radio" { "Sound" } else { group };
            content.push(caption(group).into_any_element());
            for (name, page) in lines {
                let page = *page;
                content.push(
                    entry(*name)
                        .child(div().flex_none().child(Self::page_label(name)))
                        .child(div().flex_1())
                        .child(more(self.setting_value(page)))
                        .on_click(Self::act(cx, move |s| s.open_settings(page)))
                        .into_any_element(),
                );
                if page == "Transceiver" {
                    content.push(self.deed_line("Use the transceiver", "", cx, |s| {
                        s.show_functions();
                    }));
                }
                if page == crate::rotor::PAGE {
                    content.push(self.deed_line("Turn the antenna", "", cx, |s| {
                        s.show(Screen::Rotator);
                        s.phone.back = vec![Page::Settings];
                    }));
                }
            }
        }
        let elsewhere = "What belongs to one screen is set up in that screen.";
        content.push(remark(elsewhere).into_any_element());
        self.rolls("settings", title, content, cx)
    }

    /// The spectrum of the radio a tool works with.
    pub fn spectrum_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let above = !self.phone.cramped;
        let title = above.then(|| {
            let view = flat("view", "View").on_click(Self::act(cx, Self::open_view));
            self.small_title("Spectrum", Some(view), cx)
        });
        let area = (area.0, area.1 - if above { 50.0 } else { 0.0 });
        let content = self.signal_page(area, cx);
        column()
            .flex_1()
            .min_h_0()
            .children(title)
            .child(content)
            .into_any_element()
    }

    pub fn show_functions(&mut self) {
        self.show(Screen::Rig);
        self.phone.back = vec![Page::Settings];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_set_up_elsewhere_is_a_page_of_the_settings() {
        for page in crate::phone::places::ELSEWHERE {
            assert!(
                SETTINGS.iter().any(|g| g.1.iter().any(|l| l.1 == page)),
                "{page}"
            );
        }
    }

    #[test]
    fn every_page_of_the_settings_is_in_the_list() {
        for page in crate::dialogs::PAGES {
            let there = SETTINGS.iter().any(|g| g.1.iter().any(|l| l.1 == page));
            let inside = crate::set_up::INSIDE.contains(&page);
            assert!(there != inside, "{page}");
        }
    }
}
