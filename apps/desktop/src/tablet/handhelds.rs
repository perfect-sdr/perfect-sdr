// SPDX-License-Identifier: MPL-2.0

//! The handheld radios: the list of them on the left, and beside it the chosen one with what is in it. What it does is
//! in [`crate::handheld`].

use gpui::{Context, Div, SharedString, div, px, rgb};
use perfect_sdr_handheld::{Channel, SETTINGS};

use super::*;
use crate::handheld::{
    ADDRESS, BATTERY, BROAD, CALLED, CODE, FIRST, KIND, LABEL, LEVEL, LEVELS, MODEL, NOTE, Owned,
    PLACE, POWER, Part, RECEIVE, RECEIVE_TONE, SATELLITE, SCANNED, SEND, SEND_TONE, SERIAL, Turn,
    WIDTH, backup_words, battery_sign, deed, mhz, picture, shown, turn_at,
};
use crate::orbit::Outlook;
use crate::words::prelude::*;

/// Hours and minutes of a time, or also the seconds.
fn minutes(time: f64) -> String {
    clock_at(time)[..5].to_string()
}

/// The code as on a sticker.
fn sticker(code: &str) -> Div {
    div()
        .flex_none()
        .px(px(tight(7.0)))
        .rounded(px(tight(6.0)))
        .border_1()
        .border_color(rgb(hue().input_line))
        .text_size(px(small()))
        .line_height(px(wide(20.0)))
        .font_weight(BOLD)
        .text_color(rgb(hue().text))
        .child(raw(format!("#{code}")))
}

/// A name with its value below, as in a data sheet.
fn fact(name: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    column()
        .flex_none()
        .min_w(px(wide(92.0)))
        .child(dim(name).text_size(px(small())).line_height(px(wide(17.0))))
        .child(bold(value).text_color(rgb(hue().text_strong)))
}

