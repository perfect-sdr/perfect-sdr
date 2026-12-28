// SPDX-License-Identifier: MPL-2.0

//! Text, pictures and packets that are sent as data: the strip below the waterfall of the Listen screen, and what
//! programs ask for. The engine of the radio reads them beside the sound, whatever is heard.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{AnyElement, App, Context, Div, ObjectFit, RenderImage, Stateful, div, img, px, rgb};
use perfect_sdr_engine::{
    DIGITAL_ROWS, Digital, DigitalMode, DigitalReading, DigitalWork, HeardPacket, PacketKind,
    PacketWay, symbol_name,
};
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

use crate::choice::At;
use crate::dialogs::Item;
use crate::orbit::compass;
use crate::ready::READY;
use crate::rotor::bearing;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

pub const PAGE: &str = "Digital modes";
/// The switch that shows the strip and lets the radio read.
pub const SWITCH: &str = "Digital decoder";
pub const MODE: &str = "Digital mode";
pub const BAND: &str = "Read the whole band";
pub const REVERSED: &str = "Other sideband";

const APRS: &str = "Packet 1200, APRS";
const PACKETS: [(&str, PacketWay); 3] = [
    (APRS, PacketWay::Afsk1200),
    ("Packet 9600", PacketWay::Fsk9600),
    ("Packet 300", PacketWay::Hf300),
];

/// The values of the options at the first start.
pub const OPTIONS: [(&str, &str); 1] = [(MODE, "PSK31")];

/// So much of the end of a text is drawn, in bytes. More does not fit.
const SHOWN: usize = 1200;
/// Lines of the strip, and when it was made larger.
const LINES: (f32, f32) = (3.0, 11.0);
/// Letters of a line of the list from which on it may be longer than the window: then only its end counts.
const LONG: usize = 40;
/// Below this quality a line of the list is likely something else than a text in this mode.
const SURE: f32 = 0.65;
/// Columns of a picture that are drawn.
const COLUMNS: usize = 420;

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        SWITCH,
        "Writes down text that is sent as data: RTTY, PSK31, Olivia, MFSK, Hell and many more, and packets with APRS. The text appears below the waterfall. With USB or LSB, click the signal in the waterfall.",
    ),
    (
        MODE,
        "How the station sends. Both sides have to use the same. PSK31 and RTTY are the most common ones on shortwave, Olivia works with very weak signals. APRS is on 144.800 MHz in Europe.",
    ),
    (
        BAND,
        "Reads all signals of this mode in the 40 kHz around the receiver at once. Click one of them to listen to it.",
    ),
    (
        REVERSED,
        "For a station that sends upside down, on the other sideband than usual. Try it if a clear signal gives only nonsense.",
    ),
    (
        "Receive APRS",
        "Tunes to the frequency for APRS where you are and lists the stations with their position, weather and messages.",
    ),
];

/// Short descriptions in the settings.
pub const ABOUT: &[(&str, &str)] = &[
    (SWITCH, "Reads data next to the sound"),
    (MODE, "Has to be the one of the station"),
    (BAND, "All signals of the mode at once"),
    (REVERSED, "For signals that are upside down"),
    (crate::sstv_send::MODE, "How SSTV pictures are sent"),
    (
        crate::sstv_send::WORDS,
        "At the top of every picture you send",
    ),
];

pub const NOTE: &str = "The radio reads near the frequency of the receiver on the Listen screen. FT8 and FT4 have a screen of their own. \
     Text can also be sent, with a radio or a transceiver that transmits; without one it goes into a recording.";

pub fn settings() -> Vec<(&'static str, Item)> {
    vec![
        (SWITCH, Item::Check),
        (MODE, Item::Options),
        (BAND, Item::Check),
        (REVERSED, Item::Check),
    ]
    .into_iter()
    .chain([("Texts to send with one press", Item::Heading)])
    .chain(READY.map(|name| (name, Item::Text("Name: text"))))
    .chain([
        ("Pictures", Item::Heading),
        (crate::sstv_send::MODE, Item::Options),
        (crate::sstv_send::WORDS, Item::Text("{mycall}")),
    ])
    .collect()
}

/// Everything that can be read.
pub fn modes() -> Vec<&'static str> {
    let packets = PACKETS.iter().map(|p| p.0);
    DigitalMode::all()
        .map(|m| m.label())
        .chain(packets)
        .collect()
}

