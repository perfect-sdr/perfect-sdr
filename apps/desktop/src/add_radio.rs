// SPDX-License-Identifier: MPL-2.0

//! Adding a radio: a page of the screen one is on, with a way back to it.
//!
//! First the question where the radio is, as six large cards, then the radios that are there. Listen, a station and
//! the settings all open the same page, and none of them leaves its screen for it. The drawing is in
//! `tablet/add_radio.rs` and `phone/add_radio.rs`.

use perfect_sdr_engine::usb;

use crate::station::*;

/// Where a radio can be.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Where {
    Usb,
    Network,
    Station,
    Transceiver,
    Public,
    Samples,
}

impl Where {
    pub const ALL: [Where; 6] = [
        Where::Usb,
        Where::Network,
        Where::Station,
        Where::Transceiver,
        Where::Public,
        Where::Samples,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Where::Usb => "On USB",
            Where::Network => "In the network",
            Where::Station => "At a station",
            Where::Transceiver => "Transceiver",
            Where::Public => "Public radios",
            Where::Samples => "Sample signals",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Where::Usb if crate::MOBILE => "Plugged into this device",
            Where::Usb => "Plugged into this computer",
            Where::Network => "Another computer, a Pluto, a KiwiSDR",
            Where::Station => "A radio at home, from anywhere",
            Where::Transceiver => "Icom, Yaesu, Kenwood and others",
            Where::Public => "Shared by people everywhere",
            Where::Samples => "Look around without a radio",
        }
    }

    pub fn picture(self) -> &'static str {
        match self {
            Where::Usb => "radio",
            Where::Network => "net",
            Where::Station => "station",
            Where::Transceiver => "tx",
            Where::Public => "globe",
            Where::Samples => "spec",
        }
    }

    /// As other programs name it.
    pub fn word(self) -> &'static str {
        match self {
            Where::Usb => "usb",
            Where::Network => "network",
            Where::Station => "station",
            Where::Transceiver => "transceiver",
            Where::Public => "public",
            Where::Samples => "samples",
        }
    }

    pub fn of_word(word: &str) -> Option<Where> {
        Where::ALL.into_iter().find(|w| w.word() == word)
    }

    /// Whether a second step follows, with the radios that are there.
    pub fn has_list(self) -> bool {
        !matches!(self, Where::Transceiver | Where::Samples)
    }
}

/// The page while it is open.
#[derive(Default)]
pub struct Adding {
    /// `None` while the six cards are shown.
    pub place: Option<Where>,
    /// On a phone: whether the list of the radios was open before, so that the way back leads there.
    from_list: bool,
    /// The address of the radio that was just connected, while the last step asks for its name.
    pub naming: Option<String>,
}

/// A radio on USB that can be taken with one touch.
pub struct Plugged {
    pub name: String,
    pub place: String,
    pub address: String,
    pub in_use: bool,
}

impl Station {
    pub fn adds_radio(&self) -> bool {
        self.adding.is_some()
    }

    /// Opens the page over the screen that is shown.
    pub fn show_add_radio(&mut self) {
        self.give_up();
        self.end_change();
        self.editing = None;
        self.look_for_sticks();
        // Opened again from itself, it still leads back to where it came from first.
        let from_list = match &self.adding {
            Some(adding) => adding.from_list,
            None => self.phone.on && self.dialog == Some(Dialog::Radios),
        };
        self.adding = Some(Adding {
            place: None,
            from_list,
            naming: None,
        });
        self.tablet.sheet = None;
        self.directory.open = false;
        // A phone shows it where it shows its radios, over everything else.
        self.dialog = self.phone.on.then_some(Dialog::Radios);
    }

    /// Opens the page at its second step.
    pub fn show_add_radio_at(&mut self, place: Where) {
        self.show_add_radio();
        self.choose_where(place);
    }

    /// The answer to the first question.
    pub fn choose_where(&mut self, place: Where) {
        if self.adding.is_none() {
            return;
        }
        match place {
            Where::Samples => {
                self.end_add_radio();
                if !self.radios.iter().any(Radio::is_sample) {
                    self.samples = true;
                    self.connect_samples();
                }
                self.tablet.leave();
                self.show(Screen::Receive);
            }
            Where::Transceiver => {
                self.end_add_radio();
                self.tablet.leave();
                let done = self.add_transceiver("");
                if done.is_ok() {
                    self.tablet.rig_open = true;
                    self.open_connections();
                }
                self.or_say(done);
            }
            place => {
                if place == Where::Public {
                    self.directory.open = self.phone.on;
                    self.load_shared();
                }
                if let Some(adding) = &mut self.adding {
                    adding.place = Some(place);
                }
            }
        }
    }

