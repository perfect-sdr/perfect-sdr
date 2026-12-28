// SPDX-License-Identifier: MPL-2.0

//! The handheld radios somebody owns: what each one is called and where it is, what is in its memory, its backups and
//! its battery.
//!
//! They are records in the store of the memories, so that they are on all devices with sync. What is typed about a radio
//! is one record, and its memory another one, because that is longer and changes less often.
//!
//! A radio of this kind says nothing about its battery over the cable. So the person notes it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyElement, ImageSource, ObjectFit, RenderImage, div, img, px, rgb};
use perfect_sdr_logbook::{Fields, new_id};

use super::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// In front of the ids of the records.
const RECORD: &str = "handheld ";
const MEMORY: &str = "memory of handheld ";

pub const CODE: &str = "Code of the handheld";
pub const MODEL: &str = "Model of the handheld";
pub const SERIAL: &str = "Serial number of the handheld";
pub const PLACE: &str = "Place of the handheld";
pub const NOTE: &str = "Note about the handheld";
pub const BATTERY: &str = "Battery of the handheld";
/// What is typed about a radio, with the names in its record.
pub const TYPED: [(&str, &str); 7] = [
    (CODE, "CODE"),
    (LABEL, "NAME"),
    (MODEL, "MODEL"),
    (SERIAL, "SERIAL"),
    (PLACE, "PLACE"),
    (NOTE, "NOTE"),
    (BATTERY, "BATTERY"),
];

pub const KIND: &str = "Kind of handheld";
pub const KINDS: &[&str] = &["Baofeng UV-5R", "Another radio"];
pub const LEVEL: &str = "Battery level";
pub const LEVELS: &[&str] = &["Not noted", "Full", "Half", "Low", "Empty"];
const CHOICES: [(&str, &str); 2] = [(KIND, "KIND"), (LEVEL, "LEVEL")];

/// Longest code, because it is on the buttons and in the names of the files.
const CODE_LENGTH: usize = 8;
const DAY: f64 = 86_400.0;

/// One radio of the person.
#[derive(Clone, PartialEq, Debug)]
pub struct Owned {
    pub id: String,
    fields: Fields,
    pub memory: Option<Image>,
    /// When the memory was read.
    pub read: Option<f64>,
}

fn time_in(fields: &Fields, name: &str) -> Option<f64> {
    fields.get(name)?.parse().ok().filter(|t: &f64| *t > 0.0)
}

impl Owned {
    fn field(&self, name: &str) -> &str {
        self.fields.get(name).map_or("", String::as_str)
    }

    /// `001`
    pub fn code(&self) -> &str {
        self.field("CODE")
    }

    /// Its name, or what it is.
    pub fn name(&self) -> &str {
        match self.field("NAME") {
            "" => self.model(),
            name => name,
        }
    }

    pub fn is_named(&self) -> bool {
        !self.field("NAME").is_empty()
    }

