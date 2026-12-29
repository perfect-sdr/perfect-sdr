// SPDX-License-Identifier: MPL-2.0

//! The sound card of the transceiver as a radio of the app, so that everything that reads signals works with a
//! transceiver alone.
//!
//! The dial of the transceiver decides what is received. [`Station::follow_sound_card`] keeps the receivers of this
//! radio with it: inside its sound a receiver goes where it wants, and one that wants more tunes the transceiver.
//! Without a connection to the transceiver a person tells the app where the dial is.

use gpui::{Context, Div, div, px, rgb};
use perfect_sdr_dsp::CW_PITCH;
pub use perfect_sdr_engine::sound_card::is_address;
use perfect_sdr_engine::sound_card::{self as card, Dial, Setting, Side, Way, dial};
use perfect_sdr_rig as rig;
use serde_json::{Value, json};

use crate::dialogs::Item;
use crate::screen::mhz;
use crate::search::Kind;
use crate::station::*;
use crate::theme::*;
use crate::transceiver::{SWITCH, cable, for_receiver, send};
use crate::words::prelude::*;

/// The sound card that hears the transceiver.
pub const INPUT: &str = "Sound from the radio";
pub const INPUT_NAME: &str = "Name of the sound from the radio";
pub const USE: &str = "Receive with the transceiver";
pub const METER: &str = "Input level";
pub const LEVEL: &str = "Level from the radio";
pub const CHANNEL: &str = "Channel of the radio";
pub const CHANNELS: &[&str] = &["Both", LEFT, RIGHT];
const LEFT: &str = "Left";
const RIGHT: &str = "Right";
/// Where the transceiver is, if it cannot tell that itself.
pub const DIAL: &str = "Dial frequency";
pub const DIAL_MODE: &str = "Dial mode";
pub const DIAL_MODES: &[&str] = &["USB", "LSB", "CW", "AM", FM];
const FM: &str = "FM";
pub const PITCH: &str = "Morse tone of the radio";
pub const SIDEBAND: &str = "Morse sideband";
pub const SIDEBANDS: &[&str] = &[BY_NAME, "USB", LOWER];
const BY_NAME: &str = "By itself";
const LOWER: &str = "LSB";

pub const TEXTS: [(&str, &str); 4] = [(INPUT, ""), (INPUT_NAME, ""), (DIAL, "14.074"), (PITCH, "")];
pub const OPTIONS: [(&str, &str); 3] = [
    (CHANNEL, CHANNELS[0]),
    (DIAL_MODE, DIAL_MODES[0]),
    (SIDEBAND, BY_NAME),
];

/// Name of this radio in the lists.
pub const LABEL: &str = "Sound card of the transceiver";
/// Whether this device can listen to a sound card.
pub const CAN: bool = !cfg!(target_os = "android");
/// What can be received with it, in the lists.
pub const REACH: &str = "4 kHz at the dial";
/// If nothing sensible was typed.
const USUAL: f64 = 14.074e6;
/// Where a dial can be, in Hz.
const RANGE: (f64, f64) = (30e3, 10.5e9);
/// RTTY radios show the frequency of the tone that is there without letters, and make this tone of it, in Hz.
const MARK: f64 = 2_125.0;
/// A radio may stand so many Hz beside what it was asked for.
const NEAR: f64 = 20.0;
/// Ticks until the transceiver has to be where it was asked to go.
const PATIENCE: u64 = 100;

