// SPDX-License-Identifier: MPL-2.0

//! Saved frequencies in folders, a list of useful ones that comes with the app, and quick marks without a name.
//!
//! The memories themselves are in `records.rs`. What a memory holds besides frequency and mode is in a record beside
//! it, see `more.rs`. A folder is written in the memories that are in it, with a stroke between the levels, so it needs
//! no record of its own unless it is empty or hidden.

mod exchange;
mod more;
mod page;
mod repeater;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;

use perfect_sdr_logbook::{Fields, new_id};
use perfect_sdr_rig::Connection;
use serde_json::{Value, json};

pub use exchange::{Form, clean_path, to_json, write};
pub use more::{BESIDE, More, read_controls, tone};
pub use page::TYPED;

use crate::bands::mode_named;
use crate::panels::GROUPS;
use crate::records::Memory;
use crate::scope::Saved as Flagged;
use crate::station::*;
use crate::themes;
use crate::transceiver;
use crate::transmit;
use crate::words::raw;

/// The folder that is shown. Nothing is all of them.
pub const FOLDER: &str = "Folder of memories";
pub const ORDER: &str = "Order of memories";
pub const ORDERS: &[&str] = &[OWN_ORDER, "Name", "Frequency"];
const OWN_ORDER: &str = "Own order";
pub const SHOW_HIDDEN: &str = "Hidden folders";
/// The switch and the size for the spectrum.
pub const ON_SCOPE: &str = "Memories on the spectrum";
pub const SIZE: &str = "Size of these names";
pub const SIZES: &[&str] = &["Small", "Normal", "Large"];
/// The quick marks, as a list of frequency and mode.
const MARKS: &str = "Quick marks";
/// The list that comes with the app.
pub const USEFUL: &str = "Useful frequencies";
/// In front of the ids of its lines, which are in no file.
const SHIPPED: &str = "useful ";
/// In front of the ids of records about folders.
const ABOUT: &str = "folder ";

/// Names for the search and the keyboard page.
pub const MARK: &str = "Quick mark here";
pub const NEXT: &str = "Next quick mark";
pub const BEFORE: &str = "Quick mark before";
pub const KEY_MARK: &str = "Ctrl + F7";
pub const KEY_NEXT: &str = "Ctrl + F5";
pub const KEY_BEFORE: &str = "Ctrl + F6";

pub const OPTIONS: [(&str, &str); 2] = [(ORDER, OWN_ORDER), (SIZE, "Normal")];

/// The texts of this part, empty at first.
pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    let all = [FOLDER, MARKS].into_iter().chain(TYPED);
    all.map(|name| (name, String::new()))
}

pub const HELP: &[(&str, &str)] = &[
    (
        FOLDER,
        "A folder can have others in it: write Repeaters/Berlin. A hidden folder is left out of the list, of the spectrum and of the search.",
    ),
    (
        "More about a memory",
        "Taking the memory sets the receiver, and also the transceiver if that follows the receiver or if there is no receiver. What is empty here stays as it is.",
    ),
    (
        "Tone",
        "88.5 is sent to open a repeater, TSQL 88.5 also opens your squelch, and DCS 023 is a digital one. It is only set if the transceiver has a control for it.",
    ),
    (
        "Controls of the transceiver",
        "Names and values, such as att=10; nr=on. The names are those on the page of the transceiver.",
    ),
    (
        MARKS,
        "Keeps frequency and mode without a name. Ctrl + F7 marks, Ctrl + F5 goes to the next one and Ctrl + F6 to the one before.",
    ),
    (
        ON_SCOPE,
        "Writes your memories and quick marks at their frequencies over the waterfall. Click one to go there. Where there is no room, some are left out.",
    ),
    (
        SIZE,
        "How large the names of memories and quick marks are on the waterfall.",
    ),
    (
        USEFUL,
        "Time signals, beacons, FT8, distress and calling frequencies for your region. Hide the folder if you do not need it, and restore it to have everything back.",
    ),
    (
        "Files with memories",
        "Import reads files of this app, tables as CSV, those of CHIRP, and lists of other programs as far as they are understood. Export writes a file for this app, a table, or one for CHIRP.",
    ),
];

thread_local! {
    /// The folders that can be scanned.
    static FOLDERS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// What can be chosen for a scan: everything, or one of the folders.
pub fn folder_choices() -> Vec<&'static str> {
    let own = FOLDERS.with_borrow(Clone::clone);
    let usual = GROUPS.into_iter().filter(|g| !own.contains(g));
    let all: Vec<&'static str> = usual.collect();
    all.into_iter().chain(own).collect()
}

/// Whether something in this folder belongs to the wanted one, which holds those inside it too.
pub fn in_folder(folder: &str, wanted: &str) -> bool {
    matches!(wanted, "" | "All")
        || folder == wanted
        || folder
            .strip_prefix(wanted)
            .is_some_and(|r| r.starts_with('/'))
}

