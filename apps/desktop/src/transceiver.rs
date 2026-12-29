// SPDX-License-Identifier: MPL-2.0

//! The transceiver beside the computer, such as an Icom, Kenwood or Yaesu: connecting it, and keeping its frequency and
//! mode together with those of the selected receiver.
//!
//! The switch "Transceiver" and the settings say what should be; [`Station::follow_transceiver`] makes it so.
//! Several of them can be saved and connected, see `transceiver/garage.rs`; what is here works with the active one.
//! What makes the radio transmit is in `transceiver/send.rs`, which connection it is in `transceiver/setup.rs`.

pub mod beside;
pub mod cable;
pub mod distant;
pub mod face;
pub mod garage;
pub mod garage_help;
mod help;
pub mod keyer;
pub mod layout;
pub mod macros;
pub mod menu;
mod notes;
pub mod panel;
pub mod satellite;
pub mod second;
pub mod send;
pub mod serve;
pub mod setup;
pub mod tools;

pub use help::HELP;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Context, Div, Stateful, div, px, rgb};
use perfect_sdr_rig::{self as rig, Address, Connection, Keying, Rig, Status, Tuning};
use serde_json::{Value, json};

use crate::ribbon::{Action::*, Entry};
use crate::screen::mhz;
use crate::sound_card;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// The switch that connects it.
pub const SWITCH: &str = "Transceiver";
/// The open page of the Transceiver screen.
pub const PAGE: &str = "Transceiver page";
pub const PAGES: &[&str] = &[
    "Radio",
    "Menu",
    "Macros",
    "Tools",
    "Connections",
    "Programs",
];
pub const WAY: &str = "Transceiver connection";
/// The name of the screen for its page Set up, and the subjects there that are opened from elsewhere.
pub const SET_UP: &str = "Transceiver";
pub const RADIO: &str = "Radio and cable";
pub const PROGRAMS: &str = "Other programs";
pub const KEYER: &str = "Morse and RTTY keyer";
pub const HAMLIB: &str = "Hamlib";
pub const ICOM: &str = "Icom network";
pub const ADDRESS: &str = "Transceiver address";
pub const USER: &str = "Transceiver user";
pub const PASSWORD: &str = "Transceiver password";
/// Not connected again while one of them is being typed.
const FIELDS: [&str; 8] = [
    ADDRESS,
    USER,
    PASSWORD,
    setup::PORT,
    setup::KEY_PORT,
    setup::CIV,
    garage::S_OFFSET,
    garage::S_SCALE,
];

pub const FOLLOW: &str = "Follow transceiver";
pub const FOLLOWS: &[&str] = &["Off", RECEIVER, TRANSCEIVER, BOTH];
const RECEIVER: &str = "Receiver follows";
const TRANSCEIVER: &str = "Transceiver follows";
const BOTH: &str = "Both ways";

/// The receiver moves by less than this because of the Doppler shift alone: not worth a word to the transceiver, in Hz.
const SMALL: f64 = 20.0;

/// The same mode for a transceiver.
fn for_radio(mode: Mode) -> rig::Mode {
    match mode {
        Mode::Lsb => rig::Mode::Lsb,
        Mode::Usb => rig::Mode::Usb,
        Mode::Cw => rig::Mode::Cw,
        Mode::Am => rig::Mode::Am,
        Mode::Nfm => rig::Mode::Fm,
        Mode::Wfm => rig::Mode::Wfm,
    }
}

pub(crate) fn for_receiver(mode: rig::Mode) -> Option<Mode> {
    Mode::ALL.into_iter().find(|m| for_radio(*m) == mode)
}

/// Strength in the words of a radio, from dB above S9.
pub fn strength(level: f32) -> String {
    if level >= 1.0 {
        format!("S9 +{level:.0} dB")
    } else {
        format!("S{:.0}", (9.0 + level / 6.0).floor().clamp(0.0, 9.0))
    }
}

