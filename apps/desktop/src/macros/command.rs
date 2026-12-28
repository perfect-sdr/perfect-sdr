// SPDX-License-Identifier: MPL-2.0

//! What other programs can do with macros. A text goes on the air only if a person has allowed it in the app, as always.

use std::path::Path;

use serde_json::{Value, json};

use super::fields::Kind;
use super::*;
use crate::commands::Given;

/// The actions, with those that change something for good last.
const ACTIONS: [&str; 17] = [
    "list",
    "fields",
    "preview",
    "press",
    "use set",
    "save",
    "copy",
    "move",
    "delete",
    "new set",
    "copy set",
    "rename set",
    "delete set",
    "take over",
    "load file",
    "save file",
    "reset",
];

pub const ABOUT_TOOL: &str = "Macros: texts for Morse code and the digital modes that are sent with one press, in named sets. list tells the sets and the \
     macros of the set in use, with their places. press does what a macro says: it sends its text, saves the contact or sets the \
     transceiver. As with digital, it stays a test in a recording until a person has allowed transmitting in the app. Never press one \
     without being asked to. save writes a macro at a place, or a new one without a place; what is not given stays as it is. fields \
     tells the words in braces that are filled in and what they are now, preview fills in a text without sending it.";

pub const ARGUMENTS: &[(&str, &str, &str)] = &[
    (
        "action",
        "string",
        "list (default), fields, preview, press, use set, save, copy, move, delete, new set, copy set, rename set, delete set, take over, load file, save file, or reset, which brings back the sets that came with the app",
    ),
    (
        "place",
        "number",
        "The place of a macro in the set, from 1 on",
    ),
    ("to", "number", "For move: the new place"),
    (
        "title",
        "string",
        "Name of the macro. It also finds one for press, copy, move and delete",
    ),
    ("button", "string", "Short name for its button"),
    ("group", "string", "The group in which it is shown"),
    (
        "text",
        "string",
        "What it sends, with words in braces. Commands for the transceiver stand in lines between {{radio and }}",
    ),
    (
        "modes",
        "string",
        "The kinds of modes that show it, with commas between them, such as CW, PSK. Empty: all",
    ),
    ("shown", "boolean", "Whether it has a button"),
    (
        "only_into_field",
        "boolean",
        "The text is not sent, only written into the field",
    ),
    (
        "signal_goes_on",
        "boolean",
        "The signal goes on after the text until somebody stops it",
    ),
    ("new_line", "boolean", "Begins on a new line"),
    (
        "clear_field",
        "boolean",
        "Empties the field for typing first",
    ),
    (
        "set",
        "string",
        "Name of a set. For use set and take over: which one. For new set, copy set and rename set: its new name",
    ),
    (
        "replace",
        "boolean",
        "For take over: throws away what is in the set in use. Without it the macros are added",
    ),
    (
        "file",
        "string",
        "For load file: the path of a file with macros. For save file: where it goes, by default into the documents",
    ),
];

impl Station {
    fn macro_json(&self, place: usize, one: &Macro) -> Value {
        let number = self.macros_shown().into_iter().find(|m| m.1 == place);
        json!({
            "place": place + 1,
            "title": one.title,
            "button": one.button,
            "group": one.group,
            "text": one.text,
            "modes": one.modes,
            "shown": !one.is_off,
            "only_into_field": one.waits,
            "signal_goes_on": one.stays,
            "new_line": one.new_line,
            "clear_field": one.clears,
            "ready": number.map(|n| n.0 + 1),
            "key": number.map(|n| key_words(n.0)).filter(|k| !k.is_empty()),
        })
    }

    /// The sets, and the macros of the one in use.
    pub fn macros_json(&self) -> Value {
        let sets = &self.macros.sets;
        let names: Vec<_> = sets.all.iter().map(|s| &s.name).collect();
        let macros = sets.used().macros.iter().enumerate();
        let macros: Vec<_> = macros.map(|(i, one)| self.macro_json(i, one)).collect();
        json!({
            "sets": names,
            "set": sets.used().name,
            "macros": macros,
            "again_in_seconds": self.macro_waits(),
            "sending": self.outgoing_state(),
        })
    }

    fn macro_place(&self, given: &Given) -> Result<Option<usize>, String> {
        let macros = &self.macros.sets.used().macros;
        if let Some(place) = given.whole("place")? {
            let is_there = (1..=macros.len()).contains(&place);
            return match is_there {
                true => Ok(Some(place - 1)),
                false => Err(format!(
                    "There is no macro {place}, the set has {}",
                    macros.len()
                )),
            };
        }
        let Some(title) = given.text("title")? else {
            return Ok(None);
        };
        let same = |m: &Macro| m.title.eq_ignore_ascii_case(title.trim());
        Ok(macros.iter().position(same))
    }

    fn set_named(&self, given: &Given) -> Result<usize, String> {
        let name = given.text("set")?.ok_or("Which set?")?;
        let names: Vec<&str> = self
            .macros
            .sets
            .all
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        self.macros
            .sets
            .place(&name)
            .ok_or_else(|| format!("There is no set \"{name}\". Possible: {}", names.join(", ")))
    }