fn work(label: &str, whole_band: bool) -> DigitalWork {
    if let Some((_, way)) = PACKETS.iter().find(|p| p.0 == label) {
        return DigitalWork::Packets(*way);
    }
    let mode = DigitalMode::from_label(label).unwrap_or_default();
    match whole_band && !mode.is_picture() {
        true => DigitalWork::Band(mode),
        false => DigitalWork::Text(mode),
    }
}

/// How far from the dial the middle of a signal usually is, in Hz.
fn usual_offset(mode: Mode, work: DigitalWork) -> f64 {
    let tone = match work {
        DigitalWork::Band(_) => return 0.0,
        DigitalWork::Packets(PacketWay::Hf300) => 1_700.0,
        DigitalWork::Packets(_) => return 0.0,
        // The tones that radios and programs have used for it for a long time.
        DigitalWork::Text(m) if m.family() == "RTTY" => 2_210.0,
        DigitalWork::Text(_) => 1_500.0,
    };
    match mode {
        Mode::Usb => tone,
        Mode::Lsb => -tone,
        _ => 0.0,
    }
}

/// Where the stations of a region send APRS.
fn aprs_frequency(home: Option<Location>) -> f64 {
    let Some(home) = home else {
        return 144.8e6;
    };
    let (north, east) = (home.latitude, home.longitude);
    match () {
        () if (-170.0..-30.0).contains(&east) && north > 12.0 => 144.39e6,
        () if (-90.0..-30.0).contains(&east) => 145.57e6,
        () if (112.0..155.0).contains(&east) && north < -10.0 => 145.175e6,
        () if east >= 160.0 && north < -30.0 => 144.575e6,
        () if (73.0..150.0).contains(&east) && north > 18.0 => 144.64e6,
        () => 144.8e6,
    }
}

/// Distance in km and direction in degrees.
fn way_to(home: Location, latitude: f64, longitude: f64) -> (f64, f64) {
    let there = Location {
        latitude,
        longitude,
        height: 0.0,
    };
    let (a, b) = (home.latitude.to_radians(), latitude.to_radians());
    let turn = (longitude - home.longitude).to_radians();
    let part = a.sin() * b.sin() + a.cos() * b.cos() * turn.cos();
    (
        6371.0 * part.clamp(-1.0, 1.0).acos(),
        bearing(&home, &there),
    )
}

fn seconds(heard: &HeardPacket) -> f64 {
    let since = heard.time.duration_since(std::time::UNIX_EPOCH);
    since.map_or(0.0, |t| t.as_secs_f64())
}

/// Who sent it, and what it says in a few words.
fn words(heard: &HeardPacket, home: Option<Location>) -> (String, String) {
    let packet = &heard.packet;
    let Some(report) = &heard.report else {
        let words = format!("to {}, {}: {}", packet.to, packet.kind(), packet.text());
        return (packet.from.to_string(), words);
    };
    let mut parts = Vec::new();
    match &report.kind {
        PacketKind::Object { name, is_gone } => {
            let state = if *is_gone { ", gone" } else { "" };
            parts.push(format!("{name}{state}"));
        }
        PacketKind::Message { to, .. } => parts.push(format!("To {to}")),
        PacketKind::Telemetry => parts.push("Telemetry".into()),
        PacketKind::Question => parts.push("Question".into()),
        _ => {}
    }
    parts.extend(report.symbol.and_then(symbol_name).map(String::from));
    if let Some(place) = report.place {
        parts.push(match home {
            Some(home) => {
                let (km, direction) = way_to(home, place.latitude, place.longitude);
                format!("{} {}", crate::units::exactly(km), compass(direction))
            }
            None => format!("{:.3}°, {:.3}°", place.latitude, place.longitude),
        });
    }
    let moving = report.speed.filter(|s| *s >= 1.0);
    parts.extend(moving.map(|s| format!("{s:.0} km/h")));
    parts.extend(report.altitude.map(|a| format!("{a:.0} m high")));
    if let Some(weather) = report.weather {
        parts.extend(weather.temperature.map(|t| format!("{t:.0} °C")));
        parts.extend(weather.humidity.map(|h| format!("{h:.0} %")));
        parts.extend(weather.pressure.map(|p| format!("{p:.0} hPa")));
        parts.extend(weather.wind.map(|w| format!("wind {w:.0} km/h")));
        let rain = weather.rain.filter(|r| *r > 0.0);
        parts.extend(rain.map(|r| format!("rain {r:.1} mm")));
    }
    if !report.text.is_empty() {
        parts.push(report.text.clone());
    }
    (report.from.clone(), parts.join(", "))
}

