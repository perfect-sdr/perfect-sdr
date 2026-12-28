// SPDX-License-Identifier: MPL-2.0

//! ADIF files, the common format of logbooks (<https://adif.org>), in both forms.
//!
//! In a file with the ending `.adi` a field is `<NAME:LENGTH>text`. One with the ending `.adx` is XML. The first form is meant for ASCII. Many programs write other letters anyway, some count
//! them as letters and some as bytes, so the reader finds out which.

use std::collections::BTreeSet;

use crate::fields::{field, is_own, mode_of};
use crate::{Contact, Fields, Known};

/// The version of ADIF that is written.
const VERSION: &str = "3.1.6";

/// What was found in a file.
#[derive(Debug, Default, PartialEq)]
pub struct Import {
    pub contacts: Vec<Contact>,
    /// Entries that are in the logbook already, or twice in the file.
    pub known: usize,
    /// Entries without a callsign or a date.
    pub incomplete: usize,
}

/// Reads the contacts that are not in the logbook yet.
pub fn import<'a>(
    file: &[u8],
    logbook: impl IntoIterator<Item = &'a Fields>,
) -> Result<Import, String> {
    let mut known = Known::new(logbook.into_iter().map(|fields| ("", fields)));
    let mut result = Import::default();
    for fields in read(file)? {
        let contact = Contact { fields };
        if contact.check().is_err() {
            result.incomplete += 1;
        } else if known.find(&contact, 0).is_none() {
            known.add("", &contact);
            result.contacts.push(contact);
        } else {
            result.known += 1;
        }
    }
    Ok(result)
}

/// All entries of a file, also those that are in no logbook yet or have no callsign.
pub fn read(file: &[u8]) -> Result<Vec<Fields>, String> {
    let mut entries = entries(&letters(file))?;
    entries.iter_mut().for_each(modernize);
    Ok(entries)
}

/// Fields of older versions, and of the form with XML, become those that the logbook keeps.
pub(crate) fn modernize(fields: &mut Fields) {
    // The form with XML keeps letters that are not in English in a field of their own.
    let more: Vec<String> = fields
        .keys()
        .filter(|name| name.ends_with("_INTL") && field(name).is_some())
        .cloned()
        .collect();
    for name in more {
        if let Some(text) = fields.remove(&name) {
            fields.insert(name.trim_end_matches("_INTL").into(), text);
        }
    }
    // What was a mode of its own in older versions.
    let mode = fields.get("MODE").cloned().unwrap_or_default();
    if let Some(general) = mode_of(&mode) {
        fields.entry("SUBMODE".into()).or_insert(mode);
        fields.insert("MODE".into(), general.into());
    }
}

/// The program that wrote the file, if it says so.
pub(crate) fn program(text: &str) -> Option<String> {
    if text.trim_start().starts_with("<?xml") {
        let start = find(text, "<programid>")? + "<programid>".len();
        return Some(text[start..].split('<').next()?.to_string());
    }
    let head = &text[..find(text, "<eoh>")?];
    let start = find(head, "<programid:")?;
    let (length, rest) = head[start + 11..].split_once('>')?;
    let length = length.split(':').next()?.trim().parse().ok()?;
    Some(rest[..value_end(rest, length)].to_string())
}

/// The text of a file, with whatever letters it was written.
pub(crate) fn letters(file: &[u8]) -> String {
    let wide = |file: &[u8], read: fn([u8; 2]) -> u16| {
        let pairs = file.as_chunks().0.iter().map(|b| read(*b));
        String::from_utf16_lossy(&pairs.collect::<Vec<_>>())
    };
    match file {
        [0xef, 0xbb, 0xbf, rest @ ..] => letters(rest),
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        file => match std::str::from_utf8(file) {
            Ok(text) => text.to_string(),
            // Older programs on Windows. Every byte is a letter there.
            Err(_) => file.iter().map(|b| char::from(*b)).collect(),
        },
    }
}

/// As it is kept, whatever another program wrote.
fn tidy(name: &str, value: &str) -> String {
    let value = value.trim();
    match name {
        "CALL" | "MODE" | "SUBMODE" | "QSL_SENT" | "QSL_RCVD" | "PROP_MODE" => value.to_uppercase(),
        "BAND" | "BAND_RX" => value.to_lowercase(),
        _ => value.to_string(),
    }
}

