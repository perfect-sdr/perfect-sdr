// SPDX-License-Identifier: MPL-2.0

//! Tables as text with commas between the values, which spreadsheets read and write.

use std::collections::BTreeSet;

use crate::{Contact, Fields};

/// Splits a text into its lines and values. What is between is found out from the first ones.
pub fn read(text: &str) -> Vec<Vec<String>> {
    let count = |c: char| {
        let some = text.lines().take(5).map(|l| l.matches(c).count());
        some.max().unwrap_or(0)
    };
    let between = [',', ';', '\t', '|']
        .into_iter()
        .max_by_key(|c| (count(*c), *c == ','));
    let between = between.unwrap_or(',');
    let (mut lines, mut line, mut value) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '"' if quoted && letters.peek() == Some(&'"') => {
                value.push('"');
                letters.next();
            }
            '"' if quoted => quoted = false,
            '"' if value.is_empty() => quoted = true,
            c if quoted => value.push(c),
            c if c == between => line.push(std::mem::take(&mut value)),
            '\r' => {}
            '\n' => {
                line.push(std::mem::take(&mut value));
                lines.push(std::mem::take(&mut line));
            }
            c => value.push(c),
        }
    }
    line.push(value);
    lines.push(line);
    lines.retain(|l| l.iter().any(|v| !v.trim().is_empty()));
    lines
}

/// One value, in quotes if it would be read wrongly without.
fn written(value: &str) -> String {
    match value.contains(['"', ',', ';', '\t', '\n', '\r']) {
        true => format!("\"{}\"", value.replace('"', "\"\"")),
        false => value.into(),
    }
}

/// These come first, because people look for them there.
const FIRST: [&str; 12] = [
    "QSO_DATE",
    "TIME_ON",
    "CALL",
    "BAND",
    "FREQ",
    "MODE",
    "SUBMODE",
    "RST_SENT",
    "RST_RCVD",
    "NAME",
    "QTH",
    "GRIDSQUARE",
];

/// Writes contacts with a column for each field that one of them has, named as in ADIF.
pub fn write<'a>(contacts: impl IntoIterator<Item = &'a Contact>) -> String {
    let contacts: Vec<&Contact> = contacts.into_iter().collect();
    let all: BTreeSet<&str> = contacts
        .iter()
        .flat_map(|c| c.fields.keys().map(String::as_str))
        .collect();
    let first = FIRST.into_iter().filter(|n| all.contains(n));
    let others = all.iter().copied().filter(|n| !FIRST.contains(n));
    let names: Vec<&str> = first.chain(others).collect();
    // Without the mark at the start a spreadsheet takes the letters for old ones.
    let mut text = format!("\u{feff}{}\r\n", names.join(","));
    for contact in contacts {
        let values = names.iter().map(|n| written(contact.get(n)));
        text += &values.collect::<Vec<_>>().join(",");
        text += "\r\n";
    }
    text
}

/// What the columns of other programs are called, in capital letters.
const NAMES: [(&str, &str); 44] = [
    ("CALLSIGN", "CALL"),
    ("STATION", "CALL"),
    ("DATE", "QSO_DATE"),
    ("QSO DATE", "QSO_DATE"),
    ("START DATE", "QSO_DATE"),
    ("DATE ON", "QSO_DATE"),
    ("TIME", "TIME_ON"),
    ("UTC", "TIME_ON"),
    ("TIME ON", "TIME_ON"),
    ("START", "TIME_ON"),
    ("START TIME", "TIME_ON"),
    ("TIME OFF", "TIME_OFF"),
    ("END", "TIME_OFF"),
    ("END TIME", "TIME_OFF"),
    ("FREQUENCY", "FREQ"),
    ("MHZ", "FREQ"),
    ("SENT", "RST_SENT"),
    ("RST SENT", "RST_SENT"),
    ("RCVD", "RST_RCVD"),
    ("RECEIVED", "RST_RCVD"),
    ("RST RCVD", "RST_RCVD"),
    ("RST RECEIVED", "RST_RCVD"),
    ("GRID", "GRIDSQUARE"),
    ("LOCATOR", "GRIDSQUARE"),
    ("GRID SQUARE", "GRIDSQUARE"),
    ("QTH LOCATOR", "GRIDSQUARE"),
    ("SATELLITE", "SAT_NAME"),
    ("POWER", "TX_PWR"),
    ("REMARKS", "COMMENT"),
    ("COMMENTS", "COMMENT"),
    ("NOTE", "NOTES"),
    ("CITY", "QTH"),
    ("CONTINENT", "CONT"),
    ("CQ ZONE", "CQZ"),
    ("ITU ZONE", "ITUZ"),
    ("COUNTY", "CNTY"),
    ("OWN CALLSIGN", "STATION_CALLSIGN"),
    ("QSL SENT", "QSL_SENT"),
    ("QSL RCVD", "QSL_RCVD"),
    ("LOTW SENT", "LOTW_QSL_SENT"),
    ("LOTW RCVD", "LOTW_QSL_RCVD"),
    ("EQSL SENT", "EQSL_QSL_SENT"),
    ("EQSL RCVD", "EQSL_QSL_RCVD"),
    ("SUB MODE", "SUBMODE"),
];