/// The end of a text that is drawn.
fn end_of(text: &str) -> &str {
    let mut from = text.len().saturating_sub(SHOWN);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    &text[from..]
}

/// A line of text without its line ends, only the last letters.
fn tail(text: &str, letters: usize) -> String {
    let all: Vec<char> = text.trim_end().chars().collect();
    let end = &all[all.len().saturating_sub(letters)..];
    let end = end.iter().map(|c| if c.is_control() { ' ' } else { *c });
    end.collect()
}

#[derive(Default)]
pub struct Desk {
    /// The signal that was clicked: its distance from the dial, for a receiver in a mode and one way to read.
    chosen: Option<(u64, Mode, DigitalWork, f64)>,
    /// The strip was made larger.
    pub large: bool,
    /// The picture with the number of columns there were, and one that is no longer needed.
    picture: RefCell<Option<(usize, Arc<RenderImage>)>>,
    old: RefCell<Vec<Arc<RenderImage>>>,
}

/// Dark points on a light ground, twice above each other, because the lines of a letter may begin anywhere.
fn painted(reading: &DigitalReading) -> Arc<RenderImage> {
    let columns = &reading.text.columns;
    let columns = &columns[columns.len().saturating_sub(COLUMNS)..];
    let (paper, ink) = (hue().panel, hue().text_strong);
    let part = |color: u32, shift: u32| (color >> shift & 255) as f32;
    let mut pixels = Vec::with_capacity(COLUMNS * 2 * DIGITAL_ROWS * 4);
    for row in (0..2 * DIGITAL_ROWS).rev() {
        for column in 0..COLUMNS {
            let empty = COLUMNS - columns.len();
            let black = column.checked_sub(empty).map_or(0, |c| {
                // The lowest point is sent first, and the next column goes on above it.
                match row / DIGITAL_ROWS {
                    0 => columns[c][row],
                    _ => columns.get(c + 1).map_or(0, |c| c[row % DIGITAL_ROWS]),
                }
            });
            let black = f32::from(black) / 255.0;
            // Blue first.
            for shift in [0, 8, 16] {
                let (a, b) = (part(paper, shift), part(ink, shift));
                pixels.push((a + (b - a) * black) as u8);
            }
            pixels.push(255);
        }
    }
    let size = (COLUMNS as u32, 2 * DIGITAL_ROWS as u32);
    let image = image::RgbaImage::from_raw(size.0, size.1, pixels).expect("same size");
    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
}

impl Station {
    pub fn digital_work(&self) -> DigitalWork {
        work(self.option(MODE), self.is_on(BAND))
    }

    /// The receiver of the Listen screen if it belongs to a radio that can read.
    fn digital_receiver(&self) -> Option<&Receiver> {
        let rx = self.receivers.get(self.selected_on(Screen::Receive))?;
        let is_live = matches!(self.radio(rx.device)?.source, Source::Live { .. });
        is_live.then_some(rx)
    }

    /// Distance of the signal from the dial.
    pub fn digital_offset(&self, rx: &Receiver) -> f64 {
        let work = self.digital_work();
        match self.digital.chosen {
            Some((id, mode, chosen, offset)) if (id, mode, chosen) == (rx.id, rx.mode, work) => {
                offset
            }
            _ => usual_offset(rx.mode, work),
        }
    }

    /// Lets the radio of the Listen screen read what is wanted. Runs with every tick.
    pub fn follow_digital(&mut self, cx: &mut App) {
        let wanted = self.digital_receiver().filter(|_| self.is_on(SWITCH));
        let wanted = wanted.and_then(|rx| {
            // The radio is tuned to the receiver that is heard, which may be another one.
            let heard = self.audible(rx.device)?.received();
            let plan = Digital {
                work: self.digital_work(),
                offset: rx.received() - heard + self.digital_offset(rx),
                is_reversed: self.is_on(REVERSED),
            };
            Some((rx.device, plan))
        });
        for radio in &self.radios {
            if let Source::Live { engine, .. } = &radio.source {
                let plan = wanted.filter(|(device, _)| *device == radio.device);
                engine.set_digital(plan.map(|p| p.1));
            }
        }
        for old in self.digital.old.take() {
            cx.drop_image(old, None);
        }
    }