    pub fn kind(&self) -> &'static str {
        let known = KINDS.iter().find(|k| **k == self.field("KIND"));
        known.copied().unwrap_or(KINDS[0])
    }

    /// Whether its memory can be read here.
    pub fn is_known(&self) -> bool {
        self.kind() == KINDS[0]
    }

    pub fn model(&self) -> &str {
        match self.field("MODEL") {
            "" => self.kind(),
            model => model,
        }
    }

    pub fn place(&self) -> &str {
        self.field("PLACE")
    }

    pub fn level(&self) -> &'static str {
        let known = LEVELS.iter().find(|l| **l == self.field("LEVEL"));
        known.copied().unwrap_or(LEVELS[0])
    }

    /// `#001 Red one`, for sentences.
    pub fn words(&self) -> String {
        format!("#{} {}", self.code(), self.name())
    }

    /// How its backups are called.
    pub fn label(&self) -> String {
        let name = match self.is_named() {
            true => self.name(),
            false => "UV-5R",
        };
        format!("{} {name}", self.code())
    }

    /// Whether a backup with this label is of this radio. The first ones had only its name.
    fn owns(&self, label: &str) -> bool {
        let rest = label.strip_prefix(self.code());
        rest.is_some_and(|r| r.is_empty() || r.starts_with(' '))
            || self.is_named() && label == self.name()
    }

    /// What was noted about the battery, and how long ago.
    pub fn battery_words(&self, now: f64) -> String {
        let days = |time: f64| days_between(time, now);
        if let Some(time) = time_in(&self.fields, "CHARGED")
            && self.level() == "Full"
        {
            return match days(time) {
                0 => "Charged today".into(),
                1 => "Charged yesterday".into(),
                n => format!("Charged {n} days ago"),
            };
        }
        match time_in(&self.fields, "LEVEL_AT").map(days) {
            _ if self.level() == LEVELS[0] => LEVELS[0].into(),
            None => self.level().into(),
            Some(0) => format!("{}, noted today", self.level()),
            Some(1) => format!("{}, noted yesterday", self.level()),
            Some(n) => format!("{}, noted {n} days ago", self.level()),
        }
    }

    /// The satellites that have channels in it.
    pub fn satellites(&self) -> Vec<&'static str> {
        self.memory.as_ref().map_or(Vec::new(), satellites_in)
    }

    /// What is in it, in a few words.
    pub fn content(&self) -> String {
        let Some(memory) = &self.memory else {
            return match self.is_known() {
                true => "Not read yet".into(),
                false => String::new(),
            };
        };
        let count = match memory.channels().count() {
            1 => "1 channel".to_string(),
            n => format!("{n} channels"),
        };
        match self.satellites() {
            all if all.is_empty() => count,
            all => format!("{count}, {}", raw(all.join(", "))),
        }
    }

    pub fn read_words(&self, now: f64) -> String {
        match self.read.map(|t| (t, days_between(t, now))) {
            None => "Never".into(),
            Some((t, 0)) => format!("Today, {} UTC", &clock_at(t)[..5]),
            Some((_, 1)) => "Yesterday".into(),
            Some((t, _)) => date_at(t),
        }
    }
}

/// Midnights between two moments.
fn days_between(then: f64, now: f64) -> i64 {
    ((now / DAY).floor() - (then / DAY).floor()).max(0.0) as i64
}

/// The satellites that have channels in a memory.
pub fn satellites_in(memory: &Image) -> Vec<&'static str> {
    let names: Vec<String> = memory.channels().map(|c| c.1.name).collect();
    let is_there = |s: &&'static str| {
        let short = short(s);
        names.iter().any(|n| is_of(n, &short))
    };
    satellites().into_iter().filter(is_there).collect()
}

/// `7` as `007`, and nothing that a file cannot be called.
fn clean_code(text: &str) -> String {
    let good = |c: &char| c.is_ascii_alphanumeric() || *c == '-';
    let code: String = text.chars().filter(good).take(CODE_LENGTH).collect();
    match code.parse::<u32>() {
        Ok(number) => format!("{number:03}"),
        Err(_) => code.to_uppercase(),
    }
}

/// What the details of the chosen radio show.
#[derive(Default)]
pub struct Shown {
    id: String,
    texts: Vec<String>,
}

/// The parts of a radio on its page.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Part {
    #[default]
    Channels,
    Satellites,
    Settings,
    Backups,
    Details,
}

impl Part {
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Channels, "Channels"),
        (Self::Satellites, "Satellites"),
        (Self::Settings, "Settings"),
        (Self::Backups, "Backups"),
        (Self::Details, "Details"),
    ];
}