pub const HELP: &[(&str, &str)] = &[
    (
        USE,
        "Makes a receiver of the sound that your transceiver gives, so that the waterfall, the digital modes, Morse code, FT8 and \
         pictures work without any other radio. It shows the 4 kHz beside the frequency on the dial, as far as the filter of the \
         radio lets them through. Click a signal in it to read it. Tuning further away tunes the transceiver.",
    ),
    (
        INPUT,
        "The sound card that hears the radio: the one inside the radio, which appears with its USB cable, or the line input or \
         interface its cable leads to. A (tr)uSDX with firmware 2.00u or newer needs none: its sound comes over the cable of the radio.",
    ),
    (
        METER,
        "How loud the radio arrives. Strong signals should go to about 75 %. If the lamp lights up the sound is cut off, which makes \
         signals where there are none: turn the level down in the menu of the radio or of the computer.",
    ),
    (
        LEVEL,
        "Makes the sound from the radio louder or weaker in the app. In the middle it stays as it is. It cannot repair what was cut \
         off before.",
    ),
    (
        CHANNEL,
        "Which side of the sound card the radio is on. Radios with two receivers often have one on each side.",
    ),
    (
        DIAL,
        "What the dial of your radio shows, in MHz. Only needed if the app is not connected with the radio; otherwise it is read from \
         the radio.",
    ),
    (
        DIAL_MODE,
        "The mode your radio is in. Data modes belong to their sideband, so USB-D is USB.",
    ),
    (
        PITCH,
        "How a Morse signal sounds that is right on the dial, in Hz. It has to be what is set in the menu of the radio, or signals are \
         shown beside their frequency. Empty is what the radio tells, otherwise 700.",
    ),
    (
        SIDEBAND,
        "On which side your radio listens in the mode CW. If signals move the wrong way when you turn the dial, choose the other one.",
    ),
];

/// What is set for it on the page of the transceiver.
pub fn items() -> Vec<(&'static str, Item)> {
    use Item::*;
    if !CAN {
        return Vec::new();
    }
    vec![
        ("Receiving", Heading),
        (INPUT, Devices),
        (
            USE,
            State(Station::sound_card_words, |s| Some(s.sound_card_deed())),
        ),
        (METER, Level(Station::input_meter)),
        (LEVEL, Slide(Slider::FromRadio)),
        (CHANNEL, Options),
        (DIAL, Text("14.074")),
        (DIAL_MODE, Options),
        (PITCH, Text("700")),
        (SIDEBAND, Options),
    ]
}

/// Where a transceiver is, for the sound card and for a receiver.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    dial: Dial,
    /// Where a receiver hears the same.
    hz: f64,
    mode: Mode,
}

/// How the Morse code of a radio sounds.
#[derive(Clone, Copy)]
struct Morse {
    pitch: f64,
    is_lower: bool,
}

/// Whether the name of a mode says that it is the turned around one, such as CW-R, CWR or RTTY-REV.
fn is_reversed(name: &str) -> bool {
    let end = name
        .trim_start_matches("RTTY")
        .trim_start_matches(['C', 'W', 'F', 'S', 'K', '-']);
    end.starts_with('R')
}

impl Place {
    fn new(hz: f64, mode: Mode, morse: Morse) -> Self {
        // There is no more than this in the sound.
        let mode = if mode == Mode::Wfm { Mode::Nfm } else { mode };
        let mut dial = dial(hz, mode.demodulation(), morse.pitch);
        if mode == Mode::Cw && morse.is_lower {
            (dial.hz, dial.way) = (hz + morse.pitch, Way::Lower);
        }
        Self { dial, hz, mode }
    }

    /// From the name of a mode as the radio calls it.
    fn named(hz: f64, name: &str, like: Option<rig::Mode>, morse: Morse) -> Self {
        let name = name.to_uppercase();
        let is_upper = name.ends_with("-U") || name.ends_with("USB");
        let is_lower = name.ends_with("-L") || name.ends_with("LSB");
        if name.starts_with("RTTY") || name.starts_with("FSK") {
            return match is_upper || is_reversed(&name) {
                true => Self::new(hz - MARK, Mode::Usb, morse),
                false => Self::new(hz + MARK, Mode::Lsb, morse),
            };
        }
        let mode = like.and_then(for_receiver).unwrap_or(Mode::Usb);
        let is_lower = match () {
            () if is_upper => false,
            () if is_lower => true,
            () => morse.is_lower != is_reversed(&name),
        };
        Self::new(hz, mode, Morse { is_lower, ..morse })
    }

