// SPDX-License-Identifier: MPL-2.0

//! The Radio Screen: a map with day and night, the radio with its frequencies, and the clocks, large enough to be read
//! from the other end of the room. It can come by itself when nobody uses the app.

use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use gpui::{AnyElement, ClickEvent, Context, Div, Pixels, Point, Window, div, px, rgb};

use perfect_sdr_propagation::around::Around;

use crate::draw::section;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::world;

/// After how many minutes without a hand on the app it comes, and fills the screen.
pub const AFTER: &str = "Radio Screen after";
pub const FULL_AFTER: &str = "Full screen after";
pub const MINUTES: [&str; 9] = [
    "Never", "1 min", "2 min", "5 min", "10 min", "15 min", "20 min", "30 min", "60 min",
];
pub const OPTIONS: [(&str, &str); 2] = [(AFTER, "Never"), (FULL_AFTER, "30 min")];

pub const HELP: &[(&str, &str)] = &[
    (
        "Radio Screen",
        "A map with day and night, the frequencies of your radio and the clocks, large enough to be read from far away. A double click fills the screen, Escape or Back leaves it.",
    ),
    (
        AFTER,
        "Shows the Radio Screen when nobody has touched the app for so long. It does not come while you send, type or have a window open. Any key or a click brings back what was there before.",
    ),
    (
        FULL_AFTER,
        "Fills the screen when the Radio Screen came by itself and has been there for so long. The next move of the mouse ends that.",
    ),
];

/// The buttons go away when the mouse has not moved for so long.
const BARE: Duration = Duration::from_secs(4);
/// More frequencies than this do not fit.
const MOST: usize = 4;

pub struct RadioScreen {
    pub open: bool,
    /// Since when, if it came by itself.
    since: Option<Instant>,
    /// Whether it has filled the screen, and has to end that.
    filled: bool,
    /// When somebody used the app last, and where the mouse was then.
    used: Instant,
    mouse: Point<Pixels>,
    /// For the window: fill the screen, or not.
    wants: Option<bool>,
}

impl Default for RadioScreen {
    fn default() -> Self {
        Self {
            open: false,
            since: None,
            filled: false,
            used: Instant::now(),
            mouse: Point::default(),
            wants: None,
        }
    }
}

fn minutes(text: &str) -> Option<Duration> {
    let number: u64 = text.strip_suffix(" min")?.parse().ok()?;
    Some(Duration::from_secs(number * 60))
}

impl RadioScreen {
    fn close(&mut self) {
        (self.open, self.since) = (false, None);
        if std::mem::take(&mut self.filled) {
            self.wants = Some(false);
        }
    }

    /// Goes on as if nobody had touched anything for so long.
    #[cfg(test)]
    pub fn wait(&mut self, time: Duration) {
        self.used -= time;
        self.since = self.since.map(|s| s - time);
    }

    #[cfg(test)]
    pub fn is_filled(&self) -> bool {
        self.filled
    }
}

impl Station {
    pub fn show_radio_screen(&mut self) {
        self.dialog = None;
        self.radio_screen.open = true;
        self.radio_screen.since = None;
    }

    pub fn close_radio_screen(&mut self) {
        self.radio_screen.close();
    }

    /// Somebody clicked or typed. Returns whether that was only to end what came by itself.
    pub fn use_radio_screen(&mut self) -> bool {
        let screen = &mut self.radio_screen;
        screen.used = Instant::now();
        let came = screen.open && screen.since.is_some();
        if came {
            screen.close();
        }
        came
    }

    /// Whether somebody is in the middle of something.
    fn is_occupied(&self) -> bool {
        self.dialog.is_some()
            || self.editing.is_some()
            || self.search.is_open()
            || self.welcome.is_open()
            || self.cards.open
            || self.is_on_air()
            || self.is_outgoing()
            || self.is_over()
            || self.is_ft8_sending()
    }

    /// Comes and goes with the mouse and the time.
    pub fn follow_radio_screen(&mut self, window: &mut Window) {
        let busy = self.is_occupied();
        let after = minutes(self.option(AFTER));
        let full = minutes(self.option(FULL_AFTER));
        let screen = &mut self.radio_screen;
        let mouse = window.mouse_position();
        if mouse != screen.mouse {
            (screen.mouse, screen.used) = (mouse, Instant::now());
            if std::mem::take(&mut screen.filled) {
                screen.wants = Some(false);
                screen.since = screen.since.map(|_| Instant::now());
            }
        }
        if busy {
            screen.used = Instant::now();
        } else if !screen.open && after.is_some_and(|t| screen.used.elapsed() >= t) {
            (screen.open, screen.since) = (true, Some(Instant::now()));
        }
        let waited = |s: Instant| full.is_some_and(|t| s.elapsed() >= t);
        if screen.open && !screen.filled && screen.since.is_some_and(waited) {
            screen.filled = !window.is_fullscreen();
            screen.wants = Some(true);
            // Only once, also where the window already fills the screen.
            screen.since = Some(Instant::now());
        }
        if let Some(wanted) = screen.wants.take()
            && window.is_fullscreen() != wanted
        {
            window.toggle_fullscreen();
        }
    }

