// SPDX-License-Identifier: MPL-2.0

//! Adding a radio on a phone, see `add_radio.rs`: the same two steps as stacked cards.

use gpui::{AnyElement, Context, Div, ElementId, SharedString, Stateful, div, px, rgb};

use super::kit::*;
use super::radios::{KINDS, PORT, USUAL_PORT, shown_address};
use crate::add_radio::Where;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// A card that is pressed as a whole, with a mark that it leads on.
fn choice(
    id: impl Into<ElementId>,
    picture: &'static str,
    name: impl Into<SharedString>,
    about: impl Into<SharedString>,
) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .mx(px(12.0))
        .min_h(px(68.0))
        .px(px(12.0))
        .gap(px(12.0))
        .rounded(px(14.0))
        .bg(rgb(hue().panel))
        .cursor_pointer()
        .child(
            row()
                .flex_none()
                .justify_center()
                .size(px(42.0))
                .rounded(px(11.0))
                .bg(rgb(hue().button))
                .child(icon(picture, 22.0, hue().text_strong)),
        )
        .child(two_lines(name, about))
}

fn leads_on() -> Div {
    dim("\u{203a}").flex_none().text_size(px(22.0))
}

fn question(text: &'static str) -> AnyElement {
    bold(text)
        .flex_none()
        .px(px(SIDES))
        .pt(px(14.0))
        .pb(px(4.0))
        .text_size(px(21.0))
        .into_any_element()
}

impl Station {
    pub(super) fn add_radio_phone(&self, cx: &mut Context<Self>) -> Div {
        let place = self.adding.as_ref().and_then(|a| a.place);
        let naming = self.adding.as_ref().is_some_and(|a| a.naming.is_some());
        let mut content = match place {
            _ if naming => self.name_lines(cx),
            None => self.where_lines(cx),
            Some(Where::Usb) => self.usb_lines(cx),
            Some(Where::Network) => self.network_lines(cx),
            Some(_) => self.station_lines(cx),
        };
        for line in &mut content {
            // Room between the cards.
            *line = div()
                .flex_none()
                .pb(px(8.0))
                .child(std::mem::replace(line, div().into_any_element()))
                .into_any_element();
        }
        let list = self.rolls("add radio", div(), content, cx);
        let mut buttons = Vec::new();
        // The first step of a phone without a radio is left with the page itself.
        if self.adding.is_some() {
            buttons.push(
                large_button("back", "Back", false).on_click(Self::act(cx, Self::leave_add_radio)),
            );
        }
        if naming {
            buttons.push(
                large_button("name done", "Done", true)
                    .on_click(Self::act(cx, Self::save_radio_name)),
            );
        } else if place == Some(Where::Network) {
            let label = match self.radio_attempt() {
                Some(None) => "Connecting",
                _ => "Connect",
            };
            buttons.push(
                large_button("connect typed", label, true)
                    .on_click(Self::act(cx, Self::connect_typed)),
            );
        }
        column()
            .flex_1()
            .min_h_0()
            .child(self.with_foot(list, buttons, cx))
    }