    /// Whether a receiver can listen there without the transceiver being tuned.
    fn has(&self, hz: f64, mode: Mode) -> bool {
        let up = match self.dial.way {
            Way::Lower => self.dial.hz - hz,
            _ => hz - self.dial.hz,
        };
        match (self.mode, mode) {
            (Mode::Usb, Mode::Usb) | (Mode::Lsb, Mode::Lsb) => (-NEAR..=2_500.0).contains(&up),
            (Mode::Usb | Mode::Lsb, Mode::Cw) => (100.0..=3_900.0).contains(&up),
            // The filter for Morse code is narrow.
            (Mode::Cw, Mode::Cw) => (hz - self.hz).abs() <= 250.0,
            (own, wanted) => own == wanted && (hz - self.hz).abs() <= 100.0,
        }
    }
}

/// A receiver wants to be where the sound of the transceiver does not reach.
#[derive(Clone, Copy, PartialEq)]
struct Wanted {
    receiver: u64,
    hz: f64,
    mode: Mode,
}

#[derive(Default)]
pub struct SoundCard {
    /// The sound card that was open at the last look.
    open: Option<String>,
    /// Where the receivers were told that the transceiver is.
    at: Option<Place>,
    /// What the transceiver was asked for, and when.
    wanted: Option<(Wanted, u64)>,
    /// The system was asked for the microphone because of this radio.
    #[cfg(target_os = "ios")]
    pub asks: bool,
}

impl Station {
    /// The place of this radio while it is one of the app.
    fn sound_card_device(&self) -> Option<usize> {
        let mut all = self.radios.iter().map(|r| r.device);
        all.find(|d| card::is_address(self.address(*d)))
    }

    /// Whether the selected receiver listens to the transceiver itself.
    pub fn hears_transceiver(&self) -> bool {
        let device = self.receiver().map(|r| r.device);
        device.is_some() && device == self.sound_card_device()
    }

    /// How loud the sound card hears the transceiver, 1 is the most it can, and whether it was more than that a moment
    /// ago. `None` while the sound card of a transceiver is not used.
    pub fn input_level(&self) -> Option<(f32, bool)> {
        let device = self.sound_card_device()?;
        card::name(self.address(device)).and_then(card::level)
    }

    fn morse_of_radio(&self) -> Morse {
        let told = self.transceiver.status.values.get("pitch").copied();
        let typed = self.text(PITCH).trim().parse().ok();
        let is_possible = |hz: &f64| (200.0..=1_500.0).contains(hz);
        Morse {
            pitch: typed.or(told).filter(is_possible).unwrap_or(CW_PITCH),
            is_lower: self.option(SIDEBAND) == LOWER,
        }
    }

    fn typed_dial(&self) -> Place {
        let mhz: Option<f64> = self.text(DIAL).trim().replace(',', ".").parse().ok();
        let hz = mhz.map(|mhz| (mhz * 1e6).round());
        let hz = hz.filter(|hz| (RANGE.0..=RANGE.1).contains(hz));
        let chosen = self.option(DIAL_MODE);
        let mode = Mode::ALL.into_iter().find(|m| m.label() == chosen);
        Place::new(
            hz.unwrap_or(USUAL),
            mode.unwrap_or(Mode::Nfm),
            self.morse_of_radio(),
        )
    }

    /// Where the transceiver says that it is.
    fn told_place(&self) -> Option<Place> {
        let status = &self.transceiver.status;
        let (hz, mode) = (status.frequency?, status.mode.as_ref());
        let name = mode.map_or("", |m| m.name.as_str());
        let like = mode.and_then(|m| m.like);
        Some(Place::named(hz, name, like, self.morse_of_radio()))
    }

    /// So that it is there after the next start and without the transceiver too.
    fn remember_place(&mut self, place: Place) {
        let hz = format!("{:.6}", place.hz / 1e6);
        let hz = hz.trim_end_matches('0').trim_end_matches('.');
        let mode = match place.mode {
            Mode::Nfm | Mode::Wfm => FM,
            mode => mode.label(),
        };
        if self.text(DIAL) != hz || self.option(DIAL_MODE) != mode {
            self.texts.insert(DIAL, hz.into());
            self.options.insert(DIAL_MODE, mode);
            self.unsaved = true;
        }
    }

