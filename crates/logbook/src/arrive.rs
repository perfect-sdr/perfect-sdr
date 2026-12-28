// SPDX-License-Identifier: MPL-2.0

//! Files of other logbooks, whatever form they have: ADIF, a spreadsheet, and the database and the backup of Ham Radio
//! Deluxe.
//!
//! Ham Radio Deluxe fills fields that nobody has touched with zeros, its first country and the like, in its ADIF files
//! too. Taken as they are, every contact would be with the equator and from the Åland Islands, so they are left out.

use std::collections::BTreeMap;

use crate::contact::{band_of, dated, timed};
use crate::fields::{self, Kind};
use crate::{Contact, Fields, Known, adif, sheet, sqlite};

/// What a file is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Source {
    #[default]
    Adif,
    /// An ADIF file of Ham Radio Deluxe.
    Deluxe,
    DeluxeBackup,
    /// What it calls Text: a table with commas.
    DeluxeTable,
    DeluxeDatabase,
    Database,
    Spreadsheet,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Adif => "ADIF file",
            Source::Deluxe => "ADIF file of Ham Radio Deluxe",
            Source::DeluxeBackup => "Backup of Ham Radio Deluxe",
            Source::DeluxeTable => "Table of Ham Radio Deluxe",
            Source::DeluxeDatabase => "Database of Ham Radio Deluxe",
            Source::Database => "Database of a logbook",
            Source::Spreadsheet => "Table",
        }
    }

    fn is_deluxe(self) -> bool {
        matches!(
            self,
            Source::Deluxe
                | Source::DeluxeBackup
                | Source::DeluxeTable
                | Source::DeluxeDatabase
                | Source::Database
        )
    }
}

/// What is done with a contact that is in the logbook already.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Twice {
    LeaveOut,
    /// What is empty in the logbook is taken from the file. Nothing that is there changes.
    #[default]
    Complete,
    Replace,
    Add,
}

impl Twice {
    pub const ALL: [Twice; 4] = [Twice::Complete, Twice::LeaveOut, Twice::Replace, Twice::Add];

    pub fn label(self) -> &'static str {
        match self {
            Twice::LeaveOut => "Leave them out",
            Twice::Complete => "Fill in what is missing",
            Twice::Replace => "Take those of the file",
            Twice::Add => "Add them again",
        }
    }
}

/// What came with a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrival {
    pub source: Source,
    pub contacts: Vec<Contact>,
    /// Entries without a callsign or a date.
    pub incomplete: usize,
}

/// What an arrival does to the logbook.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Merge {
    pub new: Vec<Contact>,
    /// Those that change, with their ids and as they are then.
    pub changed: Vec<(String, Contact)>,
    /// So many are there already and stay as they are.
    pub same: usize,
}

/// Reads any of the files.
pub fn read(file: &[u8]) -> Result<Arrival, String> {
    let (source, entries) = entries(file)?;
    let mut arrival = Arrival {
        source,
        ..Arrival::default()
    };
    for mut fields in entries {
        if source == Source::DeluxeTable {
            // The ends of lines stand there as two letters.
            for name in ["ADDRESS", "COMMENT", "NOTES", "QSLMSG", "QSLMSG_RCVD"] {
                if let Some(value) = fields.get_mut(name) {
                    *value = value.replace("\\r", "").replace("\\n", "\n");
                }
            }
        }
        if source != Source::Adif {
            tidy(&mut fields);
        }
        if source.is_deluxe() {
            clean(&mut fields);
        }
        adif::modernize(&mut fields);
        let contact = Contact { fields };
        match contact.check() {
            Ok(()) => arrival.contacts.push(contact),
            Err(_) => arrival.incomplete += 1,
        }
    }
    match arrival.contacts.is_empty() && arrival.incomplete == 0 {
        true => Err("There are no contacts in this file".into()),
        false => Ok(arrival),
    }
}

