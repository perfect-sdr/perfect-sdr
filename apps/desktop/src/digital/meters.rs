// SPDX-License-Identifier: MPL-2.0

//! How well a signal is read, the lamp for stations that say in which mode they send, and the past once more.

use gpui::{Context, Div, PathBuilder, Stateful, canvas, div, point, px, rgb};
use perfect_sdr_engine::{Announced, DigitalTuning};

use super::kit::*;
use super::*;

/// Follows a signal that drifts.
pub const FOLLOWS: &str = "Follow the signal";
/// Goes to the mode that a station announced.
pub const AUTO: &str = "Switch to announced modes";
pub const SQUELCH: &str = "Text squelch";
/// Reads Morse code only at the speed of now.
pub const HOLD: &str = "Hold the speed";
/// Seconds of the past that are read once more, if so much is kept.
const PAST: f32 = 60.0;
/// An announcement is offered for so many seconds.
const OFFERED: f64 = 40.0;
/// Below so many dB the unwanted tones of a PSK signal are fine.
const CLEAN: f32 = -24.0;

impl Station {
    /// The speed at which Morse code is read, if it is held.
    pub fn fixed_speed(&self) -> Option<f32> {
        self.digital.speed
    }

    pub fn toggle_speed_lock(&mut self) {
        let now = self.reading_of(self.digital.tabs.chosen().id);
        let now = now.and_then(|r| r.text.speed);
        self.digital.speed = match (self.digital.speed, now) {
            (Some(_), _) => None,
            (None, Some(speed)) => Some(speed.round()),
            (None, None) => return self.say("No Morse code is heard whose speed could be held"),
        };
    }

    /// The last announcement of a station, as long as it is fresh and nobody has answered it.
    fn announced(&self) -> Option<Announced> {
        let all = self
            .digital
            .tabs
            .readings
            .values()
            .flat_map(|r| &r.announced);
        let last = all.max_by(|a, b| a.time.cmp(&b.time))?;
        let since = last.time.elapsed().ok()?.as_secs_f64();
        let key = (last.time, last.hz as i64);
        (since < OFFERED && self.digital.answered != Some(key)).then_some(*last)
    }

    /// Goes to the station that announced its mode.
    pub fn take_announced(&mut self) {
        let Some(new) = self.announced() else {
            return self.say("No station has announced its mode in the last seconds");
        };
        self.leave_announced();
        let rx = self.receivers.get(self.selected_on(Screen::Digital));
        let shift = rx.map_or(0.0, |r| r.frequency - r.received());
        self.digital.tabs.active = 0;
        self.choose_digital(new.mode.label(), self.is_on(REVERSED));
        self.go_to_signal(new.hz + shift);
        self.say(format!("Now in {}", new.mode.label()));
    }

    pub fn leave_announced(&mut self) {
        self.digital.answered = self.announced().map(|a| (a.time, a.hz as i64));
    }

    /// Follows announcements by itself, if that is wanted and nothing is being sent.
    pub fn follow_announced(&mut self) {
        let may = self.digital.on_own_screen && self.is_on(AUTO) && !self.is_outgoing();
        if may && self.ticks.is_multiple_of(4) && self.announced().is_some() {
            self.take_announced();
        }
    }

    pub fn announced_row(&self, cx: &mut Context<Self>) -> Option<Div> {
        let new = self.announced()?;
        let rx = self.receivers.get(self.selected_on(Screen::Digital))?;
        let hz = new.hz + rx.frequency - rx.received() + self.shown_offset(rx);
        let lamp = div()
            .flex_none()
            .size(px(10.0))
            .rounded(px(5.0))
            .bg(rgb(hue().accent));
        let words = format!("A station at {} MHz sends {}", mhz(hz), new.mode.label());
        Some(
            row()
                .flex_none()
                .gap(px(tight(8.0)))
                .child(lamp)
                .child(div().flex_1().min_w_0().truncate().child(words))
                .child(
                    small_chip("take announced", "Switch", true)
                        .on_click(Self::act(cx, Self::take_announced)),
                )
                .child(
                    small_chip("leave announced", "×", false)
                        .named("Close")
                        .on_click(Self::act(cx, Self::leave_announced)),
                ),
        )
    }

    /// Reads the last minute at the chosen place once more, for what was missed.
    pub fn read_digital_again(&mut self) {
        let id = self.digital.tabs.chosen().id;
        match self.digital_engine() {
            Some(engine) => {
                engine.read_again(id, PAST);
                self.digital.shows_again = true;
            }
            None => self.say("Only a real radio keeps its past"),
        }
    }

