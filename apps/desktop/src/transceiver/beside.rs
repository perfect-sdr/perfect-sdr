// SPDX-License-Identifier: MPL-2.0

//! What goes on beside the tuning: the radio's own spectrum as a radio of the app. The frequencies of a satellite are in
//! `transceiver/satellite.rs`.

use perfect_sdr_engine::scope;

use super::satellite::{MAIN, SECOND, SUB, SWAPS, XIT};
use super::*;
use crate::config;

/// The switch that shows the spectrum of the radio.
pub const SPECTRUM: &str = "Spectrum of the transceiver";
/// The same for its second receiver.
pub const SUB_SPECTRUM: &str = "Spectrum of the second receiver";
pub const SPECTRA: [&str; 2] = [SPECTRUM, SUB_SPECTRUM];
/// Names of those radios in the app. Those of further transceivers have a number behind it.
const NAMES: [&str; 2] = ["transceiver", "second receiver"];
/// The control that lets a radio send both.
const BOTH: &str = "scope_dual";
/// The frequency of the second receiver, by its names.
const SUB_DIAL: &str = "sub";
const SECOND_DIAL: &str = "b";

/// What the radio does with the frequency on which a satellite is reached.
pub const UPLINK: &str = "Satellite send frequency";
pub const SHOWN: &str = "Only shown";
pub const UPLINKS: &[&str] = &[SHOWN, SECOND, MAIN, SWAPS, SUB, XIT];

/// One of the two spectra a radio can have.
#[derive(Default)]
struct View {
    /// Under which name it is in the app.
    name: String,
    /// The radio was asked for it.
    asked: bool,
    /// It is a radio of the app now.
    shown: bool,
}

/// The spectrum of the main receiver, and of the second one.
#[derive(Default)]
pub struct Beside([View; 2]);

impl Drop for View {
    fn drop(&mut self) {
        if self.asked {
            scope::end(&self.name);
        }
    }
}

impl Station {
    pub(super) fn follow_beside(&mut self) {
        for which in 0..SPECTRA.len() {
            self.follow_spectrum(which);
        }
        self.follow_satellite_links();
    }

    /// The place of the radio that shows one of [`SPECTRA`], while it is there.
    pub fn spectrum_radio(&self, which: usize) -> Option<usize> {
        self.spectrum_place(which)
            .filter(|d| self.radio(*d).is_some())
    }

    fn spectrum_name(&self, which: usize) -> String {
        let name = NAMES[which];
        match self.garage.number() {
            0 | 1 => name.into(),
            more => format!("{name} {more}"),
        }
    }

    fn spectrum_place(&self, which: usize) -> Option<usize> {
        let address = scope::address(&self.spectrum_name(which));
        (0..ADDRESSES.len()).find(|d| config::is_same(self.address(*d), &address))
    }

    fn follow_spectrum(&mut self, which: usize) {
        let status = &self.transceiver.status;
        let (connected, able) = (
            status.connection == Connection::Connected,
            [status.portrait.spectrum, status.portrait.sub_spectrum][which],
        );
        if !self.is_on(SPECTRA[which]) {
            let view = &mut self.transceiver.beside.0[which];
            view.shown = false;
            if std::mem::take(&mut view.asked) {
                self.ask_for_spectrum();
                self.leave_spectrum(which);
            }
            return;
        }
        if !connected {
            // It has to be asked again after a break.
            self.transceiver.beside.0[which].asked = false;
            return;
        }
        if !able {
            self.toggle(SPECTRA[which]);
            return self.say(match which {
                0 => "This radio does not send its spectrum",
                _ => "This radio does not send the spectrum of a second receiver",
            });
        }
        if !self.transceiver.beside.0[which].asked {
            let name = self.spectrum_name(which);
            self.transceiver.beside.0[which] = View {
                name,
                asked: self.ask_for_spectrum(),
                shown: false,
            };
        }
        let Some((_, rig)) = &self.transceiver.rig else {
            return;
        };
        let sweep = match which {
            0 => rig.take_sweep(),
            _ => rig.take_sub_sweep(),
        };
        let Some(sweep) = sweep else {
            return;
        };
        let name = self.spectrum_name(which);
        scope::feed(&name, sweep.from, sweep.to, sweep.levels);
        let there = self.spectrum_radio(which).is_some();
        if !self.transceiver.beside.0[which].shown {
            self.transceiver.beside.0[which].shown = true;
            if !there {
                self.prepare_spectrum(which);
                self.connect_address(&scope::address(&name));
                let place = self.spectrum_place(which);
                let new = self.receivers.iter_mut();
                // There is nothing but noise in it. The radio itself is heard.
                new.filter(|r| Some(r.device) == place)
                    .for_each(|r| r.muted = true);
            }
        } else if !there {
            // Somebody has closed it.
            self.toggle(SPECTRA[which]);
        }
    }

    /// Tells the radio whether anybody looks at a spectrum. For the second one it has to send both.
    fn ask_for_spectrum(&self) -> bool {
        let [main, sub] = SPECTRA.map(|s| self.is_on(s));
        let Some((_, rig)) = &self.transceiver.rig else {
            return false;
        };
        if self.rig_control(BOTH).is_some() && sub {
            let _ = rig.set(BOTH, 1.0);
        }
        rig.show_spectrum(main || sub).is_ok()
    }

    /// Its receiver begins where the transceiver is. Otherwise a transceiver that follows would jump.
    fn prepare_spectrum(&mut self, which: usize) {
        let free = |d: &usize| self.radio(*d).is_none() && self.address(*d).is_empty();
        let place = self.spectrum_place(which);
        let place = place.or_else(|| (0..ADDRESSES.len()).find(free));
        let (Some(device), Some(there)) = (place, self.transceiver.there()) else {
            return;
        };
        let second = [SUB_DIAL, SECOND_DIAL]
            .into_iter()
            .find_map(|name| self.rig_value(name));
        let address = scope::address(&self.spectrum_name(which));
        self.texts.insert(ADDRESSES[device], address);
        let settings = &mut self.config.radios[device];
        settings.frequency = match which {
            0 => there.hz,
            _ => second.unwrap_or(there.hz),
        };
        if let Some(mode) = there.mode {
            settings.mode = mode.demodulation();
        }
    }

    /// Takes the radio with the spectrum away, also out of the list of known radios.
    fn leave_spectrum(&mut self, which: usize) {
        let Some(device) = self.spectrum_place(which) else {
            return;
        };
        self.disconnect(device);
        self.config.radios[device] = Default::default();
        self.texts.insert(ADDRESSES[device], String::new());
        self.unsaved = true;
    }
}