/// Where the transceiver is tuned.
#[derive(Clone, Copy, PartialEq, Debug)]
struct There {
    hz: f64,
    /// `None` for a mode the receiver does not have.
    mode: Option<Mode>,
}

/// Where the selected receiver is tuned.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Here {
    /// What was chosen, and where the signal arrives with the Doppler shift.
    chosen: f64,
    received: f64,
    mode: Mode,
}

/// What has to be done so that both are together again.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Nothing,
    Receiver(Option<f64>, Option<Mode>),
    Transceiver(Option<f64>, Option<Mode>),
}

/// Notices which of the two was changed by hand. Only a change moves the other one, so they cannot chase each other.
#[derive(Default)]
struct Follower {
    way: &'static str,
    /// Both as they were at the last look.
    there: Option<There>,
    here: Option<Here>,
    /// The transceiver was asked for something. What it says next is its answer, even if it has rounded.
    asked: bool,
}

impl Follower {
    fn step(&mut self, way: &'static str, there: There, here: Option<Here>) -> Step {
        let (to_receiver, to_transceiver) = (
            matches!(way, RECEIVER | BOTH),
            matches!(way, TRANSCEIVER | BOTH),
        );
        let new = self.way != way || self.there.is_none();
        self.way = way;
        let before = self.there.replace(there).unwrap_or(there);
        let answer = std::mem::take(&mut self.asked);
        if new {
            // The transceiver is never moved just because it was connected.
            self.here = here;
            return match (to_receiver, here) {
                (true, Some(_)) => Step::Receiver(Some(there.hz), there.mode),
                _ => Step::Nothing,
            };
        }
        if before != there && !answer && to_receiver && here.is_some() {
            return Step::Receiver(
                (before.hz != there.hz).then_some(there.hz),
                there.mode.filter(|_| before.mode != there.mode),
            );
        }
        let (Some(old), Some(now)) = (self.here, here) else {
            self.here = here;
            return Step::Nothing;
        };
        let tuned = old.chosen != now.chosen || (old.received - now.received).abs() >= SMALL;
        if !tuned && old.mode == now.mode {
            return Step::Nothing;
        }
        self.here = here;
        let hz = Some(now.received).filter(|hz| tuned && *hz != there.hz);
        let mode = Some(now.mode).filter(|m| old.mode != *m && there.mode != Some(*m));
        if !to_transceiver || (hz.is_none() && mode.is_none()) {
            return Step::Nothing;
        }
        self.asked = true;
        Step::Transceiver(hz, mode)
    }
}

/// The only place where a connection begins.
fn connect(address: Address, keying: Keying, tuning: Tuning) -> Rig {
    Rig::connect_tuned(address, keying, tuning)
}

/// Whether the radio is left alone for now.
fn rest(rig: &Rig, on: bool) {
    rig.pause(on);
}

impl Which {
    /// Nothing for one that is not reached from here.
    fn address(&self) -> Option<&Address> {
        match self {
            Self::Here(address, ..) => Some(address),
            Self::Station(_) => None,
        }
    }
}

/// Which radio it is.
#[derive(Clone, PartialEq, Debug)]
enum Which {
    Here(Address, Keying, Tuning),
    /// That of a remote station, which is this radio of the app.
    Station(usize),
}

#[derive(Default)]
pub struct Transceiver {
    rig: Option<(Which, Rc<Rig>)>,
    /// What is missing in the settings.
    missing: Option<String>,
    pub status: Status,
    follower: Follower,
    /// What the app sends with it, and how far that is.
    now: Option<send::Now>,
    progress: Option<send::Progress>,
    /// The frequency the app has asked for, until the radio is there.
    pub(crate) asked_hz: Option<f64>,
    /// The last thing the radio did not want to do.
    said: Option<String>,
    command: macros::AtRadio,
    pub menu: menu::Shelf,
    beside: beside::Beside,
    work: satellite::Work,
    /// A folder to show in the file manager.
    pub open_folder: Option<PathBuf>,
}