    /// What was read, and what has to be added to its frequencies for the dial.
    fn digital_reading(&self) -> Option<(DigitalReading, f64)> {
        let rx = self.digital_receiver()?;
        match &self.radio(rx.device)?.source {
            Source::Live { engine, .. } => Some((engine.digital(), rx.frequency - rx.received())),
            Source::Sample { .. } => None,
        }
    }

    /// Whether a click in the spectrum of this radio chooses a signal to read.
    pub fn picks_digital(&self, device: usize) -> bool {
        self.is_on(SWITCH)
            && matches!(self.digital_work(), DigitalWork::Text(_))
            && self
                .digital_receiver()
                .is_some_and(|r| r.device == device && matches!(r.mode, Mode::Usb | Mode::Lsb))
            && self.receiver().map(|r| r.id) == self.digital_receiver().map(|r| r.id)
    }

    /// Reads the signal at this frequency from now on. Gives the frequency back to which the dial has to go for it, if it
    /// is not heard yet.
    pub fn pick_digital(&mut self, device: usize, hz: f64) -> Option<f64> {
        if !self.picks_digital(device) {
            return Some(hz);
        }
        let work = self.digital_work();
        let rx = self.digital_receiver()?;
        let (id, mode) = (rx.id, rx.mode);
        let (low, high) = rx.edges();
        let offset = hz - rx.frequency;
        let is_heard = (low..=high).contains(&offset);
        let (dial, offset) = match is_heard || self.is_on("Frequency lock") {
            true => (None, offset),
            false => {
                let offset = usual_offset(mode, work);
                (Some(hz - offset), offset)
            }
        };
        self.digital.chosen = Some((id, mode, work, offset));
        dial
    }

    /// The part of the band that is read, relative to the dial, to be drawn instead of what is heard.
    pub fn digital_edges(&self, rx: &Receiver) -> Option<(f64, f64)> {
        let is_read = self.digital_receiver().is_some_and(|r| r.id == rx.id);
        let DigitalWork::Text(mode) = self.digital_work() else {
            return None;
        };
        let is_beside = matches!(rx.mode, Mode::Usb | Mode::Lsb);
        (is_read && is_beside && self.is_on(SWITCH)).then(|| {
            let (middle, half) = (self.digital_offset(rx), mode.width() / 2.0);
            (middle - half, middle + half)
        })
    }

    /// Goes to a signal of the list and reads only this one.
    fn open_digital(&mut self, hz: f64) {
        if self.is_on(BAND) {
            self.toggle(BAND);
        }
        self.at(At::On(Screen::Receive), |s| {
            let Some(device) = s.digital_receiver().map(|r| r.device) else {
                return;
            };
            if let Some(dial) = s.pick_digital(device, hz) {
                s.tune_radio(device, dial);
            }
        });
    }

    pub fn clear_digital(&mut self) {
        if let Some(rx) = self.digital_receiver()
            && let Some(radio) = self.radio(rx.device)
            && let Source::Live { engine, .. } = &radio.source
        {
            engine.clear_digital();
        }
    }

    /// Tunes to the packets with positions, weather and messages.
    pub fn receive_aprs(&mut self) {
        self.show(Screen::Receive);
        self.set_option(MODE, APRS);
        if !self.is_on(SWITCH) {
            self.toggle(SWITCH);
        }
        self.jump_with(aprs_frequency(self.sky.home()), Mode::Nfm);
    }

    fn painted_digital(&self, reading: &DigitalReading) -> Arc<RenderImage> {
        let mut picture = self.digital.picture.borrow_mut();
        if let Some((total, image)) = &*picture
            && *total == reading.text.total
        {
            return image.clone();
        }
        let image = painted(reading);
        let old = picture.replace((reading.text.total, image.clone()));
        self.digital.old.borrow_mut().extend(old.map(|o| o.1));
        image
    }

