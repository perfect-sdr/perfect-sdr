// SPDX-License-Identifier: MPL-2.0

//! Antenna tuners, amplifiers and antenna switches beside the radio, see `crates/rig/src/shack.rs`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use perfect_sdr_cluster::{BANDS, band_at};
use perfect_sdr_rig::shack::{self, Beside, Device, Sort, Spot, State};

use super::super::*;
use crate::config;
use crate::themes::keep;

/// The switch that connects them.
pub const SWITCH: &str = "Connect devices";
pub const TELLS: &str = "Tell devices the band";
pub const CHOOSES: &str = "Choose the antenna by band";
pub const ANTENNAS: &str = "Antennas by band";
pub const NONE: &str = "None";

/// One device of each sort.
pub struct Slot {
    pub name: &'static str,
    pub model: &'static str,
    pub address: &'static str,
    pub sort: Sort,
}

pub const SLOTS: [Slot; 3] = [
    Slot {
        name: "Antenna tuner beside the radio",
        model: "Tuner model",
        address: "Tuner address",
        sort: Sort::Tuner,
    },
    Slot {
        name: "Amplifier beside the radio",
        model: "Amplifier model",
        address: "Amplifier address",
        sort: Sort::Amplifier,
    },
    Slot {
        name: "Antenna switch beside the radio",
        model: "Antenna switch model",
        address: "Antenna switch address",
        sort: Sort::Switch,
    },
];

type Wanted = (String, String);

#[derive(Default)]
struct One {
    beside: Option<(Wanted, Beside)>,
    state: State,
    told: Option<Spot>,
}

#[derive(Default)]
pub struct Devices {
    all: [One; 3],
    /// The band the antenna was chosen for.
    band: Option<String>,
    read: Option<(Instant, Vec<Arc<Device>>)>,
}

/// Where a person can put files for devices that the app does not know.
fn folder() -> Option<PathBuf> {
    Some(config::folder()?.join("devices"))
}

fn own() -> Vec<Arc<Device>> {
    folder()
        .map(|f| shack::devices_in(&f).0)
        .unwrap_or_default()
}

/// The names of the devices of a sort.
pub fn models(slot: &Slot) -> Vec<&'static str> {
    let own = own();
    let all = own.iter().chain(shack::devices());
    let mut names: Vec<&'static str> = all
        .filter(|d| d.sort == slot.sort)
        .map(|d| keep(&d.title()))
        .collect();
    names.sort_unstable();
    names.dedup();
    names.insert(0, NONE);
    names
}

/// The antenna for a band in a text such as `80 m 1, 20 m 2`.
fn antenna_for(text: &str, band: &str) -> Option<String> {
    let squeeze = |t: &str| t.replace([' ', '='], "").to_lowercase();
    text.split([',', ';']).find_map(|part| {
        let part = part.trim().replace('=', " ");
        let (name, antenna) = part.rsplit_once(' ')?;
        (squeeze(name) == squeeze(band)).then(|| antenna.trim().to_string())
    })
}

impl Station {
    fn device_named(&mut self, title: &str) -> Option<Arc<Device>> {
        let read = &mut self.tools.devices.read;
        if read
            .as_ref()
            .is_none_or(|r| r.0.elapsed() > Duration::from_secs(3))
        {
            *read = Some((Instant::now(), own()));
        }
        let own = read.iter().flat_map(|r| &r.1);
        own.chain(shack::devices())
            .find(|d| d.title() == title)
            .cloned()
    }

    pub(super) fn follow_devices(&mut self) {
        let on = self.is_on(SWITCH);
        for (i, slot) in SLOTS.iter().enumerate() {
            let title = self.option(slot.model).to_string();
            let address = self.text(slot.address).trim().to_string();
            // Not again and again while it is being typed.
            if self.editing == Some(slot.address) {
                continue;
            }
            let wanted = (on && title != NONE && !address.is_empty()).then_some((title, address));
            let there = self.tools.devices.all[i].beside.as_ref().map(|b| &b.0);
            if there != wanted.as_ref() {
                let device = wanted.as_ref().and_then(|w| self.device_named(&w.0));
                self.tools.devices.all[i] = One {
                    beside: wanted.zip(device).map(|(wanted, device)| {
                        let beside = Beside::connect(device, wanted.1.clone(), None);
                        (wanted, beside)
                    }),
                    ..Default::default()
                };
                self.tools.devices.band = None;
            }
            let one = &mut self.tools.devices.all[i];
            let Some((_, beside)) = &one.beside else {
                continue;
            };
            one.state = beside.state();
            if one.state.connection != Connection::Connected {
                one.told = None;
            }
            if let Some(said) = beside.take_rejected() {
                self.say(said);
            }
        }
        // Nothing is switched while there is power on it.
        if on && !self.transceiver.status.sending && !self.is_over() && !self.roams() {
            self.tell_devices();
        }
    }

    /// Where the radio is, or the receiver without one.
    fn device_spot(&self) -> Option<Spot> {
        let there = self.transceiver.there().map(|t| t.hz);
        let hz = there.or_else(|| Some(self.on_air(self.receiver()?)))?;
        let band = band_at(hz).map_or(String::new(), |b| BANDS[b].name.to_string());
        Some(Spot { hz, band })
    }

