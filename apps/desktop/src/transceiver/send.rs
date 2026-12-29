// SPDX-License-Identifier: MPL-2.0

//! Transmitting with the transceiver, for everything in the app that has something to send.
//!
//! Nothing is sent before the person switches [`ALLOWED`] on, which is off after every start. The radio is keyed only
//! while something is being sent, and let go when it ends, breaks, takes longer than [`transmit::LONGEST`], or when the
//! app does not answer any more (see `crates/rig`).
//!
//! To send sound: [`Station::send_over`] with a [`Voice`], at 48 kHz, either whole or while it is being made. To send Morse code with the keyer of the radio:
//! [`Station::send_morse_over`]. [`Station::over_state`] tells how far it is and [`Station::stop_over`] ends it.

use std::time::Instant;

use perfect_sdr_engine::{Over, Voice};

use super::setup::{KEYING, VOX};
use super::*;
use crate::sound;

/// The switch that lets the app transmit.
pub const ALLOWED: &str = "Allow transmitting";
/// The sound card that leads to the radio.
pub const SOUND: &str = "Sound to the radio";
pub const SOUND_NAME: &str = "Name of the sound to the radio";
pub const LEVEL: &str = "Level to the radio";
/// Radios with two ways of being keyed listen to the data socket or to the microphone.
pub const DATA_KEY: &str = "Transmit sound from";
const MICROPHONE_KEY: &str = "Microphone";
pub const DATA_KEYS: [&str; 3] = ["By itself", "Data", MICROPHONE_KEY];

/// The radio needs a moment from the key to the full power, in seconds.
const LEAD: f64 = 0.06;
/// It is keyed so long before the sound begins at a given time.
const BEFORE: f64 = 0.25;
/// Something is wrong if it does not transmit after this time.
const PATIENCE: f64 = 4.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    /// The sound card is being opened, or the time has not come yet.
    Opening,
    /// The radio was asked to transmit.
    Keying,
    /// It transmits.
    Sending,
}

/// What is being sent.
pub struct Now {
    /// In a few words, for the screen.
    what: String,
    /// `None` while only the key is held: the radio takes its own microphone.
    over: Option<Over>,
    /// Seconds since 1970 at which the sound has to begin.
    at: Option<f64>,
    phase: Phase,
    since: Instant,
    began: Option<Instant>,
}

/// How far a transmission is.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub what: String,
    pub on_air: bool,
    pub seconds: f64,
    /// `None` if nobody knows how long it takes.
    pub total: Option<f64>,
    /// The loudness, 1 is full scale.
    pub level: f32,
}

impl Station {
    /// Whether the transceiver could transmit now, or why not.
    pub fn can_send_over(&self) -> Result<(), String> {
        let status = &self.transceiver.status;
        if !self.is_on(SWITCH) || status.connection != Connection::Connected {
            return Err("The transceiver is not connected".into());
        }
        if self.option(WAY) == distant::STATION {
            return Err(
                "The remote station sends by itself. Use the transmitter on the screen Listen"
                    .into(),
            );
        }
        if !status.portrait.keys {
            return Err("This radio cannot transmit".into());
        }
        if !self.is_on(ALLOWED) {
            return Err("Switch on Allow transmitting first".into());
        }
        self.transceiver_may_send()?;
        if self.is_over() {
            return Err("Something else is being sent".into());
        }
        Ok(())
    }

    /// Whether the app transmits, or is about to.
    pub fn is_over(&self) -> bool {
        self.is_keying() || self.transceiver.now.is_some() || self.transceiver.status.morse_left > 0
    }

    /// Sends sound. With `at`, in seconds since 1970, the first sample leaves at that time and the radio is keyed a
    /// little before; otherwise it begins at once.
    pub fn send_over(
        &mut self,
        what: impl Into<String>,
        voice: Voice,
        at: Option<f64>,
    ) -> Result<(), String> {
        self.can_send_over()?;
        let card = self.sound_to_radio().to_string();
        if card.is_empty() {
            return Err(
                "Choose the sound card of the radio in the settings, at Sound to the radio".into(),
            );
        }
        let gain = match matches!(voice, Voice::Microphone(_)) {
            true => self.microphone_gain(),
            false => 1.0,
        };
        let gain = gain * self.value(Slider::Radio) / 100.0;
        self.transceiver.now = Some(Now {
            what: what.into(),
            over: Some(Over::open(&card, voice, gain)),
            at,
            phase: Phase::Opening,
            since: Instant::now(),
            began: None,
        });
        Ok(())
    }

    /// Sends what is said into the microphone of this device, until [`Self::stop_over`].
    pub fn speak_over(&mut self) -> Result<(), String> {
        if self.remote {
            // A program must not listen to the room.
            return Err("The microphone can only be switched on by hand, in the app".into());
        }
        let id = Some(self.text(sound::MICROPHONE).to_string()).filter(|id| !id.is_empty());
        self.send_over("Voice", Voice::Microphone(id), None)
    }

    /// Holds the key while the radio listens to its own microphone, or lets it go.
    pub fn key_over(&mut self, on: bool) -> Result<(), String> {
        if !on {
            self.stop_over();
            return Ok(());
        }
        self.hold_key("Key", false)
    }

    /// Holds the key for a program that sends its own sound to the radio.
    pub(super) fn key_for_program(&mut self, sound: bool) -> Result<(), String> {
        // It asks for the key itself, so VOX is not left to do it.
        let sound = sound && self.option(KEYING) != VOX;
        self.hold_key("Another program", sound)
    }

