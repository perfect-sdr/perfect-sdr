// SPDX-License-Identifier: MPL-2.0

//! The contacts and memories of the person: reading them from the disk, changing them, and files for other programs.
//!
//! What is on the screen is a copy that is made again after every change. A change counts only once it is on the
//! disk; if that fails the person is told, and what they typed stays in the fields.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::Context;
#[cfg(not(target_os = "ios"))]
use gpui::PathPromptOptions;
use std::collections::BTreeMap;

use perfect_sdr_logbook::arrive::Twice;
use perfect_sdr_logbook::{
    CARD_DESIGN, Card, Contact as Entry, Fields, LOGBOOK, Restore, Store, adif, fields, label,
    new_id,
};

use crate::card::{Design, Facts, Shelf};
use crate::cluster::deeds::SpotFile;
use crate::cluster::ways::AlarmFile;
use crate::favorites::{BESIDE, More};
use crate::files::{self, Folder};
use crate::own::{OF_CONTACT, made_as};
use crate::panels::GROUPS;
use crate::station::*;
use crate::words::t;
use crate::{config, print};

/// A contact as the screens show it.
#[derive(Clone, Default)]
pub struct Contact {
    pub id: String,
    /// Year, month and day.
    pub date: String,
    pub time: String,
    pub call: String,
    pub name: String,
    pub band: String,
    pub mhz: String,
    pub mode: String,
    pub sent: String,
    pub received: String,
    pub grid: String,
    pub satellite: String,
    /// The own callsign and place at that time, in capital letters.
    pub own: String,
    pub own_grid: String,
    pub comment: String,
    /// State of the card: "Make card", "Sent", "Received" or "No card".
    pub card: &'static str,
    pub card_sent: bool,
    /// The name of its own card design. Empty if it has the one of all others.
    pub design: String,
    pub shortwave: bool,
    pub ssb: bool,
    /// With seconds, so that two contacts in one minute stand in the right order.
    pub moment: String,
    /// What the search looks through, in capital letters.
    pub words: String,
}

impl Contact {
    fn new(id: &str, fields: &Fields) -> Self {
        let entry = Entry {
            fields: fields.clone(),
        };
        let text = |name: &str| entry.get(name).to_string();
        let mut contact = Self {
            id: id.into(),
            date: entry.date(),
            time: entry.time(),
            call: text("CALL"),
            name: text("NAME"),
            band: entry.band(),
            mhz: entry.mhz(),
            mode: entry.mode().into(),
            sent: text("RST_SENT"),
            received: text("RST_RCVD"),
            grid: text("GRIDSQUARE").to_uppercase(),
            satellite: text("SAT_NAME"),
            own: text("STATION_CALLSIGN").to_uppercase(),
            own_grid: text("MY_GRIDSQUARE").to_uppercase(),
            comment: text("COMMENT"),
            card: entry.card().label(),
            card_sent: entry.card_sent(),
            design: text(CARD_DESIGN),
            shortwave: entry.is_shortwave(),
            ssb: entry.is_ssb(),
            moment: format!("{} {}", entry.date(), entry.get("TIME_ON")),
            words: String::new(),
        };
        let c = &contact;
        contact.words = [&c.call, &c.name, &c.grid, &c.satellite, &c.comment]
            .map(|t| t.to_uppercase())
            .join(" ");
        contact
    }
}

/// A saved frequency.
#[derive(Clone, Debug)]
pub struct Memory {
    pub id: String,
    pub name: String,
    pub frequency: f64,
    pub mode: Mode,
    /// Its folder, with a stroke between the levels.
    pub group: String,
    pub more: More,
}

impl Memory {
    /// With its place in the list.
    fn read(id: &str, fields: &Fields) -> Option<(u64, Self)> {
        let text = |name: &str| fields.get(name).map_or("", String::as_str);
        let frequency = text("FREQUENCY_HZ").parse::<f64>().ok();
        let memory = Self {
            id: id.into(),
            name: text("NAME").into(),
            frequency: frequency.filter(|hz| hz.is_finite() && *hz > 0.0)?,
            mode: Mode::ALL.into_iter().find(|m| m.label() == text("MODE"))?,
            group: text("GROUP").into(),
            more: More::default(),
        };
        Some((text("ORDER").parse().unwrap_or(u64::MAX), memory))
    }

    /// The memory and what it holds besides, each as a record.
    pub fn records(&self, order: u64) -> Vec<(String, Fields)> {
        let more = (format!("{BESIDE}{}", self.id), self.more.fields());
        vec![(self.id.clone(), self.fields(order)), more]
    }

    fn fields(&self, order: u64) -> Fields {
        [
            ("NAME", self.name.clone()),
            ("FREQUENCY_HZ", self.frequency.to_string()),
            ("MODE", self.mode.label().into()),
            ("GROUP", self.group.clone()),
            ("ORDER", order.to_string()),
        ]
        .map(|(name, text)| (name.to_string(), text))
        .into()
    }
}

/// Useful frequencies for the first start. They have fixed ids, so that they are not there twice when two devices
/// share their memories one day.
fn first_memories() -> Vec<(String, Fields)> {
    [
        ("iss-voice", "ISS voice", 145.8e6, Mode::Nfm, "Satellites"),
        (
            "iss-repeater",
            "ISS repeater",
            437.8e6,
            Mode::Nfm,
            "Satellites",
        ),
        ("so-50", "SO-50", 436.795e6, Mode::Nfm, "Satellites"),
        (
            "2-m-calling",
            "2 m calling",
            145.5e6,
            Mode::Nfm,
            "Repeaters",
        ),
        (
            "70-cm-calling",
            "70 cm calling",
            433.5e6,
            Mode::Nfm,
            "Repeaters",
        ),
        ("iss-aprs", "ISS APRS", 145.825e6, Mode::Nfm, "Satellites"),
        (
            "meteor-m2-4",
            "Meteor-M2 4",
            137.9e6,
            Mode::Nfm,
            "Satellites",
        ),
        ("air-emergency", "Air emergency", 121.5e6, Mode::Am, "Other"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (id, name, frequency, mode, group))| {
        let memory = Memory {
            id: format!("start-{id}"),
            name: name.into(),
            frequency,
            mode,
            group: group.into(),
            more: More::default(),
        };
        (memory.id.clone(), memory.fields(i as u64))
    })
    .collect()
}

/// A store, or why it cannot be used.
type Kept = Result<Store, String>;

fn open(name: &str, device: &str) -> Kept {
    let folder = config::folder()
        .ok_or("There is no home folder")?
        .join(name);
    Store::open(folder.clone(), device)
        .map_err(|e| format!("Cannot read {}: {e}", folder.display()))
}

fn change(
    kept: &mut Kept,
    run: impl FnOnce(&mut Store) -> std::io::Result<()>,
) -> Result<(), String> {
    let store = kept.as_mut().map_err(|e| e.clone())?;
    run(store).map_err(|e| format!("Not saved: {e}"))
}

pub struct Records {
    device: String,
    contacts: Kept,
    memories: Kept,
    /// Settings that are the same on all devices, each with its name as id.
    settings: Kept,
    /// Own designs of QSL cards for the other devices, and their pictures.
    designs: Kept,
    /// Another device has changed them.
    new_designs: bool,
    /// Goes up whenever the lists were made again.
    pub changes: u64,
}

impl Records {
    pub fn open(device: &str) -> Self {
        let mut memories = open("memories", device);
        if let Ok(store) = &mut memories
            && store.is_new()
            && let Err(e) = store.put_first(first_memories())
        {
            log::error!(target: "files", "Cannot save the first memories: {e}");
        }
        Self {
            device: device.into(),
            contacts: open("logbook", device),
            settings: open("settings", device),
            designs: open("designs", device),
            new_designs: false,
            changes: 0,
            memories,
        }
    }

    /// Everything in the store of the memories: they, what belongs to them, and folders. See `favorites.rs`.
    pub fn memory_records(&self) -> impl Iterator<Item = (&str, &Fields)> {
        self.memories.iter().flat_map(Store::all)
    }

    pub fn memory_fields(&self, id: &str) -> Option<Fields> {
        self.memories.as_ref().ok()?.get(id).cloned()
    }

    /// Writes records whole. Empty texts are left out.
    pub fn put_memories(&mut self, mut new: Vec<(String, Fields)>) -> Result<(), String> {
        // They stand on one line in the list and on the buttons.
        for text in new.iter_mut().flat_map(|(_, f)| f.values_mut()) {
            *text = text.replace(|c: char| c.is_control(), " ");
        }
        change(&mut self.memories, |s| s.put(new))
    }

    pub fn delete_memories(&mut self, ids: &[String]) -> Result<(), String> {
        change(&mut self.memories, |s| s.delete(ids))
    }

