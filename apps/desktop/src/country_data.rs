// SPDX-License-Identifier: MPL-2.0

//! The country file on this device, and newer ones from its owner.

use std::sync::mpsc::{TryRecvError, channel};
use std::time::Duration;

use perfect_sdr_entity::Countries;

use crate::lookup::fetch;
use crate::orbit_data::keep;
use crate::station::Station;

const COUNTRY_FILE: &str = "https://www.country-files.com/bigcty/cty.csv";

impl Station {
    pub fn country_file_words(&self) -> String {
        if self.lookup.file.is_some() {
            return "Loading".into();
        }
        let countries = self.countries();
        let v = countries.version();
        match v.len() {
            8 => format!("Of {}-{}-{}", &v[..4], &v[4..6], &v[6..]),
            _ => "Built in".into(),
        }
    }

    /// Loads the newest country file.
    pub fn renew_countries(&mut self) {
        if self.lookup.file.is_some() {
            return;
        }
        let url = match &self.lookup.server {
            Some(server) => format!("{server}/cty.csv"),
            None => COUNTRY_FILE.into(),
        };
        let (sender, file) = channel();
        std::thread::spawn(move || {
            let text = fetch(&url, None, Duration::from_secs(120));
            let text = text.and_then(|(status, text)| match status {
                200 => Ok(text.replace('\r', "")),
                n => Err(format!("it answered with error {n}")),
            });
            // It must be good before it takes the place of the other one.
            let _ = sender.send(text.and_then(|t| Countries::read(&t).map(|_| t)));
        });
        self.lookup.file = Some(file);
    }

    pub fn take_country_file(&mut self) -> bool {
        let Some(result) = &self.lookup.file else {
            return false;
        };
        let result = match result.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("the download broke off".into()),
            Ok(result) => result,
        };
        self.lookup.file = None;
        let done = result.and_then(|text| {
            let folder = crate::awards::folder().ok_or("there is no home folder")?;
            keep(&folder, crate::awards::COUNTRY_FILE, &text)?;
            self.awards.forget_countries();
            Ok(())
        });
        match done {
            Ok(()) => self.say(format!(
                "The country file is new. {}",
                self.country_file_words()
            )),
            Err(e) => self.complain("callbook", format!("The country file was not loaded: {e}")),
        }
        true
    }
}
