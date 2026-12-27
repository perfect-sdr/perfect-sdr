// SPDX-License-Identifier: MPL-2.0

//! A logbook that is written to a file, deleted and read again is the same, with every contact and every field.

use perfect_sdr_logbook::{Contact, Fields, adif, fields};

/// Something that fits into the field and comes with difficult letters if it may have any.
fn value(name: &str, number: usize) -> Option<String> {
    let texts = [
        "Jörg from Ağrı, 73 & \"88\" 'gl'",
        "<CALL:5>Q1ABC <EOR> is only a comment",
        "First line\r\nand second line",
        "<EOH>",
        "短波 📻 ]]> &amp; <b>",
        "  not trimmed inside  a  b",
        "14",
        "3.5",
        "Y",
        "20261224",
        "2146",
        "JO40",
        "EU-001",
        "20m",
        "CW",
        "DE-0001",
        "N050 06.123",
    ];
    (0..texts.len())
        .map(|i| texts[(i + number) % texts.len()].trim())
        .find(|text| fields::check(name, text).is_ok())
        .map(String::from)
}

fn logbook() -> Vec<Contact> {
    let all: Vec<&str> = fields::fields().iter().map(|f| f.name).collect();
    (0..200)
        .map(|n| {
            let mut contact = Contact::default();
            for (i, name) in all.iter().enumerate() {
                // Fields that say the same twice are put together when a file is read.
                if (i + n) % 4 == 0
                    && !name.ends_with("_INTL")
                    && let Some(value) = value(name, n + i)
                {
                    contact.set(name, &value);
                }
            }
            contact.set("CALL", &format!("Q{}ABC", n % 10));
            contact.set("QSO_DATE", &format!("202612{:02}", n % 28 + 1));
            contact.set(
                "TIME_ON",
                &format!("{:02}{:02}{:02}", n % 24, n % 60, n % 59),
            );
            contact.set("BAND", ["20m", "2m", "70cm"][n % 3]);
            contact.set("MODE", ["CW", "SSB", "FT8"][n % 3]);
            contact.set("SUBMODE", "");
            contact.set("APP_PERFECTSDR_NOTE", "Mine: ğüşıöç");
            contact.set("MY_SHACK", "Balcony <3");
            contact
        })
        .collect()
}

#[test]
fn everything_comes_back() {
    // What a file of another program became when it was read for the first time.
    let first = adif::export(&logbook(), "1", "20261224 040610");
    let none = || std::iter::empty::<&Fields>();
    let log = adif::import(first.as_bytes(), none()).unwrap();
    assert_eq!((log.contacts.len(), log.known, log.incomplete), (200, 0, 0));
    for (kind, file) in [
        ("ADI", adif::export(&log.contacts, "1", "20261224 040610")),
        (
            "ADX",
            adif::export_xml(&log.contacts, "1", "20261224 040610"),
        ),
    ] {
        let back = adif::import(file.as_bytes(), none()).unwrap();
        assert_eq!(back.contacts.len(), log.contacts.len(), "{kind}");
        for (a, b) in log.contacts.iter().zip(&back.contacts) {
            for name in a.fields.keys().chain(b.fields.keys()) {
                assert_eq!(a.get(name), b.get(name), "{kind}: {name}");
            }
        }
        // Reading it once more adds nothing.
        let again = adif::import(file.as_bytes(), log.contacts.iter().map(|c| &c.fields)).unwrap();
        assert_eq!((again.contacts.len(), again.known), (0, 200), "{kind}");
    }
}

#[test]
fn a_contact_without_a_date_is_left_out_and_told() {
    let file = "<EOH><CALL:5>Q1ABC <BAND:3>20m <EOR><CALL:5>Q1ABC <QSO_DATE:0> <EOR><CALL:5>Q1ABC <QSO_DATE:8>00000000 \
                <EOR><CALL:5>Q1ABC <QSO_DATE:8>20261224 <EOR>";
    let read = adif::import(file.as_bytes(), std::iter::empty::<&Fields>()).unwrap();
    assert_eq!((read.contacts.len(), read.incomplete), (1, 3));
    assert_eq!(read.contacts[0].date(), "2026-12-24");
}
