// SPDX-License-Identifier: MPL-2.0

//! Remote stations: the program `perfect-sdr-station` beside a radio somewhere else, which this app uses over the network.
//!
//! For the rest of the app a station is a radio with a `station://` address. Here is what only a station needs: its
//! password, how much it sends, and looking for one in the own network.

use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{Receiver as Inbox, TryRecvError, channel};
use std::time::Duration;

use perfect_sdr_engine::{
    Access, FoundStation, Move, Quality, Rotator, divide, find_stations, full_address, is_remote,
    remote_address,
};
use serde_json::{Value, json};

use crate::config;
use crate::station::*;

/// What the page is called everywhere.
pub const PAGE: &str = "Remote access";
/// The fields of the page.
pub const ADDRESS: &str = "Remote station address";
pub const PASSWORD: &str = "Remote station password";
/// The option with the amount of data.
pub const DATA: &str = "Remote station data";
pub const AMOUNTS: &[&str] = &["Low", "Normal", "High"];

pub const ABOUT: &str = "A remote station is a computer beside a radio, with Share this radio switched on or with the \
    program perfect-sdr-station. It receives there and sends you the sound and the waterfall, encrypted. All accounts \
    and servers here are your own.";
/// Answers in the own network come at once or not at all.
const WAIT: Duration = Duration::from_millis(1200);

#[derive(Default)]
pub struct Remote {
    /// Passwords by address. They are kept in the file with the other passwords, see `sync.rs`.
    pub passwords: BTreeMap<String, String>,
    /// The station that runs on this computer, if the app was started for it.
    pub here: Option<String>,
    pub found: Vec<FoundStation>,
    searched: bool,
    pub coming: Option<Inbox<Vec<FoundStation>>>,
    pub tail: crate::tailscale::Tail,
    pub sharing: crate::sharing::Sharing,
    /// How often each radio was turned at its station, as far as this app has followed.
    turned: HashMap<usize, u64>,
    pub together: crate::together::Together,
    pub rigs: crate::transceiver::distant::Rigs,
}

/// The rotator at a remote station, which can be used like one here.
pub struct StationRotor {
    /// The radio of that station.
    pub device: usize,
    pub rotator: Rotator,
}

impl Remote {
    pub fn is_searching(&self) -> bool {
        self.coming.is_some()
    }

    pub fn was_searched(&self) -> bool {
        self.searched || self.is_searching()
    }

    /// The stations of this network and those of the user's Tailscale account.
    pub fn stations(&self) -> Vec<FoundStation> {
        let near = self.found.iter().cloned();
        near.chain(self.tail.stations()).collect()
    }

    /// What is said above the list.
    pub fn words(&self) -> &'static str {
        match self.found.len() {
            _ if !self.tail.found.is_empty() => "In this network and in your Tailscale account",
            _ if self.is_searching() => "Looking for stations in this network",
            0 if self.searched => "No station was found in this network",
            _ => "In this network",
        }
    }
}

/// Stands between address and password in what [`Station::copy_station`] gives.
const WITH: char = '#';

/// The whole address of what was typed, which may have no `station://`.
fn whole(typed: &str) -> String {
    let typed = typed.trim();
    match typed.is_empty() || typed.contains("://") {
        true => full_address(typed),
        false => full_address(&format!("{}{typed}", remote_address::SCHEME)),
    }
}

/// The address of the station alone, whichever of its radios is meant.
pub fn station_of(address: &str) -> String {
    divide(&full_address(address)).0.into()
}

impl Station {
    /// Opens the page, wherever the app is, and looks for stations.
    pub fn show_remote(&mut self) {
        self.tablet.sheet = None;
        self.editing = None;
        self.open_settings(PAGE);
        self.find_remote();
    }

    pub fn is_remote_open(&self) -> bool {
        self.page == PAGE && self.opened() == Some(Dialog::Settings)
    }

