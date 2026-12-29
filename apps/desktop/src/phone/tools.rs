// SPDX-License-Identifier: MPL-2.0

//! The lists of tools and settings, and the frame around a tool.

use gpui::{AnyElement, Context, div, px};

use super::kit::*;
use super::{Page, Sheet};
use crate::station::*;
use crate::theme::*;
use crate::words::{self, Language, prelude::*, raw};

/// The groups of the settings, with the page behind each line.
pub const SETTINGS: [(&str, &[(&str, &str)]); 4] = [
    (
        "You",
        &[
            ("Callsign and place", "Station"),
            (words::CHOICE, words::CHOICE),
            ("Sync and backup", "Sync"),
            ("Online logs", "Online logs"),
            ("Callbook and countries", crate::lookup::PAGE),
        ],
    ),
    (
        "Radio",
        &[
            ("Correction and radio settings", "Radios"),
            (crate::remote::PAGE, crate::remote::PAGE),
            ("Sound", "Audio"),
            ("Transceiver", "Transceiver"),
            ("Morse and RTTY keyer", crate::transceiver::keyer::PAGE),
            ("Bands", crate::bands::PAGE),
            ("Rotator", crate::rotor::PAGE),
            ("Transmit", "Transmit"),
            ("Digital modes", crate::digital::PAGE),
        ],
    ),
    (
        "App",
        &[
            ("Modules in the menu", crate::modules::PAGE),
            ("Appearance", "Display"),
            (crate::waterfall::PAGE, crate::waterfall::PAGE),
            (crate::clock_check::PAGE, crate::clock_check::PAGE),
            ("Satellites", "Satellites"),
            ("Orbits of satellites", crate::sat::sources::PAGE),
            ("Propagation", "Propagation"),
            ("Recording", "Recording"),
            ("Alarms", crate::cluster::ways::PAGE),
        ],
    ),
    (
        "Help",
        &[
            ("Help", "Help"),
            (crate::tried::PAGE, crate::tried::PAGE),
            ("Error log", crate::journal::PAGE),
            ("Control by other programs", "Control"),
            ("Keyboard", "Keyboard"),
            ("Program lock", crate::lock::PAGE),
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            ("Knobs and pads", crate::knobs::PAGE),
            ("About", "About"),
        ],
    ),
];

impl Station {
    /// Opens a tool from the list, which is one step back from it.
    fn open_tool(&mut self, screen: Screen) {
        self.show(screen);
        self.phone.back = vec![Page::Tools];
    }

    pub fn tools_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.large_title("Tools", [], cx);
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
        let mut content = vec![caption("Receive").into_any_element()];
        content.extend(
            [
                (Screen::Scan, "wf", "Scan", "Find signals in a band"),
                (Screen::Spots, "tag", "DX spots", "Who is on the air where"),
                (
                    Screen::Sstv,
                    "sstv",
                    "SSTV pictures",
                    "Pictures sent by radio",
                ),
                (
                    Screen::Ft8,
                    "ft8",
                    "FT8 and FT4",
                    "Short messages from far away",
                ),
                (
                    Screen::Digital,
                    "data",
                    "Digital modes",
                    "Text by PSK31, RTTY and Morse",
                ),
                (
                    Screen::Weather,
                    "weather",
                    "Weather",
                    "Pictures from weather satellites",
                ),
                (Screen::Rotator, "dish", "Rotator", "Turns the antenna"),
                (
                    Screen::Handhelds,
                    "handheld",
                    "Handhelds",
                    "What is in your handheld radios",
                ),
                (
                    Screen::Propagation,
                    "map",
                    "Propagation",
                    "Which bands are open now",
                ),
            ]
            .into_iter()
            .filter_map(|(to, picture, name, about)| screen(to, picture, name, about, cx)),
        );
        content.push(
            tool("hist", "Rewind", "Hear again what was just received")
                .on_click(Self::act(cx, |s| {
                    if s.has_receiver() {
                        s.show(Screen::Receive);
                        s.open_sheet(Sheet::Rewind);
                    }
                }))
                .into_any_element(),
        );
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
        let log = [
            (
                Screen::Cards,
                "qsl",
                "QSL cards",
                "Make, print and mark them",
            ),
            (
                Screen::Awards,
                "award",
                "Awards",
                "Countries, zones, parks, and who is who",
            ),
            (
                Screen::Online,
                "cloud",
                "Online logs",
                "LoTW, eQSL, QRZ and others",
            ),
        ];
        let log = log.map(|(to, picture, name, about)| screen(to, picture, name, about, cx));
        let mut log = log.into_iter().flatten().peekable();
        if log.peek().is_some() {
            content.push(caption("Logbook").into_any_element());
            content.extend(log);
        }
        let about = "Your radio, on the screen";
        if let Some(rig) = screen(Screen::Rig, "radio", "Transceiver", about, cx) {
            content.extend([caption("Your radio").into_any_element(), rig]);
        }
        let about = "Your radio at home, from anywhere";
        if let Some(far) = screen(Screen::Stations, "station", "Stations", about, cx) {
            content.extend([caption("Somewhere else").into_any_element(), far]);
        }
        let about = "Nets, contests and reminders";
        if let Some(plan) = screen(Screen::Calendar, "cal", "Calendar", about, cx) {
            content.extend([caption("Appointments").into_any_element(), plan]);
        }
        let about = "What to say, and when it counts";
        if let Some(guide) = screen(Screen::Guide, "guide", "Contact guide", about, cx) {
            content.extend([caption("For beginners").into_any_element(), guide]);
        }
        let test = "Nothing goes on the air";
        if let Some(test) = screen(Screen::Transmit, "tx", "Test transmitter", test, cx) {
            content.extend([caption("Transmit").into_any_element(), test]);
        }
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
        let title = self.large_title("Settings", [search], cx);
        let radios = match self.radios.len() {
            0 => "None connected".to_string(),
            n => format!("{n} connected"),
        };
        let mut content = Vec::new();
        for (group, lines) in SETTINGS {
            content.push(caption(group).into_any_element());
            if group == "Radio" {
                content.push(self.deed_line("Radios", radios.clone(), cx, |s| {
                    s.dialog = Some(Dialog::Radios)
                }));
            }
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
    fn every_page_of_the_settings_is_in_the_list() {
        for page in crate::dialogs::PAGES {
            let there = SETTINGS.iter().any(|g| g.1.iter().any(|l| l.1 == page));
            assert!(there, "{page}");
        }
    }
}