fn read_xml(text: &str) -> Result<Vec<Fields>, String> {
    let document =
        roxmltree::Document::parse(text).map_err(|e| format!("The ADIF file is damaged: {e}"))?;
    let is = |node: &roxmltree::Node, name: &str| node.tag_name().name().eq_ignore_ascii_case(name);
    let mut records = document.root_element().children();
    let records = records.find(|n| is(n, "RECORDS"));
    let records = records.ok_or("There are no contacts in this ADIF file")?;
    let read = |record: roxmltree::Node| {
        let mut fields = Fields::new();
        for node in record.children().filter(|n| n.is_element()) {
            let attribute = |name: &str| node.attribute(name).unwrap_or_default().to_uppercase();
            let name = match node.tag_name().name().to_uppercase().as_str() {
                "USERDEF" => attribute("FIELDNAME"),
                "APP" => format!("APP_{}_{}", attribute("PROGRAMID"), attribute("FIELDNAME")),
                name => name.to_string(),
            };
            let value = tidy(&name, node.text().unwrap_or_default());
            if !name.is_empty() && !value.is_empty() {
                fields.insert(name, value);
            }
        }
        fields
    };
    let records = records.children().filter(|n| is(n, "RECORD"));
    Ok(records.map(read).filter(|f| !f.is_empty()).collect())
}

/// The entries of a file as they stand there.
pub(crate) fn entries(text: &str) -> Result<Vec<Fields>, String> {
    let start = text.trim_start();
    if start.starts_with("<?xml")
        || start
            .get(..4)
            .is_some_and(|t| t.eq_ignore_ascii_case("<adx"))
    {
        return read_xml(text);
    }
    // Only a file that starts with a field has no header.
    let mut rest = text;
    if !rest.trim_start().starts_with('<') || find(rest, "<eoh>").is_some() {
        match find(rest, "<eoh>") {
            Some(end) => rest = &rest[end + 5..],
            None => return Err("This is not an ADIF file".into()),
        }
    }
    let mut entries = Vec::new();
    let mut fields = Fields::new();
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>').map(|e| start + e) else {
            break;
        };
        let tag = &rest[start + 1..end];
        let after = &rest[end + 1..];
        if tag.trim().eq_ignore_ascii_case("eor") {
            entries.push(std::mem::take(&mut fields));
            rest = after;
            continue;
        }
        let mut parts = tag.split(':');
        let name = parts.next().unwrap_or_default().trim().to_uppercase();
        let length = parts.next().and_then(|l| l.trim().parse::<usize>().ok());
        let Some(length) = length.filter(|_| !name.is_empty()) else {
            // Something else in angle brackets.
            rest = &rest[start + 1..];
            continue;
        };
        let end = value_end(after, length);
        let value = tidy(&name, &after[..end]);
        if !value.is_empty() {
            fields.insert(name, value);
        }
        rest = &after[end..];
    }
    // The last entry may have been cut off.
    if !fields.is_empty() {
        entries.push(fields);
    }
    Ok(entries)
}

/// Position of a tag, no matter how it is capitalised.
fn find(text: &str, tag: &str) -> Option<usize> {
    text.as_bytes()
        .windows(tag.len())
        .position(|w| w.eq_ignore_ascii_case(tag.as_bytes()))
}

/// Where a value of this length ends, in bytes.
fn value_end(text: &str, length: usize) -> usize {
    let letters = text
        .char_indices()
        .nth(length)
        .map_or(text.len(), |(i, _)| i);
    let bytes = length.min(text.len());
    // Behind the right end comes the next tag.
    let fits = |end: usize| {
        text.get(end..)
            .is_some_and(|rest| rest.trim_start().is_empty() || rest.trim_start().starts_with('<'))
    };
    if text.is_char_boundary(bytes) && (fits(bytes) || !fits(letters)) {
        bytes
    } else {
        letters
    }
}

/// What comes first in an entry, because people look for it there.
const FIRST: [&str; 6] = ["CALL", "QSO_DATE", "TIME_ON", "BAND", "FREQ", "MODE"];

fn sorted(contact: &Contact) -> impl Iterator<Item = (&String, &String)> {
    let first = FIRST
        .iter()
        .filter_map(|name| contact.fields.get_key_value(*name));
    let others = contact.fields.iter();
    first.chain(others.filter(|(name, _)| !FIRST.contains(&name.as_str())))
}

/// The fields that the person has added, which a file has to declare.
fn own_fields<'a>(contacts: &[&'a Contact]) -> BTreeSet<&'a str> {
    let names = contacts.iter().flat_map(|c| c.fields.keys());
    names.map(String::as_str).filter(|n| is_own(n)).collect()
}

/// Writes a complete file. `created` is the time as `20261224 040610`.
pub fn export<'a>(
    contacts: impl IntoIterator<Item = &'a Contact>,
    version: &str,
    created: &str,
) -> String {
    let contacts: Vec<&Contact> = contacts.into_iter().collect();
    let field = |name: &str, value: &str| format!("<{name}:{}>{value} ", value.len());
    let mut text = String::from("Logbook of Perfect SDR\n");
    for (name, value) in [
        ("ADIF_VER", VERSION),
        ("PROGRAMID", "Perfect SDR"),
        ("PROGRAMVERSION", version),
        ("CREATED_TIMESTAMP", created),
    ] {
        text += &format!("{}\n", field(name, value).trim_end());
    }
    for (i, name) in own_fields(&contacts).into_iter().enumerate() {
        text += &format!("<USERDEF{}:{}:S>{name}\n", i + 1, name.len());
    }
    text += "<EOH>\n\n";
    for contact in contacts {
        for (name, value) in sorted(contact) {
            text += &field(name, value);
        }
        text += "<EOR>\n";
    }
    text
}

