// SPDX-License-Identifier: MPL-2.0

//! The fields, modes and contests of ADIF 3.1.6, and what the app calls them. The lists are in the folder `data`.
//!
//! A person can add fields of their own. They are kept under their name like the others, and [`crate::adif`] declares
//! them in the files it writes.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::contact::{BANDS, dated, is_time, timed};

/// Values that mean something, and what they mean.
pub type Values = &'static [(&'static str, &'static str)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Text,
    /// May have several lines.
    Long,
    Number,
    Whole,
    Date,
    Time,
    Band,
    Mode,
    Grid,
    /// Latitude or longitude, such as `N052 30.000`.
    Location,
    Iota,
    Sota,
    /// One or more, with commas between.
    Pota,
    Wwff,
    One(Values),
}

const YES: Values = &[("Y", "Yes"), ("N", "No")];
const SENT: Values = &[
    ("Y", "Yes"),
    ("N", "No"),
    ("R", "Asked for"),
    ("Q", "Waiting"),
    ("I", "Not wanted"),
];
const RECEIVED: Values = &[
    ("Y", "Yes"),
    ("N", "No"),
    ("R", "Asked for"),
    ("I", "Not wanted"),
    ("V", "Checked for an award"),
];
const UPLOAD: Values = &[
    ("Y", "Yes"),
    ("N", "Not wanted"),
    ("M", "Changed since then"),
];
const DOWNLOAD: Values = &[("Y", "Yes"), ("N", "No"), ("I", "Not wanted")];
const VIA: Values = &[
    ("B", "Bureau"),
    ("D", "Direct"),
    ("E", "Electronic"),
    ("M", "Manager"),
];
const COMPLETE: Values = &[
    ("Y", "Yes"),
    ("N", "No"),
    ("NIL", "Not heard"),
    ("?", "Uncertain"),
];
const GUARANTEED: Values = &[("Y", "Yes"), ("N", "No"), ("U", "Unknown")];
const PATH: Values = &[
    ("S", "Short"),
    ("L", "Long"),
    ("G", "Along the grayline"),
    ("O", "Other"),
];
const KEY: Values = &[
    ("SK", "Straight key"),
    ("SS", "Sideswiper"),
    ("BUG", "Bug"),
    ("FAB", "Fully automatic bug"),
    ("SP", "Single paddle"),
    ("DP", "Dual paddle"),
    ("CPU", "Computer"),
];
pub const CONTINENTS: Values = &[
    ("EU", "Europe"),
    ("AS", "Asia"),
    ("AF", "Africa"),
    ("NA", "North America"),
    ("SA", "South America"),
    ("OC", "Oceania"),
    ("AN", "Antarctica"),
];
pub const PROPAGATION: Values = &[
    ("AS", "Aircraft scatter"),
    ("AUE", "Aurora E"),
    ("AUR", "Aurora"),
    ("BS", "Back scatter"),
    ("ECH", "EchoLink"),
    ("EME", "Moon"),
    ("ES", "Sporadic E"),
    ("F2", "F2 layer"),
    ("FAI", "Field aligned irregularities"),
    ("GWAVE", "Ground wave"),
    ("INTERNET", "With the internet"),
    ("ION", "Ionoscatter"),
    ("IRL", "IRLP"),
    ("LOS", "Line of sight"),
    ("MS", "Meteor scatter"),
    ("RPT", "Repeater"),
    ("RS", "Rain scatter"),
    ("SAT", "Satellite"),
    ("TEP", "Across the equator"),
    ("TR", "Tropospheric ducting"),
];

