// SPDX-License-Identifier: MPL-2.0

//! The controls of a transceiver at a remote station, which look here like those of one beside the computer.
//!
//! The line to the station carries them beside the sound, see `Far` in `crates/rig`. Sending has a way of its own there: like with
//! every other radio of a station, and only while the person at the station allows it.

use std::collections::BTreeMap;

use perfect_sdr_engine::is_remote;
use perfect_sdr_rig::Far;

use super::*;
use crate::sharing;

/// The way to a transceiver that is at a station.
pub const STATION: &str = "Remote station";

struct Line {
    rig: Rc<Rig>,
    far: Far,
    /// The number of the line that the news come from.
    number: u64,
    /// It was offered to the person once.
    offered: bool,
}

/// The transceivers of all stations in use, by the place of the radio.
#[derive(Default)]
pub struct Rigs {
    lines: BTreeMap<usize, Line>,
    /// The page Transceiver was changed to the station by itself. This was chosen there before.
    before: Option<&'static str>,
}

impl Station {
    pub(super) fn station_rig(&self, device: usize) -> Option<Rc<Rig>> {
        Some(self.distant.rigs.lines.get(&device)?.rig.clone())
    }

    /// Whether the station of this radio lets its transceiver be controlled.
    pub fn has_station_rig(&self, device: usize) -> bool {
        let line = self.distant.rigs.lines.get(&device);
        line.is_some_and(|l| l.rig.status().connection == Connection::Connected)
    }

    /// Which transceiver the page Transceiver means, or what is missing.
    pub(super) fn wanted_transceiver(&self) -> Result<Which, String> {
        if self.option(WAY) != STATION {
            if self.distant.sharing.has_transceiver() {
                return Err("The transceiver is shared with your other devices now".into());
            }
            return Ok(Which::Here(
                self.transceiver_address()?,
                self.transceiver_keying(),
                self.tuning()?,
            ));
        }
        let selected = self.current().map(|r| r.device);
        let selected = selected.filter(|d| self.has_station_rig(*d));
        // It stays while the line is broken for a moment.
        let now = match &self.transceiver.rig {
            Some((Which::Station(device), _)) => Some(*device),
            _ => None,
        };
        let now = now.filter(|d| self.distant.rigs.lines.contains_key(d));
        let first = || self.distant.rigs.lines.keys().next().copied();
        let device = selected.or(now).or_else(first);
        device
            .map(Which::Station)
            .ok_or("No remote station with a transceiver is connected".into())
    }

    /// Whether the selected receiver is the transceiver itself, at its station.
    pub(super) fn is_one_radio(&self) -> bool {
        let selected = self.current().map(|r| r.device);
        match &self.transceiver.rig {
            Some((Which::Station(device), _)) => selected == Some(*device),
            _ => false,
        }
    }

    /// Carries what the stations and the person say. Runs with every refresh.
    pub fn follow_station_rigs(&mut self) {
        let mut there = Vec::new();
        for radio in &self.radios {
            let Source::Live { engine, .. } = &radio.source else {
                continue;
            };
            if !is_remote(self.address(radio.device)) {
                continue;
            }
            there.push(radio.device);
            let (number, news) = engine.take_rig_news();
            let lines = &mut self.distant.rigs.lines;
            if news.is_empty() && !lines.contains_key(&radio.device) {
                continue;
            }
            let line = lines.entry(radio.device).or_insert_with(|| {
                let (rig, far) = Rig::far();
                Line {
                    rig: Rc::new(rig),
                    far,
                    number,
                    offered: false,
                }
            });
            if line.number != number {
                line.number = number;
                line.far.lose(radio.problem().map(Into::into));
            }
            news.iter().for_each(|n| line.far.hear(n));
            if let Some(wishes) = line.far.wishes() {
                engine.say_to_rig(wishes);
            }
        }
        self.distant.rigs.lines.retain(|d, _| there.contains(d));
        self.offer_station_rig();
    }

    /// Whoever connects a transceiver wants to use it, so its controls appear by themselves. Another transceiver that is in
    /// use stays.
    fn offer_station_rig(&mut self) {
        let is_on = self.is_on(SWITCH);
        let lines = &mut self.distant.rigs.lines;
        if lines.is_empty() {
            if let Some(before) = self.distant.rigs.before.take()
                && self.option(WAY) == STATION
            {
                self.set_option(WAY, before);
                if is_on {
                    self.toggle(SWITCH);
                }
            }
            return;
        }
        let is_new =
            |l: &&mut Line| !l.offered && l.rig.status().connection == Connection::Connected;
        let Some(line) = lines.values_mut().find(is_new) else {
            return;
        };
        line.offered = true;
        if is_on {
            if self.option(WAY) != STATION {
                self.say(
                    "To use the controls of the remote transceiver, choose Remote station in Settings, Transceiver",
                );
            }
            return;
        }
        self.distant.rigs.before = Some(self.option(WAY));
        self.set_option(WAY, STATION);
        self.toggle(SWITCH);
    }

    /// The transceiver of this computer as the station needs it, if there is one to share.
    pub fn transceiver_to_share(&self) -> Option<perfect_sdr_station::config::Transceiver> {
        if !self.is_on(SWITCH) || self.option(WAY) == STATION || crate::MOBILE {
            return None;
        }
        Some(perfect_sdr_station::config::Transceiver {
            address: self.transceiver_address().ok()?,
            keying: self.transceiver_keying(),
            sound: self.text(sharing::SOUND).to_string(),
            volume_db: 0.0,
            send_sound: self.text(send::SOUND).to_string(),
            send_volume_db: 20.0 * (self.value(Slider::Radio) / 100.0).max(0.001).log10(),
        })
    }
}