impl Station {
    /// Reads the radios from the records again.
    pub fn list_handhelds(&mut self) {
        let memories: HashMap<String, (Image, Option<f64>)> = self
            .records
            .memory_records()
            .filter_map(|(id, f)| {
                let image = Image::from_text(f.get("IMAGE")?).ok()?;
                Some((id.strip_prefix(MEMORY)?.into(), (image, time_in(f, "READ"))))
            })
            .collect();
        let owned = self.records.memory_records().filter_map(|(id, f)| {
            let id = id.strip_prefix(RECORD)?.to_string();
            let (memory, read) = match memories.get(&id) {
                Some((image, read)) => (Some(image.clone()), *read),
                None => (None, None),
            };
            Some(Owned {
                id,
                fields: f.clone(),
                memory,
                read,
            })
        });
        let mut owned: Vec<Owned> = owned.collect();
        owned.sort_by(|a, b| {
            (a.code().len(), a.code(), &a.id).cmp(&(b.code().len(), b.code(), &b.id))
        });
        self.handheld.owned = owned;
        let chosen = self
            .chosen_handheld()
            .map(|o| (o.id.clone(), o.memory.clone()));
        match chosen {
            // Another device may have read it. Changes that are not written yet are not lost for that.
            Some((_, memory)) => {
                if !self.handheld.is_changed() && !self.handheld.is_visiting {
                    self.handheld.base = memory.clone();
                    self.handheld.wanted = memory;
                    self.handheld.timetable = None;
                }
            }
            None => {
                let first = self.handheld.owned.first().map(|o| o.id.clone());
                self.take_handheld(first);
            }
        }
    }

    pub fn handhelds(&self) -> &[Owned] {
        &self.handheld.owned
    }

    pub fn chosen_handheld(&self) -> Option<&Owned> {
        let chosen = self.handheld.radio.as_ref()?;
        self.handheld.owned.iter().find(|o| o.id == *chosen)
    }

    /// Whether this one has changes that are not written yet.
    pub fn has_waiting_changes(&self, id: &str) -> bool {
        match self.handheld.radio.as_deref() == Some(id) {
            true => self.handheld.is_changed(),
            false => self.handheld.waiting.contains_key(id),
        }
    }

    /// Shows the memory of this radio, and puts aside what is not written yet of the one before.
    fn take_handheld(&mut self, id: Option<String>) {
        let done = self.save_handheld_details();
        self.or_say(done);
        let state = &mut self.handheld;
        if let (Some(old), Some(base), Some(wanted)) =
            (state.radio.take(), state.base.take(), state.wanted.take())
            && base != wanted
        {
            state.waiting.insert(old, (base, wanted));
        }
        state.radio = id;
        state.is_visiting = false;
        state.problem = None;
        state.sure = None;
        state.timetable = None;
        let waiting = state.radio.as_ref().and_then(|id| state.waiting.remove(id));
        let memory = self.chosen_handheld().and_then(|o| o.memory.clone());
        (self.handheld.base, self.handheld.wanted) = match waiting {
            Some((base, wanted)) => (Some(base), Some(wanted)),
            None => (memory.clone(), memory),
        };
        self.leave_channel();
        self.show_handheld_details();
    }

    pub fn choose_handheld(&mut self, id: &str) -> Result<(), String> {
        if self.handheld.radio.as_deref() == Some(id) && !self.handheld.is_visiting {
            return Ok(());
        }
        if self.handheld.is_busy() {
            return Err("The handheld is busy".into());
        }
        self.take_handheld(Some(id.into()));
        Ok(())
    }

    /// A radio by its code or name, for other programs.
    pub fn find_handheld(&self, wanted: &str) -> Result<String, String> {
        let wanted = wanted.trim().trim_start_matches('#').to_string();
        let code = clean_code(&wanted);
        let all = || self.handheld.owned.iter();
        let found = all()
            .find(|o| o.code() == code)
            .or_else(|| all().find(|o| o.is_named() && o.name().eq_ignore_ascii_case(&wanted)));
        found.map(|o| o.id.clone()).ok_or_else(|| {
            let known: Vec<String> = all().map(Owned::words).collect();
            format!(
                "There is no radio \"{wanted}\". There are: {}",
                known.join(", ")
            )
        })
    }

