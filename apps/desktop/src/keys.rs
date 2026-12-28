// SPDX-License-Identifier: MPL-2.0

//! Own key combinations: any function that Ctrl+K knows can have one, and so can the digits of a frequency, the steps of
//! every slider and push to talk.
//!
//! The keys the app comes with are entries of the same list, so they can be changed too. Only a few stay as they are,
//! see [`refusal`]. A function is remembered by its name and group, as the search has them, because what there is depends
//! on the radio that is connected.
//!
//! - `keys/combination.rs`: how a combination is written, and which ones are not free
//! - `keys/deeds.rs`: what can be done beside the functions of the search
//! - `keys/talk.rs`: push to talk, which must never stay on
//! - `keys/wheel.rs`: the mouse wheel, its steps, and the digits of the receiver
//! - `keys/page.rs`: the page Keyboard of the settings

pub mod combination;
pub mod deeds;
pub mod page;
pub mod talk;
pub mod wheel;

use std::path::Path;

use gpui::{Context, KeyDownEvent};
use serde_json::{Value, json};

use crate::station::*;
use combination::{refusal, written};
use deeds::Deed;

/// The own keys as JSON. Empty as long as they are the usual ones.
pub const KEYS: &str = "Own keys";
/// What the function for a new key is called.
pub const FIND: &str = "Function for a key";
/// Only typed into, and not kept.
pub const TYPED: [&str; 2] = [FIND, crate::knobs::FIND];

/// More than anybody can remember.
const MOST: usize = 300;

/// The keys the app comes with.
const USUAL: [(&str, &str, &str); 13] = [
    ("up", "Tune up", "Frequency"),
    ("down", "Tune down", "Frequency"),
    ("ctrl-tab", "Next receiver", "Receiver"),
    ("ctrl-shift-tab", "Previous receiver", ""),
    ("m", "Mute or unmute", "Receiver"),
    ("space", "Start or stop", "Radio"),
    ("left", "Back 10 s", ""),
    ("right", "Ahead 10 s", ""),
    ("end", "Live", ""),
    ("secondary-l", "Log contact", "Logbook"),
    ("ctrl-f7", crate::favorites::MARK, "Memories"),
    ("ctrl-f5", crate::favorites::NEXT, "Memories"),
    ("ctrl-f6", crate::favorites::BEFORE, "Memories"),
];

/// A function by its name, and where it is if several have the same.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Named {
    pub name: String,
    pub group: String,
}

impl Named {
    pub fn new(name: impl Into<String>, group: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            group: group.into(),
        }
    }

    pub fn same(&self, other: &Self) -> bool {
        self.name.eq_ignore_ascii_case(&other.name)
            && (self.group == other.group || self.group.is_empty() || other.group.is_empty())
    }
}

/// A key and what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    /// See [`written`].
    pub key: String,
    pub does: Named,
}

/// Waits for a combination to be pressed.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub does: Named,
    /// The key that is replaced.
    pub instead: Option<String>,
}

#[derive(Default)]
pub struct Keys {
    /// The list, and the text it was read from.
    list: Vec<Own>,
    read: Option<String>,
    pub recording: Option<Recording>,
    /// This combination does something else already. The person is asked.
    pub conflict: Option<(String, Recording)>,
    /// Why the combination that was pressed last cannot be used.
    pub refused: Option<String>,
    /// Is done as soon as the functions were collected again.
    waiting: Option<Named>,
    /// Functions of the search were looked for once.
    looked: bool,
    pub talk: talk::Talk,
    pub wheel: wheel::Wheel,
}

/// Reads a list of keys. What is wrong in it is left out, and said.
fn read(value: &Value) -> Result<(Vec<Own>, Vec<String>), String> {
    let all = value.get("keys").unwrap_or(value);
    let all = all.as_array().ok_or("This is no file with keys")?;
    let (mut list, mut wrong) = (Vec::<Own>::new(), Vec::new());
    for entry in all.iter().take(MOST) {
        let text = |name: &str| entry[name].as_str().unwrap_or_default().trim().to_string();
        let does = Named::new(text("function"), text("group"));
        let result = combination::parse(&text("key")).and_then(|key| {
            if does.name.is_empty() {
                return Err(format!("{key} has no function"));
            }
            match refusal(&key, talk::is_talk(&does.name)) {
                Some(reason) => Err(format!("{}: {reason}", combination::shown(&key))),
                None if list.iter().any(|o| o.key == key) => {
                    Err(format!("{} is there twice", combination::shown(&key)))
                }
                None => Ok(key),
            }
        });
        match result {
            Ok(key) => list.push(Own { key, does }),
            Err(e) => wrong.push(e),
        }
    }
    Ok((list, wrong))
}

