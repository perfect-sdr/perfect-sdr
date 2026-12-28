// SPDX-License-Identifier: MPL-2.0

//! The waterfall of the Digital screen: a fine picture of the few kHz around the receiver, with the places that are read.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollEvent, Stateful, canvas, div, point, px, rgb,
};

use super::kit::*;
use super::meters::FOLLOWS;
use super::tabs::{NAMES, REACH, WHOLE};
use super::*;
use crate::scope::{Aim, Placed, Scope, Trace};

pub const SPAN: &str = "Digital span";
pub const SPANS: [&str; 6] = ["1.5 kHz", "3 kHz", "6 kHz", "12 kHz", "24 kHz", "40 kHz"];
/// The lists that open over the screen.
pub const PLACE_MENU: &str = "Signal menu";
pub const CENTER_MENU: &str = "Center on";
/// Where the middle of a signal can be put, in Hz beside the dial.
const CENTERS: [f64; 4] = [1_000.0, 1_500.0, 2_000.0, 2_210.0];
/// Part of the height for the curve.
const CURVE: f32 = 0.22;
/// A finger never rests quite still.
const STILL: f32 = 8.0;
/// Letters beside a trace.
const LETTERS: usize = 26;

/// The colors of the three places.
pub fn color_of(number: usize) -> u32 {
    match number {
        0 => hue().accent,
        1 if is_bright() => 0x1c66b0,
        1 => 0x4a9df0,
        _ if is_bright() => 0x7a3fc4,
        _ => 0xb27cf2,
    }
}

pub struct Water {
    pub scope: Rc<RefCell<Scope>>,
    pointer: Option<Point<Pixels>>,
    /// Where the finger or the mouse came down, until it is lifted.
    held: Option<Point<Pixels>>,
    drags: bool,
    /// Where the texts beside the signals stand.
    traces: Rc<RefCell<Vec<Placed>>>,
    /// The frequency for which the menu is open, as on the dial.
    pub menu: f64,
    /// Rows of a made-up radio so far.
    rows: u64,
}

impl Default for Water {
    fn default() -> Self {
        Self {
            scope: Rc::new(RefCell::new(Scope::new())),
            pointer: None,
            held: None,
            drags: false,
            traces: Rc::default(),
            menu: 0.0,
            rows: 0,
        }
    }
}

pub fn span_of(label: &str) -> f64 {
    let khz = label.trim_end_matches(" kHz").parse::<f64>();
    khz.unwrap_or(3.0) * 1e3
}

/// The part of the band that is shown, as its middle and its width beside the dial.
fn view(mode: Mode, span: f64, main: f64) -> f64 {
    let side = match mode {
        Mode::Usb => 1.0,
        Mode::Lsb => -1.0,
        _ => return 0.0,
    };
    match span {
        // The place stays in sight.
        s if s < 3_000.0 => side * (main.abs() - s / 2.0).clamp(0.0, 3_000.0 - s) + side * s / 2.0,
        s if s <= 6_000.0 => side * s / 2.0,
        _ => 0.0,
    }
}

/// The last letters of a text on one line.
fn end_of_line(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let all: Vec<char> = words.chars().filter(|c| !c.is_control()).collect();
    all[all.len().saturating_sub(LETTERS)..].iter().collect()
}

impl Station {
    /// Starts or ends the reading of the whole band. All of it is then in sight.
    pub fn toggle_band_reading(&mut self) {
        self.toggle(BAND);
        let span = if self.is_on(BAND) { SPANS[5] } else { SPANS[1] };
        self.set_option(SPAN, span);
    }

    fn digital_rx(&self) -> Option<&Receiver> {
        self.receivers.get(self.selected_on(Screen::Digital))
    }