    fn name_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let model = self.named_radio().map(|r| r.name()).unwrap_or_default();
        vec![
            question("What do you call it?"),
            remark(raw(model)).into_any_element(),
            self.name_box(cx).into_any_element(),
        ]
    }

    fn where_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let found = self.plugged_radios().iter().filter(|p| !p.in_use).count();
        let mut lines = vec![question("Where is the radio?")];
        lines.extend(Where::ALL.map(|place| {
            let count = match place {
                Where::Usb if found > 0 => Some(format!("{found} found")),
                _ => None,
            };
            choice(
                ("where", place as usize),
                place.picture(),
                place.name(),
                place.about(),
            )
            .children(count.map(|c| {
                bold(c)
                    .flex_none()
                    .text_size(px(13.0))
                    .text_color(rgb(hue().mark))
            }))
            .child(leads_on())
            .on_click(Self::act(cx, move |s| {
                if s.adding.is_none() {
                    s.show_add_radio();
                }
                s.choose_where(place)
            }))
            .into_any_element()
        }));
        lines
    }

    fn usb_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut lines = vec![question("Which one?")];
        if self.sticks.is_empty() {
            lines.push(
                remark("No radio is found on USB. Plug it in, then look again.").into_any_element(),
            );
        }
        for (i, plugged) in self.plugged_radios().into_iter().enumerate() {
            let address = plugged.address.clone();
            let card = choice(
                ("plugged", i),
                "radio",
                raw(plugged.name),
                raw(plugged.place),
            );
            lines.push(match plugged.in_use {
                true => card
                    .opacity(0.55)
                    .cursor_default()
                    .child(dim("In use").flex_none())
                    .into_any_element(),
                false => card
                    .child(leads_on())
                    .on_click(Self::act(cx, move |s| s.take_listed_radio(&address)))
                    .into_any_element(),
            });
        }
        if self.offers_sound_card() {
            lines.push(
                choice(
                    "sound card",
                    "sound",
                    crate::sound_card::LABEL,
                    "If a transceiver is your only radio",
                )
                .named(crate::sound_card::USE)
                .on_click(Self::act(cx, |s| {
                    s.press_sound_card();
                    s.end_add_radio();
                }))
                .into_any_element(),
            );
        }
        lines.push(self.plus_line("Look again", cx, Self::look_for_sticks));
        lines
    }

    fn network_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let problem = self.radio_attempt().flatten();
        let mut lines = vec![
            question("What is its address?"),
            self.address_box(problem.is_some(), cx).into_any_element(),
        ];
        if let Some(problem) = problem {
            lines.push(
                div()
                    .flex_none()
                    .px(px(SIDES))
                    .text_color(rgb(hue().transmit_text))
                    .child(raw(crate::words::t(&problem)))
                    .into_any_element(),
            );
        }
        lines.push(
            self.typing_line("Port", PORT, USUAL_PORT, cx)
                .into_any_element(),
        );
        lines.push(remark(KINDS).into_any_element());
        let before = self.network_radios_before();
        if !before.is_empty() {
            lines.push(caption("Used before").into_any_element());
        }
        for (i, (address, about)) in before.into_iter().enumerate() {
            let gone = address.clone();
            lines.push(
                choice(("used", i), "net", raw(shown_address(&address)), raw(about))
                    .child(
                        row()
                            .id(("forget", i))
                            .named("Delete")
                            .flex_none()
                            .justify_center()
                            .size(px(HIGH))
                            .cursor_pointer()
                            .child(icon("trash", 19.0, hue().text_dim))
                            .on_click(Self::act(cx, move |s| s.forget_address(&gone))),
                    )
                    .on_click(Self::act(cx, move |s| s.take_listed_radio(&address)))
                    .into_any_element(),
            );
        }
        lines
    }

    fn station_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut lines = vec![question("At which station?")];
        for (i, known) in self.known_stations().into_iter().enumerate() {
            let (name, _, _, state) = self.station_told(&known);
            let address = known.address.clone();
            let saved = known.is_saved;
            lines.push(
                choice(
                    ("at station", i),
                    "station",
                    raw(name),
                    raw(crate::words::t(&state)),
                )
                .child(leads_on())
                .on_click(Self::act(cx, move |s| match saved {
                    true => s.go_to_station(&address),
                    false => {
                        s.end_add_radio();
                        s.take_station(&address);
                    }
                }))
                .into_any_element(),
            );
        }
        lines.push(
            choice(
                "new station",
                "plus",
                "Add a station",
                "Step by step, also for a Raspberry Pi",
            )
            .child(leads_on())
            .on_click(Self::act(cx, Self::go_to_new_station))
            .into_any_element(),
        );
        lines
    }
}