/// What is known about a folder beside its memories.
#[derive(Clone, Default, PartialEq)]
pub struct About {
    hidden: bool,
    /// Lines of the shipped list that were taken out.
    left_out: BTreeSet<String>,
}

#[derive(Default)]
pub struct Favorites {
    folders: BTreeMap<String, About>,
    /// The shipped list for this region, without what was taken out.
    useful: Vec<Memory>,
    region: Option<u8>,
    /// The way to send was set by a memory, so the next one may set it back.
    has_set_way: bool,
    /// Whether a memory has switched on the tone or the shift of the transceiver.
    has_set_tone: bool,
    has_set_shift: bool,
    page: page::Page,
}

/// The shipped list for a region.
fn useful(region: u8) -> Vec<Memory> {
    let text = include_str!("../assets/bands/useful.txt");
    let read = |line: &str| {
        let mut words = line.splitn(4, ' ');
        let khz: f64 = words.next()?.parse().ok()?;
        let mode = mode_named(words.next()?)?;
        let here = words.next()?.contains(&region.to_string());
        let name = words.next()?.trim();
        here.then(|| Memory {
            id: format!("{SHIPPED}{khz} {name}"),
            name: name.into(),
            frequency: (khz * 1e4).round() / 10.0,
            mode,
            group: USEFUL.into(),
            more: More::default(),
        })
    };
    let lines = text.lines().filter(|l| !l.starts_with('#'));
    lines.filter_map(read).collect()
}

/// Controls that a memory may set. Nothing in a list may ever make a radio transmit.
fn may_set(name: &str, kind: &perfect_sdr_rig::Kind) -> bool {
    use perfect_sdr_rig::Kind;
    let never = [
        "ptt", "mox", "tx", "transmit", "vox", "tune", "tuner", "send", "voice",
    ];
    !matches!(kind, Kind::Action | Kind::Meter { .. })
        && !never.contains(&name.to_lowercase().as_str())
}

impl Station {
    // Folders

    /// Reads what the records say about folders, after they changed.
    pub fn list_folders(&mut self) {
        let mut folders = BTreeMap::new();
        for (id, fields) in self.records.memory_records() {
            let Some(path) = id.strip_prefix(ABOUT) else {
                continue;
            };
            let left_out = fields.get("LEFT_OUT").map_or("", String::as_str);
            let left_out: Vec<String> = serde_json::from_str(left_out).unwrap_or_default();
            let about = About {
                hidden: fields.contains_key("HIDDEN"),
                left_out: left_out.into_iter().collect(),
            };
            folders.insert(path.to_string(), about);
        }
        self.favorites.folders = folders;
        self.list_useful();
        let names = self.folders(true);
        FOLDERS.set(names.iter().map(|n| themes::keep(n)).collect());
    }

    fn list_useful(&mut self) {
        let region = self.band_region().unwrap_or(1);
        let left_out = self
            .favorites
            .folders
            .get(USEFUL)
            .map(|f| f.left_out.clone());
        let left_out = left_out.unwrap_or_default();
        self.favorites.useful = useful(region);
        self.favorites.useful.retain(|m| !left_out.contains(&m.id));
        self.favorites.region = Some(region);
    }

    /// The region can change with the locator.
    pub fn follow_favorites(&mut self) {
        if self.favorites.region != Some(self.band_region().unwrap_or(1)) {
            self.list_useful();
        }
    }

    /// All folders, those around others too. The usual ones come first, the shipped one last.
    pub fn folders(&self, hidden: bool) -> Vec<String> {
        let mut others = BTreeSet::new();
        let named = self.memories.iter().map(|m| m.group.as_str());
        for path in named.chain(self.favorites.folders.keys().map(String::as_str)) {
            let ends = path.match_indices('/').map(|(i, _)| i).chain([path.len()]);
            others.extend(ends.map(|i| path[..i].to_string()));
        }
        others.retain(|p| !p.is_empty() && p != USEFUL && !GROUPS.contains(&p.as_str()));
        // Folders inside of the usual ones stand behind them.
        let mut all = Vec::new();
        for usual in &GROUPS[1..] {
            all.push(usual.to_string());
            all.extend(others.iter().filter(|p| in_folder(p, usual)).cloned());
        }
        let rest: Vec<String> = others.into_iter().filter(|p| !all.contains(p)).collect();
        all.extend(rest);
        all.push(USEFUL.into());
        all.retain(|p| hidden || !self.is_folder_hidden(p));
        all
    }

    /// Whether this folder or one around it is hidden.
    pub fn is_folder_hidden(&self, path: &str) -> bool {
        let hidden = |(name, about): (&String, &About)| about.hidden && in_folder(path, name);
        self.favorites.folders.iter().any(hidden)
    }

    fn keep_folder(&mut self, path: &str, change: impl FnOnce(&mut Fields)) -> Result<(), String> {
        let id = format!("{ABOUT}{path}");
        let mut fields = self.records.memory_fields(&id).unwrap_or_default();
        // A record needs something in it.
        fields.insert("FOLDER".into(), path.into());
        change(&mut fields);
        self.records.put_memories(vec![(id, fields)])?;
        self.list_records();
        Ok(())
    }

