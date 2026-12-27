// SPDX-License-Identifier: MPL-2.0

//! The app's side of a line for everything that is not listening: what the station records, and its files.
//!
//! It is a line of its own beside the one with the sound, so that a long download does not disturb that, and so that it
//! works without using a radio. Every question gets one answer.

use std::fs::OpenOptions;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;

use serde_json::{Value, json};

use crate::door::{Way, dial_by};
use crate::link::Link;
use crate::message::{About, Ask, Message, PIECE};

/// So many parts of a file are under way at the same time, so that a long way does not make it slow.
const AHEAD: u64 = 8;

pub struct Office {
    link: Link,
    asked: u64,
    /// What the station has said about itself.
    pub about: About,
}

/// What a station that cannot do this yet is told.
pub const TOO_OLD: &str = "The remote station is too old for this. Update the program there";

impl Office {
    /// Waits until the station answers. `about` is what this device says about itself.
    pub fn open(
        address: &str,
        password: &str,
        about: About,
        way: Option<&Way>,
    ) -> io::Result<Self> {
        let about = About {
            office: true,
            shares: true,
            ..about
        };
        let (link, about) = dial_by(address, password, about, way)?;
        if !about.office {
            return Err(io::Error::other(TOO_OLD));
        }
        Ok(Self {
            link,
            asked: 0,
            about,
        })
    }

    fn say(&mut self, what: &str, with: Value) -> u64 {
        self.asked += 1;
        self.link.say(Message::Ask(Ask {
            number: self.asked,
            what: what.into(),
            with,
        }));
        self.asked
    }

    /// Asks something and waits for the answer.
    pub fn ask(&mut self, what: &str, with: Value) -> Result<Value, String> {
        let number = self.say(what, with);
        loop {
            match self.link.hear().map_err(|e| e.to_string())? {
                Message::Answer(answer) if answer.number == number => return answer.result,
                Message::Goodbye(why) => return Err(why),
                _ => {}
            }
        }
    }

    /// Fetches a file. What is there already from an earlier time is not fetched again. `go_on` is told how much there is
    /// of how much, and ends it with `false`; the part stays.
    pub fn fetch(
        &mut self,
        name: &str,
        to: &Path,
        mut go_on: impl FnMut(u64, u64) -> bool,
    ) -> Result<(), String> {
        let failed = |e: io::Error| format!("{}: {e}", to.display());
        let told = self.ask("file", json!({"name": name}))?;
        let size = told["bytes"].as_u64().ok_or(TOO_OLD)?;
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder).map_err(failed)?;
        }
        let part = to.with_added_extension("part");
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&part)
            .map_err(failed)?;
        let mut there = file.metadata().map_err(failed)?.len();
        if there > size {
            file.set_len(0).map_err(failed)?;
            there = 0;
        }
        file.seek(SeekFrom::Start(there)).map_err(failed)?;
        let mut asked = there;
        while there < size {
            if !go_on(there, size) {
                return Err("The download was ended".into());
            }
            while asked < size && asked < there + AHEAD * PIECE as u64 {
                self.say("read", json!({"name": name, "from": asked}));
                asked += PIECE as u64;
            }
            match self.link.hear().map_err(|e| e.to_string())? {
                Message::Piece(piece) if piece.from == there && !piece.bytes.is_empty() => {
                    file.write_all(&piece.bytes).map_err(failed)?;
                    there += piece.bytes.len() as u64;
                }
                Message::Answer(answer) => {
                    answer.result?;
                }
                Message::Goodbye(why) => return Err(why),
                _ => {}
            }
        }
        go_on(size, size);
        file.sync_all().map_err(failed)?;
        drop(file);
        std::fs::rename(&part, to).map_err(failed)
    }
}