    /// Width of a signal of the mode, in Hz.
    fn signal_width(&self) -> f64 {
        match work(self.option(MODE), false) {
            DigitalWork::Text(mode) | DigitalWork::Band(mode) => mode.width(),
            DigitalWork::Packets(PacketWay::Hf300) => 500.0,
            DigitalWork::Packets(_) => 12_000.0,
            DigitalWork::Morse | DigitalWork::MorseBand => 100.0,
        }
    }

    /// Takes the new rows. Runs with every tick while the screen is open.
    pub fn follow_water(&mut self) {
        let Some(rx) = self.digital_rx() else { return };
        let is_sample = self.radio(rx.device).is_some_and(Radio::is_sample);
        let dial = rx.received();
        let rows = match self.digital_engine() {
            Some(engine) => engine.take_close_rows(),
            None if is_sample && self.screen == Screen::Digital => {
                let row = perfect_sdr_engine::CLOSE_ROW.as_secs_f64();
                let count = (now() / row) as u64;
                let from = self.digital.water.rows.max(count.saturating_sub(100));
                self.digital.water.rows = count;
                (from..count).map(|n| sample::row(dial, n)).collect()
            }
            None => Vec::new(),
        };
        {
            let mut scope = self.digital.water.scope.borrow_mut();
            scope.set_row_time(perfect_sdr_engine::CLOSE_ROW);
            rows.into_iter().for_each(|row| scope.push_row(row));
        }
    }

    /// The frequency under a point, as on the dial.
    fn water_hz(&self, place: Point<Pixels>) -> Option<f64> {
        let rx = self.digital_rx()?;
        let hz = self.digital.water.scope.borrow().hz_at(place)?;
        Some((hz - rx.received() + rx.frequency).round())
    }

    pub fn open_place_menu(&mut self, position: Point<Pixels>) {
        if let Some(hz) = self.water_hz(position) {
            self.digital.water.menu = hz;
            self.digital.menu_family = None;
            self.popup = Some(Popup {
                name: PLACE_MENU,
                position,
            });
        }
    }

    fn press_water(&mut self, place: Point<Pixels>) {
        self.digital.water.held = Some(place);
        self.digital.water.drags = false;
        // A text beside a signal stands for the signal.
        let found = {
            let traces = self.digital.water.traces.borrow();
            traces
                .iter()
                .find(|t| t.bounds.contains(&place))
                .map(|t| t.id)
        };
        let of_text = found.and_then(|id| {
            let reading = self.reading_of(WHOLE)?;
            let rx = self.digital_rx()?;
            let station = reading.stations.iter().find(|s| s.number == id)?;
            Some(station.hz + rx.frequency - rx.received())
        });
        if let Some(hz) = of_text.or_else(|| self.water_hz(place)) {
            self.set_digital_place(self.digital.tabs.active, hz);
        }
    }

    fn drag_water(&mut self, place: Point<Pixels>) {
        let Some(from) = self.digital.water.held else {
            return;
        };
        let moved = f32::from(place.x - from.x)
            .abs()
            .max(f32::from(place.y - from.y).abs());
        if !self.digital.water.drags && moved < if touch() { STILL } else { 2.0 } {
            return;
        }
        self.digital.water.drags = true;
        let active = self.digital.tabs.active;
        let Some((rx, hz)) = self.digital_rx().zip(self.water_hz(place)) else {
            return;
        };
        if active > 0 {
            return self.set_digital_place(active, hz);
        }
        // The dial stays where it is, or the signals would run away under the mouse.
        if matches!(rx.mode, Mode::Usb | Mode::Lsb) {
            let (low, high) = rx.edges();
            let hz = hz.clamp(rx.frequency + low, rx.frequency + high);
            self.go_to_signal(hz);
        }
    }

    /// Moves the chosen place by so many Hz.
    pub fn nudge_place(&mut self, by: f64) {
        let tabs = &self.digital.tabs;
        let (open, active) = (tabs.open, tabs.active);
        if let Some(hz) = self.signal_place(open, active) {
            self.set_digital_place(active, hz + by);
        }
    }

