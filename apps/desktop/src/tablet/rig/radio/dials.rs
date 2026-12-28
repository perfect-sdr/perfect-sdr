// SPDX-License-Identifier: MPL-2.0

//! The frequencies of the radio in large digits, with the mode, what copies and swaps them, and what the radio is doing.

use gpui::{AccessibleAction, Context, KeyDownEvent};

use super::*;
use crate::controls::{Dial, Turned};
use crate::screen::mhz;
use crate::transceiver::face::{DATE, DATES, List, MAIN, SECOND, time_and_date};
use perfect_sdr_rig::Kind;

/// Width of nine digits with their gaps at the size 1, and of one more.
const NINE: f32 = 234.0;
const DIGIT: f32 = 24.0;

/// Controls that say something about the state of the radio wherever they are, by a part of their name.
const TELLING: [&str; 14] = [
    "split", "lock", "rit", "xit", "vox", "scan", "tone", "ctcss", "dcs", "tsql", "memory", "busy",
    "sat", "dual",
];

impl Station {
    pub(super) fn rig_frequencies(&self, width: f32, clock: bool, cx: &mut Context<Self>) -> Div {
        let dials = self.rig_dials();
        let inner = width - 2.0 * tight(16.0);
        let digits = |name: &str| {
            let count = self
                .rig_value(name)
                .map_or(9, |hz| format!("{hz:09.0}").len());
            NINE + DIGIT * (count as f32 - 9.0)
        };
        // Beside each other the main one is larger.
        let stacked = inner < 560.0;
        let share = |i: usize| match (stacked, i) {
            (true, 0) => (inner, 1.7),
            (true, _) => (inner * 0.74, 1.2),
            (false, 0) => (inner * 0.56, 1.75),
            (false, _) => (inner * 0.36 / (dials.len() - 1).max(1) as f32, 1.1),
        };
        let shown = dials.iter().enumerate().map(|(i, (name, label))| {
            let (room, most) = share(i);
            let scale = (room / digits(name)).min(most);
            self.rig_dial(name, label, scale, cx)
        });
        let shown: Vec<_> = shown.collect();
        let shown = match stacked {
            true => column().gap(px(tight(8.0))),
            false => row().items_end().justify_between().gap(px(tight(16.0))),
        }
        .children(shown);
        let keys = self.face.keys.then(|| self.rig_keys(cx));
        card()
            .flex_none()
            .px(px(tight(16.0)))
            .gap(px(tight(10.0)))
            .child(
                row()
                    .flex_wrap()
                    .min_h(px(tight(30.0)))
                    .gap(px(tight(8.0)))
                    .children(self.rig_tags(cx))
                    .child(div().flex_1())
                    .children(clock.then(|| self.rig_clock(cx)))
                    .children(self.info("Frequencies of the radio", cx)),
            )
            .child(shown)
            .child(self.rig_between(cx))
            .children(keys)
    }

    /// One frequency with its name and its mode.
    fn rig_dial(&self, name: &str, label: &str, scale: f32, cx: &mut Context<Self>) -> Div {
        let tuned = name == self.rig_tuned();
        let which = name.to_string();
        let mark = tuned && self.rig_dials().len() > 1;
        let mode = match name {
            MAIN => self.rig_mode().map(|mode| {
                let button = chip("mode of the radio", format!("{mode} {DOWN}"), false)
                    .named("Mode of the radio")
                    .valued(mode)
                    .h(px(tight(34.0)));
                self.rig_list_button("mode", List::Mode, button, cx)
            }),
            // Some radios have a mode of its own for the second one.
            SECOND => self.rig_control("b_mode").map(|c| {
                let button = chip("mode of the second", "", false).h(px(tight(34.0)));
                let value = self.rig_choice_words(c);
                let button = button
                    .named(c.label.clone())
                    .child(format!("{value} {DOWN}"));
                self.rig_list_button("b_mode", List::Control(c.name.clone()), button, cx)
            }),
            _ => None,
        };
        let turn = |up: f64| {
            let name = which.clone();
            cx.listener(move |s, _: &(), _, cx| {
                s.turn_rig(&name, up * 10f64.powi(s.face.digit as i32));
                cx.notify();
            })
        };
        let (up, down) = (turn(1.0), turn(-1.0));
        let dial = Dial {
            id: SharedString::from(format!("dial {name}")).into(),
            name: label.to_string(),
            hz: self.rig_value(name).unwrap_or(0.0),
            scale,
            typed: (tuned && !self.face.typed.is_empty()).then(|| self.face.typed.clone()),
            marked: tuned.then_some(self.face.digit),
            held: true,
        };
        let turned = which.clone();
        let dial = self
            .dial(dial, cx, move |s, change| match change {
                Turned::Pressed(hz) => s.press_digit(&turned, hz),
                Turned::Rolled(hz) => s.turn_rig(&turned, hz),
            })
            .on_reader(AccessibleAction::Increment, move |_, window, cx| {
                up(&(), window, cx)
            })
            .on_reader(AccessibleAction::Decrement, move |_, window, cx| {
                down(&(), window, cx)
            })
            // The keys go to the frequency that the keyboard has reached.
            .on_key_down(cx.listener(move |s, event: &KeyDownEvent, _, cx| {
                if event.keystroke.modifiers.modified() || which != MAIN && which != SECOND {
                    return;
                }
                let before = std::mem::replace(&mut s.face.alt, which == SECOND);
                if s.rig_key(&event.keystroke) {
                    cx.stop_propagation();
                    cx.notify();
                } else {
                    s.face.alt = before;
                }
            }))
            .flex_none();
        column()
            .flex_none()
            .gap(px(tight(2.0)))
            .child(
                row()
                    .min_h(px(tight(34.0)))
                    .gap(px(tight(8.0)))
                    .child(match mark {
                        true => bold(label.to_string()).text_color(rgb(hue().text_strong)),
                        false => dim(label.to_string()),
                    })
                    .children(mode),
            )
            .child(dial)
    }

