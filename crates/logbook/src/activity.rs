// SPDX-License-Identifier: MPL-2.0

//! Files for the programs that people leave the house for: Parks on the Air, Summits on the Air and World Wide Flora and
//! Fauna.

use std::collections::BTreeMap;

use crate::adif;
use crate::cabrillo::plain;
use crate::{Activity, Contact};

/// One file to upload.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub name: String,
    pub text: String,
    /// How many lines with a contact are in it.
    pub contacts: usize,
}

/// A callsign or a reference as a part of a file name.
fn named(text: &str) -> String {
    let fits = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let letters = text.chars().map(|c| if fits(c) { c } else { '-' });
    letters.collect()
}

/// The files for one of them. `own` is the callsign for contacts without one. `created` is the time as `20261224 040610`.
pub fn files(
    activity: Activity,
    contacts: &[Contact],
    own: &str,
    version: &str,
    created: &str,
) -> Result<Vec<File>, String> {
    let files = match activity {
        Activity::Pota | Activity::Wwff => adif_files(activity, contacts, own, version, created),
        Activity::Sota => summits(contacts, own),
        Activity::Iota => return Err("IOTA takes no files, only Club Log and LoTW".into()),
    };
    if files.is_empty() {
        let (theirs, mine) = activity.fields();
        let (theirs, mine) = (crate::fields::label(theirs), crate::fields::label(mine));
        return Err(match activity {
            Activity::Sota => format!("No contact has \"{mine}\" or \"{theirs}\""),
            _ => format!("No contact has \"{mine}\""),
        });
    }
    Ok(files)
}

fn station<'a>(contact: &'a Contact, own: &'a str) -> &'a str {
    match contact.get("STATION_CALLSIGN") {
        "" => own,
        call => call,
    }
}

/// One for each own callsign and reference, for WWFF also for each day.
fn adif_files(
    activity: Activity,
    contacts: &[Contact],
    own: &str,
    version: &str,
    created: &str,
) -> Vec<File> {
    let mut groups: BTreeMap<(String, String, String), Vec<Contact>> = BTreeMap::new();
    for c in contacts {
        let call = station(c, own).to_uppercase();
        let day = match activity {
            Activity::Wwff => c.get("QSO_DATE").to_string(),
            _ => String::new(),
        };
        for reference in c.own_references(activity) {
            // Only what the others ask for: notes and names stay at home.
            let mut entry = Contact::default();
            for name in [
                "CALL", "QSO_DATE", "TIME_ON", "BAND", "FREQ", "MODE", "SUBMODE", "OPERATOR",
                "RST_SENT", "RST_RCVD", "MY_STATE",
            ] {
                entry.set(name, c.get(name));
            }
            if c.get("BAND").is_empty() {
                entry.set("BAND", &c.band().replace(' ', ""));
            }
            entry.set("STATION_CALLSIGN", &call);
            if entry.get("OPERATOR").is_empty() {
                entry.set("OPERATOR", home(&call));
            }
            entry.set("MY_SIG", activity.label());
            entry.set("MY_SIG_INFO", &reference);
            let mut entries = Vec::new();
            // From park to park: one line for each park of the other station.
            for theirs in c.references(activity) {
                let mut entry = entry.clone();
                entry.set("SIG", activity.label());
                entry.set("SIG_INFO", &theirs);
                entries.push(entry);
            }
            if entries.is_empty() {
                entries.push(entry);
            }
            let key = (call.clone(), reference, day.clone());
            groups.entry(key).or_default().extend(entries);
        }
    }
    let file = |((call, reference, day), mut entries): ((String, String, String), Vec<Contact>)| {
        entries.sort_by_key(|c| c.began());
        let day = match day.as_str() {
            "" => entries[0].get("QSO_DATE"),
            day => day,
        };
        let (call, reference) = (named(&call), named(&reference));
        File {
            name: format!("{call}@{reference} {day}.adi"),
            text: adif::export(&entries, version, created),
            contacts: entries.len(),
        }
    };
    groups.into_iter().map(file).collect()
}

/// The callsign without what stands before or behind it, such as `Q1ABC` for `DL/Q1ABC/P`.
pub fn home(call: &str) -> &str {
    let has_digit = |part: &&str| part.bytes().any(|b| b.is_ascii_digit());
    let parts = call.split('/').filter(has_digit);
    // Of parts with the same length the first one.
    let longest = parts.reduce(|a, b| if b.len() > a.len() { b } else { a });
    longest.unwrap_or(call)
}

/// Lines with commas, version 2. Contacts from a summit are in one file, those with a summit from elsewhere in another.
fn summits(contacts: &[Contact], own: &str) -> Vec<File> {
    let mut sorted: Vec<&Contact> = contacts.iter().collect();
    sorted.sort_by_key(|c| c.began());
    let (mut from, mut with) = (Vec::new(), Vec::new());
    for c in sorted {
        let (mine, theirs) = (
            c.own_references(Activity::Sota),
            c.references(Activity::Sota),
        );
        let theirs = theirs.first().map_or("", String::as_str);
        match mine.first() {
            Some(mine) => from.push(summit_line(c, own, mine, theirs)),
            None if !theirs.is_empty() => with.push(summit_line(c, own, "", theirs)),
            None => {}
        }
    }
    let call = named(&own.to_uppercase());
    let file = |(lines, name): (Vec<String>, &str)| File {
        name: format!("{call} SOTA {name}.csv"),
        contacts: lines.len(),
        text: lines.concat(),
    };
    let both = [(from, "activator"), (with, "chaser")].into_iter();
    both.filter(|f| !f.0.is_empty()).map(file).collect()
}

