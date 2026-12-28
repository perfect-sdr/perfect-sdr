// SPDX-License-Identifier: MPL-2.0

//! One contact, with the field names of ADIF 3.1. Fields the app does not know are kept as they are, so nothing is
//! lost on the way from one logbook to another.

use crate::Fields;
use crate::fields::mode_of;

/// The bands of ADIF in MHz.
pub(crate) const BANDS: [(&str, f64, f64); 33] = [
    ("2190m", 0.1357, 0.1378),
    ("630m", 0.472, 0.479),
    ("560m", 0.501, 0.504),
    ("160m", 1.8, 2.0),
    ("80m", 3.5, 4.0),
    ("60m", 5.06, 5.45),
    ("40m", 7.0, 7.3),
    ("30m", 10.1, 10.15),
    ("20m", 14.0, 14.35),
    ("17m", 18.068, 18.168),
    ("15m", 21.0, 21.45),
    ("12m", 24.89, 24.99),
    ("10m", 28.0, 29.7),
    ("8m", 40.0, 45.0),
    ("6m", 50.0, 54.0),
    ("5m", 54.000001, 69.9),
    ("4m", 70.0, 71.0),
    ("2m", 144.0, 148.0),
    ("1.25m", 222.0, 225.0),
    ("70cm", 420.0, 450.0),
    ("33cm", 902.0, 928.0),
    ("23cm", 1240.0, 1300.0),
    ("13cm", 2300.0, 2450.0),
    ("9cm", 3300.0, 3500.0),
    ("6cm", 5650.0, 5925.0),
    ("3cm", 10_000.0, 10_500.0),
    ("1.25cm", 24_000.0, 24_250.0),
    ("6mm", 47_000.0, 47_200.0),
    ("4mm", 75_500.0, 81_000.0),
    ("2.5mm", 119_980.0, 123_000.0),
    ("2mm", 134_000.0, 149_000.0),
    ("1mm", 241_000.0, 250_000.0),
    ("submm", 300_000.0, 7_500_000.0),
];

/// Name of the ham band as ADIF writes it.
pub fn band_of(hz: f64) -> Option<&'static str> {
    let mhz = hz / 1e6;
    let found = BANDS.iter().find(|b| (b.1..=b.2).contains(&mhz))?;
    Some(found.0)
}

/// Where the QSL card is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Card {
    Make,
    Sent,
    Received,
    /// None is wanted.
    None,
}

impl Card {
    pub const ALL: [Card; 4] = [Card::Make, Card::Sent, Card::Received, Card::None];

    pub fn label(self) -> &'static str {
        match self {
            Card::Make => "Make card",
            Card::Sent => "Sent",
            Card::Received => "Received",
            Card::None => "No card",
        }
    }
}

/// How somebody talked, as awards and contests see it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum ModeGroup {
    Cw,
    Phone,
    Data,
}

/// Places that keep logs and confirm contacts.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Online {
    Lotw,
    Eqsl,
    Dcl,
    Qrz,
    ClubLog,
    HrdLog,
    HamQth,
    HamlogEu,
}

