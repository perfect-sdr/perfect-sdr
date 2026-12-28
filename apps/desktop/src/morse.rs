// SPDX-License-Identifier: MPL-2.0

//! The text of the Morse code that is heard, below the waterfall of the Listen screen while the receiver is in CW.

use std::ops::Range;

use gpui::{Context, Div, HighlightStyle, SharedString, Stateful, StyledText, div, px, rgb};
use perfect_sdr_engine::MorseReading;
use serde_json::{Value, json};

use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// So much of the end is drawn, in bytes. More does not fit.
const SHOWN: usize = 1200;
/// Lines of the strip, and when it was made larger.
const LINES: (f32, f32) = (2.0, 9.0);

/// The end of the text, and the part of it that may still change.
fn end_of(reading: &MorseReading) -> (&str, Range<usize>) {
    let from = reading.text.len().saturating_sub(SHOWN);
    // All signs are plain letters, so every place in the text is one between two of them.
    let shown = reading.text.get(from..).unwrap_or(&reading.text);
    (shown, reading.settled.saturating_sub(from)..shown.len())
}

impl Station {
    /// What this radio reads, if the receiver that is heard on it is in CW.
    fn morse_of(&self, device: usize) -> Option<MorseReading> {
        let Source::Live { engine, .. } = &self.radio(device)?.source else {
            return None;
        };
        (self.audible(device)?.mode == Mode::Cw).then(|| engine.morse())
    }

    pub fn clear_morse(&mut self) {
        if let Some(radio) = self.current()
            && let Source::Live { engine, .. } = &radio.source
        {
            engine.clear_morse();
        }
    }

    /// The strip with the text. `chip` makes a button in the style of the screen.
    pub fn morse_strip(
        &self,
        chip: impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let rx = self.receiver()?;
        let is_heard = self.audible(rx.device).is_some_and(|a| a.id == rx.id);
        let reading = self.morse_of(rx.device).filter(|_| is_heard)?;
        let speed = reading.speed.map(|s| format!("{s:.0} WPM"));
        let (text, open) = end_of(&reading);
        let height = wide(21.0);
        let lines = if self.morse_large { LINES.1 } else { LINES.0 };
        let is_empty = text.trim().is_empty();
        let shown = match is_empty {
            true => dim("Text appears here as soon as Morse code is heard."),
            false => {
                let soft = HighlightStyle {
                    color: Some(rgb(hue().text_dim).into()),
                    ..Default::default()
                };
                let text = SharedString::from(text.to_string());
                let marks = (!open.is_empty()).then_some((open, soft));
                div().child(StyledText::new(text).with_highlights(marks))
            }
        };
        let place = div()
            .id("morse text")
            .flex()
            .flex_col()
            // The newest line is always in sight.
            .justify_end()
            .flex_1()
            .min_w_0()
            .h(px(height * lines))
            .overflow_hidden()
            .cursor_pointer()
            .named("Large text")
            .pressed(self.morse_large)
            .text_size(px(normal()))
            .line_height(px(height))
            .text_color(rgb(hue().text_strong))
            // A single line stands beside the title.
            .child(shown.flex_none().w_full().min_h_full())
            .on_click(Self::act(cx, |s| s.morse_large = !s.morse_large));
        let about = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(wide(70.0)))
            .line_height(px(height))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().font_weight(BOLD).child("Morse"))
                    .children(self.info("Morse", cx)),
            )
            .child(
                dim(speed.unwrap_or_default())
                    .text_size(px(small()))
                    .whitespace_nowrap(),
            );
        let read = div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(tight(12.0)))
            .child(about)
            .child(place)
            .children(
                (!phone())
                    .then(|| self.caution_tag(crate::tried::MORSE, cx))
                    .flatten(),
            )
            .when(!is_empty, |d| {
                d.child(
                    chip("clear morse", "Clear", false).on_click(Self::act(cx, Self::clear_morse)),
                )
            })
            .children(self.write_button(&chip, cx));
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(tight(8.0)))
                .px(px(tight(14.0)))
                .py(px(tight(8.0)))
                .bg(rgb(hue().panel))
                .child(read)
                .child(self.morse_send_speed(Slider::MorseHere, cx))
                .children(self.write_rows(&chip, cx)),
        )
    }

    /// For other programs.
    pub fn morse_command(&mut self, device: usize, clear: bool) -> Result<Value, String> {
        let reading = (self.morse_of(device))
            .ok_or("Morse code is only read by a real radio whose receiver is in CW")?;
        if clear
            && let Some(radio) = self.radio(device)
            && let Source::Live { engine, .. } = &radio.source
        {
            engine.clear_morse();
        }
        let hz = self.audible(device).map(|rx| rx.frequency);
        Ok(json!({
            "radio": device,
            "frequency_hz": hz,
            "text": reading.text,
            "may_still_change": reading.text.get(reading.settled..),
            "words_per_minute": reading.speed.map(f32::round),
            "tone_off_hz": reading.beside.map(f32::round),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_end_of_a_long_text() {
        let mut reading = MorseReading {
            text: "CQ DE Q1ABC".into(),
            settled: 6,
            ..Default::default()
        };
        assert_eq!(end_of(&reading), ("CQ DE Q1ABC", 6..11));
        reading.text = "E".repeat(SHOWN + 100);
        reading.settled = SHOWN + 90;
        let (text, open) = end_of(&reading);
        assert_eq!((text.len(), open), (SHOWN, SHOWN - 10..SHOWN));
        reading.settled = 5;
        assert_eq!(end_of(&reading).1, 0..SHOWN);
    }
}
