// SPDX-License-Identifier: MPL-2.0

//! A second transceiver that sends to the satellite, while the first one or the app receives.
//!
//! It has a connection of its own and gets the send frequency, the mode and the tone, see `transceiver/satellite.rs`.
//! The person keys it at the radio, or here with the button, which like everything that transmits needs
//! [`send::ALLOWED`].

use std::time::Duration;

use super::satellite::{Goal, Hand};
use super::setup::{self, CABLE, FLRIG, LAN, NO_MODEL};
use super::*;
use crate::choice::At;
use crate::dialogs::Item;
use crate::sat::Part;

pub const SWITCH: &str = "Radio for the way up";
pub const WAY: &str = "Way up connection";
pub const MODEL: &str = "Way up model";
pub const PORT: &str = "Way up port";
pub const SPEED: &str = "Way up speed";
pub const ADDRESS: &str = "Way up address";
pub const USER: &str = "Way up user";
pub const PASSWORD: &str = "Way up password";
pub const CIV: &str = "Way up CI-V address";

pub const PART: Part = Part {
    help: &[
        (
            SWITCH,
            "A second transceiver that only sends, while the first one or the app receives. So you hear yourself, also with radios that \
             cannot do both at once. It gets the send frequency, the mode and the tone for the pass, and afterwards what it had before.",
        ),
        (WAY, "How the second radio is connected to this device."),
        (
            MODEL,
            "The model of the second radio. If yours is not in the list, take the most similar one of the same maker.",
        ),
        (
            PORT,
            "The serial port of its cable, such as COM4 or /dev/ttyUSB1.",
        ),
        (SPEED, "Only if it is not found by itself."),
        (
            ADDRESS,
            "Where the second radio or the program for it is in the network, such as 192.168.1.21:4001. For a second rigctld on this \
             computer localhost with another port, such as localhost:4534.",
        ),
        (USER, "Only for radios that ask for a user on the network."),
        (
            PASSWORD,
            "Only for radios that ask for a user on the network.",
        ),
        (
            CIV,
            "Only for Icom and Xiegu radios whose address was changed in their menu, such as 94.",
        ),
        (
            "Key the radio for the way up",
            "Holds the key of the second radio, which sends what its own microphone hears. Press again to let it go. Allow transmitting \
             has to be on.",
        ),
    ],
    options: &[(WAY, HAMLIB), (MODEL, NO_MODEL), (SPEED, setup::SPEEDS[0])],
    switches: &[(SWITCH, false)],
    texts: &[
        (PORT, ""),
        (ADDRESS, ""),
        (USER, ""),
        (PASSWORD, ""),
        (CIV, ""),
    ],
    typed: &[],
    entries: |name| {
        Some(match name {
            WAY => setup::ways(),
            MODEL => setup::models(),
            SPEED => setup::SPEEDS.to_vec(),
            _ => return None,
        })
    },
    settings: || {
        vec![
            ("Second radio", Item::Heading),
            (SWITCH, Item::Check),
            (
                "Second radio now",
                Item::State(|s| s.second_words(), |_| None),
            ),
            (WAY, Item::Options),
            (MODEL, Item::Options),
            (PORT, Item::Text("/dev/ttyUSB1")),
            (SPEED, Item::Options),
            (ADDRESS, Item::Text("localhost:4534")),
            (USER, Item::Text("")),
            (PASSWORD, Item::Text("")),
            (CIV, Item::Text("By itself")),
        ]
    },
    functions: &[(
        "Key the radio for the way up",
        "Satellites",
        "Key the radio for the way up",
        |s| {
            let done = s.key_second(!s.sat.tuning.second.status.keyed);
            s.or_say(done);
        },
    )],
    follow: |s, _| s.follow_second(),
};

/// Which of the fields a connection needs.
pub fn fields(way: &str) -> Vec<&'static str> {
    match way {
        CABLE => vec![PORT, CIV],
        LAN => vec![ADDRESS, USER, PASSWORD, CIV],
        ICOM => vec![ADDRESS, USER, PASSWORD],
        HAMLIB | FLRIG => vec![ADDRESS],
        _ => Vec::new(),
    }
}

#[derive(Default)]
pub struct Second {
    rig: Option<(Address, Rig)>,
    missing: Option<String>,
    pub status: Status,
    pub(super) hand: Hand,
    pub(super) goal: Goal,
    /// It was asked to transmit.
    asked: bool,
}

impl Second {
    pub fn is_with_satellite(&self) -> bool {
        self.hand.holds()
    }

    pub(super) fn is_asked_to_send(&self) -> bool {
        self.asked
    }

    pub fn close(&mut self) {
        if let Some((_, rig)) = self.rig.take() {
            rig.close();
        }
    }
}

impl Station {
    fn second_address(&self) -> Result<Address, String> {
        setup::address_of(setup::Fields {
            way: self.option(WAY),
            model: self.option(MODEL),
            port: self.text(PORT),
            speed: self.option(SPEED),
            address: self.text(ADDRESS),
            user: self.text(USER),
            password: self.text(PASSWORD),
            civ: self.text(CIV),
        })
    }