impl Transceiver {
    /// Says goodbye to the radio, which takes a moment.
    pub fn close(&mut self) {
        if let Some((_, rig)) = self.rig.take() {
            // That of a remote station is still used by the line to it.
            if let Some(rig) = Rc::into_inner(rig) {
                rig.close();
            }
        }
    }

    fn there(&self) -> Option<There> {
        let mode = self.status.mode.as_ref().and_then(|m| m.like);
        Some(There {
            hz: self.status.frequency?,
            mode: mode.and_then(for_receiver),
        })
    }

    fn ask(&mut self, hz: Option<f64>, mode: Option<Mode>) {
        self.asked_hz = hz.or(self.asked_hz);
        if let Some((_, rig)) = &self.rig {
            if let Some(hz) = hz {
                rig.set_frequency(hz);
            }
            if let Some(mode) = mode {
                rig.set_mode(for_radio(mode));
            }
        }
    }
}

impl Station {
    /// Keeps all saved radios as their switches say. Runs all the time.
    pub fn follow_transceiver(&mut self) {
        self.follow_this_transceiver();
        self.follow_garage();
    }

    /// Connects or disconnects the active one as the switch says, and moves whichever has to follow.
    pub(super) fn follow_this_transceiver(&mut self) {
        if !self.is_on(SWITCH) {
            if self.transceiver.rig.is_some() || self.transceiver.missing.is_some() {
                self.transceiver = Transceiver::default();
            }
            return;
        }
        if !self.editing.is_some_and(|f| FIELDS.contains(&f)) {
            match self.wanted_transceiver() {
                Ok(wanted) => {
                    if self.transceiver.rig.as_ref().map(|r| &r.0) != Some(&wanted) {
                        let rig = match &wanted {
                            Which::Here(address, keying, tuning) => {
                                let rig = connect(address.clone(), keying.clone(), tuning.clone());
                                cable::lay(&rig);
                                Rc::new(rig)
                            }
                            Which::Station(device) => match self.station_rig(*device) {
                                Some(rig) => rig,
                                None => return,
                            },
                        };
                        self.transceiver = Transceiver {
                            rig: Some((wanted, rig)),
                            ..Default::default()
                        };
                    }
                }
                Err(e) if self.transceiver.missing.as_ref() != Some(&e) => {
                    self.transceiver = Transceiver {
                        missing: Some(e),
                        ..Default::default()
                    };
                }
                Err(_) => {}
            }
        }
        let Some((_, rig)) = &self.transceiver.rig else {
            return;
        };
        rest(rig, self.may_rest());
        let rejected = rig.take_rejected();
        self.transceiver.status = rig.status();
        if let Some(text) = rejected {
            self.transceiver.said = Some(text.clone());
            self.transceiver.command.refused = Some(text.clone());
            self.notice = Some((text, self.ticks));
        }
        self.follow_over();
        self.follow_radio_macros();
        self.follow_menu();
        self.follow_beside();
        let Some(there) = self.transceiver.there() else {
            // Much may have changed until it is connected again.
            self.transceiver.follower = Follower::default();
            return;
        };
        if !self.transceiver.status.settled {
            return;
        }
        // The satellite decides where it is, or the receiver listens elsewhere, or to the radio itself, see
        // `sound_card.rs`, or a tool moves the radio.
        if self.is_tuned_by_satellite()
            || self.holds_transceiver()
            || self.hears_transceiver()
            || self.roams()
            || self.is_at_if()
        {
            self.transceiver.follower = Follower::default();
            return;
        }
        if self.is_one_radio() {
            // Tuning one of them has tuned the other.
            self.transceiver.follower = Follower::default();
            return;
        }
        let (way, here) = (self.option(FOLLOW), self.tuned_here());
        match self.transceiver.follower.step(way, there, here) {
            Step::Nothing => {}
            Step::Receiver(hz, mode) => self.tune_like_transceiver(hz, mode),
            Step::Transceiver(hz, mode) => self.transceiver.ask(hz, mode),
        }
    }

