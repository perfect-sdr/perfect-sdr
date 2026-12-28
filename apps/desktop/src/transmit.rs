// SPDX-License-Identifier: MPL-2.0

//! The transmitter, a part of the Listen screen where that has three columns, and a screen of its own elsewhere.
//!
//! What is sent is made as a transmitter makes it, and goes into a recording, which the app then receives like any other
//! signal. So one hears how one would sound. With a radio that can transmit it goes on the air instead, but only after
//! [`ON_AIR`] was switched on by hand, which it never is at the start.
//!
//! Everything that sends goes through [`Station::send_message`], also what other parts of the app make: it is the only
//! place that decides whether something may leave the antenna.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Context, Div, Stateful, div, px, rgb};
use perfect_sdr_engine::{Aerial, BeaconLock, Message, SendPlan, Transmission, Way};
use serde_json::{Value, json};

use crate::borders::Part;
use crate::choice::At;
use crate::orbit::SATELLITES;
use crate::qo100::Kind;
use crate::sat::tuning::Used;
use crate::screen::mhz;
use crate::sound;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

pub const TEXT: &str = "Morse text";
pub const SPEED: &str = "Morse speed";
pub const LONGEST: &str = "Longest transmission";
pub const LOWER: &str = "Lower sound while sending";

/// The switch that lets signals leave the antenna. It is off at every start, and no program can switch it on.
pub const ON_AIR: &str = "Send on the air";
pub const POWER: &str = "Transmit power";
/// How far beside its place the own signal comes down from QO-100, because the clock of the radio is not exact.
pub const TRIM: &str = "Send correction, Hz";
/// The slider for the power goes from so many dB below all the radio has.
const WEAKEST: f32 = 40.0;
/// Ticks between two steps that take power away from a signal stronger than the beacon, and the dB of each.
const EASE: u64 = 60;
const STEP_DOWN: f32 = 1.0;
/// So much less power there is after LEILA's siren, in dB.
const AFTER_SIREN: f32 = 6.0;
/// So many ticks sending goes on while the beacon is lost.
const WITHOUT_BEACON: u64 = 200;

/// Where one sends compared to the receiver, and what is typed for it, both in MHz.
pub const WAY: &str = "Send on";
pub const SHIFT: &str = "Repeater shift";
pub const SEND_MHZ: &str = "Send frequency";
pub const SAME: &str = "Same";
pub const REPEATER: &str = "Repeater";
pub const OTHER: &str = "Other";

/// Amateur bands in Europe (IARU region 1), in MHz. Some countries allow less.
const HAM: [(f64, f64); 16] = [
    (1.81, 2.0),
    (3.5, 3.8),
    (7.0, 7.2),
    (10.1, 10.15),
    (14.0, 14.35),
    (18.068, 18.168),
    (21.0, 21.45),
    (24.89, 24.99),
    (28.0, 29.7),
    (50.0, 52.0),
    (144.0, 146.0),
    (430.0, 440.0),
    (1240.0, 1300.0),
    (2300.0, 2450.0),
    (5650.0, 5850.0),
    (10000.0, 10500.0),
];

/// Where and how something is sent.
#[derive(Clone, Copy)]
pub struct Place {
    pub hz: f64,
    pub mode: Mode,
    /// In Hz.
    pub width: f64,
}

/// The test that is being made, and the one before.
#[derive(Default)]
pub struct Tests {
    now: Option<(Transmission, Place)>,
    /// What the present one is on the air, `None` for a test.
    air: Option<Air>,
    /// Whether it was allowed by hand to send on the air.
    allowed: bool,
    pub last: Option<(PathBuf, f64, Place)>,
    speaks: bool,
    /// Used without a receiver: that of the last test, or what was chosen since.
    alone: Option<Place>,
}

const DEAF: &str = "This radio hears nothing while it sends, and through QO-100 you have to hear yourself. Receive with another radio";

/// Something that is on the air.
struct Air {
    /// The screen it belongs to, whose receiver it follows.
    from: Screen,
    device: usize,
    kind: Option<Kind>,
    /// When the power was lowered, and since when the beacon is lost, in ticks.
    lowered: u64,
    lost: Option<u64>,
}