    /// Goes to the next signal of the mode above or below.
    pub fn next_signal(&mut self, is_up: bool) {
        let tabs = &self.digital.tabs;
        let (open, active) = (tabs.open, tabs.active);
        let Some((rx, hz)) = self.digital_rx().zip(self.signal_place(open, active)) else {
            return;
        };
        let shift = rx.frequency - rx.received();
        let ids = [WHOLE, tabs.chosen().id];
        let found = ids.iter().find_map(|id| {
            let reading = self.reading_of(*id)?;
            reading.signal_beside(hz - shift, is_up)
        });
        match found {
            Some(hz) => self.set_digital_place(active, hz + shift),
            None if is_up => self.say("There is no signal above"),
            None => self.say("There is no signal below"),
        }
    }

    /// Turns the dial while the station that is read stays the same: its tone goes up or down.
    pub fn center_signal(&mut self, tone: f64) {
        let open = self.digital.tabs.open;
        self.at(At::On(Screen::Digital), |s| {
            let Some((rx, hz)) = s.receiver().zip(s.signal_place(open, 0)) else {
                return;
            };
            let (device, side) = match rx.mode {
                Mode::Usb => (rx.device, 1.0),
                Mode::Lsb => (rx.device, -1.0),
                _ => return s.say("Only in USB and LSB a signal lies beside the frequency"),
            };
            if s.is_on("Frequency lock") {
                return s.say("The frequency is locked");
            }
            s.tune_radio(device, hz - side * tone);
            s.go_to_signal(hz);
        });
    }

    /// The same by so many Hz.
    pub fn shift_dial(&mut self, by: f64) {
        let Some(rx) = self.digital_rx() else { return };
        let tone = self.digital_offset(rx).abs() - by;
        if !(0.0..=3_000.0).contains(&tone) {
            return self.say("The signal would no longer be heard");
        }
        self.center_signal(tone);
    }

    /// The last words of every station of the band, to be written beside its signal.
    fn traces(&self) -> Vec<Trace> {
        if !self.is_on(BAND) {
            return Vec::new();
        }
        let Some(reading) = self.reading_of(WHOLE) else {
            return Vec::new();
        };
        let width = self.signal_width();
        let one = |station: &perfect_sdr_engine::DigitalStation| {
            let call = words::calls(&station.text).pop();
            let mark = call.map(|call| {
                let call = &station.text[call];
                let known = self.known_call(call);
                (
                    format!("{} {}", call.to_uppercase(), known.label()),
                    known.color(),
                )
            });
            Trace {
                id: station.number,
                hz: station.hz,
                width,
                text: end_of_line(&station.text),
                mark,
                is_loud: self.alarm_in(&station.text),
            }
        };
        let read = reading.stations.iter().filter(|s| s.quality >= SURE);
        read.map(one).collect()
    }

