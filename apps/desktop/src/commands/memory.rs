// SPDX-License-Identifier: MPL-2.0

//! Memories, their folders and quick marks for other programs.

use serde_json::{Value, json};

use super::{Given, Tool, find, memory_json, tool};
use crate::favorites::{Form, read_controls, tone};
use crate::records::Memory;
use crate::station::*;

pub const TOOL: Tool = tool(
    "memory",
    false,
    "Saves a frequency in the memories, changes, tunes to or deletes one, and does the same with folders and quick marks. The memories are in state \
     with all=true, with the useful frequencies only in list. tune sets the receiver and, if it is connected, everything that the memory holds in the transceiver. It never makes a radio transmit.",
    &[
        (
            "action",
            "string",
            "list, add, set, tune, delete, copy, up, down, add_folder, rename_folder, delete_folder (with the memories in it), \
             hide_folder, show_folder, restore_useful, import, export, mark (keeps the frequency of now without a name), next_mark, \
             last_mark, go_to_mark, delete_mark or clear_marks",
        ),
        (
            "id",
            "string",
            "Id of the memory, for set, tune, delete, copy, up and down",
        ),
        ("name", "string", "Its name, or the new name of a folder"),
        (
            "frequency_hz",
            "number",
            "In Hz. Default for add: that of the selected receiver",
        ),
        ("mode", "string", "AM, NFM, WFM, USB, LSB or CW"),
        (
            "group",
            "string",
            "The folder, such as Satellites, Repeaters, Broadcast, Other or Repeaters/Berlin. A new one is made. For list and export: only this one",
        ),
        ("filter_khz", "number", "Width of the filter. 0 clears it"),
        (
            "shift_hz",
            "number",
            "How far from here the repeater listens, such as -600000. 0 clears it",
        ),
        (
            "tone",
            "string",
            "88.5, TSQL 88.5 or DCS 023. An empty text clears it",
        ),
        (
            "second_hz",
            "number",
            "Second frequency, on which is sent. 0 clears it",
        ),
        (
            "radio_mode",
            "string",
            "The mode by the name that the transceiver has for it",
        ),
        (
            "power",
            "number",
            "Power of the transceiver. Negative clears it",
        ),
        ("note", "string", "Any text"),
        (
            "controls",
            "string",
            "Other controls of the transceiver, such as \"nr=on; att=10\"",
        ),
        (
            "all_from_now",
            "boolean",
            "For add: also keep the filter and, from the transceiver, split, second frequency, mode, tone and repeater shift",
        ),
        (
            "transceiver",
            "boolean",
            "For add, tune and marks: the transceiver and not the receiver. Without a receiver it is always the transceiver",
        ),
        (
            "number",
            "number",
            "For go_to_mark and delete_mark: 1 is the first",
        ),
        (
            "text",
            "string",
            "For import: CSV, CSV of CHIRP, JSON or a list of favourites of Ham Radio Deluxe",
        ),
        ("form", "string", "For export: json (default), csv or chirp"),
    ],
);

impl Station {
    pub(super) fn memory_command(&mut self, given: &Given) -> Result<Value, String> {
        given.check(&TOOL)?;
        let action = given.text("action")?.unwrap_or_default();
        let folder = given.text("group")?;
        let radio = given.truth("transceiver")?.unwrap_or(false);
        let named = || folder.clone().ok_or("This needs a group".to_string());
        let id = || given.text("id")?.ok_or("memory needs an id".to_string());
        match action.as_str() {
            "list" => {
                let useful = self.useful_memories().iter();
                let all = self.memories.iter().chain(useful);
                let wanted = folder.as_deref().unwrap_or("");
                let all = all.filter(|m| crate::favorites::in_folder(&m.group, wanted));
                let mut state = self.favorites_state();
                state["memories"] = all.map(memory_json).collect();
                Ok(state)
            }
            "add" => self.add_given_memory(given),
            "set" => {
                let mut memory = self.memory_by_id(&id()?)?.clone();
                self.fill_memory(&mut memory, given)?;
                self.change_memory(&memory)?;
                Ok(memory_json(self.memory_by_id(&memory.id)?))
            }
            "tune" if radio => self.take_memory_on_radio(&id()?).map(|()| Value::Null),
            "tune" => self.take_memory(&id()?).map(|()| Value::Null),
            "delete" => self.remove_memory(&id()?).map(Value::from),
            "copy" => {
                let new = self.copy_memory(&id()?, folder.as_deref())?;
                Ok(memory_json(&new))
            }
            "up" => self.move_memory(&id()?, -1).map(|()| Value::Null),
            "down" => self.move_memory(&id()?, 1).map(|()| Value::Null),
            "add_folder" => self.add_folder(&named()?).map(Value::from),
            "rename_folder" => {
                let name = given.text("name")?.ok_or("rename_folder needs a name")?;
                self.rename_folder(&named()?, &name).map(Value::from)
            }
            "delete_folder" => self.delete_folder(&named()?).map(Value::from),
            "hide_folder" | "show_folder" => {
                let path = self.known_folder(&named()?)?;
                self.hide_folder(&path, action == "hide_folder")?;
                Ok(self.favorites_state())
            }
            "restore_useful" => self.restore_useful().map(|()| self.favorites_state()),
            "import" => {
                let text = given.text("text")?.ok_or("import needs a text")?;
                self.import_memories(&text).map(Value::from)
            }
            "export" => {
                let form = match given.text("form")?.as_deref() {
                    None | Some("json") => Form::Json,
                    Some("csv") => Form::Csv,
                    Some("chirp") => Form::Chirp,
                    Some(_) => return Err("form must be json, csv or chirp".into()),
                };
                let wanted = folder.as_deref().unwrap_or("");
                let all: Vec<&Memory> =
                    match crate::favorites::in_folder(wanted, crate::favorites::USEFUL) {
                        true => self.useful_memories().iter().collect(),
                        false => self.memories.iter().collect(),
                    };
                let fits = |m: &&Memory| crate::favorites::in_folder(&m.group, wanted);
                let all: Vec<&Memory> = all.into_iter().filter(fits).collect();
                let text = crate::favorites::write(&all, form);
                Ok(json!({"memories": all.len(), "text": text}))
            }
            "mark" => {
                if !self.has_radio() && self.band_words(true).is_none() {
                    return Err("There is no receiver".into());
                }
                self.quick_mark(radio);
                Ok(self.favorites_state())
            }
            "next_mark" | "last_mark" | "go_to_mark" | "delete_mark" => {
                let count = self.quick_marks().len();
                if count == 0 {
                    return Err("There are no quick marks".into());
                }
                let wanted = given.number("number")?.map(|n| n as usize);
                let index = || {
                    let index = wanted.and_then(|n| n.checked_sub(1)).filter(|i| *i < count);
                    index.ok_or(format!("number must be 1 to {count}"))
                };
                match action.as_str() {
                    "next_mark" => self.next_saved(1, radio),
                    "last_mark" => self.next_saved(-1, radio),
                    "go_to_mark" => self.go_to_mark(index()?, radio),
                    _ => self.remove_mark(index()?),
                }
                Ok(self.favorites_state())
            }
            "clear_marks" => {
                self.clear_marks();
                Ok(self.favorites_state())
            }
            _ => Err("action is not one of those that memory has".into()),
        }
    }