impl Kind {
    fn read(name: &str) -> Option<Self> {
        Some(match name {
            "text" => Kind::Text,
            "long" => Kind::Long,
            "number" => Kind::Number,
            "whole" => Kind::Whole,
            "date" => Kind::Date,
            "time" => Kind::Time,
            "band" => Kind::Band,
            "mode" => Kind::Mode,
            "grid" => Kind::Grid,
            "location" => Kind::Location,
            "iota" => Kind::Iota,
            "sota" => Kind::Sota,
            "pota" => Kind::Pota,
            "wwff" => Kind::Wwff,
            "yes" => Kind::One(YES),
            "sent" => Kind::One(SENT),
            "received" => Kind::One(RECEIVED),
            "upload" => Kind::One(UPLOAD),
            "download" => Kind::One(DOWNLOAD),
            "via" => Kind::One(VIA),
            "complete" => Kind::One(COMPLETE),
            "guaranteed" => Kind::One(GUARANTEED),
            "path" => Kind::One(PATH),
            "key" => Kind::One(KEY),
            "continent" => Kind::One(CONTINENTS),
            "propagation" => Kind::One(PROPAGATION),
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Field {
    /// As ADIF calls it.
    pub name: &'static str,
    pub kind: Kind,
    pub label: &'static str,
    pub group: &'static str,
}

static FIELDS: LazyLock<Vec<Field>> = LazyLock::new(|| {
    let mut group = "";
    let mut all = Vec::new();
    for line in lines(include_str!("../data/fields.txt")) {
        if let Some(name) = line.strip_prefix('[') {
            group = name.trim_end_matches(']');
        } else if let [name, kind, label] = line.split(" | ").collect::<Vec<_>>()[..] {
            all.push(Field {
                name,
                kind: Kind::read(kind).unwrap_or(Kind::Text),
                label,
                group,
            });
        }
    }
    all
});

static BY_NAME: LazyLock<HashMap<&'static str, usize>> = LazyLock::new(|| {
    let names = FIELDS.iter().enumerate();
    names.map(|(i, f)| (f.name, i)).collect()
});

static MODES: LazyLock<Vec<(&'static str, Vec<&'static str>)>> = LazyLock::new(|| {
    let lines = lines(include_str!("../data/modes.txt"));
    let read = |line: &'static str| match line.split_once(": ") {
        Some((mode, exact)) => (mode, exact.split(", ").collect()),
        None => (line, Vec::new()),
    };
    lines.map(read).collect()
});

static CONTESTS: LazyLock<Vec<(&'static str, &'static str)>> = LazyLock::new(|| {
    let lines = lines(include_str!("../data/contests.txt"));
    lines.filter_map(|l| l.split_once(" | ")).collect()
});

fn lines(text: &'static str) -> impl Iterator<Item = &'static str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// All fields of ADIF, those of a group beside each other.
pub fn fields() -> &'static [Field] {
    &FIELDS
}

/// The names of the groups in their order.
pub fn groups() -> Vec<&'static str> {
    let mut groups: Vec<_> = FIELDS.iter().map(|f| f.group).collect();
    groups.dedup();
    groups
}

pub fn field(name: &str) -> Option<&'static Field> {
    BY_NAME.get(name).map(|i| &FIELDS[*i])
}

/// The modes of ADIF, each with its exact kinds.
pub fn modes() -> &'static [(&'static str, Vec<&'static str>)] {
    &MODES
}

/// The mode that this one is an exact kind of, such as `SSB` for `USB`.
pub fn mode_of(exact: &str) -> Option<&'static str> {
    let found = MODES.iter().find(|m| m.1.contains(&exact))?;
    Some(found.0)
}

/// Names of the contests and what they are called.
pub fn contests() -> &'static [(&'static str, &'static str)] {
    &CONTESTS
}

/// Whether ADIF does not know the field, so it is one of the person.
pub fn is_own(name: &str) -> bool {
    field(name).is_none() && !name.starts_with("APP_")
}

/// The name of an own field as it is kept: capital letters without accents, digits and lines below.
pub fn own_name(text: &str) -> Result<String, String> {
    let mut name = String::new();
    for c in crate::capitals(text.trim()).chars() {
        match c {
            'A'..='Z' | '0'..='9' => name.push(c),
            ' ' | '_' | '-' => name.push('_'),
            'Ä' | 'Â' | 'Á' | 'À' => name.push('A'),
            'Ö' | 'Ô' | 'Ó' => name.push('O'),
            'Ü' | 'Û' | 'Ú' => name.push('U'),
            'Ç' => name.push('C'),
            'Ğ' => name.push('G'),
            'Ş' => name.push('S'),
            'É' | 'È' | 'Ê' => name.push('E'),
            _ => return Err(format!("\"{c}\" cannot be in the name of a field")),
        }
    }
    let name = name.trim_matches('_').to_string();
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Err("The name of a field begins with a letter".into());
    }
    let taken = ["EOR", "EOH", "ADIF_VER", "PROGRAMID", "PROGRAMVERSION"];
    if taken.contains(&name.as_str()) || name.starts_with("USERDEF") || name.starts_with("APP_") {
        return Err(format!("{name} has a meaning in ADIF files already"));
    }
    if name.len() > 40 {
        return Err("The name of the field is too long".into());
    }
    Ok(name)
}

/// What the app calls a field, also one of the person: `CLUB_NUMBER` is "Club number".
pub fn label(name: &str) -> String {
    if let Some(field) = field(name) {
        return field.label.into();
    }
    match name {
        crate::LOGBOOK => return "Logbook".into(),
        crate::RECORDING => return "Recording".into(),
        crate::CARD_DESIGN => return "Card design".into(),
        _ => {}
    }
    let words = name.replace('_', " ").to_lowercase();
    let mut letters = words.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}