    pub fn add_folder(&mut self, path: &str) -> Result<String, String> {
        let path = clean_path(&path.replace(char::is_control, " "));
        if path.is_empty() || GROUPS.contains(&path.as_str()) || path == USEFUL {
            return Err("The folder needs a name of its own".into());
        }
        if self.folders(true).contains(&path) {
            return Err(format!("There is already a folder {}", raw(&path)));
        }
        self.keep_folder(&path, |_| {})?;
        Ok(path)
    }

    pub fn hide_folder(&mut self, path: &str, hidden: bool) -> Result<(), String> {
        let path = self.known_folder(path)?;
        self.keep_folder(&path, |fields| {
            let value = if hidden { "1" } else { "" };
            fields.insert("HIDDEN".into(), value.into());
        })?;
        if hidden && in_folder(self.text(FOLDER), &path) {
            self.texts.insert(FOLDER, String::new());
        }
        Ok(())
    }

    /// The name of a folder as it is written, whatever letters were typed.
    pub fn known_folder(&self, path: &str) -> Result<String, String> {
        let path = clean_path(path);
        let all = self.folders(true);
        let same = all.into_iter().find(|f| f.eq_ignore_ascii_case(&path));
        same.ok_or(format!("There is no folder \"{}\"", raw(&path)))
    }

    /// Gives a folder another name, or another place, with everything in it.
    pub fn rename_folder(&mut self, old: &str, new: &str) -> Result<String, String> {
        let old = self.known_folder(old)?;
        let new = clean_path(&new.replace(char::is_control, " "));
        if old == USEFUL || GROUPS.contains(&old.as_str()) {
            return Err("This folder keeps its name".into());
        }
        if new.is_empty() || GROUPS[0] == new || in_folder(&new, USEFUL) {
            return Err("The folder needs a name of its own".into());
        }
        if new != old && in_folder(&new, &old) {
            return Err("A folder cannot be inside itself".into());
        }
        if new == old {
            return Ok(new);
        }
        let moved = |path: &str| {
            let rest = path.strip_prefix(old.as_str()).unwrap_or("");
            format!("{new}{rest}")
        };
        let mut changed = Vec::new();
        for m in self.memories.iter().filter(|m| in_folder(&m.group, &old)) {
            let mut fields = self.records.memory_fields(&m.id).unwrap_or_default();
            fields.insert("GROUP".into(), moved(&m.group));
            changed.push((m.id.clone(), fields));
        }
        let mut gone = Vec::new();
        for path in self.favorites.folders.keys().filter(|p| in_folder(p, &old)) {
            let id = format!("{ABOUT}{path}");
            let mut fields = self.records.memory_fields(&id).unwrap_or_default();
            fields.insert("FOLDER".into(), moved(path));
            changed.push((format!("{ABOUT}{}", moved(path)), fields));
            gone.push(id);
        }
        self.records.put_memories(changed)?;
        self.records.delete_memories(&gone)?;
        if in_folder(self.text(FOLDER), &old) && !self.text(FOLDER).is_empty() {
            let shown = moved(self.text(FOLDER));
            self.texts.insert(FOLDER, shown);
        }
        self.list_records();
        Ok(new)
    }

    /// The question before a folder is deleted.
    pub fn folder_question(&self, path: &str) -> String {
        let inside = self.memories.iter().filter(|m| in_folder(&m.group, path));
        match inside.count() {
            0 => format!("Delete the folder {}?", raw(path)),
            1 => format!("Delete the folder {} with 1 memory in it?", raw(path)),
            n => format!("Delete the folder {} with {n} memories in it?", raw(path)),
        }
    }

    /// Deletes a folder and everything in it.
    pub fn delete_folder(&mut self, path: &str) -> Result<String, String> {
        let path = self.known_folder(path)?;
        if path == USEFUL || GROUPS.contains(&path.as_str()) {
            return Err("This folder can only be hidden".into());
        }
        let inside = self.memories.iter().filter(|m| in_folder(&m.group, &path));
        let mut gone: Vec<String> = inside
            .flat_map(|m| [m.id.clone(), format!("{BESIDE}{}", m.id)])
            .collect();
        let folders = self
            .favorites
            .folders
            .keys()
            .filter(|p| in_folder(p, &path));
        gone.extend(folders.map(|p| format!("{ABOUT}{p}")));
        gone.retain(|id| self.records.memory_fields(id).is_some());
        self.records.delete_memories(&gone)?;
        if in_folder(self.text(FOLDER), &path) && !self.text(FOLDER).is_empty() {
            self.texts.insert(FOLDER, String::new());
        }
        self.list_records();
        Ok(format!("{} is deleted", raw(&path)))
    }