fn entries(file: &[u8]) -> Result<(Source, Vec<Fields>), String> {
    if file.starts_with(sqlite::MAGIC) {
        return database(file);
    }
    if file
        .get(4..19)
        .is_some_and(|m| m == b"Standard Jet DB" || m == b"Standard ACE DB")
    {
        return Err(
            "This is a database of Microsoft Access. In Ham Radio Deluxe choose all contacts, then Export and ADIF, \
             and import that file"
                .into(),
        );
    }
    if file.starts_with(b"PK\x03\x04") {
        return Err("This file is packed. Unpack it first and import what is in it".into());
    }
    let text = adif::letters(file);
    let start = text.trim_start();
    if start.starts_with("<?xml") || start.starts_with("<!--") {
        let document =
            roxmltree::Document::parse(start).map_err(|e| format!("The file is damaged: {e}"))?;
        if !document
            .root_element()
            .tag_name()
            .name()
            .eq_ignore_ascii_case("ADX")
        {
            return from_xml(&document);
        }
    }
    if let Ok(entries) = adif::entries(&text) {
        let deluxe = adif::program(&text).is_some_and(|p| {
            let bare = crate::capitals(&p).replace([' ', '_'], "");
            bare.contains("HAMRADIODELUXE") || bare.starts_with("HRD")
        });
        let source = if deluxe { Source::Deluxe } else { Source::Adif };
        return Ok((source, entries));
    }
    match sheet::contacts(sheet::read(&text)) {
        Some(entries) => Ok((source_of(&entries, Source::Spreadsheet), entries)),
        None => Err(
            "No contacts are found in this file. It can be ADIF, a table with a column for the callsign, or a backup or \
             a database of Ham Radio Deluxe"
                .into(),
        ),
    }
}

/// Only Ham Radio Deluxe fills in this field in every contact.
fn source_of(entries: &[Fields], usual: Source) -> Source {
    let its_own = |f: &Fields| f.contains_key("FORCE_INIT");
    match entries.iter().take(20).any(its_own) {
        true => Source::DeluxeTable,
        false => usual,
    }
}

/// The table with the most contacts. Programs that keep them like Ham Radio Deluxe call the fields as ADIF does.
fn database(file: &[u8]) -> Result<(Source, Vec<Fields>), String> {
    let mut found: Option<(Source, Vec<Fields>)> = None;
    for table in sqlite::read(file)? {
        let deluxe = table.name.to_uppercase().contains("HRD_CONTACTS")
            || table
                .columns
                .iter()
                .any(|c| c.eq_ignore_ascii_case("COL_CALL"));
        let source = if deluxe {
            Source::DeluxeDatabase
        } else {
            Source::Database
        };
        let mut lines = vec![table.columns];
        lines.extend(table.rows);
        let entries = sheet::contacts(lines).unwrap_or_default();
        if entries.len() > found.as_ref().map_or(0, |f| f.1.len()) {
            found = Some((source, entries));
        }
    }
    found.ok_or("There are no contacts in this database".into())
}

/// A backup, or a table that was written for Excel. How the elements are called does not matter: those with a callsign
/// inside are the contacts.
fn from_xml(document: &roxmltree::Document) -> Result<(Source, Vec<Fields>), String> {
    let root = document.root_element();
    if root.tag_name().name().eq_ignore_ascii_case("Workbook") {
        let all = |node: roxmltree::Node, name: &str| -> Vec<roxmltree::NodeId> {
            let same = |n: &roxmltree::Node| n.tag_name().name().eq_ignore_ascii_case(name);
            node.descendants().filter(same).map(|n| n.id()).collect()
        };
        let node = |id| document.get_node(id);
        let line = |row| {
            let mut line: Vec<String> = Vec::new();
            for cell in all(row, "Cell").into_iter().filter_map(node) {
                // Empty ones are left out, and the next one says where it is.
                let index = cell
                    .attributes()
                    .find(|a| a.name().eq_ignore_ascii_case("Index"));
                let index = index.and_then(|a| a.value().parse::<usize>().ok());
                if let Some(index) = index.filter(|i| *i <= 1000 && *i > line.len()) {
                    line.resize(index - 1, String::new());
                }
                let text = cell.descendants().filter(|n| n.is_text());
                line.push(text.filter_map(|n| n.text()).collect());
            }
            line
        };
        let lines = all(root, "Row").into_iter().filter_map(node).map(line);
        let entries = sheet::contacts(lines.collect());
        let entries = entries.ok_or("There is no column for the callsign in this table")?;
        return Ok((source_of(&entries, Source::Spreadsheet), entries));
    }
    let mut entries = Vec::new();
    for node in root.descendants().filter(|n| n.is_element()) {
        let mut pairs: Vec<(String, String)> = Vec::new();
        for a in node.attributes() {
            pairs.push((a.name().into(), a.value().into()));
        }
        for child in node.children().filter(|n| n.is_element()) {
            let attribute = |name: &str| {
                let mut all = child.attributes();
                all.find(|a| a.name().eq_ignore_ascii_case(name))
                    .map(|a| a.value())
            };
            // <CALL>Q1ABC</CALL>, or <Field Name="CALL" Value="Q1ABC"/>.
            let name = attribute("name").unwrap_or(child.tag_name().name());
            let value = attribute("value").or(child.text()).unwrap_or_default();
            pairs.push((name.into(), value.into()));
        }
        let is_call = |(name, value): &(String, String)| {
            let name = name.to_uppercase();
            matches!(name.as_str(), "CALL" | "COL_CALL" | "CALLSIGN") && !value.trim().is_empty()
        };
        if pairs.len() > 2 && pairs.iter().any(is_call) {
            let (names, values) = pairs.into_iter().unzip();
            entries.extend(sheet::contacts(vec![names, values]).into_iter().flatten());
        }
    }
    match entries.is_empty() {
        true => Err("There are no contacts in this XML file".into()),
        false => Ok((Source::DeluxeBackup, entries)),
    }
}

