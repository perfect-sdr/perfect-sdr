// SPDX-License-Identifier: MPL-2.0

//! What goes on beside the tuning: the radio's own spectrum as a radio of the app. The frequencies of a satellite are in
//! `transceiver/satellite.rs`.

use perfect_sdr_engine::scope;

use super::satellite::{MAIN, SECOND, SUB, SWAPS, XIT};
use super::*;
use crate::config;

/// The switch that shows the spectrum of the radio.
pub const SPECTRUM: &str = "Spectrum of the transceiver";
/// Name of that radio in the app.
const NAME: &str = "transceiver";

/// What the radio does with the frequency on which a satellite is reached.
pub const UPLINK: &str = "Satellite send frequency";
pub const SHOWN: &str = "Only shown";
pub const UPLINKS: &[&str] = &[SHOWN, SECOND, MAIN, SWAPS, SUB, XIT];

#[derive(Default)]
pub struct Beside {
    /// The radio was asked for its spectrum.
    asked: bool,
    /// Its spectrum is a radio of the app now.
    shown: bool,
}

impl Drop for Beside {
    fn drop(&mut self) {
        if self.asked {
            scope::end(NAME);
        }
    }
}

impl Station {
    pub(super) fn follow_beside(&mut self) {
        self.follow_spectrum();
        self.follow_satellite_links();
    }

    /// The place of the radio that shows the spectrum, while it is there.
    pub fn spectrum_radio(&self) -> Option<usize> {
        self.spectrum_place().filter(|d| self.radio(*d).is_some())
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
}
