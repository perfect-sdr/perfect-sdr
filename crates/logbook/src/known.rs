// SPDX-License-Identifier: MPL-2.0

//! Finds a contact in the logbook that is the same as one from somewhere else: another program, an online log, a file.

use std::collections::HashMap;

use crate::contact::ModeGroup;
use crate::{Contact, Fields};

/// What two entries of one contact have in common.
struct Mark {
    id: String,
    date: String,
    /// Since 1970. Nothing if the time is not known.
    minute: Option<i64>,
    /// The band it was sent on and the one it was heard on.
    bands: [String; 2],
    mode: String,
    group: ModeGroup,
}

impl Mark {
    fn new(id: &str, contact: &Contact) -> Self {
        let known = contact.band().replace(' ', "");
        let heard = contact.get("BAND_RX").to_lowercase();
        Self {
            id: id.into(),
            date: contact.get("QSO_DATE").into(),
            minute: contact.began().map(|s| s.div_euclid(60)),
            bands: [known, heard],
            mode: contact.plain_mode().into(),
            group: contact.mode_group(),
        }
    }

    fn fits(&self, other: &Self, minutes: i64) -> bool {
        let time = match (self.minute, other.minute) {
            (Some(a), Some(b)) => (a - b).abs() <= minutes,
            (None, None) => self.date == other.date,
            _ => minutes > 0 && self.date == other.date,
        };
        // Of a contact through a satellite one program knows only what was heard and the other only what was sent.
        let mut bands = self.bands.iter().filter(|b| !b.is_empty());
        let nothing = |mark: &Self| mark.bands.iter().all(String::is_empty);
        let band = bands.any(|b| other.bands.contains(b)) || nothing(self) && nothing(other);
        // Online logs often say only that it was some kind of data or voice.
        let general = |mark: &Self| matches!(mark.mode.as_str(), "DATA" | "PHONE");
        let mode = self.mode == other.mode
            || (general(self) || general(other)) && self.group == other.group;
        time && band && mode
    }

    fn distance(&self, other: &Self) -> i64 {
        match (self.minute, other.minute) {
            (Some(a), Some(b)) => (a - b).abs(),
            _ => i64::MAX,
        }
    }
}

/// The contacts of a logbook by their callsigns.
#[derive(Default)]
pub struct Known(HashMap<String, Vec<Mark>>);

impl Known {
    pub fn new<'a>(logbook: impl IntoIterator<Item = (&'a str, &'a Fields)>) -> Self {
        let mut known = Self::default();
        for (id, fields) in logbook {
            let fields = fields.clone();
            known.add(id, &Contact { fields });
        }
        known
    }

    pub fn add(&mut self, id: &str, contact: &Contact) {
        let call = contact.get("CALL").to_uppercase();
        self.0.entry(call).or_default().push(Mark::new(id, contact));
    }

    /// The id of the same contact, whose time may be so many minutes off. Of several the closest one counts. With 0 it has
    /// to be the same minute.
    pub fn find(&self, contact: &Contact, minutes: i64) -> Option<&str> {
        let wanted = Mark::new("", contact);
        let same = self.0.get(&contact.get("CALL").to_uppercase())?.iter();
        same.filter(|m| m.fits(&wanted, minutes))
            .min_by_key(|m| m.distance(&wanted))
            .map(|m| m.id.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(call: &str, time: &str, band: &str, mode: &str) -> Contact {
        let mut contact = Contact::default();
        for (name, text) in [("CALL", call), ("QSO_DATE", "20261224"), ("BAND", band)] {
            contact.set(name, text);
        }
        contact.set("TIME_ON", time);
        contact.set("MODE", mode);
        contact
    }

    #[test]
    fn finds_the_closest_one() {
        let log = [
            ("a", contact("Q1ABC", "2100", "20m", "SSB")),
            ("b", contact("Q1ABC", "210800", "20m", "SSB")),
            ("c", contact("Q1ABC", "2100", "40m", "SSB")),
            ("d", contact("Q1ABC", "", "20m", "SSB")),
        ];
        let known = Known::new(log.iter().map(|(id, c)| (*id, &c.fields)));
        let find = |time: &str, band: &str, mode: &str, minutes| {
            known
                .find(&contact("q1abc", time, band, mode), minutes)
                .map(String::from)
        };
        assert_eq!(find("210030", "20m", "SSB", 0).as_deref(), Some("a"));
        assert_eq!(find("2101", "20m", "SSB", 0), None);
        assert_eq!(find("2105", "20m", "SSB", 10).as_deref(), Some("b"));
        assert_eq!(find("2100", "40m", "PHONE", 0).as_deref(), Some("c"));
        assert_eq!(find("2100", "20m", "CW", 30), None);
        assert_eq!(find("2100", "15m", "SSB", 30), None);
        assert_eq!(find("", "20m", "SSB", 0).as_deref(), Some("d"));
        assert_eq!(known.find(&contact("Q2XYZ", "2100", "20m", "SSB"), 9), None);
    }

    #[test]
    fn knows_satellites_and_old_names_of_modes() {
        let mut heard = contact("Q1ABC", "2100", "", "USB");
        heard.set_frequency(10_489.6e6);
        heard.set_satellite("QO-100");
        let mut both = heard.clone();
        both.set_sent_frequency(Some(2400.1e6));
        both.set_mode("USB");
        let known = Known::new([("a", &heard.fields)]);
        assert_eq!(known.find(&both, 0), Some("a"));
        let old = contact("Q1ABC", "2100", "20m", "PSK31");
        let mut new = old.clone();
        new.set_mode("PSK31");
        assert_ne!(old, new);
        assert_eq!(Known::new([("a", &old.fields)]).find(&new, 0), Some("a"));
    }
}
