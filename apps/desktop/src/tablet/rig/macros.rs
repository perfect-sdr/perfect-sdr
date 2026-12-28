// SPDX-License-Identifier: MPL-2.0

//! The page Macros: commands and steps kept under a name.

use gpui::Context;

use super::*;
use crate::transceiver::panel::{COMMAND, MACRO_NAME};
use crate::words::prelude::*;

impl Station {
    pub(super) fn rig_macros(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            card()
                .flex_none()
                .child(headline("Commands and macros"))
                .children(self.command_parts(cx))
                .into_any_element(),
        ]
    }

    /// Named commands, and a line for others.
    fn command_parts(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        let macros = self.macros();
        if !macros.is_empty() {
            let buttons = macros.into_iter().map(|(name, _)| {
                button(
                    SharedString::from(format!("macro {name}")),
                    name.clone(),
                    false,
                )
                .on_click(Self::act(cx, move |s| {
                    let done = s.run_macro(&name);
                    s.or_say(done);
                }))
            });
            let buttons: Vec<_> = buttons.collect();
            parts.push(
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(buttons)
                    .into_any_element(),
            );
        }
        let press = |label: &'static str, run: fn(&mut Self), cx: &mut Context<Self>| {
            button(label, label, false).on_click(Self::act(cx, run))
        };
        parts.push(self.field(COMMAND, "Command", cx).into_any_element());
        parts.push(
            self.field(MACRO_NAME, "Name, to keep it", cx)
                .into_any_element(),
        );
        parts.push(
            row()
                .flex_none()
                .gap(px(6.0))
                .child(press(
                    "Send command",
                    |s| {
                        let command = s.text(COMMAND).to_string();
                        let done = s.command_transceiver(&command);
                        s.or_say(done);
                    },
                    cx,
                ))
                .child(press(
                    "Keep macro",
                    |s| {
                        let name = s.text(MACRO_NAME).to_string();
                        let command = s.text(COMMAND).to_string();
                        let done = match command.trim().is_empty() {
                            true => Err("Type the command first".into()),
                            false => s.save_macro(&name, &command),
                        };
                        s.or_say(done);
                    },
                    cx,
                ))
                .child(press(
                    "Forget macro",
                    |s| {
                        let name = s.text(MACRO_NAME).to_string();
                        let done = s.save_macro(&name, "");
                        s.or_say(done);
                    },
                    cx,
                ))
                .into_any_element(),
        );
        if let Some(words) = self.transceiver.command_words() {
            parts.push(
                div()
                    .flex_none()
                    .text_color(rgb(hue().text_soft))
                    .child(words)
                    .into_any_element(),
            );
        }
        parts
    }
}