fn usual() -> Vec<Own> {
    let own = |(key, name, group): (&str, &str, &str)| Own {
        key: combination::parse(key).unwrap_or_default(),
        does: Named::new(name, group),
    };
    // On a Mac the menu at the top has some of them already.
    let in_menu = |o: &Own| cfg!(target_os = "macos") && crate::menus::has_key(&o.key);
    let all = USUAL.map(own).into_iter();
    all.filter(|o| !in_menu(o)).collect()
}

fn to_json(list: &[Own]) -> Value {
    let one = |o: &Own| json!({"key": o.key, "function": o.does.name, "group": o.does.group});
    list.iter().map(one).collect()
}

impl Station {
    /// All keys that do something, the usual ones or those of the person.
    pub fn own_keys(&self) -> Vec<Own> {
        match self.keys.read.as_deref() == Some(self.text(KEYS)) {
            true => self.keys.list.clone(),
            false => Self::read_keys(self.text(KEYS)),
        }
    }

    fn read_keys(text: &str) -> Vec<Own> {
        if text.trim().is_empty() {
            return usual();
        }
        let value = serde_json::from_str(text).unwrap_or_default();
        read(&value).map_or_else(|_| usual(), |(list, _)| list)
    }

    /// They can also change through sync or another program.
    fn renew_keys(&mut self) {
        if self.keys.read.as_deref() != Some(self.text(KEYS)) {
            let text = self.text(KEYS).to_string();
            self.keys.list = Self::read_keys(&text);
            self.keys.read = Some(text);
        }
    }

    fn keep_keys(&mut self, list: &[Own]) {
        let text = match list == usual() {
            true => String::new(),
            false => to_json(list).to_string(),
        };
        self.texts.insert(KEYS, text);
        self.unsaved = true;
        self.renew_keys();
    }

    /// The key of a function, to be shown beside it.
    pub fn key_of(&self, name: &str) -> Option<String> {
        let does = Named::new(name, "");
        let all = self.own_keys();
        let own = all.iter().find(|o| o.does.same(&does))?;
        Some(combination::shown(&own.key))
    }

    /// Gives a function a key. What had it before loses it only if `replace` is set.
    pub fn set_key(
        &mut self,
        key: &str,
        does: Named,
        instead: Option<&str>,
        replace: bool,
    ) -> Result<(), String> {
        let key = combination::parse(key)?;
        if let Some(reason) = refusal(&key, talk::is_talk(&does.name)) {
            return Err(reason.into());
        }
        let mut list = self.own_keys();
        list.retain(|o| Some(o.key.as_str()) != instead);
        if let Some(other) = list.iter().position(|o| o.key == key) {
            if !replace && !list[other].does.same(&does) {
                let (key, name) = (combination::shown(&key), &list[other].does.name);
                return Err(format!("{key} already does this: {name}"));
            }
            list.remove(other);
        }
        if list.len() >= MOST {
            return Err("There are too many keys".into());
        }
        list.push(Own { key, does });
        self.keep_keys(&list);
        Ok(())
    }

    pub fn remove_key(&mut self, key: &str) -> Result<(), String> {
        let key = combination::parse(key)?;
        let mut list = self.own_keys();
        let before = list.len();
        list.retain(|o| o.key != key);
        if list.len() == before {
            return Err(format!("{} does nothing", combination::shown(&key)));
        }
        self.keep_keys(&list);
        Ok(())
    }

    pub fn usual_keys(&mut self) {
        self.keep_keys(&usual());
        self.keys.recording = None;
        self.keys.conflict = None;
        self.say("The keys are the usual ones again");
    }

    pub fn keys_text(&self) -> String {
        let all = json!({"program": "Perfect SDR", "keys": to_json(&self.own_keys())});
        format!("{all:#}\n")
    }

    pub fn load_keys(&mut self, path: &Path) -> Result<String, String> {
        self.take_keys(&crate::picked::text_of(path)?)
    }