/// The same as XML, for a file with the ending `.adx`.
pub fn export_xml<'a>(
    contacts: impl IntoIterator<Item = &'a Contact>,
    version: &str,
    created: &str,
) -> String {
    let contacts: Vec<&Contact> = contacts.into_iter().collect();
    let element = |name: &str, value: &str| format!("<{name}>{}</{name}>", escaped(value));
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ADX>\n<HEADER>\n");
    for (name, value) in [
        ("ADIF_VER", VERSION),
        ("PROGRAMID", "Perfect SDR"),
        ("PROGRAMVERSION", version),
        ("CREATED_TIMESTAMP", created),
    ] {
        text += &format!("{}\n", element(name, value));
    }
    // Any letter may be in them.
    for (i, name) in own_fields(&contacts).into_iter().enumerate() {
        let name = escaped(name);
        text += &format!(
            "<USERDEF FIELDID=\"{}\" TYPE=\"G\">{name}</USERDEF>\n",
            i + 1
        );
    }
    text += "</HEADER>\n<RECORDS>\n";
    for contact in contacts {
        text += "<RECORD>";
        for (name, value) in sorted(contact) {
            let all_letters = format!("{name}_INTL");
            text += &if let Some(app) = name.strip_prefix("APP_") {
                let (program, name) = app.split_once('_').unwrap_or((app, ""));
                format!(
                    "<APP PROGRAMID=\"{}\" FIELDNAME=\"{}\" TYPE=\"G\">{}</APP>",
                    escaped(program),
                    escaped(name),
                    escaped(value)
                )
            } else if is_own(name) {
                let (name, value) = (escaped(name), escaped(value));
                format!("<USERDEF FIELDNAME=\"{name}\">{value}</USERDEF>")
            } else if !value.is_ascii() && crate::fields::field(&all_letters).is_some() {
                element(&all_letters, value)
            } else {
                element(name, value)
            };
        }
        text += "</RECORD>\n";
    }
    text + "</RECORDS>\n</ADX>\n"
}

