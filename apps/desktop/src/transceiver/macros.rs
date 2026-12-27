// SPDX-License-Identifier: MPL-2.0

//! Commands of the person for the transceiver, and macros: steps kept under a name, see `macros/steps.rs`.
//!
//! [`Station::run_macro`] starts one from anywhere. `macros/run.rs` goes through its steps, `macros/hrd.rs` reads those
//! of Ham Radio Deluxe, and `tablet/rig/macros.rs` is the page. Nothing here makes a radio transmit unless the person
//! has switched that on: every step goes the same way as a button.

mod hrd;
mod run;
mod steps;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use gpui::{Keystroke, SharedString};
use perfect_sdr_rig::{Control, Definition, Kind, Traced};

use super::panel::{Run as Press, meant};
use super::*;
use crate::files::{self, Folder};
use crate::records::FileWish;
use crate::words::raw;

/// The macros of the person, as JSON.
pub const MACROS: &str = "Transceiver macros";
/// The kinds of values that a snapshot leaves out.
pub const LEFT_OUT: &str = "Left out of snapshots";
pub const NAME: &str = "Macro name";
pub const GROUP: &str = "Group of the macro";
pub const ABOUT: &str = "Macro description";
/// The line of the steps that is being typed.
pub const LINE: &str = "Macro step";
pub const FIND: &str = "Find a macro";
pub const COMMAND: &str = "Command to the radio";
/// The fields that are only typed into.
pub const TYPED: [&str; 6] = [NAME, GROUP, ABOUT, LINE, FIND, COMMAND];
/// All texts there have to be.
pub const TEXTS: [&str; 8] = [MACROS, LEFT_OUT, NAME, GROUP, ABOUT, LINE, FIND, COMMAND];

/// The group of what was kept with one press.
pub const SNAPSHOTS: &str = "Snapshots";
/// What a snapshot can have, in the order in which it is brought back.
pub const KINDS: [&str; 5] = [
    "Frequency",
    "Mode",
    "Filter",
    "Receiving",
    "Values for sending",
];

/// What the tool `transceiver` can do with macros.
pub const ACTIONS: [&str; 9] = [
    "list_macros",
    "save_macro",
    "delete_macro",
    "run_macro",
    "stop_macro",
    "snapshot",
    "import_macros",
    "export_macros",
    "trace",
];

/// Largest file with macros that is read. A thousand macros are far less.
const LARGEST: u64 = 5 << 20;

pub const HELP: &[(&str, &str)] = &[
    (
        "Macros",
        "A macro does several things with your radio one after the other when you press its button. It stops at the first thing the radio \
         refuses and says in which line. Macros are for all radios or for one model.",
    ),
    (
        "Macro steps",
        "One step in each line, for example: frequency 14.200 MHz, mode USB, power 50, @ 250 for a pause in ms, or a command from the manual \
         of your radio such as FA00014200000; or 06-01. A line with # is a remark. Add writes the lines for you.",
    ),
    (
        "Snapshot",
        "Keeps how your radio is set right now as a macro. Running it brings everything back: first the frequency and the mode, then the rest. \
         What could make the radio transmit is never in it.",
    ),
    (
        "Macro import",
        "Reads a file with macros of this app, or HRD Macros and HRD Custom Defs of Ham Radio Deluxe. What is not understood stays in the \
         macro as a remark, and is listed here.",
    ),
    (
        "Command tester",
        "Sends one command to the radio and shows its answer. The list below it shows everything that goes to the radio and comes back, in hex \
         and as text. Passwords are never in it.",
    ),
];

/// Steps under a name.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Macro {
    pub name: String,
    pub group: String,
    pub about: String,
    /// Maker and model of the only radio it is for. Empty for all.
    pub radio: String,
    pub steps: String,
    /// Has a button on the page of the radio.
    pub button: bool,
}

impl Macro {
    fn read(value: &Value) -> Option<Self> {
        // Before there were steps it was a name and a command.
        if let [name, command] = value.as_array().map_or(&[][..], |a| a) {
            return Some(Self {
                name: name.as_str()?.into(),
                steps: command.as_str()?.into(),
                button: true,
                ..Default::default()
            });
        }
        let text = |key: &str| value[key].as_str().unwrap_or_default().to_string();
        Some(Self {
            name: Some(text("name")).filter(|n| !n.trim().is_empty())?,
            group: text("group"),
            about: text("description"),
            radio: text("radio"),
            steps: text("steps"),
            button: value["button"].as_bool().unwrap_or(true),
        })
    }

    fn json(&self) -> Value {
        json!({
            "name": self.name, "group": self.group, "description": self.about, "radio": self.radio,
            "steps": self.steps, "button": self.button,
        })
    }

    fn is(&self, name: &str) -> bool {
        self.name.trim().to_lowercase() == name.trim().to_lowercase()
    }

    fn is_for(&self, radio: Option<&str>) -> bool {
        self.radio.is_empty() || radio.is_some_and(|r| r.eq_ignore_ascii_case(&self.radio))
    }
}

fn read_all(text: &str) -> Vec<Macro> {
    let all: Value = serde_json::from_str(text).unwrap_or_default();
    let all = all.as_array().cloned().unwrap_or_default();
    all.iter().filter_map(Macro::read).collect()
}

fn write_all(all: &[Macro]) -> Value {
    all.iter().map(Macro::json).collect()
}

/// A command and what the radio said.
#[derive(Default)]
pub struct Asked {
    command: String,
    waits: Option<Receiver<Result<String, String>>>,
    answer: Option<Result<String, String>>,
}

impl Asked {
    pub fn words(&self) -> Option<String> {
        if self.command.is_empty() {
            return None;
        }
        Some(match &self.answer {
            None => format!("{}: waiting for the answer", self.command),
            Some(Ok(answer)) if answer.is_empty() => format!("{}: done", self.command),
            Some(Ok(answer)) => format!("{}: {answer}", self.command),
            Some(Err(reason)) => format!("{}: {reason}", self.command),
        })
    }
}

