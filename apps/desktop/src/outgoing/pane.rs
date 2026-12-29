// SPDX-License-Identifier: MPL-2.0

//! The place where text is written and sent, below what is read: the text with what is out crossed out, the buttons, the
//! macros, and how far it is.

use gpui::{
    Context, Div, HighlightStyle, SharedString, Stateful, StrikethroughStyle, StyledText, canvas,
    div, point, px, rgb,
};

use super::options::*;
use super::tone::STEP;
use super::*;
use crate::screen::mhz;
use crate::theme::*;
use crate::transmit::SPEED;
use crate::windows::Module;
use crate::words::prelude::*;
use crate::words::raw;

/// Lines of the text.
const LINES: f32 = 3.0;
/// And below a talk.
const TALK_LINES: f32 = 2.0;
/// So much of what was sent is drawn, in bytes.
const SHOWN: usize = 600;
/// Contacts below the text.
const LAST: usize = 4;

/// The keys as they stand on the buttons.
const ENTER: &str = "Enter";
const STAY_KEYS: &str = if cfg!(target_os = "macos") {
    "Cmd Enter"
} else {
    "Ctrl Enter"
};
const PAUSE_KEYS: &str = if cfg!(target_os = "macos") {
    "Cmd P"
} else {
    "Ctrl P"
};

/// For the page with all keys in the settings.
pub const KEYS: [(&str, &str); 4] = [
    ("Send the text and receive again", ENTER),
    ("Send and stay on the air", STAY_KEYS),
    ("Pause sending or go on", PAUSE_KEYS),
    ("Stop sending", "Escape"),
];

/// The end of a text.
fn end_of(text: &str) -> &str {
    let mut from = text.len().saturating_sub(SHOWN);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    &text[from..]
}

impl Station {
    /// The button that opens the fields for sending.
    pub fn write_button(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let is_open = self.outgoing.is_open;
        self.can_write().then(|| {
            chip("write", "Write", is_open).on_click(Self::act(cx, |s| {
                s.outgoing.is_open = !s.outgoing.is_open;
                s.editing = None;
                if s.outgoing.is_open && !phone() {
                    s.edit(TEXT);
                }
            }))
        })
    }

    /// A button that opens the list of an option.
    pub fn option_chip(
        &self,
        name: &'static str,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let places = self.places.clone();
        chip(name, self.option(name), false)
            .relative()
            .child(" ▾")
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Opener(name), bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .on_click(Self::act(cx, move |s| {
                let place = s.places.borrow().get(&Place::Opener(name)).copied();
                s.popup = place.map(|p| Popup {
                    name,
                    position: point(p.left(), p.bottom() + px(4.0)),
                });
            }))
    }

    /// The text that was sent, that is on its way and that is typed, one behind the other.
    fn written(&self, empty: &'static str, lines: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let editing = self.editing == Some(TEXT);
        let typed = self.text(TEXT);
        let (sent, waits) = self.said_parts();
        let sent = end_of(sent);
        let height = wide(21.0);
        let is_blank = sent.is_empty() && waits.is_empty() && typed.is_empty();
        let text = if is_blank && !editing {
            dim(empty)
        } else {
            let mut all = format!("{sent}{waits}");
            // The next line would begin a new one on the air too.
            if !all.is_empty() && !typed.is_empty() && !self.is_paused() && !self.is_on(LETTERS) {
                all.push('\n');
            }
            all.push_str(typed);
            let soft = Some(rgb(hue().text_dim).into());
            let mut marks = Vec::new();
            if !sent.is_empty() {
                let out = HighlightStyle {
                    color: soft,
                    strikethrough: Some(StrikethroughStyle {
                        thickness: px(1.0),
                        color: soft,
                    }),
                    ..Default::default()
                };
                marks.push((0..sent.len(), out));
            }
            let start = all.len() - typed.len();
            marks.extend(self.chosen_look(TEXT, start));
            let text = StyledText::new(SharedString::from(all)).with_highlights(marks);
            self.typed_lines(TEXT, start, text, cx)
        };
        div()
            .id(TEXT)
            .relative()
            .flex()
            .flex_col()
            // The newest line is always in sight.
            .justify_end()
            .flex_1()
            .min_w(px(150.0))
            .h(px(height * lines + 12.0))
            .px(px(8.0))
            .py(px(5.0))
            .overflow_hidden()
            .rounded(px(theme().radius))
            .border_1()
            .border_color(rgb(match editing {
                true => hue().text_strong,
                false => hue().input_line,
            }))
            .bg(rgb(hue().input))
            .cursor(gpui::CursorStyle::IBeam)
            .text_size(px(normal()))
            .line_height(px(height))
            .text_color(rgb(hue().text_strong))
            .text_field(TEXT)
            .named(TEXT)
            .valued(raw(typed))
            .children(editing.then(|| self.typed_place(TEXT)))
            .child(text.flex_none().w_full().min_h_full())
            .on_click(Self::act(cx, |s| s.edit(TEXT)))
    }