    /// Puts a new radio into the list and chooses it.
    pub fn add_handheld(&mut self) -> Result<(), String> {
        if self.handheld.is_busy() {
            return Err("The handheld is busy".into());
        }
        let numbers = self
            .handheld
            .owned
            .iter()
            .filter_map(|o| o.code().parse::<u32>().ok());
        let next = numbers.max().unwrap_or(0) + 1;
        let id = new_id();
        let fields = [("CODE", format!("{next:03}")), ("KIND", KINDS[0].into())];
        let fields = fields.map(|(n, v)| (n.to_string(), v)).into();
        self.records
            .put_memories(vec![(format!("{RECORD}{id}"), fields)])?;
        self.list_handhelds();
        self.take_handheld(Some(id));
        Ok(())
    }

    /// Adds one and opens its details.
    pub fn add_handheld_here(&mut self) {
        let done = self.add_handheld();
        if done.is_ok() {
            self.handheld.part = Part::Details;
            self.open_handheld_page();
        }
        self.or_say(done);
    }

    /// Takes a radio out of the list. Its backups stay.
    pub fn remove_handheld(&mut self, id: &str) -> Result<(), String> {
        if self.handheld.is_busy() {
            return Err("The handheld is busy".into());
        }
        let gone = [format!("{RECORD}{id}"), format!("{MEMORY}{id}")];
        self.records.delete_memories(&gone)?;
        if self.handheld.radio.as_deref() == Some(id) {
            self.handheld.shown = Shown::default();
            self.handheld.wanted = None;
            self.handheld.base = None;
        }
        self.handheld.waiting.remove(id);
        self.list_handhelds();
        Ok(())
    }

