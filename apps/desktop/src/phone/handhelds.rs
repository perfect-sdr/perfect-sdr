// SPDX-License-Identifier: MPL-2.0

//! The handheld radios on a phone: the list of them, and for each one what is in it, with the rest on pages of their own.
//! What it does is in [`crate::handheld`].

use gpui::{AnyElement, Context, Div, SharedString, div, px, rgb};
use perfect_sdr_handheld::Family;

use super::Page;
use super::kit::*;
use crate::handheld::{
    ADDRESS, CALLED, CODE, FIND, FIRST, FITS, LABEL, Line, MODEL, NOTE, PLACE, Part, RECEIVE,
    RECEIVE_TONE, SATELLITE, SEND, SEND_TONE, SERIAL, WIDTH, backup_words, channel_choices, deed,
    family_of, mhz, models_like, picture, shown,
};
use crate::orbit::compass;
use crate::station::*;
use crate::tablet::handheld_sky::compass_word;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// One line for a part of the pass.
fn turn_line(line: &Line, time: f64) -> Div {
    let turn = &line.turn;
    let on = (turn.from..turn.until).contains(&time);
    let color = if on { FITS } else { hue().text_strong };
    let send = turn.send.map(|s| format!("Talk {}", mhz(s)));
    let listen = format!("Listen {}", mhz(turn.receive));
    row()
        .px(px(SIDES))
        .py(px(7.0))
        .gap(px(12.0))
        .border_b_1()
        .border_color(rgb(hue().line))
        .when(on, |d| d.bg(rgb(hue().button)))
        .children(turn.there.then(|| {
            bold(turn.channel.to_string())
                .flex_none()
                .w(px(46.0))
                .text_size(px(22.0))
                .text_color(rgb(color))
        }))
        .child(
            column()
                .flex_1()
                .min_w_0()
                .child(bold(listen).text_color(rgb(color)))
                .children(send.map(dim)),
        )
        .child(
            column()
                .flex_none()
                .items_end()
                .child(bold(clock_at(turn.from)).text_color(rgb(color)))
                .child(dim(format!(
                    "{:.0}° {}",
                    line.elevation,
                    compass_word(compass(line.azimuth))
                ))),
        )
}

