// SPDX-License-Identifier: MPL-2.0

//! The FT8 screen: the waterfall of the channel, and beside it everything that was read.

use gpui::{Context, Div, SharedString, Stateful, div, px, rgb};

use super::*;
use crate::borders::{Border, Part};
use crate::ft8::needed::{ALARM, FRESH, FROM, NEEDED, Room, THINGS, letters_of, step_word};
use crate::ft8::send::{CALL, CALLS, LOG};
use crate::ft8::{DRAWN, Heard, PROTOCOL, READ, REPORT, SHOWN, SHOWN_CHOICES, Worked, places};
use crate::log_tools::LISTENS;
use crate::screen::mhz;
use crate::transceiver::send::ALLOWED;
use crate::words::prelude::*;
use perfect_sdr_entity::{Roster, Step};

/// Widths of the columns of the list: time, strength, tone, and what was worked before.
fn widths() -> [f32; 4] {
    [
        wide(sized(66.0, 58.0)),
        wide(sized(34.0, 30.0)),
        wide(sized(44.0, 38.0)),
        wide(sized(60.0, 54.0)),
    ]
}

impl Station {
    pub(super) fn ft8_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let reads = self.is_on(READ);
        let protocols = crate::ft8::PROTOCOLS.iter().map(|p| (*p, *p));
        let chosen = Some(self.option(PROTOCOL));
        let head = self
            .head(Some("FT8"), cx)
            .child(self.radio_button(cx))
            .child(Self::segments(
                PROTOCOL,
                protocols,
                chosen,
                cx,
                Self::set_ft8_protocol,
            ))
            .child(
                dim(self.ft8_words())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .pl(px(tight(6.0))),
            )
            .children(self.info(READ, cx))
            .child(self.view_button(cx))
            .child(
                pictured(
                    READ,
                    if reads { "stop" } else { "play" },
                    if reads { "Stop" } else { "Read" },
                    !reads,
                )
                .on_click(Self::act(cx, Self::read_ft8)),
            );
        let waterfall = column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .rounded(px(tight(14.0)))
            .bg(rgb(hue().panel))
            .map(|d| match self.has_ft8_waterfall() {
                true => d.child(self.ft8_waterfall(cx)),
                false => d.items_center().justify_center().child(
                    dim("Choose a band, and everybody who sends there appears here.")
                        .px(px(tight(20.0))),
                ),
            })
            .child(rounded_off(tight(14.0), None));
        let left = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(tight(8.0)))
            .child(self.ft8_bands(cx))
            .child(waterfall);
        let list = column()
            .min_h_0()
            .gap(px(tight(8.0)))
            .child(self.ft8_list(cx))
            .child(self.ft8_sender(cx))
            .child(self.ft8_details(cx));
        let upright = self.is_upright();
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .map(|d| match upright {
                true => d
                    .flex_col()
                    .gap(px(tight(10.0)))
                    .child(left)
                    .child(list.flex_1().min_w_0()),
                false => d
                    .child(left)
                    .child(self.border(Border::Part(Part::Messages), cx))
                    .child(list.flex_none().w(px(self.extent(Part::Messages)))),
            });
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The usual frequencies.
    fn ft8_bands(&self, cx: &mut Context<Self>) -> Div {
        let tuned = self.receiver().map(|r| r.frequency + self.lift());
        let chips = places(self.ft8_protocol()).into_iter().map(|(name, hz)| {
            chip(
                SharedString::from(format!("ft8 {name}")),
                name,
                tuned == Some(hz),
            )
            .on_click(Self::act(cx, move |s| s.read_ft8_at(hz)))
        });
        wrap(chips.collect::<Vec<_>>())
            .flex_none()
            .children(self.info("FT8 bands", cx))
    }

    fn ft8_list(&self, cx: &mut Context<Self>) -> Div {
        let choices = SHOWN_CHOICES.iter().map(|c| (*c, *c));
        let filter = Self::segments(SHOWN, choices, Some(self.option(SHOWN)), cx, |s, c| {
            s.set_option(SHOWN, c)
        });
        let clear = chip("clear ft8", "Clear", false).on_click(Self::act(cx, Self::clear_ft8));
        let choosing = self.is_choosing_ft8();
        let what = chip("choose needed", "What is needed", choosing)
            .on_click(Self::act(cx, Self::choose_ft8_needed));
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(filter)
            .children(self.info(SHOWN, cx))
            .child(what)
            .children(self.info("FT8 marks", cx))
            .child(div().flex_1())
            .child(clear);
        if choosing {
            return card()
                .flex_1()
                .min_h_0()
                .gap(px(tight(6.0)))
                .child(head)
                .child(self.ft8_needed(cx));
        }
        let width = match self.is_upright() {
            true => self.window.0 - RAIL,
            false => self.extent(Part::Messages),
        };
        let room = Room::of(width / wide(1.0));
        let mut slot = None;
        let lines: Vec<_> = self
            .ft8_heard()
            .take(DRAWN)
            .map(|heard| {
                let is_first = slot != Some(heard.start);
                slot = Some(heard.start);
                self.ft8_line(heard, is_first, room, cx)
            })
            .collect();
        let content = match lines.is_empty() {
            true => dim(match self.is_on(READ) {
                true => "Nothing yet. A slot lasts 15 seconds in FT8 and 7.5 in FT4.",
                false => "Messages are listed here, the newest first.",
            })
            .into_any_element(),
            false => {
                let list = column()
                    .id("ft8 messages")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(lines);
                self.scrolls("ft8 messages", list, cx).into_any_element()
            }
        };
        card()
            .flex_1()
            .min_h_0()
            .gap(px(tight(6.0)))
            .child(head)
            .child(content)
    }

    /// Which stations are needed, and what happens when one is heard.
    fn ft8_needed(&self, cx: &mut Context<Self>) -> AnyElement {
        let wanted = self.ft8_wanted();
        let cell = || row().flex_none().w(px(wide(58.0))).justify_center();
        let head = row()
            .flex_none()
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim))
            .child(self.label("Needed if new", NEEDED, cx).flex_1())
            .children(Step::ALL.map(|step| cell().child(step_word(step))));
        let things = THINGS.map(|thing| {
            let ticks = Step::ALL.map(|step| {
                let on = wanted.has(thing, step);
                let id = SharedString::from(format!("needed {} {}", thing.label(), step.label()));
                let name = crate::ft8::needed::reason_words(thing, step);
                cell().child(
                    checkbox(id, on)
                        .named(name)
                        .on_click(Self::act(cx, move |s| s.toggle_ft8_wanted(thing, step))),
                )
            });
            line()
                .child(div().flex_1().child(thing.label()))
                .children(ticks)
        });
        let unconfirmed = line()
            .child(div().flex_1().child("Also what is not confirmed yet"))
            .child(
                checkbox("Also what is not confirmed yet", wanted.unconfirmed)
                    .on_click(Self::act(cx, Self::toggle_ft8_unconfirmed)),
            );
        let content = column()
            .id("ft8 needed")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(head)
            .children(things)
            .child(unconfirmed)
            .child(self.option_row("Stations", FROM, cx))
            .child(self.switch_row(FRESH, FRESH, cx))
            .child(self.switch_row(ALARM, ALARM, cx));
        self.scrolls("ft8 needed", content, cx).into_any_element()
    }

    fn ft8_line(
        &self,
        heard: &Heard,
        is_first: bool,
        room: Room,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = heard.id;
        let chosen = self.ft8_chosen().is_some_and(|c| c.id == id);
        let [time, snr, tone, worked] = widths();
        let color = match (chosen, heard.for_me, heard.cq) {
            (true, ..) => hue().selected_text,
            (_, true, _) => hue().accent,
            // Without room for the words it shows in the color.
            _ if !room.words && heard.worked == Worked::Same => hue().text_faint,
            (_, _, true) => hue().text_strong,
            _ => hue().text,
        };
        let soft = match chosen {
            true => hue().selected_text,
            false => hue().text_dim,
        };
        let small_part = |width: f32, words: String| {
            div()
                .flex_none()
                .w(px(width))
                .text_size(px(small()))
                .text_color(rgb(soft))
                .child(words)
        };
        let clock = match is_first {
            true => clock_at(heard.start),
            false => String::new(),
        };
        let known = match heard.worked {
            Worked::No => "",
            Worked::Before => "before",
            Worked::Same => "in log",
        };
        let members = &heard.worth.members;
        let lists = [(Roster::Lotw, "L"), (Roster::Eqsl, "e")];
        let lists = lists.map(|(r, sign)| if members.is_in(r) { sign } else { "" });
        row()
            .id(("heard", id as usize))
            .flex_none()
            .h(px(sized(40.0, 24.0)))
            .px(px(tight(6.0)))
            .gap(px(tight(6.0)))
            .whitespace_nowrap()
            .cursor_pointer()
            .rounded(px(tight(6.0)))
            .when(is_first, |d| {
                d.border_t_1().border_color(rgb(hue().line)).rounded_none()
            })
            .when(chosen, |d| d.bg(rgb(hue().selected)).pressed(true))
            .child(small_part(time, clock))
            .child(small_part(snr, heard.report()).text_right())
            .when(room.tone, |d| {
                d.child(small_part(tone, format!("{:.0}", heard.tone)).text_right())
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .pl(px(tight(6.0)))
                    .text_color(rgb(color))
                    .when(heard.cq || heard.for_me, |d| d.font_weight(BOLD))
                    .child(heard.text.clone()),
            )
            .when(!known.is_empty() && room.words, |d| {
                d.child(small_part(worked, known.into()).text_right())
            })
            .when(room.words, |d| {
                d.child(small_part(wide(20.0), lists.concat()).text_right())
            })
            .child(
                letters_of(&heard.worth.standings, wide(sized(16.0, 13.0)))
                    .when(chosen, |d| d.bg(rgb(hue().panel)).rounded(px(3.0))),
            )
            .on_click(Self::act(cx, move |s| s.choose_heard(id)))
    }

    /// What is sent, and the button for a call.
    fn ft8_sender(&self, cx: &mut Context<Self>) -> Div {
        let runs = self.is_ft8_sending();
        let [title, about] = self.ft8_sending_words();
        let (picture, label) = match runs {
            true => ("stop", "Stop sending"),
            false => ("play", "Call CQ"),
        };
        let button = pictured("call ft8", picture, label, runs)
            .on_click(Self::act(cx, Self::press_ft8_call));
        let calls = CALLS.iter().map(|c| (*c, *c));
        let to = Self::segments(CALL, calls, Some(self.option(CALL)), cx, |s, c| {
            s.set_option(CALL, c)
        });
        let words = column()
            .flex_1()
            .min_w_0()
            .child(headline(title).truncate())
            .child(dim(about).truncate());
        let whom = row()
            .flex_none()
            .child(self.label("Call to", CALL, cx).flex_1())
            .child(to);
        let log = row()
            .flex_none()
            .child(self.label("Log finished contacts", LOG, cx).flex_1())
            .child(checkbox(LOG, self.is_on(LOG)).on_click(Self::act(cx, |s| s.toggle(LOG))));
        let radio = row()
            .flex_none()
            .child(
                self.label("Send with the transceiver", ALLOWED, cx)
                    .flex_1(),
            )
            .child(
                checkbox(ALLOWED, self.is_on(ALLOWED))
                    .on_click(Self::act(cx, |s| s.toggle(ALLOWED))),
            );
        card()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                row()
                    .gap(px(tight(10.0)))
                    .child(words)
                    .children(self.info("FT8 sending", cx))
                    .child(button),
            )
            .children(self.ft8_ways(cx))
            .child(whom)
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(8.0)))
                    .child(
                        dim("WSJT-X and JTAlert can log here too")
                            .flex_1()
                            .min_w_0(),
                    )
                    .children(self.info(LISTENS, cx))
                    .child(
                        chip("other programs", "Set up", false)
                            .on_click(Self::act(cx, |s| s.open_log_tools(5))),
                    ),
            )
            .children(self.air_rows(cx))
            .children(self.has_own_transceiver().then_some(radio))
            .child(log)
    }

    /// Who sent the message that is chosen, and what can be done with it.
    fn ft8_details(&self, cx: &mut Context<Self>) -> Div {
        let report = row()
            .flex_none()
            .child(self.label(REPORT, REPORT, cx).flex_1())
            .child(
                checkbox(REPORT, self.is_on(REPORT)).on_click(Self::act(cx, Self::toggle_report)),
            );
        let Some(heard) = self.ft8_chosen() else {
            return card().flex_none().py(px(tight(8.0))).child(report);
        };
        let [title, about] = self.heard_words(heard);
        let add = pictured("log heard", "log", "Add to logbook", false)
            .on_click(Self::act(cx, Self::log_chosen));
        let answer = pictured("answer ft8", "play", "Answer", MAIN)
            .on_click(Self::act(cx, Self::press_ft8_answer));
        let is_known = heard.call.is_some();
        card()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                row()
                    .gap(px(tight(10.0)))
                    .child(headline(title).flex_1().min_w_0().truncate())
                    .children(is_known.then_some(answer)),
            )
            .child(
                row()
                    .gap(px(tight(10.0)))
                    .child(dim(about).flex_1().min_w_0())
                    .children(is_known.then_some(add)),
            )
            .children(self.ft8_worth_words(heard).map(dim))
            .child(report)
    }
}

