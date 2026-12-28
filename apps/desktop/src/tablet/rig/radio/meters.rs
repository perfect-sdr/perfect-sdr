// SPDX-License-Identifier: MPL-2.0

//! The meters of the radio: the signal with its scale, and everything it measures while it transmits.

use gpui::{Context, relative};
use perfect_sdr_rig::{Control, Kind};

use super::*;
use crate::transceiver::panel::shown;
use crate::transceiver::strength;

/// S0 to S9 +60 dB, as dB above S9.
const LOWEST: f32 = -54.0;
const HIGHEST: f32 = 60.0;
const SCALE: [(f32, &str); 8] = [
    (-48.0, "1"),
    (-36.0, "3"),
    (-24.0, "5"),
    (-12.0, "7"),
    (0.0, "9"),
    (20.0, "+20"),
    (40.0, "+40"),
    (60.0, "+60"),
];

fn part_of_signal(level: f32) -> f32 {
    (level - LOWEST) / (HIGHEST - LOWEST)
}

/// Whether a value of this meter is a reason to look.
fn is_bad(name: &str, value: f64) -> bool {
    match name {
        "swr" => value >= 3.0,
        "alc" => value >= 100.0,
        _ => false,
    }
}

impl Station {
    pub(super) fn rig_meters(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let status = &self.transceiver.status;
        let meters = status.portrait.controls.iter();
        let meters: Vec<&Control> = meters
            .filter(|c| matches!(c.kind, Kind::Meter { .. }))
            .collect();
        let signal = meters.iter().any(|c| c.name == "s") || status.level.is_some();
        if !signal && meters.is_empty() {
            return None;
        }
        let others = meters.into_iter().filter(|c| c.name != "s");
        let others: Vec<_> = others
            .map(|c| {
                self.small_meter(c)
                    .id(SharedString::from(format!("meter {}", c.name)))
            })
            .collect();
        let count = if self.rig_width() < 340.0 { 1 } else { 2 };
        Some(
            card()
                .id("meters")
                .flex_none()
                .px(px(tight(16.0)))
                .gap(px(tight(12.0)))
                .children(signal.then(|| self.signal_part(cx)))
                .child(columns_apart(count, 18.0, others).gap(px(tight(10.0)))),
        )
    }

    /// How strong the signal is, and was a moment ago.
    fn signal_part(&self, cx: &mut Context<Self>) -> Div {
        let level = self.transceiver.status.level;
        let peak = self.rig_peak("s").map(|p| p as f32).or(level);
        let part = |level: Option<f32>| level.map_or(0.0, part_of_signal).clamp(0.0, 1.0);
        let words = level.map_or("\u{2013}".into(), strength);
        let highest = peak.map(|p| format!("Peak {}", strength(p)));
        let scale = SCALE.map(|(level, label)| {
            // The last one ends where the bar does.
            let place = part_of_signal(level);
            let label = div().absolute().whitespace_nowrap().child(label);
            match place > 0.97 {
                true => label.right_0(),
                false => label.left(relative(place)).ml(px(-3.0)),
            }
        });
        column()
            .flex_none()
            .gap(px(tight(6.0)))
            .child(
                row()
                    .gap(px(tight(8.0)))
                    .child(dim("Signal"))
                    .children(self.info("Meters of the radio", cx))
                    .child(div().flex_1())
                    .children(highest.map(|h| dim(h).text_size(px(small()))))
                    .child(
                        bold(words)
                            .min_w(px(wide(92.0)))
                            .text_right()
                            .text_size(px(letters(20.0)))
                            .line_height(px(wide(24.0)))
                            .text_color(rgb(hue().text_strong)),
                    ),
            )
            .child(
                self.meter(part(level), part(peak), theme().radios[0], tight(18.0))
                    .overflow_hidden()
                    .rounded(px(tight(4.0))),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(wide(17.0)))
                    .text_size(px(small()))
                    .line_height(px(wide(17.0)))
                    .text_color(rgb(hue().text_dim))
                    .children(scale),
            )
    }

    /// Name and value above a thin bar.
    fn small_meter(&self, control: &Control) -> Div {
        let value = self.transceiver.status.values.get(&control.name).copied();
        let peak = self.rig_peak(&control.name).or(value);
        let Kind::Meter { low, high, .. } = &control.kind else {
            return div();
        };
        let part = |v: Option<f64>| v.map_or(0.0, |v| (v - low) / (high - low).max(1e-9)) as f32;
        let bad = value.is_some_and(|v| is_bad(&control.name, v));
        let (color, text) = match (bad, value) {
            (true, _) => (hue().transmit, hue().transmit_text),
            (_, Some(_)) => (hue().text_soft, hue().text_strong),
            _ => (hue().text_soft, hue().text_faint),
        };
        let words = value.map_or("\u{2013}".into(), |v| shown(&control.kind, v));
        column()
            .gap(px(tight(4.0)))
            .child(
                row()
                    .justify_between()
                    .gap(px(tight(6.0)))
                    .text_size(px(small()))
                    .line_height(px(wide(18.0)))
                    .child(dim(control.label.clone()).min_w_0().truncate())
                    .child(div().flex_none().text_color(rgb(text)).child(words)),
            )
            .child(
                self.meter(part(value), part(peak), color, tight(8.0))
                    .overflow_hidden()
                    .rounded(px(tight(3.0))),
            )
    }
}
