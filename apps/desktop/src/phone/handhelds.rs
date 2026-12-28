// SPDX-License-Identifier: MPL-2.0

//! The handheld radio on a phone: which channel fits now, its channels, and the rest on pages of their own. What it does
//! is in [`crate::handheld`].

use gpui::{AnyElement, Context, SharedString, div, px, rgb};
use perfect_sdr_handheld::SETTINGS;

use super::Page;
use super::kit::*;
use crate::handheld::{
    ADDRESS, BROAD, CALLED, FIRST, LABEL, POWER, RECEIVE, RECEIVE_TONE, SATELLITE, SCANNED, SEND,
    SEND_TONE, WIDTH, backup_words, deed, shown,
};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

impl Station {
    pub fn handhelds_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Handhelds", None, cx);
        let busy = self.handheld.is_busy();
        let wrong = self.handheld.problem.is_some() && !busy;
        let mut content = vec![
            remark(self.handheld_words())
                .when(wrong, |d| d.text_color(rgb(hue().transmit_text)))
                .into_any_element(),
        ];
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
                    content.push(self.deed_line("Undo the changes", "", cx, Self::undo_handheld));
                }
            }
        }
        content.push(caption("Satellites").into_any_element());
        content.push(self.option_line("Satellite", SATELLITE, cx));
        content.push(self.deed_line(
            "Make the channels",
            "",
            cx,
            deed("Put the satellite into the handheld"),
        ));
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
        content.push(caption("Memory").into_any_element());
        let backups = self.handheld_backups().len().to_string();
        content.push(self.page_line("Backups", backups, Page::HandheldBackups, cx));
        content.push(self.page_line("Radio and connection", "", Page::HandheldOptions, cx));
        content.push(self.plus_line("New channel", cx, |s| {
            s.new_channel();
        }));
        let changes = self.handheld.changes();
        let channels = self.handheld.wanted().map(|i| i.channels().collect());
        let channels: Vec<_> = channels.unwrap_or_default();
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
        self.rolls("handheld", title, content, cx)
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
        let backups = self.handheld_backups().iter().take(60).enumerate();
        content.extend(backups.map(|(i, path)| {
            let (time, label) = backup_words(path);
            let (open, back) = (path.clone(), path.clone());
            entry(("backup", i))
                .cursor_default()
                .child(two_lines(raw(label), time))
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
        let title = self.small_title("Radio and connection", None, cx);
        let port = if crate::MOBILE {
            "192.168.1.30:4001"
        } else {
            "The cable"
        };
        let mut content = vec![
            self.typing_line("Port", ADDRESS, port, cx)
                .into_any_element(),
            self.typing_line("Name of the radio", LABEL, "UV-5R", cx)
                .into_any_element(),
        ];
        if crate::MOBILE {
            content.push(
                remark("A phone cannot use the programming cable. Connect the radio to a computer, or to a box that puts a serial port into the network. What fits when in a pass is shown here all the same.")
                    .into_any_element(),
            );
        }
        content.push(caption("Satellites").into_any_element());
        content.push(self.option_line(WIDTH, WIDTH, cx));
        content.push(self.typing_line(FIRST, FIRST, "100", cx).into_any_element());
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
