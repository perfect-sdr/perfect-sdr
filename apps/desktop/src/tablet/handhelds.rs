// SPDX-License-Identifier: MPL-2.0

//! The handheld radio: the cable and the satellite on the left, its channels in the middle, and on the right the channel
//! that is being changed or the next pass. What it does is in [`crate::handheld`].

use gpui::{Context, Div, SharedString, div, px, rgb};
use perfect_sdr_handheld::{Channel, SETTINGS};

use super::*;
use crate::handheld::{
    ADDRESS, BROAD, CALLED, FIRST, LABEL, POWER, RECEIVE, RECEIVE_TONE, SATELLITE, SCANNED, SEND,
    SEND_TONE, Turn, WIDTH, backup_words, deed, mhz, shown, turn_at,
};
use crate::orbit::Outlook;
use crate::words::prelude::*;

/// Hours and minutes of a time, or also the seconds.
fn minutes(time: f64) -> String {
    clock_at(time)[..5].to_string()
}

impl Station {
    pub(super) fn handhelds_wide(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let head = self
            .head(Some("Handhelds"), cx)
            .child(div().flex_1())
            .child(self.sheet_button(
                "handheld backups",
                Sheet::HandheldBackups,
                pictured("handheld backups", "hist", "Backups", false),
                cx,
            ))
            .child(self.sheet_button(
                "handheld settings",
                Sheet::HandheldSettings,
                pictured("handheld settings", "dsp", "Radio settings", false),
                cx,
            ))
            .child(
                round("import", "in", false)
                    .named("Import channels")
                    .on_click(Self::act(cx, deed("Import channels"))),
            )
            .child(
                round("export", "save", false)
                    .named("Export channels")
                    .on_click(Self::act(cx, deed("Export channels"))),
            );
        let side = match self.handheld.chosen {
            Some(number) => self.channel_card(number, cx),
            None => self.timetable_card(cx),
        };
        let upper = row()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .items_stretch()
            .gap(px(tight(10.0)))
            .child(self.channels_card(cx))
            .child(side.w(px(wide(286.0))));
        let controls = self.handheld_card(cx);
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .map(|d| match self.is_upright() {
                true => d
                    .flex_col()
                    .child(upper)
                    .child(controls.w_full().h(gpui::relative(0.42))),
                false => d.child(controls.w(px(wide(300.0)))).child(upper),
            });
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The bar of what is being read or written.
    fn handheld_progress(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (_, done) = self.handheld.progress()?;
        Some(
            row()
                .flex_none()
                .gap(px(tight(10.0)))
                .child(
                    div()
                        .flex_1()
                        .h(px(6.0))
                        .rounded(px(3.0))
                        .bg(rgb(hue().input))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(done.clamp(0.0, 1.0)))
                                .rounded(px(3.0))
                                .bg(rgb(hue().selected)),
                        ),
                )
                .child(
                    chip("stop handheld", "Stop", false)
                        .on_click(Self::act(cx, Self::stop_handheld)),
                ),
        )
    }

    fn handheld_card(&self, cx: &mut Context<Self>) -> Div {
        let busy = self.handheld.is_busy();
        let changed = self.handheld.is_changed();
        let wrong = self.handheld.problem.is_some() && !busy;
        let button = |id: &'static str, name: &'static str, lit: Lit, cx: &mut Context<Self>| {
            chip(id, name, lit)
                .w_full()
                .on_click(Self::act(cx, deed(id)))
        };
        let words = div()
            .flex_none()
            .text_size(px(small()))
            .text_color(rgb(if wrong {
                hue().transmit_text
            } else {
                hue().text_dim
            }))
            .child(self.handheld_words());
        let write = if changed { MAIN } else { Lit::No };
        let read = if self.handheld.wanted().is_none() {
            MAIN
        } else {
            Lit::No
        };
        let mut parts: Vec<AnyElement> = vec![
            self.label("Radio on the cable", "Read the handheld", cx)
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
                .into_any_element(),
            words.into_any_element(),
        ];
        parts.extend(
            self.handheld_progress(cx)
                .map(IntoElement::into_any_element),
        );
        if !busy {
            parts.push(button("Read the handheld", "Read", read, cx).into_any_element());
            parts.push(button("Write to the handheld", "Write", write, cx).into_any_element());
            if changed {
                let undo = button("Undo the changes", "Undo the changes", Lit::No, cx);
                parts.push(undo.into_any_element());
            }
        }
        let port = if crate::MOBILE {
            "192.168.1.30:4001"
        } else {
            "The cable that is plugged in"
        };
        parts.push(above("Satellites").into_any_element());
        parts.push(
            self.option_row("Satellite", SATELLITE, cx)
                .into_any_element(),
        );
        parts.push(self.option_row(WIDTH, WIDTH, cx).into_any_element());
        parts.push(self.named_field(FIRST, FIRST, "100", cx).into_any_element());
        parts.push(
            button(
                "Put the satellite into the handheld",
                "Make the channels",
                Lit::No,
                cx,
            )
            .into_any_element(),
        );
        parts.push(above("Connection").into_any_element());
        parts.push(
            self.named_field("Port", ADDRESS, port, cx)
                .into_any_element(),
        );
        parts.push(
            self.named_field("Name of the radio", LABEL, "UV-5R", cx)
                .into_any_element(),
        );
        let list = column()
            .id("handheld controls")
            .pr(px(tight(10.0)))
            .flex_1()
            .min_h_0()
            .gap(px(tight(9.0)))
            .overflow_y_scroll()
            .children(parts);
        card()
            .flex_none()
            .min_h_0()
            .child(self.scrolls("handheld controls", list, cx))
    }

    fn channels_card(&self, cx: &mut Context<Self>) -> Div {
        let room = !self.is_upright();
        // Number, name, receive, send, tones.
        let line = |cells: [Div; 5]| {
            let [number, name, receive, send, tones] = cells;
            row()
                .w_full()
                .flex_none()
                .px(px(tight(10.0)))
                .gap(px(tight(12.0)))
                .whitespace_nowrap()
                .child(number.flex_none().w(px(wide(34.0))))
                .child(name.flex_1().min_w(px(wide(68.0))).truncate())
                .child(receive.flex_none().w(px(wide(92.0))))
                .child(send.flex_none().w(px(wide(108.0))).truncate())
                // Upright there is only room for them in the form.
                .children(room.then(|| tones.flex_none().w(px(wide(84.0))).truncate()))
        };
        let changes = self.handheld.changes();
        let time = now();
        let table = self.handheld.timetable.as_ref();
        let fits: Vec<usize> = table
            .iter()
            .flat_map(|t| &t.rows)
            .filter_map(|r| turn_at(r, time))
            .filter(|t| t.there)
            .map(|t| t.channel)
            .collect();
        let channels: Vec<(usize, Option<Channel>)> = match self.handheld.wanted() {
            Some(image) => (0..perfect_sdr_handheld::COUNT)
                .map(|n| (n, image.channel(n)))
                // Those that are taken away stay in sight until that is written.
                .filter(|(n, c)| c.is_some() || changes.contains(n))
                .collect(),
            None => Vec::new(),
        };
        let count = channels.iter().filter(|c| c.1.is_some()).count();
        let rows: Vec<_> = channels
            .into_iter()
            .map(|(number, channel)| {
                let chosen = self.handheld.chosen == Some(number);
                let new = changes.contains(&number);
                let mark = if new { "\u{2022} " } else { "" };
                let gone = channel.is_none();
                let cells = channel.as_ref().map(shown);
                let color = match (gone, fits.contains(&number)) {
                    (true, _) => hue().text_faint,
                    (_, true) => crate::handheld::FITS,
                    _ => hue().text_strong,
                };
                let name = match &cells {
                    Some(c) if c.name.is_empty() => dim("No name"),
                    Some(c) => bold(raw(&c.name)).text_color(rgb(color)),
                    None => dim("Deleted"),
                };
                let cells = cells.map_or(Default::default(), |c| [c.receive, c.send, c.tones]);
                let [receive, send, tones] = cells;
                line([
                    dim(format!("{mark}{number}")),
                    name,
                    bold(receive),
                    div().text_color(rgb(hue().text_soft)).child(send),
                    dim(tones),
                ])
                .id(("channel", number))
                .min_h(px(tight(36.0)))
                .border_b_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .pressed(chosen)
                .when(chosen, |d| d.bg(rgb(hue().button)))
                .hover(|d| d.bg(rgb(hue().button)))
                .on_click(Self::act(cx, move |s| s.choose_channel(number)))
            })
            .collect();
        let empty = self.handheld.wanted().is_none().then(|| {
            column()
                .p(px(tight(10.0)))
                .gap(px(tight(8.0)))
                .child(bold("Read the radio to see its channels."))
                .child(dim(
                    "Switch the radio on, push the cable in all the way and press Read. A backup is saved by itself.",
                ))
        });
        let head = line([
            div().child("No."),
            div().child("Name"),
            div().child("Receive, MHz"),
            div().child("Send, MHz"),
            div().child("Tones"),
        ]);
        let list = column()
            .id("handheld channels")
            .pr(px(tight(8.0)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows)
            .children(empty);
        let title = row()
            .flex_none()
            .px(px(tight(10.0)))
            .pt(px(tight(6.0)))
            .child(
                self.label(format!("Channels, {count}"), "Channels of the handheld", cx)
                    .flex_1()
                    .font_weight(BOLD),
            )
            .child(
                chip("New channel", "New channel", false)
                    .on_click(Self::act(cx, deed("New channel"))),
            );
        card()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(tight(8.0)))
            .py(px(tight(4.0)))
            .gap(px(0.0))
            .child(title)
            .child(
                head.h(px(tight(34.0)))
                    .pr(px(tight(18.0)))
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(self.scrolls("handheld channels", list, cx))
    }

    /// The form for one channel.
    fn channel_card(&self, number: usize, cx: &mut Context<Self>) -> Div {
        let fields = [
            ("Name", CALLED, "CALL 2"),
            ("Receive, MHz", RECEIVE, "145.500"),
            ("Send, MHz", SEND, "Receives only"),
            ("Tone it sends", SEND_TONE, "None"),
            ("Tone it waits for", RECEIVE_TONE, "None"),
        ];
        let fields: Vec<_> = fields
            .into_iter()
            .map(|(label, name, empty)| self.named_field(label, name, empty, cx))
            .collect();
        let choices: Vec<_> = [POWER, BROAD, SCANNED]
            .into_iter()
            .map(|name| {
                column()
                    .flex_none()
                    .gap(px(tight(5.0)))
                    .child(
                        self.label(name, name, cx)
                            .text_size(px(small()))
                            .text_color(rgb(hue().text_dim)),
                    )
                    .child(self.option_segments(name, cx))
            })
            .collect();
        let list = column()
            .id("channel form")
            .pr(px(tight(8.0)))
            .flex_1()
            .min_h_0()
            .gap(px(tight(9.0)))
            .overflow_y_scroll()
            .children(fields)
            .children(choices);
        let buttons = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                chip("take channel", "Use", MAIN)
                    .flex_1()
                    .on_click(Self::act(cx, Self::save_typed_channel)),
            )
            .child(
                chip("delete channel", "Delete", false)
                    .on_click(Self::act(cx, Self::delete_chosen_channel)),
            );
        card()
            .flex_none()
            .min_h_0()
            .child(
                row()
                    .flex_none()
                    .child(headline(format!("Channel {number}")).flex_1())
                    .child(
                        close("close channel")
                            .on_click(Self::act(cx, |s| s.handheld.chosen = None)),
                    ),
            )
            .child(self.scrolls("channel form", list, cx))
            .child(buttons)
    }

    /// One line for a part of the pass.
    pub fn turn_line(turn: &Turn, time: f64) -> Div {
        let now = (turn.from..turn.until).contains(&time);
        let send = turn.send.map(|s| format!("Send {}", mhz(s)));
        let color = if now {
            crate::handheld::FITS
        } else {
            hue().text_strong
        };
        row()
            .flex_none()
            .py(px(tight(6.0)))
            .gap(px(tight(10.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(
                bold(turn.channel.to_string())
                    .flex_none()
                    .w(px(wide(38.0)))
                    .text_size(px(normal() + 4.0))
                    .text_color(rgb(color)),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(bold(mhz(turn.receive)).text_color(rgb(color)))
                    .children(send.map(|s| dim(s).text_size(px(small())))),
            )
            .child(dim(clock_at(turn.from)).flex_none().text_color(rgb(if now {
                color
            } else {
                hue().text_dim
            })))
    }

    /// Why there is no pass to show.
    pub fn no_timetable_words(&self) -> &'static str {
        let name = self.option(SATELLITE);
        let index = crate::orbit::SATELLITES.iter().position(|s| s.name == name);
        match index.map(|i| self.sky.outlook(i, now())) {
            Some(Outlook::NoLocation) => {
                "Set your grid locator in the settings, then the passes are shown here."
            }
            Some(Outlook::NoData) => "The orbit of this satellite is not known yet.",
            Some(Outlook::Never) => "This satellite does not come by in the next days.",
            _ => "The pass is being calculated.",
        }
    }

    /// Which channel fits when.
    fn timetable_card(&self, cx: &mut Context<Self>) -> Div {
        let title = self
            .label("Channel in the pass", "Channel in the pass", cx)
            .font_weight(BOLD);
        let time = now();
        let mut parts: Vec<Div> = Vec::new();
        match &self.handheld.timetable {
            None => parts.push(dim(self.no_timetable_words())),
            Some(table) => {
                let when = match table.rise > time {
                    true => {
                        let wait = ((table.rise - time) / 60.0).ceil();
                        match wait < 100.0 {
                            true => format!("Rises in {wait:.0} min"),
                            false => format!("Rises at {} UTC", minutes(table.rise)),
                        }
                    }
                    false => format!("Up until {}", clock_at(table.set)),
                };
                parts.push(
                    column()
                        .flex_none()
                        .child(headline(raw(self.option(SATELLITE))))
                        .child(dim(when))
                        .child(dim(format!(
                            "{} to {} UTC, {:.0}° high",
                            minutes(table.rise),
                            minutes(table.set),
                            table.highest
                        ))),
                );
                for turns in &table.rows {
                    let name = turns[0].name.split(' ').next_back().unwrap_or_default();
                    parts.push(above(match name.chars().next() {
                        Some('R') => "Repeater",
                        Some('P') => "Pictures",
                        _ => "Voice",
                    }));
                    parts.extend(turns.iter().map(|t| Self::turn_line(t, time)));
                }
                if table.rows.iter().flatten().any(|t| !t.there) {
                    parts.push(dim(
                        "These channels are not in the memory yet. Make the channels, then write.",
                    ));
                }
            }
        }
        let list = column()
            .id("timetable")
            .pr(px(tight(8.0)))
            .flex_1()
            .min_h_0()
            .gap(px(tight(4.0)))
            .overflow_y_scroll()
            .children(parts);
        card()
            .flex_none()
            .min_h_0()
            .child(title)
            .child(self.scrolls("timetable", list, cx))
    }

    pub(super) fn handheld_backups_sheet(&self, cx: &mut Context<Self>) -> Div {
        let backups = self.handheld_backups();
        let rows: Vec<_> = backups
            .iter()
            .take(60)
            .enumerate()
            .map(|(i, path)| {
                let (time, label) = backup_words(path);
                let (open, back) = (path.clone(), path.clone());
                line()
                    .id(("backup", i))
                    .child(two_lines(raw(label), time))
                    .child(chip(("open backup", i), "Show", false).on_click(Self::act(
                        cx,
                        move |s| {
                            let done = s.open_handheld_backup(&open);
                            if done.is_ok() {
                                s.tablet.sheet = None;
                            }
                            s.or_say(done);
                        },
                    )))
                    .child(chip(("put back", i), "Put back", false).on_click(Self::act(
                        cx,
                        move |s| {
                            s.tablet.sheet = None;
                            s.ask_restore_handheld(back.clone());
                        },
                    )))
            })
            .collect();
        column()
            .child(self.sheet_head("Backups", cx))
            .child(dim(
                "Saved every time a radio is read, and before it is written.",
            ))
            .when(rows.is_empty(), |d| d.child(dim("There is none yet.")))
            .children(rows)
    }

    pub(super) fn handheld_settings_sheet(&self, cx: &mut Context<Self>) -> Div {
        let image = self.handheld.wanted();
        let rows: Vec<_> = SETTINGS
            .iter()
            .map(|setting| {
                let value = image.and_then(|i| i.setting(setting)).unwrap_or("Unknown");
                let mut step = |name: &str, label: &'static str, sign: &'static str, back: bool| {
                    chip(
                        SharedString::from(format!("{name} {}", setting.name)),
                        sign,
                        false,
                    )
                    .named(label)
                    .on_click(Self::act(cx, move |s| {
                        s.step_handheld_setting(setting, back)
                    }))
                };
                line()
                    .child(div().flex_1().min_w_0().child(setting.name))
                    .child(step("before", "Previous value", "\u{2039}", true))
                    .child(
                        row()
                            .flex_none()
                            .w(px(wide(78.0)))
                            .justify_center()
                            .child(value),
                    )
                    .child(step("after", "Next value", "\u{203a}", false))
            })
            .collect();
        column()
            .child(self.sheet_head("Radio settings", cx))
            .child(self.label(
                "They go into the radio with Write.",
                "Settings of the handheld",
                cx,
            ))
            .children(image.map(|i| dim(format!("Firmware {}", i.version()))))
            .map(|d| match image.is_some() {
                true => d.children(rows),
                false => d.child(dim("Read the handheld first")),
            })
    }
}