    fn tell_sound_card(&self, name: &str, place: Place, is_quiet: bool) {
        let setting = Setting {
            dial: place.dial,
            side: match self.option(CHANNEL) {
                LEFT => Side::Left,
                RIGHT => Side::Right,
                _ => Side::Both,
            },
            // 20 dB in both directions.
            gain: 10f32.powf((self.value(Slider::FromRadio) - 50.0) / 50.0),
            is_quiet,
        };
        card::set(name, setting);
    }

    // Adding and leaving it

    /// The sound card that was chosen or, before that, the one that must be meant.
    fn sound_card_wanted(&self) -> Option<String> {
        let chosen = self.text(INPUT);
        if chosen.is_empty() && self.has_cable_sound() {
            return Some(cable::ID.into());
        }
        // There a transceiver takes the place of the microphone.
        if !chosen.is_empty() || crate::MOBILE {
            return Some(chosen.into());
        }
        let all = self.device_choices(INPUT);
        let like = |fits: &dyn Fn(&str) -> bool| {
            let mut all = all.iter().filter(|d| !d.0.is_empty() && fits(&d.1));
            all.next().filter(|_| all.next().is_none())
        };
        let out = self.text(send::SOUND_NAME);
        let found = like(&|name| !out.is_empty() && name == out);
        // Nearly every radio with a USB cable calls itself so.
        let found = found.or_else(|| like(&|name| name.to_uppercase().contains("CODEC")));
        found.map(|d| d.0.clone())
    }

    /// Makes a radio of it, with one press.
    pub fn use_sound_card(&mut self) -> Result<(), String> {
        if !CAN {
            return Err("This is not possible on this device".into());
        }
        if self.sound_card_device().is_some() {
            return Ok(());
        }
        let Some(id) = self.sound_card_wanted() else {
            self.open_settings("Transceiver");
            return Err(
                "Choose the sound card that hears your radio, at Sound from the radio".into(),
            );
        };
        let address = card::address(&id);
        if self.is_forbidden_sound_card(&address) {
            return Err(NOT_BY_PROGRAMS.into());
        }
        self.choose_device(INPUT, id);
        self.connect_again(&address);
        Ok(())
    }

    /// Whether it is offered in the lists of radios. Once it was used it stands there anyway.
    pub fn offers_sound_card(&self) -> bool {
        CAN && (0..ADDRESSES.len()).all(|d| !is_address(self.address(d)))
    }

    pub fn leave_sound_card(&mut self) {
        let Some(device) = self.sound_card_device() else {
            return;
        };
        self.disconnect(device);
        self.config.radios[device] = Default::default();
        self.texts.insert(ADDRESSES[device], String::new());
        self.unsaved = true;
    }

    /// The buttons, which say what is missing.
    pub fn press_sound_card(&mut self) {
        let done = self.use_sound_card();
        self.or_say(done);
    }

    fn sound_card_deed(&self) -> crate::dialogs::Deed {
        match self.sound_card_device() {
            Some(_) => ("Stop", Self::leave_sound_card),
            None => ("Use", Self::press_sound_card),
        }
    }

    /// Whether a program asks for a sound card that no person has chosen.
    pub fn is_forbidden_sound_card(&self, address: &str) -> bool {
        let is_room = |id: &str| id != cable::ID && (id.is_empty() || id != self.text(INPUT));
        self.remote && card::name(address).is_some_and(is_room)
    }

    /// Right before it is connected: the receiver begins where the transceiver is.
    pub fn prepare_sound_card(&mut self, device: usize) {
        let Some(name) = card::name(self.address(device)).map(String::from) else {
            return;
        };
        let place = self.told_place().unwrap_or_else(|| self.typed_dial());
        self.tell_sound_card(&name, place, false);
        if let Some(kept) = self.config.radios.get_mut(device) {
            (kept.frequency, kept.mode) = (place.hz, place.mode.demodulation());
        }
        self.sound_card = SoundCard::default();
        #[cfg(target_os = "ios")]
        {
            self.sound_card.asks = true;
            crate::ios::ask_microphone();
        }
    }

    /// The person has allowed the microphone.
    #[cfg(target_os = "ios")]
    pub fn hear_transceiver(&mut self) {
        self.sound_card.asks = false;
        if let Some(device) = self.sound_card_device() {
            self.set_running(device, false);
            self.set_running(device, true);
        }
    }

