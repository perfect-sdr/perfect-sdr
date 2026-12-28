// SPDX-License-Identifier: MPL-2.0

//! The sound of a contact: recorded while the contact is being written, and played from its details. The logbook keeps only
//! the name of the file, which stays in the folder of the recordings on the device that made it.

use std::path::PathBuf;

use gpui::{Context, Div, px};
use perfect_sdr_logbook::{Contact as Entry, RECORDING};

use crate::playback::named;
use crate::station::*;
use crate::tablet::quick_log;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

pub const KEEP: &str = "Record contacts";

/// How far the frequency of a recording can be from that of its contact, in Hz.
const NEAR: f64 = 10e3;

/// Whether the app records by itself because a contact is being written.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Keeping {
    #[default]
    No,
    Records,
    /// Somebody stopped it, or it was not possible. It begins again with the next contact.
    Over,
}

/// Seconds since 1970 at which the recording with this name began.
fn began(name: &str) -> Option<i64> {
    let named = named(name)?;
    let mut entry = Entry::default();
    entry.set_date(&named.day).ok()?;
    // With the seconds, which the title leaves out.
    entry.set("TIME_ON", name.get(9..15)?);
    entry.began()
}

impl Station {
    /// Records while a callsign is in the fields for a new contact. Runs with every refresh.
    pub fn follow_contact_sound(&mut self) {
        let writes = self.changing.is_none()
            && [("Call"), (quick_log::LINE)]
                .iter()
                .any(|f| self.text(f).trim().chars().count() > 2);
        let records = self.recording[0].is_some();
        let before = self.notice.clone();
        self.log.sound = match (self.log.sound, writes && self.is_on(KEEP)) {
            (Keeping::Records, true) if !records => Keeping::Over,
            (Keeping::Records, false) => {
                self.stop_recording(0);
                // What was said about the contact counts more.
                self.notice = before;
                Keeping::No
            }
            (Keeping::No, true) if !records && self.can_record() => {
                self.start_recording(0);
                match self.recording[0] {
                    Some(_) => Keeping::Records,
                    None => Keeping::Over,
                }
            }
            (_, false) => Keeping::No,
            (now, true) => now,
        };
    }

    fn can_record(&self) -> bool {
        let radio = self.current();
        radio.is_some_and(|r| r.running && matches!(r.source, Source::Live { .. }))
    }

    /// Notes in a contact that happens now which file its sound is in.
    pub fn add_sound(&self, entry: &mut Entry) {
        let fresh = entry
            .began()
            .is_some_and(|b| (now() as i64 - b).abs() < 3600);
        let device = self.current().map(|r| r.device);
        if !fresh || device.is_none() || self.recording[0] != device {
            return;
        }
        let mut files = self.recordings();
        let file = files.find(|f| f.0 == RECORDINGS[0] && Some(f.1) == device);
        if let Some(name) = file.and_then(|f| f.2.path.file_name().map(|n| n.to_string_lossy())) {
            entry.set(RECORDING, &name);
        }
    }

    /// Where the sound of a contact is, if it is on this device.
    fn sound_of(&self, entry: &Entry) -> Option<PathBuf> {
        // Only a name. The logbook can come from elsewhere and must not lead to other folders.
        let name = std::path::Path::new(entry.get(RECORDING)).file_name()?;
        let folder = self.recordings_folder();
        let places = [
            folder.join(name),
            folder.join(crate::away::FETCHED).join(name),
        ];
        places.into_iter().find(|p| p.is_file())
    }

    pub fn play_sound(&mut self, id: &str) -> Result<String, String> {
        let entry = self.entry(id).ok_or("The contact is gone")?;
        if entry.get(RECORDING).is_empty() {
            return Err("This contact has no recording".into());
        }
        let path = self.sound_of(&entry);
        let path = path.ok_or("The recording is not on this device, or it was deleted")?;
        self.open_recording(&path)?;
        Ok(format!("The contact with {} is played", entry.get("CALL")))
    }

    /// Looks for recordings that were made while these contacts happened.
    pub fn find_sounds(&mut self, ids: &[String]) -> Result<String, String> {
        self.list_recordings();
        let all = self.player.found.iter().filter_map(|f| {
            let name = crate::playback::stem(&f.path);
            let about = named(&name).filter(|n| n.mode.is_some())?;
            let from = began(&name)?;
            let file = f.path.file_name()?.to_string_lossy().into_owned();
            Some((file, from, f.seconds? as i64, about.hz))
        });
        let all: Vec<(String, i64, i64, f64)> = all.collect();
        let fits = |entry: &Entry| {
            let (at, heard) = (entry.began()?, entry.heard_frequency()?);
            // Many write down only the minute, and some only at the end of a contact.
            let near = |f: &&(String, i64, i64, f64)| {
                at + 60 > f.1 && at < f.1 + f.2 + 60 && (heard - f.3).abs() <= NEAR
            };
            all.iter().find(near).map(|f| f.0.clone())
        };
        let found = self.fill_many(ids, "Recording", |_, entry| {
            if entry.get(RECORDING).is_empty()
                && let Some(name) = fits(entry)
            {
                entry.set(RECORDING, &name);
            }
        });
        found.map_err(|_| "No recording of that time and frequency is on this device".into())
    }

    /// The buttons for the sound of a contact.
    pub fn sound_part(&self, id: &str, entry: &Entry, cx: &mut Context<Self>) -> Div {
        let id = id.to_string();
        let line = row().flex_none().flex_wrap().gap(px(8.0));
        if entry.get(RECORDING).is_empty() {
            return line.child(button("find sound", "Find its recording", false).on_click(
                Self::act(cx, move |s| {
                    let result = s.find_sounds(std::slice::from_ref(&id));
                    s.tell(result);
                }),
            ));
        }
        if self.sound_of(entry).is_none() {
            return line.child(dim("Its recording is not on this device."));
        }
        line.child(
            button("play sound", "Play its recording", false).on_click(Self::act(cx, move |s| {
                let result = s.play_sound(&id);
                s.tell(result);
            })),
        )
        .child(dim(raw(entry.get(RECORDING))))
    }
}

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[(
    KEEP,
    "Records the sound from the third letter of the callsign on until the contact is saved, and keeps it with the contact. Begin recordings earlier in the settings adds the seconds before. The files are in the folder of the recordings.",
)];