    /// All contacts with their ids.
    pub fn entries(&self) -> impl Iterator<Item = (&str, Entry)> {
        let all = self.contacts.iter().flat_map(Store::all);
        all.map(|(id, f)| (id, Entry { fields: f.clone() }))
    }

    /// What is wrong with the logbook, if anything.
    pub fn problem(&self) -> Option<String> {
        match &self.contacts {
            Err(e) => Some(e.clone()),
            Ok(store) if store.damaged > 0 => Some(format!(
                "{} left out",
                plural(store.damaged, "damaged line")
            )),
            Ok(_) => None,
        }
    }

    /// Whether any device has ever shared settings.
    pub fn knows_settings(&self) -> bool {
        self.settings.as_ref().is_ok_and(|s| !s.is_new())
    }

    /// Whether this setting was ever shared, also if it is back in its first state now.
    pub fn knows_setting(&self, name: &str) -> bool {
        self.settings.as_ref().is_ok_and(|s| s.knows(name))
    }

    pub fn settings(&self) -> BTreeMap<String, String> {
        let value = |(id, fields): (&str, &Fields)| {
            // Without a value the text was cleared.
            let value = fields.get("VALUE").cloned().unwrap_or_default();
            (id.to_string(), value)
        };
        self.settings
            .iter()
            .flat_map(|s| s.all().map(value))
            .collect()
    }

    /// Shares these settings; those without a value are back in their first state.
    pub fn save_settings(&mut self, changes: &[(String, Option<String>)]) -> Result<(), String> {
        let mut new = Vec::new();
        let mut gone = Vec::new();
        for (name, value) in changes {
            match value {
                Some(value) => new.push((
                    name.clone(),
                    Fields::from([("VALUE".into(), value.clone())]),
                )),
                None => gone.push(name.clone()),
            }
        }
        change(&mut self.settings, |s| {
            s.put(new)?;
            s.delete(&gone)
        })
    }

    /// Reads what came from other devices.
    pub fn look_at_designs(&mut self) {
        match &mut self.designs {
            Ok(store) => match store.refresh() {
                Ok(new) => self.new_designs |= new,
                Err(e) => log::error!(target: "files", "Cannot read the designs again: {e}"),
            },
            Err(_) => {
                self.designs = open("designs", &self.device);
                self.new_designs |= self.designs.is_ok();
            }
        }
    }

    /// The shared designs with their texts; `None` is one that was deleted.
    pub fn designs(&self) -> BTreeMap<String, Option<String>> {
        let store = self.designs.iter();
        let every = store.flat_map(Store::every);
        every
            .filter(|(id, _)| id.starts_with("design "))
            .map(|(id, fields)| (id.into(), fields.and_then(|f| f.get("DESIGN").cloned())))
            .collect()
    }

    pub fn design_picture(&self, name: &str) -> Option<String> {
        self.designs.as_ref().ok()?.get(name)?.get("DATA").cloned()
    }

    /// Shares a design. A picture that is already there is not written again.
    pub fn save_design(
        &mut self,
        id: &str,
        text: &str,
        pictures: BTreeMap<String, String>,
    ) -> Result<(), String> {
        change(&mut self.designs, |s| {
            let mut new: Vec<_> = pictures
                .into_iter()
                .filter(|(name, _)| s.get(name).is_none())
                .map(|(name, data)| (name, Fields::from([("DATA".into(), data)])))
                .collect();
            new.push((id.into(), Fields::from([("DESIGN".into(), text.into())])));
            s.put(new)
        })
    }

    pub fn delete_design(&mut self, id: &str) -> Result<(), String> {
        change(&mut self.designs, |s| s.delete(&[id.to_string()]))
    }

    /// Reads what other programs changed, and tries again what could not be read.
    fn refresh(&mut self) -> bool {
        let mut changed = false;
        for (name, kept) in [
            ("logbook", &mut self.contacts),
            ("memories", &mut self.memories),
            ("settings", &mut self.settings),
        ] {
            match kept {
                Ok(store) => match store.refresh() {
                    Ok(new) => changed |= new,
                    // What was read before is still right; the next try may work.
                    Err(e) => log::error!(target: "files", "Cannot read the {name} again: {e}"),
                },
                Err(_) => {
                    *kept = open(name, &self.device);
                    changed |= kept.is_ok();
                }
            }
        }
        changed
    }
}

/// Something that needs a window of the desktop to choose a file.
#[derive(Clone, Copy, PartialEq)]
pub enum FileWish {
    /// Macros for the transceiver, to be read or written.
    RadioMacros,
    SaveRadioMacros,
    Import,
    /// A backup, for what is missing.
    Restore,
    /// A backup, to make everything as it was.
    RestoreExactly,
    Export,
    /// To play it.
    Recording,
    /// The folder that all devices share.
    SyncFolder,
    /// A folder for recordings, see `tapes.rs`.
    TapeFolder(crate::tapes::Way),
    /// For the card editor.
    CardPicture,
    /// The earth, as the ground of the maps.
    MapPicture,
    /// For SSTV.
    PictureToSend,
    /// A sound file with SSTV pictures in it, see `sstv/from_file.rs`.
    PictureSound,
    /// For the field of the digital modes and Morse code.
    TextToSend,
    /// For the waterfall.
    Colors,
    /// Sets of macros from a file.
    LoadMacros,
    /// The set of macros that is in use.
    SaveMacros,
    /// The folder of the received pictures.
    PictureFolder,
    /// A template for pictures, to take it over, and where a copy of the chosen one goes.
    Template,
    SaveTemplate,
    /// The list of DX spots or its filters.
    Spots(SpotFile),
    /// The alarms for DX spots, or a sound for one.
    Alarms(AlarmFile),
    /// Callsigns with names, see `lookup/offline.rs`.
    Callbook,
    /// The program that signs for LoTW.
    Tqsl,
    /// Channels of a handheld radio.
    HandheldImport,
    HandheldExport,
    /// Orbital elements, see `sat/sources.rs`.
    OrbitFile,
    /// The same from the clipboard.
    OrbitText,
    OrbitFolder,
    /// A table of the satellites, to save it or to print it.
    Table,
    /// How the controls of the transceiver are arranged.
    SaveRadioLayout,
    LoadRadioLayout,
    /// For band layouts and memories, see `picked.rs`.
    Read(crate::picked::Picked),
    Write(crate::picked::Saved),
    /// A WAV file for the voice messages.
    VoiceMessage,
    /// The file of another calendar.
    Calendar,
}

/// What a question in the middle of the window is about.
#[derive(Clone, PartialEq)]
pub enum Ask {
    DeleteContact(String),
    DeleteMemory(String),
    DeleteRecording(PathBuf),
    DeleteCardDesign(Shelf, String),
    /// The set in use.
    DeleteMacroSet,
    /// All macros become those that come with the app.
    ResetMacros,
    /// A file at the chosen station.
    DeleteAway(String),
    /// Somebody who has access to the chosen station.
    RemovePerson(String),
    DeleteRecordings(Vec<PathBuf>),
    ResetRecording,
    RemoveCallsign(String),
    /// The one at this place of the list.
    RemoveRotator(usize),
    DeleteBandLayout(String),
    DeleteFolder(String),
    SaveCards,
    PrintCards,
    MarkCards,
    /// Sets a field of these contacts to a value.
    ChangeMany(Vec<String>, String, String),
    DeleteMany(Vec<String>),
    /// Makes the logbook as it was in this file.
    Restore(PathBuf),
    /// Something for the online logs.
    Online(crate::online_logs::lists::Question),
    /// Switches the computer off.
    ShutDown,
    /// Makes a handheld radio as it was in this backup.
    RestoreHandheld(PathBuf),
    /// Takes a handheld radio out of the list.
    RemoveHandheld(String),
    /// Takes them out of the list, by number.
    RemoveSatellites(Vec<u64>),
    DeleteOrbitFile(PathBuf),
    /// A device that waits at the station of this radio to be let in without the password.
    LetIn(usize, perfect_sdr_engine::Knock),
}

/// Largest ADIF file that is read; a million contacts are less.
const LARGEST: u64 = 500 << 20;

/// So many cards are drawn at once. More are hardly meant, for example after an import.
const MOST_CARDS: usize = 500;

/// On which frequency a contact through a satellite was sent.
fn sent_mhz(entry: &Entry) -> String {
    let sent = entry.sent_frequency().filter(|_| entry.is_satellite());
    sent.map_or(String::new(), |hz| format!("{:.4}", hz / 1e6))
}

/// Today as ADIF writes it.
pub fn today() -> String {
    date().replace('-', "")
}