    fn hold_key(&mut self, what: &str, sound: bool) -> Result<(), String> {
        self.can_send_over()?;
        self.ask_to_key(sound)?;
        self.transceiver.now = Some(Now {
            what: what.into(),
            over: None,
            at: None,
            phase: Phase::Keying,
            since: Instant::now(),
            began: None,
        });
        Ok(())
    }

    /// Lets the radio send this text in Morse code. More can be added while it sends.
    pub fn send_morse_over(&mut self, text: &str) -> Result<(), String> {
        if self.transceiver.now.is_some() || self.transceiver.status.morse_left == 0 {
            self.can_send_over()?;
        }
        if let Some(done) = self.morse_for_satellite(text) {
            return done;
        }
        let Some((_, rig)) = &self.transceiver.rig else {
            return Err("The transceiver is not connected".into());
        };
        rig.send_morse(text)
    }

    /// Ends whatever is being sent, at once.
    pub fn stop_over(&mut self) {
        self.stop_keyer();
        self.forget_waiting();
        self.transceiver.now = None;
        if let Some((_, rig)) = &self.transceiver.rig {
            rig.stop_sending();
        }
    }

    pub fn over_state(&self) -> Option<Progress> {
        self.transceiver.progress.clone()
    }

    pub(super) fn ask_to_key(&self, sound: bool) -> Result<(), String> {
        if let Some(done) = self.key_for_satellite(sound) {
            return done;
        }
        if sound && self.is_keyed_by_sound() {
            return Ok(());
        }
        let rig = self.transceiver.rig.as_ref();
        let (_, rig) = rig.ok_or("The transceiver is not connected")?;
        rig.key(true, sound && self.option(DATA_KEY) != MICROPHONE_KEY)
    }

    /// The radio hears its sound card and keys itself. Over its cable there is no sound before the key.
    fn is_keyed_by_sound(&self) -> bool {
        self.option(KEYING) == VOX && self.sound_to_radio() != cable::ID
    }

    /// Runs all the time, after the status was read.
    pub(super) fn follow_over(&mut self) {
        let longest = self.longest_test();
        let allowed = self.is_on(ALLOWED);
        if let Some((_, rig)) = &self.transceiver.rig {
            rig.allow_sending(allowed);
            rig.set_longest(std::time::Duration::from_secs_f64(longest));
        }
        let Some(mut now) = self.transceiver.now.take() else {
            let left = self.transceiver.status.morse_left;
            if left > 0
                && let Err(e) = self.transceiver_may_send()
            {
                self.stop_over();
                self.say(e);
                return;
            }
            self.transceiver.progress = (left > 0).then(|| Progress {
                what: format!("Morse code, {left} characters left"),
                on_air: true,
                seconds: 0.0,
                total: None,
                level: 0.0,
            });
            return;
        };
        match self.step_over(&mut now, allowed, longest) {
            Ok(true) => {
                let state = now.over.as_ref().map(|o| o.state()).unwrap_or_default();
                let began = now.began.map_or(0.0, |b| b.elapsed().as_secs_f64());
                self.transceiver.progress = Some(Progress {
                    what: now.what.clone(),
                    on_air: now.phase == Phase::Sending,
                    seconds: if state.ready { state.seconds } else { began },
                    total: state.total,
                    level: state.level,
                });
                self.transceiver.now = Some(now);
            }
            done => {
                self.stop_over();
                self.transceiver.progress = None;
                if let Err(e) = done {
                    self.say(e);
                }
            }
        }
    }

    /// Goes on with a transmission. Returns false when it is finished.
    fn step_over(&self, now: &mut Now, allowed: bool, longest: f64) -> Result<bool, String> {
        let status = &self.transceiver.status;
        if status.connection != Connection::Connected {
            return Err("The transceiver is gone, so sending has ended".into());
        }
        if !allowed {
            return Err("Transmitting was switched off".into());
        }
        // Somebody may have turned the dial.
        self.transceiver_may_send()?;
        let sound = now.over.as_ref().map(|o| o.state());
        if let Some(problem) = sound.as_ref().and_then(|s| s.problem.clone()) {
            return Err(problem);
        }
        let by_sound = self.is_keyed_by_sound() && now.over.is_some();
        let waited = now.since.elapsed().as_secs_f64();
        match now.phase {
            Phase::Opening => {
                let ready = sound.as_ref().is_some_and(|s| s.ready);
                let left = now.at.map_or(0.0, |at| at - crate::station::now());
                if ready && left <= BEFORE {
                    self.ask_to_key(true)?;
                    (now.phase, now.since) = (Phase::Keying, Instant::now());
                } else if !ready && waited > PATIENCE {
                    return Err("The sound card of the radio does not answer".into());
                }
            }
            Phase::Keying => {
                let left = now.at.map_or(0.0, |at| at - crate::station::now());
                if (status.keyed || by_sound) && waited >= LEAD && left <= 0.0 {
                    if let Some(over) = &now.over {
                        over.begin();
                    }
                    (now.phase, now.began) = (Phase::Sending, Some(Instant::now()));
                } else if !status.keyed && !by_sound && waited > PATIENCE {
                    return Err("The radio does not transmit".into());
                }
            }
            Phase::Sending => {
                if sound.is_some_and(|s| s.done) {
                    return Ok(false);
                }
                let began = now.began.map_or(0.0, |b| b.elapsed().as_secs_f64());
                if began > longest {
                    return Err("The longest time for a transmission is over".into());
                }
                if !status.keyed && !by_sound {
                    return Err(match self.transceiver.said.clone() {
                        Some(reason) => reason,
                        None => "The radio has stopped transmitting".into(),
                    });
                }
            }
        }
        Ok(true)
    }
}
