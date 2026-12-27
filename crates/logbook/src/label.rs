// SPDX-License-Identifier: MPL-2.0

//! Labels for QSL cards that come from a print shop: which contacts belong on one, and in which order a bureau wants the
//! cards.

use std::collections::BTreeMap;

use crate::activity::home;
use crate::{Contact, is_call};

/// One label with the contacts of one station.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// The callsign that was worked.
    pub call: String,
    /// To whom the card goes instead, or empty.
    pub via: String,
    /// Places in the list that was given.
    pub contacts: Vec<usize>,
}

/// A sheet of labels, with sizes in millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub name: &'static str,
    pub page: (f32, f32),
    pub columns: usize,
    pub rows: usize,
    pub label: (f32, f32),
    /// From the left and from the top to the first label.
    pub margin: (f32, f32),
    /// From one label to the next.
    pub step: (f32, f32),
}

const A4: (f32, f32) = (210.0, 297.0);
const LETTER: (f32, f32) = (215.9, 279.4);

/// The common ones. Other makers have the same sizes under other names.
pub const SHEETS: [Sheet; 4] = [
    Sheet {
        name: "Avery L7160, 21 labels",
        page: A4,
        columns: 3,
        rows: 7,
        label: (63.5, 38.1),
        margin: (7.25, 15.15),
        step: (66.0, 38.1),
    },
    Sheet {
        name: "Avery L7159, 24 labels",
        page: A4,
        columns: 3,
        rows: 8,
        label: (63.5, 33.9),
        margin: (7.25, 12.9),
        step: (66.0, 33.9),
    },
    Sheet {
        name: "Avery L7163, 14 labels",
        page: A4,
        columns: 2,
        rows: 7,
        label: (99.1, 38.1),
        margin: (4.65, 15.15),
        step: (101.6, 38.1),
    },
    Sheet {
        name: "Avery 5160, 30 labels",
        page: LETTER,
        columns: 3,
        rows: 10,
        label: (66.675, 25.4),
        margin: (4.7625, 12.7),
        step: (69.85, 25.4),
    },
];

impl Sheet {
    pub fn count(&self) -> usize {
        self.columns * self.rows
    }

    /// How many contacts fit on one label, below the line with the callsign and that with the names of the columns.
    pub fn lines(&self) -> usize {
        ((self.label.1 - 15.0) / 3.6) as usize
    }
}

/// The letters in front by which bureaus sort: `DL` for DL1ABC, `9A` for 9A1ABC, `E7` for E71AB.
pub fn prefix(call: &str) -> String {
    let call = home(call).to_uppercase();
    let letters = call.bytes().take_while(u8::is_ascii_alphabetic).count();
    let digits = call.bytes().skip(letters);
    let digits = digits.take_while(u8::is_ascii_digit).count();
    let length = match (letters, digits) {
        (0, _) => 2,
        // Countries such as E7, S5 and T7 have a digit in their prefix, and another one behind it.
        (1, 2) => 2,
        (letters, _) => letters,
    };
    call.get(..length).unwrap_or(&call).into()
}

/// The callsign that is in the field for the way of the card, which can also say `via bureau`.
fn manager(contact: &Contact) -> String {
    let text = contact.get("QSL_VIA").to_uppercase();
    let words = text.split([' ', ',', ';', ':', '(', ')']);
    words
        .map(str::trim)
        .find(|w| is_call(w))
        .unwrap_or("")
        .into()
}

/// Puts the contacts on labels, in the order in which a bureau wants the cards: by country, then by callsign. A station
/// gets one card for all its contacts, or more if they do not fit on one label.
pub fn sort(contacts: &[Contact], lines: usize) -> Vec<Label> {
    let mut stations: BTreeMap<(String, String, String), Vec<usize>> = BTreeMap::new();
    for (i, c) in contacts.iter().enumerate() {
        let (call, via) = (c.get("CALL").to_uppercase(), manager(c));
        let to = if via.is_empty() { &call } else { &via };
        let key = (prefix(to), home(to).to_string(), call);
        stations.entry(key).or_default().push(i);
    }
    let mut labels = Vec::new();
    for ((_, to, call), mut places) in stations {
        places.sort_by_key(|i| contacts[*i].began());
        let via = match to == home(&call) {
            true => String::new(),
            false => to,
        };
        for contacts in places.chunks(lines.max(1)) {
            labels.push(Label {
                call: call.clone(),
                via: via.clone(),
                contacts: contacts.into(),
            });
        }
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_prefixes() {
        for (call, wanted) in [
            ("DL1ABC", "DL"),
            ("9A1ABC", "9A"),
            ("E71AB", "E7"),
            ("W1AW", "W"),
            ("W1AW/4", "W"),
            ("EA8/DL1ABC/P", "DL"),
            ("TA100A", "TA"),
            ("4X4XX", "4X"),
            ("A", "A"),
            ("", ""),
        ] {
            assert_eq!(prefix(call), wanted, "{call}");
        }
    }

    #[test]
    fn sorts_for_the_bureau() {
        let contact = |call: &str, via: &str, time: &str| {
            let mut c = Contact::default();
            c.set("CALL", call);
            c.set("QSL_VIA", via);
            c.set("QSO_DATE", "20261224");
            c.set("TIME_ON", time);
            c
        };
        let all = [
            contact("TA1AA", "", "1000"),
            contact("DL1ABC", "", "1100"),
            contact("DL1ABC", "", "1000"),
            contact("9A1AA", "", "1000"),
            contact("3D2ZZ", "via DL0ZZ (bureau)", "1000"),
            contact("dl1abc", "bureau", "1200"),
        ];
        let labels = sort(&all, 2);
        let found: Vec<_> = labels
            .iter()
            .map(|l| (l.call.as_str(), l.via.as_str(), l.contacts.as_slice()))
            .collect();
        let expected: [(_, _, &[usize]); 5] = [
            ("9A1AA", "", &[3]),
            ("3D2ZZ", "DL0ZZ", &[4]),
            ("DL1ABC", "", &[2, 1]),
            ("DL1ABC", "", &[5]),
            ("TA1AA", "", &[0]),
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn sheets_fit_on_their_pages() {
        for s in SHEETS {
            let end = |margin: f32, step: f32, count: usize, size: f32| {
                margin + step * (count - 1) as f32 + size
            };
            let across = end(s.margin.0, s.step.0, s.columns, s.label.0);
            let down = end(s.margin.1, s.step.1, s.rows, s.label.1);
            // The same space on both sides, within half a millimetre.
            assert!((s.page.0 - across - s.margin.0).abs() < 0.5, "{}", s.name);
            assert!((s.page.1 - down - s.margin.1).abs() < 0.5, "{}", s.name);
            assert!(s.name.contains(&s.count().to_string()));
            assert!(s.lines() >= 2);
        }
    }
}