    fn add_given_memory(&mut self, given: &Given) -> Result<Value, String> {
        let radio = given.truth("transceiver")?.unwrap_or(false);
        let tuned = self.tuned_place(radio);
        let more = match given.truth("all_from_now")? {
            Some(true) => self.more_from_here(radio),
            _ => Default::default(),
        };
        let mut memory = Memory {
            id: String::new(),
            name: String::new(),
            frequency: tuned.map_or(0.0, |t| t.0),
            mode: tuned.map_or(Mode::Usb, |t| t.1),
            group: "Other".into(),
            more,
        };
        let known = |name| given.has(name) || tuned.is_some();
        if !known("frequency_hz") || !known("mode") {
            return Err("There is no receiver, so frequency_hz and mode are needed".into());
        }
        self.fill_memory(&mut memory, given)?;
        let name = Some(memory.name.as_str()).filter(|n| !n.is_empty());
        let mut new = self.add_memory(name, memory.frequency, memory.mode, &memory.group)?;
        if new.more != memory.more {
            new.more = memory.more;
            if let Err(e) = self.change_memory(&new) {
                self.delete_memory(&new.id)?;
                return Err(e);
            }
        }
        Ok(memory_json(&new))
    }

    /// Changes what was given and nothing else.
    fn fill_memory(&self, memory: &mut Memory, given: &Given) -> Result<(), String> {
        if let Some(name) = given.text("mode")? {
            memory.mode = find("mode", &name, Mode::ALL, |m| m.label())?;
        }
        let place = |name: &str| {
            let hz = given.number(name)?;
            match hz.is_some_and(|hz| {
                !(1.0..=1e12).contains(&hz) && !(hz == 0.0 && name == "second_hz")
            }) {
                true => Err(format!("{name} is not possible")),
                false => Ok(hz),
            }
        };
        memory.frequency = place("frequency_hz")?.unwrap_or(memory.frequency);
        memory.name = given
            .text("name")?
            .unwrap_or(std::mem::take(&mut memory.name));
        memory.group = given
            .text("group")?
            .unwrap_or(std::mem::take(&mut memory.group));
        if given.has("group")
            && crate::favorites::in_folder(&memory.group, crate::favorites::USEFUL)
        {
            return Err("This folder comes with the app. Choose another one".into());
        }
        let more = &mut memory.more;
        let set = |old: &mut Option<f64>, new: Option<f64>, good: fn(f64) -> bool| {
            if let Some(new) = new {
                *old = Some(new).filter(|n| good(*n));
            }
        };
        set(&mut more.width, given.number("filter_khz")?, |w| w > 0.0);
        set(&mut more.shift, given.number("shift_hz")?, |s| s != 0.0);
        set(&mut more.second, place("second_hz")?, |hz| hz > 0.0);
        set(&mut more.power, given.number("power")?, |p| p >= 0.0);
        if let Some(text) = given.text("tone")? {
            let kept = tone(&text);
            if kept.is_none() && !text.trim().is_empty() {
                return Err("tone is one such as 88.5, TSQL 88.5 or DCS 023".into());
            }
            more.tone = kept.unwrap_or_default();
        }
        if let Some(text) = given.text("radio_mode")? {
            more.radio_mode = text.trim().into();
        }
        if let Some(text) = given.text("note")? {
            more.note = text.trim().into();
        }
        if let Some(text) = given.text("controls")? {
            more.controls = read_controls(&text);
        }
        Ok(())
    }
}
