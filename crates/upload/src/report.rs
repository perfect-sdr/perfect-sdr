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
        let same = self.calls.get(&report.get("CALL").to_uppercase())?;
        let apart = |c: &&(&str, &Contact, i64)| (c.2 - time).abs();
        let fits = |c: &Contact| has_same_band(c, report) && has_same_mode(c, report);
        let near = same.iter().filter(|c| apart(c) <= APART && fits(c.1));
        near.min_by_key(apart).map(|c| c.0)
    }

    /// For a confirmation that fits no contact: the one that was probably meant, within a day, and what is different.
    pub fn nearest(&self, report: &Contact) -> Option<(&'a str, String)> {
        let time = minutes(report)?;
        let same = self.calls.get(&report.get("CALL").to_uppercase())?;
        let others = |c: &Contact| [!has_same_band(c, report), !has_same_mode(c, report)];
        let apart = |c: &&(&str, &Contact, i64)| (c.2 - time).abs();
        let near = same.iter().filter(|c| apart(c) <= DAY);
        // Of two at the same time it is the one that differs less.
        let best = near.min_by_key(|c| (apart(c), others(c.1).iter().filter(|o| **o).count()))?;
        let other = match others(best.1) {
            [true, true] => "the band and the mode are other ones",
            [true, false] => "the band is another one",
            [false, true] => "the mode is another one",
            [false, false] => "",
        };
        let time = match apart(&best) {
            0..=APART => String::new(),
            minutes @ ..120 => format!("the time differs by {minutes} minutes"),
            minutes => format!("the time differs by {} hours", (minutes + 30) / 60),
        };
        let parts: Vec<&str> = [other, &time]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect();
        let words = parts.join(", and ");
        // It fits, so there is nothing to explain.
        let first = words.get(..1)?.to_uppercase();
        Some((best.0, first + &words[1..]))
    }
}

/// So far away may a contact be that is only similar, in minutes.
const DAY: i64 = 1440;

fn has_same_band(contact: &Contact, report: &Contact) -> bool {
    let band = |c: &Contact, name: &str| c.get(name).to_lowercase();
    let wanted = band(report, "BAND");
    // Through a satellite both sides name the band they have sent on, or the one they have heard.
    let bands = [band(contact, "BAND"), band(contact, "BAND_RX")];
    wanted.is_empty() || bands.contains(&wanted) || bands.iter().all(String::is_empty)
}

fn has_same_mode(contact: &Contact, report: &Contact) -> bool {
    let (of, wanted) = (kind(contact), kind(report));
    of == wanted || of.is_empty() || wanted.is_empty()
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
        Service::Wavelog | Service::HrdLog | Service::HamQth | Service::Qrzcq => None,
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
            // Lists of only confirmed contacts have the first one, whole logs the second.
            Service::Lotw => match report.get("QSLRDATE") {
                "" => report.get("LOTW_QSLRDATE"),
                date => date,
            },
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
        if service == Service::Lotw {
            for name in CREDITS {
                let all = with_credits(c.get(name), report.get(name));
                c.set(name, &all);
            }
        }
    });
    *contact != old
}

/// The awards that count this contact, and those that were applied for. The last two name them as LoTW does.
const CREDITS: [&str; 4] = [
    "CREDIT_GRANTED",
    "CREDIT_SUBMITTED",
    "APP_LOTW_CREDIT_GRANTED",
    "APP_LOTW_CREDIT_SUBMITTED",
];

/// Adds credits to those that were there, such as `DXCC:lotw` to `DXCC:card,WAS:card`, which gives
/// `DXCC:card&lotw,WAS:card`. LoTW does not know what was given for cards, so nothing is taken away.
fn with_credits(old: &str, new: &str) -> String {
    let mut all: Vec<(&str, Vec<&str>)> = Vec::new();
    let credits = old.split(',').chain(new.split(','));
    for credit in credits.map(str::trim).filter(|c| !c.is_empty()) {
        let (award, ways) = credit.split_once(':').unwrap_or((credit, ""));
        let place = all.iter().position(|a| a.0.eq_ignore_ascii_case(award));
        let place = place.unwrap_or_else(|| {
            all.push((award, Vec::new()));
            all.len() - 1
        });
        let known = &mut all[place].1;
        for way in ways.split('&').map(str::trim).filter(|w| !w.is_empty()) {
            if !known.iter().any(|k| k.eq_ignore_ascii_case(way)) {
                known.push(way);
            }
        }
    }
    let one = |(award, ways): &(&str, Vec<&str>)| match ways.is_empty() {
        true => award.to_string(),
        false => format!("{award}:{}", ways.join("&")),
    };
    all.iter().map(one).collect::<Vec<_>>().join(",")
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
    fn explains_why_a_confirmation_fits_no_contact() {
        let one = contact("DL0ABC", "20261231", "2355", "20m", "SSB");
        let two = contact("DL0ABC", "20261231", "1200", "40m", "CW");
        let three = contact("DL0ABC", "20261231", "1200", "20m", "FT8");
        let index = Index::new([("1", &one), ("2", &two), ("3", &three)]);
        let near = |date, time, band, mode| {
            let report = contact("dl0abc", date, time, band, mode);
            index.nearest(&report)
        };
        let is = |id, words: &str| Some((id, words.to_string()));
        assert_eq!(
            near("20261231", "2350", "40m", "USB"),
            is("1", "The band is another one")
        );
        assert_eq!(
            near("20270101", "0005", "20m", "CW"),
            is("1", "The mode is another one")
        );
        assert_eq!(
            near("20270101", "0042", "20m", "SSB"),
            is("1", "The time differs by 47 minutes")
        );
        assert_eq!(
            near("20261231", "2055", "15m", "FT8"),
            is(
                "1",
                "The band and the mode are other ones, and the time differs by 3 hours"
            )
        );
        // Of two at the same time the one that is more alike.
        assert_eq!(
            near("20261231", "1201", "15m", "FT8"),
            is("3", "The band is another one")
        );
        assert_eq!(near("20261231", "2355", "20m", "SSB"), None);
        assert_eq!(near("20270102", "0000", "20m", "SSB"), None);
        assert_eq!(
            index.nearest(&contact("DL0ABD", "20261231", "2355", "20m", "SSB")),
            None
        );
    }

    #[test]
    fn credits_are_only_added() {
        let both = with_credits("DXCC:card, WAS:card", "dxcc:lotw,WAS_BAND:lotw,WAS:card");
        assert_eq!(both, "DXCC:card&lotw,WAS:card,WAS_BAND:lotw");
        assert_eq!(with_credits("DXCC", ""), "DXCC");
        assert_eq!(with_credits("", ""), "");
        let mut mine = contact("DL0ABC", "20261231", "2355", "20m", "SSB");
        mine.set("CREDIT_GRANTED", "DXCC:card");
        let mut report = mine.clone();
        report.set("CREDIT_GRANTED", "WAS:lotw");
        report.set("CREDIT_SUBMITTED", "DXCC:lotw");
        report.set("APP_LOTW_CREDIT_GRANTED", "WAS");
        assert!(confirm(Service::Lotw, &mut mine, &report, "20270101"));
        let credits = CREDITS.map(|name| mine.get(name).to_string());
        assert_eq!(credits, ["DXCC:card,WAS:lotw", "DXCC:lotw", "WAS", ""]);
        assert!(!confirm(Service::Lotw, &mut mine, &report, "20270102"));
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