impl Online {
    pub const ALL: [Online; 8] = [
        Online::Lotw,
        Online::Eqsl,
        Online::Dcl,
        Online::Qrz,
        Online::ClubLog,
        Online::HrdLog,
        Online::HamQth,
        Online::HamlogEu,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Online::Lotw => "LoTW",
            Online::Eqsl => "eQSL",
            Online::Dcl => "DCL",
            Online::Qrz => "QRZ",
            Online::ClubLog => "Club Log",
            Online::HrdLog => "HRDLog",
            Online::HamQth => "HamQTH",
            Online::HamlogEu => "HAMLOG.EU",
        }
    }

    /// State and date of sending.
    pub fn sent(self) -> (&'static str, &'static str) {
        match self {
            Online::Lotw => ("LOTW_QSL_SENT", "LOTW_QSLSDATE"),
            Online::Eqsl => ("EQSL_QSL_SENT", "EQSL_QSLSDATE"),
            Online::Dcl => ("DCL_QSL_SENT", "DCL_QSLSDATE"),
            Online::Qrz => ("QRZCOM_QSO_UPLOAD_STATUS", "QRZCOM_QSO_UPLOAD_DATE"),
            Online::ClubLog => ("CLUBLOG_QSO_UPLOAD_STATUS", "CLUBLOG_QSO_UPLOAD_DATE"),
            Online::HrdLog => ("HRDLOG_QSO_UPLOAD_STATUS", "HRDLOG_QSO_UPLOAD_DATE"),
            Online::HamQth => ("HAMQTH_QSO_UPLOAD_STATUS", "HAMQTH_QSO_UPLOAD_DATE"),
            Online::HamlogEu => ("HAMLOGEU_QSO_UPLOAD_STATUS", "HAMLOGEU_QSO_UPLOAD_DATE"),
        }
    }

    /// State and date of the confirmation, where there are any.
    pub fn received(self) -> Option<(&'static str, &'static str)> {
        match self {
            Online::Lotw => Some(("LOTW_QSL_RCVD", "LOTW_QSLRDATE")),
            Online::Eqsl => Some(("EQSL_QSL_RCVD", "EQSL_QSLRDATE")),
            Online::Dcl => Some(("DCL_QSL_RCVD", "DCL_QSLRDATE")),
            _ => None,
        }
    }

    /// Whether it has a word for a contact that was changed after it was sent.
    fn knows_changes(self) -> bool {
        self.received().is_none()
    }
}

/// Programs that people leave the house for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Activity {
    Pota,
    Sota,
    Wwff,
    Iota,
}