    /// The strip with what is read. `chip` makes a button in the style of the screen, with its id and its label, which may
    /// be on.
    pub fn digital_strip(
        &self,
        chip: impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.is_on(SWITCH) {
            return None;
        }
        let rx = self.digital_receiver()?;
        let shown = self.shown_offset(rx);
        let (reading, beside) = self.digital_reading()?;
        let work = self.digital_work();
        let height = wide(21.0);
        let lines = if self.digital.large { LINES.1 } else { LINES.0 };
        let line = |text: String| {
            div()
                .flex_none()
                .h(px(height))
                .min_w_0()
                .truncate()
                .child(text)
        };
        let line_count = lines as usize;
        let (state, is_empty, body): (String, bool, AnyElement) = match work {
            DigitalWork::Text(mode) => {
                let text = &reading.text;
                let found = text.found.filter(|_| text.is_locked);
                let state = match found {
                    Some(hz) => format!("{} MHz", mhz(hz + beside + shown)),
                    None => "Waiting for a signal".into(),
                };
                if mode.is_picture() {
                    let image = self.painted_digital(&reading);
                    let picture = img(image)
                        .w_full()
                        .h(px(height * LINES.0))
                        .object_fit(ObjectFit::Fill);
                    (state, text.columns.is_empty(), picture.into_any_element())
                } else {
                    let is_empty = text.text.trim().is_empty();
                    let words = match is_empty {
                        true => dim("Text appears here. Click the signal in the waterfall."),
                        false => div().child(raw(end_of(&text.text))),
                    };
                    let words = words.flex_none().w_full();
                    (state, is_empty, words.into_any_element())
                }
            }
            DigitalWork::Band(_) => {
                let count = reading.stations.len();
                let state = match count {
                    0 => "Looking for signals".into(),
                    1 => "1 signal".into(),
                    n => format!("{n} signals"),
                };
                let rows = reading.stations.iter().map(|station| {
                    let hz = station.hz + beside;
                    let words = tail(&station.text, 120);
                    let is_long = words.chars().count() > LONG;
                    div()
                        .id(("signal", station.number))
                        .flex()
                        .flex_none()
                        .h(px(height))
                        .gap(px(tight(12.0)))
                        .cursor_pointer()
                        .when(station.quality < SURE, |d| {
                            d.text_color(rgb(hue().text_dim))
                        })
                        .child(div().flex_none().font_weight(BOLD).child(mhz(hz + shown)))
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                // The newest letters are always in sight.
                                .when(is_long, |d| d.justify_end())
                                .child(div().flex_none().whitespace_nowrap().child(raw(words))),
                        )
                        .on_click(Self::act(cx, move |s| s.open_digital(hz)))
                });
                let rows = div()
                    .id("signals of the band")
                    .flex()
                    .flex_col()
                    .size_full()
                    .overflow_y_scroll()
                    .children(rows);
                (state, count == 0, rows.into_any_element())
            }
            DigitalWork::Packets(_) => {
                let home = self.sky.home();
                let state = match reading.packets.len() {
                    0 => "Waiting for packets".into(),
                    1 => "1 packet".into(),
                    n => format!("{n} packets"),
                };
                let newest = reading.packets.iter().rev().take(line_count);
                let rows: Vec<_> = newest
                    .map(|heard| {
                        let (from, words) = words(heard, home);
                        let said = match &heard.report {
                            Some(report) => report.text.clone(),
                            None => heard.packet.text().to_string(),
                        };
                        let words = match words.strip_suffix(said.as_str()) {
                            Some(before) => format!("{before}{}", raw(&said)),
                            None => words,
                        };
                        div()
                            .flex()
                            .flex_none()
                            .h(px(height))
                            .gap(px(tight(12.0)))
                            .child(dim(clock_at(seconds(heard))).flex_none())
                            .child(div().flex_none().font_weight(BOLD).child(from))
                            .child(line(words).flex_1())
                    })
                    .collect();
                let rows = div().flex().flex_col().w_full().children(rows);
                (state, reading.packets.is_empty(), rows.into_any_element())
            }
        };
        let ends_below = matches!(work, DigitalWork::Text(_));
        let is_list = matches!(work, DigitalWork::Band(_));
        let body = div()
            .id("digital text")
            .flex()
            .flex_col()
            // The newest line is always in sight.
            .when(ends_below, |d| d.justify_end())
            .w_full()
            .min_w_0()
            .h(px(height * lines))
            .overflow_hidden()
            .text_size(px(normal()))
            .line_height(px(height))
            .text_color(rgb(hue().text_strong))
            .child(body)
            .when(!is_list, |d| {
                d.cursor_pointer()
                    .named("Large text")
                    .pressed(self.digital.large)
                    .on_click(Self::act(cx, |s| s.digital.large = !s.digital.large))
            });
        let mode = self.option_chip(MODE, &chip, cx);
        let switch = |key: &'static str, label: &'static str, cx: &mut Context<Self>| {
            chip(key, label, self.is_on(key)).on_click(Self::act(cx, move |s| s.toggle(key)))
        };
        let has_band = !matches!(work, DigitalWork::Packets(_))
            && !matches!(work, DigitalWork::Text(m) if m.is_picture());
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(tight(8.0)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().font_weight(BOLD).child("Digital"))
                    .children(self.info(SWITCH, cx)),
            )
            .children(self.caution_tag(PAGE, cx))
            .child(mode)
            .when(has_band, |d| {
                d.child(switch(BAND, "Whole band", cx)).child(switch(
                    REVERSED,
                    "Other sideband",
                    cx,
                ))
            })
            .child(dim(state).flex_1().whitespace_nowrap())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(tight(8.0)))
                    .when(rx.mode != Mode::Cw, |d| {
                        d.children(self.write_button(&chip, cx))
                    })
                    .when(!is_empty, |d| {
                        d.child(
                            chip("clear digital", "Clear", false)
                                .on_click(Self::act(cx, Self::clear_digital)),
                        )
                    })
                    .child(
                        chip("close digital", "Close", false)
                            .on_click(Self::act(cx, |s| s.toggle(SWITCH))),
                    ),
            );
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(tight(8.0)))
                .px(px(tight(14.0)))
                .py(px(tight(8.0)))
                .bg(rgb(hue().panel))
                .child(head)
                .child(body)
                .when(rx.mode != Mode::Cw, |d| {
                    d.children(self.write_rows(&chip, cx))
                }),
        )
    }

    /// For other programs.
    pub fn digital_command(&mut self, signal: Option<f64>, clear: bool) -> Result<Value, String> {
        self.digital_receiver()
            .ok_or("Digital modes are only read by a real radio with a receiver")?;
        if let Some(hz) = signal {
            self.open_digital(hz);
        }
        let (reading, beside) = self.digital_reading().ok_or("The radio is gone")?;
        let work = self.digital_work();
        if clear {
            self.clear_digital();
        }
        let rx = self.digital_receiver().ok_or("The receiver is gone")?;
        let mut state = json!({
            "on": self.is_on(SWITCH),
            "mode": self.option(MODE),
            "dial_hz": rx.frequency,
            "sending": self.outgoing_state(),
        });
        let more = match work {
            DigitalWork::Text(mode) => json!({
                "signal_hz": rx.frequency + self.digital_offset(rx),
                "found_hz": reading.text.found.map(|f| f + beside),
                "is_locked": reading.text.is_locked,
                "quality": (reading.text.quality * 100.0).round() / 100.0,
                "text": if mode.is_picture() { Value::Null } else { reading.text.text.into() },
                "picture": mode.is_picture().then(|| drawn(&reading.text.columns)),
            }),
            DigitalWork::Band(_) => {
                let signals = reading.stations.iter().map(
                    |s| json!({"signal_hz": s.hz + beside, "text": s.text, "quality": s.quality}),
                );
                json!({"signals": signals.collect::<Vec<_>>()})
            }
            DigitalWork::Packets(_) => {
                let home = self.sky.home();
                let packets = reading.packets.iter().rev().take(100);
                json!({"packets": packets.map(|p| told(p, home)).collect::<Vec<_>>()})
            }
        };
        if let (Some(state), Value::Object(more)) = (state.as_object_mut(), more) {
            state.extend(more);
        }
        Ok(state)
    }
}