fn summit_line(c: &Contact, own: &str, mine: &str, theirs: &str) -> String {
    let date = c.get("QSO_DATE");
    let date = match date.len() {
        8 => format!("{}/{}/{}", &date[6..], &date[4..6], &date[..4]),
        _ => String::new(),
    };
    let band = match c.sent_frequency().or_else(|| c.frequency()) {
        Some(hz) => format!("{:.3}MHz", hz / 1e6),
        None => {
            let band = c.band().replace(' ', "");
            let start = crate::contact::BANDS.iter().find(|b| b.0 == band);
            start.map_or(String::new(), |b| format!("{}MHz", b.1))
        }
    };
    let mode = match c.plain_mode() {
        "CW" => "CW",
        "SSB" => "SSB",
        "FM" => "FM",
        "AM" => "AM",
        "DIGITALVOICE" => "DV",
        "" => "OTHER",
        _ => "DATA",
    };
    let comment = plain(c.get("COMMENT"));
    let cells = [
        "V2",
        &station(c, own).to_uppercase(),
        mine,
        &date,
        &c.time().replace(':', ""),
        &band,
        mode,
        &c.get("CALL").to_uppercase(),
        theirs,
        &comment,
    ];
    let cell = |text: &&str| match text.contains([',', '"']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text.to_string(),
    };
    cells.iter().map(cell).collect::<Vec<_>>().join(",") + "\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(call: &str, more: &[(&str, &str)]) -> Contact {
        let mut c = Contact::default();
        c.set("CALL", call);
        c.set("QSO_DATE", "20261224");
        c.set("TIME_ON", "214730");
        c.set_frequency(14.285e6);
        c.set_mode("USB");
        c.set("NOTES", "private");
        for (name, text) in more {
            c.set(name, text);
        }
        c
    }

    fn make(activity: Activity, contacts: &[Contact]) -> Result<Vec<File>, String> {
        files(activity, contacts, "n0call/p", "1.0", "20261224 040610")
    }

    #[test]
    fn makes_a_file_for_each_park() {
        let all = [
            contact("Q1ABC", &[("MY_POTA_REF", "XX-0001,XX-0002")]),
            contact(
                "Q2XYZ",
                &[
                    ("MY_SIG", "pota"),
                    ("MY_SIG_INFO", "XX-0001"),
                    ("POTA_REF", "XX-0008,XX-0009"),
                    ("MY_STATE", "CA"),
                ],
            ),
            contact("Q3DEF", &[]),
        ];
        let files = make(Activity::Pota, &all).unwrap();
        let names: Vec<_> = files
            .iter()
            .map(|f| (f.name.as_str(), f.contacts))
            .collect();
        assert_eq!(
            names,
            [
                ("N0CALL-P@XX-0001 20261224.adi", 3),
                ("N0CALL-P@XX-0002 20261224.adi", 1),
            ]
        );
        let read = adif::read(files[0].text.as_bytes()).unwrap();
        assert_eq!(read[0]["STATION_CALLSIGN"], "N0CALL/P");
        assert_eq!(read[0]["OPERATOR"], "N0CALL");
        assert_eq!(read[0]["MY_SIG_INFO"], "XX-0001");
        assert_eq!(read[0]["BAND"], "20m");
        assert_eq!(read[2]["SIG_INFO"], "XX-0009");
        assert_eq!(read[2]["MY_STATE"], "CA");
        assert!(!files[0].text.contains("private"));
        assert!(
            make(Activity::Pota, &all[2..])
                .unwrap_err()
                .contains("No contact")
        );
        assert!(make(Activity::Iota, &all).is_err());
    }

    #[test]
    fn makes_a_file_for_each_day_in_nature() {
        let own = ("MY_WWFF_REF", "XXFF-0001");
        let all = [
            contact("Q1ABC", &[own]),
            contact(
                "Q2XYZ",
                &[own, ("QSO_DATE", "20261225"), ("WWFF_REF", "YYFF-0002")],
            ),
        ];
        let files = make(Activity::Wwff, &all).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[1].name, "N0CALL-P@XXFF-0001 20261225.adi");
        assert!(files[1].text.contains("YYFF-0002"));
    }

    #[test]
    fn writes_lines_for_summits() {
        let all = [
            contact(
                "Q2XYZ",
                &[("SOTA_REF", "XX/YY-002"), ("COMMENT", "Good, \"loud\"")],
            ),
            contact(
                "q1abc",
                &[
                    ("MY_SOTA_REF", "XX/YY-001"),
                    ("STATION_CALLSIGN", "N0CALL"),
                    ("TIME_ON", "0815"),
                ],
            ),
            contact("Q3DEF", &[]),
        ];
        let files = make(Activity::Sota, &all).unwrap();
        assert_eq!(files[0].name, "N0CALL-P SOTA activator.csv");
        assert_eq!(
            files[0].text,
            "V2,N0CALL,XX/YY-001,24/12/2026,0815,14.285MHz,SSB,Q1ABC,,\r\n"
        );
        assert_eq!(
            files[1].text,
            "V2,N0CALL/P,,24/12/2026,2147,14.285MHz,SSB,Q2XYZ,XX/YY-002,\"Good, \"\"loud\"\"\"\r\n"
        );
    }

    #[test]
    fn finds_the_home_callsign() {
        for (call, wanted) in [
            ("DL/Q1ABC/P", "Q1ABC"),
            ("Q1ABC", "Q1ABC"),
            ("9A/Q1ABC/QRP", "Q1ABC"),
            ("Q1ABC/4", "Q1ABC"),
            ("ABC", "ABC"),
        ] {
            assert_eq!(home(call), wanted);
        }
    }
}