/// A value as it is kept, or why it cannot be one of this field. An empty one is always fine.
pub fn check(name: &str, value: &str) -> Result<String, String> {
    let value = value.trim();
    let Some(field) = field(name).filter(|_| !value.is_empty()) else {
        return Ok(value.into());
    };
    let capital = crate::capitals(value);
    let wrong = |hint: &str| Err(format!("{}: \"{value}\" does not fit. {hint}", field.label));
    match field.kind {
        Kind::Text | Kind::Long => Ok(match name {
            "CALL" | "STATION_CALLSIGN" | "OPERATOR" | "OWNER_CALLSIGN" | "QSL_VIA"
            | "CONTACTED_OP" | "EQ_CALL" | "SUBMODE" | "DARC_DOK" | "MY_DARC_DOK" | "ARRL_SECT"
            | "SIG" | "MY_SIG" => capital,
            _ => value.into(),
        }),
        Kind::Number => match value.replace(',', ".").parse::<f64>() {
            Ok(n) if n.is_finite() => Ok(value.replace(',', ".")),
            _ => wrong("Write a number"),
        },
        Kind::Whole => match value.parse::<i64>() {
            Ok(_) => Ok(value.into()),
            _ => wrong("Write a whole number"),
        },
        Kind::Date => dated(value).map_or_else(|| wrong("Write it like this: 2026-12-24"), Ok),
        Kind::Time => timed(value).map_or_else(|| wrong("Write it like this: 21:47"), Ok),
        Kind::Band => {
            let band = value.to_lowercase().replace(' ', "");
            match BANDS.iter().any(|b| b.0 == band) {
                true => Ok(band),
                false => wrong("Write it like this: 20m or 70cm"),
            }
        }
        Kind::Mode => Ok(capital),
        Kind::Grid => match crate::line::is_grid(value) || is_field(&capital) {
            true => Ok(capital),
            false => wrong("Write it like this: JO40 or JO40ab"),
        },
        Kind::Location => match is_location(&capital) {
            true => Ok(capital),
            false => wrong("Write it like this: N052 30.000"),
        },
        Kind::Iota => match reference(&capital, 2..=2, '-', 3..=3) {
            true => Ok(capital),
            false => wrong("Write it like this: EU-005"),
        },
        Kind::Sota => match capital.split_once('/') {
            Some((land, rest))
                if land.len() <= 8 && is_word(land) && reference(rest, 2..=2, '-', 3..=3) =>
            {
                Ok(capital)
            }
            _ => wrong("Write it like this: DM/HE-001"),
        },
        Kind::Pota => {
            let parks: Vec<_> = capital.split([',', ' ', ';']).map(str::trim).collect();
            let parks: Vec<_> = parks.into_iter().filter(|p| !p.is_empty()).collect();
            // A place inside the park may stand behind it, such as US-0005@US-SD.
            let fits = |park: &&str| {
                reference(
                    park.split('@').next().unwrap_or_default(),
                    1..=4,
                    '-',
                    4..=5,
                )
            };
            match parks.iter().all(fits) {
                true => Ok(parks.join(",")),
                false => wrong("Write it like this: DE-0001"),
            }
        }
        Kind::Wwff => match reference(&capital, 3..=6, '-', 4..=4) && capital.contains("FF-") {
            true => Ok(capital),
            false => wrong("Write it like this: DLFF-0001"),
        },
        Kind::One(values) => {
            let found = values
                .iter()
                .find(|v| v.0 == capital || v.1.eq_ignore_ascii_case(value));
            match found {
                Some(found) => Ok(found.0.into()),
                None => {
                    let all: Vec<_> = values.iter().map(|v| v.1).collect();
                    wrong(&format!("Possible: {}", all.join(", ")))
                }
            }
        }
    }
}

