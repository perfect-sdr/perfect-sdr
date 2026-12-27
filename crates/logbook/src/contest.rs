// SPDX-License-Identifier: MPL-2.0

//! What a contest asks for: running numbers, exchanges, and who was worked already.

use std::collections::BTreeMap;

use crate::{Contact, ModeGroup};

/// When the same station counts again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Again {
    /// Once on each band.
    Band,
    /// Once on each band in Morse code, with voice and with data.
    BandAndMode,
    Never,
}

impl Again {
    pub const ALL: [Again; 3] = [Again::Band, Again::BandAndMode, Again::Never];

    pub fn label(self) -> &'static str {
        match self {
            Again::Band => "On each band",
            Again::BandAndMode => "On each band and mode",
            Again::Never => "Never",
        }
    }
}

/// The contacts of one contest.
pub struct Session<'a> {
    contacts: Vec<&'a Contact>,
    again: Again,
}

/// Numbers beside the list while a contest runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    /// Without those that were worked twice.
    pub contacts: usize,
    pub twice: usize,
    /// By band, from the first one worked.
    pub bands: BTreeMap<String, usize>,
    /// In the last ten minutes and in the last hour, both as contacts in an hour.
    pub rates: (usize, usize),
}

impl<'a> Session<'a> {
    /// `since` in seconds since 1970 leaves out the contest of last year.
    pub fn new(
        contacts: impl IntoIterator<Item = &'a Contact>,
        id: &str,
        since: i64,
        again: Again,
    ) -> Self {
        let own = |c: &&Contact| c.get("CONTEST_ID") == id && c.began().is_none_or(|t| t >= since);
        let mut contacts: Vec<_> = contacts.into_iter().filter(own).collect();
        contacts.sort_by_key(|c| (c.began(), number(c.get("STX"))));
        Self { contacts, again }
    }

    pub fn contacts(&self) -> &[&'a Contact] {
        &self.contacts
    }

    /// The number for the next contact: one more than the highest that was sent, on whatever device.
    pub fn next_number(&self) -> u32 {
        let sent = self.contacts.iter().filter_map(|c| number(c.get("STX")));
        sent.max().unwrap_or(0) + 1
    }

    /// The earlier contact with this station that makes another one worthless.
    pub fn earlier(&self, call: &str, band: &str, mode: ModeGroup) -> Option<&'a Contact> {
        let same = |c: &&&Contact| {
            c.get("CALL").eq_ignore_ascii_case(call)
                && match self.again {
                    Again::Never => true,
                    Again::Band => c.band() == band,
                    Again::BandAndMode => c.band() == band && c.mode_group() == mode,
                }
        };
        self.contacts.iter().find(same).copied()
    }

    /// `now` in seconds since 1970.
    pub fn tally(&self, now: i64) -> Tally {
        let mut tally = Tally::default();
        let mut worked = std::collections::HashSet::new();
        for c in &self.contacts {
            let (band, mode) = (c.band(), c.mode_group());
            let key = match self.again {
                Again::Never => (String::new(), None),
                Again::Band => (band.clone(), None),
                Again::BandAndMode => (band.clone(), Some(mode)),
            };
            if !worked.insert((c.get("CALL").to_uppercase(), key)) {
                tally.twice += 1;
                continue;
            }
            tally.contacts += 1;
            *tally.bands.entry(band).or_default() += 1;
            let age = c.began().map(|t| now - t);
            if age.is_some_and(|a| (0..600).contains(&a)) {
                tally.rates.0 += 6;
            }
            if age.is_some_and(|a| (0..3600).contains(&a)) {
                tally.rates.1 += 1;
            }
        }
        tally
    }
}