/// Dates, times and frequencies as people and databases write them become those of ADIF.
fn tidy(fields: &mut Fields) {
    let names: Vec<String> = fields.keys().cloned().collect();
    for name in names {
        let value = fields.get(&name).cloned().unwrap_or_default();
        let value = value.trim().replace("\r\n", "\n");
        let kind = fields::field(&name).map(|f| f.kind);
        let wanted = match kind {
            Some(Kind::Date) => {
                if let Some((date, time)) = moment(&value) {
                    // The database has both in one, also in the fields for the time.
                    if name == "QSO_DATE" && !time.is_empty() && time != "000000" {
                        fields.entry("TIME_ON".into()).or_insert(time);
                    }
                    Some(date)
                } else {
                    None
                }
            }
            Some(Kind::Time) => match (
                // Databases write `21:47:00.000`.
                timed(
                    value
                        .split_once('.')
                        .filter(|_| value.contains(':'))
                        .map_or(&value, |v| v.0),
                )
                .filter(|_| counted(&value).is_none()),
                moment(&value),
            ) {
                (Some(time), _) => Some(time),
                (None, Some((date, time))) => {
                    let of = if name == "TIME_ON" {
                        "QSO_DATE"
                    } else {
                        "QSO_DATE_OFF"
                    };
                    fields.entry(of.into()).or_insert(date);
                    Some(time)
                }
                (None, None) => None,
            },
            Some(Kind::Number | Kind::Whole) => {
                let bare = value.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == ' ');
                let number = bare.replace(',', ".").parse::<f64>().ok();
                match name.starts_with("FREQ") {
                    // In Hz in the database, and in kHz in many tables.
                    true => number.map(|n| match n {
                        n if n >= 1e6 => n / 1e6,
                        n if n >= 1e3 && band_of(n * 1e6).is_none() => n / 1e3,
                        n => n,
                    }),
                    false => number,
                }
                .map(|n| shortest(n, 6))
            }
            Some(Kind::Location) => match value.parse::<f64>() {
                Ok(degrees) => Some(located(degrees, name.ends_with("LAT"))),
                Err(_) => Some(value.clone()),
            },
            Some(Kind::Band) => Some(value.replace(' ', "").to_lowercase()),
            Some(Kind::Grid) => Some(value.clone()),
            Some(Kind::Mode) => Some(crate::capitals(&value)),
            Some(Kind::One(_)) => match fields::check(&name, &value) {
                Ok(value) => Some(value),
                // Databases write 1 and 0 for them.
                Err(_) if value == "1" => Some("Y".into()),
                Err(_) if value == "0" => Some("N".into()),
                Err(_) => Some(value.clone()),
            },
            _ if name == "CALL" || name == "SUBMODE" => Some(crate::capitals(&value)),
            _ => Some(value.clone()),
        };
        match wanted.filter(|w| !w.is_empty()) {
            Some(wanted) => _ = fields.insert(name, wanted),
            None => _ = fields.remove(&name),
        }
    }
}

/// A number without zeros at its end.
fn shortest(number: f64, digits: usize) -> String {
    let text = format!("{number:.digits$}");
    match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').into(),
        false => text,
    }
}