    /// Everything of the shipped list is there again.
    pub fn restore_useful(&mut self) -> Result<(), String> {
        self.keep_folder(USEFUL, |fields| {
            fields.insert("HIDDEN".into(), String::new());
            fields.insert("LEFT_OUT".into(), String::new());
        })
    }

    // Memories

    /// Those of the chosen folder in the chosen order. The shipped ones are only in their own folder.
    pub fn shown_memories(&self) -> Vec<&Memory> {
        let folder = self.text(FOLDER);
        if folder == USEFUL {
            return self.sorted(self.favorites.useful.iter().collect());
        }
        let hidden = |m: &Memory| !self.is_on(SHOW_HIDDEN) && self.is_folder_hidden(&m.group);
        let all = self.memories.iter();
        let all = all.filter(|m| in_folder(&m.group, folder) && !hidden(m));
        self.sorted(all.collect())
    }

    fn sorted<'a>(&self, mut all: Vec<&'a Memory>) -> Vec<&'a Memory> {
        match self.option(ORDER) {
            "Name" => all.sort_by_key(|m| m.name.to_lowercase()),
            "Frequency" => all.sort_by(|a, b| a.frequency.total_cmp(&b.frequency)),
            _ => {}
        }
        all
    }

    /// One of the person's memories, or one that comes with the app.
    pub fn memory_by_id(&self, id: &str) -> Result<&Memory, String> {
        let mut all = self.memories.iter().chain(&self.favorites.useful);
        all.find(|m| m.id == id)
            .ok_or(format!("There is no memory with the id \"{id}\""))
    }

    /// The shipped memories, for other programs.
    pub fn useful_memories(&self) -> &[Memory] {
        &self.favorites.useful
    }

    /// Goes to a memory: the receiver, and the transceiver if it follows or if there is nothing else.
    pub fn take_memory(&mut self, id: &str) -> Result<(), String> {
        let memory = self.memory_by_id(id)?.clone();
        self.texts.insert("Memory name", memory.name.clone());
        self.memory = Some(memory.id.clone());
        let more = &memory.more;
        let connected = self.is_on(transceiver::SWITCH)
            && self.transceiver.status.connection == Connection::Connected;
        if self.receiver().is_none() && !connected {
            self.has_radio();
            return Ok(());
        }
        if self.receiver().is_some() {
            self.jump_with(memory.frequency, memory.mode);
            let arrives = self.at_radio(memory.frequency);
            if let Some(width) = more.width
                && let Some(rx) = self.receiver_mut().filter(|r| r.frequency == arrives)
            {
                rx.width = width.min(rx.mode.widest());
                self.sync();
            }
            self.send_as(more);
        }
        let follows = !["Off", "Receiver follows"].contains(&self.option(transceiver::FOLLOW));
        match connected && (follows || self.receiver().is_none()) {
            true => self.set_transceiver_like(&memory),
            false => Ok(()),
        }
    }

    /// Only the transceiver goes there, whether it follows or not.
    pub fn take_memory_on_radio(&mut self, id: &str) -> Result<(), String> {
        let memory = self.memory_by_id(id)?.clone();
        self.set_transceiver_like(&memory)
    }

    /// Where a radio that transmits sends, compared to the receiver.
    fn send_as(&mut self, more: &More) {
        let mhz = |hz: f64| ((hz / 1e2).round() / 1e4).to_string();
        let way = match (more.second, more.shift) {
            (Some(second), _) => {
                self.texts.insert(transmit::SEND_MHZ, mhz(second));
                transmit::OTHER
            }
            (_, Some(shift)) => {
                self.texts.insert(transmit::SHIFT, mhz(shift));
                transmit::REPEATER
            }
            // What the person has set stays.
            _ if !self.favorites.has_set_way => return,
            _ => transmit::SAME,
        };
        self.favorites.has_set_way = way != transmit::SAME;
        self.set_option(transmit::WAY, way);
    }

    /// Frequency, mode, and as much of the rest as this transceiver has. Whatever it does not have is left out and told.
    fn set_transceiver_like(&mut self, memory: &Memory) -> Result<(), String> {
        let more = &memory.more;
        let mode = match more.radio_mode.as_str() {
            "" => memory.mode.label(),
            own => own,
        };
        self.set_transceiver_place(memory.frequency, mode)?;
        let controls = self.transceiver.status.portrait.controls.clone();
        let has = |name: &str| controls.iter().any(|c| c.name == name && c.settable);
        let mut wishes: Vec<(String, String)> = Vec::new();
        let mut missing = Vec::new();
        let mut wish = |name: &str, value: String| wishes.push((name.into(), value));
        // What the person has set stays, what the memory before has set goes.
        if !more.tone.is_empty() || self.favorites.has_set_tone {
            self.favorites.has_set_tone = !more.tone.is_empty();
            match repeater::tone_wishes(&controls, &more.tone) {
                Some(all) => all
                    .iter()
                    .for_each(|(name, value)| wish(name, value.clone())),
                None => missing.push("tone"),
            }
        }
        // As the radio does it itself, or else with its second frequency.
        let shift = more.shift.filter(|_| more.second.is_none());
        let itself = shift.and_then(|s| repeater::shift_wishes(&controls, s));
        let shifts = itself.is_some();
        let back =
            || repeater::shift_wishes(&controls, 0.0).filter(|_| self.favorites.has_set_shift);
        for (name, value) in itself.or_else(back).into_iter().flatten() {
            wish(&name, value);
        }
        self.favorites.has_set_shift = shifts;
        let shift = shift.filter(|_| !shifts);
        let second = more.second.or(shift.map(|s| memory.frequency + s));
        if has("split") {
            match second {
                Some(second) if has("b") => {
                    wish("b", second.to_string());
                    wish("split", "on".into());
                }
                Some(_) => missing.push("second frequency"),
                None => wish("split", "off".into()),
            }
        } else if second.is_some() {
            missing.push("second frequency");
        }
        if let Some(power) = more.power {
            wish("power", power.to_string());
        }
        for (name, value) in &more.controls {
            wish(name, value.clone());
        }
        for (name, value) in wishes {
            let control = controls.iter().find(|c| c.name.eq_ignore_ascii_case(&name));
            let done = match control {
                Some(c) if c.settable && may_set(&c.name, &c.kind) => {
                    self.set_control_from_text(&name, &value).is_ok()
                }
                _ => false,
            };
            if !done {
                missing.push(match name.as_str() {
                    "power" => "power",
                    "split" | "b" => "second frequency",
                    _ => "some controls",
                });
            }
        }
        missing.dedup();
        match missing.is_empty() {
            true => Ok(()),
            false => Err(format!(
                "The transceiver does not take this from the memory: {}",
                missing.join(", ")
            )),
        }
    }

    /// What is set at the moment, for a new memory: also what the transceiver has if it is on this frequency.
    pub fn more_from_here(&self, radio: bool) -> More {
        let mut more = More::default();
        let hz = self.receiver().filter(|_| !radio).map(|rx| {
            if (rx.width - rx.mode.width()).abs() > 1e-6 {
                more.width = Some(rx.width);
            }
            self.on_air(rx)
        });
        let status = &self.transceiver.status;
        let near = |a: f64, b: f64| (a - b).abs() < 1e3;
        let there = status
            .frequency
            .filter(|t| hz.is_none_or(|hz| near(*t, hz)));
        if self.is_on(transceiver::SWITCH) && there.is_some() {
            if let Some(mode) = &status.mode {
                more.radio_mode = mode.name.clone();
            }
            let value = |name: &str| status.values.get(name).copied();
            if value("split").is_some_and(|v| v != 0.0) {
                more.second = value("b").filter(|hz| *hz > 0.0);
            }
            let controls = &status.portrait.controls;
            more.tone = repeater::tone_now(controls, &status.values);
            more.shift = repeater::shift_now(controls, &status.values);
        } else if self.option(transmit::WAY) == transmit::OTHER {
            let mhz = self.text(transmit::SEND_MHZ).trim().replace(',', ".");
            let hz = mhz.parse::<f64>().ok().map(|mhz| (mhz * 1e6).round());
            more.second = hz.filter(|hz| (1e3..=1e12).contains(hz));
        } else if self.option(transmit::WAY) == transmit::REPEATER {
            let mhz = self.text(transmit::SHIFT).trim().replace(',', ".");
            let hz = mhz.replace('\u{2212}', "-").parse::<f64>().ok();
            more.shift = hz.map(|mhz| (mhz * 1e6).round()).filter(|s| *s != 0.0);
        }
        more
    }

    /// Frequency and mode of the receiver, or of the transceiver if it is meant or if there is no receiver.
    pub fn tuned_place(&self, radio: bool) -> Option<(f64, Mode)> {
        if let Some(rx) = self.receiver().filter(|_| !radio) {
            return Some((self.on_air(rx), rx.mode));
        }
        let status = &self.transceiver.status;
        let hz = status
            .frequency
            .filter(|_| self.is_on(transceiver::SWITCH))?;
        let mode = status.mode.as_ref().map(|m| m.name.clone());
        Some((hz, mode.and_then(|m| mode_named(&m)).unwrap_or(Mode::Usb)))
    }

    /// Saves where the receiver or the transceiver is, in the folder that is shown.
    pub fn save_memory(&mut self, radio: bool) {
        let Some((frequency, mode)) = self.tuned_place(radio) else {
            return self.say("There is no receiver");
        };
        let folder = match self.text(FOLDER) {
            "" | USEFUL => "Other".to_string(),
            folder => folder.into(),
        };
        let more = self.more_from_here(radio);
        let result = self
            .add_memory(None, frequency, mode, &folder)
            .and_then(|mut m| {
                m.more = more;
                self.change_memory(&m)?;
                Ok(m)
            });
        self.tell(result.map(|m| format!("Saved as {}", raw(m.name))));
    }

    /// A copy in a folder. This is how a shipped one becomes one's own.
    pub fn copy_memory(&mut self, id: &str, folder: Option<&str>) -> Result<Memory, String> {
        let old = self.memory_by_id(id)?.clone();
        let folder = match folder.map(clean_path) {
            Some(folder) if !folder.is_empty() => folder,
            _ if old.group == USEFUL => "Other".into(),
            _ => old.group.clone(),
        };
        if in_folder(&folder, USEFUL) {
            return Err("This folder comes with the app. Choose another one".into());
        }
        let mut new = self.add_memory(Some(&old.name), old.frequency, old.mode, &folder)?;
        new.more = old.more;
        self.change_memory(&new)?;
        Ok(new)
    }

    /// Up or down in its own order, past the next one that is shown.
    pub fn move_memory(&mut self, id: &str, step: isize) -> Result<(), String> {
        if self.option(ORDER) != OWN_ORDER {
            return Err("Choose the own order first".into());
        }
        let shown: Vec<String> = self.shown_memories().iter().map(|m| m.id.clone()).collect();
        let at = shown.iter().position(|m| m == id);
        let at = at.ok_or("This memory is not shown")?;
        let Some(other) = at.checked_add_signed(step).and_then(|i| shown.get(i)) else {
            return Ok(());
        };
        if id.starts_with(SHIPPED) {
            return Err("This folder comes with the app. Copy the memory first".into());
        }
        // Moving in the whole list keeps the order of those that are not shown. Numbers are written only where they
        // change, and always anew, because two devices may have given the same.
        let mut all: Vec<String> = self.memories.iter().map(|m| m.id.clone()).collect();
        let place = |all: &Vec<String>, id: &str| all.iter().position(|m| m == id);
        let (Some(from), Some(to)) = (place(&all, id), place(&all, other)) else {
            return Ok(());
        };
        let moved = all.remove(from);
        all.insert(to, moved);
        let mut changed = Vec::new();
        for (i, id) in all.into_iter().enumerate() {
            let mut fields = self.records.memory_fields(&id).unwrap_or_default();
            if fields.get("ORDER") != Some(&i.to_string()) {
                fields.insert("ORDER".into(), i.to_string());
                changed.push((id, fields));
            }
        }
        self.records.put_memories(changed)?;
        self.list_records();
        Ok(())
    }

    /// Deletes one of the person, or takes one out of the shipped list.
    pub fn remove_memory(&mut self, id: &str) -> Result<String, String> {
        if !id.starts_with(SHIPPED) {
            return self.delete_memory(id);
        }
        let name = self.memory_by_id(id)?.name.clone();
        let known = self
            .favorites
            .folders
            .get(USEFUL)
            .cloned()
            .unwrap_or_default();
        let mut left_out = known.left_out;
        left_out.insert(id.into());
        self.keep_folder(USEFUL, |fields| {
            fields.insert("LEFT_OUT".into(), json!(left_out).to_string());
        })?;
        Ok(format!("{name} is taken out of the list"))
    }

    // Files

    /// What is shown now, in one of the forms, and how many they are.
    pub fn memories_text(&self, form: Form) -> (String, Option<usize>) {
        let all = self.shown_memories();
        (exchange::write(&all, form), Some(all.len()))
    }

    pub fn read_memories(&mut self, path: &Path) -> Result<String, String> {
        let text = crate::picked::text_of(path)?;
        self.import_memories(&text)
    }

    /// Adds what is in the text and not there yet.
    pub fn import_memories(&mut self, text: &str) -> Result<String, String> {
        let found = exchange::read(text)?;
        let mut order = (now() * 1000.0) as u64;
        let mut new: Vec<(String, Fields)> = Vec::new();
        let mut known: BTreeSet<(u64, String, String)> = BTreeSet::new();
        let key = |m: &Memory| (m.frequency as u64, m.name.clone(), m.group.clone());
        known.extend(self.memories.iter().map(key));
        let mut count = 0;
        for mut memory in found.memories {
            memory.name = match memory.name.trim() {
                "" => crate::screen::mhz(memory.frequency),
                name => name.into(),
            };
            memory.group = match clean_path(&memory.group) {
                group if group.is_empty() || GROUPS[0] == group || in_folder(&group, USEFUL) => {
                    "Other".into()
                }
                group => group,
            };
            if !known.insert(key(&memory)) {
                continue;
            }
            memory.id = new_id();
            order += 1;
            count += 1;
            new.extend(memory.records(order));
        }
        self.records.put_memories(new)?;
        self.list_records();
        let mut words = match count {
            1 => "1 memory is imported".to_string(),
            n => format!("{n} memories are imported"),
        };
        if !found.unknown.is_empty() {
            let first: Vec<String> = found.unknown.iter().take(5).map(usize::to_string).collect();
            let more = if found.unknown.len() > 5 {
                " and more"
            } else {
                ""
            };
            words += &format!(". Not understood: line {}{more}", first.join(", "));
        }
        Ok(words)
    }

    // Quick marks

    pub fn quick_marks(&self) -> Vec<(f64, Mode)> {
        let all: Vec<(f64, String)> = serde_json::from_str(self.text(MARKS)).unwrap_or_default();
        let all = all.into_iter().filter(|m| (1e3..=1e12).contains(&m.0));
        all.filter_map(|(hz, mode)| Some((hz, mode_named(&mode)?)))
            .collect()
    }

    fn keep_marks(&mut self, all: &[(f64, Mode)]) {
        let all: Vec<_> = all.iter().map(|(hz, mode)| (hz, mode.label())).collect();
        let text = match all.is_empty() {
            true => String::new(),
            false => json!(all).to_string(),
        };
        self.texts.insert(MARKS, text);
        self.unsaved = true;
    }

    /// Keeps frequency and mode without asking for a name.
    pub fn quick_mark(&mut self, radio: bool) {
        let Some((hz, mode)) = self.tuned_place(radio) else {
            return self.say("There is no receiver");
        };
        let mut all = self.quick_marks();
        // The same place once, with the newest mode.
        all.retain(|m| (m.0 - hz).abs() >= 1.0);
        all.push((hz, mode));
        self.keep_marks(&all);
        self.say(format!(
            "Marked {} {}",
            crate::screen::mhz(hz),
            mode.label()
        ));
    }

    pub fn remove_mark(&mut self, index: usize) {
        let mut all = self.quick_marks();
        if index < all.len() {
            all.remove(index);
            self.keep_marks(&all);
        }
    }

    pub fn clear_marks(&mut self) {
        self.keep_marks(&[]);
    }

    pub fn go_to_mark(&mut self, index: usize, radio: bool) {
        let Some((hz, mode)) = self.quick_marks().get(index).copied() else {
            return;
        };
        if self.receiver().is_some() && !radio {
            return self.jump_with(hz, mode);
        }
        let result = self.set_transceiver_place(hz, mode.label());
        self.or_say(result);
    }

    /// The mark behind or before the one where the receiver is, in the order they were made. After the last comes the
    /// first.
    pub fn next_saved(&mut self, step: isize, radio: bool) {
        let all = self.quick_marks();
        if all.is_empty() {
            return self.say("There is no quick mark yet");
        }
        let count = all.len() as isize;
        let here = self.tuned_place(radio).map(|t| t.0);
        let at = all
            .iter()
            .position(|m| here.is_some_and(|h| (m.0 - h).abs() < 1.0));
        let next = match at {
            Some(at) => (at as isize + step).rem_euclid(count),
            None if step > 0 => 0,
            None => count - 1,
        };
        self.go_to_mark(next as usize, radio);
    }

    /// Whether a key of this part was pressed.
    pub fn favorites_key(&mut self, key: &gpui::Keystroke) -> bool {
        if !key.modifiers.control || key.modifiers.shift || key.modifiers.alt {
            return false;
        }
        match key.key.as_str() {
            "f5" => self.next_saved(1, false),
            "f6" => self.next_saved(-1, false),
            "f7" => self.quick_mark(false),
            _ => return false,
        }
        true
    }

    // On the spectrum

    /// What is drawn at its frequency in this part of what a radio receives.
    pub fn scope_marks(&self, center: f64, span: f64) -> Vec<Flagged> {
        if !self.is_on(ON_SCOPE) {
            return Vec::new();
        }
        let size = match self.option(SIZE) {
            "Small" => 10.0,
            "Large" => 15.0,
            _ => 12.0,
        };
        let inside = |hz: f64| (self.at_radio(hz) - center).abs() <= span / 2.0;
        let memories = self.memories.iter();
        let useful = self.favorites.useful.iter();
        let memories = memories.chain(useful).filter(|m| inside(m.frequency));
        let memories = memories.filter(|m| !self.is_folder_hidden(&m.group));
        let mut all: Vec<Flagged> = memories
            .map(|m| Flagged {
                hz: self.at_radio(m.frequency),
                name: match m.group == USEFUL {
                    true => m.name.clone().into(),
                    false => raw(&m.name),
                },
                key: m.id.clone(),
                size,
                quick: false,
            })
            .collect();
        let marks = self.quick_marks().into_iter().enumerate();
        all.extend(
            marks
                .filter(|(_, m)| inside(m.0))
                .map(|(i, (hz, mode))| Flagged {
                    hz: self.at_radio(hz),
                    name: format!("{} {}", crate::screen::mhz(hz), mode.label()).into(),
                    key: format!("mark {i}"),
                    size,
                    quick: true,
                }),
        );
        // The same frequency is written once; what the person has saved comes first.
        let mut places: Vec<f64> = Vec::new();
        all.retain(|m| {
            let new = m.quick || !places.iter().any(|p| (p - m.hz).abs() < 1.0);
            places.push(m.hz);
            new
        });
        all
    }

    /// A name on the spectrum was clicked.
    pub fn take_scope_mark(&mut self, device: usize, key: &str) {
        let _ = self.select_radio(device);
        if let Some(index) = key.strip_prefix("mark ").and_then(|i| i.parse().ok()) {
            return self.go_to_mark(index, false);
        }
        let result = self.take_memory(key);
        self.or_say(result);
    }

    // For the search and for other programs

    pub fn favorite_functions(&self) -> Vec<(String, Rc<dyn Fn(&mut Self)>)> {
        type Run = Rc<dyn Fn(&mut Station)>;
        let mut all: Vec<(String, Run)> = vec![
            (MARK.into(), Rc::new(|s: &mut Self| s.quick_mark(false))),
            (NEXT.into(), Rc::new(|s: &mut Self| s.next_saved(1, false))),
            (
                BEFORE.into(),
                Rc::new(|s: &mut Self| s.next_saved(-1, false)),
            ),
            ("Delete all quick marks".into(), Rc::new(Self::clear_marks)),
            (
                "Restore the useful frequencies".into(),
                Rc::new(|s: &mut Self| {
                    let result = s.restore_useful();
                    s.or_say(result);
                }),
            ),
        ];
        use crate::picked::{Picked, Saved};
        use crate::records::FileWish;
        for (name, wish) in [
            ("Import memories", FileWish::Read(Picked::Memories)),
            ("Export memories", FileWish::Write(Saved::Memories)),
            (
                "Export memories as CSV",
                FileWish::Write(Saved::MemoriesCsv),
            ),
            (
                "Export memories for CHIRP",
                FileWish::Write(Saved::MemoriesChirp),
            ),
        ] {
            all.push((
                name.into(),
                Rc::new(move |s: &mut Self| s.file_wish = Some(wish)),
            ));
        }
        for folder in self.folders(true) {
            let title = page::folder_title(&folder);
            let hidden = self.is_folder_hidden(&folder);
            let (path, other) = (folder.clone(), folder);
            let show: Run = Rc::new(move |s| {
                s.texts.insert(FOLDER, path.clone());
                s.show_memories();
            });
            all.push((format!("Show the folder {title}"), show));
            let name = match hidden {
                true => format!("Show the folder {title} again"),
                false => format!("Hide the folder {title}"),
            };
            let run: Run = Rc::new(move |s| {
                let result = s.hide_folder(&other, !hidden);
                s.or_say(result);
            });
            all.push((name, run));
        }
        if !self.is_folder_hidden(USEFUL) {
            for memory in &self.favorites.useful {
                let id = memory.id.clone();
                let run: Run = Rc::new(move |s| {
                    let result = s.take_memory(&id);
                    s.or_say(result);
                });
                all.push((
                    format!("{}, {} MHz", memory.name, memory.frequency / 1e6),
                    run,
                ));
            }
        }
        all
    }

    /// Folders and quick marks, for other programs.
    pub fn favorites_state(&self) -> Value {
        let folders = self.folders(true).into_iter().map(|f| {
            let inside = match f == USEFUL {
                true => self.favorites.useful.len(),
                false => self
                    .memories
                    .iter()
                    .filter(|m| in_folder(&m.group, &f))
                    .count(),
            };
            json!({"name": f, "hidden": self.is_folder_hidden(&f), "memories": inside})
        });
        let marks = self.quick_marks().into_iter();
        let marks = marks.map(|(hz, mode)| json!({"frequency_hz": hz, "mode": mode.label()}));
        json!({"folders": folders.collect::<Vec<_>>(), "quick_marks": marks.collect::<Vec<_>>()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_hold_others() {
        assert!(in_folder("Repeaters/Berlin", "Repeaters") && in_folder("Repeaters", "Repeaters"));
        assert!(
            !in_folder("Repeaters 2", "Repeaters") && !in_folder("Repeaters", "Repeaters/Berlin")
        );
        assert!(in_folder("anything", "") && in_folder("anything", "All"));
        assert_eq!(clean_path(" a / /b\\c/"), "a/b/c");
    }

    #[test]
    fn useful_frequencies_are_understood() {
        let text = include_str!("../assets/bands/useful.txt");
        let lines = text
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'));
        let count = lines.count();
        let known: BTreeSet<String> = (1..=3).flat_map(useful).map(|m| m.id).collect();
        assert_eq!(known.len(), count);
        // Region 1 has other calling frequencies than Region 2.
        let has = |region, hz: f64| useful(region).iter().any(|m| m.frequency == hz);
        assert!(has(1, 145.5e6) && !has(2, 145.5e6) && has(2, 146.52e6) && !has(1, 146.52e6));
    }

    #[test]
    fn a_memory_never_makes_a_radio_transmit() {
        use perfect_sdr_rig::Kind;
        for name in ["ptt", "PTT", "vox", "tune", "tuner"] {
            assert!(!may_set(name, &Kind::Switch), "{name}");
        }
        assert!(!may_set("swap", &Kind::Action) && may_set("nr", &Kind::Switch));
    }
}