    /// The fields and buttons below what is read, while they are open.
    pub fn write_rows(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.can_write() || !(self.outgoing.is_open || self.is_outgoing()) {
            return None;
        }
        let has_packets = self.has_packets();
        let gap = px(tight(8.0));
        let row = || div().flex().flex_wrap().items_center().gap(gap);
        let to = has_packets.then(|| {
            div()
                .flex_none()
                .w(px(wide(110.0)))
                .child(self.field(TO, "To everybody", cx))
        });
        let empty = match has_packets {
            true => "Text of the message",
            false => "Type here, Enter sends",
        };
        let write = div()
            .flex()
            .items_start()
            .gap(gap)
            .children(to)
            .child(self.written(empty, LINES, cx))
            .children(self.info(if has_packets { TO } else { TEXT }, cx));
        let is_more = !has_packets && self.is_on(MORE);
        let macros = (!has_packets).then(|| self.macro_row(chip, cx)).flatten();
        let contacts = self.is_on(CONTACTS).then(|| self.contacts_below());
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(gap)
                .child(write)
                .child(self.sending_buttons(chip, cx))
                .when(is_more, |d| d.child(self.sending_choices(chip, cx)))
                .children(self.picture_choices(chip, cx).filter(|_| !has_packets))
                .children(macros)
                .child(row().child(self.state_line()).children(self.level_row(cx)))
                .children(contacts),
        )
    }

    /// Send, pause, stop and what else is done with the text.
    fn sending_buttons(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let gap = px(tight(8.0));
        // On a phone there are no keys, and little room.
        let with_keys = |button: Stateful<Div>, keys: &'static str| {
            button.when(desk(), |d| {
                d.child(
                    div()
                        .ml(px(6.0))
                        .text_size(px(small()))
                        .opacity(0.7)
                        .child(keys),
                )
            })
        };
        let has_text = !self.text(TEXT).trim().is_empty();
        let (is_out, stays) = (self.is_outgoing(), self.stays_on_air());
        let has_packets = self.has_packets();
        let auto = match (has_packets, is_out && stays) {
            (true, _) => "Send",
            (_, true) => "End after the text",
            _ => "Auto",
        };
        let auto = with_keys(chip("send typed", auto, has_text), ENTER)
            .on_click(Self::act(cx, Self::send_and_end));
        let stay = (!has_packets).then(|| {
            with_keys(chip("send and stay", "Send", stays), STAY_KEYS)
                .pressed(stays)
                .on_click(Self::act(cx, Self::send_and_stay))
        });
        let is_text = self
            .outgoing
            .run
            .as_ref()
            .is_some_and(|r| r.signal.is_some());
        let pause = is_text.then(|| {
            let (label, is_paused) = match self.is_paused() {
                true => ("Go on", true),
                false => ("Pause", false),
            };
            with_keys(chip("pause sending", label, is_paused), PAUSE_KEYS)
                .on_click(Self::act(cx, Self::pause_or_go_on))
        });
        let stop = self.has_outgoing().then(|| {
            with_keys(chip("stop outgoing", "Stop", false), "Esc")
                .bg(rgb(hue().transmit))
                .text_color(rgb(ON_RED))
                .on_click(Self::act(cx, Self::stop_outgoing))
        });
        let place = has_packets.then(|| {
            chip("send place", "Position", false).on_click(Self::act(cx, |s| {
                let result = s.send_aprs_place();
                s.or_say(result);
            }))
        });
        let has_said = !self.outgoing.said.is_empty();
        let again = (has_said && !has_packets)
            .then(|| chip("send again", "Again", false).on_click(Self::act(cx, Self::press_again)));
        let clear = (has_said || has_text).then(|| {
            chip("clear text to send", "Clear", false)
                .named("Clear the text to send")
                .on_click(Self::act(cx, Self::clear_outgoing))
        });
        let file =
            chip("text file", "Text file", false).on_click(Self::act(cx, Self::choose_text_file));
        let is_more = self.is_on(MORE);
        let more = (!has_packets).then(|| {
            chip("sending options", "Options", is_more)
                .pressed(is_more)
                .on_click(Self::act(cx, |s| s.toggle(MORE)))
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(gap)
            .children(stay)
            .child(auto)
            .children(pause)
            .children(stop)
            .children(place)
            .children(again)
            .children(clear)
            .child(file)
            .children(more)
    }

    /// The switches for how text is sent.
    pub fn sending_choices(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let gap = px(tight(8.0));
        let is_code = self.mode_to_send() == "CW";
        let rx = self.receivers.get(self.selected_on(self.digital_place()));
        let has_side = rx.is_some_and(|r| matches!(r.mode, Mode::Usb | Mode::Lsb));
        let part = || div().flex().items_center().gap(px(4.0));
        let switch = |key: &'static str, label: &'static str, cx: &mut Context<Self>| {
            let on = self.is_on(key);
            part()
                .child(
                    chip(key, label, on)
                        .pressed(on)
                        .on_click(Self::act(cx, move |s| s.toggle(key))),
                )
                .children(self.info(key, cx))
        };
        let mut step = |id: &'static str, label: &'static str, name: &'static str, by: f64| {
            chip(id, label, false)
                .named(name)
                .on_click(Self::act(cx, move |s: &mut Self| s.move_own_tone(by)))
        };
        let steps = self.own_tone().map(|hz| {
            part()
                .child(step("own tone down", "\u{2212}", "Own tone lower", -STEP))
                .child(format!("{hz:.0} Hz"))
                .child(step("own tone up", "+", "Own tone higher", STEP))
        });
        let repeats = self.is_on(REPEAT);
        let repeat = part()
            .child(
                chip(REPEAT, "Repeat", repeats)
                    .pressed(repeats)
                    .on_click(Self::act(cx, Self::press_repeat)),
            )
            .child(self.option_chip(EVERY, chip, cx))
            .children(self.info(REPEAT, cx));
        let is_radio = self.outgoing_way() == Way::Radio;
        let has_both = is_radio && self.transceiver.status.portrait.has_two_keys;
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(gap)
            .child(switch(LETTERS, LETTERS, cx))
            .child(repeat)
            .when(has_side, |d| {
                d.child(switch(LOCK, LOCK, cx)).children(steps)
            })
            .when(!is_code, |d| {
                let is_video = self.is_on(VIDEO);
                d.child(switch(RSID, "RSID", cx))
                    .child(switch(VIDEO, "Video ID", cx))
                    .when(is_video, |d| {
                        d.child(self.option_chip(VIDEO_TEXT, chip, cx))
                            .child(self.option_chip(VIDEO_WAY, chip, cx))
                    })
            })
            .when(is_code && is_radio, |d| {
                d.child(
                    part()
                        .child(self.option_chip(MORSE_BY, chip, cx))
                        .child(self.keyer_button(chip, cx))
                        .children(self.info(MORSE_BY, cx)),
                )
            })
            .when(has_both && !is_code, |d| {
                d.child(
                    part()
                        .child(self.option_chip(DATA_KEY, chip, cx))
                        .children(self.info(DATA_KEY, cx)),
                )
            })
            .child(switch(CONTACTS, CONTACTS, cx))
    }

    /// How far it is, and where the signal goes.
    fn state_line(&self) -> Div {
        let is_band = matches!(
            self.digital_work(),
            DigitalWork::Band(_) | DigitalWork::MorseBand
        );
        let rx = self.receivers.get(self.selected_on(self.digital_place()));
        let is_code = rx.is_some_and(|r| r.mode == Mode::Cw);
        let to = (is_band && !is_code).then(|| match self.answered() {
            Some(hz) => format!("To {} MHz", mhz(hz)),
            None => "Click Answer beside a station first".into(),
        });
        div()
            .flex()
            .flex_1()
            .gap(px(tight(12.0)))
            .min_w_0()
            .whitespace_nowrap()
            .text_size(px(small()))
            .child(dim(self.outgoing_words()).flex_none())
            .children(to.map(|to| dim(to).flex_none()))
    }

    /// How strong it is sent, on the way it goes.
    pub fn level_row(&self, cx: &mut Context<Self>) -> Option<Div> {
        let label = match self.outgoing_way() {
            Way::Test => return None,
            Way::Air => crate::transmit::POWER,
            Way::Radio => crate::transceiver::send::LEVEL,
        };
        let words = match self.outgoing_way() {
            Way::Air => self.power_words(),
            _ => format!("{:.0} %", self.value(Slider::Sent)),
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(tight(8.0)))
                .text_size(px(small()))
                .child(self.label(label, label, cx))
                .child(
                    div()
                        .flex()
                        .w(px(wide(110.0)))
                        .child(self.slider(Slider::Sent, cx)),
                )
                .child(div().min_w(px(wide(44.0))).child(words)),
        )
    }

    /// The speed for sending, to be typed or moved, for the strip that reads Morse code.
    pub fn morse_send_speed(&self, slider: Slider, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tight(8.0)))
            .text_size(px(small()))
            .child(self.label("Send", SPEED, cx))
            .child(
                div()
                    .flex()
                    .w(px(wide(100.0)))
                    .child(self.slider(slider, cx)),
            )
            .child(div().w(px(wide(46.0))).child(self.field(SPEED, "20", cx)))
            .child(dim("wpm"))
    }

    /// What is written below a talk: the quick texts, the field with Send, and how far it is. The rest is in the menu of the
    /// talk.
    pub fn talk_rows(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.can_write() {
            return None;
        }
        let has_packets = self.has_packets();
        let gap = px(tight(8.0));
        let texts = (!has_packets && !self.is_out(Module::DigitalMacros))
            .then(|| self.quick_texts(chip, cx))
            .flatten();
        let to = has_packets.then(|| {
            div()
                .flex_none()
                .w(px(wide(110.0)))
                .child(self.field(TO, "To everybody", cx))
        });
        let empty = match has_packets {
            true => "Text of the message",
            false => "Type here, Enter sends",
        };
        let has_text = !self.text(TEXT).trim().is_empty();
        let (is_out, stays) = (self.is_outgoing(), self.stays_on_air());
        let is_red = self.outgoing_way() != Way::Test;
        let send = match is_out && stays && !has_packets {
            true => "End after the text",
            false => "Send",
        };
        let height = px(wide(21.0) * TALK_LINES + 12.0);
        let send = chip("send typed", send, false)
            .h(height)
            .px(px(tight(18.0)))
            .font_weight(BOLD)
            .bg(rgb(if is_red {
                hue().transmit
            } else {
                hue().selected
            }))
            .text_color(rgb(if is_red { ON_RED } else { hue().selected_text }))
            .on_click(Self::act(cx, Self::send_and_end));
        let stop = self.has_outgoing().then(|| {
            chip("stop outgoing", "Stop", false)
                .h(height)
                .px(px(tight(18.0)))
                .on_click(Self::act(cx, Self::stop_outgoing))
        });
        let write = div()
            .flex()
            .items_center()
            .gap(gap)
            .children(to)
            .child(self.written(empty, TALK_LINES, cx))
            .children(self.info(if has_packets { TO } else { TEXT }, cx))
            .children(stop)
            .child(send);
        let has_said = !self.outgoing.said.is_empty();
        let is_text = self
            .outgoing
            .run
            .as_ref()
            .is_some_and(|r| r.signal.is_some());
        let mut more = Vec::new();
        if has_packets {
            let place = chip("send place", "Send my position", false);
            more.push(place.on_click(Self::act(cx, |s| {
                let result = s.send_aprs_place();
                s.or_say(result);
            })));
        }
        if is_text {
            let (label, is_paused) = match self.is_paused() {
                true => ("Go on", true),
                false => ("Pause", false),
            };
            let pause = chip("pause sending", label, is_paused);
            more.push(pause.on_click(Self::act(cx, Self::pause_or_go_on)));
        }
        if !has_packets && (has_text || is_out) {
            let stay = chip("send and stay", "Send and stay on the air", stays);
            more.push(
                stay.pressed(stays)
                    .on_click(Self::act(cx, Self::send_and_stay)),
            );
        }
        if has_said && !has_packets {
            let again = chip("send again", "Again", false);
            more.push(again.on_click(Self::act(cx, Self::press_again)));
        }
        if has_said || has_text {
            let clear = chip("clear text to send", "Clear", false).named("Clear the text to send");
            more.push(clear.on_click(Self::act(cx, Self::clear_outgoing)));
        }
        let contacts = self.is_on(CONTACTS).then(|| self.contacts_below());
        // Before that the line below says where it goes.
        let is_busy = self.has_outgoing() || has_said;
        let has_line = is_busy || !more.is_empty();
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(gap)
                .children(texts)
                .child(write)
                .children(self.picture_choices(chip, cx).filter(|_| !has_packets))
                .children(has_line.then(|| {
                    let line = div().flex().flex_wrap().items_center().gap(gap);
                    line.children(more)
                        .children(is_busy.then(|| self.state_line()))
                }))
                .children(contacts),
        )
    }

    fn contacts_below(&self) -> Div {
        let line = |c: &crate::records::Contact| {
            div()
                .flex()
                .gap(px(tight(12.0)))
                .min_w_0()
                .whitespace_nowrap()
                .child(dim(format!("{} {}", c.date, c.time)).flex_none())
                .child(
                    div()
                        .flex_none()
                        .min_w(px(wide(70.0)))
                        .font_weight(BOLD)
                        .child(raw(&c.call)),
                )
                .child(div().flex_none().child(raw(&c.band)))
                .child(div().flex_none().child(raw(&c.mode)))
                .child(div().min_w_0().truncate().child(raw(&c.name)))
        };
        let rows: Vec<_> = self.contacts.iter().take(LAST).map(line).collect();
        let is_empty = rows.is_empty();
        div()
            .flex()
            .flex_col()
            .text_size(px(small()))
            .line_height(px(wide(19.0)))
            .children(rows)
            .when(is_empty, |d| d.child(dim("No contacts yet")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_cut_between_letters() {
        assert_eq!(end_of("short"), "short");
        let long = "\u{e9}".repeat(SHOWN);
        let end = end_of(&long);
        assert!(end.len() <= SHOWN && end.chars().all(|c| c == '\u{e9}'));
    }
}
