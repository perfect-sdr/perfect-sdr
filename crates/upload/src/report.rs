// SPDX-License-Identifier: MPL-2.0

//! Finds the contacts that a service says are confirmed, and notes it in them.

use std::collections::HashMap;

use perfect_sdr_logbook::{Contact, adif};

use crate::Service;
use crate::mark::alter_quietly;

/// So many minutes may the clocks of two stations differ, as LoTW allows.
const APART: i64 = 30;

/// When a contact was made, in minutes since 1970.
pub fn minutes(contact: &Contact) -> Option<i64> {
    let (date, time) = (contact.date(), contact.time());
    let number = |text: &str, range: std::ops::Range<usize>| -> Option<i64> {
        text.get(range)?.parse().ok()
    };
    let (year, month, day) = (
        number(&date, 0..4)?,
        number(&date, 5..7)?,
        number(&date, 8..10)?,
    );
    // Days in a calendar whose years begin in March.
    let year = if month < 3 { year - 1 } else { year };
    let days =
        365 * year + year / 4 - year / 100 + year / 400 + (153 * ((month + 9) % 12) + 2) / 5 + day
            - 1
            - 719_468;
    Some(days * 1440 + number(&time, 0..2)? * 60 + number(&time, 3..5)?)
}

/// Services write the same mode in different ways, so only this has to be the same.
fn kind(contact: &Contact) -> &'static str {
    match contact.get("MODE").to_uppercase().as_str() {
        "" => "",
        "CW" => "CW",
        "SSB" | "USB" | "LSB" | "AM" | "FM" | "DIGITALVOICE" | "DV" | "PHONE" | "PH" | "DMR"
        | "C4FM" | "DSTAR" => "PHONE",
        _ => "DATA",
    }
}

/// The logbook, ordered so that a contact is found quickly.
pub struct Index<'a> {
    calls: HashMap<String, Vec<(&'a str, &'a Contact, i64)>>,
}

impl<'a> Index<'a> {
    pub fn new(contacts: impl IntoIterator<Item = (&'a str, &'a Contact)>) -> Self {
        let mut calls: HashMap<String, Vec<_>> = HashMap::new();
        for (id, contact) in contacts {
            if let Some(time) = minutes(contact) {
                let call = contact.get("CALL").to_uppercase();
                calls.entry(call).or_default().push((id, contact, time));
            }
        }
        Self { calls }
    }

    /// The id of the contact that is meant.
    pub fn find(&self, report: &Contact) -> Option<&'a str> {
        let time = minutes(report)?;
        let band = |c: &Contact, name: &str| c.get(name).to_lowercase();
        let (wanted, wanted_kind) = (band(report, "BAND"), kind(report));
        let fits = |c: &Contact| {
            // Through a satellite both sides name the band they have sent on, or the one they have heard.
            let bands = [band(c, "BAND"), band(c, "BAND_RX")];
            let same_band =
                wanted.is_empty() || bands.contains(&wanted) || bands.iter().all(String::is_empty);
            let of = kind(c);
            same_band && (of == wanted_kind || of.is_empty() || wanted_kind.is_empty())
        };
        let same = self.calls.get(&report.get("CALL").to_uppercase())?;
        let apart = |c: &&(&str, &Contact, i64)| (c.2 - time).abs();
        let near = same.iter().filter(|c| apart(c) <= APART && fits(c.1));
        near.min_by_key(apart).map(|c| c.0)
    }
}

/// What is confirmed, by which field, and which one has the date.
const QSL: [[&str; 2]; 3] = [
    ["LOTW_QSL_RCVD", "LOTW_QSLRDATE"],
    ["EQSL_QSL_RCVD", "EQSL_QSLRDATE"],
    ["QSL_RCVD", "QSLRDATE"],
];

/// The fields of ADIF that say whether and when a service has confirmed a contact.
fn field(service: Service) -> Option<[&'static str; 2]> {
    match service {
        Service::Lotw => Some(QSL[0]),
        Service::Eqsl => Some(QSL[1]),
        Service::Qrz => Some(["QRZCOM_QSO_DOWNLOAD_STATUS", "QRZCOM_QSO_DOWNLOAD_DATE"]),
        Service::ClubLog => Some([
            "APP_PERFECTSDR_CLUBLOG_MATCH",
            "APP_PERFECTSDR_CLUBLOG_MATCH_DATE",
        ]),
        // It passes on what the others say.
        Service::Wavelog | Service::HrdLog | Service::HamQth => None,
    }
}

fn is_yes(contact: &Contact, name: &str) -> bool {
    matches!(contact.get(name).to_uppercase().as_str(), "Y" | "V")
}

/// Whether the service has confirmed this contact. Wavelog counts what any of the others has confirmed.
pub fn is_confirmed(service: Service, contact: &Contact) -> bool {
    match (field(service), service) {
        (Some([status, _]), _) => is_yes(contact, status),
        (None, Service::Wavelog) => QSL.iter().any(|q| is_yes(contact, q[0])),
        _ => false,
    }
}