/// A picture of text for programs that cannot see: one line for two rows of points.
fn drawn(columns: &[[u8; DIGITAL_ROWS]]) -> Vec<String> {
    let columns = &columns[columns.len().saturating_sub(200)..];
    let row = |row: usize| {
        let points = columns.iter().map(|c| c[row].max(c[row + 1]) > 128);
        points.map(|black| if black { '#' } else { ' ' }).collect()
    };
    (0..DIGITAL_ROWS).step_by(2).rev().map(row).collect()
}

fn told(heard: &HeardPacket, home: Option<Location>) -> Value {
    let (from, words) = words(heard, home);
    let place = heard.report.as_ref().and_then(|r| r.place);
    let time = seconds(heard);
    json!({
        "time_utc": format!("{} {}", date_at(time), clock_at(time)),
        "from": from,
        "in_words": words,
        "latitude": place.map(|p| p.latitude),
        "longitude": place.map(|p| p.longitude),
        "raw": heard.packet.line(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_in_the_list_can_be_read() {
        let all = modes();
        let different: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!((all.len(), different.len()), (73, 73));
        for label in all {
            match work(label, false) {
                DigitalWork::Text(mode) => assert_eq!(mode.label(), label),
                DigitalWork::Packets(_) => assert!(label.starts_with("Packet")),
                DigitalWork::Band(_) => panic!("{label}"),
            }
        }
        assert!(matches!(work("PSK31", true), DigitalWork::Band(_)));
        assert!(matches!(work("Feld Hell", true), DigitalWork::Text(_)));
        assert!(matches!(work(OPTIONS[0].1, false), DigitalWork::Text(_)));
    }

    #[test]
    fn a_signal_is_beside_the_dial_only_in_a_sideband() {
        let text = |label| work(label, false);
        assert_eq!(usual_offset(Mode::Usb, text("PSK31")), 1_500.0);
        assert_eq!(usual_offset(Mode::Lsb, text("RTTY 45")), -2_210.0);
        assert_eq!(usual_offset(Mode::Nfm, text(APRS)), 0.0);
        assert_eq!(usual_offset(Mode::Usb, text("Packet 300")), 1_700.0);
        assert_eq!(usual_offset(Mode::Usb, work("PSK31", true)), 0.0);
        assert_eq!(usual_offset(Mode::Cw, text("PSK31")), 0.0);
    }

    #[test]
    fn knows_where_aprs_is_sent() {
        let at = |latitude, longitude| {
            aprs_frequency(Some(Location {
                latitude,
                longitude,
                height: 0.0,
            }))
        };
        assert_eq!(aprs_frequency(None), 144.8e6);
        assert_eq!(at(50.0, 10.0), 144.8e6);
        assert_eq!(at(40.0, -100.0), 144.39e6);
        assert_eq!(at(-33.0, 151.0), 145.175e6);
    }

    #[test]
    fn long_texts_are_cut_between_two_letters() {
        assert_eq!(end_of("CQ"), "CQ");
        let long = "ü".repeat(SHOWN);
        assert!(end_of(&long).len() <= SHOWN && end_of(&long).starts_with('ü'));
        assert_eq!(tail("CQ de\nQ1ABC\n", 8), "de Q1ABC"[..].to_string());
    }

    #[test]
    fn says_what_a_packet_means() {
        use perfect_sdr_dsp::packet::Packet;
        let of = |text: &str| text.parse().unwrap();
        let heard = |content: &str| {
            let packet = Packet::broadcast(of("Q1ABC-9"), of("APRS"), vec![], content);
            HeardPacket {
                number: 0,
                time: std::time::UNIX_EPOCH + std::time::Duration::from_secs(3_600),
                frequency: 144.8e6,
                report: packet.report(),
                packet,
            }
        };
        let home = Location {
            latitude: 49.0,
            longitude: 10.0,
            height: 0.0,
        };
        let car = heard("!4930.00N/01000.00E>090/036 on the way");
        let (from, text) = words(&car, Some(home));
        assert_eq!(from, "Q1ABC-9");
        assert_eq!(text, "Car, 56 km N, 67 km/h, on the way");
        let (_, text) = words(&heard(":Q9XYZ    :hello"), None);
        assert_eq!(text, "To Q9XYZ, hello");
        let told = told(&car, None);
        assert_eq!(told["time_utc"], "1970-01-01 01:00:00");
        assert_eq!(told["latitude"], 49.5);
        let mut other = heard("x");
        (other.report, other.packet.control) = (None, 0x3f);
        assert!(words(&other, None).1.starts_with("to APRS, SABM"));
    }
}
