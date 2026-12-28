// SPDX-License-Identifier: MPL-2.0

//! The settings in the radio's own menu: reading and changing them by their number. For some radios their names are known,
//! see `crates/rig/src/menu.rs`.

use std::collections::{BTreeMap, VecDeque};
use std::sync::mpsc::{Receiver, TryRecvError};

use perfect_sdr_rig::MenuItem;

use super::panel::Run;
use super::*;

/// Letters or a number, which make the list shorter.
pub const FIND: &str = "Find a menu setting";
/// For a setting that is not in a list.
pub const NUMBER: &str = "Number of the menu setting";
pub const VALUE: &str = "Value of the menu setting";
/// Fields that begin empty after a start.
pub const TYPED: [&str; 3] = [FIND, NUMBER, VALUE];

type Answer = Result<String, String>;

/// What is known of the menu of the connected radio.
#[derive(Default)]
pub struct Shelf {
    values: BTreeMap<u32, Answer>,
    /// Still to be read, and the one that is.
    next: VecDeque<u32>,
    waits: Option<(u32, Receiver<Answer>)>,
    /// The one that is being changed. Its value goes into the field as soon as it is there.
    pub open: Option<u32>,
    fills: bool,
}

impl Shelf {
    pub fn value(&self, number: u32) -> Option<&Answer> {
        self.values.get(&number)
    }

    /// Whether more than the setting that was just opened or changed is still to be read.
    pub fn reads_all(&self) -> bool {
        self.next.len() > 1
    }

    fn waits_for(&self, number: u32) -> bool {
        self.waits.as_ref().is_some_and(|w| w.0 == number) || self.next.contains(&number)
    }

    /// For other programs.
    pub fn values(&self) -> Value {
        let known = self.values.iter().map(|(number, value)| {
            let value = match value {
                Ok(value) => json!(value),
                Err(reason) => json!({"error": reason}),
            };
            (number.to_string(), value)
        });
        Value::Object(known.collect())
    }

    /// What is shown for a setting.
    pub fn words(&self, number: u32) -> String {
        match self.value(number) {
            _ if self.waits_for(number) => "\u{2026}".into(),
            Some(Ok(value)) => value.clone(),
            Some(Err(_)) => "\u{2013}".into(),
            None => String::new(),
        }
    }
}

impl Station {
    fn with_menu(&self) -> Result<(), String> {
        self.connected_transceiver_at_all()?;
        match self.transceiver.status.portrait.menu {
            true => Ok(()),
            false => Err("The menu of this radio cannot be read from the computer".into()),
        }
    }