/// What this has to do with the connected radio.
#[derive(Default)]
pub struct AtRadio {
    asked: Asked,
    run: Option<run::Run>,
    /// How the last macro ended.
    ended: Option<Result<String, String>>,
    /// What the radio has just refused.
    pub refused: Option<String>,
}

/// A macro that is being changed.
#[derive(Default)]
pub struct Editor {
    /// As it was.
    old: Option<Macro>,
    pub radio: String,
    pub button: bool,
    pub lines: Vec<String>,
    /// The line that is in the field [`LINE`].
    pub line: usize,
    /// What is chosen to be added: the name of a control, or something of [`Station::macro_choices`].
    pub adding: Option<String>,
    pub problem: Option<String>,
}

/// What an import has done.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Report {
    pub taken: usize,
    /// They were there already.
    pub known: usize,
    /// The macro, the line and why it was not understood.
    pub not_understood: Vec<(String, String, String)>,
    /// The macro and a step whose number may be counted in another way.
    pub to_check: Vec<(String, String)>,
    pub notes: Vec<String>,
}

/// The state of the page.
#[derive(Default)]
pub struct Macros {
    /// The open group. Nothing shows all.
    pub group: Option<String>,
    pub arranging: bool,
    pub editor: Option<Editor>,
    pub report: Option<Report>,
    /// All macros as they were before the last import or deletion.
    pub before: Option<String>,
    /// The choice of what a snapshot has is open.
    pub choosing: bool,
    /// Everything that goes to the radio is noted.
    pub tracing: bool,
    /// The list as it was when it was stopped.
    pub held: Option<Vec<Traced>>,
}

/// Whether switching this on could make a radio transmit, on any radio.
fn can_send(name: &str) -> bool {
    ["ptt", "vox", "tune", "tuner", "break_in"].contains(&name)
        || rig::definitions()
            .iter()
            .any(|d| d.item(name).is_some_and(|i| i.sends))
}

/// To which of [`KINDS`] a control belongs.
fn kind_in_snapshot(name: &str) -> usize {
    let begins = |all: &[&str]| all.iter().any(|a| name.starts_with(a));
    match name {
        "b" | "vfo" | "split" | "memory_mode" => 0,
        "b_mode" | "data_mode" => 1,
        _ if begins(&["rit", "xit"]) => 0,
        "filter" | "width" | "shift" => 2,
        _ if begins(&["pbt", "notch", "filter"]) => 2,
        "power" | "mic" | "speed" | "pitch" => 4,
        _ if begins(&["compress", "monitor"]) => 4,
        _ => 3,
    }
}

/// A value of a control as it is written in a step. Nothing for what has none.
fn value_in_step(control: &Control, value: f64) -> Option<String> {
    Some(match &control.kind {
        Kind::Frequency => steps::written(value),
        Kind::Switch => if value > 0.0 { "on" } else { "off" }.into(),
        Kind::Choice(all) => all.get(value as usize)?.clone(),
        Kind::Level {
            low, high, step, ..
        } => {
            let whole = value.round();
            if step.fract() == 0.0 && (*low..=*high).contains(&whole) {
                format!("{whole:.0}")
            } else {
                format!("{value}")
            }
        }
        Kind::Action | Kind::Meter { .. } => return None,
    })
}

/// How a control is called in a step. One letter would look like a command.
fn name_in_step(control: &Control) -> &str {
    match control.name.len() {
        0 | 1 => &control.label,
        _ => &control.name,
    }
}

/// A moment as hours, minutes and seconds, in UTC.
fn time_of(at: std::time::SystemTime) -> String {
    let since = at.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let (seconds, ms) = (since.as_secs() % 86_400, since.subsec_millis());
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    format!("{hours:02}:{minutes:02}:{:02}.{ms:03}", seconds % 60)
}

/// Bytes in hex, and as text with points for what is no letter.
pub fn spelled(bytes: &[u8]) -> (String, String) {
    let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
    let letter = |b: &u8| match b {
        0x20..=0x7e => char::from(*b),
        _ => '.',
    };
    (hex.join(" "), bytes.iter().map(letter).collect())
}

/// Without the marks around what people wrote, for other programs.
pub(super) fn plain(text: &str) -> String {
    text.replace('\u{2060}', "")
}

impl Station {
    // The radio

    /// The file of the connected radio, if it is one that has a file.
    fn radio_definition(&self) -> Option<Arc<Definition>> {
        let (which, _) = self.transceiver.rig.as_ref()?;
        let name = self.transceiver.status.portrait.name.as_deref();
        let named = |maker: &str| {
            let fits = |d: &&Arc<Definition>| d.maker == maker && Some(d.name.as_str()) == name;
            rig::definitions().iter().find(fits).cloned()
        };
        let Some(address) = which.address() else {
            // The station says only the name.
            let is_it = |d: &&Arc<Definition>| Some(d.title().as_str()) == name;
            return rig::definitions().iter().find(is_it).cloned();
        };
        match address {
            Address::Radio { radio, .. } if radio.family => {
                Some(named(&radio.maker).unwrap_or_else(|| radio.clone()))
            }
            Address::Radio { radio, .. } | Address::Pretend(radio) => Some(radio.clone()),
            Address::Icom { .. } => named("Icom").or_else(|| rig::definition("icom-modern")),
            _ => None,
        }
    }

    /// Maker and model of the connected radio, as macros remember it.
    pub fn radio_model(&self) -> Option<String> {
        self.connected_transceiver_at_all().ok()?;
        let name = || self.transceiver.status.portrait.name.clone();
        self.radio_definition().map(|d| d.title()).or_else(name)
    }

    /// Names and labels of everything the connected radio has.
    fn names_at_radio(&self) -> Vec<(String, String)> {
        let all = self.transceiver.status.portrait.controls.iter();
        all.map(|c| (c.name.clone(), c.label.clone())).collect()
    }

    // Commands