    fn change_handheld(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Fields),
    ) -> Result<(), String> {
        let id = format!("{RECORD}{id}");
        let fields = self.records.memory_fields(&id);
        let mut fields = fields.ok_or("This radio is not in the list any more")?;
        change(&mut fields);
        self.records.put_memories(vec![(id, fields)])?;
        self.list_handhelds();
        Ok(())
    }

    /// Notes that the battery of the chosen radio is full.
    pub fn handheld_charged(&mut self) -> Result<(), String> {
        self.save_handheld_details()?;
        let id = self.handheld.radio.clone().ok_or("Add a radio first")?;
        self.change_handheld(&id, |f| {
            let time = format!("{:.0}", now());
            f.insert("LEVEL".into(), "Full".into());
            f.insert("LEVEL_AT".into(), time.clone());
            f.insert("CHARGED".into(), time);
        })?;
        self.show_handheld_details();
        Ok(())
    }

    // What is typed

    fn typed_details(&self) -> Vec<String> {
        let texts = TYPED.iter().map(|t| self.text(t.0).trim().to_string());
        texts
            .chain(CHOICES.iter().map(|c| self.option(c.0).into()))
            .collect()
    }

    /// Fills the form with what is known about the chosen radio.
    fn show_handheld_details(&mut self) {
        let radio = self.chosen_handheld().cloned();
        for (name, field) in TYPED {
            let text = radio.as_ref().map_or("", |o| o.field(field));
            self.texts.insert(name, text.into());
        }
        let (kind, level) = radio
            .as_ref()
            .map_or((KINDS[0], LEVELS[0]), |o| (o.kind(), o.level()));
        self.options.insert(KIND, kind);
        self.options.insert(LEVEL, level);
        self.handheld.shown = Shown {
            id: radio.map(|o| o.id).unwrap_or_default(),
            texts: self.typed_details(),
        };
    }

    /// Keeps what was changed in the form.
    pub fn save_handheld_details(&mut self) -> Result<(), String> {
        let typed = self.typed_details();
        let shown = std::mem::take(&mut self.handheld.shown);
        if shown.id.is_empty() || shown.texts == typed {
            self.handheld.shown = shown;
            return Ok(());
        }
        // Another device may have taken it out of the list.
        if !self.handheld.owned.iter().any(|o| o.id == shown.id) {
            return Ok(());
        }
        let names = TYPED.iter().chain(&CHOICES).map(|n| n.1);
        let new: Vec<_> = names
            .zip(shown.texts.iter().zip(&typed))
            .filter(|(_, (old, new))| old != new)
            .map(|(name, (_, new))| (name, new.clone()))
            .collect();
        let own = |o: &&Owned| o.id != shown.id;
        let taken: Vec<String> = self
            .handheld
            .owned
            .iter()
            .filter(own)
            .map(|o| o.code().into())
            .collect();
        let before = self.handheld.owned.iter().find(|o| o.id == shown.id);
        let before = before.cloned();
        let mut problem = None;
        let done = self.change_handheld(&shown.id, |fields| {
            for (name, value) in new {
                let value = match name {
                    "CODE" => {
                        let code = clean_code(&value);
                        if code.is_empty() || taken.contains(&code) {
                            problem = Some(match code.is_empty() {
                                true => "Every radio needs a code".to_string(),
                                false => format!("Another radio has the code #{code}"),
                            });
                            continue;
                        }
                        code
                    }
                    _ => value,
                };
                if name == "LEVEL" {
                    fields.insert("LEVEL_AT".into(), format!("{:.0}", now()));
                    fields.remove("CHARGED");
                }
                fields.insert(name.into(), value);
            }
        });
        if let Some(before) = before {
            self.rename_backups(&before);
        }
        // Also if a code was refused, so that the old one is there again.
        self.show_handheld_details();
        done.and(problem.map_or(Ok(()), Err))
    }

    /// Whether something about the radio is being typed.
    pub fn types_handheld(&self) -> bool {
        self.editing.is_some_and(|f| TYPED.iter().any(|t| t.0 == f))
    }

    /// Keeps what was typed and follows what other devices change. Runs all the time.
    pub(super) fn follow_handheld_details(&mut self) {
        if self.types_handheld() {
            return;
        }
        let done = self.save_handheld_details();
        self.or_say(done);
        let known = self.chosen_handheld().map(|o| {
            let texts = TYPED.iter().map(|t| o.field(t.1).to_string());
            let choices = [o.kind().to_string(), o.level().to_string()];
            texts.chain(choices).collect::<Vec<_>>()
        });
        if known.is_some_and(|k| k != self.handheld.shown.texts) {
            self.show_handheld_details();
        }
    }

    // Its memory

    /// Keeps what was read from a radio.
    pub(super) fn keep_handheld_memory(&mut self, id: &str, image: &Image) -> Result<(), String> {
        let fields = [
            ("IMAGE", image.to_text()),
            ("READ", format!("{:.0}", now())),
        ];
        let fields = fields.map(|(n, v)| (n.to_string(), v)).into();
        self.records
            .put_memories(vec![(format!("{MEMORY}{id}"), fields)])?;
        self.list_handhelds();
        Ok(())
    }

    /// The first version knew only one radio, and kept its memory in a file.
    pub fn take_over_handhelds(&mut self) {
        if std::mem::replace(&mut self.handheld.asked, true) {
            return;
        }
        let Some(path) = kept().filter(|_| self.handheld.owned.is_empty()) else {
            return;
        };
        let file = std::fs::read(&path).ok();
        let Some(image) = file.and_then(|f| Image::from_file(&f).ok()) else {
            return;
        };
        let name = self.config.set.get(LABEL).cloned().unwrap_or_default();
        let done = self.add_handheld().and_then(|()| {
            let id = self.handheld.radio.clone().unwrap_or_default();
            self.change_handheld(&id, |f| _ = f.insert("NAME".into(), name))?;
            self.show_handheld_details();
            self.keep_handheld_memory(&id, &image)
        });
        if done.is_ok() {
            // It is in the records now.
            let _ = std::fs::remove_file(path);
        }
        self.or_say(done);
    }

    // Its backups

    /// The backups of the chosen radio, or those that belong to none of the list.
    pub fn backups_of_handheld(&self, own: bool) -> Vec<&PathBuf> {
        let chosen = self.chosen_handheld();
        let is_there = |path: &&PathBuf| {
            let label = backup_words(path).1;
            match own {
                true => chosen.is_some_and(|o| o.owns(&label)),
                false => !self.handheld.owned.iter().any(|o| o.owns(&label)),
            }
        };
        self.handheld_backups().iter().filter(is_there).collect()
    }

    /// The backups of a radio go along when it gets another code, otherwise they would belong to nobody.
    fn rename_backups(&mut self, before: &Owned) {
        let after = self.handheld.owned.iter().find(|o| o.id == before.id);
        let Some(after) = after.filter(|o| o.code() != before.code()) else {
            return;
        };
        let label = file_label(&after.label());
        for path in super::all_backups() {
            let old = backup_words(&path).1;
            let name = path.file_name().and_then(|n| n.to_str());
            let Some(name) = name.filter(|_| before.owns(&old)) else {
                continue;
            };
            let new = path.with_file_name(name.replace(&old, &label));
            if !new.exists()
                && let Err(e) = std::fs::rename(&path, new)
            {
                log::warn!(target: "handheld", "{}: {e}", path.display());
            }
        }
        self.handheld.backups = None;
    }

    /// The radios for other programs.
    pub fn handheld_list(&self) -> Value {
        let time = now();
        let one = |o: &Owned| {
            let count = o.memory.as_ref().map(|m| m.channels().count());
            json!({
                "code": o.code(), "name": o.field("NAME"), "kind": o.kind(), "model": o.field("MODEL"),
                "serial": o.field("SERIAL"), "place": o.place(), "note": o.field("NOTE"),
                "battery": o.field("BATTERY"), "battery_level": o.level(), "battery_says": o.battery_words(time),
                "channels": count, "satellites": o.satellites(),
                "read": o.read.map(|t| format!("{} {}", date_at(t), clock_at(t))),
                "is_chosen": self.handheld.radio.as_ref() == Some(&o.id),
                "is_changed": self.has_waiting_changes(&o.id),
            })
        };
        self.handheld.owned.iter().map(one).collect()
    }
}

