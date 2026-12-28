// SPDX-License-Identifier: MPL-2.0

//! The page of the radio as if one stood in front of it: what is turned, pulled and typed there, what a meter has shown
//! lately, and how everything is arranged. It is drawn in `tablet/rig/radio.rs`.
//!
//! A radio takes a moment to answer. Until then the page shows what was asked for, so that a digit or a slider follows
//! the hand and the next step begins where the last one ended.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Bounds, Keystroke, Pixels, Point, SharedString, point, px};
use perfect_sdr_rig::{Control, Kind};
use serde_json::Value;

use super::layout::{self, Deed, FINE, Item, Layout, Own, SPREADS, Style, named};
use super::macros::Macro;
use super::panel::Run;
use super::*;
use crate::records::FileWish;

/// The layouts that somebody has changed, see `layout.rs`.
pub const LAYOUTS: &str = "Transceiver layouts";
/// How the clock and the date are written.
pub const CLOCK: &str = "Transceiver clock";
pub const DATE: &str = "Transceiver date";
pub const CLOCKS: &[&str] = &["UTC and local time", "UTC", "Local time"];
pub const DATES: &[&str] = &["Year first", "Day first", "Month first", "No date"];
/// Text for the keyer of the radio.
pub const MORSE: &str = "Morse text for the radio";
pub const GROUP: &str = "Name of the group";
pub const SET: &str = "Name of the slider set";
pub const BUTTON: &str = "Text on the button";
pub const BUTTON_COMMAND: &str = "Command of the button";
/// Fields that begin empty after a start.
pub const TYPED: [&str; 5] = [MORSE, GROUP, SET, BUTTON, BUTTON_COMMAND];
/// Stands for the list that is open on the page.
pub const LIST: &str = "transceiver list";

/// The names of the two frequencies. A radio with more calls them as its file does.
pub const MAIN: &str = "a";
pub const SECOND: &str = "b";

/// What was asked for is shown at least this long, and at most so long if the radio does not say anything.
const ANSWER: Duration = Duration::from_millis(700);
const PATIENCE: Duration = Duration::from_secs(3);
/// A digit that is held goes on after this time, and then this often.
const HELD: Duration = Duration::from_millis(450);
const AGAIN: Duration = Duration::from_millis(90);
/// The mark of a meter stays this long at the highest value.
const PEAK: Duration = Duration::from_millis(1500);
/// Lowest frequency any radio has.
const LOWEST: f64 = 10e3;

/// A band with a button and a tuning bar.
#[derive(Clone, PartialEq, Debug)]
pub struct Band {
    pub name: SharedString,
    pub from: f64,
    pub to: f64,
    /// Where its button goes to.
    pub start: f64,
    pub mode: Mode,
}

/// The bands with a button and a tuning bar: those of the amateurs in IARU region 1.
pub fn rig_bands() -> Vec<Band> {
    const ALL: [(&str, f64, f64, f64, Mode); 14] = [
        ("160 m", 1810.0, 2000.0, 1850.0, Mode::Lsb),
        ("80 m", 3500.0, 3800.0, 3700.0, Mode::Lsb),
        ("60 m", 5351.5, 5366.5, 5354.0, Mode::Usb),
        ("40 m", 7000.0, 7200.0, 7100.0, Mode::Lsb),
        ("30 m", 10100.0, 10150.0, 10120.0, Mode::Cw),
        ("20 m", 14000.0, 14350.0, 14200.0, Mode::Usb),
        ("17 m", 18068.0, 18168.0, 18130.0, Mode::Usb),
        ("15 m", 21000.0, 21450.0, 21300.0, Mode::Usb),
        ("12 m", 24890.0, 24990.0, 24950.0, Mode::Usb),
        ("10 m", 28000.0, 29700.0, 28500.0, Mode::Usb),
        ("6 m", 50000.0, 52000.0, 50150.0, Mode::Usb),
        ("4 m", 70000.0, 70500.0, 70200.0, Mode::Usb),
        ("2 m", 144000.0, 146000.0, 144300.0, Mode::Usb),
        ("70 cm", 430000.0, 440000.0, 432200.0, Mode::Usb),
    ];
    let band = |(name, from, to, start, mode): (&'static str, f64, f64, f64, Mode)| Band {
        name: name.into(),
        from: from * 1e3,
        to: to * 1e3,
        start: start * 1e3,
        mode,
    };
    ALL.map(band).into()
}

/// What the mouse or a finger holds.
enum Held {
    /// A digit, which goes on changing.
    Digit {
        name: String,
        by: f64,
        next: Instant,
    },
    Slider(String),
    /// A fine tuning bar, from this place and frequency. A click that does not move tunes to where it is.
    Fine {
        bar: usize,
        from: Pixels,
        hz: f64,
        moved: bool,
    },
    /// The bar of a band, from and to in Hz.
    Band {
        key: String,
        from: f64,
        to: f64,
    },
}