    /// The text of the past, below the one that is read now.
    pub fn again_box(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.digital.shows_again {
            return None;
        }
        let again = self
            .reading_of(self.digital.tabs.chosen().id)?
            .again
            .as_ref()?;
        let state = match again {
            a if a.seconds == 0.0 => {
                "Nothing of the past is kept. Set \"Keep for rewinding\" in Settings, Recordings"
                    .into()
            }
            a if a.done < 1.0 => format!(
                "Reading the last {:.0} s once more: {:.0} %",
                a.seconds,
                a.done * 100.0
            ),
            a => format!("The last {:.0} s once more", a.seconds),
        };
        let text = div()
            .id("text of the past")
            .max_h(px(wide(110.0)))
            .overflow_y_scroll()
            .text_color(rgb(hue().text_strong))
            .child(raw(again.text.trim()));
        Some(
            column()
                .flex_none()
                .gap(px(tight(4.0)))
                .p(px(tight(8.0)))
                .rounded(px(tight(8.0)))
                .bg(rgb(hue().section))
                .child(
                    row().child(dim(state).flex_1()).child(
                        small_chip("close again", "×", false)
                            .named("Close")
                            .on_click(Self::act(cx, |s| s.digital.shows_again = false)),
                    ),
                )
                .child(text),
        )
    }

    /// A picture that shows whether a signal is tuned: two bunches of points for PSK, a cross for RTTY.
    fn tuning_picture(&self, tuning: &DigitalTuning) -> Option<Div> {
        let (points, is_line) = match tuning {
            DigitalTuning::None => return None,
            DigitalTuning::Turns(points) => (points, false),
            DigitalTuning::Tones(points) => (points, true),
        };
        let points: Vec<(f32, f32)> = points.iter().map(|p| (p.re, p.im)).collect();
        let side = wide(46.0);
        let color = hue().accent;
        let picture = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let middle = bounds.center();
                let at = |p: &(f32, f32)| {
                    let reach = side / 2.0 - 3.0;
                    let far = |v: f32| (v.clamp(-1.2, 1.2) / 1.2) * reach;
                    point(middle.x + px(far(p.0)), middle.y - px(far(p.1)))
                };
                if is_line {
                    let mut path = PathBuilder::stroke(px(1.0));
                    for (i, p) in points.iter().enumerate() {
                        match i {
                            0 => path.move_to(at(p)),
                            _ => path.line_to(at(p)),
                        }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgb(color));
                    }
                } else {
                    for p in &points {
                        let mut path = PathBuilder::stroke(px(1.5));
                        path.move_to(middle);
                        path.line_to(at(p));
                        if let Ok(path) = path.build() {
                            window.paint_path(path, clear(color, 0x90));
                        }
                    }
                }
            },
        );
        Some(
            div()
                .flex_none()
                .size(px(side))
                .rounded(px(side / 2.0))
                .bg(rgb(hue().well))
                .border_1()
                .border_color(rgb(hue().line))
                .child(picture.size_full()),
        )
    }

    /// Strength, purity, quality, and what belongs to the reading of the chosen place.
    pub fn digital_meters(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let reading = self.reading_of(self.digital.tabs.chosen().id);
        let fact = |name: &'static str, value: String, color: u32| {
            column()
                .flex_none()
                .min_w(px(wide(56.0)))
                .child(above(name))
                .child(bold(value).text_color(rgb(color)))
        };
        let plain = hue().text_strong;
        let none = || "–".to_string();
        let text = reading.map(|r| &r.text);
        let snr = text.and_then(|t| t.snr);
        let imd = text.and_then(|t| t.imd);
        let quality = text.map_or(0.0, |t| t.quality);
        let is_morse = matches!(self.digital_work(), DigitalWork::Morse);
        let picture = text.and_then(|t| self.tuning_picture(&t.tuning));
        let state = match text {
            Some(t) if t.is_locked => "Reading",
            _ => "Waiting for a signal",
        };
        let second = match is_morse {
            true => {
                let speed = text.and_then(|t| t.speed);
                fact(
                    "Speed",
                    speed.map_or_else(none, |s| format!("{s:.0} WPM")),
                    plain,
                )
            }
            false => {
                let color = match imd {
                    Some(imd) if imd > CLEAN => hue().transmit,
                    _ => plain,
                };
                fact(
                    "IMD",
                    imd.map_or_else(none, |i| format!("{i:.0} dB")),
                    color,
                )
            }
        };
        let quality = column()
            .flex_none()
            .w(px(wide(84.0)))
            .gap(px(3.0))
            .child(above("Quality"))
            .child(crate::phone::kit::bar(quality, hue().accent));
        let hold = is_morse.then(|| {
            let label = match self.digital.speed {
                Some(speed) => format!("{speed:.0} WPM held"),
                None => HOLD.into(),
            };
            small_chip(HOLD, label, self.digital.speed.is_some())
                .on_click(Self::act(cx, Self::toggle_speed_lock))
        });
        let squelch = format!("{:.0} %", self.value(Slider::TextSquelch));
        flowing("digital meters line")
            // There is room for all of it on the page of a phone.
            .when(phone(), |d| d.flex_wrap())
            .children(picture)
            .child(fact(
                "Signal to noise",
                snr.map_or_else(none, |s| format!("{s:.0} dB")),
                plain,
            ))
            .child(second)
            .child(quality)
            .child(dim(state).flex_none().text_size(px(small())))
            .children(self.info("Digital meters", cx))
            .child(div().flex_1())
            .children(hold)
            .child(self.named_slider(SQUELCH, Slider::TextSquelch, squelch, cx))
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(4.0)))
                    .child(self.switch_chip(AUTO, "RSID", cx).named(AUTO))
                    .children(self.info(AUTO, cx)),
            )
    }
}