/// What kind of signal this is for the band plan of QO-100.
fn kind_of(message: &Message, mode: Mode) -> Option<Kind> {
    match message {
        Message::Morse(..) => Some(Kind::Cw),
        Message::Stream(feed) if feed.is_key() => Some(Kind::Cw),
        _ if mode != Mode::Usb => None,
        Message::Voice(_) => Some(Kind::Voice),
        Message::Stream(feed) if feed.is_voice() => Some(Kind::Voice),
        Message::Sound(_) | Message::Stream(_) => Some(Kind::Digital),
    }
}

/// Lowest and highest frequency of a signal.
fn edges(place: &Place) -> (f64, f64) {
    let (low, high) = match place.mode {
        Mode::Cw => (-250.0, 250.0),
        Mode::Usb => (0.0, 3e3),
        Mode::Lsb => (-3e3, 0.0),
        _ => (-place.width / 2.0, place.width / 2.0),
    };
    (place.hz + low, place.hz + high)
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// How far from its output a repeater listens, in MHz, in Germany and most countries around it.
pub fn usual_shift(hz: f64) -> Option<f64> {
    match hz / 1e6 {
        m if (144.0..=146.0).contains(&m) => Some(-0.6),
        m if (430.0..=440.0).contains(&m) => Some(-7.6),
        _ => None,
    }
}

/// A number as people type it, also with a comma or a real minus.
fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".").replace('\u{2212}', "-");
    text.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Whether the whole signal lies in one ham band.
fn fits_ham(place: &Place) -> bool {
    let (low, high) = edges(place);
    let inside = |b: &(f64, f64)| (b.0..=b.1).contains(&(low / 1e6)) && high / 1e6 <= b.1;
    HAM.iter().any(inside)
}

pub fn is_ham(hz: f64) -> bool {
    HAM.iter().any(|b| (b.0..=b.1).contains(&(hz / 1e6)))
}

impl Station {
    /// Whether a test is being made at the moment.
    pub fn is_testing(&self) -> bool {
        self.tests.now.is_some()
    }

    /// Whether the microphone is on.
    pub fn is_speaking(&self) -> bool {
        self.is_testing() && self.tests.speaks
    }

    /// Seconds and loudness of the test that is being made.
    pub fn test_now(&self) -> Option<(f64, f32)> {
        let state = self.tests.now.as_ref()?.0.state();
        Some((state.seconds, state.level))
    }

    /// The name of the last test, its length in seconds and where it would have been sent.
    pub fn last_test(&self) -> Option<(String, f64, Place)> {
        let (path, seconds, place) = self.tests.last.as_ref()?;
        Some((name(path), *seconds, *place))
    }

    /// The frequency and the mode of the receiver, or those of FM on 2 m without one.
    pub fn sending_place(&self) -> Place {
        if let Some(place) = self.satellite_place() {
            return place;
        }
        let uplink = self.qo100_downlink().and_then(|_| self.own_uplink());
        match self.receiver() {
            Some(rx) => Place {
                hz: uplink.unwrap_or_else(|| self.sending_to(rx.frequency)),
                mode: rx.mode,
                width: rx.width * 1e3,
            },
            None => {
                let alone = self.tests.alone.unwrap_or(Place {
                    hz: 145.5e6,
                    mode: Mode::Nfm,
                    width: Mode::Nfm.width() * 1e3,
                });
                Place {
                    hz: self.sending_to(alone.hz),
                    ..alone
                }
            }
        }
    }

    /// Whether the screen that is meant works with a satellite that moves.
    fn talks_to_satellite(&self) -> bool {
        self.place() == Screen::Satellites && !crate::qo100::is_it(self.tracked)
    }

    /// Where to send to be heard through the satellite that is followed, with the Doppler shift of now.
    fn satellite_place(&self) -> Option<Place> {
        let rx = self.receiver().filter(|_| self.talks_to_satellite())?;
        let hz = self.send_frequency()?;
        let satellite = &SATELLITES[self.tracked];
        let channel = &satellite.channels[satellite.channel_at(self.listened_mhz())?];
        Some(Place {
            hz,
            mode: channel.mode_to_send(rx.mode),
            width: rx.width * 1e3,
        })
    }

