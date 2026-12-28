// SPDX-License-Identifier: MPL-2.0

//! The handheld radios on a phone: the list of them, and for each one what is in it, with the rest on pages of their own.
//! What it does is in [`crate::handheld`].

use gpui::{AnyElement, Context, SharedString, div, px, rgb};
use perfect_sdr_handheld::SETTINGS;

use super::Page;
use super::kit::*;
use crate::handheld::{
    ADDRESS, BATTERY, BROAD, CALLED, CODE, FIRST, KIND, LABEL, LEVEL, MODEL, NOTE, PLACE, POWER,
    Part, RECEIVE, RECEIVE_TONE, SATELLITE, SCANNED, SEND, SEND_TONE, SERIAL, WIDTH, backup_words,
    battery_sign, deed, picture, shown,
};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// Nobody has looked at the battery yet.
const LEVEL_UNKNOWN: &str = crate::handheld::LEVELS[0];

impl Station {
    /// The list of the radios.
    pub fn handhelds_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Handhelds", None, cx);
        let time = now();
        let mut content: Vec<AnyElement> = Vec::new();
        if self.handhelds().is_empty() {
            content.push(
                remark("Each radio gets a number for its sticker. What is in it, its backups, its settings and its battery stay with it here.")
                    .into_any_element(),
            );
        }
        for radio in self.handhelds() {
            let id = radio.id.clone();
            let below = match self.has_waiting_changes(&id) {
                true => "Not written yet".to_string(),
                false => match radio.content() {
                    words if words.is_empty() => raw(radio.model()).to_string(),
                    words => words,
                },
            };
            content.push(
                entry(SharedString::from(format!("handheld {id}")))
                    .py(px(8.0))
                    .child(picture(radio.kind(), 72.0))
                    .child(two_lines(raw(radio.words()), below))
                    .child(battery_sign(radio.level()))
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| match s.choose_handheld(&id) {
                        Ok(()) => s.open_page(Page::Handheld),
                        Err(e) => s.say(e),
                    }))
                    .into_any_element(),
            );
        }
        content.push(self.plus_line("Add a handheld", cx, Self::add_handheld_here));
        if self.handhelds().iter().any(|o| o.level() != LEVEL_UNKNOWN) {
            content.push(caption("Battery").into_any_element());
            for radio in self.handhelds() {
                let words = radio.battery_words(time);
                content.push(self.fact_line(raw(radio.words()), LEVEL, words, cx));
            }
        }
        self.rolls("handhelds", title, content, cx)
    }

    /// Opens the chosen radio where the list is a page of its own.
    pub fn open_handheld_page(&mut self) {
        if self.phone.on {
            self.open_page(match self.handheld.part {
                Part::Details => Page::HandheldDetails,
                Part::Satellites => Page::HandheldSky,
                _ => Page::Handheld,
            });
        }
    }

    /// The chosen radio.
    pub fn handheld_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(radio) = self.chosen_handheld().cloned() else {
            return self.handhelds_page(cx);
        };
        let title = self.small_title(raw(radio.words()), None, cx);
        let time = now();
        let busy = self.handheld.is_busy();
        let wrong = self.handheld.problem.is_some() && !busy;
        let about = [radio.model(), radio.place()].map(raw);
        let mut content = vec![
            row()
                .px(px(SIDES))
                .py(px(10.0))
                .gap(px(18.0))
                .child(picture(radio.kind(), 132.0))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.0))
                        .children(about.into_iter().filter(|t| !t.is_empty()).map(dim))
                        .child(bold(radio.content()))
                        .child(
                            row()
                                .gap(px(9.0))
                                .child(battery_sign(radio.level()))
                                .child(radio.battery_words(time)),
                        ),
                )
                .into_any_element(),
            self.deed_line("Charged today", "", cx, deed("Charged today")),
            self.option_line(LEVEL, LEVEL, cx),
        ];
        if radio.is_known() {
            content.push(caption("Radio on the cable").into_any_element());
            content.push(
                remark(self.handheld_words())
                    .when(wrong, |d| d.text_color(rgb(hue().transmit_text)))
                    .into_any_element(),
            );
            if self.shows_backup() {
                content.push(self.deed_line("Back to the radio", "Backup", cx, |s| {
                    let id = s.handheld.radio.clone().unwrap_or_default();
                    let done = s.choose_handheld(&id);
                    s.or_say(done);
                }));
            }
            match self.handheld.progress() {
                Some((_, done)) => {
                    content.push(
                        div()
                            .px(px(SIDES))
                            .child(bar(done, crate::handheld::FITS))
                            .into_any_element(),
                    );
                    content.push(self.deed_line("Stop", "", cx, Self::stop_handheld));
                }
                None => {
                    content.push(self.deed_line("Read", "", cx, deed("Read the handheld")));
                    if self.handheld.is_changed() {
                        let write = deed("Write to the handheld");
                        content.push(self.deed_line("Write", "Changed", cx, write));
                        let undo = Self::undo_handheld;
                        content.push(self.deed_line("Undo the changes", "", cx, undo));
                    }
                }
            }
        }
        content.push(caption("This radio").into_any_element());
        content.push(self.page_line("Details", "", Page::HandheldDetails, cx));
        if radio.is_known() {
            let backups = self.backups_of_handheld(true).len().to_string();
            content.push(self.page_line("Satellites", "", Page::HandheldSky, cx));
            content.push(self.page_line("Backups", backups, Page::HandheldBackups, cx));
            content.push(self.page_line("Settings and files", "", Page::HandheldOptions, cx));
            content.push(caption("Channels").into_any_element());
            content.push(self.plus_line("New channel", cx, |s| {
                s.new_channel();
            }));
            content.extend(self.handheld_channel_lines(cx));
        }
        self.rolls("handheld", title, content, cx)
    }

    fn handheld_channel_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let changes = self.handheld.changes();
        let channels = self.handheld.wanted().map(|i| i.channels().collect());
        let channels: Vec<_> = channels.unwrap_or_default();
        let mut content = Vec::new();
        for (number, channel) in channels {
            let c = shown(&channel);
            let mark = if changes.contains(&number) {
                "\u{2022} "
            } else {
                ""
            };
            let name = match c.name.as_str() {
                "" => "No name".into(),
                name => raw(name),
            };
            let below = match c.tones.is_empty() {
                true => c.send,
                false => format!("{}, {}", c.send, c.tones),
            };
            content.push(
                entry(("channel", number))
                    .child(dim(format!("{mark}{number}")).flex_none().w(px(40.0)))
                    .child(two_lines(name, below))
                    .child(bold(c.receive).flex_none())
                    .on_click(Self::act(cx, move |s| {
                        s.choose_channel(number);
                    }))
                    .into_any_element(),
            );
        }
        content
    }

    /// Channels for a satellite, and which one fits when.
    pub fn handheld_sky_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Satellites", None, cx);
        let mut content = vec![
            self.option_line("Satellite", SATELLITE, cx),
            self.option_line(WIDTH, WIDTH, cx),
            self.typing_line(FIRST, FIRST, "100", cx).into_any_element(),
            self.deed_line(
                "Make the channels",
                "",
                cx,
                deed("Put the satellite into the handheld"),
            ),
        ];
        let time = now();
        match &self.handheld.timetable {
            None => content.push(remark(self.no_timetable_words()).into_any_element()),
            Some(table) => {
                let when = format!(
                    "{} to {} UTC, {:.0}° high",
                    &clock_at(table.rise)[..5],
                    &clock_at(table.set)[..5],
                    table.highest
                );
                content.push(caption("Channel in the pass").into_any_element());
                content.push(remark(when).into_any_element());
                for turn in table.rows.iter().flatten() {
                    let line = Self::turn_line(turn, time).px(px(SIDES));
                    content.push(line.into_any_element());
                }
            }
        }
        self.rolls("handheld sky", title, content, cx)
    }

    /// What is written down about the radio.
    pub fn handheld_details_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Details", None, cx);
        let mut content: Vec<AnyElement> = [
            ("Code", CODE, "001"),
            ("Name of the radio", LABEL, "Red one"),
            ("Model", MODEL, "UV-5R Plus"),
            ("Serial number", SERIAL, ""),
            ("Battery in it", BATTERY, "BL-5, 1800 mAh"),
            ("Where it is", PLACE, "In the car"),
            ("Note", NOTE, ""),
        ]
        .into_iter()
        .map(|(label, name, empty)| self.typing_line(label, name, empty, cx).into_any_element())
        .collect();
        content.push(self.option_line("Kind", KIND, cx));
        content.push(self.deed_line("Take out of the list", "", cx, |s| {
            if let Some(id) = s.handheld.radio.clone() {
                s.go_back();
                s.ask(crate::records::Ask::RemoveHandheld(id));
            }
        }));
        self.rolls("handheld details", title, content, cx)
    }

    /// The form for a channel is a page of its own here. On a larger screen it is beside the list.
    pub fn open_channel_page(&mut self) {
        if self.phone.on {
            self.open_page(Page::HandheldChannel);
        }
    }

    pub fn handheld_channel_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let name = match self.handheld.chosen {
            Some(number) => format!("Channel {number}"),
            None => "Channel".into(),
        };
        let title = self.small_title(name, None, cx);
        let mut content: Vec<AnyElement> = [
            ("Name", CALLED, "CALL 2"),
            ("Receive, MHz", RECEIVE, "145.500"),
            ("Send, MHz", SEND, "Receives only"),
            ("Tone it sends", SEND_TONE, "None"),
            ("Tone it waits for", RECEIVE_TONE, "None"),
        ]
        .into_iter()
        .map(|(label, name, empty)| self.typing_line(label, name, empty, cx).into_any_element())
        .collect();
        content.extend([POWER, BROAD, SCANNED].map(|name| self.option_line(name, name, cx)));
        content.push(self.deed_line("Use", "", cx, |s| match s.save_channel() {
            Ok(()) => s.go_back(),
            Err(e) => s.say(e),
        }));
        content.push(self.deed_line("Delete", "", cx, |s| {
            s.delete_chosen_channel();
            s.go_back();
        }));
        self.rolls("handheld channel", title, content, cx)
    }

    pub fn handheld_backups_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Backups", None, cx);
        let mut content = vec![
            remark("Saved every time a radio is read, and before it is written.")
                .into_any_element(),
        ];
        // Those of no radio come last.
        let own = self.backups_of_handheld(true).into_iter();
        let backups = own.chain(self.backups_of_handheld(false));
        let backups = backups.take(60).enumerate();
        content.extend(backups.map(|(i, path)| {
            let (time, label) = backup_words(path);
            let (open, back) = (path.clone(), path.clone());
            entry(("backup", i))
                .cursor_default()
                .child(two_lines(time, raw(label)))
                .child(
                    chip(("open backup", i), "Show", false).on_click(Self::act(cx, move |s| {
                        let done = s.open_handheld_backup(&open);
                        if done.is_ok() {
                            s.go_back();
                        }
                        s.or_say(done);
                    })),
                )
                .child(
                    chip(("put back", i), "Put back", false)
                        .on_click(Self::act(cx, move |s| s.ask_restore_handheld(back.clone()))),
                )
                .into_any_element()
        }));
        self.rolls("handheld backups", title, content, cx)
    }

    pub fn handheld_options_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Settings and files", None, cx);
        let port = if crate::MOBILE {
            "192.168.1.30:4001"
        } else {
            "The cable"
        };
        let mut content = vec![
            self.typing_line("Port", ADDRESS, port, cx)
                .into_any_element(),
        ];
        if crate::MOBILE {
            content.push(
                remark("A phone cannot use the programming cable. Connect the radio to a computer, or to a box that puts a serial port into the network. What fits when in a pass is shown here all the same.")
                    .into_any_element(),
            );
        }
        content.push(caption("Files").into_any_element());
        content.push(self.deed_line("Import channels", "", cx, deed("Import channels")));
        content.push(self.deed_line("Export channels", "", cx, deed("Export channels")));
        content.push(caption("Radio settings").into_any_element());
        match self.handheld.wanted() {
            None => content.push(remark("Read the handheld first").into_any_element()),
            Some(image) => content.extend(SETTINGS.iter().map(|setting| {
                let value = image.setting(setting).unwrap_or("Unknown");
                entry(SharedString::from(setting.name))
                    .child(div().flex_1().child(setting.name))
                    .child(more(value))
                    .on_click(Self::act(cx, move |s| {
                        s.step_handheld_setting(setting, false)
                    }))
                    .into_any_element()
            })),
        }
        self.rolls("handheld options", title, content, cx)
    }
}