impl Activity {
    pub const ALL: [Activity; 4] = [
        Activity::Pota,
        Activity::Sota,
        Activity::Wwff,
        Activity::Iota,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Activity::Pota => "POTA",
            Activity::Sota => "SOTA",
            Activity::Wwff => "WWFF",
            Activity::Iota => "IOTA",
        }
    }

    /// The field for the other station and that for the own one.
    pub fn fields(self) -> (&'static str, &'static str) {
        match self {
            Activity::Pota => ("POTA_REF", "MY_POTA_REF"),
            Activity::Sota => ("SOTA_REF", "MY_SOTA_REF"),
            Activity::Wwff => ("WWFF_REF", "MY_WWFF_REF"),
            Activity::Iota => ("IOTA", "MY_IOTA"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contact {
    pub fields: Fields,
}

/// The name of the file with the sound of a contact, on the device that recorded it.
pub const RECORDING: &str = "APP_PERFECTSDR_RECORDING";
/// The logbook that a contact is in, if there are several. Contacts without it are in the first one.
pub const LOGBOOK: &str = "APP_PERFECTSDR_LOGBOOK";
/// The name of the design of its QSL card, if it is not the one that all others have.
pub const CARD_DESIGN: &str = "APP_PERFECTSDR_CARD_DESIGN";

impl Contact {
    pub fn get(&self, name: &str) -> &str {
        self.fields.get(name).map_or("", String::as_str)
    }

    /// An empty text removes the field.
    pub fn set(&mut self, name: &str, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            self.fields.remove(name);
        } else {
            self.fields.insert(name.into(), text.into());
        }
    }

    /// As `2026-12-24`, empty if unknown.
    pub fn date(&self) -> String {
        let date = self.get("QSO_DATE");
        if is_date(date) {
            format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..])
        } else {
            String::new()
        }
    }

    /// Takes `2026-12-24` and `20261224`.
    pub fn set_date(&mut self, text: &str) -> Result<(), String> {
        let digits = dated(text).ok_or(format!(
            "\"{text}\" is no date. Write it like this: 2026-12-24"
        ))?;
        self.set("QSO_DATE", &digits);
        Ok(())
    }

    /// As `21:47`, empty if unknown.
    pub fn time(&self) -> String {
        let time = self.get("TIME_ON");
        if is_time(time) {
            format!("{}:{}", &time[..2], &time[2..4])
        } else {
            String::new()
        }
    }

    /// Takes `21:47`, `21:47:30` and both without colons.
    pub fn set_time(&mut self, text: &str) -> Result<(), String> {
        let digits =
            timed(text).ok_or(format!("\"{text}\" is no time. Write it like this: 21:47"))?;
        self.set("TIME_ON", &digits);
        Ok(())
    }

    /// Contacts through a satellite are heard on another band than they are sent on. What is on the screen is the one that
    /// is heard; for the other one see [`Contact::sent_frequency`].
    fn frequency_field(&self) -> (&'static str, &'static str) {
        let heard = match self.is_satellite() {
            true => self.get("FREQ").is_empty() || !self.get("FREQ_RX").is_empty(),
            false => self.get("FREQ").is_empty() && !self.get("FREQ_RX").is_empty(),
        };
        if heard {
            ("FREQ_RX", "BAND_RX")
        } else {
            ("FREQ", "BAND")
        }
    }

    pub fn frequency(&self) -> Option<f64> {
        self.megahertz(self.frequency_field().0)
    }

    pub fn set_frequency(&mut self, hz: f64) {
        self.set_megahertz(self.frequency_field(), Some(hz));
    }

    /// The frequency in this field, in Hz.
    fn megahertz(&self, name: &str) -> Option<f64> {
        let mhz: f64 = self.get(name).parse().ok()?;
        (mhz.is_finite() && mhz > 0.0).then_some(mhz * 1e6)
    }

    fn set_megahertz(&mut self, (frequency, band): (&str, &str), hz: Option<f64>) {
        // To the hertz, without zeros at the end.
        let mhz = hz.map_or(String::new(), |hz| format!("{:.6}", hz / 1e6));
        self.set(frequency, mhz.trim_end_matches('0').trim_end_matches('.'));
        self.set(band, hz.and_then(band_of).unwrap_or(""));
        self.name_satellite_mode();
    }

    pub fn is_satellite(&self) -> bool {
        !self.get("SAT_NAME").is_empty()
    }

    /// On what the person sent, in Hz. Nothing if only the other one is known.
    pub fn sent_frequency(&self) -> Option<f64> {
        self.megahertz("FREQ")
    }

    /// On what the person listened, in Hz. Without a field of its own it is the one on which they sent.
    pub fn heard_frequency(&self) -> Option<f64> {
        self.megahertz("FREQ_RX")
            .or_else(|| self.megahertz("FREQ").filter(|_| !self.is_satellite()))
    }

    /// For a satellite, or for a station that listens beside its own frequency. What is heard stays as it is.
    pub fn set_sent_frequency(&mut self, hz: Option<f64>) {
        if self.get("FREQ_RX").is_empty() {
            for (from, to) in [("FREQ", "FREQ_RX"), ("BAND", "BAND_RX")] {
                let heard = self.get(from).to_string();
                self.set(to, &heard);
            }
        }
        self.set_megahertz(("FREQ", "BAND"), hz);
        // Without a satellite both on one frequency are just one.
        if !self.is_satellite() && (hz.is_none() || self.get("FREQ") == self.get("FREQ_RX")) {
            for (from, to) in [("FREQ_RX", "FREQ"), ("BAND_RX", "BAND")] {
                if let Some(text) = self.fields.remove(from) {
                    self.fields.insert(to.into(), text);
                }
            }
        }
    }

    /// Letters for the bands up and down, such as `S/X` for QO-100.
    fn name_satellite_mode(&mut self) {
        let letter = |band: &str| {
            Some(match band {
                "15m" => "H",
                "10m" => "A",
                "2m" => "V",
                "70cm" => "U",
                "23cm" => "L",
                "13cm" => "S",
                "6cm" => "C",
                "3cm" => "X",
                "1.25cm" => "K",
                "6mm" => "R",
                _ => return None,
            })
        };
        if !self.is_satellite() {
            return;
        }
        if let (Some(up), Some(down)) = (letter(self.get("BAND")), letter(self.get("BAND_RX"))) {
            self.set("SAT_MODE", &format!("{up}/{down}"));
        }
    }

    /// In MHz with four digits, empty if unknown.
    pub fn mhz(&self) -> String {
        self.frequency()
            .map_or(String::new(), |hz| format!("{:.4}", hz / 1e6))
    }

    /// As people write it, such as `70 cm`; the frequency outside the ham bands.
    pub fn band(&self) -> String {
        let band = [self.get("BAND"), self.get("BAND_RX")]
            .into_iter()
            .find(|b| !b.is_empty())
            .or_else(|| band_of(self.frequency()?));
        match band {
            Some(band) => {
                let unit = band
                    .find(|c: char| c.is_ascii_alphabetic())
                    .unwrap_or(band.len());
                format!("{} {}", band[..unit].trim(), band[unit..].to_lowercase())
                    .trim()
                    .to_string()
            }
            None => self
                .frequency()
                .map_or(String::new(), |hz| format!("{:.0} MHz", hz / 1e6)),
        }
    }

    /// Whether the band is one below 30 MHz.
    pub fn is_shortwave(&self) -> bool {
        let band = self.band().replace(' ', "");
        BANDS.iter().any(|b| b.0 == band && b.2 < 30.0)
            || self.frequency().is_some_and(|hz| hz < 30e6)
    }

    /// The exact kind, such as USB instead of SSB.
    pub fn mode(&self) -> &str {
        match self.get("SUBMODE") {
            "" => self.get("MODE"),
            submode => submode,
        }
    }

    /// Takes the names of ADIF and those of the receiver.
    pub fn set_mode(&mut self, name: &str) {
        let name = name.trim().to_uppercase();
        let (mode, submode) = match name.as_str() {
            "NFM" | "WFM" => ("FM", ""),
            "D-STAR" => ("DIGITALVOICE", "DSTAR"),
            _ => match mode_of(&name) {
                Some(mode) => (mode, name.as_str()),
                None => (name.as_str(), ""),
            },
        };
        self.set("MODE", mode);
        self.set("SUBMODE", submode);
    }

    /// The mode without its exact kind, also if another program wrote only that.
    pub(crate) fn plain_mode(&self) -> &str {
        let mode = self.get("MODE");
        mode_of(mode).unwrap_or(mode)
    }

    /// What awards and contests tell apart.
    pub fn mode_group(&self) -> ModeGroup {
        match self.plain_mode() {
            "CW" => ModeGroup::Cw,
            "SSB" | "FM" | "AM" | "DIGITALVOICE" | "PHONE" => ModeGroup::Phone,
            _ => ModeGroup::Data,
        }
    }

    pub fn is_ssb(&self) -> bool {
        matches!(self.get("MODE"), "SSB" | "USB" | "LSB")
    }

    /// Says through which satellite it was, or with an empty name through none.
    pub fn set_satellite(&mut self, name: &str) {
        let (was, is) = (self.is_satellite(), !name.trim().is_empty());
        self.set("SAT_NAME", name);
        let moves = match (was, is) {
            (false, true) => {
                self.set("PROP_MODE", "SAT");
                [("FREQ", "FREQ_RX"), ("BAND", "BAND_RX")]
            }
            (true, false) => {
                if self.get("PROP_MODE") == "SAT" {
                    self.set("PROP_MODE", "");
                }
                self.set("SAT_MODE", "");
                [("FREQ_RX", "FREQ"), ("BAND_RX", "BAND")]
            }
            _ => return,
        };
        // A contact that has both frequencies was filled in by someone who knew them.
        if self.get(moves[0].1).is_empty() {
            for (from, to) in moves {
                if let Some(text) = self.fields.remove(from) {
                    self.fields.insert(to.into(), text);
                }
            }
        }
        self.name_satellite_mode();
    }

    pub fn card(&self) -> Card {
        match (self.get("QSL_RCVD"), self.get("QSL_SENT")) {
            ("Y" | "V", _) => Card::Received,
            (_, "Y") => Card::Sent,
            (_, "I") => Card::None,
            _ => Card::Make,
        }
    }

    pub fn card_sent(&self) -> bool {
        self.get("QSL_SENT") == "Y"
    }

    /// `today` as `20261224`.
    pub fn set_card_sent(&mut self, sent: bool, today: &str) {
        self.set("QSL_SENT", if sent { "Y" } else { "N" });
        self.set("QSLSDATE", if sent { today } else { "" });
    }

    pub fn set_card_received(&mut self, received: bool, today: &str) {
        self.set("QSL_RCVD", if received { "Y" } else { "N" });
        self.set("QSLRDATE", if received { today } else { "" });
    }

    pub fn set_card(&mut self, card: Card, today: &str) {
        match card {
            Card::Received => self.set_card_received(true, today),
            Card::Sent => {
                self.set_card_received(false, today);
                self.set_card_sent(true, today);
            }
            Card::Make | Card::None => {
                self.set_card_received(false, today);
                self.set_card_sent(false, today);
                if card == Card::None {
                    self.set("QSL_SENT", "I");
                }
            }
        }
    }

    // Online logs

    /// Whether the contact as it is now was sent there.
    pub fn is_sent_to(&self, place: Online) -> bool {
        self.get(place.sent().0) == "Y"
    }

    /// Whether it was sent there and changed since then.
    pub fn is_outdated_at(&self, place: Online) -> bool {
        self.get(place.sent().0) == "M"
    }

    /// Whether the person does not want it there. LoTW and eQSL have a state for that; `N` means not yet there.
    pub fn is_kept_from(&self, place: Online) -> bool {
        match self.get(place.sent().0) {
            "I" => true,
            "N" => place.knows_changes(),
            _ => false,
        }
    }

    /// `today` as `20261224`.
    pub fn set_sent_to(&mut self, place: Online, sent: bool, today: &str) {
        let (state, date) = place.sent();
        self.set(state, if sent { "Y" } else { "" });
        self.set(date, if sent { today } else { "" });
    }

    pub fn is_confirmed_by(&self, place: Online) -> bool {
        let field = place.received();
        field.is_some_and(|f| matches!(self.get(f.0), "Y" | "V"))
    }

    /// Does nothing for a place that confirms nothing.
    pub fn set_confirmed_by(&mut self, place: Online, confirmed: bool, date: &str) {
        if let Some((state, day)) = place.received() {
            self.set(state, if confirmed { "Y" } else { "" });
            self.set(day, if confirmed { date } else { "" });
        }
    }

    /// Whether the other station confirmed the contact, with a card or anywhere online.
    pub fn is_confirmed(&self) -> bool {
        self.card() == Card::Received || Online::ALL.into_iter().any(|o| self.is_confirmed_by(o))
    }

    /// Notes for the online logs that the contact is no longer as it was sent, if that is so.
    pub fn compare_with(&mut self, before: &Contact) {
        let own = |c: &Contact| {
            let mut fields = c.fields.clone();
            fields.retain(|name, _| {
                let group = crate::fields::field(name).map(|f| f.group);
                !matches!(group, Some("Online logs" | "QSL card" | "Awards and clubs"))
            });
            fields
        };
        if own(self) == own(before) {
            return;
        }
        for place in Online::ALL {
            if place.knows_changes() && self.is_sent_to(place) && before.is_sent_to(place) {
                self.set(place.sent().0, "M");
            }
        }
    }

    // Activities

    /// The references of the other station.
    pub fn references(&self, activity: Activity) -> Vec<String> {
        self.referred(activity, activity.fields().0, "SIG", "SIG_INFO")
    }

    /// The own references.
    pub fn own_references(&self, activity: Activity) -> Vec<String> {
        self.referred(activity, activity.fields().1, "MY_SIG", "MY_SIG_INFO")
    }

    fn referred(&self, activity: Activity, field: &str, sig: &str, info: &str) -> Vec<String> {
        // Older programs only know the general fields.
        let text = match self.get(field) {
            "" if self.get(sig).eq_ignore_ascii_case(activity.label()) => self.get(info),
            text => text,
        };
        text.split(',')
            .map(|r| r.trim().to_uppercase())
            .filter(|r| !r.is_empty())
            .collect()
    }

    // Times

    /// The report of a listener, who heard others and did not talk with them.
    pub fn is_listened(&self) -> bool {
        self.get("SWL") == "Y"
    }

    /// When it began, in seconds since 1970.
    pub fn began(&self) -> Option<i64> {
        seconds(self.get("QSO_DATE"), self.get("TIME_ON"))
    }

    /// When it ended, if that is known.
    pub fn ended(&self) -> Option<i64> {
        let began = self.began()?;
        let time = self.get("TIME_OFF");
        match self.get("QSO_DATE_OFF") {
            // Without a date it is shorter than a day.
            "" => {
                let end = seconds(self.get("QSO_DATE"), time)?;
                // The start may have seconds that the end has not.
                Some(match end < began - began % 60 {
                    true => end + 86_400,
                    false => end.max(began),
                })
            }
            date => seconds(date, time),
        }
    }

    /// What is missing for an entry in the logbook.
    pub fn check(&self) -> Result<(), String> {
        if self.get("CALL").is_empty() {
            return Err("The callsign is missing".into());
        }
        if !is_date(self.get("QSO_DATE")) {
            return Err("The date is missing".into());
        }
        Ok(())
    }
}