fn number(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

/// A number as it is sent, such as `007`.
pub fn padded(number: u32) -> String {
    format!("{number:03}")
}

/// Notes in a contact what was sent. In the text `#` stands for the number of the contact; without one there is no number.
pub fn send(contact: &mut Contact, text: &str, next: u32) {
    let text = text.trim().to_uppercase();
    if text.contains('#') {
        contact.set("STX", &next.to_string());
    }
    contact.set("STX_STRING", &text.replace('#', &padded(next)));
}

/// Notes what was received, such as `023`, `14`, `59 023` or `DOK F10`. A report in front of it is taken away if there is
/// more behind it.
pub fn receive(contact: &mut Contact, text: &str) {
    let text = text.trim().to_uppercase();
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if words.len() > 1 && is_report(words[0]) {
        contact.set("RST_RCVD", words.remove(0));
    }
    contact.set("SRX_STRING", &words.join(" "));
    // The only number is the running one. Two could be anything.
    let mut numbers = words.iter().filter_map(|w| number(w));
    let first = numbers.next().filter(|_| numbers.next().is_none());
    contact.set("SRX", &first.map_or(String::new(), |n| n.to_string()));
}

fn is_report(word: &str) -> bool {
    matches!(
        word.as_bytes(),
        [b'1'..=b'5', b'1'..=b'9'] | [b'1'..=b'5', b'1'..=b'9', b'1'..=b'9']
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(call: &str, time: &str, hz: f64, mode: &str, number: u32) -> Contact {
        let mut c = Contact::default();
        c.set("CALL", call);
        c.set("QSO_DATE", "20261224");
        c.set("TIME_ON", time);
        c.set("CONTEST_ID", "DARC-WAG");
        c.set_frequency(hz);
        c.set_mode(mode);
        send(&mut c, "# f10", number);
        c
    }

    #[test]
    fn counts_and_finds_who_was_worked() {
        let mut all = vec![
            contact("Q1ABC", "1000", 14.2e6, "USB", 1),
            contact("Q1ABC", "1001", 14.03e6, "CW", 2),
            contact("Q1ABC", "1055", 7.1e6, "LSB", 3),
            contact("Q2XYZ", "1059", 7.1e6, "LSB", 4),
            contact("Q3OLD", "1059", 7.1e6, "LSB", 900),
        ];
        all[4].set("QSO_DATE", "20251224");
        let mut other = contact("Q9ZZZ", "1059", 7.1e6, "LSB", 700);
        other.set("CONTEST_ID", "OTHER");
        all.push(other);
        let start = all[0].began().unwrap();
        let session = |again| Session::new(&all, "DARC-WAG", start, again);
        let band = session(Again::Band);
        assert_eq!(band.contacts().len(), 4);
        assert_eq!(band.next_number(), 5);
        assert!(band.earlier("q1abc", "20 m", ModeGroup::Data).is_some());
        assert!(band.earlier("Q2XYZ", "20 m", ModeGroup::Phone).is_none());
        let both = session(Again::BandAndMode);
        assert!(both.earlier("Q1ABC", "20 m", ModeGroup::Data).is_none());
        assert!(
            session(Again::Never)
                .earlier("Q2XYZ", "2 m", ModeGroup::Cw)
                .is_some()
        );
        let tally = band.tally(start + 3600);
        assert_eq!((tally.contacts, tally.twice), (3, 1));
        assert_eq!((tally.bands["20 m"], tally.bands["40 m"]), (1, 2));
        // The first one was exactly an hour ago.
        assert_eq!(tally.rates, (12, 2));
        assert_eq!(both.tally(start).contacts, 4);
        assert_eq!(session(Again::Never).tally(start).contacts, 2);
        assert_eq!(Session::new(&[], "X", 0, Again::Band).next_number(), 1);
    }

    #[test]
    fn writes_down_exchanges() {
        let mut c = Contact::default();
        send(&mut c, "# f10", 7);
        assert_eq!((c.get("STX"), c.get("STX_STRING")), ("7", "007 F10"));
        let mut c = Contact::default();
        send(&mut c, "14", 7);
        assert_eq!((c.get("STX"), c.get("STX_STRING")), ("", "14"));
        for (heard, report, number, text) in [
            ("023", "", "23", "023"),
            ("59 023", "59", "23", "023"),
            ("599 f10", "599", "", "F10"),
            ("59", "", "59", "59"),
            ("12 b 71 ct", "12", "71", "B 71 CT"),
            ("a 3 4", "", "", "A 3 4"),
        ] {
            let mut c = Contact::default();
            receive(&mut c, heard);
            let found = (c.get("RST_RCVD"), c.get("SRX"), c.get("SRX_STRING"));
            assert_eq!(found, (report, number, text), "{heard}");
        }
    }
}
