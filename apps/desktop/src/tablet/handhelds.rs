// SPDX-License-Identifier: MPL-2.0

//! The handheld radios: the list of them on the left, and beside it the chosen one with what is in it. What it does is
//! in [`crate::handheld`].

use gpui::{Context, Div, SharedString, div, px, rgb};
use perfect_sdr_handheld::{Channel, Family};

use super::*;
use crate::handheld::{
    ADDRESS, CALLED, CODE, KIND, LABEL, MODEL, NOTE, Owned, PLACE, Part, RECEIVE, RECEIVE_TONE,
    SEND, SEND_TONE, SERIAL, backup_words, channel_choices, deed, picture, shown, turn_at,
};
use crate::words::prelude::*;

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
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)));
        if self.is_guiding() {
            // Outside only this counts.
            let card = card().flex_1().min_h_0().min_w_0().p(px(tight(18.0)));
            let body = body.child(card.child(self.handheld_guide(cx)));
            return vec![
                self.head(Some("Handhelds"), cx).into_any_element(),
                body.into_any_element(),
            ];
        }
        let chosen = self.chosen_handheld();
        let head =
            self.head(Some("Handhelds"), cx)
                .child(div().flex_1())
                .when(chosen.is_some(), |d| {
                    d.child(
                        pictured("Add a handheld", "plus", "Add a handheld", false)
                            .on_click(Self::act(cx, deed("Add a handheld"))),
                    )
                });
        let body = match chosen {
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
        let path = |model: &'static str,
                    title: &'static str,
                    about: &'static str,
                    action: Stateful<Div>| {
            card()
                .flex_1()
                .min_w(px(wide(360.0)))
                .p(px(tight(22.0)))
                .child(
                    row()
                        .flex_1()
                        .gap(px(tight(20.0)))
                        .child(picture(model, wide(186.0)))
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .items_start()
                                .gap(px(tight(14.0)))
                                .child(headline(title))
                                .child(dim(about).whitespace_normal())
                                .child(action),
                        ),
                )
        };
        let add = pictured("first handheld", "plus", "Add a handheld", MAIN)
            .on_click(Self::act(cx, deed("Add a handheld")));
        let read = pictured(
            "Read the handheld",
            "in",
            "Read the radio on the cable",
            false,
        )
        .on_click(Self::act(cx, deed("Read the handheld")));
        let paths = row()
            .items_stretch()
            .flex_wrap()
            .gap(px(tight(14.0)))
            .child(path(
                "Quansheng UV-K5",
                "Choose the model of the radio",
                "Add any model without a cable. Choose this first for radios other than the UV-5R.",
                add,
            ))
            .child(path(
                crate::handheld::UV_5R,
                "Baofeng UV-5R",
                "Connect the cable and switch on the UV-5R. Reading it adds it to your list.",
                read,
            ));
        let backup = row().gap(px(tight(14.0))).p(px(tight(18.0)))
            .rounded(px(tight(14.0))).bg(rgb(hue().header))
            .child(icon("save", wide(24.0), hue().text_strong))
            .child(column().flex_1().min_w_0().gap(px(tight(4.0)))
                .child(bold("Automatic backup"))
                .child(dim("Reading saves a backup. Keep the first copy so you can restore the original settings.").whitespace_normal()));
        let content = column().flex_none().w_full().max_w(px(wide(1020.0)))
            .gap(px(tight(16.0)))
            .child(headline("Your handheld radios in one place").text_size(px(letters(24.0))).line_height(px(wide(32.0))))
            .child(dim("Each radio gets a number for its sticker. What is in it, its backups and its settings stay with it here.").whitespace_normal())
            .child(paths)
            .child(backup);
        let page = column()
            .id("first handheld page")
            .size_full()
            .overflow_y_scroll()
            .items_center()
            .p(px(tight(16.0)))
            .child(div().flex_1())
            .child(content)
            .child(div().flex_1());
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.scrolls("first handheld page", page, cx))
    }

    /// The radios, one below the other, or beside each other on an upright iPad.
    fn handheld_list_card(&self, cx: &mut Context<Self>) -> Div {
        let upright = self.is_upright();
        let chosen = self.chosen_handheld().map(|o| o.id.clone());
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
                    .when(!on, |d| d.hover(|d| d.bg(rgb(hue().header))))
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
                            .child(dim(words).truncate().text_size(px(small()))),
                    )
                    .children(on.then(|| icon("check", wide(16.0), hue().text_strong)))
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
                    format!("{} / {}", i.channels().count(), i.family().numbers().len())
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
            .child(column().child(title).when(!about.is_empty(), |d| {
                d.child(dim(about.join(", ")).truncate())
            }))
            .child(facts)
            .children(visiting)
            .children(self.handheld_progress(cx))
            .children(radio.is_known().then_some(actions))
            .children(self.handheld_hint().map(dim));
        card().flex_none().child(
            row()
                .items_start()
                .gap(px(tight(20.0)))
                .child(picture(radio.kind(), if desk() { 150.0 } else { 176.0 }))
                .child(middle)
                .child(
                    pictured("Delete the handheld", "trash", "Delete", false)
                        .flex_none()
                        .on_click(Self::act(cx, Self::ask_remove_handheld)),
                ),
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
        let always = [Part::Details, Part::Satellites];
        if !radio.is_known() && !always.contains(&self.handheld.part) {
            return card()
                .flex_1()
                .child(bold(
                    "The memory of this kind of radio cannot be read here yet",
                ))
                .child(dim("Satellites has the times and frequencies for it all the same, and what you write in Details stays in the list."));
        }
        match self.handheld.part {
            Part::Channels => beside().child(self.channels_card(cx)).children(
                self.handheld
                    .chosen
                    .map(|number| self.channel_card(number, cx).w(px(wide(286.0)))),
            ),
            Part::Satellites => self.handheld_sky(radio, cx),
            Part::Settings => beside().child(self.handheld_settings_card(cx)),
            Part::Backups => beside().child(self.handheld_backups_card(cx)),
            Part::Details => beside().child(self.handheld_details_card(radio, cx)),
        }
    }

    /// What is written down about the radio.
    fn handheld_details_card(&self, radio: &Owned, cx: &mut Context<Self>) -> Div {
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
                row()
                    .flex_none()
                    .gap(px(tight(14.0)))
                    .child(picture(radio.kind(), 96.0))
                    .child(
                        column()
                            .items_start()
                            .gap(px(tight(6.0)))
                            .child(
                                self.label("Maker and model", KIND, cx)
                                    .text_size(px(small()))
                                    .text_color(rgb(hue().text_dim)),
                            )
                            .child(bold(radio.kind()).text_color(rgb(hue().text_strong)))
                            .child(
                                chip("choose model", "Choose another", false)
                                    .on_click(Self::act(cx, Self::choose_handheld_kind)),
                            ),
                    ),
            )
            .child(two(
                self.named_field("Exact name", MODEL, "As on the label", cx),
                self.named_field("Serial number", SERIAL, "", cx),
            ))
            .child(two(
                self.named_field("Where it is", PLACE, "In the car", cx),
                self.named_field("Note", NOTE, "", cx),
            ))
            .when(radio.is_known(), |d| {
                d.child(above("Connection"))
                    .child(self.named_field("Port", ADDRESS, port, cx))
            })
            .child(
                row().flex_none().pt(px(tight(6.0))).child(
                    pictured("remove handheld", "trash", "Delete the handheld", false)
                        .on_click(Self::act(cx, Self::ask_remove_handheld)),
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
                .child(number.flex_none().w(px(wide(44.0))))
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
            Some(image) => image
                .family()
                .numbers()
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
        let image = self.handheld.wanted();
        let family = image.map_or(Family::default(), |i| i.family());
        let fields = [
            ("Name", CALLED, "CALL 2"),
            ("Receive, MHz", RECEIVE, "145.500"),
            ("Send, MHz", SEND, family.empty_send()),
            ("Tone it sends", SEND_TONE, "None"),
            ("Tone it waits for", RECEIVE_TONE, "None"),
        ];
        let fields: Vec<_> = fields
            .into_iter()
            .filter(|f| f.1 != CALLED || family.letters() > 0)
            .map(|(label, name, empty)| self.named_field(label, name, empty, cx))
            .collect();
        let choices: Vec<_> = channel_choices(family)
            .into_iter()
            .map(|(name, all)| {
                column()
                    .flex_none()
                    .gap(px(tight(5.0)))
                    .child(
                        self.label(name, name, cx)
                            .text_size(px(small()))
                            .text_color(rgb(hue().text_dim)),
                    )
                    .child(Self::segments(
                        name,
                        all.into_iter().map(|o| (o, o)),
                        Some(self.option(name)),
                        cx,
                        move |s, o| s.set_option(name, o),
                    ))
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
        let rows: Vec<_> = image
            .map_or(Family::default(), |i| i.family())
            .settings()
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