    /// Hands a command to the radio, and remembers it as the last one.
    fn ask_the_radio(&mut self, command: &str) -> Result<Receiver<Result<String, String>>, String> {
        self.connected_transceiver_at_all()?;
        if !self.transceiver.status.portrait.raw {
            return Err("This connection takes no commands".into());
        }
        let command = command.trim();
        if command.is_empty() {
            return Err("Type a command from the manual of your radio".into());
        }
        let rig = self.transceiver.rig.as_ref();
        let (_, rig) = rig.ok_or("The transceiver is not connected")?;
        let answer = rig.raw(command);
        self.transceiver.command.asked = Asked {
            command: command.into(),
            ..Default::default()
        };
        Ok(answer)
    }

    /// Sends a command as the manual of the radio has it. What it answers is shown a moment later.
    pub fn command_transceiver(&mut self, command: &str) -> Result<(), String> {
        let answer = self.ask_the_radio(command)?;
        self.transceiver.command.asked.waits = Some(answer);
        Ok(())
    }

    /// The last command and its answer.
    pub fn last_command(&self) -> Option<String> {
        self.transceiver.command.asked.words()
    }

    /// Runs all the time, after the status was read.
    pub(super) fn follow_radio_macros(&mut self) {
        if let Some((_, rig)) = &self.transceiver.rig {
            rig.watch(self.radio_macros.tracing);
        }
        let asked = &mut self.transceiver.command.asked;
        if let Some(waits) = &asked.waits {
            let answer = match waits.try_recv() {
                Ok(answer) => Some(answer),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("the connection is gone".into())),
            };
            if answer.is_some() {
                asked.answer = answer;
                asked.waits = None;
            }
        }
        self.follow_radio_macro();
    }

    /// Sets something as a step of a macro says it.
    fn set_from_macro(&mut self, name: &str, text: &str) -> Result<(), String> {
        let control = self.control(name)?;
        let value = match &control.kind {
            Kind::Switch if text.eq_ignore_ascii_case("toggle") => {
                let now = self.transceiver.status.values.get(&control.name);
                let now = now.ok_or(format!("The radio does not tell {}", control.label))?;
                if *now > 0.0 { 0.0 } else { 1.0 }
            }
            Kind::Frequency => steps::frequency(text)?,
            Kind::Level { unit, .. } => {
                let text = text.trim();
                let number = text.strip_suffix(unit.as_str()).unwrap_or(text);
                meant(&control, number.trim_end_matches('%'))?
            }
            _ => meant(&control, text)?,
        };
        self.set_transceiver_control(&control.name, value)
    }

    // What there is

    pub fn macros(&self) -> Vec<Macro> {
        read_all(self.text(MACROS))
    }

    fn write_macros(&mut self, all: &[Macro]) {
        self.texts.insert(MACROS, write_all(all).to_string());
        self.unsaved = true;
    }

    /// The place of the macro with this name. The one for the connected radio comes before one for all.
    fn place_of_macro(&self, name: &str) -> Result<usize, String> {
        let radio = self.radio_model();
        let all = self.macros();
        let mut found: Vec<usize> = (0..all.len()).filter(|i| all[*i].is(name)).collect();
        found.sort_by_key(|i| (!all[*i].is_for(radio.as_deref()), all[*i].radio.is_empty()));
        let first = *found
            .first()
            .ok_or(format!("There is no macro \"{}\"", raw(name)))?;
        match all[first].is_for(radio.as_deref()) || radio.is_none() {
            true => Ok(first),
            false => Err(format!(
                "{} is for the {}",
                raw(&all[first].name),
                all[first].radio
            )),
        }
    }

    /// Those that can be used now, with their places.
    pub fn macros_here(&self) -> Vec<(usize, Macro)> {
        let radio = self.radio_model();
        let all = self.macros().into_iter().enumerate();
        all.filter(|(_, m)| radio.is_none() || m.is_for(radio.as_deref()))
            .collect()
    }

    /// The groups there are, in the order of their macros.
    pub fn radio_macro_groups(&self) -> Vec<String> {
        let mut groups: Vec<String> = Vec::new();
        for (_, m) in self.macros_here() {
            if !m.group.is_empty() && !groups.contains(&m.group) {
                groups.push(m.group);
            }
        }
        groups
    }

    /// Keeps a macro in the place of `old`, or as a new one.
    pub fn keep_macro(&mut self, mut new: Macro, old: Option<&Macro>) -> Result<(), String> {
        for text in [&mut new.name, &mut new.group, &mut new.about] {
            *text = text.trim().to_string();
        }
        if new.name.is_empty() {
            return Err("Give the macro a name".into());
        }
        if new.steps.trim().is_empty() {
            return Err("Write at least one step".into());
        }
        steps::read(&new.steps, &self.names_at_radio())
            .map_err(|(line, e)| format!("Line {line}: {e}"))?;
        let mut all = self.macros();
        let place = old.and_then(|old| all.iter().position(|m| m == old));
        let same = |m: &Macro| m.is(&new.name) && m.radio == new.radio;
        if (0..all.len()).any(|i| Some(i) != place && same(&all[i])) {
            return Err(format!("There is a macro \"{}\" already", raw(&new.name)));
        }
        match place {
            Some(place) => all[place] = new,
            None => all.push(new),
        }
        self.write_macros(&all);
        Ok(())
    }

    /// Forgets a macro. [`Self::undo_macros`] brings it back.
    pub fn forget_macro(&mut self, place: usize) {
        let mut all = self.macros();
        if place < all.len() {
            self.radio_macros.before = Some(self.text(MACROS).into());
            all.remove(place);
            self.write_macros(&all);
        }
    }

    pub fn undo_macros(&mut self) {
        if let Some(before) = self.radio_macros.before.take() {
            self.texts.insert(MACROS, before);
            self.unsaved = true;
            self.radio_macros.report = None;
        }
    }

    /// A name that no macro for this radio has yet.
    fn free_macro_name(all: &[Macro], name: &str, radio: &str) -> String {
        let taken = |n: &str| all.iter().any(|m| m.is(n) && m.radio == radio);
        let numbered = (2..).map(|n| format!("{name} {n}"));
        std::iter::once(name.to_string())
            .chain(numbered)
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    pub fn copy_radio_macro(&mut self, place: usize) {
        let mut all = self.macros();
        if let Some(mut copy) = all.get(place).cloned() {
            copy.name = Self::free_macro_name(&all, &copy.name, &copy.radio);
            all.insert(place + 1, copy);
            self.write_macros(&all);
        }
    }

    /// Moves a macro one place up or down among those that are shown.
    pub fn move_radio_macro(&mut self, place: usize, down: bool) {
        let shown: Vec<usize> = self.radio_macros_shown().iter().map(|m| m.0).collect();
        let Some(at) = shown.iter().position(|p| *p == place) else {
            return;
        };
        let other = if down {
            at.checked_add(1)
        } else {
            at.checked_sub(1)
        };
        if let Some(other) = other.and_then(|o| shown.get(o)) {
            let mut all = self.macros();
            all.swap(place, *other);
            self.write_macros(&all);
        }
    }

    /// Those of the open group that fit what is typed into the search.
    pub fn radio_macros_shown(&self) -> Vec<(usize, Macro)> {
        let find = self.text(FIND).trim().to_lowercase();
        // A group that is gone does not hide the others.
        let group = self.radio_macros.group.clone();
        let group = group.filter(|g| self.radio_macro_groups().contains(g));
        let mut all = self.macros_here();
        all.retain(|(_, m)| {
            let texts = [&m.name, &m.about, &m.group];
            let fits = texts.iter().any(|t| t.to_lowercase().contains(&find));
            fits && (!find.is_empty() || group.as_ref().is_none_or(|g| m.group == *g))
        });
        all
    }

    // Changing one

    /// Opens a macro to be changed, or a new one.
    pub fn edit_macro(&mut self, old: Option<Macro>) {
        let new = old.clone().unwrap_or_else(|| Macro {
            group: self.radio_macros.group.clone().unwrap_or_default(),
            button: true,
            ..Default::default()
        });
        self.start_editing(new, old);
        if self
            .radio_macros
            .editor
            .as_ref()
            .is_some_and(|e| e.old.is_none())
        {
            self.edit(NAME);
        }
    }

    fn start_editing(&mut self, new: Macro, old: Option<Macro>) {
        let mut lines: Vec<String> = new.steps.lines().map(str::to_string).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        self.texts.insert(NAME, new.name);
        self.texts.insert(GROUP, new.group);
        self.texts.insert(ABOUT, new.about);
        self.texts.insert(LINE, lines[0].clone());
        self.radio_macros.editor = Some(Editor {
            old,
            radio: new.radio,
            button: new.button,
            lines,
            ..Default::default()
        });
    }

    /// Makes a macro of the command that was typed.
    pub fn keep_command(&mut self) {
        let steps = self.text(COMMAND).trim().to_string();
        let new = Macro {
            steps,
            button: true,
            radio: self.radio_model().unwrap_or_default(),
            ..Default::default()
        };
        self.start_editing(new, None);
        self.edit(NAME);
    }

    pub fn close_editor(&mut self) {
        self.radio_macros.editor = None;
        if self
            .editing
            .is_some_and(|e| [NAME, GROUP, ABOUT, LINE].contains(&e))
        {
            self.editing = None;
        }
    }

    /// The macro as it is on the screen.
    fn typed_macro(&mut self) -> Option<Macro> {
        self.leave_line();
        let editor = self.radio_macros.editor.as_ref()?;
        Some(Macro {
            name: self.text(NAME).into(),
            group: self.text(GROUP).into(),
            about: self.text(ABOUT).into(),
            radio: editor.radio.clone(),
            steps: editor.lines.join("\n").trim_end().to_string(),
            button: editor.button,
        })
    }

    pub fn save_editor(&mut self) {
        let Some(new) = self.typed_macro() else {
            return;
        };
        let old = self
            .radio_macros
            .editor
            .as_ref()
            .and_then(|e| e.old.clone());
        match self.keep_macro(new, old.as_ref()) {
            Ok(()) => self.close_editor(),
            Err(e) => {
                if let Some(editor) = &mut self.radio_macros.editor {
                    editor.problem = Some(e);
                }
            }
        }
    }

    /// Puts what was typed into its line.
    fn leave_line(&mut self) {
        let typed = self.text(LINE).to_string();
        if let Some(editor) = &mut self.radio_macros.editor
            && let Some(line) = editor.lines.get_mut(editor.line)
        {
            *line = typed;
        }
    }

    /// Goes to another line of the steps, and types there.
    pub fn go_to_line(&mut self, line: usize) {
        self.leave_line();
        self.look_at_line(line);
        self.edit(LINE);
    }

    fn look_at_line(&mut self, line: usize) {
        let Some(editor) = &mut self.radio_macros.editor else {
            return;
        };
        editor.line = line.min(editor.lines.len().saturating_sub(1));
        editor.problem = None;
        let text = editor.lines.get(editor.line).cloned().unwrap_or_default();
        self.texts.insert(LINE, text);
    }

    /// Adds a step below the current line, or in it if it is empty.
    pub fn add_step(&mut self, text: &str) {
        self.leave_line();
        let Some(editor) = &mut self.radio_macros.editor else {
            return;
        };
        let mut at = editor.line;
        for text in text.lines() {
            match editor.lines.get_mut(at).filter(|l| l.trim().is_empty()) {
                Some(line) => *line = text.into(),
                None => {
                    at = (at + 1).min(editor.lines.len());
                    editor.lines.insert(at, text.into());
                }
            }
        }
        self.look_at_line(at);
    }

    pub fn delete_line(&mut self) {
        let Some(editor) = &mut self.radio_macros.editor else {
            return;
        };
        if editor.line < editor.lines.len() {
            editor.lines.remove(editor.line);
        }
        if editor.lines.is_empty() {
            editor.lines.push(String::new());
        }
        let line = editor.line;
        self.look_at_line(line);
    }

    pub fn move_line(&mut self, down: bool) {
        self.leave_line();
        let Some(editor) = &mut self.radio_macros.editor else {
            return;
        };
        let at = editor.line;
        let other = if down {
            at.checked_add(1)
        } else {
            at.checked_sub(1)
        };
        if let Some(other) = other.filter(|o| *o < editor.lines.len()) {
            editor.lines.swap(at, other);
            self.look_at_line(other);
        }
    }

    /// What keys do in the steps beside typing: they are one text, although each line is a field. Returns whether it
    /// was such a key.
    pub fn step_key(&mut self, key: &Keystroke, pasted: Option<String>) -> bool {
        let Some(editor) = &self.radio_macros.editor else {
            return false;
        };
        let line = editor.line;
        let typed = pasted.or_else(|| key.key_char.clone());
        if let Some(text) = typed.filter(|t| t.trim_end().contains(['\n', '\r'])) {
            // The first line goes on where the person is.
            let mut lines = text.lines();
            let first = lines.next().unwrap_or_default();
            let whole = format!("{}{first}", self.text(LINE));
            self.texts.insert(LINE, whole);
            for line in lines {
                self.add_step(line);
            }
            return true;
        }
        match key.key.as_str() {
            "enter" => {
                self.leave_line();
                if let Some(editor) = &mut self.radio_macros.editor {
                    editor.lines.insert(line + 1, String::new());
                }
                self.look_at_line(line + 1);
            }
            "up" if line > 0 => self.go_to_line(line - 1),
            "down" => self.go_to_line(line + 1),
            "backspace" if self.text(LINE).is_empty() && line > 0 => {
                self.delete_line();
                self.look_at_line(line - 1);
            }
            "up" => {}
            _ => return false,
        }
        true
    }

    /// Why a line cannot be used, for the screen.
    pub fn wrong_step(&self, text: &str) -> Option<String> {
        steps::read_line(text, &self.names_at_radio()).err()
    }

    /// What can be set and be put into a step.
    pub fn settable_controls(&self) -> Vec<Control> {
        let all = self.transceiver.status.portrait.controls.iter();
        all.filter(|c| c.settable).cloned().collect()
    }

    /// The steps that can be added for what was chosen, with the words for their buttons.
    pub fn macro_choices(&self, chosen: &str) -> Vec<(SharedString, String)> {
        let status = &self.transceiver.status;
        if chosen == "mode" {
            let modes = status.portrait.modes.iter();
            return modes.map(|m| (raw(m), format!("mode {m}"))).collect();
        }
        if chosen == "macro" {
            let all = self.macros_here().into_iter();
            return all
                .map(|(_, m)| (raw(&m.name), format!("macro {}", m.name)))
                .collect();
        }
        let controls = self.settable_controls();
        let Some(control) = controls.iter().find(|c| c.name == chosen) else {
            return Vec::new();
        };
        let name = name_in_step(control);
        match &control.kind {
            Kind::Switch => ["On", "Off", "Toggle"]
                .map(|v| (v.into(), format!("{name} {}", v.to_lowercase())))
                .into(),
            Kind::Choice(all) => {
                let step = |v: &String| (v.clone().into(), format!("{name} {v}"));
                all.iter().map(step).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Something of the radio was chosen in the list below the steps. What has one answer is added at once.
    pub fn choose_step(&mut self, control: &Control) {
        let now = self.transceiver.status.values.get(&control.name).copied();
        let name = name_in_step(control);
        let step = match &control.kind {
            Kind::Action => format!("press {name}"),
            Kind::Level { low, .. } | Kind::Meter { low, .. } => {
                let value = value_in_step(control, now.unwrap_or(*low));
                format!("{name} {}", value.unwrap_or_default())
            }
            Kind::Frequency => {
                let value = value_in_step(control, now.unwrap_or(14.2e6));
                format!("{name} {}", value.unwrap_or_default())
            }
            Kind::Switch | Kind::Choice(_) => {
                if let Some(editor) = &mut self.radio_macros.editor {
                    editor.adding = Some(control.name.clone());
                }
                return;
            }
        };
        self.add_step(&step);
    }

    /// The step that tunes to where the radio is.
    pub fn frequency_step(&self) -> String {
        let hz = self.transceiver.status.frequency.unwrap_or(14.2e6);
        format!("frequency {}", steps::written(hz))
    }

    // Snapshots

    /// Whether this one of [`KINDS`] is in a snapshot.
    pub fn is_in_snapshot(&self, kind: &str) -> bool {
        !self.text(LEFT_OUT).split(", ").any(|k| k == kind)
    }

    pub fn toggle_in_snapshot(&mut self, kind: &'static str) {
        let is_in = |s: &Self, k: &str| s.is_in_snapshot(k) != (k == kind);
        let left: Vec<_> = KINDS.into_iter().filter(|k| !is_in(self, k)).collect();
        self.texts.insert(LEFT_OUT, left.join(", "));
        self.unsaved = true;
    }

    /// The steps that bring the radio back to how it is now.
    fn snapshot_steps(&self, kinds: &[bool; KINDS.len()]) -> String {
        let status = &self.transceiver.status;
        let mut lines = Vec::new();
        let mut rest: [Vec<String>; KINDS.len()] = Default::default();
        let mut lock = None;
        let mut first = Vec::new();
        for control in status.portrait.controls.iter().filter(|c| c.settable) {
            // The band comes with the frequency, and choosing it would leave the frequency again, as would these.
            let leaves = ["a", "mode", "band", "memory", "scan"].contains(&control.name.as_str());
            // Many radios have it in the name of the mode.
            let twice = control.name == "data_mode"
                && status.portrait.modes.iter().any(|m| m.ends_with("-D"));
            if can_send(&control.name) || leaves || twice {
                continue;
            }
            let value = status.values.get(&control.name).copied();
            let Some(value) = value.and_then(|v| value_in_step(control, v)) else {
                continue;
            };
            let step = format!("try {} {value}", name_in_step(control));
            match control.name.as_str() {
                "lock" => lock = Some(step),
                "vfo" => first.insert(0, step),
                "memory_mode" => first.push(step),
                name => rest[kind_in_snapshot(name)].push(step),
            }
        }
        // The offset before the switch, so that the radio does not jump twice.
        rest[0].sort_by_key(|s| (s.contains("split"), !s.contains("offset")));
        if lock.is_some() {
            lines.push("try lock off".to_string());
        }
        let place = status.frequency.filter(|_| kinds[0]);
        let place = place.map(|hz| format!("frequency {}", steps::written(hz)));
        if kinds[0] {
            lines.extend(first);
            lines.extend(place.clone());
        }
        if let Some(mode) = status.mode.as_ref().filter(|_| kinds[1]) {
            lines.push(format!("mode {}", mode.name));
            // Some radios move a little when the mode changes.
            lines.extend(place);
        }
        for (steps, _) in rest.into_iter().zip(kinds).filter(|(_, on)| **on) {
            lines.extend(steps);
        }
        lines.extend(lock.filter(|_| kinds[3]));
        if lines.iter().all(|l| l == "try lock off") {
            return String::new();
        }
        lines.join("\n")
    }

    /// Keeps how the radio is set as a macro, and returns its name.
    pub fn take_snapshot(
        &mut self,
        name: Option<&str>,
        kinds: Option<&str>,
    ) -> Result<String, String> {
        self.connected_transceiver_at_all()?;
        let mut chosen = KINDS.map(|k| self.is_in_snapshot(k));
        if let Some(kinds) = kinds.filter(|k| !k.trim().is_empty()) {
            chosen = [false; KINDS.len()];
            for kind in kinds.split(',').map(str::trim) {
                let place = KINDS.iter().position(|k| k.eq_ignore_ascii_case(kind));
                let place = place.ok_or(format!(
                    "There is no kind \"{kind}\". Possible: {}",
                    KINDS.join(", ")
                ))?;
                chosen[place] = true;
            }
        }
        let steps = self.snapshot_steps(&chosen);
        if steps.is_empty() {
            return Err("There is nothing to keep".into());
        }
        let mut all = self.macros();
        let radio = self.radio_model().unwrap_or_default();
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) => name.to_string(),
            None => {
                let status = &self.transceiver.status;
                let place = status.frequency.map(|hz| format!("{:.3} MHz", hz / 1e6));
                let mode = status.mode.as_ref().map(|m| m.name.clone());
                let time = crate::station::clock()[..5].to_string();
                let parts = [place, mode, Some(crate::station::date()), Some(time)];
                parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
            }
        };
        let name = Self::free_macro_name(&all, &name, &radio);
        all.push(Macro {
            name: name.clone(),
            group: SNAPSHOTS.into(),
            radio,
            steps,
            ..Default::default()
        });
        self.write_macros(&all);
        Ok(name)
    }

    pub fn press_snapshot(&mut self) {
        match self.take_snapshot(None, None) {
            Ok(name) => self.say(format!("Kept: {}", raw(name))),
            Err(e) => self.say(e),
        }
    }

    // Files

    /// Takes macros from the text of a file. The name of the file tells the radio in files of Ham Radio Deluxe.
    pub fn import_macros(&mut self, file: &str, text: &str) -> Result<String, String> {
        let mut report = Report::default();
        self.read_macros(file, text, &mut report)?;
        Ok(self.reported(report))
    }

    fn reported(&mut self, report: Report) -> String {
        let mut words = match report.taken {
            1 => "1 macro taken over".to_string(),
            n => format!("{n} macros taken over"),
        };
        if report.known > 0 {
            words += &format!(", {} were there already", report.known);
        }
        if !report.not_understood.is_empty() {
            words += &format!(", {} lines not understood", report.not_understood.len());
        }
        self.radio_macros.report = Some(report);
        words
    }

    fn read_macros(&mut self, file: &str, text: &str, report: &mut Report) -> Result<(), String> {
        let own: Option<Value> = serde_json::from_str(text).ok();
        let new = match own.as_ref().map(|v| &v["macros"]) {
            Some(Value::Array(all)) => all.iter().filter_map(Macro::read).collect(),
            Some(_) => return Err("This file has no macros".into()),
            None => self.macros_of_hrd(file, text, report),
        };
        if new.is_empty() {
            return Err("No macros were found in this file".into());
        }
        let before = self.text(MACROS).to_string();
        let mut all = self.macros();
        for mut m in new {
            let same = |a: &Macro| a.is(&m.name) && a.radio == m.radio && a.steps == m.steps;
            if all.iter().any(same) {
                report.known += 1;
                continue;
            }
            m.name = Self::free_macro_name(&all, &m.name, &m.radio);
            all.push(m);
            report.taken += 1;
        }
        if report.taken > 0 {
            self.radio_macros.before = Some(before);
            self.write_macros(&all);
        }
        Ok(())
    }

    fn macros_of_hrd(&self, file: &str, text: &str, report: &mut Report) -> Vec<Macro> {
        let named = hrd::radio_of(file);
        let known = named.and_then(|name| {
            let is = |d: &&Arc<Definition>| {
                !d.family
                    && d.name
                        .split(',')
                        .any(|n| n.trim().eq_ignore_ascii_case(name))
            };
            rig::definitions().iter().find(is)
        });
        match (named, known) {
            (Some(name), None) => report.notes.push(format!(
                "The app has no radio {name}, so these macros are for all radios"
            )),
            (None, _) => report.notes.push(
                "The name of the file does not say for which radio it is, so these macros are for all radios".into(),
            ),
            _ => {}
        }
        let controls = known.map(|d| d.controls());
        let modes = known.map(|d| d.modes.iter().map(|m| m.0.clone()).collect());
        let modes: Vec<String> = modes.unwrap_or_default();
        let radio = known.map(|d| d.title()).unwrap_or_default();
        let title = Path::new(file).file_stem().and_then(|n| n.to_str());
        let title = title.filter(|t| !t.is_empty()).unwrap_or("Macro");
        let mut all = Vec::new();
        for found in hrd::read(text) {
            let name = match found.name.is_empty() {
                true => title.to_string(),
                false => found.name,
            };
            let mut steps = Vec::new();
            let mut does = 0;
            let mut missed = Vec::new();
            for line in &found.lines {
                match hrd::step(line, controls.as_deref(), &modes) {
                    hrd::Became::Step(step) => {
                        does += usize::from(!step.starts_with('#'));
                        steps.push(step);
                    }
                    hrd::Became::Unsure(step) => {
                        does += 1;
                        report.to_check.push((name.clone(), step.clone()));
                        steps.push(step);
                    }
                    hrd::Became::Nothing(why) => {
                        let line = line.replace('\t', " ");
                        steps.push(format!("# Not understood: {line}"));
                        missed.push((name.clone(), line, why));
                    }
                }
            }
            // A text that has nothing to do with macros would else become one.
            if does == 0
                && !found
                    .lines
                    .iter()
                    .any(|l| l.contains('\t') || l.contains(':'))
            {
                continue;
            }
            report.not_understood.extend(missed);
            all.push(Macro {
                name,
                group: found.group,
                about: found.about,
                radio: radio.clone(),
                steps: steps.join("\n"),
                button: false,
            });
        }
        all
    }

    fn read_macro_file(&mut self, path: &Path, report: &mut Report) -> Result<(), String> {
        let cannot = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
        let size = std::fs::metadata(path).map_err(cannot)?.len();
        if size > LARGEST {
            return Err(format!("{} is too large for macros", path.display()));
        }
        let text = hrd::decoded(&std::fs::read(path).map_err(cannot)?);
        let name = path.file_name().and_then(|n| n.to_str());
        self.read_macros(name.unwrap_or_default(), &text, report)
    }

    /// A file was chosen.
    pub fn import_macro_file(&mut self, path: &Path) -> Result<String, String> {
        let mut report = Report::default();
        self.read_macro_file(path, &mut report)?;
        Ok(self.reported(report))
    }

    /// Takes over what Ham Radio Deluxe has on this computer, or lets the person look for its files.
    pub fn import_from_hrd(&mut self) {
        match hrd::files_in(hrd::folders()) {
            files if files.is_empty() => self.file_wish = Some(FileWish::RadioMacros),
            files => {
                let done = self.import_macro_files(&files);
                self.tell(done);
            }
        }
    }

    fn import_macro_files(&mut self, files: &[PathBuf]) -> Result<String, String> {
        let before = self.text(MACROS).to_string();
        let mut report = Report::default();
        for file in files {
            if let Err(e) = self.read_macro_file(file, &mut report) {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                report.notes.push(format!("{name}: {e}"));
            }
        }
        // All of them go back with one press.
        if report.taken > 0 {
            self.radio_macros.before = Some(before);
        }
        Ok(self.reported(report))
    }

    /// All macros as the text of a file.
    pub fn exported_macros(&self) -> String {
        let all = json!({"perfect_sdr": "transceiver macros", "macros": write_all(&self.macros())});
        serde_json::to_string_pretty(&all).unwrap_or_default()
    }

    pub fn macro_file_name() -> String {
        files::clean(&format!("Transceiver macros {}", crate::station::date())) + ".json"
    }

    pub fn export_macro_file(&self, path: &Path) -> Result<String, String> {
        perfect_sdr_logbook::write_safely(path, self.exported_macros().as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(match self.macros().len() {
            1 => format!("1 macro saved in {}", path.display()),
            n => format!("{n} macros saved in {}", path.display()),
        })
    }

    /// Where there is no window to choose a place.
    pub fn export_macros_to_documents(&self) -> Result<String, String> {
        let folder = files::folder(Folder::Documents)?;
        let name = Self::macro_file_name();
        self.export_macro_file(&files::free(
            &folder,
            name.trim_end_matches(".json"),
            "json",
        ))
    }

    // The trace

    pub fn toggle_trace(&mut self) {
        self.radio_macros.tracing = !self.radio_macros.tracing;
        self.radio_macros.held = None;
    }

    /// Stops the list so that one can read it, or lets it go on.
    pub fn hold_trace(&mut self) {
        self.radio_macros.held = match self.radio_macros.held {
            Some(_) => None,
            None => Some(self.traced()),
        };
    }

    fn traced(&self) -> Vec<Traced> {
        if let Some(held) = &self.radio_macros.held {
            return held.clone();
        }
        let rig = self.transceiver.rig.as_ref();
        rig.map(|(_, rig)| rig.trace()).unwrap_or_default()
    }

    /// The last lines: when, whether it was sent, in hex and as text.
    pub fn trace_lines(&self, most: usize) -> Vec<(String, bool, String, String)> {
        let all = self.traced();
        let skip = all.len().saturating_sub(most);
        let lines = all.into_iter().skip(skip).map(|t| {
            let (hex, text) = spelled(&t.bytes);
            (time_of(t.at), t.sent, hex, text)
        });
        lines.collect()
    }

    pub fn trace_text(&self) -> String {
        let lines = self.trace_lines(usize::MAX).into_iter();
        let lines = lines.map(|(time, sent, hex, text)| {
            let way = if sent { "sent " } else { "heard" };
            format!("{time} {way} {hex} | {text}")
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    // For the search and other programs

    /// What Ctrl+K finds: every macro that fits the radio, and what can be done with them.
    pub(super) fn radio_macro_functions(&self) -> Vec<(String, Press)> {
        let mut all: Vec<(String, Press)> = Vec::new();
        for (_, m) in self.macros_here() {
            let label = format!("Transceiver macro: {}", m.name);
            let run = move |s: &mut Self| {
                let done = s.run_macro(&m.name);
                s.or_say(done);
            };
            all.push((label, Box::new(run)));
        }
        let page = |s: &mut Self| {
            s.show(Screen::Rig);
            s.set_option(PAGE, "Macros");
        };
        all.push((
            "New macro".into(),
            Box::new(move |s| {
                page(s);
                s.edit_macro(None);
            }),
        ));
        all.push((
            "Snapshot of the transceiver".into(),
            Box::new(Self::press_snapshot),
        ));
        all.push(("Stop the macro".into(), Box::new(Self::stop_macro)));
        all.push((
            "Import macros".into(),
            Box::new(|s| s.file_wish = Some(FileWish::RadioMacros)),
        ));
        all.push((
            "Export macros".into(),
            Box::new(|s| s.file_wish = Some(FileWish::SaveRadioMacros)),
        ));
        all.push((
            "Macros from Ham Radio Deluxe".into(),
            Box::new(move |s| {
                page(s);
                s.import_from_hrd();
            }),
        ));
        all.push((
            "Command tester".into(),
            Box::new(move |s| {
                page(s);
                s.edit(COMMAND);
            }),
        ));
        all.push((
            "Trace of the transceiver".into(),
            Box::new(move |s| {
                page(s);
                s.toggle_trace();
            }),
        ));
        all
    }

    pub(super) fn radio_macros_json(&self) -> Value {
        write_all(&self.macros())
    }

    fn report_json(&self) -> Value {
        let Some(report) = &self.radio_macros.report else {
            return Value::Null;
        };
        let missed = report.not_understood.iter();
        let missed = missed.map(|(m, l, why)| json!({"macro": m, "line": l, "why": why}));
        let check = report.to_check.iter();
        let check = check.map(|(m, step)| json!({"macro": m, "step": step}));
        json!({
            "taken": report.taken, "were_there": report.known, "notes": report.notes,
            "not_understood": missed.collect::<Value>(), "to_check": check.collect::<Value>(),
        })
    }

    /// The actions in [`ACTIONS`] of the tool `transceiver`.
    pub(super) fn radio_macro_command(
        &mut self,
        action: &str,
        wish: &Wish,
    ) -> Result<Value, String> {
        let name = || wish.macro_name.as_deref().ok_or("macro is missing");
        match action {
            "save_macro" => {
                let steps = wish.steps.as_ref().or(wish.command.as_ref());
                let steps = steps.ok_or("steps is missing")?;
                self.save_from_program(name()?, steps, wish)?;
            }
            "delete_macro" => {
                let name = name()?;
                let there = self.macros().iter().position(|m| m.is(name));
                let place = self.place_of_macro(name).ok().or(there);
                self.forget_macro(place.ok_or(format!("There is no macro \"{name}\""))?);
            }
            "run_macro" => self.run_macro(name()?).map_err(|e| plain(&e))?,
            "stop_macro" => self.stop_macro(),
            "snapshot" => {
                let kinds = wish.value.as_deref();
                let name = self.take_snapshot(wish.macro_name.as_deref(), kinds)?;
                let all = self.macros();
                let new = all.iter().rev().find(|m| m.name == name);
                return Ok(json!({"kept": new.map(Macro::json)}));
            }
            "import_macros" => {
                let done = match (&wish.file, &wish.text) {
                    (Some(file), None) => self.import_macro_file(Path::new(file))?,
                    (name, Some(text)) => {
                        let name = name.clone().unwrap_or_default();
                        self.import_macros(&name, text)?
                    }
                    _ => return Err("import_macros needs a file, or the text of one".into()),
                };
                return Ok(json!({"done": done, "report": self.report_json()}));
            }
            "export_macros" => return Ok(json!({"text": self.exported_macros()})),
            "trace" => {
                let new = !self.radio_macros.tracing;
                if new {
                    self.toggle_trace();
                    self.follow_radio_macros();
                }
                let lines = self.trace_lines(200).into_iter();
                let lines = lines.map(|(time, sent, hex, text)| {
                    json!({"time": time, "sent": sent, "hex": hex, "text": text})
                });
                return Ok(json!({"just_begun": new, "lines": lines.collect::<Value>()}));
            }
            _ => {}
        }
        let state = self.macro_state();
        Ok(json!({
            "macros": self.radio_macros_json(),
            "running": state.as_ref().is_some_and(|s| s.1),
            "state": state.map(|s| plain(&s.0)),
            "last_command": self.last_command(),
            "radio": self.radio_model(),
        }))
    }

    /// Keeps a macro for another program. What it leaves out stays as it was.
    fn save_from_program(&mut self, name: &str, steps: &str, wish: &Wish) -> Result<(), String> {
        let radio = match wish.for_radio.as_deref().map(str::trim) {
            None => None,
            Some("" | "all") => Some(String::new()),
            Some("this") => Some(
                self.radio_model()
                    .ok_or("The transceiver is not connected")?,
            ),
            Some(title) => {
                let known = setup::models();
                let known = known.iter().skip(1).find(|m| m.eq_ignore_ascii_case(title));
                let known = known.ok_or(format!("There is no radio \"{title}\""))?;
                Some(known.to_string())
            }
        };
        let all = self.macros();
        let fits = |m: &&Macro| m.is(name) && radio.as_ref().is_none_or(|r| m.radio == *r);
        let old = all.iter().find(fits).cloned();
        let mut new = old.clone().unwrap_or(Macro {
            name: name.into(),
            button: true,
            ..Default::default()
        });
        new.steps = steps.into();
        new.radio = radio.unwrap_or(new.radio);
        new.group = wish.group.clone().unwrap_or(new.group);
        new.about = wish.description.clone().unwrap_or(new.about);
        self.keep_macro(new, old.as_ref()).map_err(|e| plain(&e))
    }
}

#[cfg(test)]
mod tests;