    fn tuned_here(&self) -> Option<Here> {
        self.receiver().map(|r| Here {
            chosen: r.frequency,
            received: r.received(),
            mode: r.mode,
        })
    }

    fn tune_like_transceiver(&mut self, hz: Option<f64>, mode: Option<Mode>) {
        let Some((shift, now)) = self.receiver().map(|r| (r.shift, r.mode)) else {
            return;
        };
        if let Some(hz) = hz {
            self.tune(hz - shift);
        }
        if let Some(mode) = mode.filter(|m| *m != now) {
            self.set_mode(mode);
        }
        self.transceiver.follower.here = self.tuned_here();
    }

    fn connected_transceiver(&self) -> Result<There, String> {
        self.transceiver
            .there()
            .ok_or("The transceiver is not connected".into())
    }

    /// Tunes the receiver to where the transceiver is, once.
    pub fn take_from_transceiver(&mut self) -> Result<(), String> {
        let there = self.connected_transceiver()?;
        self.receiver().ok_or("There is no receiver")?;
        self.tune_like_transceiver(Some(there.hz), there.mode);
        Ok(())
    }

    /// Tunes the transceiver to where the receiver is, once.
    pub fn send_to_transceiver(&mut self) -> Result<(), String> {
        let here = self.tuned_here().ok_or("There is no receiver")?;
        self.set_transceiver(Some(here.received), Some(here.mode))
    }

    pub fn set_transceiver(&mut self, hz: Option<f64>, mode: Option<Mode>) -> Result<(), String> {
        let there = self.connected_transceiver()?;
        // Its data modes sound the same and stay.
        self.transceiver
            .ask(hz, mode.filter(|m| there.mode != Some(*m)));
        Ok(())
    }

    pub fn or_say(&mut self, done: Result<(), String>) {
        if let Err(e) = done {
            self.notice = Some((e, self.ticks));
        }
    }

    /// What it is doing, in a few words.
    pub fn transceiver_words(&self) -> String {
        if !self.is_on(SWITCH) {
            return "Not connected".into();
        }
        if let Some(missing) = &self.transceiver.missing {
            return missing.clone();
        }
        let status = &self.transceiver.status;
        match &status.connection {
            Connection::Connecting => "Connecting".into(),
            Connection::Connected => status.name.clone().unwrap_or("Connected".into()),
            Connection::Retrying(reason) => format!("Trying again: {reason}"),
            Connection::Refused(reason) => reason.clone(),
        }
    }