/// Seconds since 1970 of a date and a time as ADIF writes them.
fn seconds(date: &str, time: &str) -> Option<i64> {
    if !is_date(date) || !is_time(time) {
        return None;
    }
    let number = |text: &str| text.parse::<i64>().ok();
    let (year, month) = (number(&date[..4])?, number(&date[4..6])?);
    // Years that begin in March, so that the day more is at the end.
    let (year, month) = match month {
        1 | 2 => (year - 1, month + 9),
        _ => (year, month - 3),
    };
    let days = 365 * year + year / 4 - year / 100
        + year / 400
        + (153 * month + 2) / 5
        + number(&date[6..])?
        - 719_469;
    let second = time.get(4..6).and_then(number).unwrap_or(0);
    Some(days * 86_400 + number(&time[..2])? * 3600 + number(&time[2..4])? * 60 + second)
}

/// A date as ADIF writes it, from `2026-12-24` or `20261224`.
pub(crate) fn dated(text: &str) -> Option<String> {
    Some(joined(text, '-', &[4, 2, 2])).filter(|d| is_date(d))
}

/// A time as ADIF writes it, from `21:47` or `2147`, with or without seconds.
pub(crate) fn timed(text: &str) -> Option<String> {
    Some(joined(text, ':', &[2, 2, 2])).filter(|t| is_time(t))
}

