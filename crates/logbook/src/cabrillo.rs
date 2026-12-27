// SPDX-License-Identifier: MPL-2.0

//! Logs of contests as Cabrillo files, version 3 (<https://wwrof.org/cabrillo/>).

use crate::Contact;
use crate::contest::padded;

/// Marks a contact that should not be counted.
pub const NOT_CLAIMED: &str = "APP_PERFECTSDR_NOT_CLAIMED";

/// Tags of the head that have only certain values.
pub const CATEGORIES: [(&str, &[&str]); 7] = [
    ("CATEGORY-OPERATOR", &["SINGLE-OP", "MULTI-OP", "CHECKLOG"]),
    ("CATEGORY-ASSISTED", &["NON-ASSISTED", "ASSISTED"]),
    (
        "CATEGORY-BAND",
        &[
            "ALL", "160M", "80M", "40M", "20M", "15M", "10M", "6M", "4M", "2M", "432", "1.2G",
        ],
    ),
    (
        "CATEGORY-MODE",
        &["MIXED", "CW", "SSB", "RTTY", "DIGI", "FM"],
    ),
    ("CATEGORY-POWER", &["LOW", "HIGH", "QRP"]),
    (
        "CATEGORY-STATION",
        &["FIXED", "PORTABLE", "MOBILE", "EXPEDITION"],
    ),
    ("CATEGORY-TRANSMITTER", &["ONE", "TWO", "UNLIMITED"]),
];

/// The frequency in kHz on shortwave, above it the name of the band.
fn frequency(contact: &Contact) -> Option<String> {
    let band = contact.band().replace(' ', "");
    let hz = contact.sent_frequency().or_else(|| contact.frequency());
    if let Some(hz) = hz.filter(|hz| *hz < 30e6) {
        return Some(format!("{:.0}", hz / 1e3));
    }
    Some(
        match band.as_str() {
            "160m" => "1800",
            "80m" => "3500",
            "40m" => "7000",
            "20m" => "14000",
            "15m" => "21000",
            "10m" => "28000",
            "6m" => "50",
            "4m" => "70",
            "2m" => "144",
            "1.25m" => "222",
            "70cm" => "432",
            "33cm" => "902",
            "23cm" => "1.2G",
            "13cm" => "2.3G",
            "9cm" => "3.4G",
            "6cm" => "5.7G",
            "3cm" => "10G",
            "1.25cm" => "24G",
            "6mm" => "47G",
            "4mm" => "75G",
            "2.5mm" => "122G",
            "2mm" => "134G",
            "1mm" => "241G",
            "submm" => "LIGHT",
            _ => return None,
        }
        .into(),
    )
}

fn mode(contact: &Contact) -> &'static str {
    match contact.get("MODE") {
        "CW" => "CW",
        "FM" => "FM",
        "RTTY" => "RY",
        "SSB" | "USB" | "LSB" | "AM" | "DIGITALVOICE" => "PH",
        _ => "DG",
    }
}

/// Report and exchange of one side.
fn side(contact: &Contact, [report, text, number]: [&str; 3]) -> String {
    let usual = match mode(contact) {
        "PH" | "FM" => "59",
        _ => "599",
    };
    let report = match contact.get(report) {
        "" => usual,
        report => report,
    };
    let exchange = match (contact.get(text), contact.get(number).parse()) {
        ("", Ok(number)) => padded(number),
        ("", _) => "0".into(),
        (text, _) => text.to_uppercase(),
    };
    format!("{report:>3} {exchange:<6}")
}

/// Letters of other languages without their marks, because the file has none.
pub fn plain(text: &str) -> String {
    let letter = |c: char| -> String {
        match c {
            'ä' | 'ö' | 'ü' | 'Ä' | 'Ö' | 'Ü' => {
                let plain = match c.to_lowercase().next() {
                    Some('ä') => "ae",
                    Some('ö') => "oe",
                    _ => "ue",
                };
                match c.is_uppercase() {
                    true => plain[..1].to_uppercase() + &plain[1..],
                    false => plain.into(),
                }
            }
            'ß' => "ss".into(),
            'ş' | 'š' => "s".into(),
            'Ş' | 'Š' => "S".into(),
            'ç' | 'č' | 'ć' => "c".into(),
            'Ç' | 'Č' | 'Ć' => "C".into(),
            'ğ' => "g".into(),
            'Ğ' => "G".into(),
            'ı' | 'í' | 'ì' | 'î' | 'ï' => "i".into(),
            'İ' | 'Í' => "I".into(),
            'á' | 'à' | 'â' | 'ã' | 'å' | 'ą' => "a".into(),
            'Á' | 'À' | 'Â' | 'Å' => "A".into(),
            'é' | 'è' | 'ê' | 'ë' | 'ę' | 'ě' => "e".into(),
            'É' | 'È' | 'Ê' => "E".into(),
            'ó' | 'ò' | 'ô' | 'õ' | 'ø' => "o".into(),
            'Ó' | 'Ò' | 'Ô' | 'Ø' => "O".into(),
            'ú' | 'ù' | 'û' => "u".into(),
            'ñ' | 'ń' => "n".into(),
            'Ñ' => "N".into(),
            'ž' | 'ź' | 'ż' => "z".into(),
            'Ž' | 'Ż' => "Z".into(),
            'ł' => "l".into(),
            'Ł' => "L".into(),
            'ý' => "y".into(),
            'ř' => "r".into(),
            c if c.is_ascii() && !c.is_control() => c.into(),
            _ => "?".into(),
        }
    };
    text.chars().map(letter).collect()
}