/// What the list that is open chooses.
#[derive(Clone, PartialEq, Debug)]
pub enum List {
    Mode,
    Control(String),
    Fine(usize),
    /// To which group something moves.
    Group(usize, usize),
    /// What a new button does.
    Deed,
}

/// The highest value a meter has shown lately.
struct Peak {
    value: f64,
    since: Instant,
}

/// A button that is being made or changed.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Draft {
    /// Where it is already.
    pub place: Option<(usize, usize)>,
    pub style: Style,
    pub deed: Option<Deed>,
}

type Kept = (String, std::sync::Arc<rig::Portrait>, Rc<Layout>);

#[derive(Default)]
pub struct Face {
    /// Tuning changes the second frequency.
    pub alt: bool,
    /// The digit that the arrow keys change, counted from the last one.
    pub digit: usize,
    /// A frequency that is being typed, in MHz.
    pub typed: String,
    /// The keys for a frequency are shown.
    pub keys: bool,
    /// The layout is being changed.
    pub editing: bool,
    pub draft: Option<Draft>,
    pub list: Option<List>,
    /// What was asked for and when.
    asked: HashMap<String, (f64, Instant)>,
    peaks: HashMap<String, Peak>,
    held: Option<Held>,
    /// Where sliders, bars and buttons with a list are.
    pub places: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    kept: RefCell<Option<Kept>>,
}

/// A typed frequency in Hz. MHz are meant; whole numbers that are too large for that are kHz.
fn typed_hz(text: &str) -> Option<f64> {
    let value: f64 = text.parse().ok()?;
    let khz = !text.contains('.') && value >= 1000.0 && !(10_000.0..=10_500.0).contains(&value);
    let hz = value * if khz { 1e3 } else { 1e6 };
    (LOWEST..=1e12).contains(&hz).then_some(hz.round())
}

/// A round step for a bar this wide, about a five hundredth of it.
fn fine_step(width: f64) -> f64 {
    let wanted = (width / 500.0).max(1.0);
    let power = 10f64.powf(wanted.log10().floor());
    let first = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .find(|f| f * power >= wanted * 0.999);
    first.unwrap_or(10.0) * power
}

fn rounded(hz: f64, step: f64) -> f64 {
    (hz / step).round() * step
}

impl Station {
    /// Whether the radio answers, so that there is something to show.
    pub fn rig_is_there(&self) -> bool {
        self.is_on(SWITCH) && self.transceiver.status.connection == Connection::Connected
    }

    /// Runs all the time.
    pub fn follow_face(&mut self) {
        if !self.rig_is_there() {
            let face = &mut self.face;
            (face.held, face.alt) = (None, false);
            face.asked.clear();
            face.peaks.clear();
            face.typed.clear();
            return;
        }
        if self.screen != Screen::Rig {
            self.face.typed.clear();
        }
        let (status, face) = (&self.transceiver.status, &mut self.face);
        let settled = status.settled;
        face.asked
            .retain(|_, (_, at)| at.elapsed() < ANSWER || !settled && at.elapsed() < PATIENCE);
        for control in &status.portrait.controls {
            if !matches!(control.kind, Kind::Meter { .. }) {
                continue;
            }
            let Some(value) = status.values.get(&control.name).copied() else {
                face.peaks.remove(&control.name);
                continue;
            };
            let fresh = |p: &Peak| p.value > value && p.since.elapsed() < PEAK;
            if !face.peaks.get(&control.name).is_some_and(fresh) {
                let since = Instant::now();
                face.peaks
                    .insert(control.name.clone(), Peak { value, since });
            }
        }
        if let Some(Held::Digit { name, by, next }) = &mut face.held
            && Instant::now() >= *next
        {
            *next = Instant::now() + AGAIN;
            let (name, by) = (name.clone(), *by);
            self.turn_rig(&name, by);
        }
    }

    /// The highest value a meter has shown in the last moment.
    pub fn rig_peak(&self, name: &str) -> Option<f64> {
        self.face.peaks.get(name).map(|p| p.value)
    }

    /// What a control is set to, or will be in a moment.
    pub fn rig_value(&self, name: &str) -> Option<f64> {
        let asked = self.face.asked.get(name).map(|a| a.0);
        let status = &self.transceiver.status;
        asked.or_else(|| match name {
            MAIN => status.frequency,
            _ => status.values.get(name).copied(),
        })
    }

    pub fn rig_control(&self, name: &str) -> Option<&Control> {
        let all = &self.transceiver.status.portrait.controls;
        all.iter().find(|c| c.name == name)
    }