impl Station {
    /// The list of the radios.
    pub fn handhelds_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Handhelds", None, cx);
        let mut content: Vec<AnyElement> = Vec::new();
        if self.handhelds().is_empty() {
            content.push(
                remark("Each radio gets a number for its sticker. What is in it, its backups and its settings stay with it here.")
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
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| match s.choose_handheld(&id) {
                        Ok(()) => s.open_page(Page::Handheld),
                        Err(e) => s.say(e),
                    }))
                    .into_any_element(),
            );
        }
        content.push(self.plus_line("Add a handheld", cx, Self::add_handheld_here));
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
                        .child(bold(radio.content())),
                )
                .into_any_element(),
        ];
        if radio.is_known() {
            content.push(caption("Radio on the cable").into_any_element());
            content.push(
                remark(self.handheld_words())
                    .when(wrong, |d| d.text_color(rgb(hue().transmit_text)))
                    .into_any_element(),
            );
            if let Some(hint) = self.handheld_hint() {
                content.push(remark(hint).into_any_element());
            }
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
                            .child(bar(done, FITS))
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
        let choose = Self::choose_handheld_kind;
        content.push(caption("This radio").into_any_element());
        content.push(self.deed_line("Maker and model", radio.kind(), cx, choose));
        content.push(self.page_line("Details", "", Page::HandheldDetails, cx));
        content.push(self.page_line("Satellites", "", Page::HandheldSky, cx));
        if radio.is_known() {
            let backups = self.backups_of_handheld(true).len().to_string();
            content.push(self.page_line("Backups", backups, Page::HandheldBackups, cx));
            content.push(self.page_line("Settings and files", "", Page::HandheldOptions, cx));
        }
        let delete = Self::ask_remove_handheld;
        content.push(self.deed_line("Delete the handheld", "", cx, delete));
        if radio.is_known() {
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

    /// The next passes, which channel fits when in the chosen one, and the guide for outside.
    pub fn handheld_sky_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Satellites", None, cx);
        let time = now();
        let mut content = vec![self.option_line("Satellite", SATELLITE, cx)];
        let shown = self.handheld.timetable.as_ref().map(|t| t.pass);
        match shown {
            None => content.push(remark(self.no_timetable_words()).into_any_element()),
            Some(pass) => {
                content.push(
                    row()
                        .px(px(SIDES))
                        .py(px(8.0))
                        .gap(px(10.0))
                        .child(
                            chip("Guide through the pass", "Start", MAIN)
                                .flex_1()
                                .on_click(Self::act(cx, deed("Guide through the pass"))),
                        )
                        .child(
                            chip("Print the channels of the pass", "Print", false)
                                .on_click(Self::act(cx, deed("Print the channels of the pass"))),
                        )
                        .into_any_element(),
                );
                let wait = bold(self.handheld_wait(&pass, time)).px(px(SIDES));
                content.push(wait.into_any_element());
                content.push(remark(self.handheld_day(&pass)).into_any_element());
                content.push(
                    div()
                        .px(px(SIDES))
                        .child(self.handheld_chart(time).h(px(150.0)))
                        .into_any_element(),
                );
                if let Some(signals) = self.handheld_rows(cx) {
                    let line = row().px(px(SIDES)).py(px(6.0)).child(signals);
                    content.push(line.into_any_element());
                }
                for line in self.handheld_lines(self.handheld_turns()) {
                    content.push(turn_line(&line, time).into_any_element());
                }
            }
        }
        content.push(caption("Next passes").into_any_element());
        for (i, pass) in self.handheld_passes().iter().enumerate() {
            let pass = *pass;
            let on = shown.is_some_and(|s| s.is_same(&pass));
            content.push(
                self.handheld_pass_line(&pass)
                    .id(("handheld pass", i))
                    .px(px(SIDES))
                    .cursor_pointer()
                    .pressed(on)
                    .when(on, |d| d.bg(rgb(hue().button)))
                    .on_click(Self::act(cx, move |s| s.choose_handheld_pass(pass)))
                    .into_any_element(),
            );
        }
        if self.chosen_handheld().is_some_and(|radio| radio.is_known()) {
            content.push(caption("In the memory of the radio").into_any_element());
            content.push(self.option_line(WIDTH, WIDTH, cx));
            content.push(self.typing_line(FIRST, FIRST, "100", cx).into_any_element());
            let make = deed("Put the satellite into the handheld");
            content.push(self.deed_line("Make the channels", "", cx, make));
        }
        self.rolls("handheld sky", title, content, cx)
    }

    /// The same as on a tablet, over the whole phone.
    pub fn handheld_guide_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .px(px(SIDES))
            .py(px(10.0))
            .child(self.handheld_guide(cx))
            .into_any_element()
    }

    /// All kinds of handheld radios.
    pub fn handheld_models_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Maker and model", None, cx);
        let now = self.chosen_handheld().map(|radio| radio.kind());
        let find = self.typing_line(FIND, FIND, "Yaesu FT-60", cx);
        let mut content = vec![find.into_any_element()];
        for kind in models_like(self.text(FIND)) {
            content.push(
                entry(SharedString::from(format!("model {kind}")))
                    .pressed(now == Some(kind))
                    .when(now == Some(kind), |d| d.bg(rgb(hue().button)))
                    .child(picture(kind, 58.0))
                    .child(div().flex_1().min_w_0().child(kind))
                    .children(family_of(kind).map(|_| more("With cable")))
                    .on_click(Self::act(cx, move |s| s.take_handheld_kind(kind)))
                    .into_any_element(),
            );
        }
        self.rolls("handheld models", title, content, cx)
    }

    /// What is written down about the radio.
    pub fn handheld_details_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Details", None, cx);
        let mut content: Vec<AnyElement> = [
            ("Code", CODE, "001"),
            ("Name of the radio", LABEL, "Red one"),
            ("Exact name", MODEL, "As on the label"),
            ("Serial number", SERIAL, ""),
            ("Where it is", PLACE, "In the car"),
            ("Note", NOTE, ""),
        ]
        .into_iter()
        .map(|(label, name, empty)| self.typing_line(label, name, empty, cx).into_any_element())
        .collect();
        let radio = self.chosen_handheld();
        let kind = radio.map_or("", |radio| radio.kind());
        let choose = Self::choose_handheld_kind;
        content.push(self.deed_line("Maker and model", kind, cx, choose));
        let delete = Self::ask_remove_handheld;
        content.push(self.deed_line("Delete the handheld", "", cx, delete));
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
        let image = self.handheld.wanted();
        let family = image.map_or(Family::default(), |i| i.family());
        let mut content: Vec<AnyElement> = [
            ("Name", CALLED, "CALL 2"),
            ("Receive, MHz", RECEIVE, "145.500"),
            ("Send, MHz", SEND, family.empty_send()),
            ("Tone it sends", SEND_TONE, "None"),
            ("Tone it waits for", RECEIVE_TONE, "None"),
        ]
        .into_iter()
        .filter(|f| f.1 != CALLED || family.letters() > 0)
        .map(|(label, name, empty)| self.typing_line(label, name, empty, cx).into_any_element())
        .collect();
        let choices = channel_choices(family).into_iter();
        content.extend(choices.map(|(name, all)| self.line_of_choices(name, name, all, cx)));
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
            Some(image) => content.extend(image.family().settings().iter().map(|setting| {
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
