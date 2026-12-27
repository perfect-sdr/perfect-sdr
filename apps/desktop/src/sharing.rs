// SPDX-License-Identifier: MPL-2.0

//! This computer as a remote station: the program of `apps/station` inside of the app, with one switch.
//!
//! The radio of the selected receiver belongs to the other devices meanwhile, because it serves only one program at a time.

use std::net::{IpAddr, Ipv4Addr};
use std::thread::JoinHandle;

use perfect_sdr_engine::is_remote;
use perfect_sdr_remote::{DEFAULT_PORT, Move, new_password};
use perfect_sdr_station::config::Config;
use perfect_sdr_station::{LentRotator, Station as Shack};
use perfect_sdr_tailnet::{STATION, Settings, State};
use serde_json::{Value, json};

use crate::station::*;
use crate::{config, files, remote, tailscale, transceiver};

/// The switch, the line with how it goes, and the one with the password.
pub const ON: &str = "Share this radio";
pub const STATE: &str = "Shared radio";
pub const PASSWORD: &str = "Password for other devices";
/// The sound card that hears a transceiver, empty for the one of the system.
pub const SOUND_NAME: &str = "Name of the sound from the transceiver";
pub const SOUND: &str = "Sound from the transceiver";
/// The transceiver of the page Transceiver belongs to the station too, and no longer to this app.
pub const RIG: &str = "Share the transceiver too";
/// Lets them send with it too. Off after each start.
pub const MAY_SEND: &str = "Other devices may transmit";
/// Lets them turn the antenna of this app too. Off after each start.
pub const MAY_TURN: &str = "Other devices may turn the antenna";
/// Which radio it is, so that it is the same one after a start.
pub const RADIO: &str = "Address of the shared radio";

/// Where the password stands among those of the stations. No address looks like this.
const OWN: &str = "this computer";

/// The rotator of this app, which other devices see and turn while the radio is shared.
#[derive(Default)]
pub struct OwnRotor {
    /// How it is now, or nothing without one. Kept up to date by `rotor.rs`.
    pub rotator: Option<LentRotator>,
    /// Where another device wants it, which was looked at before. `rotor.rs` takes it out and does it.
    pub order: Option<Move>,
    /// Why that did not work. `rotor.rs` puts it in, and it is taken out here.
    pub refusal: Option<String>,
}

#[derive(Default)]
pub struct Sharing {
    pub rotor: OwnRotor,
    now: Option<(Config, Shack)>,
    problem: Option<String>,
    /// The radio is free again after this.
    ending: Option<JoinHandle<()>>,
    /// The radio goes back to the app when the station has ended.
    back: Option<String>,
    asked: bool,
}

impl Sharing {
    /// Whether the transceiver of this computer belongs to the other devices now.
    pub fn has_transceiver(&self) -> bool {
        (self.now.as_ref()).is_some_and(|(config, _)| config.transceiver.is_some())
            || self.ending.is_some()
    }

    pub fn station(&self) -> Option<&Shack> {
        self.now.as_ref().map(|(_, shack)| shack)
    }

    fn end(&mut self) {
        if let Some((_, shack)) = self.now.take() {
            self.ending = Some(std::thread::spawn(move || drop(shack)));
        }
    }
}

impl Station {
    /// Decides which radio is shared, when the switch is pressed. False if there is none.
    pub fn choose_shared_radio(&mut self) -> bool {
        let device = self.current().filter(|r| !r.is_sample()).map(|r| r.device);
        let address = device.map(|d| self.address(d).to_string());
        if address
            .as_deref()
            .is_some_and(crate::sound_card::is_address)
        {
            self.say("The sound card of a transceiver cannot be shared from here");
            return false;
        }
        let address = address.filter(|a| !a.trim().is_empty() && !is_remote(a));
        let found = address.is_some();
        match address {
            Some(address) => {
                self.texts.insert(RADIO, address);
            }
            None if self.transceiver_to_share().is_some() => {
                self.texts.insert(RADIO, String::new());
                self.on.insert(RIG);
                return true;
            }
            None => self.say("Connect a radio or a transceiver to this computer first"),
        }
        found
    }

