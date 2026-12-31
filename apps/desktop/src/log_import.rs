// SPDX-License-Identifier: MPL-2.0

//! Contacts from a file of another logbook: what came, what is there already, and what is done with it.

use std::path::Path;
use std::rc::Rc;

use perfect_sdr_logbook::arrive::{self, Arrival, Merge, Twice};
use perfect_sdr_logbook::{Contact as Entry, LOGBOOK, new_id};

use crate::log_table::place_of;
use crate::records::plural;
use crate::station::*;

pub const TWICE: &str = "Contacts that are there already";
/// Country and zones are filled in from the callsign if the file does not say them.
pub const PLACES: &str = "Fill in country and zones";
/// The own station is written into contacts that do not say who made them.
pub const AS_ME: &str = "Fill in my station";

/// A file that was read and waits for the person to say yes.
pub struct Arrived {
    pub name: String,
    pub arrival: Rc<Arrival>,
    /// What it would do, for the state of the logbook and the choice for those that are there.
    pub merge: Rc<Merge>,
    of: (u64, Twice),
}

pub fn twice_entries() -> Vec<&'static str> {
    Twice::ALL.map(Twice::label).to_vec()
}

impl Station {
    fn twice(&self) -> Twice {
        let chosen = self.option(TWICE);
        let all = Twice::ALL.into_iter();
        all.into_iter()
            .find(|t| t.label() == chosen)
            .unwrap_or_default()
    }

    /// Reads a file and shows what is in it. Nothing is saved before the person wants it.
    pub fn open_import(&mut self, path: &Path) -> Result<(), String> {
        let arrival = arrive::read(&self.read_file(path)?)?;
        let name = path.file_name().unwrap_or_default();
        self.log.arrived = Some(Arrived {
            name: name.to_string_lossy().into(),
            arrival: Rc::new(arrival),
            merge: Rc::default(),
            of: (u64::MAX, Twice::default()),
        });
        self.weigh_import();
        // Whoever chose the file on the page of the files sees it there.
        match self.logbook_part() == crate::log_parts::Part::Files && self.dialog.is_none() {
            true => self.log.tab = crate::log_tools::IMPORT,
            false => self.open_log_tab("Import"),
        }
        Ok(())
    }

    fn merge(&self, arrival: &Arrival, twice: Twice) -> Result<Merge, String> {
        let here = self.store()?.all().filter(|(_, f)| self.is_here(f));
        Ok(arrive::merge(&arrival.contacts, here, twice))
    }

    /// Finds out again what the file would do, if something is different now.
    pub fn weigh_import(&mut self) {
        let of = (self.log.revision, self.twice());
        let Some(arrived) = self.log.arrived.as_ref().filter(|a| a.of != of) else {
            return;
        };
        let merge = self.merge(&arrived.arrival, of.1).unwrap_or_default();
        if let Some(arrived) = &mut self.log.arrived {
            (arrived.merge, arrived.of) = (Rc::new(merge), of);
        }
    }

    pub fn import_merge(&self) -> Option<Rc<Merge>> {
        self.log.arrived.as_ref().map(|a| a.merge.clone())
    }

    /// Takes the contacts of the open file into the logbook.
    pub fn take_import(&mut self) {
        self.weigh_import();
        let Some(arrived) = self.log.arrived.take() else {
            return self.say("Choose a file first");
        };
        let result = self.take_merge(&arrived.merge, arrived.arrival.incomplete);
        match self.tell(result) {
            true => self.dialog = None,
            // It can be tried again.
            false => self.log.arrived = Some(arrived),
        }
    }

    /// Reads contacts that another program or the clipboard gives, and takes them at once.
    pub fn import_with(&mut self, file: &[u8], twice: Twice) -> Result<String, String> {
        let arrival = arrive::read(file)?;
        let merge = self.merge(&arrival, twice)?;
        self.take_merge(&merge, arrival.incomplete)
    }

    fn take_merge(&mut self, merge: &Merge, incomplete: usize) -> Result<String, String> {
        let countries = self.countries();
        let own = self.text("Callsign").trim().to_uppercase();
        let grid = self.text("Grid locator").trim().to_string();
        let (places, as_me) = (self.is_on(PLACES), self.is_on(AS_ME) && !own.is_empty());
        let complete = |entry: &Entry| {
            let mut entry = entry.clone();
            if places {
                let call = entry.get("CALL").to_string();
                place_of(&mut entry, &countries, &call, false);
            }
            if as_me && entry.get("STATION_CALLSIGN").is_empty() {
                entry.set("STATION_CALLSIGN", &own);
                if entry.get("MY_GRIDSQUARE").is_empty() {
                    entry.set("MY_GRIDSQUARE", &grid);
                }
            }
            entry
        };
        let new = merge.new.iter().map(|c| (new_id(), complete(c)));
        let mut all: Vec<(String, Entry)> = new.collect();
        let mut before: Vec<_> = all.iter().map(|(id, _)| (id.clone(), None)).collect();
        for (id, entry) in &merge.changed {
            let old = self.entry(id);
            // The file may come from another logbook, but the contact stays in this one.
            let mut entry = entry.clone();
            entry.set(LOGBOOK, old.as_ref().map_or("", |e| e.get(LOGBOOK)));
            before.push((id.clone(), old.map(|e| e.fields)));
            all.push((id.clone(), entry));
        }
        if !all.is_empty() {
            self.save_entries(all)?;
            let what = format!("{} imported", plural(before.len(), "contact"));
            self.note_before(what, before);
        }
        let mut words = format!("{} imported", plural(merge.new.len(), "contact"));
        for (count, what) in [
            (merge.changed.len(), "completed"),
            (merge.same, "already there"),
            (incomplete, "without callsign or date left out"),
        ] {
            if count > 0 {
                words += &format!(", {count} {what}");
            }
        }
        Ok(words)
    }
}

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        TWICE,
        "Contacts with the same callsign, minute, band and mode are the same contact. Fill in what is missing takes names, confirmations and so on from the file, and changes nothing that is written here.",
    ),
    (
        PLACES,
        "Country, continent and zones follow from the callsign. What the file says about them stays.",
    ),
    (
        AS_ME,
        "Writes your callsign and grid into contacts that do not say with which callsign they were made. Leave it off if some were made as somebody else.",
    ),
];
