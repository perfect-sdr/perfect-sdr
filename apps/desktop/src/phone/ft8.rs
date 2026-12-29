// SPDX-License-Identifier: MPL-2.0

//! FT8 and FT4 on a phone: every message by itself, and which stations are needed.

use gpui::{AnyElement, Context, SharedString, px, rgb};

use super::kit::*;
use crate::ft8::needed::{
    ALARM, FRESH, FROM, FROM_CHOICES, NEEDED, THINGS, letters_of, reason_words, step_word,
};
use crate::ft8::{DRAWN, Heard};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use perfect_sdr_entity::Step;

/// Lines that a phone draws.
const LINES: usize = DRAWN / 3;

impl Station {
    /// Every message by itself, the newest first, or what is needed.
    pub fn ft8_messages_phone(&self, cx: &mut Context<Self>) -> AnyElement {
        let content: Vec<_> = match self.is_choosing_ft8() {
            true => self.ft8_needed_lines(cx),
            false => {
                let lines: Vec<_> = self.ft8_heard().take(LINES).collect();
                let lines = lines.into_iter().map(|h| self.heard_entry(h, cx));
                lines.collect()
            }
        };
        let list = column()
            .id("ft8 messages")
            .flex_1()
            .min_h_0()
            .mx(px(-SIDES))
            .overflow_y_scroll()
            .children(content);
        self.scrolls("ft8 messages", list, cx).into_any_element()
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