/// What a value means, for the screen.
pub fn meaning(name: &str, value: &str) -> String {
    match field(name).map(|f| f.kind) {
        Some(Kind::One(values)) => {
            let found = values.iter().find(|v| v.0 == value);
            found.map_or(value, |v| v.1).into()
        }
        Some(Kind::Date) if dated(value).is_some() => {
            format!("{}-{}-{}", &value[..4], &value[4..6], &value[6..])
        }
        Some(Kind::Time) if is_time(value) => format!("{}:{}", &value[..2], &value[2..4]),
        _ => value.into(),
    }
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Letters or digits, something between, and digits.
fn reference(
    text: &str,
    before: std::ops::RangeInclusive<usize>,
    between: char,
    after: std::ops::RangeInclusive<usize>,
) -> bool {
    text.split_once(between).is_some_and(|(area, number)| {
        before.contains(&area.len())
            && is_word(area)
            && after.contains(&number.len())
            && number.bytes().all(|b| b.is_ascii_digit())
    })
}

/// A grid locator of two letters.
fn is_field(text: &str) -> bool {
    text.len() == 2 && text.bytes().all(|b| (b'A'..=b'R').contains(&b))
}

fn is_location(text: &str) -> bool {
    let Some((degrees, minutes)) = text.split_once(' ') else {
        return false;
    };
    let limit = match degrees.bytes().next() {
        Some(b'N' | b'S') => 90,
        Some(b'E' | b'W') => 180,
        _ => return false,
    };
    let whole = degrees[1..].parse::<u32>();
    let minutes = minutes.parse::<f64>();
    degrees.len() == 4
        && whole.is_ok_and(|d| d <= limit)
        && minutes.is_ok_and(|m| (0.0..60.0).contains(&m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_every_field_of_adif() {
        assert_eq!(fields().len(), 181);
        assert_eq!(BY_NAME.len(), 181);
        for line in lines(include_str!("../data/fields.txt")) {
            if let [_, kind, _] = line.split(" | ").collect::<Vec<_>>()[..] {
                assert!(Kind::read(kind).is_some(), "{line}");
            }
        }
        let mut names = groups();
        assert_eq!(names.len(), 11);
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 11);
        assert!(contests().iter().any(|c| c.0 == "DARC-WAG"));
        assert_eq!(mode_of("FT4"), Some("MFSK"));
        assert_eq!(mode_of("CW"), None);
        // The labels must tell the fields apart.
        let mut labels: Vec<_> = fields().iter().map(|f| f.label).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), 181);
    }

    #[test]
    fn keeps_what_fits_and_explains_the_rest() {
        for (name, typed, kept) in [
            ("CALL", "q1abc", "Q1ABC"),
            ("FREQ", "14,2", "14.2"),
            ("QSO_DATE", "2026-12-24", "20261224"),
            ("TIME_OFF", "21:47", "2147"),
            ("BAND", "70 CM", "70cm"),
            ("GRIDSQUARE", "jo40ab", "JO40AB"),
            ("LAT", "n052 30.000", "N052 30.000"),
            ("IOTA", "eu-005", "EU-005"),
            ("SOTA_REF", "dm/he-001", "DM/HE-001"),
            ("POTA_REF", "de-0001 us-12345", "DE-0001,US-12345"),
            ("MY_POTA_REF", "US-0005@US-SD", "US-0005@US-SD"),
            ("WWFF_REF", "dlff-0001", "DLFF-0001"),
            ("QSL_SENT", "yes", "Y"),
            ("QSL_SENT_VIA", "bureau", "B"),
            ("PROP_MODE", "Sporadic E", "ES"),
            ("NAME", " Jörg ", "Jörg"),
            ("CLUB", "any thing", "any thing"),
            ("CQZ", "", ""),
        ] {
            assert_eq!(check(name, typed).as_deref(), Ok(kept), "{name}");
        }
        for (name, typed) in [
            ("FREQ", "high"),
            ("CQZ", "4.5"),
            ("QSO_DATE", "24.12."),
            ("TIME_ON", "25:00"),
            ("BAND", "21m"),
            ("GRIDSQUARE", "ZZ99"),
            ("LAT", "52.5"),
            ("LON", "E190 00.000"),
            ("IOTA", "EU5"),
            ("SOTA_REF", "HE-001"),
            ("POTA_REF", "park"),
            ("WWFF_REF", "DE-0001"),
            ("QSL_RCVD", "maybe"),
        ] {
            let error = check(name, typed).unwrap_err();
            assert!(error.contains(typed), "{error}");
        }
        assert_eq!(meaning("QSL_SENT_VIA", "B"), "Bureau");
        assert_eq!(meaning("QSO_DATE", "20261224"), "2026-12-24");
        assert_eq!(meaning("TIME_ON", "214730"), "21:47");
        assert_eq!(meaning("NAME", "B"), "B");
    }

    #[test]
    fn names_own_fields() {
        assert_eq!(own_name(" Club number").as_deref(), Ok("CLUB_NUMBER"));
        assert_eq!(own_name("Kulüp").as_deref(), Ok("KULUP"));
        assert_eq!(label("CLUB_NUMBER"), "Club number");
        assert_eq!(label("CQZ"), "CQ zone");
        for wrong in ["", "1st", "a:b", "<x>", "EOR", "userdef1", "app x y"] {
            assert!(own_name(wrong).is_err(), "{wrong}");
        }
        assert!(is_own("CLUB_NUMBER"));
        assert!(!is_own("CQZ") && !is_own("APP_X_ID"));
    }
}
