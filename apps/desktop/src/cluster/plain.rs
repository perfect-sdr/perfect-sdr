// SPDX-License-Identifier: MPL-2.0

//! The pieces of the DX spots screen that say things in plain words, the same on a computer, an iPad and a phone: what
//! one looks for, how near a station was heard, what is known about the chosen one, and what to do next. What they say
//! comes from `easy.rs`.

use gpui::{AnyElement, ClickEvent, Context, Div, SharedString, Stateful, div, px, rgb};
use perfect_sdr_cluster::{Kind, Spot};

use super::deeds::Deed;
use super::easy::{AIM, AIMS, chance, note_words, what_words};
use super::list::Row;
use crate::digital::kit::{bars, chip, mark, small_chip};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// The words of the first look, before any source is on.
pub const WELCOME: &str = "See who is on the air right now";
pub const WHAT: &str = "Radio amateurs all over the world tell each other whom they hear, and on which frequency. That is a spot. DX means a station far away.";
pub const HOW: &str =
    "Pick a station from the list and your radio goes there. If you hear it too, you can answer.";
pub const BEGIN: &str = "Show me who is on the air";
pub const HARMLESS: &str =
    "Turns on the spots from the web and from the parks. Nothing about you is sent.";
/// The parts of a line of the list, below an example.
pub const PARTS: [&str; 3] = [
    "Who is on the air",
    "Where to find them",
    "Who heard them. Near you is good",
];
/// What the list is called.
pub const TITLE: &str = "Who you could hear now";
pub const NOBODY: &str =
    "Press a station in the list. Here you see what is known about it, and what to do next.";

/// Something small below something larger.
fn pair(top: Div, below: impl Into<SharedString>) -> Div {
    column().min_w_0().child(top.truncate()).child(
        dim(below)
            .truncate()
            .text_size(px(small()))
            .line_height(px(wide(17.0))),
    )
}

/// The color of a box inside a card, so that buttons in it stand out.
fn ground() -> u32 {
    match crate::themes::is_bright() {
        true => hue().input,
        false => hue().well,
    }
}

/// One step of what to do, with its number or a tick if it is done.
fn step(
    number: usize,
    done: bool,
    now: bool,
    title: impl Into<SharedString>,
    about: impl Into<SharedString>,
    button: Option<Stateful<Div>>,
) -> Div {
    let green = theme().levels[1];
    let badge = row()
        .flex_none()
        .justify_center()
        .size(px(wide(22.0)))
        .rounded_full()
        .text_size(px(small()))
        .font_weight(BOLD)
        .map(|d| match done {
            true => d
                .bg(rgb(green))
                .child(icon("check", wide(13.0), hue().panel)),
            false => d
                .bg(rgb(hue().mark))
                .text_color(rgb(hue().text_strong))
                .child(number.to_string()),
        });
    let about = about.into();
    let words = column()
        .flex_1()
        .min_w_0()
        .child(div().text_color(rgb(hue().text_strong)).child(title.into()))
        .when(!about.is_empty(), |d| {
            d.child(
                dim(about)
                    .text_size(px(small()))
                    .line_height(px(wide(17.0))),
            )
        });
    row()
        .flex_none()
        .min_h(px(tap(46.0)))
        .px(px(tight(11.0)))
        .py(px(tight(7.0)))
        .gap(px(tight(11.0)))
        .rounded(px(tight(9.0)))
        .bg(rgb(ground()))
        .when(now, |d| d.border_1().border_color(rgb(hue().text_soft)))
        .child(badge)
        .child(words)
        .children(button)
}