/// Date and time as ADIF writes them, from `2026-12-24 21:47:00`, `24.12.2026`, `12/24/2026` and the like.
fn moment(text: &str) -> Option<(String, String)> {
    if let Some(moment) = counted(text) {
        return Some(moment);
    }
    let text = text.trim().trim_end_matches('Z');
    let (date, time) = text.split_once([' ', 'T']).unwrap_or((text, ""));
    // `2026-12-24-214700`, in the tables of Ham Radio Deluxe.
    let (date, time) = match (date.get(..10), date.get(10..11), date.get(11..)) {
        (Some(day), Some("-"), Some(clock)) if time.is_empty() => (day, clock),
        _ => (date, time),
    };
    let parts: Vec<&str> = date.split(['-', '.', '/']).collect();
    let date = match parts[..] {
        [one] if one.len() == 8 => one.to_string(),
        [year, month, day] if year.len() == 4 => format!("{year}{month:0>2}{day:0>2}"),
        [a, b, year] if year.len() == 4 => {
            // With slashes the month comes first, unless there is no such month.
            let month_first = date.contains('/') && a.parse().is_ok_and(|a: u8| a <= 12);
            let (day, month) = if month_first { (b, a) } else { (a, b) };
            format!("{year}{month:0>2}{day:0>2}")
        }
        _ => return None,
    };
    let date = dated(&date)?;
    // Databases have such a day where there is none.
    if date.as_str() < "19010101" {
        return None;
    }
    let time = time.split('.').next().unwrap_or_default().trim();
    let time = match crate::capitals(time) {
        t if t.ends_with("PM") || t.ends_with("AM") => {
            let (clock, half) = t.split_at(t.len() - 2);
            let (hour, rest) = clock.trim().split_once(':')?;
            let hour: u8 = hour.parse().ok().filter(|h| *h <= 12)?;
            let hour = hour % 12 + if half == "PM" { 12 } else { 0 };
            format!("{hour:02}:{rest}")
        }
        t => t,
    };
    let time = timed(&time).unwrap_or_default();
    Some((date, time))
}

/// Date and time from the days since the end of 1899, as Windows counts them. The backups of Ham Radio Deluxe are full of
/// these: `46380.9076388889` is 2026-12-24, 21:47.
fn counted(text: &str) -> Option<(String, String)> {
    let text = text.trim().replace(',', ".");
    let whole = text.split('.').next()?;
    let days: f64 = text.parse().ok()?;
    if whole.len() != 5 || !(10_000.0..90_000.0).contains(&days) {
        return None;
    }
    // Rounded, because the number is mostly a little below the second.
    let seconds = (days * 86_400.0).round() as i64;
    let (day, second) = (seconds / 86_400, seconds % 86_400);
    let date = crate::link::day_name(day - 25_569);
    let time = format!(
        "{:02}{:02}{:02}",
        second / 3600,
        second / 60 % 60,
        second % 60
    );
    Some((date, time))
}

/// Degrees as ADIF writes a place: `N050 07.500`.
fn located(degrees: f64, latitude: bool) -> String {
    let sign = match (latitude, degrees < 0.0) {
        (true, false) => 'N',
        (true, true) => 'S',
        (false, false) => 'E',
        (false, true) => 'W',
    };
    let thousandths = (degrees.abs() * 60_000.0).round() as u64;
    let (whole, rest) = (thousandths / 60_000, thousandths % 60_000);
    format!("{sign}{whole:03} {:02}.{:03}", rest / 1000, rest % 1000)
}

/// The degrees of such a place.
fn degrees(text: &str) -> Option<f64> {
    let (whole, minutes) = text.get(1..)?.split_once(' ')?;
    let value = whole.parse::<f64>().ok()? + minutes.parse::<f64>().ok()? / 60.0;
    Some(match text.starts_with(['S', 'W']) {
        true => -value,
        false => value,
    })
}

/// Numbers for which Ham Radio Deluxe writes 0 if nobody has filled them in, and 0 says nothing.
const ZEROS: [&str; 30] = [
    "APP_HAMRADIODELUXE_DISTANCE",
    "APP_HAMRADIODELUXE_SOTA_BONUS_POINTS",
    "APP_HAMRADIODELUXE_SOTA_POINTS",
    "AGE",
    "ALTITUDE",
    "CQZ",
    "DISTANCE",
    "DXCC",
    "FISTS",
    "FISTS_CC",
    "FREQ",
    "FREQ_RX",
    "HEADING",
    "IOTA_ISLAND_ID",
    "ITUZ",
    "MAX_BURSTS",
    "MY_ALTITUDE",
    "MY_CQ_ZONE",
    "MY_DXCC",
    "MY_FISTS",
    "MY_IOTA_ISLAND_ID",
    "MY_ITU_ZONE",
    "NR_BURSTS",
    "NR_PINGS",
    "RX_PWR",
    "SRX",
    "STX",
    "TEN_TEN",
    "TX_PWR",
    "UKSMG",
];

/// The first country of its list, with the letters that stand there in one version or the other.
fn is_first_country(country: &str) -> bool {
    let country = crate::capitals(country);
    ["AALAND", "ALAND", "ÅLAND"]
        .iter()
        .any(|c| country.starts_with(c))
}

/// Whether the callsign belongs to that country.
fn is_of_first_country(call: &str) -> bool {
    let call = call.as_bytes();
    call.len() > 2 && call[0] == b'O' && (b'F'..=b'J').contains(&call[1]) && call[2] == b'0'
}