    /// The frequency of the receiver, or that of the last test without one.
    pub fn sending_from(&self) -> f64 {
        match self.receiver() {
            Some(rx) => rx.frequency,
            None => self.tests.alone.map_or(145.5e6, |a| a.hz),
        }
    }

    /// Whether one can choose where to send: only the three columns show it, and QO-100 has its own rule.
    pub fn chooses_way(&self) -> bool {
        self.has_columns() && self.receiver().is_some() && self.qo100_downlink().is_none()
    }

    /// Without a receiver there is nothing to send on the frequency of.
    pub fn sending_way(&self) -> &'static str {
        match self.receiver() {
            _ if !self.has_columns() || self.place() == Screen::Ft8 => SAME,
            None => OTHER,
            Some(_) => self.option(WAY),
        }
    }

    fn sending_to(&self, hz: f64) -> f64 {
        let to = match self.sending_way() {
            REPEATER => {
                let shift = number(self.text(SHIFT)).or(usual_shift(hz));
                hz + shift.unwrap_or(0.0) * 1e6
            }
            OTHER => number(self.text(SEND_MHZ)).map_or(hz, |m| m * 1e6),
            _ => hz,
        };
        // What is being typed is not always a frequency yet.
        if (1e5..=250e9).contains(&to) { to } else { hz }
    }

    pub fn send_there(&mut self, way: &'static str) {
        self.set_option(WAY, way);
        if way == OTHER {
            self.edit(SEND_MHZ);
        }
    }

    /// What the large button does: Morse code in CW and the voice in all others. Again ends it.
    pub fn send_or_stop(&mut self) {
        match self.sending_place().mode == Mode::Cw {
            _ if self.is_testing() && !self.is_speaking() => self.stop_sending(),
            true if !self.is_testing() => self.send_morse(),
            _ => self.toggle_speaking(),
        }
    }

    /// After so many seconds a test ends.
    pub fn longest_test(&self) -> f64 {
        let minutes = self.option(LONGEST).split(' ').next();
        60.0 * minutes.and_then(|n| n.parse().ok()).unwrap_or(3.0)
    }

    /// The mode for a test without a receiver.
    pub fn test_mode(&self) -> Option<Mode> {
        let here = self.screen == Screen::Transmit || self.can_send_here();
        let alone = here && self.receiver().is_none();
        alone.then(|| self.sending_place().mode)
    }

    pub fn set_test_mode(&mut self, mode: Mode) {
        self.tests.alone = Some(Place {
            mode,
            width: mode.width() * 1e3,
            ..self.sending_place()
        });
    }

    /// How much louder the voice becomes: nothing at the left, as it is in the middle, ten times at the right.
    pub fn microphone_gain(&self) -> f32 {
        match self.value(Slider::Microphone) {
            0.0 => 0.0,
            value => 10f32.powf(value / 50.0 - 1.0),
        }
    }

    /// The radio that sends: that of the receiver here, or else the first that can. With its position and how much too
    /// fast its clock runs.
    fn aerial(&self) -> Option<(usize, Aerial, f64)> {
        let here = self.receiver().map(|r| r.device);
        let mut radios: Vec<_> = self.radios.iter().collect();
        radios.sort_by_key(|r| Some(r.device) != here);
        radios.into_iter().find_map(|radio| match &radio.source {
            Source::Live { engine, status, .. } => {
                let ppm = status.settings.correction_ppm;
                Some((radio.device, engine.aerial()?, ppm))
            }
            Source::Sample { .. } => None,
        })
    }

    /// Whether a radio is there that can send.
    pub fn has_transmitter(&self) -> bool {
        self.aerial().is_some()
    }

    /// Whether the next thing that is sent goes on the air.
    pub fn sends_on_air(&self) -> bool {
        self.tests.allowed
    }

    /// Whether Morse code can be made while it is sent, and not only from a whole text.
    pub fn takes_key(&self) -> bool {
        !self.sends_on_air()
            || self
                .aerial()
                .is_none_or(|(_, aerial, _)| aerial.takes_key())
    }

    /// Whether something is on the air now.
    pub fn is_on_air(&self) -> bool {
        self.is_testing() && self.tests.air.is_some()
    }

    /// Whether the own signal arrives without the way through a satellite, which makes it very strong.
    pub fn hears_itself_close(&self) -> bool {
        let far = |air: &Air| self.seen_at(At::On(air.from), |s| s.qo100_downlink().is_some());
        self.is_testing() && self.tests.air.as_ref().is_some_and(|air| !far(air))
    }

    /// The switch [`ON_AIR`].
    pub fn allow_air(&mut self, on: bool) {
        if !on {
            self.tests.allowed = false;
            if let Some((sent, _)) = self.tests.now.as_ref().filter(|_| self.is_on_air()) {
                sent.cut();
            }
            return;
        }
        if self.remote {
            // Somebody has to answer for it.
            return self.say("Sending on the air can only be allowed by hand, in the app");
        }
        if !self.has_transmitter() {
            return self
                .say("Connect a radio that can transmit first, such as a Pluto or a HackRF");
        }
        if let Some(why) = self.aerial().and_then(|(_, aerial, _)| aerial.problem()) {
            return self.say(why);
        }
        if self.text("Callsign").trim().is_empty() {
            return self.say("Enter your callsign in Settings, Station first");
        }
        self.tests.allowed = true;
    }

    /// In dB below all the radio has.
    pub fn power_db(&self) -> f32 {
        (self.value(Slider::Power) / 100.0 - 1.0) * WEAKEST
    }

    pub fn power_words(&self) -> String {
        format!("{:.0} dB", self.power_db() + 0.0).replace('-', "\u{2212}")
    }

    fn lower_power(&mut self, db: f32) {
        let value = self.value(Slider::Power) - db / WEAKEST * 100.0;
        self.set_value(Slider::Power, value.max(0.0));
    }

    /// Where the radio is told to send, so that it comes out at the right place.
    fn sent_hz(&self, place: &Place) -> f64 {
        let through = self.qo100_downlink().is_some();
        let trim = number(self.text(TRIM)).filter(|t| through && t.abs() <= 50e3);
        let hz = place.hz - trim.unwrap_or(0.0);
        if !through && !self.talks_to_satellite() {
            return hz;
        }
        hz - self.converted(true, Used::App, place.hz) + self.link_correction(true)
    }

    /// Why this must not go on the air now. The lock to the beacon is looked at apart, because it may be lost shortly.
    fn air_problem(&self, place: &Place, kind: Option<Kind>) -> Option<String> {
        if self.text("Callsign").trim().is_empty() {
            return Some("Enter your callsign in Settings, Station first".into());
        }
        if self.talks_to_satellite() && self.satellite_place().is_none() {
            return Some("This satellite does not listen to what you hear here".into());
        }
        let on_qo100 = self.qo100_downlink().is_some();
        if self.place() == Screen::Satellites && !self.talks_to_satellite() && !on_qo100 {
            return Some("Tune to the transponder of QO-100 first".into());
        }
        match self.qo100_send_as(kind) {
            Some(Err(why)) => Some(why.into()),
            Some(Ok(_)) => None,
            // The layout can be narrower, never wider.
            None if fits_ham(place) => {
                let (low, high) = edges(place);
                self.may_send(low, high).err()
            }
            None => Some("Outside the ham bands, so nothing is sent".into()),
        }
    }

    /// Whether the frequencies of QO-100 are known exactly now. Yes for everything else.
    fn holds_beacon(&self) -> bool {
        self.qo100_downlink().is_none()
            || self.is_on(crate::qo100::LOCK)
                && self
                    .selected_report()
                    .is_some_and(|r| matches!(r.lock, BeaconLock::Locked(_)))
    }

    /// Sends this as the transmitter here is set, from the receiver of the screen that is meant: into a recording, or on
    /// the air while [`ON_AIR`] is on. Everything that sends in the app goes through here.
    pub fn send_message(&mut self, message: Message) -> Result<(), String> {
        if self.is_testing() {
            return Err("Something is being sent already".into());
        }
        let mut place = self.sending_place();
        let is_key = matches!(&message, Message::Stream(feed) if feed.is_key());
        if is_key || matches!(message, Message::Morse(..)) {
            place.mode = Mode::Cw;
        }
        let (mut way, mut air) = (Way::Recording(self.recordings_folder()), None);
        let mut frequency = place.hz;
        if self.sends_on_air() {
            let gone = "The radio that can transmit is not connected";
            let (device, aerial, correction_ppm) = self.aerial().ok_or(gone)?;
            let kind = kind_of(&message, place.mode);
            if let Some(why) = self.air_problem(&place, kind) {
                return Err(why);
            }
            let hears = aerial.info().duplex || self.receiver().is_none_or(|r| r.device != device);
            if self.qo100_downlink().is_some() && !hears {
                return Err(DEAF.into());
            }
            if !self.holds_beacon() {
                return Err(
                    "Wait until the beacon is locked. Without it nobody knows where you send"
                        .into(),
                );
            }
            if self.against_beacon().1 {
                return Err("LEILA's siren sounds here. Wait until it is quiet".into());
            }
            frequency = self.sent_hz(&place);
            way = Way::Air {
                aerial,
                power_db: self.power_db(),
                correction_ppm,
            };
            air = Some(Air {
                from: self.place(),
                device,
                kind,
                lowered: self.ticks,
                lost: None,
            });
        }
        let speaks = matches!(message, Message::Voice(_));
        let plan = SendPlan {
            way,
            frequency,
            mode: place.mode.demodulation(),
            width: place.width,
            message,
            longest: Duration::from_secs_f64(self.longest_test()),
        };
        let sent = Transmission::start(plan, self.microphone_gain())?;
        (self.tests.speaks, self.tests.air) = (speaks, air);
        self.tests.now = Some((sent, place));
        Ok(())
    }

    /// Ends what is being sent, at once if it is on the air.
    pub fn stop_sending(&mut self) {
        self.forget_queue();
        if let Some((sent, _)) = &self.tests.now {
            match self.tests.air.is_some() {
                true => sent.cut(),
                false => sent.stop(),
            }
        }
    }

    fn send_or_say(&mut self, message: Message) {
        if let Err(e) = self.send_message(message) {
            self.say(e);
        }
    }

    /// Keeps what is on the air at its place, not stronger than allowed, and ends it when something is wrong.
    fn follow_air(&mut self) {
        let Some(air) = &self.tests.air else { return };
        let (from, device, kind) = (air.from, air.device, air.kind);
        if let Err(why) = self.at(At::On(from), |s| s.watch_air(device, kind)) {
            if let Some((sent, _)) = &self.tests.now {
                sent.cut();
            }
            self.say(why);
        }
    }

    fn watch_air(&mut self, device: usize, kind: Option<Kind>) -> Result<(), String> {
        let is_there = |radio: &Radio| match &radio.source {
            Source::Live { engine, .. } => engine.aerial().is_some(),
            Source::Sample { .. } => false,
        };
        if !self.radio(device).is_some_and(is_there) {
            self.tests.allowed = false;
            return Err("The radio is gone, so sending has stopped".into());
        }
        let place = self.sending_place();
        if let Some(why) = self.air_problem(&place, kind) {
            return Err(format!("Sending has stopped. {why}"));
        }
        let (over, siren) = self.against_beacon();
        if siren {
            self.lower_power(AFTER_SIREN);
            self.tests.allowed = false;
            return Err(
                "LEILA says you are too strong. Sending has stopped, and the power is lower now"
                    .into(),
            );
        }
        let (ticks, holds) = (self.ticks, self.holds_beacon());
        let mut lower = false;
        if let Some(air) = &mut self.tests.air {
            match holds {
                true => air.lost = None,
                false if ticks > *air.lost.get_or_insert(ticks) + WITHOUT_BEACON => {
                    return Err("The beacon is lost, so sending has stopped".into());
                }
                false => {}
            }
            lower = over.is_some_and(|o| o > 0.5) && ticks > air.lowered + EASE;
            if lower {
                air.lowered = ticks;
            }
        }
        if lower {
            self.lower_power(STEP_DOWN);
        }
        let (hz, power) = (self.sent_hz(&place), self.power_db());
        if let Some((sent, now)) = &mut self.tests.now {
            now.hz = place.hz;
            sent.set_frequency(hz);
            sent.set_power(power);
        }
        Ok(())
    }

    /// Starts or ends speaking.
    pub fn toggle_speaking(&mut self) {
        if self.is_testing() {
            // The last word may still be on its way.
            if let Some((sent, _)) = &self.tests.now {
                sent.stop();
            }
            return;
        }
        if self.remote {
            // A program must not listen to the room.
            return self.say("The microphone can only be switched on by hand, in the app");
        }
        #[cfg(target_os = "ios")]
        crate::ios::ask_microphone();
        #[cfg(not(target_os = "ios"))]
        self.speak();
    }

    /// Goes on when the microphone may be opened.
    pub fn speak(&mut self) {
        if self.is_testing() {
            return;
        }
        if !self.sends_on_air() {
            // The mode and the frequency of the recording that is heard go on.
            self.tests.alone = Some(self.sending_place());
            self.close_recording();
        }
        let id = self.text(sound::MICROPHONE).to_string();
        self.send_or_say(Message::Voice(Some(id).filter(|id| !id.is_empty())));
        #[cfg(target_os = "ios")]
        if !self.is_testing() {
            self.close_microphone();
        }
    }

    pub fn send_morse(&mut self) {
        match self.fill_in(self.text(TEXT), "CW") {
            Ok(text) => self.send_or_say(Message::Morse(text, self.morse_style())),
            Err(why) => self.say(why),
        }
    }

    /// Receives the last test.
    pub fn hear_test(&mut self) {
        let Some((path, _, place)) = self.tests.last.clone() else {
            return self.say("Make a test first");
        };
        if self.is_testing() {
            return self.say("Something is being sent already");
        }
        // The screen of a satellite would take it for a signal from there.
        self.show(Screen::Transmit);
        if let Err(e) = self.open_recording(&path) {
            return self.say(e);
        }
        if let Some(index) = self.receivers.iter().position(|r| r.device == PLAYED) {
            self.select(index);
            self.tune(place.hz);
            self.set_mode(place.mode);
        }
    }

    /// Runs with every refresh.
    pub fn follow_test(&mut self) {
        self.follow_air();
        let gain = self.microphone_gain();
        let Some((test, place)) = &self.tests.now else {
            return;
        };
        test.set_gain(gain);
        let (state, place) = (test.state(), *place);
        let Some(done) = state.done else { return };
        self.tests.now = None;
        self.tests.air = None;
        #[cfg(target_os = "ios")]
        if self.tests.speaks {
            self.close_microphone();
        }
        match done {
            // It was on the air, and everybody could hear it.
            Ok(None) => {}
            Ok(Some(path)) => {
                self.say(match phone() {
                    true => "The test is recorded. Touch Play to hear it".into(),
                    false => format!("Test recorded, {}. Press Listen to receive it", name(&path)),
                });
                self.tests.last = Some((path, state.seconds, place));
            }
            Err(e) => self.say(e),
        }
    }

    /// The tool of the MCP server. `morse` is the text and the speed.
    pub fn transmit_tool(
        &mut self,
        action: &str,
        morse: (Option<String>, Option<f64>),
        power_db: Option<f64>,
    ) -> Result<Value, String> {
        match action {
            "state" => {}
            "morse" => {
                let text = morse.0.unwrap_or_else(|| self.text(TEXT).to_string());
                let mut style = self.morse_style();
                match morse.1 {
                    Some(speed) if (5.0..=60.0).contains(&speed) => style.speed = speed as f32,
                    Some(_) => return Err("The speed can be 5 to 60 words per minute".into()),
                    None => {}
                }
                self.send_message(Message::Morse(text, style))?;
            }
            "stop" => self.stop_sending(),
            "off" => {
                self.stop_sending();
                self.allow_air(false);
            }
            "power" => {
                let db = power_db.ok_or("power needs power_db")? as f32;
                if !(-WEAKEST..=0.0).contains(&db) {
                    return Err(format!("The power can be {:.0} to 0 dB", -WEAKEST));
                }
                self.set_value(Slider::Power, (db / WEAKEST + 1.0) * 100.0);
            }
            other => {
                return Err(format!(
                    "There is no action \"{other}\". Possible: state, morse, stop, power, off"
                ));
            }
        }
        Ok(self.test_state())
    }

    /// For other programs.
    pub fn test_state(&self) -> Value {
        json!({
            "running": self.is_testing(),
            "last": self.tests.last.as_ref().map(|(path, seconds, place)| json!({
                "file": path, "seconds": seconds, "frequency_hz": place.hz,
            })),
            "on_the_air": self.is_on_air(),
            "allowed_on_the_air": self.sends_on_air(),
            "has_transmitter": self.has_transmitter(),
            "power_db": self.power_db(),
            "frequency_hz": self.sending_place().hz.round(),
            "mode": self.sending_place().mode.label(),
            "verdict": self.sending_verdict(),
        })
    }

    /// What the button for the voice says, what is to be known about it, and how loud the voice is.
    pub fn speak_words(&self) -> (String, &'static str, f32) {
        let state = self.tests.now.as_ref().map(|t| t.0.state());
        let on = self.is_speaking();
        let level = state.as_ref().map_or(0.0, |s| s.level);
        let label = match &state {
            Some(s) => format!("Stop, {:.0} s", s.seconds.floor()),
            _ => self.speak_name().into(),
        };
        let hint = match (on, level) {
            (true, l) if l > 1.0 => "Too loud: turn the microphone down or step back.",
            (true, l) if l < 0.03 => "Nothing is heard. Is it the right microphone?",
            (true, _) => "Good. Press again to stop.",
            _ if self.is_testing() => "Press again to stop.",
            _ if self.sends_on_air() => "Sends your voice on the air.",
            _ => "Records your signal as it would be sent, to listen to it afterwards.",
        };
        (label, hint, level)
    }

    /// What the button for the voice is called.
    pub fn speak_name(&self) -> &'static str {
        match self.sends_on_air() {
            true => "Speak on the air",
            false => "Speak a test",
        }
    }

    /// What the present transmission is called.
    pub fn sending_name(&self) -> &'static str {
        match self.is_on_air() {
            true => "On the air",
            false => "Recording",
        }
    }

    pub fn morse_name(&self) -> &'static str {
        match self.sends_on_air() {
            true => "Morse on the air",
            false => "Test in Morse",
        }
    }

    /// Whether what one says and keys leaves the antenna.
    pub fn air_words(&self) -> &'static str {
        match (self.sends_on_air(), self.has_transmitter()) {
            _ if self.is_on_air() => "You are on the air.",
            (true, true) => "The next thing you send goes on the air.",
            (true, false) => "The radio that can transmit is not connected.",
            (false, true) => "Nothing goes on the air until you switch it on. Tests are recorded.",
            (false, false) => {
                "Nothing goes on the air, tests are recorded. Sending needs a radio that can transmit, such as a Pluto or a HackRF."
            }
        }
    }

    /// The switch and the power, where a radio can transmit.
    fn air_controls(&self, cx: &mut Context<Self>) -> Div {
        let on = self.sends_on_air();
        column()
            .flex_none()
            .gap(px(8.0))
            .when(self.has_transmitter() || on, |d| {
                d.child(
                    row()
                        .gap(px(8.0))
                        .child(
                            button("on air", ON_AIR, on)
                                .on_click(Self::act(cx, |s| s.toggle(ON_AIR))),
                        )
                        .children(self.info(ON_AIR, cx)),
                )
                .child(self.slider_row(
                    "Power",
                    Slider::Power,
                    self.power_words(),
                    cx,
                ))
            })
            .child(dim(self.air_words()))
    }

    /// How loud the voice is, from -40 dB to full scale.
    pub fn speak_meter(&self, level: f32) -> Div {
        let shown = (20.0 * level.max(1e-4).log10() + 40.0) / 40.0;
        let color = if level > 1.0 {
            hue().transmit
        } else {
            hue().slider
        };
        self.meter(shown, shown.clamp(0.0, 1.0), color, 9.0)
    }

    /// The button for the voice with the level below it. Also on the screen of QO-100.
    pub fn speak_controls(&self, cx: &mut Context<Self>) -> Div {
        let on = self.is_speaking();
        let (label, hint, level) = self.speak_words();
        let gain = self.value(Slider::Microphone);
        column()
            .flex_none()
            .gap(px(8.0))
            .child(
                div()
                    .id("speak")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(px(56.0))
                    .rounded(px(theme().radius))
                    .bg(rgb(if on {
                        hue().transmit
                    } else {
                        hue().transmit_ready
                    }))
                    .text_color(rgb(hue().text_strong))
                    .text_size(px(17.0))
                    .font_weight(MEDIUM)
                    .cursor_pointer()
                    .child(label)
                    .on_click(Self::act(cx, Self::toggle_speaking)),
            )
            .child(self.speak_meter(level))
            .child(dim(hint))
            .child(self.slider_row("Mic gain", Slider::Microphone, format!("{gain:.0}%"), cx))
            .child(self.air_controls(cx))
    }

    /// Whether one may send there.
    pub fn sending_verdict(&self) -> String {
        match self.qo100_send() {
            Some(Err(why)) => why.to_string(),
            Some(Ok(_)) => "Allowed by the QO-100 band plan".into(),
            None if is_ham(self.sending_place().hz) => "Inside a ham band".into(),
            None => "Outside the ham bands".into(),
        }
    }

    pub fn transmit(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let place = self.sending_place();
        let verdict = self.sending_verdict();
        let mode = place.mode.label();
        let last = self.tests.last.as_ref();
        self.side("transmit controls", Part::Transmit, "Transmitter", cx)
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(20.0))
                            .line_height(px(26.0))
                            .font_weight(MEDIUM)
                            .child(format!("{} MHz {mode}", mhz(place.hz))),
                    )
                    .child(dim(verdict)),
            )
            .child(rule())
            .child(self.title("Voice", "Speak a test", cx))
            .child(self.speak_controls(cx))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .gap(px(8.0))
                    .child(dim(self.microphone_name()).min_w_0().truncate())
                    .child(
                        button("microphone", "Microphone", false)
                            .flex_none()
                            .on_click(Self::act(cx, |s| s.open_settings("Transmit"))),
                    ),
            )
            .child(rule())
            .child(self.title("Morse code", TEXT, cx))
            .child(self.field(TEXT, "CQ CQ DE YOURCALL K", cx).flex_none())
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(5.0))
                    .child(self.morse_send_speed(Slider::Morse, cx))
                    .child(button("morse", "Send", MAIN).on_click(Self::act(cx, Self::send_morse))),
            )
            .child(rule())
            .child(self.title("Last test", "Last test", cx))
            .child(match last {
                Some((path, seconds, place)) => column()
                    .flex_none()
                    .gap(px(6.0))
                    .child(format!("{} MHz, {seconds:.0} s", mhz(place.hz)))
                    .child(dim(name(path)).min_w_0().truncate())
                    .child(
                        row()
                            .gap(px(5.0))
                            .child(
                                button("listen", "Listen", MAIN)
                                    .on_click(Self::act(cx, Self::hear_test)),
                            )
                            .child(
                                button("folder", "Show in folder", false)
                                    .on_click(Self::act(cx, |s| s.open_recordings = true)),
                            ),
                    ),
                None => dim("None yet"),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_where_repeaters_listen() {
        assert_eq!(usual_shift(145.6e6), Some(-0.6));
        assert_eq!(usual_shift(438.8e6), Some(-7.6));
        assert_eq!(usual_shift(14.2e6), None);
        assert_eq!(number(" \u{2212}0,6 "), Some(-0.6));
        assert_eq!(number("-"), None);
    }

    #[test]
    fn the_whole_signal_stays_in_the_band() {
        let fits = |hz, mode: Mode| {
            fits_ham(&Place {
                hz,
                mode,
                width: mode.width() * 1e3,
            })
        };
        assert!(fits(14.2e6, Mode::Usb) && fits(144.3e6, Mode::Usb));
        assert!(!fits(14.349e6, Mode::Usb) && fits(14.349e6, Mode::Lsb));
        assert!(!fits(7.001e6, Mode::Lsb) && !fits(144.001e6, Mode::Nfm));
        // From the end of one band into nowhere.
        assert!(!fits(7.1e6 - 0.2e6, Mode::Usb));
    }

    #[test]
    fn knows_the_ham_bands() {
        assert!(is_ham(145.5e6) && is_ham(7.1e6) && is_ham(2400.1e6));
        assert!(!is_ham(100e6) && !is_ham(27.2e6) && !is_ham(156.8e6));
    }
}