    /// One step back: from the radios to the six cards, from those to where one came from.
    pub fn leave_add_radio(&mut self) {
        self.give_up();
        self.editing = None;
        self.directory.open = false;
        match &mut self.adding {
            // The radio is connected already, so the way back leads to it.
            Some(adding) if adding.naming.is_some() => self.show_added_radio(),
            Some(adding) if adding.place.is_some() => adding.place = None,
            _ => self.end_add_radio(),
        }
    }

    /// Closes the page. The screen below it is as it was.
    pub fn end_add_radio(&mut self) {
        let Some(adding) = self.adding.take() else {
            return;
        };
        self.directory.open = false;
        if self.phone.on && !adding.from_list && self.dialog == Some(Dialog::Radios) {
            self.dialog = None;
        }
    }

    /// The radios on USB, also those that are in use already.
    pub fn plugged_radios(&self) -> Vec<Plugged> {
        let in_use = |address: &str| {
            let mut all = self.radios.iter();
            all.any(|r| crate::config::is_same(self.address(r.device), address))
        };
        self.sticks
            .iter()
            .map(|stick| Plugged {
                name: stick.name.clone(),
                place: crate::which_radio::place_of(&stick.address),
                address: stick.address.clone(),
                in_use: in_use(&stick.address),
            })
            .collect()
    }

    /// Radios in the network that were used before, with when.
    pub fn network_radios_before(&self) -> Vec<(String, String)> {
        let mut all = self.addresses_before();
        all.retain(|a| !usb::is_address(&a.0) && crate::sound_card::name_of(&a.0).is_none());
        all
    }

    /// Connects a radio of the list and shows it.
    pub fn take_listed_radio(&mut self, address: &str) {
        self.connect_again(address);
        if usb::is_address(address) {
            // Nothing is waited for: it is there or it says what is wrong.
            let mut all = self.radios.iter();
            let there = all.any(|r| crate::config::is_same(self.address(r.device), address));
            match there && self.notice.is_none() {
                true => self.ask_radio_name(address),
                false => self.show_added_radio(),
            }
        }
    }

    /// The last step: what the radio that was just connected shall be called.
    pub fn ask_radio_name(&mut self, address: &str) {
        let Some(adding) = &mut self.adding else {
            return;
        };
        adding.naming = Some(address.to_string());
        let name = self.given_name(address).unwrap_or_default().to_string();
        self.texts.insert(crate::which_radio::NAME, name);
        // A phone would cover the button with its keyboard at once.
        if !self.phone.on {
            self.edit(crate::which_radio::NAME);
        }
    }

    /// The radio whose name is asked for.
    pub fn named_radio(&self) -> Option<&Radio> {
        let address = self.adding.as_ref()?.naming.as_ref()?;
        let mut all = self.radios.iter();
        all.find(|r| crate::config::is_same(self.address(r.device), address))
    }

    /// Keeps the typed name and shows the radio.
    pub fn save_radio_name(&mut self) {
        let naming = self.adding.as_ref().and_then(|a| a.naming.clone());
        if let Some(address) = naming {
            let name = self.text(crate::which_radio::NAME).to_string();
            let done = self.name_radio(&address, &name);
            self.or_say(done.map_err(str::to_string));
        }
        self.show_added_radio();
    }

    /// Closes the page and shows Listen, where the new radio is.
    pub fn show_added_radio(&mut self) {
        self.editing = None;
        self.end_add_radio();
        self.dialog = None;
        self.tablet.leave();
        self.show(Screen::Receive);
    }

    /// Opens a station where its radios are.
    pub fn go_to_station(&mut self, address: &str) {
        self.end_add_radio();
        self.tablet.leave();
        self.show_stations();
        self.open_station(address);
    }

    /// Opens the guide for a new station.
    pub fn go_to_new_station(&mut self) {
        self.end_add_radio();
        self.tablet.leave();
        self.show_stations();
        self.show_new_station("");
        self.tablet.station_new = true;
    }

    /// What the page shows, for other programs.
    pub fn add_radio_json(&self) -> serde_json::Value {
        let place = self.adding.as_ref().and_then(|a| a.place);
        let plugged: Vec<_> = self
            .plugged_radios()
            .into_iter()
            .map(|p| {
                serde_json::json!({
                    "name": p.name, "place": p.place, "address": p.address, "in_use": p.in_use,
                })
            })
            .collect();
        serde_json::json!({
            "open": self.adding.is_some(),
            "where": place.map(Where::word),
            "naming": self.adding.as_ref().and_then(|a| a.naming.clone()),
            "places": Where::ALL.map(Where::word),
            "usb": plugged,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_has_a_word_of_its_own() {
        for place in Where::ALL {
            assert_eq!(Where::of_word(place.word()), Some(place));
        }
        assert_eq!(Where::of_word("moon"), None);
    }
}