    /// The microphone of the system is not needed any more, unless the transceiver is heard with it.
    #[cfg(target_os = "ios")]
    pub fn close_microphone(&self) {
        if self.sound_card_device().is_none() {
            crate::ios::listen_only();
        }
    }

    // Following the dial

    /// Keeps the receivers with the transceiver and the transceiver with them. Runs all the time.
    pub fn follow_sound_card(&mut self) {
        let Some(device) = self.sound_card_device() else {
            if self.sound_card.open.take().is_some() {
                self.sound_card = SoundCard::default();
                #[cfg(target_os = "ios")]
                self.close_microphone();
            }
            return;
        };
        let Some(name) = self.same_sound_card(device) else {
            return;
        };
        let status = &self.transceiver.status;
        let sends = self.is_on(SWITCH) && (status.sending || status.keyed || self.is_over());
        let is_settled = !self.is_on(SWITCH) || status.settled;
        let before = self.sound_card.at;
        if let Some(place) = before.filter(|_| sends || !is_settled || self.editing == Some(DIAL)) {
            // The dial may show the frequency to send on.
            return self.tell_sound_card(&name, place, sends);
        }
        let told = if self.is_on(SWITCH) {
            self.told_place()
        } else {
            None
        };
        let place = match (told, before) {
            (Some(place), _) => place,
            (None, Some(before)) if self.is_on(SWITCH) => before,
            _ => self.typed_dial(),
        };
        self.tell_sound_card(&name, place, false);
        self.move_receivers(device, before, place);
        self.sound_card.at = Some(place);
        if told.is_some() {
            self.remember_place(place);
        }
        self.follow_wish(device, &name, place);
        if before != self.sound_card.at {
            self.sync();
        }
    }

    /// Its name, if it is still the chosen one. Otherwise the radio moves to the chosen one.
    fn same_sound_card(&mut self, device: usize) -> Option<String> {
        let name = card::name(self.address(device))?.to_string();
        if self.sound_card.open.as_ref() != Some(&name) {
            if self.text(INPUT) != name {
                self.choose_device(INPUT, name.clone());
            }
            self.sound_card.open = Some(name.clone());
        }
        let chosen = self.text(INPUT).to_string();
        if chosen == name {
            return Some(name);
        }
        if chosen.is_empty() && !crate::MOBILE {
            self.leave_sound_card();
            return None;
        }
        let address = card::address(&chosen);
        self.set_running(device, false);
        self.texts.insert(ADDRESSES[device], address.clone());
        self.config.radios[device].address = address;
        self.prepare_sound_card(device);
        self.set_running(device, true);
        self.unsaved = true;
        None
    }

    /// The dial has moved. Turned by hand it takes the receivers along, which then hear the same tones as before.
    fn move_receivers(&mut self, device: usize, before: Option<Place>, now: Place) {
        let is_answer = |hz: f64| (hz - now.hz).abs() <= NEAR;
        let asked = &mut self.transceiver.asked_hz;
        let by_app = asked.is_some_and(is_answer);
        if by_app {
            *asked = None;
        }
        if before == Some(now) {
            return;
        }
        let turned = before.filter(|b| b.mode == now.mode && b.dial.way == now.dial.way && !by_app);
        let waiting = self.sound_card.wanted.map(|w| w.0.receiver);
        let own = self.receivers.iter_mut().filter(|r| r.device == device);
        for rx in own.filter(|r| Some(r.id) != waiting) {
            if let Some(before) = turned {
                rx.frequency += now.hz - before.hz;
            }
            if !now.has(rx.received(), rx.mode) {
                put(rx, now);
            }
        }
    }

