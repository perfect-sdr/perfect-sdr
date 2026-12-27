// SPDX-License-Identifier: MPL-2.0

//! What of the world is in the logbook: countries, awards, and what a contact with somebody would be worth.

// The spots and the awards screen that use it are on their way.
#![allow(dead_code)]

use std::cell::RefCell;
use std::rc::Rc;

use perfect_sdr_entity::{Class, Countries, Qso, Standing, Worked, band_name};
use perfect_sdr_logbook::band_of;

use crate::own::made_as;
use crate::station::Station;

/// The contacts of one own callsign, or of all, ready to be counted.
pub struct Log {
    /// The callsign that chose the contacts.
    only: Option<&'static str>,
    pub contacts: Vec<Qso>,
    pub worked: Worked,
}

/// What is read once and then kept.
#[derive(Default)]
pub struct Awards {
    countries: RefCell<Option<Rc<Countries>>>,
    log: RefCell<Option<Rc<Log>>>,
}

impl Awards {
    /// The logbook has changed.
    pub fn forget(&mut self) {
        self.log.take();
    }
}

impl Station {
    /// The countries of the world with their prefixes and zones.
    pub fn countries(&self) -> Rc<Countries> {
        let mut kept = self.awards.countries.borrow_mut();
        kept.get_or_insert_with(Rc::default).clone()
    }

    /// The contacts that the logbook shows for the callsign in use, and what was worked with them.
    pub fn award_log(&self) -> Rc<Log> {
        let only = self.only_logged_as();
        if let Some(log) = self.awards.log.borrow().as_ref()
            && log.only == only
        {
            return log.clone();
        }
        let first = self.first_callsign();
        let countries = self.countries();
        let shown = self.contacts.iter();
        let shown = shown.filter(|c| only.is_none_or(|only| made_as(c, &first) == only));
        let contacts: Vec<Qso> = shown
            .filter_map(|c| Some(Qso::new(&c.id, self.entry(&c.id)?, &countries)))
            .collect();
        let worked = Worked::new(&contacts);
        let log = Rc::new(Log {
            only,
            contacts,
            worked,
        });
        *self.awards.log.borrow_mut() = Some(log.clone());
        log
    }

    /// What a contact with a callsign on this frequency in Hz and in this mode would be worth: whether its country, the
    /// country on the band, and so on are new, worked or confirmed. It only reads, and is fast enough for every line of
    /// a list while it is drawn. A mode that is not known, such as "", leaves the kind of mode out.
    pub fn standing(&self, call: &str, frequency: f64, mode: &str) -> Standing {
        let log = self.award_log();
        let on = band_of(frequency).and_then(band_name);
        log.worked
            .standing(&self.countries(), call, on, Class::of(mode))
    }
}