    pub fn take_keys(&mut self, text: &str) -> Result<String, String> {
        let value: Value =
            serde_json::from_str(text).map_err(|_| "This is no file with keys".to_string())?;
        let (list, wrong) = read(&value)?;
        if list.is_empty() {
            return Err("There are no keys in this file".into());
        }
        self.keep_keys(&list);
        Ok(match wrong.first() {
            None => "The keys are loaded".into(),
            Some(first) => format!("Some keys are left out. {first}"),
        })
    }

    /// The next combination that is pressed belongs to this function.
    pub fn record_key(&mut self, does: Named, instead: Option<String>) {
        self.editing = None;
        self.keys.refused = None;
        self.keys.conflict = None;
        self.keys.recording = Some(Recording { does, instead });
    }

    /// Whether every key belongs to the list of keys at the moment.
    pub fn records_key(&self) -> bool {
        self.keys.recording.is_some()
    }

    fn key_recorded(&mut self, event: &KeyDownEvent, cx: &Context<Self>) {
        let Some(recording) = self.keys.recording.take() else {
            return;
        };
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            return;
        }
        let key = written(&event.keystroke, cx.platform_info().is_mac());
        let (does, instead) = (recording.does.clone(), recording.instead.clone());
        if let Some(reason) = refusal(&key, talk::is_talk(&does.name)) {
            self.keys.refused = Some(format!("{}: {reason}", combination::shown(&key)));
            // The next try.
            self.keys.recording = Some(recording);
            return;
        }
        self.keys.refused = None;
        if self.set_key(&key, does, instead.as_deref(), false).is_err() {
            self.keys.conflict = Some((key, recording));
        }
    }

    /// The person wants the key for the new function.
    pub fn take_key(&mut self) {
        if let Some((key, Recording { does, instead })) = self.keys.conflict.take() {
            let done = self.set_key(&key, does, instead.as_deref(), true);
            self.or_say(done);
        }
    }

    /// A key before anything else in the window gets it. Returns whether that was all.
    pub fn key_first(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        self.renew_keys();
        if self.records_key() {
            self.key_recorded(event, cx);
            return true;
        }
        if self.is_held_key(event) {
            return true;
        }
        let modifiers = &event.keystroke.modifiers;
        let strong = modifiers.control || modifiers.platform;
        // With AltGr somebody writes a sign.
        if !strong || event.prefer_character_input {
            return false;
        }
        !self.search.is_open() && !self.welcome.is_open() && self.press_own(event, cx)
    }

    /// A key that nothing else needs, while nobody types. Returns whether it does something.
    pub fn key_last(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        self.digit_key(&event.keystroke) || self.press_own(event, cx)
    }

    fn press_own(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let key = written(&event.keystroke, cx.platform_info().is_mac());
        let own = self.keys.list.iter().find(|o| o.key == key);
        let Some(does) = own.map(|o| o.does.clone()) else {
            return false;
        };
        if talk::is_talk(&does.name) {
            self.talk_by_key(&does.name, event, cx);
        } else if !event.is_held || deeds::repeats(&does.name) {
            self.do_named(&does);
        }
        true
    }

    /// Does what has this name, now or as soon as the window is drawn.
    pub fn do_named(&mut self, does: &Named) {
        if let Some(deed) = Deed::named(&does.name) {
            let done = self.do_key_deed(&deed);
            return self.or_say(done);
        }
        match self.function_named(does) {
            Some(function) => self.run_function(&function),
            None => {
                self.keys.waiting = Some(does.clone());
                self.want_functions();
            }
        }
    }

    /// Runs while the window is drawn, after the functions were collected.
    pub fn do_waiting(&mut self) {
        let Some(does) = self.keys.waiting.take() else {
            return;
        };
        match self.function_named(&does) {
            Some(function) => self.run_function(&function),
            None => self.say(format!("This is not there now: {}", does.name)),
        }
    }

    /// Runs all the time.
    pub fn follow_keys(&mut self, cx: &mut Context<Self>) {
        self.renew_keys();
        if !self.keys.looked && self.ticks > 40 && (!self.text(KEYS).is_empty()) {
            // Then the first press does not have to wait.
            self.keys.looked = true;
            self.want_functions();
        }
        let finds = self.editing.is_some_and(|f| TYPED.contains(&f));
        if finds && self.has_no_functions() {
            self.want_functions();
        }
        self.follow_talk(cx);
        self.follow_digit(cx);
    }

    // For other programs

    pub fn keys_state(&self) -> Value {
        let one = |o: &Own| json!({"key": o.key, "shown": combination::shown(&o.key), "function": o.does.name, "group": o.does.group});
        let stay = |(key, why): (&str, &str)| json!({"key": key, "why": why});
        json!({
            "keys": self.own_keys().iter().map(one).collect::<Vec<_>>(),
            "usual": self.text(KEYS).is_empty(),
            "stay": combination::STAY.map(stay),
        })
    }

    /// A function under the name another program uses, if there is one.
    pub fn known_function(&self, name: &str, group: &str) -> Result<Named, String> {
        let does = Named::new(name.trim(), group.trim());
        if talk::is_talk(&does.name) {
            return Ok(does);
        }
        if let Some(deed) = Deed::named(&does.name) {
            return Ok(Named::new(deed.name(), ""));
        }
        match self.function_named(&does) {
            Some(function) => Ok(Named::new(function.name.clone(), function.group.clone())),
            None => Err(format!(
                "There is no function \"{name}\"; search lists the names"
            )),
        }
    }
}