    fn tell_devices(&mut self) {
        let Some(spot) = self.device_spot() else {
            return;
        };
        if self.is_on(TELLS) {
            for one in &mut self.tools.devices.all {
                // Small steps do not matter to a tuner.
                let is_new = one
                    .told
                    .as_ref()
                    .is_none_or(|t| t.band != spot.band || (t.hz - spot.hz).abs() >= 5e3);
                if let Some((_, beside)) = &one.beside
                    && one.state.connection == Connection::Connected
                    && is_new
                {
                    beside.tell(&spot);
                    one.told = Some(spot.clone());
                }
            }
        }
        if !self.is_on(CHOOSES)
            || spot.band.is_empty()
            || self.tools.devices.band.as_ref() == Some(&spot.band)
        {
            return;
        }
        let antenna = antenna_for(self.text(ANTENNAS), &spot.band);
        // The switch goes first, then whatever else has several antennas.
        let slot = [2, 1, 0].into_iter().find(|i| {
            let one = &self.tools.devices.all[*i];
            one.state.connection == Connection::Connected
                && one
                    .beside
                    .as_ref()
                    .is_some_and(|b| b.1.device.action("antenna").is_some())
        });
        let Some(slot) = slot else { return };
        self.tools.devices.band = Some(spot.band);
        if let Some(antenna) = antenna {
            let done = self.act_beside(slot, "antenna", Some(&antenna));
            self.or_say(done);
        }
    }

    pub fn device_beside(&self, slot: usize) -> Option<(&Device, &State)> {
        let one = self.tools.devices.all.get(slot)?;
        Some((&one.beside.as_ref()?.1.device, &one.state))
    }

    /// Whether a value of a device has this code now.
    pub(super) fn device_says(&self, slot: usize, name: &str, code: &str) -> bool {
        self.device_beside(slot).is_some_and(|(_, state)| {
            state
                .readings
                .iter()
                .any(|r| r.name == name && r.code == code)
        })
    }

    /// Lets a device do something.
    pub fn act_beside(
        &mut self,
        slot: usize,
        name: &str,
        choice: Option<&str>,
    ) -> Result<(), String> {
        let one = self.tools.devices.all.get(slot);
        let one = one.and_then(|o| o.beside.as_ref());
        let (_, beside) = one.ok_or("This device is not connected")?;
        let transmits = beside.device.action(name).is_some_and(|a| a.transmits);
        // Many tuners key the radio by themselves.
        if transmits && !self.is_on(send::ALLOWED) {
            return Err("Switch on Allow transmitting first".into());
        }
        if transmits {
            self.transceiver_may_send()?;
        }
        if name == "antenna" && self.transceiver.status.sending {
            return Err("The radio transmits at the moment".into());
        }
        beside.act(name, choice)
    }

    pub fn device_words(&self, slot: usize) -> String {
        if self.option(SLOTS[slot].model) == NONE {
            return "None chosen".into();
        }
        if !self.is_on(SWITCH) {
            return "Not connected".into();
        }
        let Some((_, state)) = self.device_beside(slot) else {
            return "Type its address first".into();
        };
        match &state.connection {
            Connection::Connecting => "Connecting".into(),
            Connection::Connected => "Connected".into(),
            Connection::Retrying(reason) => format!("Trying again: {reason}"),
            Connection::Refused(reason) => reason.clone(),
        }
    }

    pub(super) fn devices_state(&self) -> Value {
        let one = |i: usize| {
            let mut about = json!({
                "device": SLOTS[i].name,
                "model": self.option(SLOTS[i].model),
                "status": self.device_words(i),
            });
            if let Some((device, state)) = self.device_beside(i) {
                let all = device.actions.iter().filter(|a| !a.is_told());
                about["actions"] = all
                    .map(|a| {
                        let choices: Vec<_> = a.choices.iter().map(|c| &c.1).collect();
                        json!({"name": a.name, "label": a.label, "choices": choices})
                    })
                    .collect();
                about["values"] = state
                    .readings
                    .iter()
                    .map(|r| (r.name.clone(), json!(r.text)))
                    .collect::<serde_json::Map<_, _>>()
                    .into();
            }
            about
        };
        json!([one(0), one(1), one(2)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antennas_are_found_by_band() {
        let text = "80 m 1, 40m=1; 20 m 2,70cm = 4";
        for (band, antenna) in [("80 m", "1"), ("40 m", "1"), ("20 m", "2"), ("70 cm", "4")] {
            assert_eq!(antenna_for(text, band).as_deref(), Some(antenna), "{band}");
        }
        assert_eq!(antenna_for(text, "15 m"), None);
        assert_eq!(antenna_for("", "15 m"), None);
    }

    #[test]
    fn every_device_can_be_chosen() {
        let count: usize = SLOTS.iter().map(|s| models(s).len() - 1).sum();
        assert_eq!(count, shack::devices().len());
    }
}