    /// The tab Transceiver.
    pub fn transceiver_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let entry = |name, picture, action| -> Entry { (name, picture, name, action) };
        vec![
            self.pictures(
                "Connection",
                vec![
                    ("Connect", "own", "Connect transceiver", Switch(SWITCH)),
                    (
                        "Settings",
                        "dsp",
                        "Transceiver settings",
                        Do(|s| s.open_settings(SWITCH)),
                    ),
                ],
                cx,
            ),
            self.group(SWITCH, self.transceiver_display(), cx),
            self.group(
                "Transmitting",
                row()
                    .flex_wrap()
                    .gap(px(4.0))
                    .max_w(px(if phone() { 400.0 } else { 210.0 }))
                    .children(self.sending_keys(cx)),
                cx,
            ),
            self.group(sound_card::INPUT, self.sound_card_group(cx), cx),
            self.choices(FOLLOW, FOLLOW, FOLLOWS, cx),
            self.pictures(
                "Once",
                vec![
                    entry(
                        "Take over",
                        "back",
                        Do(|s| {
                            let done = s.take_from_transceiver();
                            s.or_say(done);
                        }),
                    ),
                    entry(
                        "Send to radio",
                        "fwd",
                        Do(|s| {
                            let done = s.send_to_transceiver();
                            s.or_say(done);
                        }),
                    ),
                ],
                cx,
            ),
        ]
    }

    /// Frequency, mode and meter of the radio, or why there are none.
    pub fn transceiver_display(&self) -> Div {
        let status = &self.transceiver.status;
        let content = column().w(px(270.0)).gap(px(4.0)).justify_center();
        let Some(hz) = status.frequency else {
            return content.child(
                div()
                    .text_color(rgb(hue().text_soft))
                    .line_clamp(3)
                    .child(self.transceiver_words()),
            );
        };
        let mode = status.mode.as_ref().map(|m| m.name.clone());
        let level = status.level;
        content
            .child(
                row()
                    .justify_between()
                    .child(
                        bold(format!("{} MHz", mhz(hz)))
                            .text_size(px(17.0))
                            .line_height(px(22.0)),
                    )
                    .children(mode.map(bold)),
            )
            .children(level.map(|l| {
                // From S0 to S9 +60 dB.
                let part = (l + 54.0) / 114.0;
                self.meter(part, part, hue().text_soft, 8.0)
            }))
            .child(
                row()
                    .justify_between()
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim))
                    .child(self.transceiver_words())
                    .children(level.map(strength)),
            )
    }

    pub fn transceiver_state(&self) -> Value {
        let status = &self.transceiver.status;
        json!({
            "radio": self.transceiver_name(),
            "saved_radios": self.garage_state(),
            "on": self.is_on(SWITCH),
            "connected": status.connection == Connection::Connected,
            "status": self.transceiver_words(),
            "frequency_hz": status.frequency,
            "mode": status.mode.as_ref().map(|m| m.name.as_str()),
            "db_above_s9": status.level.map(|l| (l * 10.0).round() / 10.0),
            "follow": self.option(FOLLOW),
            "transmitting": status.sending || status.keyed,
            "may_transmit": self.is_on(send::ALLOWED),
            "sending": self.over_words(),
            "keyer": self.keyer_json(),
            "sound_card": self.sound_card_state(),
        })
    }

    /// The tool `transceiver`.
    pub fn transceiver_command(&mut self, mut wish: Wish) -> Result<Value, String> {
        if let Some(done) = self.garage_command(&wish) {
            return done;
        }
        if let Some(name) = wish.radio.take() {
            return self.with_transceiver(&name, |s| s.transceiver_command(wish))?;
        }
        let command = wish.command.as_deref();
        match wish.action.as_deref() {
            None | Some("state") => {}
            Some(action @ ("connect" | "disconnect")) => {
                if self.is_on(SWITCH) != (action == "connect") {
                    self.toggle(SWITCH);
                }
                self.follow_this_transceiver();
            }
            Some("use_sound_card") => self.use_sound_card()?,
            Some("leave_sound_card") => self.leave_sound_card(),
            Some("get_layout") => return self.layout_state(),
            Some("set_layout") => {
                let layout = wish.layout.as_deref().ok_or("set_layout needs a layout")?;
                self.use_layout_text(layout)?;
                return self.layout_state();
            }
            Some("reset_layout") => {
                self.reset_layout();
                return self.layout_state();
            }
            Some("take_over") => self.take_from_transceiver()?,
            Some("send") => self.send_to_transceiver()?,
            Some("transmit") => self.key_over(true)?,
            Some("stop") => self.stop_over(),
            Some("morse") => {
                let text = wish.text.as_deref().ok_or("morse needs a text")?;
                match self.keyer_way() {
                    Some(_) => self.send_keyer(text)?,
                    None => self.send_morse_over(text)?,
                }
            }
            Some("rtty") => {
                let text = wish.text.as_deref().ok_or("rtty needs a text")?;
                self.send_fsk(text)?;
            }
            Some("test_keyer") => self.test_keyer(),
            Some("tune") => self.tune_keyer(),
            Some("command") => match (wish.macro_name.as_deref(), command) {
                (Some(name), None) => self.run_macro(name).map_err(|e| macros::plain(&e))?,
                (None, Some(command)) => self.command_transceiver(command)?,
                _ => return Err("command needs a command or a macro".into()),
            },
            Some("switch_on") => self.switch_radio_on(),
            Some("list_menu") => return Ok(self.menu_list()),
            Some(action @ ("read_menu" | "write_menu")) => {
                let number = wish.menu.filter(|n| *n >= 0.0 && n.fract() == 0.0);
                let number = number.ok_or("menu needs the number of a setting")? as u32;
                match action {
                    "read_menu" => self.read_menu(number)?,
                    _ => {
                        let value = wish.value.as_deref().ok_or("write_menu needs a value")?;
                        self.write_menu(number, value)?
                    }
                }
            }
            Some(action) if macros::ACTIONS.contains(&action) => {
                return self.radio_macro_command(action, &wish);
            }
            Some(_) => {
                return Err(
                    "action must be state, connect, disconnect, use_sound_card, leave_sound_card, take_over, send, \
                     transmit, stop, morse, rtty, test_keyer, tune, command, \
                     switch_on, list_menu, read_menu, write_menu, list_macros, save_macro, delete_macro, run_macro, stop_macro, \
                     snapshot, import_macros, export_macros, trace, get_layout, set_layout, reset_layout, list_radios, add_radio, copy_radio, \
                     choose_radio, remove_radio or find_radio"
                        .into(),
                );
            }
        }
        if wish.frequency.is_some_and(|hz| !(1e3..=1e12).contains(&hz)) {
            return Err("frequency_hz is not possible".into());
        }
        if wish.frequency.is_some() || wish.mode.is_some() {
            self.set_transceiver(wish.frequency, wish.mode)?;
        }
        if let Some(mode) = &wish.radio_mode {
            self.set_transceiver_mode(mode)?;
        }
        if let Some(control) = &wish.control {
            self.set_control_from_text(control, wish.value.as_deref().unwrap_or_default())?;
        }
        Ok(self.transceiver_details())
    }
}