    /// What is done with both frequencies.
    fn rig_between(&self, cx: &mut Context<Self>) -> Div {
        let has = |name: &str| self.rig_control(name).is_some_and(|c| c.settable);
        let mut keys = Vec::new();
        if has(SECOND) {
            keys.push(
                chip("tune the second", "ALT", self.face.alt)
                    .named("Tune the second frequency (ALT)")
                    .on_click(Self::act(cx, Self::toggle_alt)),
            );
        }
        if has("split") {
            let on = self.rig_value("split").is_some_and(|v| v > 0.0);
            keys.push(
                chip("split of the radio", "Split", on).on_click(Self::act(cx, move |s| {
                    s.change_rig("split", f64::from(u8::from(!on)))
                })),
            );
        }
        for (name, id, label) in [
            ("swap", "swap both", "Swap"),
            ("equal", "copy to the second", "Copy to the second"),
        ] {
            if has(name) {
                keys.push(
                    chip(id, label, false)
                        .on_click(Self::act(cx, move |s| s.change_rig(name, 1.0))),
                );
            }
        }
        keys.push(
            chip("type the frequency", "Type a frequency", self.face.keys).on_click(Self::act(
                cx,
                |s| {
                    s.face.keys = !s.face.keys;
                    s.face.typed.clear();
                },
            )),
        );
        wrap(keys.into_iter().map(|k| k.h(px(tight(38.0)))))
    }

