// SPDX-License-Identifier: MPL-2.0

//! The Transceiver screen: the radio beside the computer as if one stood in front of it, and everything around it.
//!
//! Each page has a file of its own in `rig/`. They are also what a phone shows, one below the other, so they are made of
//! parts that become narrow.

mod connections;
mod macros;
mod menu;
mod programs;
mod radio;
mod set_up;
mod tools;

use gpui::Context;

use super::*;
use crate::transceiver::{PAGE, SET_UP, SWITCH};
use crate::words::prelude::*;

/// What one does with the radio. Setting it up is beside them, at the right.
const TABS: [(&str, &str); 4] = [
    ("Radio", "Operate"),
    ("Macros", "Macros"),
    ("Tools", "Tools"),
    ("Menu", "Menu of the radio"),
];

/// What to do first, while no radio is connected.
const HINT: &str = "Press Connect, or Set up to choose how the radio is reached: by cable, over the network or through another program.";

impl Station {
    pub(super) fn rig_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.settle_rig_page();
        let on = self.is_on(SWITCH);
        let setting_up = self.is_setting_up(SET_UP);
        // Whatever leads into the settings of a radio leads into that radio.
        if setting_up {
            self.tablet.rig_open = true;
        }
        if !self.tablet.rig_open {
            return self.rig_gallery(cx);
        }
        let chosen = (!setting_up).then(|| self.option(PAGE));
        let active = self.radios_shown().into_iter().find(|r| r.is_active);
        let name = active.map_or(String::new(), |r| r.name);
        let leave =
            pill("back to radios", "\u{2039} Transceiver", false).on_click(Self::act(cx, |s| {
                s.set_up(SET_UP, false);
                s.tablet.rig_open = false;
            }));
        let head = self
            .head(None, cx)
            .child(leave.flex_none())
            .child(
                bold(raw(name))
                    .flex_none()
                    .mr(px(tight(10.0)))
                    .text_size(px(letters(26.0)))
                    .line_height(px(wide(32.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(Self::segments(PAGE, TABS, chosen, cx, |s, page| {
                s.set_up(SET_UP, false);
                s.set_option(PAGE, page)
            }))
            .child(
                dim(self.transceiver_words())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .pl(px(tight(6.0))),
            )
            .children(self.info("Connect transceiver", cx))
            .child(
                pictured(
                    "connect transceiver",
                    "own",
                    if on { "Disconnect" } else { "Connect" },
                    !on,
                )
                .on_click(Self::act(cx, Self::press_connect)),
            )
            .child(self.set_up_button(SET_UP, cx));
        let radios = self.rig_asks(cx);
        let body = match setting_up {
            true => {
                let subjects = self.rig_subjects();
                column()
                    .flex_1()
                    .min_h_0()
                    .px(px(tight(12.0)))
                    .pb(px(tight(12.0)))
                    .gap(px(tight(10.0)))
                    .children(radios)
                    .child(self.set_up_page(SET_UP, subjects, cx))
                    .into_any_element()
            }
            false => column()
                .id("transceiver page")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(tight(12.0)))
                .pb(px(tight(12.0)))
                .gap(px(tight(10.0)))
                .children(radios)
                .children(self.rig_parts(cx))
                .into_any_element(),
        };
        vec![head.into_any_element(), body]
    }

    /// All transceivers, each with its picture: the first thing the screen shows. A click opens one.
    fn rig_gallery(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let add =
            pictured("add a radio", "plus", "Add a radio", false).on_click(Self::act(cx, |s| {
                let done = s.add_transceiver("");
                if done.is_ok() {
                    s.tablet.rig_open = true;
                    s.open_connections();
                }
                s.or_say(done);
            }));
        let head = self
            .head(Some("Transceiver"), cx)
            .child(div().flex_1())
            .child(add);
        let cards = self.radios_shown().into_iter().map(|radio| {
            let id = radio.id;
            let frequency = radio.frequency.map(|hz| format!("{:.3}", hz / 1e6));
            let lit = radio.light != crate::transceiver::garage::Light::Off;
            let color = if lit { hue().text } else { hue().text_dim };
            let on = radio.is_on;
            let deed = if on { "Disconnect" } else { "Connect" };
            // The active radio says why it is not there yet; of the others only the light is known.
            let state: SharedString = match radio.is_active && on {
                true => self.transceiver_words().into(),
                false => radio.light.words().into(),
            };
            card()
                .id(("radio card", id as usize))
                .named(format!("{}, {}", raw(&radio.name), radio.light.words()))
                .flex_none()
                .w(px(wide(430.0)))
                .p(px(tight(20.0)))
                .gap(px(tight(6.0)))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(hue().header)))
                .child(
                    row()
                        .justify_center()
                        .pb(px(tight(14.0)))
                        .child(radio_picture(frequency, lit)),
                )
                .child(
                    bold(raw(&radio.name))
                        .text_size(px(letters(19.0)))
                        .text_color(rgb(hue().text_strong))
                        .truncate(),
                )
                .children((!radio.about.is_empty()).then(|| dim(raw(&radio.about)).truncate()))
                .child(
                    row()
                        .gap(px(tight(8.0)))
                        .child(connections::lamp(radio.light))
                        .child(
                            div()
                                .min_w_0()
                                .whitespace_normal()
                                .text_color(rgb(color))
                                .child(state),
                        ),
                )
                // Connecting and setting up are on the card, so that the next step is in sight.
                .child(
                    row()
                        .pt(px(tight(8.0)))
                        .gap(px(tight(8.0)))
                        .child(
                            chip(("connect card", id as usize), deed, !on)
                                .named(format!("{deed} {}", raw(&radio.name)))
                                .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    s.connect_radio(id, !on);
                                    cx.notify();
                                })),
                        )
                        .child(
                            chip(("set up card", id as usize), "Set up", false)
                                .named(format!("Set up {}", raw(&radio.name)))
                                .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    s.choose_transceiver(id);
                                    s.tablet.rig_open = true;
                                    s.open_connections();
                                    cx.notify();
                                })),
                        ),
                )
                .on_click(Self::act(cx, move |s| {
                    s.choose_transceiver(id);
                    s.tablet.rig_open = true;
                }))
        });
        let cards: Vec<_> = cards.collect();
        let nobody = self.radios_shown().iter().all(|r| !r.is_on);
        let body = column()
            .id("transceivers")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .children(self.rig_asks(cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(tight(12.0)))
                    .children(cards),
            )
            .children(nobody.then(|| dim(HINT).px(px(tight(4.0)))));
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// What is on the open page, one part below the other.
    pub fn rig_parts(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match self.option(PAGE) {
            "Menu" => self.rig_menu(cx),
            "Macros" => self.rig_macros(cx),
            "Connections" => self.rig_connections(cx),
            "Programs" => self.rig_programs(cx),
            "Tools" => self.rig_tools(cx),
            _ => self.rig_radio(cx),
        }
    }
}