/// What a program asks the tool `transceiver` for.
#[derive(Default)]
pub struct Wish {
    pub action: Option<String>,
    pub frequency: Option<f64>,
    pub mode: Option<Mode>,
    pub radio_mode: Option<String>,
    pub control: Option<String>,
    pub value: Option<String>,
    pub text: Option<String>,
    pub command: Option<String>,
    pub macro_name: Option<String>,
    pub menu: Option<f64>,
    /// As JSON, see `transceiver/layout.rs`.
    pub layout: Option<String>,
    /// The name of a saved radio. Without one it is about the active one.
    pub radio: Option<String>,
    /// The rest is for macros, see `macros.rs`.
    pub steps: Option<String>,
    pub group: Option<String>,
    pub description: Option<String>,
    pub for_radio: Option<String>,
    pub file: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there(hz: f64) -> There {
        There {
            hz,
            mode: Some(Mode::Usb),
        }
    }

    fn here(hz: f64) -> Option<Here> {
        Some(Here {
            chosen: hz,
            received: hz,
            mode: Mode::Usb,
        })
    }

    #[test]
    fn connecting_never_moves_the_transceiver() {
        for way in FOLLOWS {
            let step = Follower::default().step(way, there(14.2e6), here(7.1e6));
            let taken = Step::Receiver(Some(14.2e6), Some(Mode::Usb));
            let expected = if [RECEIVER, BOTH].contains(way) {
                taken
            } else {
                Step::Nothing
            };
            assert_eq!(step, expected, "{way}");
        }
    }

