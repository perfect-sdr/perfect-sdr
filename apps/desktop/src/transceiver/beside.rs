// SPDX-License-Identifier: MPL-2.0

//! What goes on beside the tuning: the radio's own spectrum as a radio of the app, and the send frequency of a
//! satellite.

use perfect_sdr_engine::scope;

use super::*;
use crate::choice::At;
use crate::config;

/// The switch that shows the spectrum of the radio.
pub const SPECTRUM: &str = "Spectrum of the transceiver";
/// Name of that radio in the app.
const NAME: &str = "transceiver";

/// What the radio does with the frequency on which a satellite is reached.
pub const UPLINK: &str = "Satellite send frequency";
pub const SHOWN: &str = "Only shown";
const SECOND: &str = "Second frequency";
const MAIN: &str = "Main frequency";
pub const UPLINKS: &[&str] = &[SHOWN, SECOND, MAIN];

/// A smaller change is not worth a word to the radio, in Hz.
const FINE: f64 = 10.0;

#[derive(Default)]
pub struct Beside {
    /// The radio was asked for its spectrum.
    asked: bool,
    /// Its spectrum is a radio of the app now.
    shown: bool,
    /// The send frequency the radio got last.
    sent: Option<f64>,
    /// The main frequency before the satellite came.
    before: Option<f64>,
    /// Split was switched on for the satellite.
    split: bool,
}

impl Drop for Beside {
    fn drop(&mut self) {
        if self.asked {
            scope::end(NAME);
        }
    }
}

impl Station {
    /// Whether the satellite decides about the main frequency of the radio at the moment.
    pub(super) fn is_sending_to_satellite(&self) -> bool {
        self.transceiver.beside.sent.is_some() && self.option(UPLINK) == MAIN
    }

    pub(super) fn follow_beside(&mut self) {
        self.follow_spectrum();
        self.follow_uplink();
    }

    fn spectrum_place(&self) -> Option<usize> {
        let address = scope::address(NAME);
        (0..ADDRESSES.len()).find(|d| config::is_same(self.address(*d), &address))
    }

    fn follow_spectrum(&mut self) {
        let status = &self.transceiver.status;
        let (connected, able) = (
            status.connection == Connection::Connected,
            status.portrait.spectrum,
        );
        if !self.is_on(SPECTRUM) {
            if std::mem::take(&mut self.transceiver.beside.asked) {
                if let Some((_, rig)) = &self.transceiver.rig {
                    let _ = rig.show_spectrum(false);
                }
                self.transceiver.beside.shown = false;
                self.leave_spectrum();
            }
            return;
        }
        if !connected {
            // It has to be asked again after a break.
            self.transceiver.beside.asked = false;
            return;
        }
        if !able {
            self.toggle(SPECTRUM);
            return self.say("This radio does not send its spectrum");
        }
        let Some((_, rig)) = &self.transceiver.rig else {
            return;
        };
        if !self.transceiver.beside.asked {
            self.transceiver.beside.asked = rig.show_spectrum(true).is_ok();
        }
        let Some(sweep) = rig.take_sweep() else {
            return;
        };
        scope::feed(NAME, sweep.from, sweep.to, sweep.levels);
        let place = self.spectrum_place();
        let there = place.is_some_and(|d| self.radio(d).is_some());
        if !self.transceiver.beside.shown {
            self.transceiver.beside.shown = true;
            if !there {
                self.prepare_spectrum();
                self.connect_address(&scope::address(NAME));
                let place = self.spectrum_place();
                let new = self.receivers.iter_mut();
                // There is nothing but noise in it. The radio itself is heard.
                new.filter(|r| Some(r.device) == place)
                    .for_each(|r| r.muted = true);
            }
        } else if !there {
            // Somebody has closed it.
            self.toggle(SPECTRUM);
        }
    }

    /// Its receiver begins where the transceiver is. Otherwise a transceiver that follows would jump.
    fn prepare_spectrum(&mut self) {
        let free = |d: &usize| self.radio(*d).is_none() && self.address(*d).is_empty();
        let place = self.spectrum_place();
        let place = place.or_else(|| (0..ADDRESSES.len()).find(free));
        let (Some(device), Some(there)) = (place, self.transceiver.there()) else {
            return;
        };
        self.texts.insert(ADDRESSES[device], scope::address(NAME));
        let settings = &mut self.config.radios[device];
        settings.frequency = there.hz;
        if let Some(mode) = there.mode {
            settings.mode = mode.demodulation();
        }
    }

    /// Takes the radio with the spectrum away, also out of the list of known radios.
    fn leave_spectrum(&mut self) {
        let Some(device) = self.spectrum_place() else {
            return;
        };
        self.disconnect(device);
        self.config.radios[device] = Default::default();
        self.texts.insert(ADDRESSES[device], String::new());
        self.unsaved = true;
    }

    /// Where to send, with the Doppler shift, while the followed satellite is above the horizon.
    fn uplink_now(&mut self) -> Option<f64> {
        if self.option(UPLINK) == SHOWN {
            return None;
        }
        self.at(At::On(Screen::Satellites), |s| {
            let up = s.sky.is_up(s.tracked, now());
            s.send_frequency().filter(|_| up)
        })
    }

    fn follow_uplink(&mut self) {
        let wanted = self.uplink_now();
        if self.transceiver.status.connection != Connection::Connected {
            return;
        }
        let second = self.option(UPLINK) == SECOND;
        let split = self.transceiver.status.values.get("split").copied();
        let Some((_, rig)) = &self.transceiver.rig else {
            return;
        };
        let beside = &mut self.transceiver.beside;
        let Some(hz) = wanted.map(f64::round) else {
            // The pass is over.
            beside.sent = None;
            if std::mem::take(&mut beside.split) {
                let _ = rig.set("split", 0.0);
            }
            if let Some(hz) = beside.before.take() {
                rig.set_frequency(hz);
            }
            return;
        };
        if !self.transceiver.status.settled
            || beside.sent.is_some_and(|sent| (sent - hz).abs() < FINE)
        {
            return;
        }
        let first = beside.sent.replace(hz).is_none();
        if !second {
            if first {
                beside.before = self.transceiver.status.frequency;
            }
            rig.set_frequency(hz);
            return;
        }
        let done = rig.set("b", hz);
        if first && split == Some(0.0) {
            beside.split = rig.set("split", 1.0).is_ok();
        }
        if first && let Err(e) = done {
            self.say(format!("The satellite cannot be followed: {e}"));
        }
    }
}