    /// The switch [`MAY_SEND`]. Somebody has to answer for what is sent, so no program presses it.
    pub fn let_others_send(&mut self, on: bool) {
        if on && self.remote {
            return self.say("Only a person can allow transmitting, in the app");
        }
        if on && !self.is_on(ON) {
            return self.say("Switch on Share this radio first");
        }
        match on {
            true => self.on.insert(MAY_SEND),
            false => self.on.remove(MAY_SEND),
        };
        self.follow_permission();
    }

    fn follow_permission(&mut self) {
        if !self.is_on(ON) {
            self.on.remove(MAY_SEND);
            self.on.remove(MAY_TURN);
        }
        if let Some(station) = self.distant.sharing.station() {
            station.allow_sending(self.is_on(MAY_SEND));
            station.allow_turning(self.is_on(MAY_TURN));
        }
    }

    /// The switch [`MAY_TURN`].
    pub fn let_others_turn(&mut self, on: bool) {
        if on && !self.is_on(ON) {
            return self.say("Switch on Share this radio first");
        }
        match on {
            true => self.on.insert(MAY_TURN),
            false => self.on.remove(MAY_TURN),
        };
        self.follow_permission();
    }

    /// Carries what is said about the antenna between the station and `rotor.rs`.
    fn lend_rotor(&mut self) {
        let sharing = &mut self.distant.sharing;
        let Some((_, station)) = &sharing.now else {
            (sharing.rotor.order, sharing.rotor.refusal) = (None, None);
            return;
        };
        station.lend_rotator(sharing.rotor.rotator.clone());
        if let Some(order) = station.take_move() {
            sharing.rotor.order = Some(order);
        }
        if let Some(why) = sharing.rotor.refusal.take() {
            station.refuse_move(why);
        }
    }

    /// What the station has to be, or nothing if the radio is not shared.
    fn wanted_station(&mut self) -> Option<Config> {
        let radio = self.text(RADIO).trim().to_string();
        let mut transceiver = self.transceiver_to_share().filter(|_| self.is_on(RIG));
        if let (Some(new), Some((now, _))) = (&mut transceiver, &self.distant.sharing.now)
            && let Some(now) = &now.transceiver
        {
            // Moving the slider is no reason to send everybody away.
            new.send_volume_db = now.send_volume_db;
        }
        let is_empty = radio.is_empty() && transceiver.is_none();
        if !self.is_on(ON) || is_empty || crate::MOBILE {
            return None;
        }
        let known = self.distant.passwords.get(OWN).cloned();
        let password = known.unwrap_or_else(|| {
            let new = new_password();
            self.distant.passwords.insert(OWN.into(), new.clone());
            new
        });
        let tailnet = match self.is_on(tailscale::ON) && !cfg!(test) {
            true => config::folder().map(|folder| Settings {
                file: folder.join("station-tailscale.json"),
                server: self.text(tailscale::SERVER).trim().into(),
                name: STATION.into(),
                key: String::new(),
            }),
            false => None,
        };
        // The tests open nothing to others, and several run at the same time.
        let (listen, port): (IpAddr, _) = match cfg!(test) {
            true => (Ipv4Addr::LOCALHOST.into(), 0),
            false => (Ipv4Addr::UNSPECIFIED.into(), DEFAULT_PORT),
        };
        Some(Config {
            name: format!("Perfect SDR on {}", remote::system()),
            password,
            listen,
            port,
            findable: !cfg!(test),
            radios: Some(radio).filter(|r| !r.is_empty()).into_iter().collect(),
            transceiver,
            // The one of this app is lent to it, because it is connected already.
            rotator: None,
            tailnet,
            // Apart from those of this app, because other devices can delete them.
            recordings: (files::folder(files::Folder::Music).ok()).map(|f| f.join("Station")),
            plans: config::folder().map(|f| f.join("station-recordings.json")),
            restarts: false,
            file: None,
            public: None,
        })
    }

    /// Whether this radio is shared now, so that the app has to keep its hands off it.
    pub fn is_shared_radio(&self, address: &str) -> bool {
        self.is_on(ON) && config::is_same(self.text(RADIO), address)
    }