    pub(super) fn follow_menu(&mut self) {
        let shelf = &mut self.transceiver.menu;
        if let Some((number, waits)) = &shelf.waits {
            let answer = match waits.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("the connection is gone".into()),
            };
            let number = *number;
            shelf.waits = None;
            if shelf.open == Some(number) && std::mem::take(&mut shelf.fills) {
                let text = answer.clone().unwrap_or_default();
                self.texts.insert(VALUE, text);
            }
            shelf.values.insert(number, answer);
        }
        if self.transceiver.status.connection != Connection::Connected {
            shelf.next.clear();
            return;
        }
        let Some((_, rig)) = &self.transceiver.rig else {
            return;
        };
        if let Some(number) = shelf.next.pop_front() {
            shelf.waits = Some((number, rig.read_menu(number)));
        }
    }

    /// Asks for one setting. Its value is there a moment later.
    pub fn read_menu(&mut self, number: u32) -> Result<(), String> {
        self.with_menu()?;
        let shelf = &mut self.transceiver.menu;
        if !shelf.waits_for(number) {
            shelf.next.push_front(number);
        }
        Ok(())
    }

    /// Reads every setting whose number is known, or stops doing so.
    pub fn read_whole_menu(&mut self) {
        if self.transceiver.menu.reads_all() {
            return self.transceiver.menu.next.clear();
        }
        let items = &self.transceiver.status.portrait.menu_items;
        self.transceiver.menu.next = items.iter().map(|i| i.number).collect();
    }

    /// Changes one setting and reads it again.
    pub fn write_menu(&mut self, number: u32, value: &str) -> Result<(), String> {
        let answer = self.set_in_menu(number, value)?;
        self.transceiver.menu.waits = Some((number, answer));
        Ok(())
    }

    /// The same, for whoever waits for the answer.
    pub(super) fn set_in_menu(
        &mut self,
        number: u32,
        value: &str,
    ) -> Result<Receiver<Answer>, String> {
        self.with_menu()?;
        if value.trim().is_empty() {
            return Err("Type the new value first".into());
        }
        let (_, rig) = (self.transceiver.rig.as_ref()).ok_or("The transceiver is not connected")?;
        let answer = rig.write_menu(number, value.trim());
        // What was asked before would come with the old value.
        let next = &mut self.transceiver.menu.next;
        next.retain(|n| *n != number);
        next.push_front(number);
        Ok(answer)
    }

    /// Opens a setting to change it, or closes it again.
    pub fn open_menu_setting(&mut self, number: u32) {
        let shelf = &mut self.transceiver.menu;
        self.editing = None;
        if shelf.open == Some(number) {
            shelf.open = None;
            return;
        }
        (shelf.open, shelf.fills) = (Some(number), true);
        self.texts.insert(VALUE, String::new());
        let done = self.read_menu(number);
        self.or_say(done);
    }

    pub fn read_typed_menu(&mut self) {
        match self.text(NUMBER).trim().parse() {
            Ok(number) => {
                self.transceiver.menu.open = None;
                self.open_menu_setting(number);
            }
            Err(_) => self.say("Type the number of the setting, as the manual has it"),
        }
    }

    pub fn write_typed_menu(&mut self) {
        let Some(number) = self.transceiver.menu.open else {
            return;
        };
        let value = self.text(VALUE).to_string();
        let done = self.write_menu(number, &value);
        self.transceiver.menu.fills = done.is_ok();
        self.or_say(done);
    }

    /// The known settings that fit to what was typed.
    pub fn menu_shown(&self) -> Vec<&MenuItem> {
        let typed = self.text(FIND).trim().to_lowercase();
        let number: Option<u32> = typed.parse().ok();
        let fits = |i: &&MenuItem| {
            number == Some(i.number)
                || typed
                    .split_whitespace()
                    .all(|part| i.label.to_lowercase().contains(part))
        };
        let items = &self.transceiver.status.portrait.menu_items;
        items.iter().filter(fits).collect()
    }

    pub(super) fn menu_list(&self) -> Value {
        let shelf = &self.transceiver.menu;
        let items = self.transceiver.status.portrait.menu_items.iter();
        let items = items.map(|i| {
            let value = shelf.value(i.number).and_then(|v| v.as_ref().ok());
            json!({"menu": i.number, "label": i.label, "choices": i.values, "value": value})
        });
        json!({
            "menu_can_be_read": self.transceiver.status.portrait.menu,
            "menu": items.collect::<Vec<_>>(),
        })
    }

    /// Each setting for the search.
    pub(super) fn menu_functions(&self) -> Vec<(String, Run)> {
        let items = self.transceiver.status.portrait.menu_items.iter();
        let items = items.map(|i| {
            let number = i.number;
            let run = move |s: &mut Self| {
                s.show(Screen::Rig);
                s.set_option(PAGE, "Menu");
                s.texts.insert(FIND, number.to_string());
                s.transceiver.menu.open = None;
                s.open_menu_setting(number);
            };
            let label = format!("Menu of the radio: {} {}", i.number, i.label);
            (label, Box::new(run) as Run)
        });
        items.collect()
    }

    /// Whether the chosen radio can be switched on from here, and is not there yet.
    pub fn can_switch_on(&self) -> bool {
        let way = self.option(WAY);
        [setup::CABLE, setup::LAN].contains(&way)
            && !self.rig_is_there()
            && setup::model(self.option(setup::MODEL)).is_some_and(|m| m.item("power_on").is_some())
    }

    /// Wakes the radio and connects it.
    pub fn switch_radio_on(&mut self) {
        if !self.can_switch_on() {
            return self.say("This radio cannot be switched on from here");
        }
        if !self.is_on(SWITCH) {
            self.toggle(SWITCH);
        }
        self.follow_this_transceiver();
        if let Some((_, rig)) = &self.transceiver.rig {
            rig.switch_on();
            self.say("The radio is being switched on, which takes a few seconds");
        }
    }
}