/// The ADIF name of a column.
fn name_of(column: &str) -> Option<String> {
    let bare = crate::capitals(column.trim().trim_start_matches('\u{feff}'));
    let bare = bare.strip_prefix("COL_").unwrap_or(&bare).to_string();
    let lined = bare.replace([' ', '-'], "_");
    // Ham Radio Deluxe has ten fields for whatever one likes. ADIF keeps such names for itself.
    if let Some(number) = lined.strip_prefix("USERDEF") {
        return Some(format!("USER_DEFINED_{number}"));
    }
    if crate::fields::field(&lined).is_some() {
        return Some(lined);
    }
    let spaced = bare.replace(['_', '-', '.'], " ");
    if let Some(name) = NAMES.iter().find(|n| n.0 == spaced) {
        return Some(name.1.into());
    }
    let label = |f: &&crate::fields::Field| crate::capitals(f.label) == bare;
    if let Some(field) = crate::fields::fields().iter().find(label) {
        return Some(field.name.into());
    }
    match lined.starts_with("APP_") {
        true => Some(lined),
        false => crate::fields::own_name(&bare).ok(),
    }
}

/// Lines with the names of the columns above them. Nothing if there is none for the callsign.
pub fn contacts(lines: Vec<Vec<String>>) -> Option<Vec<Fields>> {
    let mut lines = lines.into_iter();
    // A few lines with a title may stand above.
    let names = lines.by_ref().take(10).find_map(|line| {
        let names: Vec<_> = line.iter().map(|c| name_of(c)).collect();
        let has = |name: &str| names.iter().flatten().any(|n| n == name);
        (has("CALL") && names.len() > 1).then_some(names)
    })?;
    let read = |line: Vec<String>| {
        let mut fields = Fields::new();
        for (name, value) in names.iter().zip(line) {
            let value = value.trim();
            if let Some(name) = name.as_ref().filter(|_| !value.is_empty()) {
                fields.entry(name.clone()).or_insert(value.into());
            }
        }
        fields
    };
    Some(lines.map(read).filter(|f| !f.is_empty()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        let mut c = Contact::default();
        for (name, value) in [
            ("CALL", "Q1ABC"),
            ("QSO_DATE", "20261224"),
            ("NAME", "Jörg, \"Jo\""),
            ("NOTES", "one\ntwo;three"),
            ("CLUB_NUMBER", "17"),
        ] {
            c.set(name, value);
        }
        let mut other = Contact::default();
        other.set("CALL", "Q2ABC");
        let text = write([&c, &other]);
        assert!(
            text.starts_with("\u{feff}QSO_DATE,CALL,NAME,CLUB_NUMBER,NOTES\r\n"),
            "{text}"
        );
        assert_eq!(contacts(read(&text)).unwrap(), [c.fields, other.fields]);
    }

    #[test]
    fn knows_what_others_call_the_columns() {
        let text = "My log\nCallsign;Date;Time on;MHz;Sent;Rcvd;Locator;Club number\n\
                    Q1ABC;24.12.2026;21:47;14,2;59;57;JO40;17\n;;;;;;;\n";
        let found = contacts(read(text)).unwrap();
        assert_eq!(found.len(), 1);
        for (name, value) in [
            ("CALL", "Q1ABC"),
            ("FREQ", "14,2"),
            ("RST_RCVD", "57"),
            ("GRIDSQUARE", "JO40"),
            ("CLUB_NUMBER", "17"),
        ] {
            assert_eq!(
                found[0].get(name).map(String::as_str),
                Some(value),
                "{name}"
            );
        }
        assert_eq!(contacts(read("a,b\n1,2")), None);
        assert_eq!(contacts(read("")), None);
    }
}