    /// Looks for a receiver that was tuned to where the sound does not reach.
    fn follow_wish(&mut self, device: usize, name: &str, place: Place) {
        let selected = self.receiver().map(|r| r.id);
        for rx in self.receivers.iter_mut().filter(|r| r.device == device) {
            if rx.mode == Mode::Wfm {
                (rx.mode, rx.width) = (Mode::Nfm, Mode::Nfm.width());
            }
        }
        let own = self.receivers.iter().filter(|r| r.device == device);
        let mut wishes: Vec<Wanted> = own
            .filter(|r| !place.has(r.received(), r.mode))
            .map(|r| Wanted {
                receiver: r.id,
                hz: r.received(),
                mode: r.mode,
            })
            .collect();
        // Only one of them can have it.
        let asked = self.sound_card.wanted;
        wishes.sort_by_key(|w| (Some(w.receiver) != selected, Some(*w) != asked.map(|a| a.0)));
        let Some(wish) = wishes.first().copied() else {
            self.sound_card.wanted = None;
            return;
        };
        match asked {
            Some((old, since)) if old == wish => {
                if self.ticks > since + PATIENCE {
                    self.stay_at(device, place, "The transceiver does not go there");
                }
            }
            // The old wish has come true, and this one was only not there yet.
            Some((old, _)) if !wishes.iter().any(|w| w.receiver == old.receiver) => {
                self.stay_at(device, place, "")
            }
            _ if !self.is_on(SWITCH) => self.ask_person(device, name, wish),
            _ => match self.set_transceiver(Some(wish.hz), Some(wish.mode)) {
                Ok(()) => self.sound_card.wanted = Some((wish, self.ticks)),
                Err(_) => self.stay_at(
                    device,
                    place,
                    "The transceiver is not connected, so it cannot be tuned",
                ),
            },
        }
    }

    /// Nothing but a hand can tune this transceiver.
    fn ask_person(&mut self, device: usize, name: &str, wish: Wanted) {
        let place = Place::new(wish.hz, wish.mode, self.morse_of_radio());
        self.sound_card.at = Some(place);
        self.remember_place(place);
        self.tell_sound_card(name, place, false);
        self.stay_at(device, place, "");
        let mode = self.option(DIAL_MODE);
        self.say(format!(
            "Set your transceiver to {} MHz and {mode}, the app cannot tune it",
            mhz(place.hz)
        ));
    }

    /// Brings the receivers that are elsewhere back to the dial, and says why.
    fn stay_at(&mut self, device: usize, place: Place, why: &str) {
        self.sound_card.wanted = None;
        for rx in self.receivers.iter_mut().filter(|r| r.device == device) {
            if !place.has(rx.received(), rx.mode) {
                put(rx, place);
            }
        }
        self.sync();
        if !why.is_empty() {
            self.say(why.to_string());
        }
    }

    // What is shown

    /// What it is doing, in a few words.
    pub fn sound_card_words(&self) -> String {
        let Some(radio) = self.sound_card_device().and_then(|d| self.radio(d)) else {
            return "Not used".into();
        };
        match (radio.problem(), self.sound_card.at) {
            (Some(problem), _) => problem.into(),
            (None, Some(place)) => format!(
                "Receiving, dial at {} MHz, {}",
                mhz(place.hz),
                place.mode.label()
            ),
            (None, None) => "Connecting".into(),
        }
    }

    /// How loud it is and what to do about that.
    fn input_words(&self) -> String {
        match self.input_level() {
            None => "No sound yet".into(),
            Some((_, true)) => "Too loud, turn it down".into(),
            Some((level, _)) if level < 0.05 => {
                format!("{:.0} %, 75 % is good", level * 100.0)
            }
            Some((level, _)) => format!("{:.0} %", level * 100.0),
        }
    }