/// For XML, without letters that it does not allow.
pub(crate) fn escaped(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => result += "&amp;",
            '<' => result += "&lt;",
            '>' => result += "&gt;",
            '"' => result += "&quot;",
            '\r' => result += "&#13;",
            '\n' | '\t' => result.push(c),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => result.push(c),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn import_new(file: &[u8]) -> Import {
        import(file, []).unwrap()
    }

    #[test]
    fn reads_what_other_programs_write() {
        let file = b"Exported by something <3\r\n<adif_ver:5>3.1.0 <EOH>\r\n\
            <Call:6>dl0abc<QSO_DATE:8:D>20261223 <TIME_ON:6>221830<BAND:2>2M <MODE:2>FM<NAME:4>Anna\r\n\
            <COMMENT:9>a <b> & c <APP_X_ID:2>17 <NOTES:0> <eor>\r\n\
            <CALL:6>TA0ABC <QSO_DATE:8>20261223 <EOR>\n<CALL:3>BAD<EOR> <QSO_DATE:8>20261223<EOR>";
        let found = import_new(file);
        assert_eq!((found.contacts.len(), found.incomplete), (2, 2));
        let c = &found.contacts[0];
        assert_eq!(
            (c.get("CALL"), c.time(), c.band()),
            ("DL0ABC", "22:18".into(), "2 m".into())
        );
        assert_eq!((c.get("COMMENT"), c.get("APP_X_ID")), ("a <b> & c", "17"));
        assert!(!c.fields.contains_key("NOTES"));
    }

    #[test]
    fn finds_out_how_letters_were_counted() {
        for name in [
            "<NAME:5>Jörg",
            "<NAME:4>Jörg",
            "<NAME:4>Jörg ",
            "<NAME:5>Jörg\n",
        ] {
            let file = format!("<CALL:3>X1Y<QSO_DATE:8>20261223{name}<QTH:3>Ulm<EOR>");
            let found = import_new(file.as_bytes());
            assert_eq!(found.contacts[0].get("NAME"), "Jörg", "{name:?}");
            assert_eq!(found.contacts[0].get("QTH"), "Ulm", "{name:?}");
        }
        let old = b"<CALL:3>X1Y<QSO_DATE:8>20261223<NAME:4>J\xf6rg<EOR>";
        assert_eq!(import_new(old).contacts[0].get("NAME"), "Jörg");
    }

    #[test]
    fn brings_back_everything_it_wrote_and_nothing_twice() {
        let mut c = Contact::default();
        c.set("CALL", "TA0ABC");
        c.set("NAME", "Deniz Şahin");
        c.set("COMMENT", "two\nlines <EOR>");
        c.set_date("2026-12-23").unwrap();
        c.set_time("21:47:10").unwrap();
        c.set_frequency(436.795e6);
        c.set_satellite("SO-50");
        c.set_mode("USB");
        let file = export([&c], "1.0", "20261224 040610");
        assert_eq!(import_new(file.as_bytes()).contacts, [c.clone()]);
        // Another program knows no seconds and says only SSB.
        let other = file
            .replace("<TIME_ON:6>214710", "<TIME_ON:4>2147")
            .replace("<SUBMODE:3>USB", "");
        let again = import(format!("{other}{file}").as_bytes(), [&c.fields]);
        // The header in the middle is text between the entries.
        assert_eq!(
            again.unwrap(),
            Import {
                known: 2,
                ..Default::default()
            }
        );
    }

    #[test]
    fn keeps_own_fields_in_both_forms() {
        let mut c = Contact::default();
        for (name, value) in [
            ("CALL", "Q1ABC"),
            ("QSO_DATE", "20261224"),
            ("TIME_ON", "2147"),
            ("BAND", "20m"),
            ("MODE", "MFSK"),
            ("SUBMODE", "FT4"),
            ("NAME", "Jörg & <Şahin>"),
            ("NOTES", "first\nsecond"),
            ("MY_RIG", "plain"),
            ("CLUB_NUMBER", "17 \"ä\""),
            ("APP_PERFECTSDR_KEY_ONE", "a>b"),
        ] {
            c.set(name, value);
        }
        let file = export([&c], "1.0", "20261224 040610");
        assert!(file.contains("<USERDEF1:11:S>CLUB_NUMBER\n"), "{file}");
        assert_eq!(import_new(file.as_bytes()).contacts, [c.clone()]);
        let file = export_xml([&c, &c], "1.0", "20261224 040610");
        assert!(file.contains("<NAME_INTL>Jörg &amp; &lt;Şahin&gt;</NAME_INTL>"));
        assert!(file.contains("TYPE=\"G\">CLUB_NUMBER</USERDEF>"), "{file}");
        assert!(file.contains("PROGRAMID=\"PERFECTSDR\" FIELDNAME=\"KEY_ONE\""));
        let found = import_new(file.as_bytes());
        assert_eq!((found.contacts, found.known), (vec![c], 1));
    }

    #[test]
    fn reads_the_example_of_the_standard() {
        let file = br#"<?xml version="1.0" encoding="UTF-8"?>
            <ADX><HEADER><!--Generated--><ADIF_VER>3.0.5</ADIF_VER>
            <USERDEF FIELDID="1" TYPE="N">EPC</USERDEF></HEADER>
            <RECORDS>
            <RECORD><QSO_DATE>19900620</QSO_DATE><TIME_ON>1523</TIME_ON><CALL>VK9NS</CALL>
            <BAND>20M</BAND><MODE>RTTY</MODE><USERDEF FIELDNAME="SweaterSize">M</USERDEF>
            <APP PROGRAMID="MONOLOG" FIELDNAME="Compression" TYPE="s">off</APP></RECORD>
            <RECORD><QSO_DATE>20101022</QSO_DATE><TIME_ON>0111</TIME_ON><CALL>ON4UN</CALL>
            <BAND>40M</BAND><MODE>PSK63</MODE></RECORD>
            </RECORDS></ADX>"#;
        let found = import_new(file);
        let c = &found.contacts[0];
        assert_eq!((c.get("CALL"), c.band()), ("VK9NS", "20 m".into()));
        assert_eq!(
            (c.get("SWEATERSIZE"), c.get("APP_MONOLOG_COMPRESSION")),
            ("M", "off")
        );
        let c = &found.contacts[1];
        assert_eq!((c.get("MODE"), c.get("SUBMODE")), ("PSK", "PSK63"));
    }

    #[test]
    fn refuses_other_files() {
        for file in [
            &b"hello"[..],
            b"",
            b"\x89PNG\r\n",
            b"<?xml version=\"1.0\"?><ADX><HEADER/></ADX>",
            b"<ADX><RECORDS><RECORD>",
        ] {
            assert!(read(file).is_err(), "{file:?}");
        }
        // Damaged ones end where the damage is, without an error.
        for file in [
            "<CALL:999>X1Y",
            "<CALL:3",
            "<:3>abc<EOR>",
            "<CALL:-1>x",
            "<CALL:99999999999999999999>x<EOR>",
        ] {
            let _ = read(file.as_bytes());
        }
    }
}