/// The parts of a date or time without what is between them, or nothing if a part has another length.
fn joined(text: &str, between: char, lengths: &[usize]) -> String {
    let text = text.trim();
    let mut parts = text.split(between).zip(lengths);
    if text.contains(between) && !parts.all(|(part, length)| part.len() == *length) {
        return String::new();
    }
    text.replace(between, "")
}

fn is_date(text: &str) -> bool {
    let number =
        |range: std::ops::Range<usize>| text.get(range).and_then(|t| t.parse::<u32>().ok());
    let (Some(year), Some(month), Some(day)) = (number(0..4), number(4..6), number(6..8)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    text.len() == 8
        && text.bytes().all(|b| b.is_ascii_digit())
        && year >= 1900
        && (1..=days).contains(&day)
}

/// Hours and minutes, with or without seconds.
pub(crate) fn is_time(text: &str) -> bool {
    let below = |range: std::ops::Range<usize>, limit: u32| {
        text.get(range)
            .and_then(|t| t.parse::<u32>().ok())
            .is_some_and(|n| n < limit)
    };
    matches!(text.len(), 4 | 6)
        && text.bytes().all(|b| b.is_ascii_digit())
        && below(0..2, 24)
        && below(2..4, 60)
        && (text.len() == 4 || below(4..6, 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_what_the_radio_knows() {
        let mut c = Contact::default();
        c.set_mode("NFM");
        c.set_frequency(145_500_000.0);
        assert_eq!((c.get("FREQ"), c.get("BAND")), ("145.5", "2m"));
        assert_eq!((c.band(), c.mhz()), ("2 m".into(), "145.5000".into()));
        assert_eq!(c.mode(), "FM");
        c.set_mode("USB");
        assert_eq!((c.get("MODE"), c.mode()), ("SSB", "USB"));
        c.set_mode("DMR");
        assert_eq!((c.get("MODE"), c.mode()), ("DIGITALVOICE", "DMR"));
        c.set_frequency(98.8e6);
        assert_eq!((c.get("BAND"), c.band()), ("", "99 MHz".into()));
        c.set_frequency(7.1e6);
        assert!(c.is_shortwave());
    }

    #[test]
    fn knows_that_satellites_are_heard_on_another_band() {
        let mut c = Contact::default();
        c.set_frequency(436.795e6);
        c.set_satellite("SO-50");
        assert_eq!((c.get("FREQ"), c.get("FREQ_RX")), ("", "436.795"));
        assert_eq!((c.get("BAND_RX"), c.get("PROP_MODE")), ("70cm", "SAT"));
        assert_eq!(c.band(), "70 cm");
        c.set_frequency(436.8e6);
        assert_eq!((c.get("FREQ"), c.get("FREQ_RX")), ("", "436.8"));
        c.set_satellite("");
        assert_eq!((c.get("FREQ"), c.get("PROP_MODE")), ("436.8", ""));
        // Somebody entered both.
        c.set("FREQ_RX", "10489.6");
        c.set_satellite("QO-100");
        assert_eq!((c.get("FREQ"), c.get("FREQ_RX")), ("436.8", "10489.6"));
    }

    #[test]
    fn keeps_both_frequencies_of_a_satellite() {
        let mut c = Contact::default();
        c.set_satellite("QO-100");
        c.set_frequency(10_489.6e6);
        assert_eq!((c.sent_frequency(), c.get("SAT_MODE")), (None, ""));
        c.set_sent_frequency(Some(2400.1e6));
        assert_eq!((c.get("FREQ"), c.get("BAND")), ("2400.1", "13cm"));
        assert_eq!((c.get("FREQ_RX"), c.get("BAND_RX")), ("10489.6", "3cm"));
        assert_eq!(c.get("SAT_MODE"), "S/X");
        // The one on the screen is what is heard.
        assert_eq!(c.frequency(), Some(10_489.6e6));
        c.set_frequency(10_489.7e6);
        assert_eq!(c.heard_frequency(), Some(10_489.7e6));
        assert_eq!(c.sent_frequency(), Some(2400.1e6));
        c.set_sent_frequency(None);
        assert_eq!((c.get("FREQ"), c.frequency()), ("", Some(10_489.7e6)));

        // A rare station that listens higher.
        let mut c = Contact::default();
        c.set_frequency(14.195e6);
        assert_eq!(c.heard_frequency(), Some(14.195e6));
        c.set_sent_frequency(Some(14.2e6));
        assert_eq!((c.get("FREQ"), c.get("FREQ_RX")), ("14.2", "14.195"));
        c.set_sent_frequency(Some(14.195e6));
        assert_eq!((c.get("FREQ"), c.get("FREQ_RX")), ("14.195", ""));
        c.set_sent_frequency(None);
        assert_eq!((c.get("FREQ"), c.get("BAND")), ("14.195", "20m"));
    }

    #[test]
    fn knows_what_was_sent_where() {
        let mut c = Contact::default();
        c.set("CALL", "Q1ABC");
        c.set_sent_to(Online::Lotw, true, "20261224");
        c.set_sent_to(Online::ClubLog, true, "20261224");
        c.set_confirmed_by(Online::ClubLog, true, "20261225");
        assert!(!c.is_confirmed());
        c.set_confirmed_by(Online::Lotw, true, "20261225");
        assert!(c.is_confirmed() && c.is_confirmed_by(Online::Lotw));
        assert_eq!(c.get("LOTW_QSLRDATE"), "20261225");
        let before = c.clone();
        c.set_card_sent(true, "20261226");
        c.compare_with(&before);
        assert!(c.is_sent_to(Online::ClubLog));
        c.set("NAME", "Ali");
        c.compare_with(&before);
        assert!(c.is_outdated_at(Online::ClubLog) && c.is_sent_to(Online::Lotw));
        c.set("QRZCOM_QSO_UPLOAD_STATUS", "N");
        c.set("EQSL_QSL_SENT", "N");
        assert!(c.is_kept_from(Online::Qrz) && !c.is_kept_from(Online::Eqsl));
    }

    #[test]
    fn finds_the_references_of_activities() {
        let mut c = Contact::default();
        c.set("POTA_REF", "us-0005, US-0006");
        c.set("MY_SIG", "WWFF");
        c.set("MY_SIG_INFO", "DLFF-0001");
        assert_eq!(c.references(Activity::Pota), ["US-0005", "US-0006"]);
        assert_eq!(c.own_references(Activity::Wwff), ["DLFF-0001"]);
        assert!(c.own_references(Activity::Pota).is_empty());
    }

    #[test]
    fn knows_when_it_was() {
        let mut c = Contact::default();
        assert_eq!(c.began(), None);
        c.set_date("1970-01-01").unwrap();
        c.set_time("00:01:02").unwrap();
        assert_eq!(c.began(), Some(62));
        c.set_date("2024-02-29").unwrap();
        c.set_time("23:58:30").unwrap();
        assert_eq!(c.began(), Some(1_709_251_110));
        c.set("TIME_OFF", "0003");
        assert_eq!(c.ended(), Some(1_709_251_380));
        c.set("TIME_OFF", "2358");
        assert_eq!(c.ended(), c.began());
        c.set("QSO_DATE_OFF", "20240302");
        assert_eq!(c.ended(), Some(1_709_251_080 + 2 * 86_400));
    }

    #[test]
    fn knows_the_exact_kinds_of_modes() {
        let mut c = Contact::default();
        for (name, mode, exact, group) in [
            ("ft4", "MFSK", "FT4", ModeGroup::Data),
            ("PSK63", "PSK", "PSK63", ModeGroup::Data),
            ("FT8", "FT8", "FT8", ModeGroup::Data),
            ("D-STAR", "DIGITALVOICE", "DSTAR", ModeGroup::Phone),
            ("CW", "CW", "CW", ModeGroup::Cw),
            ("Olivia 8/250", "OLIVIA", "OLIVIA 8/250", ModeGroup::Data),
        ] {
            c.set_mode(name);
            assert_eq!((c.get("MODE"), c.mode()), (mode, exact));
            assert_eq!(c.mode_group(), group, "{name}");
        }
    }

    #[test]
    fn refuses_impossible_dates_and_times() {
        let mut c = Contact::default();
        c.set_date("2024-02-29").unwrap();
        c.set_time("21:47:30").unwrap();
        assert_eq!((c.date(), c.time()), ("2024-02-29".into(), "21:47".into()));
        for wrong in [
            "2026-02-29",
            "2026-13-01",
            "26-12-24",
            "",
            "2026-1-011",
            "2026-é1",
        ] {
            assert!(c.set_date(wrong).is_err(), "{wrong}");
        }
        for wrong in ["24:00", "12:60", "9:15", "", "123:4", "+1:15"] {
            assert!(c.set_time(wrong).is_err(), "{wrong}");
        }
        assert_eq!((c.date(), c.time()), ("2024-02-29".into(), "21:47".into()));
    }

    #[test]
    fn follows_the_card() {
        let mut c = Contact::default();
        assert_eq!(c.card(), Card::Make);
        for card in Card::ALL {
            c.set_card(card, "20261224");
            assert_eq!(c.card(), card);
        }
        c.set_card(Card::Make, "20261224");
        c.set_card_received(true, "20261224");
        assert!(!c.card_sent());
        assert_eq!(c.get("QSLRDATE"), "20261224");
    }
}