fn day_after(day: &str) -> Option<String> {
    let mut contact = Contact::default();
    contact.set("QSO_DATE", day);
    contact.set("TIME_ON", "0000");
    Some(crate::link::day_name(contact.began()? / 86_400 + 1))
}

/// Leaves out what nobody has filled in.
fn clean(fields: &mut Fields) {
    let zero = |fields: &Fields, name: &str| {
        let value = fields.get(name).and_then(|v| v.parse::<f64>().ok());
        value == Some(0.0)
    };
    for name in ZEROS {
        if zero(fields, name) {
            fields.remove(name);
        }
    }
    // What only its database has, and none of its own exports.
    fields.retain(|name, _| {
        let own = name.strip_prefix("APP_HAMRADIODE").unwrap_or_default();
        let own = own.trim_start_matches(['L', 'U', 'X', 'E']);
        !["_DISTANCETYPE", "_HRDCOUNTRYNO"].contains(&own) && !own.starts_with("_TAG")
    });
    // Since 6.9 these fields have the name of the program in front.
    for name in ["CREDIT_GRANTED", "CREDIT_SUBMITTED", "DISTANCE"] {
        if let Some(value) = fields.remove(&format!("APP_HAMRADIODELUXE_{name}")) {
            fields.entry(name.into()).or_insert(value);
        }
    }
    for number in 0..10 {
        if let Some(value) = fields.remove(&format!("USERDEF{number}")) {
            fields.insert(format!("USER_DEFINED_{number}"), value);
        }
    }
    for service in ["CLUBLOG", "QRZCOM", "HRDLOG", "HAMLOGEU", "HAMQTH"] {
        let sent = fields.remove(&format!("APP_HAMRADIODELUXE_{service}_SENT"));
        if sent.is_some_and(|s| s == "Y") {
            let state = format!("{service}_QSO_UPLOAD_STATUS");
            fields.entry(state).or_insert("Y".into());
        }
    }
    fields.retain(|_, value| value != "[None]");
    // The end has the day of the beginning in some of its files, also after midnight.
    let of = |name: &str| fields.get(name).cloned().unwrap_or_default();
    let (day, begin, end) = (of("QSO_DATE"), of("TIME_ON"), of("TIME_OFF"));
    let next_day = !day.is_empty()
        && day == of("QSO_DATE_OFF")
        && end.len() >= 4
        && end.get(..4) < begin.get(..4);
    if let Some(next) = day_after(&day).filter(|_| next_day) {
        fields.insert("QSO_DATE_OFF".into(), next);
    }
    // One of them can really be 0, but not all together.
    for group in [&["A_INDEX", "K_INDEX", "SFI"][..], &["ANT_AZ", "ANT_EL"]] {
        let nothing = |name: &&&str| !fields.contains_key(**name) || zero(fields, name);
        if group.iter().filter(nothing).count() == group.len() {
            for name in group {
                fields.remove(*name);
            }
        }
    }
    for (lat, lon) in [("LAT", "LON"), ("MY_LAT", "MY_LON")] {
        let of = |name: &str| fields.get(name).and_then(|t| degrees(t));
        if of(lat).unwrap_or(0.0) == 0.0 && of(lon).unwrap_or(0.0) == 0.0 {
            fields.remove(lat);
            fields.remove(lon);
        }
    }
    let no: Vec<String> = fields
        .iter()
        .filter(|(name, value)| {
            ["FORCE_INIT", "QSO_RANDOM", "SILENT_KEY", "SWL"].contains(&name.as_str())
                && *value == "N"
        })
        .map(|(name, _)| name.clone())
        .collect();
    for name in no {
        fields.remove(&name);
    }
    for (country, number, call) in [
        ("COUNTRY", "DXCC", "CALL"),
        ("MY_COUNTRY", "MY_DXCC", "STATION_CALLSIGN"),
    ] {
        let call = fields.get(call).cloned().unwrap_or_default();
        if fields.get(country).is_some_and(|c| is_first_country(c)) && !is_of_first_country(&call) {
            fields.remove(country);
            if fields.get(number).is_some_and(|n| n == "5") {
                fields.remove(number);
            }
        }
    }
    // Keys of the database, which mean nothing elsewhere.
    for name in ["PRIMARY_KEY", "ID", "USER_ID", "STATION_ID"] {
        fields.remove(name);
    }
}