impl Station {
    /// What somebody looks for, as large buttons beside the title. `has_room` adds what each one means.
    pub fn aim_tiles(&self, has_room: bool, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let chosen = self.spot_aim();
        let one = |(name, picture, about): (&'static str, &'static str, &'static str)| {
            let on = name == chosen;
            let color = match on {
                true => hue().selected_text,
                false => hue().text_dim,
            };
            let choose = Self::act(cx, move |s| s.set_option(AIM, name));
            if phone() {
                // All four fit side by side. The second word of the longest one would not.
                let short = name.split(" and ").next().unwrap_or(name);
                return chip(name, "", on)
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h(px(58.0))
                    .px(px(3.0))
                    .gap(px(4.0))
                    // The empty label of the button takes no place.
                    .line_height(px(0.0))
                    .child(icon(picture, 19.0, color))
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .text_size(px(12.0))
                            .line_height(px(14.0))
                            .child(short),
                    )
                    .named(name)
                    .on_click(choose);
            }
            let about = has_room.then(|| {
                div()
                    .text_size(px(small()))
                    .line_height(px(wide(15.0)))
                    .font_weight(gpui::FontWeight::NORMAL)
                    .text_color(rgb(color))
                    .child(about)
            });
            chip(name, "", on)
                .h(px(tight(44.0)))
                .pl(px(tight(9.0)))
                .gap(px(tight(8.0)))
                .child(icon(picture, wide(18.0), color))
                .child(
                    column()
                        .child(div().line_height(px(wide(18.0))).child(name))
                        .children(about),
                )
                .named(name)
                .on_click(choose)
        };
        AIMS.map(one).into()
    }

    /// The callsign of a station with where it is below.
    pub fn who_cell(&self, row: &Row) -> Div {
        let call = bold(raw(self.zeros(&row.spot.call))).text_color(rgb(hue().text_strong));
        pair(call, self.where_words(row))
    }

    /// Mode and band, with the frequency and what else is worth knowing below.
    pub fn what_cell(&self, row: &Row) -> Div {
        let spot = &row.spot;
        let place = format!("{} MHz", mhz(spot.frequency));
        let below = match note_words(spot) {
            note if note.is_empty() => place,
            note => format!("{place} \u{b7} {note}"),
        };
        pair(div().child(what_words(spot)), below)
    }

    /// Where a station was heard, with bars for how near to home that is.
    pub fn heard_cell(&self, row: &Row, now: f64) -> Div {
        let lit = chance(row.near);
        let top = crate::theme::row()
            .gap(px(tight(8.0)))
            .min_w_0()
            .children((lit > 0).then(|| bars(lit)))
            .child(div().min_w_0().truncate().child(self.spot_heard_words(row)));
        column().min_w_0().child(top).child(
            dim(self.near_words(row, now))
                .truncate()
                .text_size(px(small()))
                .line_height(px(wide(17.0))),
        )
    }

    /// What a contact would bring to the logbook, as a small mark.
    pub fn mark_cell(&self, row: &Row) -> Option<Div> {
        self.mark_words(row)
            .map(|(words, color)| mark(words, color))
    }

    /// Everything that is known about a station, one sentence below the other.
    pub fn known_lines(&self, row: &Row, now: f64) -> Div {
        let lines = self.known_about(row, now).into_iter().enumerate();
        let lines = lines.map(|(i, known)| {
            let words = column()
                .flex_1()
                .min_w_0()
                .child(div().text_color(rgb(hue().text_strong)).child(known.words))
                .when(!known.more.is_empty(), |d| {
                    d.child(
                        dim(known.more)
                            .text_size(px(small()))
                            .line_height(px(wide(17.0))),
                    )
                });
            crate::theme::row()
                .items_start()
                .gap(px(tight(11.0)))
                .py(px(tight(8.0)))
                .when(i > 0, |d| d.border_t_1().border_color(rgb(hue().line)))
                .child(div().flex_none().pt(px(2.0)).child(icon(
                    known.picture,
                    wide(17.0),
                    hue().text_dim,
                )))
                .child(words)
        });
        let lines: Vec<_> = lines.collect();
        let ground = ground();
        column()
            .flex_none()
            .px(px(tight(12.0)))
            .py(px(tight(3.0)))
            .rounded(px(tight(10.0)))
            .bg(rgb(ground))
            .children(lines)
    }

    /// What to do with a station: listen, answer, and write it down.
    pub fn spot_steps(&self, spot: &Spot, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tuned = self.is_tuned_to(spot);
        let hz = mhz(spot.frequency);
        let deed = |id: &'static str, label: &'static str, deed: Deed, cx: &mut Context<Self>| {
            let spot = spot.clone();
            // The menu has a Listen too, so a screen reader hears whom this one is about.
            let name = match deed {
                Deed::Listen => format!("Listen to {}", spot.call),
                _ => label.to_string(),
            };
            small_chip(id, label, false)
                .named(name)
                .on_click(Self::act(cx, move |s| s.do_deed(deed, &spot)))
        };
        let listen = match tuned {
            true => step(
                1,
                true,
                false,
                "Listen",
                format!("Your radio is on {hz} MHz"),
                None,
            ),
            false => step(
                1,
                false,
                true,
                "Listen",
                format!("Your radio goes to {hz} MHz"),
                Some(deed("step listen", "Listen", Deed::Listen, cx)),
            ),
        };
        let reads = matches!(spot.kind(), Some(Kind::Ft | Kind::Data | Kind::Sstv));
        let answer = match reads {
            // Nobody hears these by ear.
            true if matches!(spot.kind(), Some(Kind::Ft)) => step(
                2,
                false,
                tuned,
                "Do you see them? Then answer",
                "FT8 and FT4 are read and answered on the Digital screen",
                Some(
                    small_chip("step digital", "Open Digital", false)
                        .on_click(Self::act(cx, |s| {
                            s.choose_job(crate::digital::jobs::Job::Quick)
                        })),
                ),
            ),
            _ => step(
                2,
                false,
                tuned,
                "Do you hear them? Then answer",
                "Wait until they call, then say your callsign",
                Some(
                    small_chip("step guide", "What do I say?", false)
                        .on_click(Self::act(cx, Self::open_contact_guide)),
                ),
            ),
        };
        let log = step(
            3,
            false,
            false,
            "Write it into the logbook",
            "Callsign, band and time are filled in",
            Some(deed("step log", "Log it", Deed::Log, cx)),
        );
        vec![
            listen.into_any_element(),
            answer.into_any_element(),
            log.into_any_element(),
        ]
    }

    /// The buttons below the steps, for what is needed less often. The last one opens everything else.
    pub fn spot_extras(&self, spot: &Spot, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let deeds = self.spot_deeds(spot);
        let offered = [
            (Deed::Turn, "Turn the antenna"),
            (Deed::LookUp, "Look up"),
            (Deed::Send, "Tell others"),
        ];
        let mut all: Vec<_> = offered
            .into_iter()
            .filter(|(deed, _)| deeds.contains(deed))
            .map(|(deed, label)| {
                let spot = spot.clone();
                let name = match deed {
                    Deed::Turn => format!("Turn the antenna to {}", spot.call),
                    _ => label.to_string(),
                };
                small_chip(label, label, false)
                    .named(name)
                    .on_click(Self::act(cx, move |s| s.do_deed(deed, &spot)))
            })
            .collect();
        let spot = spot.clone();
        all.push(
            small_chip("spot more", "\u{22ef}", false)
                .named("What to do with it")
                .on_click(cx.listener(move |s, event: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    s.open_spot_menu(&spot, event.position());
                    cx.notify();
                })),
        );
        all
    }

    /// With which radio a station is listened to.
    pub fn plays_on(&self) -> Div {
        match self.listening_radio() {
            Some((name, color)) => crate::theme::row()
                .flex_none()
                .gap(px(tight(8.0)))
                .child(square(color, 11.0).rounded(px(2.0)))
                .child(dim(format!("Plays on {}", raw(&name)))),
            None => dim("No radio is connected").flex_none(),
        }
    }

    /// An example of a line of the list with the names of its parts, for the first look.
    pub fn example_spot(&self) -> Div {
        let cell = |top: Div, below: &'static str, part: &'static str| {
            column()
                .flex_1()
                .min_w_0()
                .gap(px(tight(6.0)))
                .child(pair(top, below))
                .child(
                    div()
                        .pt(px(tight(5.0)))
                        .border_t_1()
                        .border_color(rgb(hue().accent))
                        .text_size(px(small()))
                        .text_color(rgb(hue().accent))
                        .child(part),
                )
        };
        let heard = crate::theme::row()
            .gap(px(tight(8.0)))
            .child(bars(4))
            .child("Heard near you");
        let ground = ground();
        div()
            .flex()
            .flex_none()
            .map(|d| match phone() {
                true => d.flex_col().gap(px(12.0)),
                false => d.gap(px(tight(16.0))),
            })
            .p(px(tight(14.0)))
            .rounded(px(tight(10.0)))
            .bg(rgb(ground))
            .child(cell(
                bold(raw("Q1ABC")).text_color(rgb(hue().text_strong)),
                "Japan, 9 120 km",
                PARTS[0],
            ))
            .child(cell(
                div().child("Morse code on 20 m"),
                "14.0250 MHz",
                PARTS[1],
            ))
            .child(cell(heard, "210 km from you \u{b7} 2 min", PARTS[2]))
    }
}
