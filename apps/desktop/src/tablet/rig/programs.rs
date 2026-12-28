// SPDX-License-Identifier: MPL-2.0

//! The page Programs: how other programs use the radio through this one. What happens is in `transceiver/serve.rs`.

use gpui::Context;

use super::*;
use crate::transceiver::send::ALLOWED;
use crate::transceiver::serve::{self, Card};
use crate::words::prelude::*;

/// Requests and lines of bytes that are shown.
const REQUESTS: usize = 6;
const BYTES: usize = 16;

/// Where a sentence may go over several lines.
fn sentence(text: impl Into<SharedString>) -> Div {
    dim(text).w_full().whitespace_normal()
}

impl Station {
    pub(super) fn rig_programs(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let first = card().flex_none()
            .child(headline("Other programs use your radio"))
            .child(sentence(
                "Your logger or WSJT-X does not need the radio for itself: it connects to this app, and several can do so at once.",
            ))
            .child(
                column()
                    .child(self.option_row(serve::TARGET, serve::TARGET, cx))
                    .child(self.switch_row("Also from the network", serve::OPEN, cx))
                    .child(self.switch_row(ALLOWED, ALLOWED, cx).border_b_0()),
            );
        let mut all = vec![first.into_any_element()];
        all.extend(serve::cards().map(|card| self.program_card(card, cx).into_any_element()));
        let mcp = card()
            .flex_none()
            .child(
                row()
                    .w_full()
                    .gap(px(tight(8.0)))
                    .child(headline("Claude and other assistants").flex_1().min_w_0())
                    .children(self.info("Programs with MCP", cx)),
            )
            .child(sentence(
                "They use the whole app through MCP, with what you allow them in the settings.",
            ))
            .child(sentence(self.mcp_words()))
            .child(
                row().child(
                    chip("settings for MCP", format!("Settings {MORE}"), false)
                        .on_click(Self::act(cx, |s| s.open_settings("Control"))),
                ),
            );
        all.push(mcp.into_any_element());
        all
    }

    fn program_card(&self, way: &'static Card, cx: &mut Context<Self>) -> Div {
        let on = self.is_on(way.switch);
        let shown = self.served_way(way);
        let switch = way.switch;
        let head = row()
            .w_full()
            .gap(px(tight(8.0)))
            .child(headline(way.title).flex_1().min_w_0())
            .children(self.info(switch, cx))
            .child(checkbox(switch, on).on_click(Self::act(cx, move |s| s.toggle(switch))));
        let examples = match switch {
            serve::SCRIPTS => &serve::EXAMPLES[..],
            _ => &[],
        };
        let card = card()
            .flex_none()
            .child(head)
            .child(sentence(way.about))
            .children(examples.iter().map(|e| sentence(raw(e))));
        if !on {
            return card;
        }
        let address = shown.address.clone().map(|address| {
            let copied = address.clone();
            row()
                .w_full()
                .gap(px(tight(8.0)))
                .child(
                    bold(raw(&address))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(normal() + 2.0)),
                )
                .child(
                    chip(SharedString::from(format!("copy {switch}")), "Copy", false)
                        .named(format!("Copy the address: {}", way.title))
                        .on_click(Self::act(cx, move |s| s.copy = Some(copied.clone()))),
                )
        });
        let place = way.serial.map(|field| self.serial_place(field, cx));
        let port = way.port.map(|(field, usual)| {
            let example = crate::themes::keep(&usual.to_string());
            self.named_field("Port in the network", field, example, cx)
        });
        let card = card
            .children(address)
            .child(sentence(shown.words))
            .children(place)
            .children(port)
            .child(
                column().children(
                    way.options
                        .iter()
                        .enumerate()
                        // The model is the same for all, so only the first card that is open has it.
                        .filter(|(_, key)| {
                            **key != serve::MODEL || self.first_kenwood() == Some(switch)
                        })
                        .map(|(_, key)| self.option_row(key, key, cx)),
                ),
            );
        let card = match switch == serve::SHARED {
            false => card,
            true => card
                .child(
                    column()
                        .child(self.switch_row(serve::DTR, serve::DTR, cx))
                        .child(self.switch_row(serve::RTS, serve::RTS, cx))
                        .child(self.switch_row(serve::TRACE, serve::TRACE, cx)),
                )
                .children(self.bytes_shown()),
        };
        let about = shown.about;
        let who: Vec<String> = about.clients.iter().map(|c| c.who.clone()).collect();
        let who = (!who.is_empty() && way.port.is_some()).then(|| {
            let who = who.join(", ");
            sentence(format!("Connected: {who}"))
        });
        let requests = about.requests.iter().take(REQUESTS).map(|request| {
            let count = (request.count > 1).then(|| dim(format!("{}\u{d7}", request.count)));
            row()
                .w_full()
                .gap(px(tight(8.0)))
                .text_size(px(small()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(raw(&request.text)),
                )
                .children(count)
        });
        let requests: Vec<_> = requests.collect();
        card.children(who).when(!requests.is_empty(), |d| {
            d.child(
                column()
                    .gap(px(tight(3.0)))
                    .child(dim("Last requests").text_size(px(small())))
                    .children(requests),
            )
        })
    }

    /// The first of the ways that answer as a Kenwood.
    fn first_kenwood(&self) -> Option<&'static str> {
        let mut all = serve::cards().filter(|c| c.options.contains(&serve::MODEL));
        all.find(|c| self.is_on(c.switch)).map(|c| c.switch)
    }

    fn bytes_shown(&self) -> Option<Div> {
        if !self.is_on(serve::TRACE) {
            return None;
        }
        let lines = self.shared_bytes(BYTES);
        if lines.is_empty() {
            return Some(sentence("Nothing has gone through yet"));
        }
        let lines = lines.into_iter().map(|line| {
            div()
                .w_full()
                .truncate()
                .text_size(px(small()))
                .child(raw(&line))
        });
        Some(column().gap(px(tight(2.0))).children(lines))
    }

    /// The field for a serial port, and those that are there.
    fn serial_place(&self, field: &'static str, cx: &mut Context<Self>) -> Div {
        let example = match cfg!(windows) {
            true => "COM10",
            false => "/dev/ttyUSB1",
        };
        let chosen = self.text(field).trim();
        let ports = crate::transceiver::setup::ports().into_iter().enumerate();
        let ports = ports.map(|(i, (name, what))| {
            let label = match what.is_empty() {
                true => name.clone(),
                false => format!("{name}, {what}"),
            };
            chip((field, i), "", name == chosen)
                .max_w_full()
                .child(div().min_w_0().truncate().child(raw(&label)))
                .on_click(Self::act(cx, move |s| {
                    s.texts.insert(field, name.clone());
                    s.unsaved = true;
                }))
        });
        let ports: Vec<_> = ports.collect();
        column()
            .w_full()
            .gap(px(tight(6.0)))
            .child(self.named_field(field, field, example, cx))
            .child(row().flex_wrap().gap(px(tight(6.0))).children(ports))
    }
}