    pub fn digital_waterfall(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let water = &self.digital.water;
        let (scope, places) = (water.scope.clone(), water.traces.clone());
        let width = self.signal_width();
        let mut marks = Vec::new();
        let mut look = None;
        if let Some(rx) = self.digital_rx()
            && let Some(radio) = self.radio(rx.device)
        {
            let shift = rx.received() - rx.frequency;
            let span = span_of(self.option(SPAN)).min(2.0 * REACH);
            let main = self.digital_offset(rx);
            let center = rx.received() + view(rx.mode, span, main);
            water.scope.borrow_mut().pointer = water.pointer.filter(|_| !water.drags && !touch());
            let mut now = self.look(radio, center, span, true);
            (now.marks, now.names) = (Vec::new(), Vec::new());
            (now.part, now.relief, now.transmitting) = (CURVE, false, false);
            let pointer = water.pointer.filter(|_| !water.drags && !touch());
            now.aim = pointer
                .and_then(|p| water.scope.borrow().hz_at(p))
                .map(|hz| Aim {
                    frequency: hz,
                    edges: (-width / 2.0, width / 2.0),
                });
            look = Some(now);
            if let Some((hz, _)) = self.own_mark(rx.device) {
                marks.push((hz, hue().transmit, "TX"));
            }
            let open = self.digital.tabs.open;
            let several = self.digital.tabs.now().channels.iter().flatten().count() > 1;
            for number in (0..NAMES.len()).rev() {
                if let Some(hz) = self.signal_place(open, number) {
                    let name = if several { NAMES[number] } else { "" };
                    marks.push((hz + shift, color_of(number), name));
                }
            }
        }
        let traces = self.traces();
        div()
            .id("digital waterfall")
            .size_full()
            .overflow_hidden()
            .cursor_crosshair()
            .child(Self::stays(cx))
            .child(Self::long_press(cx, |s, place| {
                s.digital.water.held = None;
                s.open_place_menu(place);
            }))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        let Some(look) = look else { return };
                        let mut scope = scope.borrow_mut();
                        scope.paint(bounds, &look, window, cx);
                        for (hz, color, name) in marks {
                            scope.paint_mark((hz, width), color, name, window, cx);
                        }
                        *places.borrow_mut() = scope.paint_traces(&traces, window, cx);
                    },
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.press_water(event.position);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.open_place_menu(event.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.digital.water.pointer = Some(event.position);
                if event.pressed_button == Some(MouseButton::Left) {
                    this.drag_water(event.position);
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.digital.water.held = None),
            )
            .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                if !inside {
                    (this.digital.water.pointer, this.digital.water.held) = (None, None);
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let moved = f32::from(event.delta.pixel_delta(px(16.0)).y);
                let step = if event.modifiers.shift { 1.0 } else { 10.0 };
                this.nudge_place(step * f64::from(moved.signum()) * f64::from(moved != 0.0));
                cx.notify();
            }))
    }

    /// A button that opens a list of its own below it.
    fn menu_chip(
        &self,
        name: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let places = self.places.clone();
        small_chip(name, label, false)
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Opener(name), bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .on_click(Self::act(cx, move |s| {
                let place = s.places.borrow().get(&Place::Opener(name)).copied();
                s.popup = place.map(|p| Popup {
                    name,
                    position: point(p.left(), p.bottom() + px(4.0)),
                });
            }))
    }

    /// What is under the mouse, or where the chosen place is: the frequency and the tone.
    fn water_words(&self) -> Option<(String, String)> {
        let rx = self.digital_rx()?;
        let tabs = &self.digital.tabs;
        let hz = self.signal_place(tabs.open, tabs.active)?;
        let on_air = hz + self.shown_offset(rx);
        let tone = format!("{:.0} Hz", hz - rx.frequency);
        let khz = format!("{:.2} kHz", on_air / 1e3);
        Some((tone, khz))
    }

    /// Everything that moves the place that is read: on a phone in one line that can be moved.
    pub fn digital_tuning(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let step = |id: &'static str, label: &'static str, by: f64, cx: &mut Context<Self>| {
            small_chip(id, label, false).on_click(Self::act(cx, move |s| s.nudge_place(by)))
        };
        let next = |id: &'static str, label: &'static str, up: bool, cx: &mut Context<Self>| {
            small_chip(id, label, false).on_click(Self::act(cx, move |s| s.next_signal(up)))
        };
        let dial = |id: &'static str, label: &'static str, by: f64, cx: &mut Context<Self>| {
            small_chip(id, label, false).on_click(Self::act(cx, move |s| s.shift_dial(by)))
        };
        let (tone, khz) = self.water_words().unwrap_or_default();
        let color = color_of(self.digital.tabs.active);
        let words = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                bold(tone)
                    .text_color(rgb(color))
                    .min_w(px(wide(62.0)))
                    .text_right(),
            )
            .child(dim(khz).min_w(px(wide(100.0))));
        let part = || row().flex_none().gap(px(tight(4.0)));
        flowing("digital tuning")
            .when(phone(), |d| d.px(px(12.0)).py(px(5.0)))
            .child(
                part()
                    .child(next("signal below", "‹ Signal", false, cx).named("Previous signal"))
                    .child(next("signal above", "Signal ›", true, cx).named("Next signal")),
            )
            .child(
                part()
                    .child(step("tone -10", "−10", -10.0, cx))
                    .child(step("tone -1", "−1", -1.0, cx))
                    .child(words)
                    .child(step("tone +1", "+1", 1.0, cx))
                    .child(step("tone +10", "+10", 10.0, cx)),
            )
            .child(
                part()
                    .child(self.menu_chip(CENTER_MENU, "Center ▾", cx))
                    .child(dial("dial -500", "−500", -500.0, cx).named("Dial 500 Hz down"))
                    .child(dial("dial +500", "+500", 500.0, cx).named("Dial 500 Hz up"))
                    .children(self.info(CENTER_MENU, cx)),
            )
            .child(
                part()
                    .child(self.switch_chip(FOLLOWS, "AFC", cx).named(FOLLOWS))
                    .children(self.info(FOLLOWS, cx)),
            )
            .child(
                part()
                    .child(self.option_chip(SPAN, &|id, label, on| small_chip(id, label, on), cx))
                    .child(
                        small_chip(BAND, "Whole band", self.is_on(BAND))
                            .on_click(Self::act(cx, Self::toggle_band_reading)),
                    )
                    .children(self.info(BAND, cx)),
            )
    }

    /// The places for the middle of a signal.
    pub fn center_entries(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let one = |tone: &f64| {
            let tone = *tone;
            entry(format!("center {tone:.0}"), false)
                .child(format!("{tone:.0} Hz"))
                .on_click(Self::act(cx, move |s| s.center_signal(tone)))
        };
        CENTERS.iter().map(one).collect()
    }

    /// The waterfall in its box, with the line of buttons.
    pub fn digital_water_card(&self, cx: &mut Context<Self>) -> Div {
        let picture = div()
            .relative()
            .flex_1()
            .min_h(px(140.0))
            .overflow_hidden()
            .rounded(px(tight(10.0)))
            .bg(rgb(theme().plot))
            .child(match self.digital_rx() {
                Some(_) => self.digital_waterfall(cx).into_any_element(),
                None => dim("Connect a radio, and its signals appear here.")
                    .p(px(tight(20.0)))
                    .into_any_element(),
            });
        card()
            .flex_1()
            .min_h_0()
            .child(picture)
            .child(self.digital_tuning(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_side_that_is_heard() {
        assert_eq!(view(Mode::Usb, 3e3, 1_500.0), 1_500.0);
        assert_eq!(view(Mode::Lsb, 3e3, -1_500.0), -1_500.0);
        assert_eq!(view(Mode::Usb, 40e3, 1_500.0), 0.0);
        assert_eq!(view(Mode::Cw, 1.5e3, 0.0), 0.0);
        // The narrow picture goes along with the place, but not over the ends.
        assert_eq!(view(Mode::Usb, 1.5e3, 1_500.0), 1_500.0);
        assert_eq!(view(Mode::Usb, 1.5e3, 100.0), 750.0);
        assert_eq!(view(Mode::Usb, 1.5e3, 2_900.0), 2_250.0);
        assert_eq!(view(Mode::Lsb, 1.5e3, -2_900.0), -2_250.0);
    }

    #[test]
    fn every_width_can_be_read() {
        assert_eq!(SPANS.map(span_of), [1.5e3, 3e3, 6e3, 12e3, 24e3, 40e3]);
        assert_eq!(end_of_line("CQ CQ\nde  Q1ABC"), "CQ CQ de Q1ABC");
        assert_eq!(end_of_line(&"x".repeat(60)).len(), LETTERS);
    }
}
