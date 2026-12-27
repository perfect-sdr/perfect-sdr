// SPDX-License-Identifier: MPL-2.0

//! FT8 and FT4 on a phone: the bands, the waterfall of the channel, and what was read.

use gpui::{AnyElement, Context, SharedString, div, px, rgb};

use super::kit::*;
use crate::ft8::needed::{
    ALARM, FRESH, FROM, FROM_CHOICES, NEEDED, THINGS, letters_of, reason_words, step_word,
};
use crate::ft8::send::{CALL, CALLS, LOG};
use crate::ft8::{DRAWN, Heard, PROTOCOL, PROTOCOLS, READ, REPORT, SHOWN, SHOWN_CHOICES, places};
use crate::station::*;
use crate::theme::*;
use crate::transceiver::send::ALLOWED;
use crate::transmit::ON_AIR;
use crate::words::prelude::*;
use perfect_sdr_entity::Step;

/// Lines that a phone draws.
const LINES: usize = DRAWN / 3;

impl Station {
    pub fn ft8_phone(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let lies = area.0 > area.1;
        let view = flat("view", "View").on_click(Self::act(cx, Self::open_view));
        let title = self.small_title("FT8 and FT4", Some(view), cx);
        let waterfall = div()
            .relative()
            .flex_none()
            .overflow_hidden()
            .bg(rgb(hue().well))
            .map(|d| match lies {
                true => d.w(px(area.0 * 0.5)).h_full(),
                false => d.w_full().h(px((area.1 * 0.36).max(180.0))),
            })
            .children(self.has_ft8_waterfall().then(|| self.ft8_waterfall(cx)));
        let tuned = self.receiver().map(|r| r.frequency + self.lift());
        let bands = places(self.ft8_protocol()).into_iter().map(|(name, hz)| {
            chip(
                SharedString::from(format!("ft8 {name}")),
                name,
                tuned == Some(hz),
            )
            .on_click(Self::act(cx, move |s| s.read_ft8_at(hz)))
        });
        let bands = strip("ft8 bands", bands.collect::<Vec<_>>());
        let protocols = PROTOCOLS.iter().map(|p| {
            chip(*p, *p, self.option(PROTOCOL) == *p)
                .on_click(Self::act(cx, move |s| s.set_ft8_protocol(p)))
        });
        let protocols = segments(protocols.collect::<Vec<_>>());
        let shown = SHOWN_CHOICES.iter().map(|c| {
            chip(*c, *c, self.option(SHOWN) == *c)
                .on_click(Self::act(cx, move |s| s.set_option(SHOWN, c)))
        });
        let shown = segments(shown.collect::<Vec<_>>());
        let mut content = vec![
            protocols.into_any_element(),
            bands.into_any_element(),
            row()
                .flex_none()
                .px(px(SIDES))
                .py(px(8.0))
                .child(dim(self.ft8_words()).flex_1())
                .children(self.info(READ, cx))
                .into_any_element(),
        ];
        let beside = match lies {
            true => Some(waterfall),
            false => {
                content.push(waterfall.into_any_element());
                None
            }
        };
        if self.is_ft8_sending() {
            let [title, about] = self.ft8_sending_words();
            let sent = entry("ft8 sent").child(two_lines(title, about));
            content.push(sent.into_any_element());
        }
        let ways = self.ft8_ways(cx).into_iter();
        content.extend(ways.map(|w| w.px(px(SIDES)).py(px(6.0)).into_any_element()));
        content.push(shown.into_any_element());
        let choosing = self.is_choosing_ft8();
        content.push(
            row()
                .flex_none()
                .px(px(SIDES))
                .py(px(6.0))
                .gap(px(8.0))
                .child(
                    chip("choose needed", "What is needed", choosing)
                        .on_click(Self::act(cx, Self::choose_ft8_needed)),
                )
                .children(self.info("FT8 marks", cx))
                .into_any_element(),
        );
        if choosing {
            content.extend(self.ft8_needed_lines(cx));
        }
        let lines: Vec<_> = match choosing {
            true => Vec::new(),
            false => self.ft8_heard().take(LINES).cloned().collect(),
        };
        if lines.is_empty() && !choosing {
            let words = match self.is_on(READ) {
                true => "Nothing yet. A slot lasts 15 seconds in FT8 and 7.5 in FT4.",
                false => "Choose a band, and everybody who sends there appears here.",
            };
            content.push(remark(words).into_any_element());
        }
        content.extend(lines.iter().map(|h| self.heard_entry(h, cx)));
        content.push(caption("Send").into_any_element());
        let calls = CALLS.iter().map(|c| {
            let id = SharedString::from(format!("answer {c}"));
            chip(id, *c, self.option(CALL) == *c)
                .on_click(Self::act(cx, move |s| s.set_option(CALL, c)))
        });
        let calls = segments(calls.collect::<Vec<_>>());
        content.push(
            row()
                .flex_none()
                .px(px(SIDES))
                .child(self.label("Who shall answer a call", CALL, cx).flex_1())
                .children(self.info("FT8 sending", cx))
                .into_any_element(),
        );
        content.push(calls.into_any_element());
        if self.has_transmitter() || self.sends_on_air() {
            content.push(self.switch_line(ON_AIR, ON_AIR, cx));
            let power = self.power_words();
            content.push(self.sheet_slider("Power", Slider::Power, power, cx));
        }
        if self.has_own_transceiver() {
            content.push(self.switch_line("Send with the transceiver", ALLOWED, cx));
        }
        content.push(self.switch_line("Log finished contacts", LOG, cx));
        content.push(self.deed_line("WSJT-X and JTAlert", "Set up", cx, |s| s.open_log_tools(5)));
        content.push(caption("PSK Reporter").into_any_element());
        content.push(
            entry(REPORT)
                .named("Report who I hear")
                .child(self.label("Report who I hear", REPORT, cx).flex_1())
                .role(Role::Switch)
                .pressed(self.is_on(REPORT))
                .named("Report who I hear")
                .child(toggle(self.is_on(REPORT)))
                .on_click(Self::act(cx, Self::toggle_report))
                .into_any_element(),
        );
        content.extend(self.which_receiver(cx));
        let reads = self.is_on(READ);
        let is_known = self.ft8_chosen().is_some_and(|h| h.call.is_some());
        let foot = match (self.is_ft8_sending(), is_known) {
            (true, _) => vec![
                large_button("call ft8", "Stop sending", true)
                    .on_click(Self::act(cx, Self::press_ft8_call)),
            ],
            (_, true) => vec![
                large_button("log heard", "Add to logbook", false)
                    .on_click(Self::act(cx, Self::log_chosen)),
                large_button("answer ft8", "Answer", true)
                    .on_click(Self::act(cx, Self::press_ft8_answer)),
            ],
            _ => {
                let read = large_button(READ, if reads { "Stop" } else { "Read" }, !reads)
                    .on_click(Self::act(cx, Self::read_ft8));
                let call = large_button("call ft8", "Call CQ", false)
                    .on_click(Self::act(cx, Self::press_ft8_call));
                match reads {
                    true => vec![read, call],
                    false => vec![read],
                }
            }
        };
        let Some(waterfall) = beside else {
            let page = self.rolls("ft8", title, content, cx);
            return self.with_foot(page, foot, cx);
        };
        let list = self.rolls("ft8", div(), content, cx);
        let list = self.with_foot(list, foot, cx);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(
                row()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .child(waterfall)
                    .child(list),
            )
            .into_any_element()
    }