    pub fn find_remote(&mut self) {
        if self.distant.is_searching() {
            return;
        }
        // The tests ask nobody.
        let look = match cfg!(test) {
            true => |_| Ok(Vec::new()),
            false => find_stations,
        };
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let found = look(WAIT).unwrap_or_else(|e| {
                log::warn!(target: "radio", "Cannot look for remote stations: {e}");
                Vec::new()
            });
            let _ = sender.send(found);
        });
        self.distant.coming = Some(result);
    }

    /// Fills in the address of a station from the list. Its password may be known already.
    pub fn choose_remote(&mut self, address: &str) {
        let known = self.distant.passwords.get(&station_of(address));
        let known = known.cloned().unwrap_or_default();
        self.texts.insert(ADDRESS, address.into());
        self.editing = None;
        if known.is_empty() {
            self.edit(PASSWORD);
        }
        self.texts.insert(PASSWORD, known);
    }

    /// Connects what is in the fields.
    pub fn connect_remote(&mut self) {
        let (address, password) = (
            self.text(ADDRESS).to_string(),
            self.text(PASSWORD).to_string(),
        );
        if address.trim().is_empty() {
            return self.edit(ADDRESS);
        }
        match self.connect_station(&address, Some(&password)) {
            // A copied line has the password in it, which is not to stay on the screen.
            Ok(()) => {
                if let Some((address, _)) = address.split_once(WITH) {
                    self.texts.insert(ADDRESS, address.into());
                }
            }
            Err(problem) => self.say(problem),
        }
    }

    /// Connects a station, with the password that is known if none is given.
    pub fn connect_station(&mut self, address: &str, password: Option<&str>) -> Result<(), String> {
        let (address, copied) = match address.split_once(WITH) {
            Some((address, copied)) => (whole(address), Some(copied.to_string())),
            None => (whole(address), None),
        };
        let password = copied.as_deref().or(password);
        if config::host_and_port(&address).is_none() || !is_remote(&address) {
            return Err("This is no address. Write it like 192.168.1.20 or shack.local".into());
        }
        let station = station_of(&address);
        let known = self.distant.passwords.get(&station);
        let password = password.map(str::trim).filter(|p| !p.is_empty());
        let is_new = password.is_some_and(|p| known.is_none_or(|k| k != p));
        if password.is_none() && known.is_none() {
            return Err("The remote station needs its password".into());
        }
        if let Some(password) = password.filter(|_| is_new) {
            self.distant.passwords.insert(station, password.into());
        }
        self.connect_again(&address);
        Ok(())
    }

    /// Address and password in one line, for the field Address of another device.
    pub fn copy_station(&mut self, address: &str) {
        if self.remote {
            return self.say("Only a person can copy the password of a station, in the app");
        }
        if let Some(password) = self.distant.passwords.get(&station_of(address)) {
            self.copy = Some(format!("{address}{WITH}{password}"));
        }
    }

    /// Tells the engine what a station wants to know. Has to come before it connects.
    pub fn send_access(&self, device: usize) {
        let address = full_address(self.address(device));
        if !is_remote(&address) {
            return;
        }
        if let Some(Source::Live { engine, .. }) = self.radio(device).map(|r| &r.source) {
            engine.set_access(self.station_access(&address));
        }
    }

    pub fn station_access(&self, address: &str) -> Access {
        let amount = AMOUNTS.iter().position(|a| *a == self.option(DATA));
        Access {
            password: self
                .distant
                .passwords
                .get(&station_of(address))
                .cloned()
                .unwrap_or_default(),
            quality: Quality::ALL[amount.unwrap_or(1)],
            name: format!("Perfect SDR on {}", system()),
            way: Some(self.distant.tail.way()),
            is_here: self.distant.here.as_deref() == Some(&*station_of(address)),
        }
    }

    /// The password goes along when a station gets another address.
    pub fn move_password(&mut self, old: &str, new: &str) {
        if let Some(password) = self.distant.passwords.remove(&station_of(old)) {
            self.distant.passwords.insert(station_of(new), password);
        }
    }

    /// Nothing of a station stays when it is forgotten. If it is only one of its radios, the others still need it.
    pub fn forget_password(&mut self, address: &str) {
        self.distant.passwords.remove(&full_address(address));
    }

    /// Takes what was found, and follows a radio that somebody turned at its station. Runs with every refresh.
    pub fn follow_remote(&mut self) {
        self.follow_tailscale();
        self.follow_sharing();
        self.follow_together();
        self.follow_station_rigs();
        if self.is_remote_open() && !self.distant.was_searched() {
            self.find_remote();
        }
        if let Some(coming) = &self.distant.coming {
            match coming.try_recv() {
                Ok(found) => {
                    (self.distant.found, self.distant.searched) = (found, true);
                    self.distant.coming = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.distant.coming = None,
            }
        }
        let mut there = Vec::new();
        for radio in &self.radios {
            if let Source::Live { status, .. } = &radio.source {
                let known = self.distant.turned.insert(radio.device, status.turned);
                // A new engine begins at zero again.
                if status.turned > known.unwrap_or(0)
                    || known.is_some_and(|k| k > status.turned && status.turned > 0)
                {
                    let settings = &status.settings;
                    there.push((radio.device, settings.frequency, settings.mode));
                }
            }
        }
        let turned: Vec<usize> = there.iter().map(|t| t.0).collect();
        for (device, frequency, mode) in there {
            self.before_turning(device);
            let Some(id) = self.audible(device).map(|r| r.id) else {
                continue;
            };
            if let Some(rx) = self.receivers.iter_mut().find(|r| r.id == id) {
                rx.frequency = frequency - rx.shift;
                let mode = Mode::from_engine(mode);
                if rx.mode != mode {
                    (rx.mode, rx.width) = (mode, mode.width());
                }
            }
        }
        self.go_where_wanted(&turned);
    }

    /// The rotators at the remote stations in use, that of the selected receiver first.
    pub fn station_rotors(&self) -> Vec<StationRotor> {
        let current = self.current().map(|r| r.device);
        let rotor = |radio: &Radio| match &radio.source {
            Source::Live { engine, .. } => Some(StationRotor {
                device: radio.device,
                rotator: engine.station_rotor()?,
            }),
            Source::Sample { .. } => None,
        };
        let mut all: Vec<_> = self.radios.iter().filter_map(rotor).collect();
        all.sort_by_key(|r| Some(r.device) != current);
        all
    }

    /// The rotator at the station of the selected receiver, otherwise of any other one.
    pub fn station_rotor(&self) -> Option<StationRotor> {
        self.station_rotors().into_iter().next()
    }

    /// Moves the antenna at the station of this radio.
    pub fn tell_rotor_of(&self, device: usize, order: Move) -> Result<(), String> {
        match self.radio(device).map(|r| &r.source) {
            Some(Source::Live { engine, .. }) => engine.tell_station_rotor(order),
            _ => Err("The remote station has no rotator".into()),
        }
    }

    /// Why the antenna there did not do that, once.
    pub fn take_station_refusal(&self, device: usize) -> Option<String> {
        match &self.radio(device)?.source {
            Source::Live { engine, .. } => engine.take_rotor_refusal(),
            Source::Sample { .. } => None,
        }
    }

    /// For other programs.
    fn station_rotors_json(&self) -> Value {
        let place = |aim: Option<perfect_sdr_rotor::Aim>| {
            aim.map(|a| json!({"azimuth": a.azimuth, "elevation": a.elevation}))
        };
        let rotors = self.station_rotors();
        let all = rotors.iter().map(|r| {
            let status = &r.rotator.status;
            json!({
                "radio": self.address(r.device),
                "name": r.rotator.name,
                "connected": status.connection == perfect_sdr_rotor::Connection::Connected,
                "position": place(status.position),
                "target": place(status.target),
                "moving": status.moving,
                "fault": status.fault,
                "may_turn": r.rotator.may_turn,
            })
        });
        all.collect()
    }

    /// The tool `remote_stations`.
    pub fn remote_json(&mut self, search: bool) -> Value {
        if search {
            self.find_remote();
        }
        let found: Vec<Value> = self
            .distant
            .stations()
            .iter()
            .map(|f| json!({"name": f.name, "address": f.address, "password_known": self.distant.passwords.contains_key(&f.address)}))
            .collect();
        json!({"searching": self.distant.is_searching(), "stations": found, "in_use": self.together_json(), "tailscale": self.tailscale_json(), "sharing": self.sharing_json(), "rotators": self.station_rotors_json()})
    }
}

pub fn system() -> &'static str {
    match std::env::consts::OS {
        "macos" => "a Mac",
        "windows" => "Windows",
        "ios" => "an iPhone or iPad",
        "android" => "Android",
        _ => "Linux",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_station_needs_no_scheme() {
        for typed in ["shack.local", " Shack.local:7388 ", "station://shack.local"] {
            assert_eq!(whole(typed), "station://shack.local:7388");
        }
        assert_eq!(
            station_of("station://Shack.local?radio=usb-1"),
            whole("shack.local")
        );
        assert_eq!(whole("10.0.0.2:99"), "station://10.0.0.2:99");
        assert_eq!(whole("fd00::1"), "station://[fd00::1]:7388");
        assert!(!is_remote(&whole("sdr://a")));
        assert_eq!(whole(" "), "");
    }
}