    /// A bar with a mark at the best level, and a lamp for sound that is cut off.
    pub fn input_meter(&self) -> Div {
        let (level, too_loud) = self.input_level().unwrap_or_default();
        let color = if too_loud {
            hue().transmit
        } else {
            hue().slider
        };
        let lamp = if too_loud { hue().transmit } else { hue().line };
        let bar = self.meter(level, 0.75, color, 8.0);
        column()
            .w(px(300.0))
            .gap(px(4.0))
            .child(
                row()
                    .gap(px(8.0))
                    .child(div().flex_1().child(bar))
                    .child(square(lamp, 10.0).flex_none()),
            )
            .child(
                div()
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim))
                    .child(self.input_words()),
            )
    }

    /// For the tab of the transceiver.
    pub fn sound_card_group(&self, cx: &mut Context<Self>) -> Div {
        let (label, run) = self.sound_card_deed();
        let is_used = self.sound_card_device().is_some();
        let key = button("sound card", label, is_used)
            .named(format!("{USE}, {label}"))
            .on_click(self.does(cx, USE, USE, Kind::Do, run));
        column()
            .gap(px(4.0))
            .justify_center()
            .child(row().gap(px(8.0)).child(key).child(self.sound_card_words()))
            .children(is_used.then(|| self.input_meter()))
    }

    pub fn sound_card_state(&self) -> Value {
        let level = self.input_level();
        json!({
            "used": self.sound_card_device().is_some(),
            "status": self.sound_card_words(),
            "input_percent": level.map(|l| (l.0 * 100.0).round()),
            "too_loud": level.map(|l| l.1),
            "dial_hz": self.sound_card.at.map(|p| p.hz),
            "mode": self.sound_card.at.map(|p| p.mode.label()),
        })
    }
}

/// A program must not listen to the room.
pub const NOT_BY_PROGRAMS: &str =
    "Only a person can choose the sound card, in the app, because it could be a microphone";

fn put(rx: &mut Receiver, place: Place) {
    rx.frequency = place.hz - rx.shift;
    if rx.mode != place.mode {
        (rx.mode, rx.width) = (place.mode, place.mode.width());
    }
}

/// What a radio is called whose address says nothing to a person.
pub fn name_of(address: &str) -> Option<(&'static str, &'static str)> {
    card::is_address(address).then_some((LABEL, "Sound card"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MORSE: Morse = Morse {
        pitch: 600.0,
        is_lower: false,
    };

    fn named(name: &str, like: Option<rig::Mode>) -> (f64, Way, f64, Mode) {
        let place = Place::named(7e6, name, like, MORSE);
        (
            place.dial.hz - 7e6,
            place.dial.way,
            place.hz - 7e6,
            place.mode,
        )
    }

    #[test]
    fn every_mode_of_a_radio_has_its_place() {
        use rig::Mode as Radio;
        assert_eq!(
            named("USB-D", Some(Radio::Usb)),
            (0.0, Way::Upper, 0.0, Mode::Usb)
        );
        assert_eq!(
            named("PKTLSB", Some(Radio::Lsb)),
            (0.0, Way::Lower, 0.0, Mode::Lsb)
        );
        assert_eq!(
            named("CW", Some(Radio::Cw)),
            (-600.0, Way::Upper, 0.0, Mode::Cw)
        );
        for name in ["CW-R", "CWR", "CW-L", "CW-LSB"] {
            assert_eq!(
                named(name, Some(Radio::Cw)),
                (600.0, Way::Lower, 0.0, Mode::Cw),
                "{name}"
            );
        }
        assert_eq!(named("CW-U", Some(Radio::Cw)).1, Way::Upper);
        assert_eq!(named("RTTY", None), (MARK, Way::Lower, MARK, Mode::Lsb));
        for name in ["RTTY-R", "RTTYR", "FSK-R", "RTTY-U"] {
            assert_eq!(
                named(name, None),
                (-MARK, Way::Upper, -MARK, Mode::Usb),
                "{name}"
            );
        }
        assert_eq!(
            named("FM-D", Some(Radio::Fm)),
            (0.0, Way::Fm, 0.0, Mode::Nfm)
        );
        assert_eq!(named("", None).3, Mode::Usb);
    }

    #[test]
    fn a_receiver_moves_freely_inside_the_sound() {
        let place = Place::new(7e6, Mode::Lsb, MORSE);
        assert!(place.has(7e6, Mode::Lsb) && place.has(7e6 - 2e3, Mode::Lsb));
        assert!(place.has(7e6 - 1e3, Mode::Cw));
        assert!(!place.has(7e6 + 1e3, Mode::Lsb) && !place.has(7e6 - 5e3, Mode::Lsb));
        assert!(!place.has(7e6, Mode::Usb) && !place.has(7e6, Mode::Cw));
    }
}