/// A transceiver as a small drawing: its display with the frequency, the big knob, two small ones and a row of keys.
fn radio_picture(frequency: Option<String>, lit: bool) -> Div {
    let knob = |size: f32| {
        div()
            .flex_none()
            .size(px(wide(size)))
            .rounded_full()
            .bg(rgb(hue().background))
            .border_2()
            .border_color(rgb(hue().text_dim))
    };
    let keys = (0..6).map(|_| {
        div()
            .flex_none()
            .w(px(wide(17.0)))
            .h(px(wide(13.0)))
            .rounded(px(3.0))
            .bg(rgb(hue().background))
    });
    let display = row()
        .justify_center()
        .w(px(wide(132.0)))
        .h(px(wide(54.0)))
        .rounded(px(6.0))
        .bg(rgb(0x06080a))
        .text_size(px(letters(22.0)))
        .font_weight(BOLD)
        .text_color(rgb(if lit {
            hue().text_strong
        } else {
            hue().text_dim
        }))
        .children(frequency.filter(|_| lit));
    row()
        .flex_none()
        .w(px(wide(300.0)))
        .h(px(wide(124.0)))
        .px(px(wide(16.0)))
        .gap(px(wide(14.0)))
        .rounded(px(10.0))
        .bg(rgb(hue().button))
        .border_2()
        .border_color(rgb(hue().line))
        .child(
            column()
                .flex_none()
                .gap(px(wide(12.0)))
                .child(knob(22.0))
                .child(knob(22.0)),
        )
        .child(
            column()
                .flex_none()
                .gap(px(wide(10.0)))
                .child(display)
                .child(row().gap(px(wide(6.0))).children(keys)),
        )
        .child(div().flex_1())
        .child(knob(72.0))
}