/// Whose memory is in the radio on the cable, if it is surely that of another one than the chosen.
pub(super) fn someone_else<'a>(
    image: &Image,
    own: Option<&Image>,
    others: impl IntoIterator<Item = (&'a Image, &'a str)>,
) -> Option<&'a str> {
    let same = |other: &Image| image.changes(other).is_empty();
    if own.is_none_or(same) {
        return None;
    }
    others.into_iter().find(|o| same(o.0)).map(|o| o.1)
}

/// A drawing of the radio, this high.
pub fn picture(kind: &str, height: f32) -> AnyElement {
    // Large enough for a screen with small dots.
    const DOTS: f32 = 2.0;
    thread_local! {
        static DRAWN: RefCell<HashMap<(bool, u32), Arc<RenderImage>>> = RefCell::default();
    }
    let known = kind == KINDS[0];
    let high = (height * DOTS).round().clamp(8.0, 840.0) as u32;
    let drawn = DRAWN.with_borrow_mut(|all| {
        let new = || {
            let file: &[u8] = match known {
                true => include_bytes!("../../assets/handhelds/uv-5r.png"),
                false => include_bytes!("../../assets/handhelds/handheld.png"),
            };
            let image = image::ImageReader::with_format(Cursor::new(file), image::ImageFormat::Png)
                .decode()
                .expect("it comes with the app");
            let mut image = image.thumbnail(high, high).to_rgba8();
            // The screen wants blue first.
            image.pixels_mut().for_each(|p| p.0.swap(0, 2));
            Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
        };
        all.entry((known, high)).or_insert_with(new).clone()
    });
    img(ImageSource::Render(drawn))
        .flex_none()
        .h(px(height))
        .w(px(height * 300.0 / 840.0))
        .object_fit(ObjectFit::Contain)
        .into_any_element()
}

