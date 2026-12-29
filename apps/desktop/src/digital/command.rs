// SPDX-License-Identifier: MPL-2.0

//! The Digital screen for other programs.

use serde_json::{Value, json};

use super::tabs::{NAMES, WHOLE};
use super::*;

/// Letters of each place in the answer. The chosen one is given as a whole.
const LETTERS: usize = 300;

impl Station {
    /// The part of the tool `digital` that only the Digital screen has. It is opened for it.
    pub fn digital_screen_command(
        &mut self,
        tab: Option<usize>,
        place: Option<String>,
        action: Option<String>,
        favorite: Option<usize>,
    ) -> Result<(), String> {
        if tab.is_none() && place.is_none() && action.is_none() && favorite.is_none() {
            return Ok(());
        }
        if !self.digital.on_own_screen {
            self.show(Screen::Digital);
            self.digital.on_own_screen = true;
        }
        if let Some(tab) = tab {
            let count = self.digital.tabs.all.len();
            if !(1..=count).contains(&tab) {
                return Err(format!("There are {count} tabs"));
            }
            self.open_digital_tab(tab - 1);
        }
        if let Some(place) = place {
            let number = NAMES
                .iter()
                .position(|n| n.eq_ignore_ascii_case(place.trim()));
            self.choose_digital_place(number.ok_or("place is Main, A or B")?);
        }
        if let Some(number) = favorite {
            let all = self.digital_favorites();
            let one = number.checked_sub(1).and_then(|n| all.get(n));
            let one = one.ok_or(format!("There are {} favorites", all.len()))?;
            self.open_favorite(one);
        }
        let open = self.digital.tabs.open;
        match action.as_deref() {
            None => {}
            Some("next_signal") => self.next_signal(true),
            Some("previous_signal") => self.next_signal(false),
            Some("new_tab") => self.add_digital_tab(),
            Some("close_tab") => self.close_digital_tab(open),
            Some("end_place") => self.end_digital_place(self.digital.tabs.active),
            Some("read_again") => self.read_digital_again(),
            Some("save") => {
                let path = self.write_digital_text()?;
                self.say(format!("Saved as {}", path.display()));
                self.list_digital_texts();
            }
            Some("take_announced") => self.take_announced(),
            Some("keep_place") => self.toggle_favorite(),
            Some("hold_speed") => self.toggle_speed_lock(),
            Some(other) => {
                return Err(format!(
                    "There is no action \"{other}\". Possible: next_signal, previous_signal, new_tab, close_tab, end_place, \
                     read_again, save, take_announced, keep_place, hold_speed"
                ));
            }
        }
        Ok(())
    }

    /// What the Digital screen shows beside the text of the chosen place.
    pub fn digital_screen_state(&self) -> Value {
        let rx = self.receivers.get(self.selected_on(Screen::Digital));
        let shift = rx.map_or(0.0, |r| r.frequency - r.received());
        let tabs = &self.digital.tabs;
        let place = |tab: usize, number: usize| {
            let channel = tabs.all[tab].channels[number].as_ref()?;
            let reading = self.reading_of(channel.id)?;
            Some(json!({
                "name": NAMES[number],
                "signal_hz": self.signal_place(tab, number),
                "text": tail(&reading.text.text, LETTERS),
                "quality": (reading.text.quality * 100.0).round() / 100.0,
                "snr_db": reading.text.snr.map(f32::round),
                "imd_db": reading.text.imd.map(f32::round),
                "words_per_minute": reading.text.speed.map(f32::round),
            }))
        };
        let of_tab = |tab: usize| {
            let (mode, reversed) = self.mode_of_tab(tab);
            let places: Vec<_> = (0..NAMES.len()).filter_map(|n| place(tab, n)).collect();
            json!({"tab": tab + 1, "mode": mode, "other_sideband": reversed, "places": places})
        };
        let all: Vec<_> = (0..tabs.all.len()).map(of_tab).collect();
        let favorites = self.digital_favorites();
        let favorites: Vec<_> = favorites.iter().map(|f| f.label()).collect();
        let band = self.reading_of(WHOLE).filter(|_| self.reads_band());
        let signals = band.map(|band| {
            let one = |s: &perfect_sdr_engine::DigitalStation| {
                json!({
                    "signal_hz": s.hz + shift, "text": s.text, "quality": s.quality,
                    "snr_db": s.snr.map(f32::round),
                })
            };
            band.stations.iter().map(one).collect::<Vec<_>>()
        });
        let again = self
            .reading_of(tabs.chosen().id)
            .and_then(|r| r.again.as_ref());
        let mut state = json!({
            "tab": tabs.open + 1,
            "place": NAMES[tabs.active],
            "signal_hz": self.signal_place(tabs.open, tabs.active),
            "tabs": all,
            "favorites": favorites,
            "past": again.map(|a| json!({"seconds": a.seconds, "done": a.done, "text": a.text})),
        });
        if let Some(signals) = signals {
            state["signals"] = signals.into();
        }
        state
    }
}