    /// Starts and ends the station as the switches say. Runs with every refresh.
    pub fn follow_sharing(&mut self) {
        self.follow_permission();
        self.lend_rotor();
        if self
            .distant
            .sharing
            .ending
            .as_ref()
            .is_some_and(|e| !e.is_finished())
        {
            return;
        }
        self.distant.sharing.ending = None;
        // It would begin again with every letter.
        if (self.editing.as_ref())
            .is_some_and(|e| *e == tailscale::SERVER || transceiver::setup::TYPED.contains(e))
        {
            return;
        }
        let wanted = self.wanted_station();
        let is_so = self.distant.sharing.now.as_ref().map(|(config, _)| config) == wanted.as_ref();
        if self.distant.sharing.now.is_some() && !is_so {
            return self.distant.sharing.end();
        }
        let Some(wanted) = wanted else {
            self.distant.sharing.problem = None;
            if let Some(address) = self.distant.sharing.back.take() {
                match self.device_of(&address) {
                    Some(device) => self.set_running(device, true),
                    // After a start it was left out, because it was shared.
                    None => self.connect_again(&address),
                }
            }
            return;
        };
        if self.distant.sharing.now.is_none() && self.distant.sharing.problem.is_none() {
            let radio = wanted.radios.first().cloned();
            if let Some(device) = radio.as_ref().and_then(|r| self.device_of(r))
                && self.radio(device).is_some_and(|r| r.running)
            {
                self.set_running(device, false);
            }
            self.distant.sharing.back = radio;
            if wanted.transceiver.is_some() {
                // It serves one program at a time.
                self.transceiver.close();
            }
            match Shack::start(&wanted) {
                Ok(shack) => {
                    self.distant.sharing.asked = true;
                    self.distant.sharing.now = Some((wanted, shack));
                }
                Err(e) => self.distant.sharing.problem = Some(e),
            }
        }
        // Sharing was switched on by hand a moment ago, so the page is no surprise.
        if self.distant.sharing.asked
            && let Some(State::SignIn(page)) = self.sharing_tailnet()
        {
            self.distant.sharing.asked = false;
            self.shared.open = Some(page);
        }
    }

    fn device_of(&self, address: &str) -> Option<usize> {
        let mut all = self.radios.iter().filter(|r| !r.is_sample());
        all.find(|r| config::is_same(self.address(r.device), address))
            .map(|r| r.device)
    }

    fn sharing_tailnet(&self) -> Option<State> {
        Some(self.distant.sharing.station()?.tailnet()?.state())
    }

    pub fn sharing_words(&self) -> String {
        if let Some(problem) = &self.distant.sharing.problem {
            return problem.clone();
        }
        let Some(station) = self.distant.sharing.station() else {
            return match self.is_on(ON) {
                true => "Starting".into(),
                false => "Not shared".into(),
            };
        };
        let guests = station.guests().join(", ");
        let used = match !guests.is_empty() {
            true => format!("Used by {guests}"),
            false => format!("Waits at port {}", station.address().port()),
        };
        match self.sharing_tailnet() {
            Some(State::SignIn(_)) => "Sign in to reach it from outside".into(),
            Some(State::Ready(_)) => format!("{used}, also from outside"),
            _ => used,
        }
    }

    pub fn sharing_deed(&self) -> Option<(&'static str, fn(&mut Station))> {
        match self.sharing_tailnet() {
            Some(State::SignIn(_)) => Some(("Sign in", |s| s.distant.sharing.asked = true)),
            _ if self.distant.sharing.problem.is_some() => {
                Some(("Try again", |s| s.distant.sharing.problem = None))
            }
            _ => None,
        }
    }

    pub fn sharing_password(&self) -> String {
        let shown = self.is_on(ON).then(|| self.distant.passwords.get(OWN));
        shown.flatten().cloned().unwrap_or_default()
    }

    /// Without the password, which only a person sees.
    pub fn sharing_json(&self) -> Value {
        let page = match self.sharing_tailnet() {
            Some(State::SignIn(page)) => Some(page),
            _ => None,
        };
        json!({
            "on": self.is_on(ON),
            "state": self.sharing_words(),
            "others_may_transmit": self.is_on(MAY_SEND),
            "others_may_turn_the_antenna": self.is_on(MAY_TURN),
            "used_by": self.distant.sharing.station().map(Shack::guests).unwrap_or_default(),
            "waiting_for_person_at": page,
        })
    }
}
