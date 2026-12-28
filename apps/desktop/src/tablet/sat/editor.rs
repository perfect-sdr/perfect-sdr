// SPDX-License-Identifier: MPL-2.0

//! The frequencies of a satellite, and the form that changes one of them.

use gpui::{Context, Div, px, rgb};

use super::*;
use crate::orbit::{Channel, SATELLITES};
use crate::sat::lists::{
    ARM, COMMENT, DOWN, Form, Kind, MODES, NAME, SEND_MODES, TONE, UP, WIDTH, mhz_text,
};

/// What a frequency is good for, below its name.
fn about(c: &Channel) -> String {
    let kind = Kind::of(c);
    let mut parts = vec![format!("Down {} MHz {}", mhz_text(c.down), c.mode)];
    if c.sends() {
        parts.push(match c.send_mode {
            "" => format!("up {} MHz", c.up),
            mode => format!("up {} MHz {mode}", c.up),
        });
    }
    if kind == Kind::Transponder {
        parts.push(format!("{} kHz wide", c.width));
        parts.push(
            if c.straight {
                "not inverting"
            } else {
                "inverting"
            }
            .into(),
        );
    }
    c.with_tones(parts.join(", "))
}

impl Station {
    pub(super) fn frequency_parts(&self, index: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let satellite = &SATELLITES[index];
        let form = self.channel_form();
        let title = row()
            .flex_none()
            .justify_between()
            .child(self.title("Frequencies", "Satellite frequencies", cx))
            .children(self.has_own_channels(index).then(|| {
                chip("reset", "Back to the values of the database", false)
                    .on_click(Self::act(cx, move |s| s.reset_channels(index)))
            }));
        let mut parts = vec![title.into_any_element()];
        for (i, channel) in satellite.channels.iter().enumerate() {
            let open = form.is_some_and(|f| f.channel == Some(i));
            let listen = match self.phone.on {
                true => chip("listen", "Listen", false)
                    .on_click(Self::act(cx, move |s| s.hear_satellite(index, i))),
                false => self.listen_chip(channel, "Listen", false, cx),
            };
            let comment = (!channel.comment.is_empty()).then(|| {
                dim(raw(channel.comment))
                    .text_size(px(small()))
                    .whitespace_normal()
            });
            let words = column()
                .flex_1()
                .min_w_0()
                .child(
                    bold(channel.name)
                        .truncate()
                        .text_color(rgb(hue().text_strong)),
                )
                .child(
                    dim(about(channel))
                        .text_size(px(small()))
                        .line_height(px(wide(18.0)))
                        .whitespace_normal(),
                )
                .children(comment);
            let line = line()
                .id(("frequency", i))
                .cursor_pointer()
                .px(px(tight(9.0)))
                .when(open, |d| {
                    d.bg(rgb(hue().button)).rounded(px(7.0)).pressed(true)
                })
                .child(words)
                .child(listen)
                .on_click(Self::act(cx, move |s| match open {
                    true => s.sat.lists.form = None,
                    false => s.open_channel(i),
                }));
            parts.push(line.into_any_element());
            if let Some(form) = form.filter(|_| open) {
                parts.push(self.frequency_form(form, cx).into_any_element());
            }
        }
        match form.filter(|f| f.channel.is_none()) {
            Some(form) => parts.push(self.frequency_form(form, cx).into_any_element()),
            None => parts.push(
                row()
                    .flex_none()
                    .child(
                        chip("add frequency", "+ Add frequency", false)
                            .on_click(Self::act(cx, Self::new_sat_channel)),
                    )
                    .into_any_element(),
            ),
        }
        parts
    }

    /// Changes the form while it is open.
    fn change_channel_form(&mut self, change: impl FnOnce(&mut Form)) {
        if let Some(form) = &mut self.sat.lists.form {
            change(form);
        }
    }