    /// Changes a control by hand. If that is not possible the person is told.
    pub fn change_rig(&mut self, name: &str, value: f64) {
        let done = self.set_transceiver_control(name, value);
        let lasting = self
            .rig_control(name)
            .is_some_and(|c| c.kind != Kind::Action);
        if done.is_ok() && lasting {
            self.face.asked.insert(name.into(), (value, Instant::now()));
        }
        self.or_say(done);
    }

    // Frequencies

    /// The frequencies of the radio that can be changed, the main one first.
    pub fn rig_dials(&self) -> Vec<(String, String)> {
        let controls = self.transceiver.status.portrait.controls.iter();
        let others = controls.filter(|c| c.kind == Kind::Frequency && c.settable && c.name != MAIN);
        let main = self
            .transceiver
            .status
            .frequency
            .map(|_| (MAIN.into(), "Main frequency".into()));
        main.into_iter()
            .chain(others.map(|c| (c.name.clone(), c.label.clone())))
            .collect()
    }

    /// The frequency that the keys and the bars change.
    pub fn rig_tuned(&self) -> &'static str {
        match self.face.alt && self.rig_control(SECOND).is_some() {
            true => SECOND,
            false => MAIN,
        }
    }

    pub fn tune_rig(&mut self, name: &str, hz: f64) {
        let hz = hz.round().max(LOWEST);
        self.face.typed.clear();
        if name != MAIN {
            return self.change_rig(name, hz);
        }
        let done = self.set_transceiver(Some(hz), None);
        if done.is_ok() {
            self.face.asked.insert(name.into(), (hz, Instant::now()));
        }
        self.or_say(done);
    }

    pub fn turn_rig(&mut self, name: &str, by: f64) {
        if let Some(hz) = self.rig_value(name) {
            self.tune_rig(name, hz + by);
        }
    }

    /// The mouse was pressed on a digit. It goes on until it is let go.
    pub fn press_digit(&mut self, name: &str, by: f64) {
        self.face.alt = name == SECOND;
        self.face.digit = by.abs().log10().round() as usize;
        self.turn_rig(name, by);
        if !touch() {
            let (name, next) = (name.into(), Instant::now() + HELD);
            self.face.held = Some(Held::Digit { name, by, next });
            self.hold_rig();
        }
    }

    pub fn toggle_alt(&mut self) {
        if self.rig_control(SECOND).is_none() {
            return self.say("This radio has no second frequency");
        }
        self.face.alt = !self.face.alt;
        self.face.typed.clear();
    }

    pub fn type_rig(&mut self, typed: char) {
        let text = &mut self.face.typed;
        match typed {
            '0'..='9' if text.len() < 12 => text.push(typed),
            '.' | ',' if !text.is_empty() && !text.contains('.') => text.push('.'),
            _ => {}
        }
    }

    pub fn take_typed(&mut self) {
        let text = std::mem::take(&mut self.face.typed);
        if text.is_empty() {
            return;
        }
        match typed_hz(&text) {
            Some(hz) => {
                self.tune_rig(self.rig_tuned(), hz);
                self.face.keys = false;
            }
            None => self.say(format!("{text} MHz is not possible")),
        }
    }

    /// A key on the page of the radio. Returns whether it was for the frequency.
    pub fn rig_key(&mut self, key: &Keystroke) -> bool {
        let here = self.screen == Screen::Rig && self.option(PAGE) == PAGES[0];
        if !here || !self.rig_is_there() || self.opened().is_some() {
            return false;
        }
        let name = self.rig_tuned();
        let Some(hz) = self.rig_value(name) else {
            return false;
        };
        let digits = format!("{hz:09.0}").len();
        let worth = 10f64.powi(self.face.digit as i32);
        match key.key.as_str() {
            "up" => self.turn_rig(name, worth),
            "down" => self.turn_rig(name, -worth),
            "left" => self.face.digit = (self.face.digit + 1).min(digits - 1),
            "right" => self.face.digit = self.face.digit.saturating_sub(1),
            "enter" if !self.face.typed.is_empty() => self.take_typed(),
            "backspace" => _ = self.face.typed.pop(),
            _ => match key.key_char.as_deref().or(Some(&key.key)) {
                Some("+") => self.turn_rig(name, worth),
                Some("-" | "\u{2212}") => self.turn_rig(name, -worth),
                Some(c) if c.len() == 1 && "0123456789.,".contains(c) => {
                    c.chars().for_each(|c| self.type_rig(c))
                }
                _ => return false,
            },
        }
        true
    }

    pub fn go_to_band(&mut self, band: &Band) {
        if self.rig_tuned() != MAIN {
            return self.tune_rig(SECOND, band.start);
        }
        let done = self.set_transceiver(Some(band.start), Some(band.mode));
        if done.is_ok() {
            self.face
                .asked
                .insert(MAIN.into(), (band.start, Instant::now()));
        }
        self.face.typed.clear();
        self.or_say(done);
    }

    // What is pulled

    pub fn grab_slider(&mut self, name: &str, position: Point<Pixels>) {
        self.face.held = Some(Held::Slider(name.into()));
        self.hold_rig();
        self.drag_rig(position);
    }

    pub fn grab_fine(&mut self, bar: usize, position: Point<Pixels>) {
        if let Some(hz) = self.rig_value(self.rig_tuned()) {
            self.face.held = Some(Held::Fine {
                bar,
                from: position.x,
                hz,
                moved: false,
            });
            self.hold_rig();
        }
    }

    pub fn grab_rig_band(&mut self, key: &str, from: f64, to: f64, position: Point<Pixels>) {
        let key = key.into();
        self.face.held = Some(Held::Band { key, from, to });
        self.hold_rig();
        self.drag_rig(position);
    }

    /// Where a place is on something that was drawn, from 0 to 1. It can be beside it.
    fn part_of(&self, key: &str, x: Pixels) -> Option<f64> {
        let place = self.face.places.borrow().get(key).copied()?;
        let width = f32::from(place.size.width);
        (width > 0.0).then(|| f64::from(f32::from(x - place.origin.x) / width))
    }

    /// What is held follows the mouse or the finger.
    pub fn drag_rig(&mut self, position: Point<Pixels>) {
        match &self.face.held {
            Some(Held::Slider(name)) => {
                let name = name.clone();
                if let Some(part) = self.part_of(&format!("slider {name}"), position.x) {
                    self.slide_rig(&name, part);
                }
            }
            Some(Held::Band { key, from, to }) => {
                let (from, to) = (*from, *to);
                if let Some(part) = self.part_of(key, position.x) {
                    let hz = from + (to - from) * part.clamp(0.0, 1.0);
                    self.tune_if_new(rounded(hz, fine_step(to - from)));
                }
            }
            Some(Held::Fine {
                bar,
                from,
                hz,
                moved,
            }) => {
                let (bar, from, hz) = (*bar, *from, *hz);
                let far = (position.x - from).abs() >= px(3.0);
                if !*moved && !far {
                    return;
                }
                if let Some(Held::Fine { moved, .. }) = &mut self.face.held {
                    *moved = true;
                }
                let place = self
                    .face
                    .places
                    .borrow()
                    .get(&format!("fine {bar}"))
                    .copied();
                let Some(width) = place.map(|p| f32::from(p.size.width)).filter(|w| *w > 0.0)
                else {
                    return;
                };
                let whole = self.fine_width(bar);
                // The scale goes along with the hand, so the frequency goes the other way.
                let by = f64::from(f32::from(from - position.x) / width) * whole;
                self.tune_if_new(rounded(hz + by, fine_step(whole)));
            }
            Some(Held::Digit { .. }) | None => {}
        }
    }

    fn tune_if_new(&mut self, hz: f64) {
        let name = self.rig_tuned();
        if self.rig_value(name) != Some(hz) {
            self.tune_rig(name, hz);
        }
    }

    pub fn let_rig_go(&mut self) {
        if let Some(Held::Fine {
            bar,
            from,
            hz,
            moved: false,
        }) = self.face.held.take()
            && let Some(part) = self.part_of(&format!("fine {bar}"), from)
        {
            let whole = self.fine_width(bar);
            self.tune_if_new(rounded(hz + (part - 0.5) * whole, fine_step(whole)));
        }
    }

    pub fn fine_width(&self, bar: usize) -> f64 {
        let place = self.rig_layout().fine.get(bar).copied().unwrap_or(0);
        FINE.get(place).copied().unwrap_or(FINE[0])
    }

    /// One step of the arrow keys on a fine tuning bar.
    pub fn fine_step(&self, bar: usize) -> f64 {
        fine_step(self.fine_width(bar)) * 5.0
    }

    /// Sets a level to this part of its way.
    pub fn slide_rig(&mut self, name: &str, part: f64) {
        let Some(Kind::Level {
            low, high, step, ..
        }) = self.rig_control(name).map(|c| c.kind.clone())
        else {
            return;
        };
        let steps = ((high - low) * part.clamp(0.0, 1.0) / step).round();
        let value = (low + steps * step).clamp(low, high);
        if self.rig_value(name) != Some(value) {
            self.change_rig(name, value);
        }
    }

    /// Moves a level by one step, with 10 by a twentieth of its way, with 100 to its end.
    pub fn step_rig(&mut self, name: &str, percent: f64) {
        let Some(kind) = self.rig_control(name).map(|c| c.kind.clone()) else {
            return;
        };
        let Kind::Level {
            low, high, step, ..
        } = kind
        else {
            return;
        };
        let up = percent > 0.0;
        let now = self.rig_value(name).unwrap_or(low);
        let to = match percent.abs() {
            p if p >= 100.0 => {
                if up {
                    high
                } else {
                    low
                }
            }
            p if p >= 10.0 => super::panel::further(&kind, now, up),
            _ => (now + if up { step } else { -step }).clamp(low, high),
        };
        self.change_rig(name, to);
    }

    // Lists

    pub fn open_rig_list(&mut self, list: List, key: &str) {
        let place = self.face.places.borrow().get(key).copied();
        self.face.list = Some(list);
        self.popup = place.map(|p| Popup {
            name: LIST,
            position: point(p.left(), p.bottom() + px(4.0)),
        });
    }

    /// The entries of the list that is open: name, whether it is chosen, and what it does.
    pub fn rig_list(&self) -> Vec<(SharedString, bool, Run)> {
        let entry = |label: SharedString, on: bool, run: Run| (label, on, run);
        match self.face.list.clone() {
            None => Vec::new(),
            Some(List::Mode) => {
                let now = self.rig_mode();
                let modes = self.transceiver.status.portrait.modes.iter();
                modes
                    .map(|mode| {
                        let name = mode.clone();
                        let run: Run = Box::new(move |s| s.choose_rig_mode(&name));
                        entry(mode.clone().into(), now.as_ref() == Some(mode), run)
                    })
                    .collect()
            }
            Some(List::Control(name)) => {
                let now = self.rig_value(&name);
                let Some(Kind::Choice(all)) = self.rig_control(&name).map(|c| &c.kind) else {
                    return Vec::new();
                };
                let entries = all.iter().enumerate();
                entries
                    .map(|(i, choice)| {
                        let (name, value) = (name.clone(), i as f64);
                        let run: Run = Box::new(move |s| s.change_rig(&name, value));
                        entry(choice.clone().into(), now == Some(value), run)
                    })
                    .collect()
            }
            Some(List::Fine(bar)) => {
                let now = self.fine_width(bar);
                let widths = FINE.iter().enumerate();
                widths
                    .map(|(i, width)| {
                        let run: Run =
                            Box::new(move |s| s.change_layout(|l| l.fine[bar.min(1)] = i));
                        entry(khz(*width), *width == now, run)
                    })
                    .collect()
            }
            Some(List::Group(group, item)) => {
                let groups = self.rig_layout();
                let groups = groups.groups.iter().enumerate();
                groups
                    .map(|(to, g)| {
                        let run: Run =
                            Box::new(move |s| s.change_layout(|l| l.move_to(group, item, to)));
                        entry(label_of(&g.name), to == group, run)
                    })
                    .collect()
            }
            Some(List::Deed) => {
                let chosen = self.face.draft.as_ref().and_then(|d| d.deed.clone());
                self.rig_deeds()
                    .into_iter()
                    .map(|(label, deed)| {
                        let on = chosen.as_ref() == Some(&deed);
                        let run: Run = Box::new(move |s| s.choose_deed(deed.clone()));
                        entry(label.into(), on, run)
                    })
                    .collect()
            }
        }
    }

    pub fn rig_mode(&self) -> Option<String> {
        let mode = self.transceiver.status.mode.as_ref();
        mode.map(|m| m.name.clone())
    }

    pub fn choose_rig_mode(&mut self, name: &str) {
        let done = self.set_transceiver_mode(name);
        self.or_say(done);
    }

    // What is sent

    pub fn send_rig_morse(&mut self) {
        let text = self.text(MORSE).trim().to_string();
        if text.is_empty() {
            return self.say("Type what is to be sent first");
        }
        let done = self.send_morse_over(&text);
        if done.is_ok() {
            self.texts.insert(MORSE, String::new());
        }
        self.or_say(done);
    }

    /// A made-up radio, for whoever has none here.
    pub fn try_made_up_radio(&mut self) {
        if self.option(setup::MODEL) == setup::NO_MODEL {
            self.set_option(setup::MODEL, "Icom IC-7300");
        }
        self.set_option(WAY, setup::PRETEND);
        if !self.is_on(SWITCH) {
            self.toggle(SWITCH);
        }
    }

    // The layout

    /// Under which name the layout of this radio is kept.
    fn layout_name(&self) -> String {
        let name = self.transceiver.status.name.clone().unwrap_or_default();
        name.trim_end_matches(" (made up)").to_string()
    }

    pub fn rig_layout(&self) -> Rc<Layout> {
        let portrait = &self.transceiver.status.portrait;
        let text = self.text(LAYOUTS);
        let same = |k: &Kept| k.0 == text && std::sync::Arc::ptr_eq(&k.1, portrait);
        if let Some(kept) = self.face.kept.borrow().as_ref().filter(|k| same(k)) {
            return kept.2.clone();
        }
        let own = layout::read_all(text).remove(&self.layout_name());
        let mut layout = own.unwrap_or_else(|| Layout::usual(&portrait.controls));
        layout.complete(&portrait.controls);
        let layout = Rc::new(layout);
        *self.face.kept.borrow_mut() = Some((text.into(), portrait.clone(), layout.clone()));
        layout
    }

    fn keep_layout(&mut self, layout: Option<Layout>) {
        let mut all = layout::read_all(self.text(LAYOUTS));
        let name = self.layout_name();
        match layout {
            Some(layout) => _ = all.insert(name, layout),
            None => _ = all.remove(&name),
        }
        let text = if all.is_empty() {
            String::new()
        } else {
            layout::write_all(&all)
        };
        self.texts.insert(LAYOUTS, text);
        self.unsaved = true;
    }

    pub fn change_layout<T>(&mut self, change: impl FnOnce(&mut Layout) -> T) -> T {
        let mut layout = (*self.rig_layout()).clone();
        let done = change(&mut layout);
        self.keep_layout(Some(layout));
        done
    }

    pub fn reset_layout(&mut self) {
        self.keep_layout(None);
        self.face.draft = None;
    }

    pub fn edit_layout(&mut self, on: bool) {
        self.face.editing = on;
        self.face.draft = None;
    }

    pub fn show_rig_part(&mut self, name: &str, shown: bool) {
        self.change_layout(|l| l.hide(name, !shown));
    }

    /// Reads a layout that a file or another program has.
    pub fn use_layout_text(&mut self, text: &str) -> Result<(), String> {
        self.connected_transceiver_at_all()?;
        let value: Value = serde_json::from_str(text).map_err(|_| "This is no layout")?;
        self.keep_layout(Some(Layout::read(&value)?));
        self.face.draft = None;
        Ok(())
    }

    pub fn layout_state(&self) -> Result<Value, String> {
        self.connected_transceiver_at_all()?;
        Ok(json!({"model": self.layout_name(), "layout": self.rig_layout().json()}))
    }

    pub fn layout_file_name(&self) -> String {
        let name = crate::files::clean(&self.layout_name());
        format!("{name} layout.json")
    }

    pub fn save_layout_file(&self, path: &Path) -> Result<String, String> {
        let text = serde_json::to_string_pretty(&self.rig_layout().json());
        let text = text.map_err(|e| e.to_string())?;
        std::fs::write(path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
        Ok("The layout is saved".into())
    }

    pub fn load_layout_file(&mut self, path: &Path) -> Result<String, String> {
        let about = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if about.len() > 1 << 20 {
            return Err("This is no layout".into());
        }
        let text = std::fs::read_to_string(path);
        let text = text.map_err(|e| format!("{}: {e}", path.display()))?;
        self.use_layout_text(&text)?;
        Ok("The layout is loaded".into())
    }

    /// Asks for the file of a layout.
    #[cfg(not(target_os = "ios"))]
    pub fn choose_layout_file(&mut self, save: bool, folder: PathBuf, cx: &mut Context<Self>) {
        if !self.rig_is_there() {
            return self.say("The transceiver is not connected");
        }
        if save {
            // The window of the desktop starts in a folder that exists.
            let _ = std::fs::create_dir_all(&folder);
            let name = self.layout_file_name();
            let path = cx.prompt_for_new_path(&folder, Some(&name));
            cx.spawn(async move |this, cx| {
                let chosen = path.await;
                let _ = this.update(cx, |this, cx| {
                    let path = match chosen {
                        Ok(Ok(Some(path))) => path,
                        // Without such a window it goes into the folder of the app.
                        Ok(Err(_)) => folder.join(name),
                        _ => return,
                    };
                    let result = this.save_layout_file(&path);
                    this.tell(result);
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::words::t("Load")),
        });
        cx.spawn(async move |this, cx| {
            let chosen = paths.await;
            let _ = this.update(cx, |this, cx| {
                match chosen {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            let result = this.load_layout_file(path);
                            this.tell(result);
                        }
                    }
                    Ok(Err(e)) => this.say(format!("No window to choose a file: {e}")),
                    _ => return,
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Own buttons

    /// Everything a button can stand for, with its name.
    fn rig_deeds(&self) -> Vec<(String, Deed)> {
        let portrait = &self.transceiver.status.portrait;
        let modes = portrait.modes.iter();
        let mut all: Vec<_> = modes
            .map(|m| (format!("Mode: {m}"), Deed::Mode(m.clone())))
            .collect();
        for (_, Macro { name, .. }) in self.macros_here() {
            all.push((format!("Macro: {name}"), Deed::Macro(name)));
        }
        for control in &portrait.controls {
            if let Kind::Choice(choices) = &control.kind
                && control.settable
            {
                let choices = choices.iter().enumerate();
                all.extend(choices.map(|(i, choice)| {
                    let deed = Deed::Set(control.name.clone(), i as f64);
                    (format!("{}: {choice}", control.label), deed)
                }));
            }
        }
        if portrait.raw {
            all.push(("A command that I type".into(), Deed::Command(String::new())));
        }
        all
    }

    fn choose_deed(&mut self, deed: Deed) {
        let text = match &deed {
            Deed::Mode(name) | Deed::Macro(name) => name.clone(),
            Deed::Set(name, value) => match self.rig_control(name).map(|c| (&c.kind, &c.label)) {
                Some((Kind::Choice(all), label)) => {
                    let choice = all.get(*value as usize).cloned().unwrap_or_default();
                    // "Off" alone says nothing.
                    match choice.len() {
                        0..=3 => format!("{label} {choice}"),
                        _ => choice,
                    }
                }
                _ => name.clone(),
            },
            Deed::Command(_) => String::new(),
        };
        self.texts.insert(BUTTON, text);
        self.face.draft.get_or_insert_default().deed = Some(deed);
    }

    pub fn begin_button(&mut self, place: Option<(usize, usize)>) {
        let own = place.and_then(|(group, item)| {
            let layout = self.rig_layout();
            match layout.groups.get(group)?.items.get(item)? {
                Item::Own(own) => Some(own.clone()),
                Item::Control(_) => None,
            }
        });
        let command = match own.as_ref().map(|o| &o.deed) {
            Some(Deed::Command(command)) => command.clone(),
            _ => String::new(),
        };
        let text = own.as_ref().map(|o| o.text.clone()).unwrap_or_default();
        self.texts.insert(BUTTON, text);
        self.texts.insert(BUTTON_COMMAND, command);
        self.face.draft = Some(Draft {
            place,
            style: own.as_ref().map(|o| o.style).unwrap_or_default(),
            deed: own.map(|o| o.deed),
        });
    }

    /// Puts the button that was made onto the page.
    pub fn finish_button(&mut self) -> Result<(), String> {
        let draft = self.face.draft.clone().unwrap_or_default();
        let mut deed = draft.deed.ok_or("Choose what the button does first")?;
        if let Deed::Command(command) = &mut deed {
            *command = self.text(BUTTON_COMMAND).trim().to_string();
            if command.is_empty() {
                return Err("Type the command first".into());
            }
        }
        let own = Own {
            text: named(self.text(BUTTON))?,
            style: draft.style,
            deed,
        };
        self.change_layout(|l| {
            if let Some((group, item)) = draft.place {
                if let Some(there) = l.groups.get_mut(group).and_then(|g| g.items.get_mut(item)) {
                    *there = Item::Own(own);
                }
                return;
            }
            const MINE: &str = "My buttons";
            if !l.groups.iter().any(|g| g.name == MINE) {
                let (name, items) = (MINE.into(), Vec::new());
                l.groups.insert(0, layout::Group { name, items });
            }
            if let Some(mine) = l.groups.iter_mut().find(|g| g.name == MINE) {
                mine.items.push(Item::Own(own));
            }
        });
        self.face.draft = None;
        Ok(())
    }

    pub fn run_own(&mut self, deed: &Deed) {
        let done = match deed {
            Deed::Mode(name) => self.set_transceiver_mode(name),
            Deed::Set(name, value) => return self.change_rig(name, *value),
            Deed::Macro(name) => self.run_macro(name),
            Deed::Command(command) => self.command_transceiver(command),
        };
        self.or_say(done);
    }

    /// Whether the radio is already as this button makes it.
    pub fn is_own_on(&self, deed: &Deed) -> bool {
        match deed {
            Deed::Mode(name) => self.rig_mode().as_ref() == Some(name),
            Deed::Set(name, value) => self.rig_value(name) == Some(*value),
            Deed::Macro(_) | Deed::Command(_) => false,
        }
    }

    /// What Ctrl+K finds of this page beside the controls themselves.
    pub(super) fn face_functions(&self) -> Vec<(String, Run)> {
        let mut all: Vec<(String, Run)> = vec![
            (
                "Transceiver: Tune the second frequency (ALT)".into(),
                Box::new(Self::toggle_alt),
            ),
            (
                "Transceiver: Change the layout".into(),
                Box::new(|s| {
                    s.open_transceiver();
                    s.edit_layout(true);
                }),
            ),
            (
                "Transceiver: Layout as at the beginning".into(),
                Box::new(Self::reset_layout),
            ),
            (
                "Transceiver: Save the layout as a file".into(),
                Box::new(|s| s.file_wish = Some(FileWish::SaveRadioLayout)),
            ),
            (
                "Transceiver: Load a layout from a file".into(),
                Box::new(|s| s.file_wish = Some(FileWish::LoadRadioLayout)),
            ),
            (
                "Transceiver: Second fine tuning bar".into(),
                Box::new(|s| s.change_layout(|l| l.second = !l.second)),
            ),
        ];
        let layout = self.rig_layout();
        for (part, name) in layout::TOP {
            let hidden = layout.is_hidden(part);
            let what = if hidden { "Show" } else { "Hide" };
            let run: Run = Box::new(move |s| s.show_rig_part(part, hidden));
            all.push((format!("Transceiver: {what} {}", name.to_lowercase()), run));
        }
        for band in rig_bands() {
            let label = format!("Transceiver band: {}", band.name);
            all.push((label, Box::new(move |s| s.go_to_band(&band))));
        }
        for parts in SPREADS {
            let label = format!("Transceiver band spread: {parts}");
            let run: Run = Box::new(move |s| s.change_layout(|l| l.spread = parts));
            all.push((label, run));
        }
        let sets = layout.sets.iter().enumerate();
        let sets = sets.map(|(i, s)| (s.name.clone(), Some(i)));
        for (name, set) in std::iter::once(("All".to_string(), None)).chain(sets) {
            let run: Run = Box::new(move |s| s.change_layout(|l| l.set = set));
            all.push((format!("Transceiver sliders: {name}"), run));
        }
        all
    }
}

/// A frequency in MHz without zeros that say nothing.
pub fn short_mhz(hz: f64) -> String {
    let text = format!("{:.4}", hz / 1e6);
    let text = text.trim_end_matches('0');
    match text.split_once('.') {
        Some((_, "")) => text.trim_end_matches('.').into(),
        _ => text.into(),
    }
}

/// A width in kHz.
pub fn khz(hz: f64) -> SharedString {
    format!("{} kHz", hz / 1e3).into()
}

/// The name of a group or a set. Those of the app are translated, those of the person stay.
pub fn label_of(name: &str) -> SharedString {
    let own = !layout::is_ours(name);
    if own {
        crate::words::raw(name)
    } else {
        name.to_string().into()
    }
}

/// The time of day and the date at a time in seconds since 1970, here or in UTC.
pub fn time_and_date(time: f64, local: bool, date: &str) -> (String, Option<String>) {
    let zone = match local {
        true => jiff::tz::TimeZone::system(),
        false => jiff::tz::TimeZone::UTC,
    };
    let Ok(stamp) = jiff::Timestamp::from_second(time as i64) else {
        return Default::default();
    };
    let there = stamp.to_zoned_datetime(zone);
    let form = match date {
        "Day first" => Some("%d.%m.%Y"),
        "Month first" => Some("%m/%d/%Y"),
        "No date" => None,
        _ => Some("%Y-%m-%d"),
    };
    let clock = there.strftime("%H:%M:%S").to_string();
    (clock, form.map(|f| there.strftime(f).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_frequencies_are_understood() {
        for (text, hz) in [
            ("14.2", Some(14.2e6)),
            ("7", Some(7e6)),
            ("145.5", Some(145.5e6)),
            ("14250", Some(14.25e6)),
            ("3573", Some(3.573e6)),
            ("0.136", Some(136e3)),
            ("10368", Some(10_368e6)),
            ("0", None),
            (".", None),
            ("", None),
        ] {
            assert_eq!(typed_hz(text), hz, "{text}");
        }
    }

    #[test]
    fn bars_have_round_steps() {
        for (width, step) in [(2e3, 5.0), (10e3, 20.0), (100e3, 200.0), (350e3, 1e3)] {
            assert_eq!(fine_step(width), step, "{width}");
        }
        assert_eq!(rounded(14_200_013.0, 20.0), 14_200_020.0);
    }

    #[test]
    fn bands_are_in_order() {
        let bands = rig_bands();
        assert!(bands.windows(2).all(|b| b[0].to < b[1].from));
        assert!(bands.iter().all(|b| (b.from..b.to).contains(&b.start)));
    }

    #[test]
    fn the_clock_has_several_forms() {
        let at = |date| time_and_date(1_798_372_805.0, false, date);
        assert_eq!(
            at("Year first"),
            ("12:00:05".into(), Some("2026-12-27".into()))
        );
        assert_eq!(at("Day first").1, Some("27.12.2026".into()));
        assert_eq!(at("Month first").1, Some("12/27/2026".into()));
        assert_eq!(at("No date").1, None);
    }
}