impl Station {
    /// What a contact would bring, and which lists the station is in.
    pub fn ft8_worth_words(&self, heard: &Heard) -> Option<String> {
        heard.call.as_ref()?;
        let mut all = vec![self.worth_of(heard), heard.worth.state.clone()];
        all.push(self.member_words(&heard.worth.members));
        all.retain(|w| !w.is_empty());
        (!all.is_empty()).then(|| all.join(", "))
    }

    /// The sender of a message with the place, and the rest in smaller letters.
    pub fn heard_words(&self, heard: &Heard) -> [String; 2] {
        let mut title = vec![heard.call.clone().unwrap_or("Unknown sender".into())];
        title.extend(heard.country.clone());
        if !heard.grid().is_empty() {
            title.push(heard.grid().to_string());
        }
        if let Some(km) = heard.km {
            title.push(crate::units::exactly(km));
        }
        let worked = match heard.worked {
            _ if heard.call.is_none() => "",
            Worked::No => ", not in your logbook",
            Worked::Before => ", in your logbook on another band or in another mode",
            Worked::Same => ", in your logbook on this band",
        };
        let about = format!(
            "{} dB, {:.0} Hz, {} MHz, {:+.1} s{worked}",
            heard.report(),
            heard.tone,
            mhz(heard.frequency),
            heard.late
        );
        [title.join(", "), about]
    }
}