    #[test]
    fn the_one_that_is_turned_moves_the_other() {
        let mut f = Follower::default();
        f.step(BOTH, there(14.2e6), here(14.2e6));
        assert_eq!(f.step(BOTH, there(14.2e6), here(14.2e6)), Step::Nothing);

        let step = f.step(BOTH, there(14.201e6), here(14.2e6));
        assert_eq!(step, Step::Receiver(Some(14.201e6), None));
        f.here = here(14.201e6);
        assert_eq!(f.step(BOTH, there(14.201e6), here(14.201e6)), Step::Nothing);

        let step = f.step(BOTH, there(14.201e6), here(14.205_004e6));
        assert_eq!(step, Step::Transceiver(Some(14.205_004e6), None));
        // It rounds. That is no reason to move the receiver.
        let answer = there(14.205e6);
        assert_eq!(f.step(BOTH, answer, here(14.205_004e6)), Step::Nothing);
        assert_eq!(f.step(BOTH, answer, here(14.205_004e6)), Step::Nothing);
        // A turn of the knob after that is.
        let step = f.step(BOTH, there(14.205_01e6), here(14.205_004e6));
        assert_eq!(step, Step::Receiver(Some(14.205_01e6), None));
    }

    #[test]
    fn each_way_goes_only_one_way() {
        let mut f = Follower::default();
        f.step(RECEIVER, there(14.2e6), here(14.2e6));
        assert_eq!(f.step(RECEIVER, there(14.2e6), here(7e6)), Step::Nothing);
        f.step(TRANSCEIVER, there(14.2e6), here(7e6));
        assert_eq!(f.step(TRANSCEIVER, there(3.7e6), here(7e6)), Step::Nothing);
        let step = f.step(TRANSCEIVER, there(3.7e6), here(7.05e6));
        assert_eq!(step, Step::Transceiver(Some(7.05e6), None));
        f.step("Off", there(7.05e6), here(7.05e6));
        assert_eq!(f.step("Off", there(3.7e6), here(10e6)), Step::Nothing);
    }

    #[test]
    fn the_doppler_shift_is_passed_on_in_steps() {
        let mut f = Follower::default();
        let shifted = |shift| {
            Some(Here {
                chosen: 145.8e6,
                received: 145.8e6 + shift,
                mode: Mode::Nfm,
            })
        };
        let radio = There {
            hz: 145.8e6,
            mode: Some(Mode::Nfm),
        };
        f.step(TRANSCEIVER, radio, shifted(0.0));
        assert_eq!(f.step(TRANSCEIVER, radio, shifted(12.0)), Step::Nothing);
        let step = f.step(TRANSCEIVER, radio, shifted(24.0));
        assert_eq!(step, Step::Transceiver(Some(145.800_024e6), None));
    }

    #[test]
    fn data_modes_of_the_transceiver_stay() {
        let mut f = Follower::default();
        f.step(BOTH, there(14.074e6), here(14.074e6));
        // Frequency only, although the transceiver is in USB for data.
        let step = f.step(BOTH, there(14.074e6), here(14.08e6));
        assert_eq!(step, Step::Transceiver(Some(14.08e6), None));
        f.step(BOTH, there(14.08e6), here(14.08e6));
        let receiver = here(14.08e6).map(|r| Here {
            mode: Mode::Cw,
            ..r
        });
        let step = f.step(BOTH, there(14.08e6), receiver);
        assert_eq!(step, Step::Transceiver(None, Some(Mode::Cw)));
    }

    #[test]
    fn strengths() {
        for (level, text) in [
            (-54.0, "S0"),
            (-60.0, "S0"),
            (-12.0, "S7"),
            (0.0, "S9"),
            (20.0, "S9 +20 dB"),
        ] {
            assert_eq!(strength(level), text);
        }
    }

    #[test]
    fn every_mode_has_its_twin() {
        for mode in Mode::ALL {
            assert_eq!(for_receiver(for_radio(mode)), Some(mode));
        }
    }
}