/// Notes in a contact what the service says, and tells whether anything about it is new. `today` is as `20261224`.
pub fn confirm(service: Service, contact: &mut Contact, report: &Contact, today: &str) -> bool {
    let old = contact.clone();
    alter_quietly(contact, |c| {
        let mut confirm = |[status, date]: [&str; 2], from: &str| {
            if !is_yes(c, status) {
                c.set(status, "Y");
                c.set(date, if from.is_empty() { today } else { from });
            }
        };
        let from = match service {
            Service::Lotw => report.get("QSLRDATE"),
            Service::Eqsl => report.get("EQSL_QSLRDATE"),
            _ => "",
        };
        match (field(service), service) {
            (Some(both), _) => confirm(both, from),
            (None, Service::Wavelog) => {
                for [status, date] in QSL {
                    if is_yes(report, status) {
                        confirm([status, date], report.get(date));
                    }
                }
            }
            _ => {}
        }
        // The other station knows best where it was. What the person has written stays.
        let more: &[&str] = match service {
            Service::Lotw => &[
                "GRIDSQUARE",
                "VUCC_GRIDS",
                "DXCC",
                "COUNTRY",
                "CONT",
                "CQZ",
                "ITUZ",
                "STATE",
                "CNTY",
                "IOTA",
            ],
            Service::Eqsl => &["GRIDSQUARE", "EQSL_AG"],
            _ => &[],
        };
        for name in more {
            if c.get(name).is_empty() {
                c.set(name, report.get(name));
            }
        }
        if service == Service::Lotw && !report.get("CREDIT_GRANTED").is_empty() {
            c.set("CREDIT_GRANTED", report.get("CREDIT_GRANTED"));
        }
    });
    *contact != old
}

/// The contacts in a file from a service.
pub(crate) fn read(file: &[u8]) -> Result<Vec<Contact>, String> {
    adif::import(file, []).map(|found| found.contacts)
}

/// A value in the head of a file, or anywhere before the first contact.
pub(crate) fn head(file: &str, name: &str) -> Option<String> {
    let lower = file.to_ascii_lowercase();
    let start = lower.find(&format!("<{}:", name.to_ascii_lowercase()))? + name.len() + 2;
    let end = start + file.get(start..)?.find('>')?;
    let length = file[start..end].split(':').next()?.trim().parse().ok()?;
    let text: String = file[end + 1..].chars().take(length).collect();
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

/// A moment as `2026-12-24 21:47`, in UTC.
pub(crate) fn moment(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as i64;
    let (days, rest) = (seconds / 86_400 + 719_468, seconds % 86_400);
    // The other way round than above.
    let era = days / 146_097;
    let of_era = days % 146_097;
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month < 3);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        rest / 3600,
        rest / 60 % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(call: &str, date: &str, time: &str, band: &str, mode: &str) -> Contact {
        let mut c = Contact::default();
        for (name, text) in [
            ("CALL", call),
            ("QSO_DATE", date),
            ("TIME_ON", time),
            ("BAND", band),
            ("MODE", mode),
        ] {
            c.set(name, text);
        }
        c
    }

    #[test]
    fn counts_time_as_the_calendar_does() {
        let at = |date, time| minutes(&contact("X", date, time, "", ""));
        assert_eq!(at("19700101", "0000"), Some(0));
        assert_eq!(at("20261224", "2147"), Some(1_798_148_820 / 60));
        assert_eq!(moment(1_798_148_820.0), "2026-12-24 21:47");
        assert_eq!(moment(951_782_400.0), "2000-02-29 00:00");
        assert_eq!(at("", "0000"), None);
        // Over the end of a year.
        assert_eq!(
            at("20270101", "0005").unwrap() - at("20261231", "2355").unwrap(),
            10
        );
    }

    #[test]
    fn finds_the_contact_that_is_meant() {
        let one = contact("DL0ABC", "20261231", "2355", "20m", "SSB");
        let two = contact("DL0ABC", "20270101", "0010", "20m", "SSB");
        let other = contact("DL0ABC", "20261231", "2355", "40m", "CW");
        let mut heard = contact("SV0AA", "20261231", "1200", "", "FM");
        heard.set("BAND_RX", "70cm");
        let all = [("1", &one), ("2", &two), ("3", &other), ("4", &heard)];
        let index = Index::new(all);
        let find =
            |call, date, time, band, mode| index.find(&contact(call, date, time, band, mode));
        assert_eq!(find("dl0abc", "20270101", "0009", "20M", "USB"), Some("2"));
        assert_eq!(
            find("DL0ABC", "20261231", "2350", "20m", "PHONE"),
            Some("1")
        );
        assert_eq!(find("DL0ABC", "20270101", "0001", "40m", "CW"), Some("3"));
        assert_eq!(find("DL0ABC", "20261231", "2355", "20m", "FT8"), None);
        assert_eq!(find("DL0ABC", "20261231", "2300", "20m", "SSB"), None);
        assert_eq!(find("DL0ABD", "20261231", "2355", "20m", "SSB"), None);
        assert_eq!(find("SV0AA", "20261231", "1201", "70cm", "FM"), Some("4"));
        assert_eq!(find("SV0AA", "20261231", "1201", "2m", "FM"), None);
    }

    #[test]
    fn reads_the_head_of_a_file() {
        let file = "x\n<PROGRAMID:4>LoTW\n<APP_LoTW_LASTQSL:19>2026-12-24 21:47:03\n<eoh>";
        assert_eq!(
            head(file, "app_lotw_lastqsl").as_deref(),
            Some("2026-12-24 21:47:03")
        );
        assert_eq!(head(file, "NOTHING"), None);
        assert_eq!(head("<A:x>1", "A"), None);
    }
}