/// Sets what comes against the logbook. Contacts that are twice in the file are always taken once.
pub fn merge<'a>(
    arrived: &[Contact],
    logbook: impl IntoIterator<Item = (&'a str, &'a Fields)>,
    twice: Twice,
) -> Merge {
    let mut there: BTreeMap<String, Contact> = BTreeMap::new();
    let mut known = Known::default();
    for (id, fields) in logbook {
        let contact = Contact {
            fields: fields.clone(),
        };
        known.add(id, &contact);
        there.insert(id.into(), contact);
    }
    let mut merge = Merge::default();
    let mut seen = Known::default();
    let mut changed: BTreeMap<String, Contact> = BTreeMap::new();
    for contact in arrived {
        if seen.find(contact, 0).is_some() {
            merge.same += 1;
            continue;
        }
        seen.add("", contact);
        let id = known.find(contact, 0).filter(|_| twice != Twice::Add);
        let Some((id, before)) = id.and_then(|id| there.get_key_value(id)) else {
            merge.new.push(contact.clone());
            continue;
        };
        let mut after = changed.get(id).unwrap_or(before).clone();
        match twice {
            Twice::Complete => {
                for (name, value) in &contact.fields {
                    // Card and confirmation go forward: what was open is answered now.
                    let open = matches!(after.get(name), "" | "N" | "R" | "Q");
                    let state = matches!(fields::field(name).map(|f| f.kind), Some(Kind::One(_)));
                    if after.get(name).is_empty()
                        || state && open && matches!(value.as_str(), "Y" | "V")
                    {
                        after.set(name, value);
                    }
                }
            }
            Twice::Replace => after.fields.extend(contact.fields.clone()),
            Twice::LeaveOut | Twice::Add => {}
        }
        match after == *before {
            true => merge.same += 1,
            false => _ = changed.insert(id.clone(), after),
        }
    }
    merge.changed = changed.into_iter().collect();
    merge
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Ham Radio Deluxe writes it, made up.
    const ADIF: &str = "#   Created:  24-12-2026 21:47:00\r\n#\r\n<ADIF_VERS:3>2.2\r\n\
        <PROGRAMID:14>HamRadioDeluxe\r\n<PROGRAMVERSION:20>Version 6.9 build 1\r\n<EOH>\r\n\r\n\
        <a_index:3>0.0 <address:22>Anna\r\nSomewhere 1\r\nUlm <ant_az:3>0.0 <ant_el:3>0.0 <band:3>20m <call:5>Q1ABC\r\n\
        <cont:2>EU <country:7>Germany <cqz:2>14 <distance:3>0.0 <dxcc:3>230 <eqsl_qsl_rcvd:1>Y <force_init:1>0\r\n\
        <freq:9>14.200000 <k_index:3>0.0 <lat:11>N000 00.000 <lon:11>E000 00.000 <lotw_qsl_sent:1>Y\r\n\
        <mode:3>USB <my_country:10>Aaland Is. <my_dxcc:1>5 <my_lat:11>N050 07.500 <my_lon:11>E008 30.000 <qso_date:8>20261224\r\n\
        <qso_random:1>1 <rx_pwr:3>0.0 <sfi:3>0.0 <station_callsign:6>N0CALL <swl:1>0 <time_on:6>214700 <tx_pwr:5>100.0\r\n\
        <user_defined_0:4>Club <EOR>\r\n";

    #[test]
    fn takes_a_file_of_ham_radio_deluxe_without_its_zeros() {
        let found = read(ADIF.as_bytes()).unwrap();
        assert_eq!((found.source, found.incomplete), (Source::Deluxe, 0));
        let fields: Vec<_> = found.contacts[0].fields.iter().collect();
        let expected = [
            ("ADDRESS", "Anna\nSomewhere 1\nUlm"),
            ("BAND", "20m"),
            ("CALL", "Q1ABC"),
            ("CONT", "EU"),
            ("COUNTRY", "Germany"),
            ("CQZ", "14"),
            ("DXCC", "230"),
            ("EQSL_QSL_RCVD", "Y"),
            ("FREQ", "14.2"),
            ("LOTW_QSL_SENT", "Y"),
            ("MODE", "SSB"),
            ("MY_LAT", "N050 07.500"),
            ("MY_LON", "E008 30.000"),
            ("QSO_DATE", "20261224"),
            ("QSO_RANDOM", "Y"),
            ("STATION_CALLSIGN", "N0CALL"),
            ("SUBMODE", "USB"),
            ("TIME_ON", "214700"),
            ("TX_PWR", "100"),
            ("USER_DEFINED_0", "Club"),
        ];
        let expected: Vec<_> = expected.map(|(a, b)| (a.to_string(), b.to_string())).into();
        let expected: Vec<_> = expected.iter().map(|(a, b)| (a, b)).collect();
        assert_eq!(fields, expected);
    }

    #[test]
    fn takes_the_database_of_ham_radio_deluxe() {
        let found = read(include_bytes!("../data/test/hrd.sqlite")).unwrap();
        assert_eq!(found.source, Source::DeluxeDatabase);
        assert_eq!((found.contacts.len(), found.incomplete), (600, 1));
        let c = &found.contacts[0];
        for (name, value) in [
            ("CALL", "Q1AAA"),
            ("QSO_DATE", "20260101"),
            ("TIME_ON", "123400"),
            ("TIME_OFF", "123600"),
            ("FREQ", "14.2005"),
            ("BAND", "20m"),
            ("MODE", "SSB"),
            ("SUBMODE", "USB"),
            ("NAME", "Jörg"),
            ("LAT", "N050 07.500"),
            ("LON", "W008 30.000"),
            ("QSLSDATE", "20260105"),
            ("QSLRDATE", ""),
            ("DXCC", "230"),
            ("K_INDEX", "0"),
            ("SFI", "120"),
            ("PRIMARY_KEY", ""),
            ("FORCE_INIT", ""),
        ] {
            assert_eq!(c.get(name), value, "{name}");
        }
        // One too long for a page.
        assert_eq!(found.contacts[1].get("NOTES").len(), 9000);
        assert_eq!(found.contacts[599].get("COMMENT"), "contact 599");
    }

    #[test]
    fn takes_a_backup_whatever_its_elements_are_called() {
        let one = "<?xml version=\"1.0\"?><HRD><Info version=\"6\"/><Contacts>\
            <Contact COL_PRIMARY_KEY=\"1\" COL_CALL=\"Q1ABC\" COL_TIME_ON=\"2026-12-24 21:47:00\" COL_FREQ=\"14200000\" \
            COL_MODE=\"CW\" COL_FORCE_INIT=\"0\" COL_DXCC=\"0\"/></Contacts></HRD>";
        let two = "<?xml version=\"1.0\"?><Database><Table><Row><Field Name=\"COL_CALL\" Value=\"Q1ABC\"/>\
            <Field Name=\"COL_QSO_DATE\" Value=\"2026-12-24\"/><Field Name=\"COL_TIME_ON\" Value=\"2026-12-24 21:47:00\"/>\
            <Field Name=\"COL_FREQ\" Value=\"14200000\"/><Field Name=\"COL_MODE\" Value=\"CW\"/></Row></Table></Database>";
        let three = "<?xml version=\"1.0\"?><root><r><CALL>Q1ABC</CALL><QSO_DATE>20261224</QSO_DATE>\
            <TIME_ON>214700</TIME_ON><FREQ>14.2</FREQ><MODE>CW</MODE></r></root>";
        for file in [one, two, three] {
            let found = read(file.as_bytes()).unwrap();
            assert_eq!(
                (found.source, found.contacts.len()),
                (Source::DeluxeBackup, 1)
            );
            let c = &found.contacts[0];
            assert_eq!(
                [
                    c.get("CALL"),
                    c.get("QSO_DATE"),
                    c.get("TIME_ON"),
                    c.get("FREQ"),
                    c.get("DXCC")
                ],
                ["Q1ABC", "20261224", "214700", "14.2", ""]
            );
        }
        // The same with two bytes for each letter, as Windows likes it.
        let wide: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain(one.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(read(&wide).unwrap().contacts.len(), 1);
    }

    /// Days since the end of 1899 instead of dates.
    #[test]
    fn takes_a_backup_with_the_dates_of_windows() {
        let file = "<?xml version=\"1.0\"?><HRD><Record COL_CALL=\"Q1ABC\" COL_TIME_ON=\"46380.9076388889\" \
            COL_TIME_OFF=\"46381.0006944444\" COL_QSLSDATE=\"46387.0\" COL_QSLRDATE=\"0.0\" COL_FREQ=\"14200000\" \
            COL_MODE=\"CW\" COL_APP_HAMRADIODELUXE_DISTANCE=\"812.5\" COL_COMMENT=\"46380.9\"/>\
            <Record COL_CALL=\"Q2XYZ\" COL_TIME_ON=\"24838,5\" COL_FREQ=\"7020000\" COL_MODE=\"CW\"/></HRD>";
        let found = read(file.as_bytes()).unwrap();
        assert_eq!((found.contacts.len(), found.incomplete), (2, 0));
        for (name, value) in [
            ("QSO_DATE", "20261224"),
            ("TIME_ON", "214700"),
            ("QSO_DATE_OFF", "20261225"),
            ("TIME_OFF", "000100"),
            ("QSLSDATE", "20261231"),
            ("QSLRDATE", ""),
            ("DISTANCE", "812.5"),
            ("COMMENT", "46380.9"),
        ] {
            assert_eq!(found.contacts[0].get(name), value, "{name}");
        }
        let old = &found.contacts[1];
        assert_eq!(
            (old.get("QSO_DATE"), old.get("TIME_ON")),
            ("19680101", "120000")
        );
    }

    #[test]
    fn takes_a_table_written_for_a_spreadsheet() {
        let file = "<?xml version=\"1.0\"?><Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" \
            xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\"><Worksheet ss:Name=\"Log\"><Table>\
            <Row><Cell><Data>Call</Data></Cell><Cell><Data>QSO date</Data></Cell><Cell><Data>Name</Data></Cell>\
            <Cell><Data>Rcvd</Data></Cell></Row>\
            <Row><Cell><Data>Q1ABC</Data></Cell><Cell><Data>2026-12-24T21:47:00.000</Data></Cell>\
            <Cell ss:Index=\"4\"><Data>57</Data></Cell></Row></Table></Worksheet></Workbook>";
        let found = read(file.as_bytes()).unwrap();
        let c = &found.contacts[0];
        assert_eq!(found.source, Source::Spreadsheet);
        assert_eq!(
            [c.get("NAME"), c.get("RST_RCVD"), c.get("TIME_ON")],
            ["", "57", "214700"]
        );
        let file = "Call;Date;UTC;kHz;Frequency;Mode\nq1abc;24.12.2026;21:47;x;14200;usb\n;1;;;;\n";
        let found = read(file.as_bytes()).unwrap();
        let c = &found.contacts[0];
        assert_eq!(
            [c.get("CALL"), c.get("FREQ"), c.get("SUBMODE")],
            ["Q1ABC", "14.2", "USB"]
        );
        assert_eq!(found.incomplete, 1);
    }

    #[test]
    fn reads_dates_of_all_kinds() {
        let of = |text: &str| moment(text).map(|(d, t)| format!("{d} {t}"));
        for (text, expected) in [
            ("2026-12-24 21:47:30", "20261224 214730"),
            ("2026-12-24T21:47:30.000Z", "20261224 214730"),
            ("12/24/2026 9:47:30 PM", "20261224 214730"),
            ("24/12/2026", "20261224 "),
            ("4.1.2026", "20260104 "),
            ("20261224", "20261224 "),
        ] {
            assert_eq!(of(text).as_deref(), Some(expected), "{text}");
        }
        for text in [
            "",
            "0000-00-00 00:00:00",
            "1899-12-30",
            "2026",
            "a-b-c",
            "2026-13-01",
        ] {
            assert_eq!(of(text), None, "{text}");
        }
        assert_eq!(located(-8.5, false), "W008 30.000");
        assert_eq!(degrees("W008 30.000"), Some(-8.5));
    }

    #[test]
    fn says_what_a_file_is_that_it_cannot_read() {
        let mut access = vec![0, 1, 0, 0];
        access.extend(b"Standard Jet DB\0");
        assert!(read(&access).unwrap_err().contains("Access"));
        assert!(read(b"PK\x03\x04zip").unwrap_err().contains("packed"));
        for file in [
            &b"hello"[..],
            b"",
            b"<?xml version=\"1.0\"?><a/>",
            b"<?xml",
            b"\x89PNG",
        ] {
            assert!(read(file).is_err());
        }
    }

    #[test]
    fn does_with_those_that_are_there_what_is_wanted() {
        let contact = |all: &[(&str, &str)]| {
            let mut c = Contact::default();
            for (name, value) in [
                ("CALL", "Q1ABC"),
                ("QSO_DATE", "20261224"),
                ("TIME_ON", "2147"),
            ] {
                c.set(name, value);
            }
            for (name, value) in all {
                c.set(name, value);
            }
            c
        };
        let old = contact(&[("NAME", "Anna"), ("QSL_RCVD", "R")]);
        let new = contact(&[("NAME", "Anne"), ("QTH", "Ulm"), ("QSL_RCVD", "Y")]);
        let other = contact(&[("TIME_ON", "2150")]);
        let arrived = [new.clone(), new.clone(), other.clone()];
        let run = |twice| merge(&arrived, [("7", &old.fields)], twice);
        let left = run(Twice::LeaveOut);
        assert_eq!(
            (left.new, left.changed, left.same),
            (vec![other.clone()], vec![], 2)
        );
        let complete = contact(&[("NAME", "Anna"), ("QTH", "Ulm"), ("QSL_RCVD", "Y")]);
        assert_eq!(run(Twice::Complete).changed, [("7".to_string(), complete)]);
        assert_eq!(
            run(Twice::Replace).changed,
            [("7".to_string(), new.clone())]
        );
        assert_eq!(run(Twice::Add).new, [new, other]);
    }
}
