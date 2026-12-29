// SPDX-License-Identifier: MPL-2.0

//! What was read in FT8, message by message, and which stations are needed.

use gpui::{Context, Div, SharedString, Stateful, div, px, rgb};

use super::*;
use crate::ft8::needed::{ALARM, FRESH, FROM, NEEDED, Room, THINGS, letters_of, step_word};
use crate::ft8::{DRAWN, Heard, READ, Worked};
use crate::screen::mhz;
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
    /// Every message by itself, the newest first. `width` is that of the list.
    pub fn ft8_messages(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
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
        let empty = lines.is_empty().then(|| {
            dim(match self.is_on(READ) {
                true => "Nothing yet. A slot lasts 15 seconds in FT8 and 7.5 in FT4.",
                false => "Messages are listed here, the newest first.",
            })
        });
        let list = column()
            .id("ft8 messages")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(empty)
            .children(lines);
        self.scrolls("ft8 messages", list, cx).into_any_element()
    }

    /// Which stations are needed, and what happens when one is heard.
    pub fn ft8_needed(&self, cx: &mut Context<Self>) -> AnyElement {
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