    /// Which stations are needed, and what happens when one is heard.
    fn ft8_needed_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wanted = self.ft8_wanted();
        let mut all = vec![
            row()
                .flex_none()
                .px(px(SIDES))
                .child(self.label("Needed if new", NEEDED, cx))
                .into_any_element(),
        ];
        for thing in THINGS {
            let steps = Step::ALL.map(|step| {
                let id = SharedString::from(format!("needed {} {}", thing.label(), step.label()));
                chip(id, step_word(step), wanted.has(thing, step))
                    .named(reason_words(thing, step))
                    .on_click(Self::act(cx, move |s| s.toggle_ft8_wanted(thing, step)))
            });
            all.push(caption(thing.label()).pt(px(8.0)).into_any_element());
            all.push(segments(steps).into_any_element());
        }
        all.push(
            Self::tick_line(
                "needed unconfirmed",
                "Also what is not confirmed yet",
                "",
                wanted.unconfirmed,
            )
            .on_click(Self::act(cx, Self::toggle_ft8_unconfirmed))
            .into_any_element(),
        );
        let from = FROM_CHOICES.iter().map(|c| {
            chip(*c, *c, self.option(FROM) == *c)
                .on_click(Self::act(cx, move |s| s.set_option(FROM, c)))
        });
        let from: Vec<_> = from.collect();
        all.push(
            row()
                .flex_none()
                .px(px(SIDES))
                .pt(px(12.0))
                .child(self.label("Stations", FROM, cx))
                .into_any_element(),
        );
        all.push(segments(from).into_any_element());
        all.push(self.switch_line(FRESH, FRESH, cx));
        all.push(self.switch_line(ALARM, ALARM, cx));
        all
    }

    fn heard_entry(&self, heard: &Heard, cx: &mut Context<Self>) -> AnyElement {
        let id = heard.id;
        let chosen = self.ft8_chosen().is_some_and(|c| c.id == id);
        let color = match (heard.for_me, heard.cq) {
            (true, _) => hue().accent,
            (_, true) => hue().text_strong,
            _ => hue().text,
        };
        let time = clock_at(heard.start);
        let about = match chosen {
            true => {
                let [title, about] = self.heard_words(heard);
                let worth = self.ft8_worth_words(heard);
                let all = [title, about].into_iter().chain(worth);
                all.collect::<Vec<_>>().join("\n")
            }
            false => format!("{time}, {} dB, {:.0} Hz", heard.report(), heard.tone),
        };
        entry(("heard", id as usize))
            .when(chosen, |d| d.bg(rgb(hue().header)))
            .child(two_lines(heard.text.clone(), about).text_color(rgb(color)))
            .child(letters_of(&heard.worth.standings, 17.0))
            .on_click(Self::act(cx, move |s| s.choose_heard(id)))
            .into_any_element()
    }
}