pub fn plural(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

impl Station {
    pub fn say(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), self.ticks));
    }

    /// Says how something went, and whether it did.
    pub fn tell(&mut self, result: Result<String, String>) -> bool {
        let fine = result.is_ok();
        if let Err(e) = &result {
            log::warn!(target: "app", "{e}");
        }
        // Long enough to read a path or a reason.
        self.notice = Some((result.unwrap_or_else(|e| e), self.ticks + 240));
        fine
    }

    /// Makes the lists for the screen again. The selected contact stays selected.
    pub fn list_records(&mut self) {
        self.records.changes += 1;
        let selected = self.contacts.get(self.contact).map(|c| c.id.clone());
        let mut contacts: Vec<Contact> = match &self.records.contacts {
            Ok(store) => {
                let open = self.open_book();
                let here = store.all().filter(|(_, f)| crate::books::of(f) == open);
                here.map(|(id, f)| Contact::new(id, f)).collect()
            }
            Err(_) => Vec::new(),
        };
        contacts
            .sort_unstable_by(|a, b| (&b.moment, &b.call, &b.id).cmp(&(&a.moment, &a.call, &a.id)));
        self.contacts = contacts;
        self.log.revision += 1;
        self.contact = selected
            .and_then(|id| self.contacts.iter().position(|c| c.id == id))
            .unwrap_or(0);
        self.list_logged();
        let mut memories: Vec<(u64, Memory)> = match &self.records.memories {
            Ok(store) => store
                .all()
                .filter_map(|(id, f)| {
                    let (order, mut memory) = Memory::read(id, f)?;
                    let more = store.get(&format!("{BESIDE}{id}"));
                    memory.more = more.map(More::read).unwrap_or_default();
                    Some((order, memory))
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        memories.sort_by(|a, b| (a.0, &a.1.id).cmp(&(b.0, &b.1.id)));
        self.memories = memories.into_iter().map(|m| m.1).collect();
        self.list_folders();
        self.list_handhelds();
    }

    /// Another window of the app, or a service that copies files, may have changed something.
    pub fn follow_records(&mut self) {
        if self.records.refresh() {
            self.list_records();
        }
        self.records.look_at_designs();
        self.cards.changed |= std::mem::take(&mut self.records.new_designs);
    }

    // Contacts

    pub fn store(&self) -> Result<&Store, String> {
        self.records.contacts.as_ref().map_err(|e| e.clone())
    }

    /// Changes the logbook on the disk and then the list.
    pub fn change_store<T>(
        &mut self,
        run: impl FnOnce(&mut Store) -> std::io::Result<T>,
    ) -> Result<T, String> {
        let store = self.records.contacts.as_mut().map_err(|e| e.clone())?;
        let done = run(store).map_err(|e| format!("Not saved: {e}"));
        self.list_records();
        done
    }

    pub fn contact_by_id(&self, id: &str) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.id == id)
    }

    /// All fields of a contact, also those that no screen shows.
    pub fn entry(&self, id: &str) -> Option<Entry> {
        let fields = self.records.contacts.as_ref().ok()?.get(id)?.clone();
        Some(Entry { fields })
    }

    pub fn save_entry(&mut self, id: &str, mut entry: Entry) -> Result<(), String> {
        self.complete_entry(id, &mut entry);
        self.refer_to_spot(id, &mut entry);
        if self.entry(id).is_none() {
            self.fill_new(&mut entry);
            entry.set(LOGBOOK, self.open_book());
            self.add_sound(&mut entry);
        }
        entry.check()?;
        if let Some(before) = self.entry(id) {
            entry.compare_with(&before);
        }
        change(&mut self.records.contacts, |s| {
            s.put(vec![(id.to_string(), entry.fields)])
        })?;
        self.list_records();
        self.contact = self
            .contacts
            .iter()
            .position(|c| c.id == id)
            .unwrap_or(self.contact);
        Ok(())
    }

    /// Saves many contacts in one step, without choosing one of them.
    pub fn save_entries(&mut self, entries: Vec<(String, Entry)>) -> Result<(), String> {
        for (_, entry) in &entries {
            entry.check()?;
        }
        let entries = entries.into_iter().map(|(id, mut e)| {
            if self.entry(&id).is_none() {
                e.set(LOGBOOK, self.open_book());
            }
            (id, e.fields)
        });
        let entries = entries.collect();
        change(&mut self.records.contacts, |s| s.put(entries))?;
        self.list_records();
        Ok(())
    }

    /// A contact that happens now, on the frequency of the selected receiver if there is one.
    pub fn new_entry(&self, call: &str) -> Entry {
        let mut entry = Entry::default();
        entry.set("CALL", &call.to_uppercase());
        entry.set("QSO_DATE", &today());
        entry.set("TIME_ON", &clock().replace(':', ""));
        if let Some(rx) = self.receiver() {
            entry.set_mode(&self.logged_mode(rx));
            entry.set_frequency(self.on_air(rx));
        }
        entry.set("STATION_CALLSIGN", &self.text("Callsign").to_uppercase());
        entry.set("MY_GRIDSQUARE", self.text("Grid locator"));
        entry
    }

    /// Adds the contact in the fields, or saves the one that is being changed.
    pub fn log_contact(&mut self) {
        let call = self.text("Call").trim().to_uppercase();
        if call.is_empty() {
            self.say("Type a callsign first");
            return;
        }
        let changed = self.changing.clone();
        let by_hand = self.types_frequency();
        let through = self.heard_through();
        // QO-100 moves everything by the same distance, so it is known where one sends.
        let up = through.filter(|t| *t == "QO-100" && !by_hand);
        let up = up.and_then(|_| self.own_uplink());
        if changed.is_none()
            && let Some(through) = through
            && self.text("Satellite").is_empty()
        {
            self.texts.insert("Satellite", through.into());
            if let Some(up) = up.filter(|_| self.text(SENT_MHZ).is_empty()) {
                self.texts.insert(SENT_MHZ, format!("{:.4}", up / 1e6));
            }
        }
        let entry = match &changed {
            Some(id) => self.entry(id).ok_or("This contact was deleted".to_string()),
            None => Ok(self.new_entry(&call)),
        };
        let result = entry.and_then(|mut entry| {
            entry.set("CALL", &call);
            for (field, name) in [
                ("Name", "NAME"),
                ("Grid", "GRIDSQUARE"),
                ("Comment", "COMMENT"),
                ("Sent", "RST_SENT"),
                ("Received", "RST_RCVD"),
            ] {
                entry.set(name, self.text(field));
            }
            entry.set_satellite(self.text("Satellite"));
            if changed.is_some() {
                // The fields show no seconds and fewer digits, so only what is different counts.
                if self.text("Date").trim() != entry.date() {
                    entry.set_date(self.text("Date"))?;
                }
                if self.text("UTC").trim() != entry.time() {
                    entry.set_time(self.text("UTC"))?;
                }
            }
            let own = self.text(OF_CONTACT);
            if changed.is_some() && own != entry.get("STATION_CALLSIGN").to_uppercase() {
                entry.set("STATION_CALLSIGN", own);
                if let Some(grid) = self.grid_of_own(own) {
                    entry.set("MY_GRIDSQUARE", &grid);
                }
            }
            if changed.is_some() || by_hand {
                let mhz = self.text("MHz").trim().replace(',', ".");
                if mhz != entry.mhz() {
                    let number = mhz.parse::<f64>().ok();
                    let number = number.filter(|n| n.is_finite() && *n > 0.0);
                    entry.set_frequency(number.ok_or("The frequency is no number in MHz")? * 1e6);
                }
                if self.text("Mode").trim().to_uppercase() != entry.mode() {
                    entry.set_mode(self.text("Mode"));
                }
            }
            let typed = self.text(SENT_MHZ).trim().replace(',', ".");
            if entry.is_satellite() && typed != sent_mhz(&entry) {
                let number = typed.parse::<f64>().ok();
                let number = number.filter(|n| n.is_finite() && *n > 0.0);
                if number.is_none() && !typed.is_empty() {
                    return Err("The frequency sent on is no number in MHz".into());
                }
                entry.set_sent_frequency(number.map(|n| n * 1e6));
            }
            self.hand_over_more(&mut entry);
            self.save_groups(&mut entry)?;
            if changed.is_none() {
                self.note_satellite(&mut entry);
            }
            let id = changed.clone().unwrap_or_else(new_id);
            self.save_entry(&id, entry)?;
            Ok(format!("{call} is saved in the logbook"))
        });
        if self.tell(result) {
            self.clear_form();
        }
    }

    pub fn has_receiver_here(&self) -> bool {
        self.receiver().is_some()
    }

    /// The satellite whose signal is on the screen, if one talks through it.
    pub fn heard_through(&self) -> Option<&'static str> {
        match self.shows_qo100() {
            true => self.qo100_downlink().map(|_| "QO-100"),
            false => self.talks_through(),
        }
    }

    /// Whether the frequency of a new contact is typed, because the radio is not connected to the app.
    pub fn types_frequency(&self) -> bool {
        !self.has_receiver_here() || self.tablet.on && self.quick_by_hand()
    }

    /// The fields that are there now. Frequency and mode are typed if no radio knows them.
    pub fn form_fields(&self) -> Vec<&'static str> {
        let by_hand = self.changing.is_some() || self.types_frequency();
        let there = |field: &&str| match *field {
            "Date" | "UTC" => self.changing.is_some(),
            "MHz" | "Mode" => by_hand,
            SENT_MHZ => !self.text("Satellite").trim().is_empty(),
            _ => true,
        };
        FORM.into_iter()
            .filter(there)
            .chain(self.group_fields())
            .collect()
    }

    /// Empties the fields for the next contact.
    pub fn clear_form(&mut self) {
        self.empty_groups();
        // Without a radio the next contact is mostly on the same band.
        let stays = self.changing.take().is_none() && self.types_frequency();
        for field in FORM {
            if stays && matches!(field, "MHz" | "Mode") {
                continue;
            }
            let text = match field {
                "Sent" | "Received" => "59",
                _ => "",
            };
            self.texts.insert(field, text.into());
        }
    }

    /// Puts the selected contact into the fields.
    pub fn change_contact(&mut self) {
        let Some(c) = self.contacts.get(self.contact).cloned() else {
            return self.say("There is no contact yet");
        };
        for (field, text) in [
            ("Call", c.call),
            ("Sent", c.sent),
            ("Received", c.received),
            ("Name", c.name),
            ("Grid", c.grid),
            ("Satellite", c.satellite),
            ("Comment", c.comment),
            ("Date", c.date),
            ("UTC", c.time),
            ("MHz", c.mhz),
            ("Mode", c.mode),
            (OF_CONTACT, c.own),
        ] {
            self.texts.insert(field, text);
        }
        let entry = self.entry(&c.id).unwrap_or_default();
        self.fill_groups(&entry);
        let sent = sent_mhz(&entry);
        self.texts.insert(SENT_MHZ, sent);
        self.changing = Some(c.id);
        self.edit("Call");
    }

    pub fn ask(&mut self, ask: Ask) {
        self.question = Some(ask);
        self.dialog = Some(Dialog::Question);
    }

    pub fn ask_delete_contact(&mut self) {
        match self.contacts.get(self.contact).map(|c| c.id.clone()) {
            Some(id) => self.ask(Ask::DeleteContact(id)),
            None => self.say("There is no contact yet"),
        }
    }

    /// The question in words, and what the button for yes says.
    pub fn question_text(&self) -> (String, &'static str) {
        match &self.question {
            Some(Ask::DeleteContact(id)) => {
                let what = self.contact_by_id(id).map_or("this contact".into(), |c| {
                    format!("the contact with {} on {}", c.call, c.date)
                });
                (format!("Delete {what}?"), "Delete")
            }
            Some(Ask::DeleteMemory(id)) => {
                let name = self.memories.iter().find(|m| m.id == *id);
                let name = name.map_or("this memory", |m| m.name.as_str());
                (format!("Delete {name} from the memories?"), "Delete")
            }
            Some(Ask::DeleteRecordings(paths)) if paths.len() != 1 => (
                format!(
                    "Delete {} recordings? They cannot be brought back.",
                    paths.len()
                ),
                "Delete",
            ),
            Some(Ask::DeleteRecordings(_)) => (
                "Delete the selected recording? It cannot be brought back.".into(),
                "Delete",
            ),
            Some(Ask::ResetRecording) => (
                "Stop and delete what was recorded since you pressed Record?".into(),
                "Delete",
            ),
            Some(Ask::DeleteRecording(path)) => {
                let what = crate::playback::title(&crate::playback::stem(path));
                (
                    format!("Delete the recording {what}? It cannot be brought back."),
                    "Delete",
                )
            }
            Some(Ask::DeleteAway(name)) => (
                format!(
                    "Delete the recording {} at the station? It cannot be brought back.",
                    crate::away::name_of(name)
                ),
                "Delete",
            ),
            Some(Ask::RemovePerson(name)) => (
                format!(
                    "Take the access to the station away from {}? The code does not work any more then.",
                    crate::words::raw(name)
                ),
                "Remove",
            ),
            Some(Ask::DeleteCardDesign(Shelf::Pictures, name)) => (
                format!("Delete the template {name}? It cannot be brought back."),
                "Delete",
            ),
            Some(Ask::DeleteCardDesign(Shelf::Cards, name)) => (
                format!("Delete the card design {name}? It cannot be brought back."),
                "Delete",
            ),
            Some(Ask::DeleteMacroSet) => (
                format!("Delete the set {} with all its macros?", self.macro_set_name()),
                "Delete",
            ),
            Some(Ask::ResetMacros) => (
                "Bring back the macros that came with the app? Your own sets stay, and sets with the names General, Contests and Morse code become as they were at the start.".into(),
                "Bring back",
            ),
            Some(Ask::RemoveCallsign(id)) => {
                let own = self.own_callsigns().into_iter().find(|o| o.id == *id);
                let call = own.map_or("this callsign".into(), |o| o.call().to_string());
                (
                    format!(
                        "Remove {call} from your callsigns? Contacts made with it stay in the logbook."
                    ),
                    "Remove",
                )
            }
            Some(Ask::RemoveRotator(at)) => {
                let all = self.rotators();
                let name = all
                    .get(*at)
                    .map_or("this rotator".into(), |r| r.name.clone());
                (
                    format!("Delete {name}? Its settings are gone then."),
                    "Delete",
                )
            }
            Some(Ask::DeleteBandLayout(name)) => (
                format!("Delete the band layout {}? It cannot be brought back.", crate::words::raw(name)),
                "Delete",
            ),
            Some(Ask::DeleteFolder(path)) => (self.folder_question(path), "Delete"),
            Some(Ask::SaveCards) => {
                let count = plural(self.waiting_cards().map_or(0, |w| w.len()), "card");
                (
                    format!("Save {count} as pictures?{}", self.which_cards()),
                    "Save",
                )
            }
            Some(Ask::PrintCards) => {
                let count = plural(self.waiting_cards().map_or(0, |w| w.len()), "card");
                (
                    format!(
                        "Make a PDF of {count} to print? Four fit on an A4 page.{}",
                        self.which_cards()
                    ),
                    "Make PDF",
                )
            }
            Some(Ask::MarkCards) => {
                let count = plural(self.waiting_cards().map_or(0, |w| w.len()), "card");
                (
                    format!("Note that {count} went out today?{}", self.which_cards()),
                    "Mark as sent",
                )
            }
            Some(Ask::ChangeMany(ids, name, value)) => {
                let (name, count) = (fields::label(name), plural(ids.len(), "contact"));
                let what = match value.is_empty() {
                    true => format!("Empty {name} in {count}?"),
                    false => format!("Set {name} to {value} in {count}?"),
                };
                (what, "Change")
            }
            Some(Ask::DeleteMany(ids)) => (
                format!("Delete {}?", plural(ids.len(), "contact")),
                "Delete",
            ),
            Some(Ask::RestoreHandheld(path)) => {
                let (time, label) = crate::handheld::backup_words(path);
                (
                    format!(
                        "Make the handheld as it was in the backup {time} {label}? What is in it now is saved first.",
                    ),
                    "Put back",
                )
            }
            Some(Ask::RemoveHandheld(id)) => {
                let radio = self.handhelds().iter().find(|o| o.id == *id);
                let words = crate::words::raw(radio.map_or(String::new(), |o| o.words()));
                (
                    format!("Delete {words}? Its backups stay."),
                    "Delete",
                )
            }
            Some(Ask::Restore(path)) => (
                format!(
                    "Make the logbook as it was in {}? Contacts that were added since then are deleted, on all your devices.",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                "Restore",
            ),
            Some(Ask::Online(question)) => self.online_question(question),
            Some(Ask::ShutDown) => (
                "Shut this computer down? It records nothing until it is switched on again.".into(),
                crate::at_station::SHUT_DOWN,
            ),
            Some(Ask::RemoveSatellites(numbers)) => (
                format!(
                    "Remove {} from your list? {}",
                    plural(numbers.len(), "satellite"),
                    crate::sat::sources::names(numbers)
                ),
                "Remove",
            ),
            Some(Ask::DeleteOrbitFile(path)) => (
                format!(
                    "Delete the file {}? It cannot be brought back.",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                "Delete",
            ),
            Some(Ask::LetIn(device, knock)) => (self.let_in_text(*device, knock), "Allow"),
            None => (String::new(), "Close"),
        }
    }

    pub fn answer_yes(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        let result = match self.question.take() {
            Some(Ask::DeleteContact(id)) => self.delete_contact(&id),
            Some(Ask::DeleteMemory(id)) => self.delete_memory(&id),
            Some(Ask::DeleteRecording(path)) => self.delete_recording(&path),
            Some(Ask::DeleteCardDesign(shelf, name)) => {
                self.with_shelf(shelf, |s| s.delete_design(&name))
            }
            Some(Ask::DeleteMacroSet) => self.delete_macro_set(),
            Some(Ask::ResetMacros) => self.reset_macros(),
            Some(Ask::DeleteAway(name)) => self.delete_away(&name),
            Some(Ask::RemovePerson(name)) => self.remove_person(&name),
            Some(Ask::DeleteRecordings(paths)) => self.delete_recordings(&paths),
            Some(Ask::ResetRecording) => self.reset_recording(),
            Some(Ask::RemoveCallsign(id)) => self.remove_callsign(&id),
            Some(Ask::RemoveRotator(at)) => self.remove_rotator(at),
            Some(Ask::DeleteBandLayout(name)) => self.delete_band_layout(&name),
            Some(Ask::DeleteFolder(path)) => self.delete_folder(&path),
            Some(Ask::SaveCards) => self.save_cards(cx),
            Some(Ask::PrintCards) => self.print_cards(cx),
            Some(Ask::MarkCards) => self.mark_cards(),
            Some(Ask::ChangeMany(ids, name, value)) => self.change_many(&ids, &name, &value),
            Some(Ask::DeleteMany(ids)) => self.delete_many(&ids),
            Some(Ask::Restore(path)) => self.restore_file(&path, Restore::Exactly),
            Some(Ask::Online(question)) => self.answer_online(question),
            Some(Ask::ShutDown) => self.shut_down(),
            Some(Ask::RestoreHandheld(path)) => self.restore_handheld(&path),
            Some(Ask::RemoveHandheld(id)) => self
                .remove_handheld(&id)
                .map(|()| "The radio is deleted. Its backups are still there".into()),
            Some(Ask::RemoveSatellites(numbers)) => self.remove_satellites(&numbers),
            Some(Ask::DeleteOrbitFile(path)) => self.remove_orbit_file(&path),
            Some(Ask::LetIn(_, knock)) => self.admit(knock.id, true),
            None => return,
        };
        self.tell(result);
    }

    pub fn delete_contact(&mut self, id: &str) -> Result<String, String> {
        let call = self
            .contact_by_id(id)
            .map(|c| c.call.clone())
            .ok_or(format!("There is no contact with the id \"{id}\""))?;
        change(&mut self.records.contacts, |s| s.delete(&[id.to_string()]))?;
        if self.changing.as_deref() == Some(id) {
            self.clear_form();
        }
        let place = self.contact;
        self.list_records();
        // The next one, not the newest.
        self.contact = place.min(self.contacts.len().saturating_sub(1));
        self.choose_shown();
        Ok(format!("The contact with {call} is deleted"))
    }

    /// Changes a contact in one step.
    pub fn alter(&mut self, id: &str, run: impl FnOnce(&mut Entry, &str)) {
        let Some(mut entry) = self.entry(id) else {
            return;
        };
        run(&mut entry, &today());
        if let Err(e) = self.save_entry(id, entry) {
            self.tell(Err(e));
        }
    }

    // Files

    /// Reads contacts from any file that another logbook writes. Those that are there already are left out.
    pub fn import(&mut self, file: &[u8]) -> Result<String, String> {
        self.import_with(file, Twice::LeaveOut)
    }

    pub fn import_file(&mut self, path: &Path) -> Result<String, String> {
        let file = self.read_file(path)?;
        self.import(&file)
    }

    pub fn read_file(&self, path: &Path) -> Result<Vec<u8>, String> {
        let wrong = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
        let data = std::fs::metadata(path).map_err(wrong)?;
        if !data.is_file() || data.len() > LARGEST {
            return Err(format!("{} is no file with contacts", path.display()));
        }
        std::fs::read(path).map_err(wrong)
    }

    /// All contacts, or only those with this own callsign.
    fn adif(&self, own: Option<&str>) -> Result<(String, usize), String> {
        let store = self.records.contacts.as_ref().map_err(|e| e.clone())?;
        let first = self.first_callsign();
        // Oldest first, as other programs write them.
        let entries: Vec<Entry> = self
            .contacts
            .iter()
            .rev()
            .filter(|c| own.is_none_or(|own| made_as(c, &first) == own))
            .filter_map(|c| {
                Some(Entry {
                    fields: store.get(&c.id)?.clone(),
                })
            })
            .collect();
        let created = format!("{} {}", today(), clock().replace(':', ""));
        let text = adif::export(&entries, env!("CARGO_PKG_VERSION"), &created);
        Ok((text, entries.len()))
    }

    pub fn export_file(&mut self, path: &Path, own: Option<&str>) -> Result<String, String> {
        let (text, count) = self.adif(own)?;
        perfect_sdr_logbook::write_safely(path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(format!(
            "{} saved in {}",
            plural(count, "contact"),
            path.display()
        ))
    }

    /// The name of an ADIF file.
    fn export_name(&self) -> String {
        let own = self.only_logged_as().map(|c| format!("{c} "));
        files::clean(&format!("Logbook {}{}", own.unwrap_or_default(), date())) + ".adi"
    }

    /// Writes all contacts, or those with this own callsign, into a new file in the documents folder.
    pub fn backup(&mut self, name: &str, own: Option<&str>) -> Result<(String, PathBuf), String> {
        let folder = files::folder(Folder::Documents)?;
        let time = clock()[..5].replace(':', "");
        let name = match own {
            Some(own) => files::clean(&format!("{name} {own}")),
            None => name.into(),
        };
        let path = files::free(&folder, &format!("{name} {} {time}", date()), "adi");
        Ok((self.export_file(&path, own)?, path))
    }

    pub fn save_backup(&mut self) {
        let result = self.whole_backup("Logbook backup").map(|done| done.0);
        self.tell(result);
    }

    /// Lets the person choose a file, which can take as long as they like.
    pub fn choose_file(&mut self, wish: FileWish, cx: &mut Context<Self>) {
        if wish == FileWish::OrbitText {
            let result = match crate::station::copied(cx) {
                Some(text) => self.add_orbit_text(&text),
                None => Err("Copy the orbital elements first".into()),
            };
            self.tell(result);
            return;
        }
        if wish == FileWish::Table && self.print_table(cx) {
            return;
        }
        #[cfg(target_os = "ios")]
        if let Err(e) = self.choose_on_ipad(wish) {
            self.say(e);
            cx.notify();
        }
        #[cfg(not(target_os = "ios"))]
        self.choose_on_desktop(wish, cx);
    }

    #[cfg(target_os = "ios")]
    fn choose_on_ipad(&mut self, wish: FileWish) -> Result<(), String> {
        use crate::ios::{Choice, choose};
        self.choosing = Some((wish, String::new()));
        match wish {
            FileWish::Import
            | FileWish::Restore
            | FileWish::RestoreExactly
            | FileWish::Recording
            | FileWish::CardPicture
            | FileWish::MapPicture
            | FileWish::Callbook
            | FileWish::HandheldImport
            | FileWish::OrbitFile
            | FileWish::Tqsl
            | FileWish::LoadRadioLayout
            | FileWish::Colors
            | FileWish::PictureToSend
            | FileWish::PictureSound
            | FileWish::TextToSend
            | FileWish::VoiceMessage
            | FileWish::LoadMacros
            | FileWish::RadioMacros
            | FileWish::Read(_)
            | FileWish::Calendar
            | FileWish::Template => choose(Choice::Open),
            FileWish::SyncFolder
            | FileWish::PictureFolder
            | FileWish::OrbitFolder
            | FileWish::TapeFolder(_) => choose(Choice::Folder),
            FileWish::SaveMacros => {
                let path = std::env::temp_dir().join(self.macros_file_name());
                self.save_macros_to(&path)?;
                self.choosing = Some((wish, "The macros are saved".into()));
                choose(Choice::Save(&path))
            }
            FileWish::SaveTemplate => {
                let path = std::env::temp_dir().join(self.template_file_name());
                self.write_template(&path)?;
                self.choosing = Some((wish, "The template is saved".into()));
                choose(Choice::Save(&path))
            }
            FileWish::OrbitText => Ok(()),
            FileWish::Alarms(AlarmFile::Save) => {
                let path = std::env::temp_dir().join("alarms.toml");
                self.save_alarms(&path)?;
                choose(Choice::Save(&path))
            }
            FileWish::Alarms(_) => choose(Choice::Open),
            FileWish::HandheldExport => {
                let path = std::env::temp_dir().join(self.handheld_export_name());
                self.export_handheld(&path)?;
                self.choosing = Some((wish, "The channels are saved".into()));
                choose(Choice::Save(&path))
            }
            FileWish::SaveRadioLayout => {
                let path = std::env::temp_dir().join(self.layout_file_name());
                let done = self.save_layout_file(&path)?;
                self.choosing = Some((wish, done));
                choose(Choice::Save(&path))
            }
            FileWish::Write(what) => {
                let path = std::env::temp_dir().join(self.saved_name(what));
                let done = self.write_saved(what, &path)?;
                self.choosing = Some((wish, done));
                choose(Choice::Save(&path))
            }
            FileWish::Export => {
                let path = std::env::temp_dir().join(self.export_name());
                self.export_file(&path, self.only_logged_as())?;
                self.choosing = Some((wish, "The logbook is saved".into()));
                choose(Choice::Save(&path))
            }
            FileWish::Spots(SpotFile::LoadFilters) => choose(Choice::Open),
            FileWish::Spots(file) => {
                let path = std::env::temp_dir().join(self.spot_file_name(file));
                self.write_spot_file(file, &path)?;
                self.choosing = Some((wish, "The file is saved".into()));
                choose(Choice::Save(&path))
            }
            FileWish::Table => {
                let path = self.write_table(&std::env::temp_dir())?;
                self.choosing = Some((wish, "The table is saved".into()));
                choose(Choice::Save(&path))
            }
            FileWish::SaveRadioMacros => {
                let path = std::env::temp_dir().join(Self::macro_file_name());
                self.export_macro_file(&path)?;
                self.choosing = Some((wish, "The macros are saved".into()));
                choose(Choice::Save(&path))
            }
        }
    }

    /// The person has chosen a file on an iPad, or closed that window.
    #[cfg(target_os = "ios")]
    pub fn chosen(&mut self, path: Option<PathBuf>) {
        let (Some((wish, done)), Some(path)) = (self.choosing.take(), path) else {
            return;
        };
        match wish {
            FileWish::Import
            | FileWish::Restore
            | FileWish::RestoreExactly
            | FileWish::RadioMacros
            | FileWish::Calendar => self.read_chosen(wish, &path),
            FileWish::HandheldImport => {
                let result = self.import_handheld(&path);
                self.tell(result);
            }
            FileWish::Read(what) => self.read_picked(what, &path),
            FileWish::Export
            | FileWish::Write(_)
            | FileWish::HandheldExport
            | FileWish::Table
            | FileWish::SaveMacros
            | FileWish::SaveTemplate
            | FileWish::SaveRadioMacros
            | FileWish::SaveRadioLayout => {
                self.tell(Ok(done));
            }
            FileWish::LoadMacros => {
                let result = self.load_macros_from(&path);
                self.tell(result);
            }
            FileWish::Template => self.load_template(&path),
            FileWish::PictureFolder => self.use_picture_folder(&path),
            FileWish::LoadRadioLayout => {
                let result = self.load_layout_file(&path);
                self.tell(result);
            }
            FileWish::Recording => self.play_chosen(&path),
            FileWish::CardPicture => self.use_picture(&path),
            FileWish::MapPicture => {
                let result = self.use_map_picture(&path);
                self.tell(result);
            }
            FileWish::PictureToSend => {
                let result = self.picture_to_send(&path);
                self.or_say(result);
            }
            FileWish::PictureSound => {
                let result = self.decode_sound_file(&path);
                self.or_say(result);
            }
            FileWish::TextToSend => {
                let result = self.use_text_file(&path);
                self.or_say(result);
            }
            FileWish::VoiceMessage => self.voice_chosen(&path),
            FileWish::SyncFolder => self.use_sync_folder(&path),
            FileWish::Colors => {
                let result = self.open_colors(&path);
                self.tell(result);
            }
            FileWish::Spots(SpotFile::LoadFilters) => {
                let result = self.read_spot_file(&path);
                self.tell(result);
            }
            FileWish::Spots(_) => _ = self.tell(Ok(done)),
            // The system has saved it already.
            FileWish::Alarms(AlarmFile::Save) => self.say("The alarms are saved"),
            FileWish::Alarms(file) => self.use_alarm_file(file, &path),
            FileWish::Callbook => {
                let result = self.use_callbook_file(&path);
                self.or_say(result);
            }
            FileWish::Tqsl => self.use_tqsl(&path),
            FileWish::OrbitFile => {
                let result = self.add_orbit_file(&path);
                self.tell(result);
            }
            FileWish::OrbitFolder => self.use_orbit_folder(&path),
            FileWish::OrbitText => {}
            FileWish::TapeFolder(way) => self.use_tape_folder(way, &path),
        }
    }

    /// A file with contacts was chosen.
    fn read_chosen(&mut self, wish: FileWish, path: &Path) {
        let result = match wish {
            FileWish::Colors => self.open_colors(path),
            FileWish::HandheldImport => self.import_handheld(path),
            FileWish::RestoreExactly => return self.ask(Ask::Restore(path.into())),
            FileWish::Restore => self.restore_file(path, Restore::Missing),
            FileWish::Calendar => self.import_calendar_file(path),
            FileWish::RadioMacros => self.import_macro_file(path),
            _ => {
                let result = self.open_import(path);
                return self.or_say(result);
            }
        };
        self.tell(result);
    }

    pub fn use_sync_folder(&mut self, path: &Path) {
        self.texts
            .insert("Sync folder", path.to_string_lossy().into_owned());
        self.unsaved = true;
    }

    #[cfg(not(target_os = "ios"))]
    fn choose_on_desktop(&mut self, wish: FileWish, cx: &mut Context<Self>) {
        let folder = files::folder(Folder::Documents).unwrap_or_default();
        match wish {
            FileWish::Read(what) => self.pick_file(what, cx),
            FileWish::Write(what) => self.save_file(what, cx),
            FileWish::Spots(file) => self.choose_spot_file(file, cx),
            FileWish::Alarms(file) => self.choose_alarm_file(file, cx),
            FileWish::SaveRadioLayout | FileWish::LoadRadioLayout => {
                self.choose_layout_file(matches!(wish, FileWish::SaveRadioLayout), folder, cx)
            }
            FileWish::Import
            | FileWish::Calendar
            | FileWish::Restore
            | FileWish::RestoreExactly
            | FileWish::Colors
            | FileWish::RadioMacros
            | FileWish::HandheldImport => {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(t(match wish {
                        FileWish::Import
                        | FileWish::Calendar
                        | FileWish::HandheldImport
                        | FileWish::RadioMacros => "Import",
                        FileWish::Colors => "Open",
                        _ => "Restore",
                    })),
                });
                cx.spawn(async move |this, cx| {
                    let chosen = paths.await;
                    let _ = this.update(cx, |this, cx| {
                        match chosen {
                            Ok(Ok(Some(paths))) => {
                                if let Some(path) = paths.first() {
                                    this.read_chosen(wish, path);
                                }
                            }
                            Ok(Err(e)) => this.say(format!("No window to choose a file: {e}")),
                            _ => return,
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            // Read above.
            FileWish::OrbitText => {}
            FileWish::Recording
            | FileWish::CardPicture
            | FileWish::MapPicture
            | FileWish::PictureToSend
            | FileWish::PictureSound
            | FileWish::OrbitFile
            | FileWish::Tqsl
            | FileWish::TextToSend
            | FileWish::VoiceMessage
            | FileWish::Template => {
                let plays = matches!(wish, FileWish::Recording);
                let prompt = match wish {
                    FileWish::Recording => "Play",
                    FileWish::TextToSend => "Use this text",
                    FileWish::Template => "Load",
                    FileWish::Tqsl => "Use this program",
                    FileWish::VoiceMessage => "Use this file",
                    FileWish::OrbitFile => "Add file",
                    FileWish::PictureSound => "Decode",
                    _ => "Use this picture",
                };
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(t(prompt)),
                });
                cx.spawn(async move |this, cx| {
                    let chosen = paths.await;
                    let _ = this.update(cx, |this, cx| {
                        match chosen {
                            Ok(Ok(Some(paths))) => match paths.first() {
                                Some(path) if plays => this.play_chosen(path),
                                Some(path) if wish == FileWish::Tqsl => this.use_tqsl(path),
                                Some(path) if wish == FileWish::OrbitFile => {
                                    let result = this.add_orbit_file(path);
                                    this.tell(result);
                                }
                                Some(path) if wish == FileWish::MapPicture => {
                                    let result = this.use_map_picture(path);
                                    this.tell(result);
                                }
                                Some(path) if wish == FileWish::PictureToSend => {
                                    let result = this.picture_to_send(path);
                                    this.or_say(result);
                                }
                                Some(path) if wish == FileWish::PictureSound => {
                                    let result = this.decode_sound_file(path);
                                    this.or_say(result);
                                }
                                Some(path) if wish == FileWish::VoiceMessage => {
                                    this.voice_chosen(path);
                                }
                                Some(path) if wish == FileWish::TextToSend => {
                                    let result = this.use_text_file(path);
                                    this.or_say(result);
                                }
                                Some(path) if wish == FileWish::Template => {
                                    this.load_template(path)
                                }
                                Some(path) => this.use_picture(path),
                                None => {}
                            },
                            Ok(Err(e)) => this.say(format!("No window to choose a file: {e}")),
                            _ => return,
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::Callbook => {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(t("Use this file")),
                });
                cx.spawn(async move |this, cx| {
                    let chosen = paths.await;
                    let _ = this.update(cx, |this, cx| {
                        let result = match chosen {
                            Ok(Ok(Some(paths))) => match paths.first() {
                                Some(path) => this.use_callbook_file(path),
                                None => Ok(()),
                            },
                            Ok(Err(e)) => Err(format!("No window to choose a file: {e}")),
                            _ => return,
                        };
                        this.or_say(result);
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::SyncFolder
            | FileWish::PictureFolder
            | FileWish::OrbitFolder
            | FileWish::TapeFolder(_) => {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(t("Use this folder")),
                });
                cx.spawn(async move |this, cx| {
                    let chosen = paths.await;
                    let _ = this.update(cx, |this, cx| {
                        match chosen {
                            Ok(Ok(Some(paths))) => match paths.first() {
                                Some(path) if let FileWish::TapeFolder(way) = wish => {
                                    this.use_tape_folder(way, path)
                                }
                                Some(path) if wish == FileWish::OrbitFolder => {
                                    this.use_orbit_folder(path)
                                }
                                Some(path) if wish == FileWish::SyncFolder => {
                                    this.use_sync_folder(path);
                                }
                                Some(path) => this.use_picture_folder(path),
                                None => {}
                            },
                            Ok(Err(e)) => this.say(format!(
                                "No window to choose a folder: {e}. Type its path instead"
                            )),
                            _ => return,
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::LoadMacros => {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(t("Load")),
                });
                cx.spawn(async move |this, cx| {
                    let chosen = paths.await;
                    let _ = this.update(cx, |this, cx| {
                        match chosen {
                            Ok(Ok(Some(paths))) => {
                                if let Some(path) = paths.first() {
                                    let result = this.load_macros_from(path);
                                    this.tell(result);
                                }
                            }
                            Ok(Err(e)) => this.say(format!("No window to choose a file: {e}")),
                            _ => return,
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::SaveMacros => {
                let _ = std::fs::create_dir_all(&folder);
                let path = cx.prompt_for_new_path(&folder, Some(&self.macros_file_name()));
                cx.spawn(async move |this, cx| {
                    let chosen = path.await;
                    let _ = this.update(cx, |this, cx| {
                        let result = match chosen {
                            Ok(Ok(Some(path))) => this.save_macros_to(&path),
                            // Without such a window it goes into the documents.
                            Ok(Err(_)) => this.save_macros_in_documents(),
                            _ => return,
                        };
                        this.tell(result);
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::SaveRadioMacros => {
                let _ = std::fs::create_dir_all(&folder);
                let path = cx.prompt_for_new_path(&folder, Some(&Self::macro_file_name()));
                cx.spawn(async move |this, cx| {
                    let chosen = path.await;
                    let _ = this.update(cx, |this, cx| {
                        let result = match chosen {
                            Ok(Ok(Some(path))) => this.export_macro_file(&path),
                            // Without such a window the file goes where the backups are.
                            Ok(Err(_)) => this.export_macros_to_documents(),
                            _ => return,
                        };
                        this.tell(result);
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::HandheldExport => {
                let _ = std::fs::create_dir_all(&folder);
                let path = cx.prompt_for_new_path(&folder, Some(&self.handheld_export_name()));
                cx.spawn(async move |this, cx| {
                    let chosen = path.await;
                    let _ = this.update(cx, |this, cx| {
                        let result = match chosen {
                            Ok(Ok(Some(path))) => this.export_handheld(&path),
                            // Without such a window the file goes where the backups are.
                            Ok(Err(_)) => this.export_handheld_beside(),
                            _ => return,
                        };
                        this.tell(result);
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::SaveTemplate => {
                let _ = std::fs::create_dir_all(&folder);
                let name = self.template_file_name();
                let path = cx.prompt_for_new_path(&folder, Some(&name));
                let usual = folder.join(name);
                cx.spawn(async move |this, cx| {
                    let chosen = path.await;
                    let _ = this.update(cx, |this, cx| {
                        let path = match chosen {
                            Ok(Ok(Some(path))) => path,
                            // Without such a window it goes into the documents.
                            Ok(Err(_)) => usual,
                            _ => return,
                        };
                        let done = this.write_template(&path);
                        this.tell(done.map(|()| format!("The file is {}", path.display())));
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::Table => {
                let _ = std::fs::create_dir_all(&folder);
                let Some(name) = self.table_name() else {
                    return;
                };
                let path = cx.prompt_for_new_path(&folder, Some(&name));
                cx.spawn(async move |this, cx| {
                    let chosen = path.await;
                    let _ = this.update(cx, |this, cx| {
                        let result = match chosen {
                            Ok(Ok(Some(path))) => this.save_table(&path),
                            // Without such a window it goes into the folder of the app.
                            Ok(Err(_)) => {
                                let path = this.write_table(&folder);
                                path.map(|p| format!("Saved in {}", p.display()))
                            }
                            _ => return,
                        };
                        this.tell(result);
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::Export => {
                // The window of the desktop starts in a folder that exists.
                let _ = std::fs::create_dir_all(&folder);
                let name = self.export_name();
                let own = self.only_logged_as();
                let path = cx.prompt_for_new_path(&folder, Some(&name));
                cx.spawn(async move |this, cx| {
                    let chosen = path.await;
                    let _ = this.update(cx, |this, cx| {
                        let result = match chosen {
                            Ok(Ok(Some(path))) => this.export_file(&path, own),
                            // Without such a window the file goes where the backups are.
                            Ok(Err(_)) => this.backup("Logbook", own).map(|done| done.0),
                            _ => return,
                        };
                        this.tell(result);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    // Cards

    /// The folder for the pictures of cards, if there can be cards.
    fn card_job(&self) -> Result<PathBuf, String> {
        if self.text("Callsign").trim().is_empty() {
            return Err("Enter your callsign first".into());
        }
        files::folder(Folder::Pictures)
    }

    fn with_facts(&self, contacts: Vec<Contact>) -> Vec<(Contact, Arc<Design>, Facts)> {
        let facts = |c: Contact| {
            let (design, facts) = (self.design_of(&c), self.card_facts(&c));
            (c, design, facts)
        };
        contacts.into_iter().map(facts).collect()
    }

    /// Gives this contact a card design of its own, or with an empty name the one of all others.
    pub fn choose_card_of(&mut self, id: &str, name: &str) {
        self.alter(id, |c, _| c.set(CARD_DESIGN, name));
    }

    /// A card design has another name. The contacts that have it as their own go on with it.
    pub fn rename_card_of_contacts(&mut self, old: &str, new: &str) -> Result<(), String> {
        let with = self.contacts.iter().filter(|c| c.design == old);
        let changed: Vec<_> = with
            .filter_map(|c| {
                let mut entry = self.entry(&c.id)?;
                entry.set(CARD_DESIGN, new);
                Some((c.id.clone(), entry.fields))
            })
            .collect();
        if changed.is_empty() {
            return Ok(());
        }
        change(&mut self.records.contacts, |s| s.put(changed))?;
        self.list_records();
        Ok(())
    }

    pub fn save_card(&mut self, id: &str) -> Result<PathBuf, String> {
        let folder = self.card_job()?;
        let contact = self.contact_by_id(id).ok_or("There is no such contact")?;
        write_card(
            &folder,
            &self.design_of(contact),
            &self.card_facts(contact),
            contact,
        )
    }

    pub fn save_selected_card(&mut self) {
        if self.text("Callsign").trim().is_empty() {
            self.open_settings("Station");
            self.edit("Callsign");
        }
        let Some(id) = self.contacts.get(self.contact).map(|c| c.id.clone()) else {
            return self.say("There is no contact yet");
        };
        let result = self.save_card(&id);
        self.tell(result.map(|path| format!("Saved: {}", path.display())));
    }

    /// The contacts that are chosen in the logbook, or else those in the list whose card is still to be made.
    fn chosen_cards(&self) -> (Vec<&Contact>, bool) {
        let shown = self.contacts_shown().into_iter().map(|i| &self.contacts[i]);
        let mut shown: Vec<&Contact> = shown.collect();
        if !self.log.chosen.is_empty() {
            // Whatever is out of sight is not touched.
            shown.retain(|c| self.log.chosen.contains(&c.id));
            return (shown, true);
        }
        shown.retain(|c| c.card == Card::Make.label());
        (shown, false)
    }

    /// How many cards the buttons for several are about, and whether these are chosen.
    pub fn cards_at_once(&self) -> (usize, bool) {
        let (cards, chosen) = self.chosen_cards();
        (cards.len(), chosen)
    }

    fn which_cards(&self) -> &'static str {
        match self.chosen_cards().1 {
            true => "",
            false => " Only contacts in the list that need one.",
        }
    }

    pub fn waiting_cards(&self) -> Result<Vec<Contact>, String> {
        let (cards, chosen) = self.chosen_cards();
        let waiting: Vec<Contact> = cards.into_iter().cloned().collect();
        match waiting.len() {
            0 if chosen => Err("The chosen contacts are not in the list".into()),
            0 => Err("No contact in the list needs a card".into()),
            n if n > MOST_CARDS => Err(format!(
                "{n} cards are too many at once. Search for fewer contacts first, at most {MOST_CARDS}"
            )),
            _ => Ok(waiting),
        }
    }

    pub fn ask_save_cards(&mut self) {
        self.ask_cards(Ask::SaveCards);
    }

    pub fn ask_print_cards(&mut self) {
        self.ask_cards(Ask::PrintCards);
    }

    pub fn ask_mark_cards(&mut self) {
        match self.waiting_cards() {
            Ok(_) => self.ask(Ask::MarkCards),
            Err(e) => _ = self.tell(Err(e)),
        }
    }

    /// Notes that the cards are sent.
    pub fn mark_cards(&mut self) -> Result<String, String> {
        let today = today();
        let mut changed = Vec::new();
        for contact in self.waiting_cards()? {
            if let Some(mut entry) = self.entry(&contact.id) {
                entry.set_card_sent(true, &today);
                changed.push((contact.id, entry.fields));
            }
        }
        let count = plural(changed.len(), "card");
        change(&mut self.records.contacts, |s| s.put(changed))?;
        self.choose_no_contacts();
        self.list_records();
        Ok(format!("{count} marked as sent"))
    }

    fn ask_cards(&mut self, ask: Ask) {
        if let Err(e) = self.card_job() {
            self.open_settings("Station");
            self.edit("Callsign");
            self.tell(Err(e));
        } else if let Err(e) = self.waiting_cards() {
            self.tell(Err(e));
        } else {
            self.ask(ask);
        }
    }

    /// Draws all waiting cards beside the window, which goes on.
    pub fn save_cards(&mut self, cx: &mut Context<Self>) -> Result<String, String> {
        let folder = self.card_job()?;
        let contacts = self.with_facts(self.waiting_cards()?);
        let what = format!("{} in {}", plural(contacts.len(), "card"), folder.display());
        let done = format!("Saved {what}");
        let work = cx.background_executor().spawn(async move {
            contacts.iter().try_for_each(|(c, design, facts)| {
                write_card(&folder, design, facts, c).map(|_| ())
            })
        });
        cx.spawn(async move |this, cx| {
            let result = work.await.map(|()| done);
            let _ = this.update(cx, |this, cx| {
                this.tell(result);
                cx.notify();
            });
        })
        .detach();
        Ok(format!("Saving {what}"))
    }

    /// Draws all waiting cards into one PDF file and opens it with the program for that, which can print.
    pub fn print_cards(&mut self, cx: &mut Context<Self>) -> Result<String, String> {
        let contacts = self.waiting_cards()?;
        self.print_these(contacts, cx)
    }

    /// The same with the card of the chosen contact.
    pub fn print_selected_card(&mut self, cx: &mut Context<Self>) {
        let contact = self.contacts.get(self.contact).cloned();
        let result = match contact {
            Some(contact) => self.print_these(vec![contact], cx),
            None => Err("There is no contact yet".into()),
        };
        self.tell(result);
    }

    fn print_these(
        &mut self,
        contacts: Vec<Contact>,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        self.card_job()?;
        // In the order in which a bureau wants them.
        let entries: Vec<Entry> = contacts
            .iter()
            .map(|c| self.entry(&c.id).unwrap_or_default())
            .collect();
        let order = label::sort(&entries, 1).into_iter();
        let order = order.flat_map(|l| l.contacts);
        let contacts = order.map(|i| contacts[i].clone()).collect();
        let contacts = self.with_facts(contacts);
        let name = format!("QSL cards {} {}", date(), clock_at(now()).replace(':', ""));
        let path = files::folder(Folder::Documents)?.join(format!("{name}.pdf"));
        let what = format!("{} in {}", plural(contacts.len(), "card"), path.display());
        let file = path.clone();
        let work = cx.background_executor().spawn(async move {
            let cards = contacts
                .iter()
                .map(|(_, design, facts)| design.png(facts))
                .collect::<Result<Vec<_>, _>>()?;
            perfect_sdr_logbook::write_safely(&file, &print::pdf(&cards)?)
                .map_err(|e| format!("Cannot write {}: {e}", file.display()))
        });
        let done = format!("Saved {what}");
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                let result = result.and_then(|()| this.print_file(&path, cx));
                this.tell(result.map(|printed| done + printed));
                cx.notify();
            });
        })
        .detach();
        Ok(format!("Drawing {what}"))
    }

    // Memories

    pub fn add_memory(
        &mut self,
        name: Option<&str>,
        frequency: f64,
        mode: Mode,
        group: &str,
    ) -> Result<Memory, String> {
        let name = name.map(str::trim).filter(|n| !n.is_empty());
        let name = name.map_or_else(
            || {
                let taken = |n: &String| self.memories.iter().any(|m| m.name == *n);
                let mut names = (1..).map(|i| format!("Saved {i}"));
                names.find(|n| !taken(n)).unwrap_or_default()
            },
            String::from,
        );
        let memory = Memory {
            id: new_id(),
            name,
            frequency,
            mode,
            group: group.into(),
            more: More::default(),
        };
        // Behind all others, whatever device they were saved on.
        self.keep_memory(&memory, (now() * 1000.0) as u64)?;
        self.memory = Some(memory.id.clone());
        self.texts.insert("Memory name", memory.name.clone());
        Ok(memory)
    }

    /// Saves changes to a memory that is there already.
    pub fn change_memory(&mut self, memory: &Memory) -> Result<(), String> {
        let store = self.records.memories.as_ref().map_err(|e| e.clone())?;
        let old = store.get(&memory.id).ok_or("There is no such memory")?;
        let order = old.get("ORDER").and_then(|o| o.parse().ok());
        self.keep_memory(memory, order.unwrap_or(u64::MAX))
    }

    fn keep_memory(&mut self, memory: &Memory, order: u64) -> Result<(), String> {
        if memory.name.trim().is_empty() {
            return Err("The memory needs a name".into());
        }
        let mut memory = memory.clone();
        memory.group = crate::favorites::clean_path(&memory.group);
        if memory.group.is_empty() || GROUPS[0] == memory.group {
            memory.group = "Other".into();
        }
        if crate::favorites::in_folder(&memory.group, crate::favorites::USEFUL) {
            return Err("This folder comes with the app. Choose another one".into());
        }
        // A newer version of the app may have written more than this one knows.
        let known = memory.records(order).into_iter().map(|(id, new)| {
            let mut fields = self.records.memory_fields(&id).unwrap_or_default();
            fields.extend(new);
            (id, fields)
        });
        let known = known.collect();
        self.records.put_memories(known)?;
        self.list_records();
        Ok(())
    }

    /// The memory that was selected last, if it is still there.
    pub fn selected_memory(&self) -> Option<&Memory> {
        let id = self.memory.as_ref()?;
        self.memories.iter().find(|m| m.id == *id)
    }

    pub fn rename_memory(&mut self) {
        if let Some(mut memory) = self.selected_memory().cloned() {
            memory.name = self.text("Memory name").trim().to_string();
            let result = self.change_memory(&memory);
            self.tell(result.map(|()| format!("Renamed to {}", memory.name)));
        }
    }

    pub fn delete_memory(&mut self, id: &str) -> Result<String, String> {
        let name = self
            .memories
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.name.clone())
            .ok_or(format!("There is no memory with the id \"{id}\""))?;
        let more = format!("{BESIDE}{id}");
        let gone = [id.to_string(), more];
        let gone: Vec<String> = gone
            .into_iter()
            .filter(|id| self.records.memory_fields(id).is_some())
            .collect();
        self.records.delete_memories(&gone)?;
        self.list_records();
        Ok(format!("{name} is deleted"))
    }
}

fn write_card(
    folder: &Path,
    design: &Design,
    facts: &Facts,
    c: &Contact,
) -> Result<PathBuf, String> {
    let file = design.png(facts)?;
    // A card that is made again replaces the older picture of the same contact.
    let name = format!("QSL {} {} {}", c.call, c.date, c.time.replace(':', ""));
    let path = folder.join(format!("{}.png", files::clean(name.trim())));
    perfect_sdr_logbook::write_safely(&path, &file)
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memories_come_back_as_they_were() {
        for (id, fields) in first_memories() {
            let (order, memory) = Memory::read(&id, &fields).unwrap();
            assert_eq!(memory.fields(order), fields);
            assert!(GROUPS.contains(&memory.group.as_str()));
        }
        let broken = Fields::from([("FREQUENCY_HZ".into(), "NaN".into())]);
        assert!(Memory::read("x", &broken).is_none());
    }
}
