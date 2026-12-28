// SPDX-License-Identifier: MPL-2.0

//! The page Knobs and pads of the settings: what is plugged in, and what its controls do.

use gpui::{Context, Div, SharedString, div, px, rgb};
use perfect_sdr_knob::Way;

use super::{FIND, Own, SWITCH};
use crate::dialogs::Item;
use crate::keys::Named;
use crate::keys::deeds::Turn;
use crate::keys::page::{HITS, asks, line, named};
use crate::station::*;
use crate::theme::*;
use crate::words::{prelude::*, raw};

pub const DEVICES: &str = "Devices";
pub const CONTROLS: &str = "What the controls do";

/// Offered before anything is typed.
const FIRST: [&str; 5] = [
    "Receiver step",
    "Transceiver step",
    "Volume",
    crate::sound::MAIN,
    "Squelch",
];

pub fn items() -> Vec<(&'static str, Item)> {
    if crate::MOBILE {
        return vec![(SWITCH, Item::Info("Only on a computer"))];
    }
    vec![
        (SWITCH, Item::Check),
        (DEVICES, Item::Part(Station::knob_list)),
        (CONTROLS, Item::Part(Station::knob_controls)),
    ]
}

impl Station {
    fn knob_list(&self, _: &mut Context<Self>) -> Div {
        let lines = self
            .knob_devices()
            .into_iter()
            .enumerate()
            .map(|(i, device)| {
                let said = match (device.problem, self.last_said(&device.name)) {
                    (Some(problem), _) => problem,
                    (None, Some(said)) => said.clone(),
                    (None, None) => "Connected".into(),
                };
                line(("knob device", i))
                    .child(
                        bold(raw(&device.name))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(div().min_w_0().text_right().child(said))
            });
        let lines: Vec<_> = lines.collect();
        let nothing = match (lines.is_empty(), self.is_on(SWITCH)) {
            (true, true) => Some("Nothing is plugged in"),
            (true, false) => Some("Off"),
            _ => None,
        };
        column()
            .w_full()
            .gap(px(6.0))
            .children(lines)
            .children(nothing.map(dim))
    }

    /// The functions for what was learned.
    fn knob_choices(&self, turns: bool) -> Vec<Named> {
        let text = self.text(FIND).trim().to_lowercase();
        let all = self.turns();
        let of = |t: &Turn| Named::new(t.name(), "");
        if text.is_empty() {
            let first = FIRST.iter().filter(|_| turns);
            return first.map(|name| Named::new(*name, "")).collect();
        }
        // In the language of the person or in English.
        let fits = |t: &&Turn| {
            let name = t.name();
            let both = format!("{} {name}", crate::words::t(name.clone())).to_lowercase();
            text.split_whitespace().all(|w| both.contains(w))
        };
        let turned = all.iter().filter(fits).filter(|_| turns).map(of);
        let mut found: Vec<Named> = turned.take(HITS).collect();
        found.extend(self.found_functions(&text, HITS));
        found.truncate(HITS + 2);
        found
    }

    fn knob_question(&self, cx: &mut Context<Self>) -> Div {
        let cancel =
            button("stop learning", "Cancel", false).on_click(Self::act(cx, Self::stop_learning));
        if self.is_learning() {
            let text = "Turn or press something on the device. Turn a knob a little to the right and back.";
            return asks(text, vec![cancel]);
        }
        let Some(learned) = &self.knobs.learned else {
            let learn = button("learn", "Learn", MAIN).on_click(Self::act(cx, |s| {
                let done = s.learn_knob();
                s.or_say(done);
            }));
            return row().w_full().child(learn);
        };
        let lines = self.knob_choices(learned.turns).into_iter().enumerate();
        let lines = lines.map(|(i, does)| {
            let wanted = does.clone();
            let name = format!("Choose, {}", does.name);
            line(("knob function", i)).child(named(&does)).child(
                button(("choose knob", i), "Choose", false)
                    .named(name)
                    .flex_none()
                    .on_click(Self::act(cx, move |s| s.choose_for_learned(wanted.clone()))),
            )
        });
        let lines: Vec<_> = lines.collect();
        let text = format!("What should this do: {}", learned.control);
        column()
            .w_full()
            .gap(px(6.0))
            .child(asks(text, vec![cancel]))
            .child(self.field(FIND, "A function, such as volume or mute", cx))
            .children(lines)
    }

    fn knob_controls(&self, cx: &mut Context<Self>) -> Div {
        let lines = self.own_knobs().into_iter().enumerate().map(|(i, own)| {
            let (gone, turned, other) = (own.clone(), own.clone(), own.clone());
            let of = format!("{}, {}", raw(&own.device), own.control);
            let midi = own.control.starts_with("Control ");
            let way = midi.then(|| {
                button(("knob way", i), own.way.name(), false)
                    .named(format!("How it tells its turns, {of}"))
                    .flex_none()
                    .on_click(Self::act(cx, move |s| {
                        // Goes round through all of them.
                        let now = Way::ALL.iter().position(|w| *w == other.way);
                        let way = Way::ALL[now.map_or(0, |n| (n + 1) % Way::ALL.len())];
                        let done = s.set_knob(Own {
                            way,
                            ..other.clone()
                        });
                        s.or_say(done);
                    }))
            });
            let round = button(("knob round", i), "Turned round", own.round)
                .pressed(own.round)
                .named(format!("Turned round, {of}"))
                .flex_none()
                .on_click(Self::act(cx, move |s| {
                    let done = s.set_knob(Own {
                        round: !turned.round,
                        ..turned.clone()
                    });
                    s.or_say(done);
                }));
            let remove = button(("remove knob", i), "Remove", false)
                .named(format!("Remove, {of}"))
                .flex_none()
                .on_click(Self::act(cx, move |s| {
                    let done = s.remove_knob(&gone.device, &gone.control);
                    s.or_say(done);
                }));
            let control = column()
                .flex_1()
                .min_w(px(130.0))
                .child(
                    bold(own.control.clone())
                        .truncate()
                        .text_color(rgb(hue().text_strong)),
                )
                .child(dim(raw(&own.device)).truncate().text_size(px(small())));
            line(SharedString::from(format!("knob {i}")))
                .flex_wrap()
                .child(control)
                .child(named(&own.does).min_w(px(130.0)))
                .children(way)
                .child(round)
                .child(remove)
        });
        let lines: Vec<_> = lines.collect();
        column()
            .w_full()
            .gap(px(6.0))
            .child(self.knob_question(cx))
            .children(lines)
    }
}
