// SPDX-License-Identifier: MPL-2.0

//! Adding a radio on a computer and an iPad, see `add_radio.rs`: large cards, one question at a time.

use gpui::{Context, px};

use super::*;
use crate::add_radio::Where;
use crate::phone::{KINDS, NEW, shown_address};
use crate::sound_card;
use crate::words::prelude::*;
use crate::words::raw;

/// A card that is pressed as a whole.
fn choice(id: impl Into<ElementId>, picture: &'static str) -> Stateful<Div> {
    column()
        .id(id)
        .relative()
        .items_start()
        .min_h(px(wide(150.0)))
        .p(px(tight(18.0)))
        .gap(px(tight(6.0)))
        .rounded(px(tight(14.0)))
        .bg(rgb(hue().panel))
        .cursor_pointer()
        .child(
            row()
                .flex_none()
                .justify_center()
                .size(px(wide(48.0)))
                .mb(px(tight(6.0)))
                .rounded(px(tight(12.0)))
                .bg(rgb(hue().button))
                .child(icon(picture, wide(26.0), hue().text_strong)),
        )
}

fn title(text: impl Into<SharedString>) -> Div {
    bold(text)
        .w_full()
        .text_size(px(letters(19.0)))
        .line_height(px(wide(25.0)))
        .text_color(rgb(hue().text_strong))
}

fn below(text: impl Into<SharedString>) -> Div {
    dim(text).w_full().line_height(px(wide(20.0)))
}

fn marked(text: impl Into<SharedString>) -> Div {
    bold(text)
        .flex_none()
        .text_size(px(small()))
        .text_color(rgb(hue().mark))
}