/// The sign of a battery with what was noted.
pub fn battery_sign(level: &str) -> Div {
    let (part, color) = match level {
        "Full" => (1.0, FITS),
        "Half" => (0.5, FITS),
        "Low" => (0.2, LOW),
        "Empty" => (0.06, hue().transmit_text),
        _ => (0.0, hue().text_faint),
    };
    row()
        .flex_none()
        .child(
            div()
                .w(px(26.0))
                .h(px(13.0))
                .p(px(2.0))
                .rounded(px(3.5))
                .border_1()
                .border_color(rgb(hue().text_dim))
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(part))
                        .rounded(px(1.5))
                        .bg(rgb(color)),
                ),
        )
        .child(
            div()
                .w(px(2.0))
                .h(px(5.0))
                .rounded(px(1.0))
                .bg(rgb(hue().text_dim)),
        )
}

/// Names that are only for this page, for `backup_words`.
pub(super) fn file_label(text: &str) -> String {
    let allowed = |c: &char| c.is_alphanumeric() || " -_".contains(*c);
    let label: String = text.trim().chars().filter(allowed).take(40).collect();
    match label.trim() {
        "" => "UV-5R".into(),
        label => label.into(),
    }
}

/// Whether a backup has this label.
pub(super) fn has_label(path: &Path, label: &str) -> bool {
    backup_words(path).1 == label
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(fields: &[(&str, &str)]) -> Owned {
        let fields = fields.iter().map(|(n, v)| (n.to_string(), v.to_string()));
        Owned {
            id: "a".into(),
            fields: fields.collect(),
            memory: None,
            read: None,
        }
    }

    #[test]
    fn codes() {
        assert_eq!(clean_code("7"), "007");
        assert_eq!(clean_code(" #012"), "012");
        assert_eq!(clean_code("car-1/x"), "CAR-1X");
        assert_eq!(clean_code("##"), "");
        assert_eq!(clean_code("1234567890"), "12345678");
    }

    #[test]
    fn knows_its_backups() {
        let radio = owned(&[("CODE", "001"), ("NAME", "Red one")]);
        assert_eq!(radio.words(), "#001 Red one");
        assert_eq!(radio.label(), "001 Red one");
        for (label, there) in [
            ("001 Red one", true),
            ("001 Older name", true),
            ("001", true),
            ("Red one", true),
            ("0012", false),
            ("002 Red one", false),
        ] {
            assert_eq!(radio.owns(label), there, "{label}");
        }
        let plain = owned(&[("CODE", "002")]);
        assert_eq!(plain.label(), "002 UV-5R");
        assert!(!plain.owns("UV-5R"), "it can be of any radio");
    }

    #[test]
    fn says_how_the_battery_is() {
        let now = 20_000.5 * DAY;
        let ago = |days: f64| format!("{:.0}", now - days * DAY);
        let says = |fields: &[(&str, &str)]| owned(fields).battery_words(now);
        assert_eq!(says(&[]), "Not noted");
        assert_eq!(
            says(&[("LEVEL", "Full"), ("CHARGED", &ago(0.0))]),
            "Charged today"
        );
        assert_eq!(
            says(&[("LEVEL", "Full"), ("CHARGED", &ago(12.0))]),
            "Charged 12 days ago"
        );
        assert_eq!(
            says(&[("LEVEL", "Low"), ("LEVEL_AT", &ago(1.0))]),
            "Low, noted yesterday"
        );
    }

    #[test]
    fn tells_several_radios_apart() {
        let first = made_up::image();
        let mut second = first.clone();
        second.set_channel(0, None).unwrap();
        let mut third = first.clone();
        third.set_channel(1, None).unwrap();
        let others = [(&second, "#002")];
        assert_eq!(someone_else(&second, Some(&first), others), Some("#002"));
        assert_eq!(someone_else(&third, Some(&first), others), None);
        assert_eq!(someone_else(&first, Some(&first), others), None);
        assert_eq!(someone_else(&second, None, others), None);
    }
}