    /// Connects or disconnects it as the switch says, and tunes it. Runs all the time.
    fn follow_second(&mut self) {
        let second = &self.sat.tuning.second;
        if !self.is_on(SWITCH) {
            if second.rig.is_some() || second.missing.is_some() {
                self.sat.tuning.second = Second::default();
            }
            return;
        }
        let typing = [PORT, ADDRESS, USER, PASSWORD, CIV];
        if !self.editing.is_some_and(|f| typing.contains(&f)) {
            let address = self.second_address();
            let same = self.is_on(super::SWITCH)
                && address.is_ok()
                && address.as_ref().ok()
                    == (self.transceiver.rig.as_ref()).and_then(|r| r.0.address());
            let address = match same {
                true => Err(
                    "This is the first radio. Give the second one its own port or address".into(),
                ),
                false => address,
            };
            match address {
                Ok(address) if second.rig.as_ref().map(|r| &r.0) != Some(&address) => {
                    let rig = Rig::connect(address.clone());
                    self.sat.tuning.second = Second {
                        rig: Some((address, rig)),
                        ..Default::default()
                    };
                }
                Err(e) if second.missing.as_ref() != Some(&e) => {
                    self.sat.tuning.second = Second {
                        missing: Some(e),
                        ..Default::default()
                    };
                }
                _ => {}
            }
        }
        let allowed = self.is_on(send::ALLOWED);
        let longest = Duration::from_secs_f64(self.longest_test());
        let second = &mut self.sat.tuning.second;
        let Some((_, rig)) = &second.rig else { return };
        rig.allow_sending(allowed);
        rig.set_longest(longest);
        second.status = rig.status();
        second.asked &= second.status.keyed || !second.status.settled;
        if let Some(why) = rig.take_rejected() {
            self.say(why);
        }
        if self.sat.tuning.second.status.connection != Connection::Connected {
            self.sat.tuning.second.hand.lose();
            return;
        }
        let status = self.sat.tuning.second.status.clone();
        self.arm_with(&status, Self::key_second);
        let link = self.at(At::On(Screen::Satellites), |s| s.link_in_use());
        let goal = link.and_then(|link| {
            let (_, up) = self.seen_at(At::On(Screen::Satellites), |s| s.at_transceiver(&link));
            Some(Goal {
                main: Some((up?.round(), link.up_mode())),
                tone: self.tone_now(&link),
                ..Default::default()
            })
        });
        let address = self.sat.tuning.second.rig.as_ref().map(|r| r.0.clone());
        let pace = self.pace(address.as_ref());
        let still = self.stands_still(Transceiver::abilities(address.as_ref()).1);
        let second = &mut self.sat.tuning.second;
        let Some((_, rig)) = &second.rig else { return };
        if (status.sending || status.keyed) && still {
            return;
        }
        match goal {
            Some(goal) => {
                second.hand.work(rig, &status, &goal, pace);
                second.hand.look(&status);
                second.goal = goal;
            }
            None => {
                second.hand.leave(rig, &status);
                second.goal = Goal::default();
            }
        }
    }

    pub fn can_key_second(&self) -> Result<(), String> {
        let status = &self.sat.tuning.second.status;
        if !self.is_on(SWITCH) || status.connection != Connection::Connected {
            return Err("The radio for the way up is not connected".into());
        }
        if !status.portrait.keys {
            return Err("This radio cannot transmit".into());
        }
        if !self.is_on(send::ALLOWED) {
            return Err("Switch on Allow transmitting first".into());
        }
        Ok(())
    }

    /// Holds its key, or lets it go.
    pub fn key_second(&mut self, on: bool) -> Result<(), String> {
        if on {
            self.can_key_second()?;
        }
        let second = &mut self.sat.tuning.second;
        let Some((_, rig)) = &second.rig else {
            return Err("The radio for the way up is not connected".into());
        };
        second.asked = on;
        match on {
            true => rig.key(true, false)?,
            false => {
                rig.stop_sending();
                self.forget_waiting();
            }
        }
        Ok(())
    }

    pub fn second_words(&self) -> String {
        if !self.is_on(SWITCH) {
            return "Not connected".into();
        }
        let second = &self.sat.tuning.second;
        if let Some(missing) = &second.missing {
            return missing.clone();
        }
        match &second.status.connection {
            Connection::Connecting => "Connecting".into(),
            Connection::Connected => {
                let name = second.status.name.clone().unwrap_or("Connected".into());
                match second.status.frequency {
                    Some(hz) => format!("{name}, {} MHz", mhz(hz)),
                    None => name,
                }
            }
            Connection::Retrying(reason) => format!("Trying again: {reason}"),
            Connection::Refused(reason) => reason.clone(),
        }
    }

    /// For other programs.
    pub fn second_state(&self) -> Value {
        let status = &self.sat.tuning.second.status;
        json!({
            "on": self.is_on(SWITCH),
            "connected": status.connection == Connection::Connected,
            "status": self.second_words(),
            "frequency_hz": status.frequency,
            "mode": status.mode.as_ref().map(|m| m.name.as_str()),
            "transmitting": status.sending || status.keyed,
        })
    }
}