    fn frequency_form(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let field = |label: &'static str,
                     name: &'static str,
                     empty: &'static str,
                     cx: &mut Context<Self>| {
            Self::form_shows(form, name)
                .then(|| self.named_field(label, name, empty, cx).flex_1().min_w_0())
        };
        let beside = |fields: [Option<Stateful<Div>>; 2]| {
            row()
                .flex_none()
                .gap(px(tight(7.0)))
                .children(fields.into_iter().flatten())
        };
        let kinds = Kind::ALL.map(|k| (k, k.label()));
        let kinds = Self::segments("kind", kinds, Some(form.kind), cx, |s, kind| {
            s.change_channel_form(|f| f.kind = kind)
        });
        let sends = form.kind != Kind::Beacon;
        let transponder = form.kind == Kind::Transponder;
        // One that the database calls otherwise can stay.
        let other = (!MODES.contains(&form.mode)).then_some(form.mode);
        let modes = other.into_iter().chain(MODES).map(|mode| {
            chip(mode, mode, form.mode == mode).on_click(Self::act(cx, move |s| {
                s.change_channel_form(|f| f.mode = mode)
            }))
        });
        let modes = wrap(modes.collect::<Vec<_>>());
        let other = [""]
            .into_iter()
            .chain(Some(form.send_mode).filter(|m| !m.is_empty() && !SEND_MODES.contains(m)));
        let send_modes = other.chain(SEND_MODES).map(|mode| {
            let label = if mode.is_empty() { "By itself" } else { mode };
            chip(label, label, form.send_mode == mode).on_click(Self::act(cx, move |s| {
                s.change_channel_form(|f| f.send_mode = mode)
            }))
        });
        let send_modes = wrap(send_modes.collect::<Vec<_>>());
        let deed = |id: &'static str, run: fn(&mut Self), cx: &mut Context<Self>| {
            chip(id, id, false).on_click(Self::act(cx, run))
        };
        let copies = wrap([
            deed("Copy down to up", Self::copy_down_to_up, cx),
            deed("Copy up to down", Self::copy_up_to_down, cx),
            deed("Swap", Self::swap_down_and_up, cx),
        ]);
        let count = SATELLITES[form.satellite].channels.len();
        let place = form.channel;
        let mut deeds = vec![
            chip("save", if place.is_some() { "Save" } else { "Add" }, MAIN).on_click(Self::act(
                cx,
                |s| {
                    let done = s.save_sat_channel();
                    s.tell_wrong(done);
                },
            )),
        ];
        if let Some(place) = place {
            deeds.push(
                chip("delete", "Delete", false)
                    .on_click(Self::act(cx, move |s| s.delete_sat_channel(place))),
            );
            if place > 0 {
                deeds.push(
                    chip("move up", "Move up", false)
                        .on_click(Self::act(cx, move |s| s.move_channel(place, true))),
                );
            }
            if place + 1 < count {
                deeds.push(
                    chip("move down", "Move down", false)
                        .on_click(Self::act(cx, move |s| s.move_channel(place, false))),
                );
            }
        }
        deeds.push(
            chip("close", "Close", false).on_click(Self::act(cx, |s| s.sat.lists.form = None)),
        );
        let kind = self
            .label("Kind", "Kind of frequency", cx)
            .flex_none()
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim));
        column()
            .flex_none()
            .gap(px(tight(8.0)))
            .p(px(tight(10.0)))
            .rounded(px(tight(11.0)))
            .border_1()
            .border_color(rgb(hue().line))
            .child(kind)
            .child(kinds)
            .child(beside([
                field("Down, MHz", DOWN, "145.960", cx),
                field("Up, MHz", UP, "435.250", cx),
            ]))
            .child(copies)
            .when(transponder, |d| {
                let straight = form.straight;
                d.child(beside([field("Width, kHz", WIDTH, "50", cx), None]))
                    .child(
                        line()
                            .id("line inverting")
                            .child(self.label("Inverting", "Inverting", cx).flex_1())
                            .child(
                                checkbox("Inverting", !straight)
                                    .on_click(Self::act(cx, move |s| {
                                        s.change_channel_form(|f| f.straight = !straight)
                                    })),
                            ),
                    )
            })
            .child(above("Receive mode"))
            .child(modes.id("receive modes"))
            .when(sends, |d| {
                d.child(above("Send mode"))
                    .child(send_modes.id("send modes"))
            })
            .when(form.kind == Kind::Repeater, |d| {
                d.child(beside([
                    field("CTCSS tone, Hz", TONE, "None", cx),
                    field("Arming tone, Hz", ARM, "None", cx),
                ]))
            })
            .child(beside([
                field("Name", NAME, form.kind.label(), cx),
                field("Comment", COMMENT, "None", cx),
            ]))
            .child(wrap(deeds))
    }
}