impl Station {
    pub(super) fn add_radio_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let place = self.adding.as_ref().and_then(|a| a.place);
        let naming = self.adding.as_ref().is_some_and(|a| a.naming.is_some());
        let step = |number: &'static str, name: &'static str, on: bool| {
            let color = match on {
                true => hue().text_strong,
                false => hue().text_dim,
            };
            row()
                .flex_none()
                .gap(px(tight(7.0)))
                .text_color(rgb(color))
                .when(on, |d| d.font_weight(BOLD))
                .child(
                    row()
                        .flex_none()
                        .justify_center()
                        .size(px(wide(26.0)))
                        .rounded_full()
                        .bg(rgb(if on { hue().selected } else { hue().button }))
                        .text_color(rgb(if on { hue().selected_text } else { color }))
                        .child(raw(number)),
                )
                .child(name)
        };
        let head = self
            .head(None, cx)
            .child(
                pictured("leave add radio", "before", "Back", false)
                    .on_click(Self::act(cx, Self::leave_add_radio)),
            )
            .child(
                bold("Add a radio")
                    .flex_none()
                    .mx(px(tight(8.0)))
                    .text_size(px(letters(24.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(div().flex_1())
            .child(step("1", "Where", place.is_none()))
            .child(dim(MORE).flex_none())
            .child(step("2", "Which", place.is_some() && !naming))
            .child(dim(MORE).flex_none())
            .child(step("3", "Name", naming));
        let (question, cards) = match place {
            _ if naming => ("What do you call it?", self.name_cards(cx)),
            None => ("Where is the radio?", self.where_cards(cx)),
            Some(Where::Usb) => ("Which one?", self.usb_cards(cx)),
            Some(Where::Network) => ("What is its address?", self.network_cards(cx)),
            Some(Where::Station) => ("At which station?", self.station_choices(cx)),
            Some(_) => ("Which one?", self.public_cards(cx)),
        };
        let body = column()
            .id("add radio")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(tight(24.0)))
            .pb(px(tight(20.0)))
            .gap(px(tight(16.0)))
            .child(
                bold(question)
                    .flex_none()
                    .pt(px(tight(6.0)))
                    .text_size(px(letters(22.0)))
                    .line_height(px(wide(30.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .children(cards);
        let body = self.scrolls("add radio", body, cx);
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The last step: one field and one button.
    fn name_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let model = self.named_radio().map(|r| r.name()).unwrap_or_default();
        let field = self
            .named_field("Name", crate::which_radio::NAME, "Such as Attic", cx)
            .w(px(wide(420.0)))
            .max_w_full();
        let done = row()
            .flex_none()
            .child(pill("name done", "Done", MAIN).on_click(Self::act(cx, Self::save_radio_name)));
        vec![
            dim(raw(model)).flex_none().into_any_element(),
            field.into_any_element(),
            done.into_any_element(),
        ]
    }

    fn where_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let found = self.plugged_radios().iter().filter(|p| !p.in_use).count();
        let stations = self.known_stations().len();
        let cards = Where::ALL.map(|place| {
            let count = match place {
                Where::Usb if found > 0 => Some(format!("{found} found")),
                Where::Station if stations > 0 => Some(format!("{stations} known")),
                _ => None,
            };
            choice(("where", place as usize), place.picture())
                .child(title(place.name()))
                .child(below(place.about()))
                .children(count.map(marked))
                .on_click(Self::act(cx, move |s| s.choose_where(place)))
        });
        let count = if self.window.0 < 900.0 { 2 } else { 3 };
        vec![columns_apart(count, 14.0, cards).into_any_element()]
    }

    fn grid(&self, cards: Vec<Stateful<Div>>) -> AnyElement {
        let count = if self.window.0 < 900.0 { 2 } else { 3 };
        columns_apart(count, 14.0, cards).into_any_element()
    }

    fn usb_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut cards: Vec<Stateful<Div>> = Vec::new();
        for (i, plugged) in self.plugged_radios().into_iter().enumerate() {
            let address = plugged.address.clone();
            let card = choice(("plugged", i), "radio")
                .child(title(raw(plugged.name)))
                .child(below(raw(plugged.place)));
            cards.push(match plugged.in_use {
                true => card.opacity(0.55).cursor_default().child(marked("In use")),
                false => card.on_click(Self::act(cx, move |s| s.take_listed_radio(&address))),
            });
        }
        if self.offers_sound_card() {
            cards.push(
                choice("sound card", "sound")
                    .named(crate::sound_card::USE)
                    .child(title(crate::sound_card::LABEL))
                    .child(below("If a transceiver is your only radio"))
                    .on_click(Self::act(cx, |s| {
                        s.press_sound_card();
                        s.end_add_radio();
                    })),
            );
        }
        let mut all = Vec::new();
        if self.sticks.is_empty() {
            all.push(
                below("No radio is found on USB. Plug it in, then look again.").into_any_element(),
            );
        }
        if !cards.is_empty() {
            all.push(self.grid(cards));
        }
        all.push(
            row()
                .flex_none()
                .child(
                    pictured("look for sticks", "hist", "Look again", false)
                        .on_click(Self::act(cx, Self::look_for_sticks)),
                )
                .into_any_element(),
        );
        all
    }

    fn network_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let attempt = self.radio_attempt();
        let label = match attempt {
            Some(None) => "Connecting",
            _ => "Connect",
        };
        let typed = self.text(NEW);
        let tried = self.phone.connecting.map_or("", |d| self.address(d));
        let is_rtl_tcp = !typed.contains("://") && !sound_card::is_address(tried);
        let problem = attempt.flatten().map(|problem| {
            // Some are questions already.
            let end = if problem.ends_with(['?', '.']) {
                ""
            } else {
                "."
            };
            let check = match is_rtl_tcp {
                true => " Check that rtl_tcp is running and the address is right.",
                false => "",
            };
            div()
                .text_color(rgb(hue().transmit_text))
                .child(format!("{problem}{end}{check}"))
        });
        let typing =
            card()
                .flex_none()
                .max_w(px(wide(720.0)))
                .child(dim(KINDS))
                .child(self.address_fields(cx))
                .children(problem)
                .child(row().flex_none().child(
                    pill("connect", label, MAIN).on_click(Self::act(cx, Self::connect_typed)),
                ));
        let mut all = vec![typing.into_any_element()];
        let before = self.network_radios_before();
        if !before.is_empty() {
            all.push(above("Used before").into_any_element());
            let cards = before.into_iter().enumerate().map(|(i, (address, about))| {
                let gone = address.clone();
                choice(("used", i), "net")
                    .child(title(raw(shown_address(&address))))
                    .child(below(raw(about)))
                    .child(
                        round(("forget", i), "trash", false)
                            .absolute()
                            .top(px(tight(12.0)))
                            .right(px(tight(12.0)))
                            .on_click(Self::act(cx, move |s| s.forget_address(&gone))),
                    )
                    .on_click(Self::act(cx, move |s| s.take_listed_radio(&address)))
            });
            all.push(self.grid(cards.collect()));
        }
        all
    }

    fn station_choices(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut cards: Vec<Stateful<Div>> = Vec::new();
        for (i, known) in self.known_stations().into_iter().enumerate() {
            let (name, radios, color, state) = self.station_told(&known);
            let address = known.address.clone();
            let saved = known.is_saved;
            cards.push(
                choice(("at station", i), "station")
                    .child(title(raw(name)))
                    .child(below(raw(radios)))
                    .child(marked(raw(crate::words::t(&state))).text_color(rgb(color)))
                    .on_click(Self::act(cx, move |s| match saved {
                        true => s.go_to_station(&address),
                        false => {
                            s.end_add_radio();
                            s.take_station(&address);
                        }
                    })),
            );
        }
        cards.push(
            choice("new station", "plus")
                .child(title("Add a station"))
                .child(below("Step by step, also for a Raspberry Pi"))
                .on_click(Self::act(cx, Self::go_to_new_station)),
        );
        vec![self.grid(cards)]
    }

    fn public_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.shared_radios_list(cx)
                .flex_none()
                .gap(px(tight(12.0)))
                .into_any_element(),
        ]
    }
}