/// Writes the log. `head` are tags with their values, those without a value are left out. The callsign comes from it if a
/// contact has none.
pub fn write<'a>(
    contacts: impl IntoIterator<Item = &'a Contact>,
    head: &[(&str, String)],
) -> Result<String, String> {
    let find = |tag: &str| {
        let found = head.iter().find(|h| h.0 == tag);
        found.map_or("", |h| h.1.trim())
    };
    let own = find("CALLSIGN").to_uppercase();
    if own.is_empty() {
        return Err("Enter your callsign first".into());
    }
    if find("CONTEST").is_empty() {
        return Err("Choose the contest first".into());
    }
    let mut contacts: Vec<&Contact> = contacts.into_iter().collect();
    if contacts.is_empty() {
        return Err("There is no contact in this contest".into());
    }
    contacts.sort_by_key(|c| c.began());
    let mut text = String::from("START-OF-LOG: 3.0\r\n");
    for (tag, value) in head {
        for line in value.lines().map(str::trim).filter(|l| !l.is_empty()) {
            text += &format!("{tag}: {}\r\n", plain(line));
        }
    }
    for c in contacts {
        let call = c.get("CALL").to_uppercase();
        let what = || format!("the contact with {call} on {} {}", c.date(), c.time());
        let time = c.time().replace(':', "");
        if time.is_empty() {
            return Err(format!("The time is missing in {}", what()));
        }
        let frequency = frequency(c).ok_or_else(|| format!("The band is missing in {}", what()))?;
        let station = match c.get("STATION_CALLSIGN") {
            "" => own.clone(),
            station => station.to_uppercase(),
        };
        let tag = match c.get(NOT_CLAIMED) {
            "Y" => "X-QSO",
            _ => "QSO",
        };
        let line = format!(
            "{tag}: {frequency:>5} {} {} {time} {station:<13} {} {call:<13} {}",
            mode(c),
            c.date(),
            side(c, ["RST_SENT", "STX_STRING", "STX"]),
            side(c, ["RST_RCVD", "SRX_STRING", "SRX"]),
        );
        text += &format!("{}\r\n", plain(line.trim_end()));
    }
    Ok(text + "END-OF-LOG:\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contest::{receive, send};

    fn contact() -> Contact {
        let mut c = Contact::default();
        c.set("CALL", "Q1ABC");
        c.set("QSO_DATE", "20261224");
        c.set("TIME_ON", "214730");
        c.set_frequency(14.2105e6);
        c.set_mode("USB");
        send(&mut c, "#", 7);
        receive(&mut c, "59 F10");
        c
    }

    fn head() -> Vec<(&'static str, String)> {
        vec![
            ("CALLSIGN", "n0call".into()),
            ("CONTEST", "DARC-WAG".into()),
            ("NAME", "Jörg Şen".into()),
            ("CLUB", String::new()),
            ("ADDRESS", "One street\nOne city".into()),
        ]
    }

    #[test]
    fn writes_the_columns_of_the_standard() {
        let mut late = contact();
        late.set("TIME_ON", "2300");
        late.set_mode("CW");
        late.set_frequency(144.05e6);
        late.set("STX_STRING", "");
        late.set("RST_RCVD", "");
        late.set(NOT_CLAIMED, "Y");
        late.set("STATION_CALLSIGN", "N0CALL/P");
        let text = write([&late, &contact()], &head()).unwrap();
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(
            lines,
            [
                "START-OF-LOG: 3.0",
                "CALLSIGN: n0call",
                "CONTEST: DARC-WAG",
                "NAME: Joerg Sen",
                "ADDRESS: One street",
                "ADDRESS: One city",
                "QSO: 14210 PH 2026-12-24 2147 N0CALL         59 007    Q1ABC          59 F10",
                "X-QSO:   144 CW 2026-12-24 2300 N0CALL/P      599 007    Q1ABC         599 F10",
                "END-OF-LOG:",
                "",
            ]
        );
    }

    #[test]
    fn says_what_is_missing() {
        let mut c = contact();
        assert!(write([], &head()).is_err());
        assert!(write([&c], &head()[1..]).unwrap_err().contains("callsign"));
        assert!(write([&c], &head()[..1]).unwrap_err().contains("contest"));
        c.set("FREQ", "");
        assert!(write([&c], &head()).unwrap().contains("QSO: 14000 PH"));
        c.set("BAND", "");
        assert!(write([&c], &head()).unwrap_err().contains("Q1ABC"));
        c.set("TIME_ON", "");
        assert!(write([&c], &head()).unwrap_err().contains("time"));
    }
}
