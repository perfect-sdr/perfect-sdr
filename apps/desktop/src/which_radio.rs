// SPDX-License-Identifier: MPL-2.0

//! Which device a radio is, wherever radios or their receivers are listed.
//!
//! A radio is called what it says of itself, mostly its model. Two of one model would be called the same, so each of them
//! also says where it is: its number on USB, its place in the network, or its station.

use perfect_sdr_engine::{is_remote, usb};

use crate::phone::shown_address;
use crate::remote::station_of;
use crate::station::*;
use crate::stations::station_title;

/// The field with the name that a person gives a radio.
pub const NAME: &str = "Name of the radio";

/// The longest name a person can give, in letters.
const LONGEST: usize = 40;

/// Where a receiver on USB or in the network is, as short as it can be said.
pub fn place_of(address: &str) -> String {
    let address = address.trim();
    if usb::is_address(address) {
        let which = address.trim_start_matches("usb").trim_start_matches(':');
        // `usb:hackrf/SERIAL` names its kind first, which the name says already.
        let which = which.rsplit_once('/').map_or(which, |w| w.1);
        let is_kind = which.chars().all(|c| c.is_ascii_alphabetic());
        return match which.is_empty() || is_kind {
            true => "USB".into(),
            false => format!("USB {which}"),
        };
    }
    shown_address(address)
}

/// Adds the place to the names that are there more than once, and a number where even that is the same.
pub fn told_apart(radios: &[(String, String)]) -> Vec<String> {
    let twice = |name: &str| radios.iter().filter(|r| r.0 == name).count() > 1;
    let mut told: Vec<String> = radios
        .iter()
        .map(|(name, place)| match twice(name) && !place.is_empty() {
            true => format!("{name}, {place}"),
            false => name.clone(),
        })
        .collect();
    for at in 0..told.len() {
        let before = told[..at].iter().filter(|t| **t == told[at]).count();
        let after = told[at + 1..].iter().any(|t| *t == told[at]);
        if before > 0 || after {
            told[at] = format!("{} {}", told[at], before + 1);
        }
    }
    told
}

impl Station {
    fn radio_place(&self, radio: &Radio) -> String {
        let address = self.address(radio.device);
        if radio.is_sample() || radio.device == PLAYED {
            return String::new();
        }
        if !is_remote(address) {
            return place_of(address);
        }
        let station = station_of(address);
        let known = self.known_stations().into_iter();
        let name = known.filter(|k| k.address == station).map(|k| k.name);
        station_title(&name.last().unwrap_or_default(), &station)
    }

    /// What its owner calls the radio at this address, if they have said so.
    pub fn given_name(&self, address: &str) -> Option<&str> {
        let mut all = self.config.called.iter();
        all.find(|c| crate::config::is_same(c.0, address))
            .map(|c| c.1.as_str())
    }

    /// The name a person gave the radio, otherwise what it says of itself.
    pub fn radio_name(&self, radio: &Radio) -> String {
        let own = self.given_name(self.address(radio.device));
        own.map_or_else(|| radio.name(), str::to_string)
    }

    /// Gives the radio at an address a name. An empty one takes it away.
    pub fn name_radio(&mut self, address: &str, name: &str) -> Result<(), &'static str> {
        let address = address.trim();
        if address.is_empty() || address.contains(char::is_whitespace) {
            return Err("Only a radio with an address can be named");
        }
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let name: String = name.chars().take(LONGEST).collect();
        let same = |known: &String| crate::config::is_same(known, address);
        self.config.called.retain(|known, _| !same(known));
        if !name.is_empty() {
            self.config.called.insert(address.to_string(), name);
        }
        self.unsaved = true;
        Ok(())
    }

    /// The name of a radio that tells it from every other one that is connected.
    pub fn radio_title(&self, radio: &Radio) -> String {
        let all: Vec<_> = self
            .radios
            .iter()
            .map(|r| (self.radio_name(r), self.radio_place(r)))
            .collect();
        let at = self.radios.iter().position(|r| r.device == radio.device);
        let mut told = told_apart(&all);
        match at {
            Some(at) => told.swap_remove(at),
            None => self.radio_name(radio),
        }
    }

    /// The name of the radio of a receiver, for the places that list receivers by frequency.
    pub fn radio_title_of(&self, rx: &Receiver) -> Option<String> {
        self.radio(rx.device).map(|r| self.radio_title(r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stick_says_its_number_and_a_network_radio_its_address() {
        assert_eq!(place_of("usb"), "USB");
        assert_eq!(place_of("usb:00000002"), "USB 00000002");
        assert_eq!(place_of("usb:hackrf"), "USB");
        assert_eq!(place_of("usb:hackrf/a1b2"), "USB a1b2");
        assert_eq!(place_of("radio.example:1234"), "radio.example:1234");
    }

    #[test]
    fn only_radios_of_one_name_say_where_they_are() {
        let radio = |name: &str, place: &str| (name.to_string(), place.to_string());
        let all = [
            radio("RTL-SDR Blog V4", "USB 1"),
            radio("HackRF One", "USB"),
            radio("RTL-SDR Blog V4", "USB 2"),
        ];
        assert_eq!(
            told_apart(&all),
            [
                "RTL-SDR Blog V4, USB 1",
                "HackRF One",
                "RTL-SDR Blog V4, USB 2"
            ]
        );
    }
}