    /// Names of the radios with their frequencies and modes: the receivers in use and the transceiver.
    pub fn air_lines(&self) -> Vec<(String, String, String)> {
        let mut lines: Vec<(String, String, String)> = Vec::new();
        let status = &self.transceiver.status;
        if let Some(hz) = status
            .frequency
            .filter(|_| self.is_on(crate::transceiver::SWITCH))
        {
            let mode = status
                .mode
                .as_ref()
                .map_or(String::new(), |m| m.name.clone());
            lines.push((self.transceiver_words(), mhz(hz), mode));
        }
        // The selected one first.
        let mut order: Vec<usize> = (0..self.receivers.len()).collect();
        order.sort_by_key(|i| *i != self.selected());
        for receiver in order.into_iter().map(|i| &self.receivers[i]) {
            let name = self
                .radio(receiver.device)
                .map_or(String::new(), Radio::name);
            let mode = receiver.mode.label().to_string();
            lines.push((name, mhz(self.on_air(receiver)), mode));
        }
        lines.truncate(MOST);
        lines
    }

    /// The hours here and in UTC, with the day below them.
    fn clocks(&self, large: f32) -> Div {
        let time = now();
        let utc = DateTime::<Utc>::from_timestamp(time as i64, 0).unwrap_or_default();
        let here = utc.with_timezone(&Local);
        let clock = |name: &'static str, hour: String, day: String| {
            column()
                .child(
                    dim(name)
                        .text_size(px(large * 0.36))
                        .line_height(px(large * 0.5)),
                )
                .child(
                    div()
                        .text_size(px(large))
                        .line_height(px(large * 1.15))
                        .font_weight(BOLD)
                        .text_color(rgb(hue().text_strong))
                        .child(hour),
                )
                .child(
                    dim(day)
                        .text_size(px(large * 0.36))
                        .line_height(px(large * 0.5)),
                )
        };
        row()
            .items_end()
            .gap(px(large * 0.7))
            .child(clock(
                "Local time",
                here.format("%H:%M:%S").to_string(),
                here.format("%Y-%m-%d").to_string(),
            ))
            .child(clock(
                "UTC",
                utc.format("%H:%M:%S").to_string(),
                utc.format("%Y-%m-%d").to_string(),
            ))
    }

    pub fn large_radio(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (wide, high) = self.window;
        let upright = high > wide;
        let large = (wide / if upright { 13.0 } else { 26.0 }).min(high / 14.0);
        let large = large.clamp(18.0, 72.0);
        let mut scene = self.scene_at(now());
        // The flat map would be a narrow strip on a phone.
        if let Some(home) = self.home_point().filter(|_| upright) {
            scene.face = world::Face::Around(Around::new(home));
        }
        let face = scene.face;
        let home = self.home_point();
        let map = section(face.whole(), false, move |b| {
            scene.ground(b);
            scene.sky(b);
            if let Some(home) = home {
                world::cross(b, face.at(home));
            }
        });
        let lines = self.air_lines().into_iter().enumerate().map(|(i, line)| {
            let (name, frequency, mode) = line;
            let size = if i == 0 { large } else { large * 0.62 };
            column()
                .child(
                    dim(name)
                        .text_size(px(large * 0.36))
                        .line_height(px(large * 0.5)),
                )
                .child(
                    row()
                        .items_baseline()
                        .gap(px(size * 0.35))
                        .whitespace_nowrap()
                        .child(
                            div()
                                .text_size(px(size))
                                .line_height(px(size * 1.2))
                                .font_weight(BOLD)
                                .text_color(rgb(hue().text_strong))
                                .child(format!("{frequency} MHz")),
                        )
                        .child(dim(mode).text_size(px(size * 0.5))),
                )
        });
        let lines: Vec<_> = lines.collect();
        let none = lines.is_empty().then(|| dim("No radio is connected"));
        let sun = self.solar_parts();
        let board = || {
            column()
                .px(px(large * 0.5))
                .py(px(large * 0.3))
                .rounded(px(12.0))
                .bg(clear(hue().panel, 0xd8))
        };
        let bare = self.radio_screen.used.elapsed() > BARE;
        let full = window.is_fullscreen();
        let deeds = (!bare).then(|| {
            row()
                .absolute()
                .occlude()
                .right(px(16.0))
                .top(px(14.0))
                .gap(px(8.0))
                .child(
                    crate::tablet::pill(
                        "radio screen full",
                        if full {
                            "Leave full screen"
                        } else {
                            "Full screen"
                        },
                        false,
                    )
                    .on_click(Self::act(cx, move |s| s.radio_screen.wants = Some(!full))),
                )
                .child(
                    crate::tablet::pill("radio screen back", "Back", false)
                        .on_click(Self::act(cx, Self::close_radio_screen)),
                )
        });
        div()
            .id("radio screen")
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(theme().sea))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.radio_screen.wants = Some(!full);
                    cx.notify();
                }
            }))
            .child(map)
            .child(
                board()
                    .absolute()
                    .left(px(16.0))
                    .top(px(14.0))
                    .gap(px(large * 0.15))
                    .children(lines)
                    .children(none),
            )
            .child(
                board()
                    .absolute()
                    .left(px(16.0))
                    .bottom(px(14.0))
                    .child(self.clocks(large)),
            )
            .children((!sun.is_empty() && wide > 700.0).then(|| {
                board()
                    .absolute()
                    .right(px(16.0))
                    .bottom(px(14.0))
                    .text_size(px(large * 0.4))
                    .line_height(px(large * 0.6))
                    .children(sun)
            }))
            .children(deeds)
            .into_any_element()
    }
}