    /// The macro with everything that was given, and the rest as it was.
    fn macro_given(&self, given: &Given, before: Macro) -> Result<Macro, String> {
        let mut one = before;
        for (name, part) in [
            ("title", &mut one.title),
            ("button", &mut one.button),
            ("group", &mut one.group),
            ("text", &mut one.text),
        ] {
            if let Some(text) = given.text(name)? {
                *part = text;
            }
        }
        for (name, part) in [
            ("only_into_field", &mut one.waits),
            ("signal_goes_on", &mut one.stays),
            ("new_line", &mut one.new_line),
            ("clear_field", &mut one.clears),
        ] {
            if let Some(on) = given.truth(name)? {
                *part = on;
            }
        }
        if let Some(shown) = given.truth("shown")? {
            one.is_off = !shown;
        }
        if let Some(modes) = given.text("modes")? {
            let known = families();
            let modes = modes.split(',').map(str::trim).filter(|m| !m.is_empty());
            let modes = modes.map(|mode| {
                let found = known.iter().find(|f| f.eq_ignore_ascii_case(mode));
                found.map(|f| f.to_string()).ok_or_else(|| {
                    format!(
                        "There is no kind \"{mode}\". Possible: {}",
                        known.join(", ")
                    )
                })
            });
            one.modes = modes.collect::<Result<_, String>>()?;
        }
        Ok(one)
    }

    fn fields_json(&self) -> Value {
        let mode = self.mode_to_send();
        let all = super::fields::FIELDS.iter().map(|field| {
            let value = match field.kind {
                Kind::Does => None,
                _ => self.field_value(field.name, "", mode, 0).ok(),
            };
            json!({
                "field": format!("{{{}}}", field.name),
                "about": field.about,
                "group": field.kind.label(),
                "now": value,
            })
        });
        json!({ "fields": all.collect::<Vec<_>>() })
    }

    pub fn macro_command(&mut self, given: &Given) -> Result<Value, String> {
        let action = given.text("action")?.unwrap_or("list".into());
        let place = self.macro_place(given)?;
        let needed = place.ok_or("Which macro? Give its place or its title");
        // Every kind is looked at, so that a wrong one is told whatever the action is.
        let one = self.macro_given(given, Macro::default())?;
        let (set, file) = (given.text("set")?, given.text("file")?);
        let (to, replaces) = (given.whole("to")?, given.truth("replace")? == Some(true));
        let name = |usual: &str| set.clone().unwrap_or(usual.into());
        let mut said = None;
        match action.trim().to_lowercase().as_str() {
            "list" | "" => {}
            "fields" => return Ok(self.fields_json()),
            "preview" => {
                let text = given.text("text")?.ok_or("Which text?")?;
                let filled = self.fill_macro(&text, self.mode_to_send())?;
                let acts = filled.acts.iter().map(|a| a.1.words());
                return Ok(json!({"text": filled.text, "does": acts.collect::<Vec<_>>()}));
            }
            "press" => {
                let one = self.macros.sets.used().macros[needed?].clone();
                self.macros.again = None;
                self.send_macro(&one)?;
                return Ok(json!({"sending": self.outgoing_state()}));
            }
            "use set" => {
                let place = self.set_named(given)?;
                self.use_macro_set(place);
            }
            "save" => {
                // A title alone belongs to the macro that has it already.
                let one = match place {
                    Some(place) => {
                        let before = self.macros.sets.used().macros[place].clone();
                        self.macro_given(given, before)?
                    }
                    None if one.title.is_empty() && one.text.is_empty() => {
                        return Err("Give a title and a text".into());
                    }
                    None => {
                        // At the end, where a list grows.
                        self.macros.selected = self.macros.sets.used().macros.len();
                        one
                    }
                };
                self.put_macro_at(place, one)?;
            }
            "copy" => self.copy_macro(needed?)?,
            "move" => {
                let (from, to) = (
                    needed?,
                    to.filter(|t| *t > 0).ok_or("Move it to which place?")?,
                );
                self.move_macro(from, to as isize - 1 - from as isize);
            }
            "delete" => said = Some(self.delete_macro(needed?)?),
            "new set" => self.add_macro_set(&name("My macros"), false)?,
            "copy set" => self.add_macro_set(&name(&self.macro_set_name()), true)?,
            "rename set" => self.rename_macro_set(&set.ok_or("Give the new name as set")?)?,
            "delete set" => {
                if set.is_some() {
                    let place = self.set_named(given)?;
                    self.use_macro_set(place);
                }
                let open = self.dialog;
                said = Some(self.delete_macro_set()?);
                self.dialog = open;
            }
            "reset" => {
                let open = self.dialog;
                said = Some(self.reset_macros()?);
                self.dialog = open;
            }
            "take over" => {
                let from = self.set_named(given)?;
                said = Some(self.take_macros(from, replaces)?);
            }
            "load file" => {
                let file = file.ok_or("Which file?")?;
                said = Some(self.load_macros_from(Path::new(&file))?);
            }
            "save file" => {
                said = Some(match file {
                    Some(file) if Path::new(&file).exists() => {
                        return Err(format!("{file} exists already"));
                    }
                    Some(file) => self.save_macros_to(Path::new(&file))?,
                    None => self.save_macros_in_documents()?,
                });
            }
            other => {
                return Err(format!(
                    "There is no action \"{other}\". Possible: {}",
                    ACTIONS.join(", ")
                ));
            }
        }
        let mut all = self.macros_json();
        if let Some(said) = said {
            // Without the marks around names that keep them from being translated.
            all["done"] = json!(said.replace('\u{2060}', ""));
        }
        Ok(all)
    }
}