impl Station {
    pub(super) fn handhelds_wide(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let head = self
            .head(Some("Handhelds"), cx)
            .child(div().flex_1())
            .child(
                pictured("Add a handheld", "plus", "Add a handheld", false)
                    .on_click(Self::act(cx, deed("Add a handheld"))),
            );
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)));
        let body = match self.chosen_handheld() {
            None => body.child(self.no_handhelds_card(cx)),
            Some(radio) => {
                let content = column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .gap(px(tight(10.0)))
                    .child(self.handheld_head(radio, cx))
                    .child(self.handheld_parts(cx))
                    .child(self.handheld_part(radio, cx));
                let list = self.handheld_list_card(cx);
                match self.is_upright() {
                    true => body.flex_col().child(list).child(content),
                    false => body.child(list).child(content),
                }
            }
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// What stands here before there is a radio in the list.
    fn no_handhelds_card(&self, cx: &mut Context<Self>) -> Div {
        card().flex_1().items_center().justify_center().child(
            row()
                .max_w(px(620.0))
                .gap(px(tight(34.0)))
                .child(picture(crate::handheld::KINDS[0], 280.0))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .items_start()
                        .gap(px(tight(12.0)))
                        .child(headline("Your handheld radios in one place"))
                        .child(dim("Each radio gets a number for its sticker. What is in it, its backups, its settings and its battery stay with it here."))
                        .child(dim("A UV-5R comes into the list by itself when you read it over its cable."))
                        .child(
                            row()
                                .flex_wrap()
                                .gap(px(tight(8.0)))
                                .child(
                                    chip("first handheld", "Add a handheld", MAIN)
                                        .on_click(Self::act(cx, deed("Add a handheld"))),
                                )
                                .child(
                                    chip("Read the handheld", "Read the radio on the cable", false)
                                        .on_click(Self::act(cx, deed("Read the handheld"))),
                                ),
                        ),
                ),
        )
    }

    /// The radios, one below the other, or beside each other on an upright iPad.
    fn handheld_list_card(&self, cx: &mut Context<Self>) -> Div {
        let upright = self.is_upright();
        let chosen = self.chosen_handheld().map(|o| o.id.clone());
        let time = now();
        let entries: Vec<_> = self
            .handhelds()
            .iter()
            .map(|radio| {
                let on = chosen.as_ref() == Some(&radio.id);
                let id = radio.id.clone();
                let words = match self.has_waiting_changes(&radio.id) {
                    true => "Not written yet".to_string(),
                    false => radio.content(),
                };
                let battery = row()
                    .gap(px(tight(7.0)))
                    .child(battery_sign(radio.level()))
                    .child(
                        dim(radio.battery_words(time))
                            .min_w_0()
                            .truncate()
                            .text_size(px(small())),
                    );
                row()
                    .id(SharedString::from(format!("handheld {}", radio.id)))
                    .flex_none()
                    .when(upright, |d| d.w(px(250.0)))
                    .p(px(tight(9.0)))
                    .gap(px(tight(12.0)))
                    .rounded(px(tight(11.0)))
                    .cursor_pointer()
                    .pressed(on)
                    .when(on, |d| d.bg(rgb(hue().button)))
                    .hover(|d| d.bg(rgb(hue().button)))
                    .child(picture(radio.kind(), 78.0))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(px(tight(3.0)))
                            .child(
                                row()
                                    .gap(px(tight(8.0)))
                                    .child(sticker(radio.code()))
                                    .child(
                                        bold(raw(radio.name()))
                                            .min_w_0()
                                            .truncate()
                                            .text_color(rgb(hue().text_strong)),
                                    ),
                            )
                            .child(dim(words).truncate().text_size(px(small())))
                            .child(battery),
                    )
                    .on_click(Self::act(cx, move |s| {
                        let done = s.choose_handheld(&id);
                        s.or_say(done);
                    }))
            })
            .collect();
        let count = entries.len();
        let list = div()
            .id("handheld list")
            .flex()
            .gap(px(tight(4.0)))
            .children(entries);
        let card = card().flex_none().min_h_0().p(px(tight(8.0)));
        match upright {
            true => card.child(list.overflow_x_scroll()),
            false => card
                .w(px(wide(278.0)))
                .child(
                    above(match count {
                        1 => "1 handheld".to_string(),
                        n => format!("{n} handhelds"),
                    })
                    .px(px(tight(9.0)))
                    .pt(px(tight(5.0))),
                )
                .child(self.scrolls(
                    "handheld list",
                    list.flex_col().flex_1().min_h_0().overflow_y_scroll(),
                    cx,
                )),
        }
    }

    /// The chosen radio: its picture, what is known about it, and reading and writing.
    fn handheld_head(&self, radio: &Owned, cx: &mut Context<Self>) -> Div {
        let time = now();
        let busy = self.handheld.is_busy();
        let changed = self.handheld.is_changed();
        let wrong = self.handheld.problem.is_some() && !busy;
        let button = |id: &'static str, name: &'static str, lit: Lit, cx: &mut Context<Self>| {
            chip(id, name, lit).on_click(Self::act(cx, deed(id)))
        };
        let read = if radio.memory.is_none() {
            MAIN
        } else {
            Lit::No
        };
        let backups = self.backups_of_handheld(true).len();
        let image = self.handheld.wanted();
        let title = row()
            .gap(px(tight(10.0)))
            .child(sticker(radio.code()))
            .child(
                bold(raw(radio.name()))
                    .min_w_0()
                    .truncate()
                    .text_size(px(letters(21.0)))
                    .line_height(px(wide(27.0)))
                    .text_color(rgb(hue().text_strong)),
            );
        let about: Vec<String> = [radio.model(), radio.place()]
            .into_iter()
            .filter(|t| !t.is_empty() && *t != radio.name())
            .map(|t| raw(t).to_string())
            .collect();
        let facts = row()
            .flex_wrap()
            .gap_x(px(tight(22.0)))
            .gap_y(px(tight(6.0)))
            .when(radio.is_known(), |d| {
                let channels = image.map_or("\u{2013}".to_string(), |i| {
                    format!("{} / {}", i.channels().count(), perfect_sdr_handheld::COUNT)
                });
                let firmware = image.map(|i| i.version()).filter(|v| !v.is_empty());
                d.child(fact("Channels", channels))
                    .child(fact("Last read", radio.read_words(time)))
                    .child(fact("Backups", backups.to_string()))
                    .child(fact("Firmware", raw(firmware.unwrap_or("\u{2013}".into()))))
            });
        let status = div()
            .min_w_0()
            .text_size(px(small()))
            .text_color(rgb(if wrong {
                hue().transmit_text
            } else {
                hue().text_dim
            }))
            .child(self.handheld_words());
        let actions = row()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .when(!busy, |d| {
                d.child(button("Read the handheld", "Read", read, cx))
                    .when(changed, |d| {
                        d.child(button("Write to the handheld", "Write", MAIN, cx))
                            .child(button("Undo the changes", "Undo the changes", Lit::No, cx))
                    })
            })
            .child(status);
        let level = match self.option(LEVEL) {
            none if none == LEVELS[0] => "Set the level",
            level => level,
        };
        let battery = column()
            .flex_none()
            .w(px(wide(190.0)))
            .gap(px(tight(8.0)))
            .child(
                self.label("Battery", LEVEL, cx)
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(
                row()
                    .gap(px(tight(9.0)))
                    .child(battery_sign(radio.level()))
                    .child(
                        bold(radio.battery_words(time))
                            .min_w_0()
                            .text_color(rgb(hue().text_strong)),
                    ),
            )
            .child(
                row()
                    .gap(px(tight(8.0)))
                    .child(button("Charged today", "Charged", Lit::No, cx))
                    .child(self.list_button(
                        LEVEL,
                        chip("battery level", format!("{level} {DOWN}"), false),
                        cx,
                    )),
            );
        let visiting = self.shows_backup().then(|| {
            let id = radio.id.clone();
            row()
                .gap(px(tight(10.0)))
                .child(bold("This is a backup, not what is in the radio now."))
                .child(
                    chip("leave backup", "Back to the radio", false).on_click(Self::act(
                        cx,
                        move |s| {
                            let done = s.choose_handheld(&id);
                            s.or_say(done);
                        },
                    )),
                )
        });
        let middle = column()
            .flex_1()
            .min_w_0()
            .gap(px(tight(10.0)))
            .child(
                column()
                    .child(title)
                    .child(dim(about.join(", ")).truncate()),
            )
            .child(facts)
            .children(visiting)
            .children(self.handheld_progress(cx))
            .children(radio.is_known().then_some(actions));
        card().flex_none().child(
            row()
                .items_start()
                .gap(px(tight(20.0)))
                .child(picture(radio.kind(), if desk() { 150.0 } else { 176.0 }))
                .child(middle)
                .child(battery),
        )
    }

    /// The parts of the radio, and what one can do in the open one.
    fn handheld_parts(&self, cx: &mut Context<Self>) -> Div {
        let part = self.handheld.part;
        let tool = |id: &'static str, picture: &'static str, cx: &mut Context<Self>| {
            round(id, picture, false)
                .h(px(tight(38.0)))
                .named(id)
                .on_click(Self::act(cx, deed(id)))
        };
        row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                Self::segments("handheld parts", Part::ALL, Some(part), cx, |s, part| {
                    s.handheld.part = part;
                    s.handheld.chosen = None;
                })
                .bg(rgb(hue().panel)),
            )
            .child(div().flex_1())
            .when(part == Part::Channels, |d| {
                d.child(tool("New channel", "plus", cx))
                    .child(tool("Import channels", "in", cx))
                    .child(tool("Export channels", "save", cx))
            })
            .when(part == Part::Backups, |d| {
                d.child(tool("Import channels", "in", cx))
            })
    }

    fn handheld_part(&self, radio: &Owned, cx: &mut Context<Self>) -> Div {
        let beside = || {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .gap(px(tight(10.0)))
        };
        if !radio.is_known() && self.handheld.part != Part::Details {
            return card()
                .flex_1()
                .child(bold("The memory of this kind of radio cannot be read here yet"))
                .child(dim("What you write about it in Details stays in the list, and so does its battery."));
        }
        match self.handheld.part {
            Part::Channels => beside().child(self.channels_card(cx)).children(
                self.handheld
                    .chosen
                    .map(|number| self.channel_card(number, cx).w(px(wide(286.0)))),
            ),
            Part::Satellites => beside()
                .child(self.handheld_satellite_card(cx).w(px(wide(300.0))))
                .child(self.timetable_card(cx).flex_1().min_w_0()),
            Part::Settings => beside().child(self.handheld_settings_card(cx)),
            Part::Backups => beside().child(self.handheld_backups_card(cx)),
            Part::Details => beside().child(self.handheld_details_card(radio, cx)),
        }
    }

    /// What is written down about the radio.
    fn handheld_details_card(&self, radio: &Owned, cx: &mut Context<Self>) -> Div {
        let id = radio.id.clone();
        let port = if crate::MOBILE {
            "192.168.1.30:4001"
        } else {
            "The cable that is plugged in"
        };
        let two = |a: Stateful<Div>, b: Stateful<Div>| {
            row()
                .flex_none()
                .items_stretch()
                .gap(px(tight(10.0)))
                .child(a.flex_1().min_w_0())
                .child(b.flex_1().min_w_0())
        };
        let list = column()
            .id("handheld details")
            .flex_1()
            .min_h_0()
            .max_w(px(760.0))
            .pr(px(tight(10.0)))
            .gap(px(tight(10.0)))
            .overflow_y_scroll()
            .child(two(
                self.named_field("Code", CODE, "001", cx),
                self.named_field("Name of the radio", LABEL, "Red one", cx),
            ))
            .child(
                column()
                    .flex_none()
                    .items_start()
                    .gap(px(tight(5.0)))
                    .child(
                        self.label("Kind", KIND, cx)
                            .text_size(px(small()))
                            .text_color(rgb(hue().text_dim)),
                    )
                    .child(self.option_segments(KIND, cx)),
            )
            .child(two(
                self.named_field("Model", MODEL, "UV-5R Plus", cx),
                self.named_field("Serial number", SERIAL, "", cx),
            ))
            .child(two(
                self.named_field("Battery in it", BATTERY, "BL-5, 1800 mAh", cx),
                self.named_field("Where it is", PLACE, "In the car", cx),
            ))
            .child(self.named_field("Note", NOTE, "", cx))
            .when(radio.is_known(), |d| {
                d.child(above("Connection"))
                    .child(self.named_field("Port", ADDRESS, port, cx))
            })
            .child(
                row().flex_none().pt(px(tight(6.0))).child(
                    chip("remove handheld", "Take out of the list", false)
                        .on_click(Self::act(cx, move |s| {
                            s.ask(crate::records::Ask::RemoveHandheld(id.clone()))
                        })),
                ),
            );
        card()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.scrolls("handheld details", list, cx))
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

    /// Makes the channels for a satellite.
    fn handheld_satellite_card(&self, cx: &mut Context<Self>) -> Div {
        let there = self.handheld.wanted().map(crate::handheld::satellites_in);
        let there = there.unwrap_or_default();
        let words = match there.is_empty() {
            true => "No satellite is in the memory yet.".to_string(),
            false => format!("In the memory: {}", raw(there.join(", "))),
        };
        card()
            .flex_none()
            .min_h_0()
            .child(
                self.label(
                    "Channels for a satellite",
                    "Put the satellite into the handheld",
                    cx,
                )
                .font_weight(BOLD),
            )
            .child(dim(words))
            .child(self.option_row("Satellite", SATELLITE, cx))
            .child(self.option_row(WIDTH, WIDTH, cx))
            .child(self.named_field(FIRST, FIRST, "100", cx))
            .child(
                chip(
                    "Put the satellite into the handheld",
                    "Make the channels",
                    false,
                )
                .w_full()
                .on_click(Self::act(cx, deed("Put the satellite into the handheld"))),
            )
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

    fn handheld_backups_card(&self, cx: &mut Context<Self>) -> Div {
        // Only the chosen ones are made into lines.
        let mut lines = |all: Vec<&std::path::PathBuf>, what: &'static str| -> Vec<_> {
            all.into_iter()
                .take(60)
                .enumerate()
                .map(|(i, path)| {
                    let (time, label) = backup_words(path);
                    let (open, back) = (path.clone(), path.clone());
                    line()
                        .id((what, i))
                        .child(two_lines(time, raw(label)))
                        .child(chip(("open backup", i), "Show", false).on_click(Self::act(
                            cx,
                            move |s| {
                                let done = s.open_handheld_backup(&open);
                                s.or_say(done);
                            },
                        )))
                        .child(
                            chip(("put back", i), "Put back", false)
                                .on_click(Self::act(cx, move |s| {
                                    s.ask_restore_handheld(back.clone())
                                })),
                        )
                })
                .collect()
        };
        let own = lines(self.backups_of_handheld(true), "backup");
        let others = lines(self.backups_of_handheld(false), "other backup");
        let list = column()
            .id("handheld backups")
            .flex_1()
            .min_h_0()
            .pr(px(tight(10.0)))
            .overflow_y_scroll()
            .when(own.is_empty(), |d| d.child(dim("There is none yet.")))
            .children(own)
            .when(!others.is_empty(), |d| {
                d.child(above("Of no radio in the list").pt(px(tight(16.0))))
                    .children(others)
            });
        card()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                self.label("Backups of this radio", "Backups of the handheld", cx)
                    .font_weight(BOLD),
            )
            .child(dim(
                "Saved every time a radio is read, and before it is written.",
            ))
            .child(self.scrolls("handheld backups", list, cx))
    }

    fn handheld_settings_card(&self, cx: &mut Context<Self>) -> Div {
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
                    .id(SharedString::from(setting.name))
                    .child(div().flex_1().min_w_0().child(setting.name))
                    .child(step("before", "Previous value", "\u{2039}", true))
                    .child(
                        row()
                            .flex_none()
                            .w(px(wide(84.0)))
                            .justify_center()
                            .child(value),
                    )
                    .child(step("after", "Next value", "\u{203a}", false))
            })
            .collect();
        let count = if self.is_upright() { 1 } else { 2 };
        let list = column()
            .id("handheld settings")
            .flex_1()
            .min_h_0()
            .pr(px(tight(10.0)))
            .overflow_y_scroll()
            .map(|d| match image.is_some() {
                true => d.child(columns_apart(count, 28.0, rows)),
                false => d.child(dim("Read the handheld first")),
            });
        card()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                self.label("Settings of the radio", "Settings of the handheld", cx)
                    .font_weight(BOLD),
            )
            .child(dim("They go into the radio with Write."))
            .child(self.scrolls("handheld settings", list, cx))
    }
}