    /// Keys for a frequency, for who has no keyboard.
    fn rig_keys(&self, cx: &mut Context<Self>) -> Div {
        const KEYS: [char; 11] = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '.', '0'];
        let keys = KEYS.map(|key| {
            chip(
                SharedString::from(format!("key {key}")),
                key.to_string(),
                false,
            )
            .named(if key == '.' {
                "Point".into()
            } else {
                key.to_string()
            })
            .on_click(Self::act(cx, move |s| s.type_rig(key)))
        });
        let back = chip("key back", "\u{232b}", false)
            .named("Delete the last digit")
            .on_click(Self::act(cx, |s| _ = s.face.typed.pop()));
        let take =
            chip("key take", "Tune", crate::theme::MAIN).on_click(Self::act(cx, Self::take_typed));
        let keys = keys.into_iter().chain([back]);
        column()
            .gap(px(tight(7.0)))
            .max_w(px(wide(420.0)))
            .child(columns(6, keys.map(|k| k.h(px(tight(44.0))))))
            .child(
                row()
                    .gap(px(tight(10.0)))
                    .child(take.h(px(tight(44.0))).w(px(wide(120.0))))
                    .child(dim("In MHz. The keyboard works too.").text_size(px(small()))),
            )
    }

    /// What the radio is doing, in short words beside each other.
    fn rig_tags(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let status = &self.transceiver.status;
        let sends = status.sending || status.keyed;
        let tag = |text: SharedString, back: u32, color: u32| {
            row()
                .flex_none()
                .h(px(tight(26.0)))
                .px(px(tight(10.0)))
                .rounded(px(tight(8.0)))
                .bg(rgb(back))
                .text_color(rgb(color))
                .text_size(px(small()))
                .whitespace_nowrap()
                .child(text)
        };
        let calm = |text: SharedString| tag(text, hue().header, hue().text);
        let now = match sends {
            true => tag("On air".into(), hue().transmit, 0xffffff).font_weight(BOLD),
            false => calm("Receiving".into()),
        };
        let mut all = vec![now.into_any_element()];
        if let Some(hz) = self.rig_value(self.rig_tuned()) {
            let tag = match self.rig_band_words(hz) {
                (words, false) => calm(words),
                (words, true) => tag(words, hue().header, hue().transmit),
            };
            // The layout of the bands is chosen there.
            let tag = tag.id("band of the radio").cursor_pointer();
            all.push(
                tag.on_click(Self::act(cx, |s| s.open_settings(crate::bands::PAGE)))
                    .into_any_element(),
            );
        }
        for control in &status.portrait.controls {
            let mut parts = control.name.split('_');
            // A tone or a channel says nothing while it is not used.
            let used = |switch: &str| self.rig_value(switch).is_none_or(|v| v > 0.0);
            let idle = match control.name.as_str() {
                "tone_hz" => !used("tone"),
                "tone_squelch_hz" => !used("tone_squelch"),
                "dcs_code" => !used("dcs"),
                "memory" => !used("memory_mode"),
                _ => false,
            };
            if idle || !parts.any(|p| TELLING.contains(&p)) {
                continue;
            }
            let Some(value) = self.rig_value(&control.name) else {
                continue;
            };
            match &control.kind {
                Kind::Switch if value > 0.0 => {
                    all.push(calm(control.label.clone().into()).into_any_element())
                }
                Kind::Choice(_) if value > 0.0 => {
                    let words = crate::transceiver::panel::shown(&control.kind, value);
                    all.push(calm(format!("{} {words}", control.label).into()).into_any_element());
                }
                Kind::Level { .. } if control.name.starts_with("mem") => {
                    all.push(
                        calm(format!("{} {value:.0}", control.label).into()).into_any_element(),
                    );
                }
                _ => {}
            }
        }
        all
    }

    /// Time and date. A click writes them in another way.
    fn rig_clock(&self, cx: &mut Context<Self>) -> Div {
        let (form, date) = (self.option(face::CLOCK), self.option(DATE));
        let now = now();
        let (utc, day) = time_and_date(now, false, date);
        let (here, day_here) = time_and_date(now, true, date);
        let day = if form == "Local time" { day_here } else { day };
        let next = |key: &'static str, all: &'static [&'static str]| {
            move |s: &mut Self| {
                let place = all.iter().position(|o| *o == s.option(key)).unwrap_or(0);
                s.set_option(key, all[(place + 1) % all.len()]);
            }
        };
        let words = match form {
            "UTC" => format!("{utc} UTC"),
            "Local time" => format!("{here} local"),
            _ => format!("{utc} UTC \u{b7} {} local", &here[..here.len().min(5)]),
        };
        let part = |id: &'static str| {
            flat(id, "")
                .h(px(tight(30.0)))
                .px(px(tight(6.0)))
                .text_color(rgb(hue().text_soft))
        };
        row()
            .flex_none()
            .child(
                part("clock of the page")
                    .named("Clock, UTC or local time")
                    .child(words)
                    .on_click(Self::act(cx, next(face::CLOCK, face::CLOCKS))),
            )
            .child(
                part("date of the page")
                    .named("Date, in another form")
                    .child(day.unwrap_or("Date".into()))
                    .on_click(Self::act(cx, next(DATE, DATES))),
            )
    }

    /// What a list is set to. Some radios do not tell.
    pub(super) fn rig_choice_words(&self, control: &perfect_sdr_rig::Control) -> String {
        match self.rig_value(&control.name) {
            Some(value) => crate::transceiver::panel::shown(&control.kind, value),
            None => "\u{2013}".into(),
        }
    }

    /// A frequency for a scale, with as many digits as the scale needs.
    pub(super) fn rig_scale(hz: f64, step: f64) -> String {
        match step {
            s if s >= 10e3 => format!("{:.2}", hz / 1e6),
            s if s >= 1e3 => format!("{:.3}", hz / 1e6),
            _ => mhz(hz),
        }
    }
}
