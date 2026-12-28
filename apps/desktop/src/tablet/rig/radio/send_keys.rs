// SPDX-License-Identifier: MPL-2.0

//! The keys that make the radio transmit. They work only while the person allows it, see `transceiver/send.rs`.

use gpui::Context;

use super::*;
use crate::transceiver::face::MORSE;
use crate::transceiver::send::ALLOWED;

impl Station {
    /// The key of the radio, down or up.
    pub(super) fn toggle_rig_key(&mut self) {
        let sends = self.transceiver.status.keyed || self.is_over();
        let done = self.key_over(!sends);
        self.or_say(done);
    }

    pub(super) fn rig_send_keys(&self, cx: &mut Context<Self>) -> Option<Div> {
        let status = &self.transceiver.status;
        if !status.portrait.keys {
            return Some(div().child(dim("This radio cannot transmit")));
        }
        let allowed = self.is_on(ALLOWED);
        let sends = status.keyed || self.is_over();
        let large = |chip: Stateful<Div>| chip.h(px(tight(44.0))).flex_1().min_w_0();
        let transmit = large(chip("key the radio", "", sends))
            .h(px(tight(56.0)))
            .text_size(px(normal() + 2.0))
            .font_weight(BOLD)
            .map(|d| match (sends, allowed) {
                (true, _) => d.bg(rgb(hue().transmit)).text_color(rgb(0xffffff)),
                (false, true) => d.bg(rgb(hue().transmit_ready)).text_color(rgb(0xffffff)),
                (false, false) => d.text_color(rgb(hue().text_dim)),
            })
            .child(if sends {
                "End transmitting"
            } else {
                "Transmit"
            })
            .on_click(Self::act(cx, Self::toggle_rig_key));
        let speak = large(chip("speak through the radio", "Speak here", false)).on_click(
            Self::act(cx, |s| {
                let done = match s.is_over() {
                    true => s.key_over(false),
                    false => s.speak_over(),
                };
                s.or_say(done);
            }),
        );
        let stop =
            large(chip("stop the radio", "Stop", false)).on_click(Self::act(cx, Self::stop_over));
        let morse = status.portrait.morse.then(|| {
            row()
                .items_stretch()
                .gap(px(tight(8.0)))
                .child(
                    self.named_field("Morse code", MORSE, "CQ CQ", cx)
                        .flex_1()
                        .min_w_0(),
                )
                .child(
                    chip("send the morse text", "Send", false)
                        .named("Send the Morse code")
                        .h_auto()
                        .on_click(Self::act(cx, Self::send_rig_morse)),
                )
        });
        let words = self.over_words();
        Some(
            column()
                .gap(px(tight(9.0)))
                .child(
                    self.switch_row(ALLOWED, ALLOWED, cx)
                        .border_b_0()
                        .min_h(px(tight(36.0)))
                        .py(px(0.0)),
                )
                .child(row().child(transmit))
                .child(row().gap(px(tight(8.0))).child(speak).child(stop))
                .children(morse)
                .children(words.map(|w| dim(w).text_size(px(small())))),
        )
    }
}