/// For the texts of an info button.
pub const HELP: &[(&str, &str)] = &[
    (
        page::LIST,
        "Every key that does something. Change takes another combination for the same function. Keys do nothing while you type into a \
         field, except together with Ctrl or Cmd.",
    ),
    (
        page::ADD,
        "Look for a function, press Choose key beside it and then the combination. Everything that Ctrl+K finds can have a key, \
         and also push to talk, each digit of a frequency and more or less of every slider.",
    ),
    (
        page::USUAL,
        "Takes away your own keys and brings back those the app came with.",
    ),
    (
        page::SAVE,
        "Writes the keys into a file, for another computer or a friend.",
    ),
    (
        page::LOAD,
        "Takes the keys from such a file, instead of those you have now.",
    ),
    (
        talk::TALK,
        "Holds the key of the transceiver as long as the key or button is down, and lets it go when it comes up, when the window \
         loses the focus, and after the longest time for sending. Allow transmitting has to be on.",
    ),
    (
        talk::HERE,
        "The same with the microphone of this device instead of that of the radio.",
    ),
    (
        wheel::ROUND,
        "Turning the wheel away from you tunes down instead of up. This also counts for the digits.",
    ),
    (
        wheel::BY_MODE,
        "Uses a step for the mode you listen in, instead of the same step everywhere. Choosing a step where you listen switches this \
         off again.",
    ),
    (
        wheel::COARSE,
        "Tunes with the coarse steps instead of the fine ones. Give it a key to change between them.",
    ),
    (
        wheel::STEPS[0].0,
        "How far one notch of the wheel or an arrow key tunes in CW and on the FT8 screen.",
    ),
    (wheel::STEPS[1].0, "The same while Coarse steps is on."),
    (
        wheel::STEPS[2].0,
        "How far one notch of the wheel or an arrow key tunes in LSB and USB.",
    ),
    (wheel::STEPS[3].0, "The same while Coarse steps is on."),
    (
        wheel::STEPS[4].0,
        "How far one notch of the wheel or an arrow key tunes in AM and FM.",
    ),
    (wheel::STEPS[5].0, "The same while Coarse steps is on."),
];

#[cfg(test)]
mod tests {
    use super::combination::plain;
    use super::*;

    #[test]
    fn a_file_with_mistakes_is_read_as_far_as_possible() {
        let file = json!({"keys": [
            {"key": "Ctrl+Shift+A", "function": "Mute or unmute"},
            {"key": "7", "function": "Live"},
            {"key": "f5"},
            {"key": "shift-ctrl-a", "function": "Live"},
            {"key": "f6", "function": "Live", "group": "Now"},
        ]});
        let (list, wrong) = read(&file).unwrap();
        let keys: Vec<&str> = list.iter().map(|o| o.key.as_str()).collect();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[1], "f6");
        assert_eq!(wrong.len(), 3, "{wrong:?}");
        assert!(read(&json!({"other": 1})).is_err());
    }

    #[test]
    fn the_usual_keys_are_allowed() {
        for own in usual() {
            assert_eq!(refusal(&own.key, false), None, "{}", own.key);
        }
        assert_eq!(read(&to_json(&usual())).unwrap().0, usual());
    }

    #[test]
    fn every_function_of_the_usual_keys_can_be_shown() {
        assert!(plain("up"));
        assert!(!plain("secondary-l"));
    }
}
