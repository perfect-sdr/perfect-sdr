// SPDX-License-Identifier: MPL-2.0

//! What a contact says about where it was sent to.
//!
//! ADIF has fields for this, which other programs know too. Beside them is a note with what exactly was sent, so that a
//! contact that is corrected later can be corrected at the service as well.

use perfect_sdr_logbook::Contact;

use crate::Service;

/// What a service shows of a contact. If one of these changes, it is sent again.
const SHOWN: [&str; 13] = [
    "CALL",
    "QSO_DATE",
    "TIME_ON",
    "BAND",
    "FREQ",
    "MODE",
    "SUBMODE",
    "RST_SENT",
    "RST_RCVD",
    "GRIDSQUARE",
    "SAT_NAME",
    "PROP_MODE",
    "STATION_CALLSIGN",
];

/// By these a service finds a contact again.
pub(crate) const KEY: [&str; 6] = ["CALL", "QSO_DATE", "TIME_ON", "BAND", "MODE", "SUBMODE"];

/// What all services get to know, if it is there. The name, the address and notes about the other person stay here.
const PUBLIC: [&str; 47] = [
    "CALL",
    "QSO_DATE",
    "TIME_ON",
    "QSO_DATE_OFF",
    "TIME_OFF",
    "BAND",
    "BAND_RX",
    "FREQ",
    "FREQ_RX",
    "MODE",
    "SUBMODE",
    "RST_SENT",
    "RST_RCVD",
    "GRIDSQUARE",
    "PROP_MODE",
    "SAT_NAME",
    "SAT_MODE",
    "TX_PWR",
    "DXCC",
    "CONT",
    "CQZ",
    "ITUZ",
    "STATE",
    "CNTY",
    "IOTA",
    "SOTA_REF",
    "POTA_REF",
    "WWFF_REF",
    "SIG",
    "SIG_INFO",
    "CONTEST_ID",
    "STX",
    "SRX",
    "STX_STRING",
    "SRX_STRING",
    "STATION_CALLSIGN",
    "OPERATOR",
    "MY_GRIDSQUARE",
    "MY_DXCC",
    "MY_CQ_ZONE",
    "MY_ITU_ZONE",
    "MY_STATE",
    "MY_CNTY",
    "MY_IOTA",
    "MY_SOTA_REF",
    "MY_POTA_REF",
    "MY_WWFF_REF",
];

/// Where a contact stands with a service.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Missing,
    /// It was corrected after it was sent.
    Changed,
    There,
    /// It is not to be sent.
    Unwanted,
}

/// What was sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    sum: String,
    /// The number of the contact at the service, if it gives numbers.
    pub number: String,
    /// The fields of [`KEY`] at that time.
    key: Vec<String>,
}

impl Mark {
    fn field(service: Service) -> String {
        format!("APP_PERFECTSDR_ONLINE_{}", name(service))
    }

    pub fn read(service: Service, contact: &Contact) -> Option<Self> {
        let mut parts = contact.get(&Self::field(service)).split('|');
        let mut next = || parts.next().map(String::from);
        Some(Self {
            sum: next().filter(|s| !s.is_empty())?,
            number: next()?,
            key: parts.map(String::from).collect(),
        })
    }

    fn write(&self, service: Service, contact: &mut Contact) {
        let text = format!("{}|{}|{}", self.sum, self.number, self.key.join("|"));
        contact.set(&Self::field(service), &text);
    }

    /// The contact as the service knows it.
    pub(crate) fn before(&self) -> Contact {
        let mut contact = Contact::default();
        for (name, text) in KEY.into_iter().zip(&self.key) {
            contact.set(name, text);
        }
        contact
    }

    /// Whether the service would still find the contact.
    pub(crate) fn has_same_key(&self, contact: &Contact) -> bool {
        let new = key(contact);
        let same = |(a, b): (&String, &String)| a.eq_ignore_ascii_case(b);
        self.key.len() == new.len() && self.key.iter().zip(&new).all(same)
    }
}

fn key(contact: &Contact) -> Vec<String> {
    let clean = |name: &str| contact.get(name).replace('|', "");
    KEY.map(clean).into()
}

/// Changes if something changes that a service shows. It is the same in every version of the app (FNV-1a).
pub fn sum(contact: &Contact) -> String {
    let mut sum = 0xcbf2_9ce4_8422_2325_u64;
    for name in SHOWN {
        let text = contact.get(name).to_uppercase();
        for byte in text.bytes().chain([0]) {
            sum = (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{sum:016x}")
}

fn name(service: Service) -> &'static str {
    match service {
        Service::Lotw => "LOTW",
        Service::Eqsl => "EQSL",
        Service::Qrz => "QRZ",
        Service::ClubLog => "CLUBLOG",
        Service::HrdLog => "HRDLOG",
        Service::Wavelog => "WAVELOG",
        Service::HamQth => "HAMQTH",
        Service::Qrzcq => "QRZCQ",
    }
}

/// The fields of ADIF that say whether and when a contact was sent.
fn fields(service: Service) -> [&'static str; 2] {
    match service {
        Service::Lotw => ["LOTW_QSL_SENT", "LOTW_QSLSDATE"],
        Service::Eqsl => ["EQSL_QSL_SENT", "EQSL_QSLSDATE"],
        Service::Qrz => ["QRZCOM_QSO_UPLOAD_STATUS", "QRZCOM_QSO_UPLOAD_DATE"],
        Service::ClubLog => ["CLUBLOG_QSO_UPLOAD_STATUS", "CLUBLOG_QSO_UPLOAD_DATE"],
        Service::HrdLog => ["HRDLOG_QSO_UPLOAD_STATUS", "HRDLOG_QSO_UPLOAD_DATE"],
        Service::Wavelog => [
            "APP_PERFECTSDR_WAVELOG_STATUS",
            "APP_PERFECTSDR_WAVELOG_DATE",
        ],
        Service::HamQth => ["HAMQTH_QSO_UPLOAD_STATUS", "HAMQTH_QSO_UPLOAD_DATE"],
        Service::Qrzcq => ["APP_PERFECTSDR_QRZCQ_STATUS", "APP_PERFECTSDR_QRZCQ_DATE"],
    }
}

pub fn state(service: Service, contact: &Contact) -> State {
    let status = contact.get(fields(service)[0]).to_uppercase();
    let is_qsl = matches!(service, Service::Lotw | Service::Eqsl);
    match status.as_str() {
        // For cards N only means that none was sent yet.
        "I" => State::Unwanted,
        "N" if !is_qsl => State::Unwanted,
        "Y" | "M" => match Mark::read(service, contact) {
            Some(mark) if mark.sum != sum(contact) => State::Changed,
            // The logbook notes with M that anything was changed. If it was only a comment, that is fine.
            Some(_) => State::There,
            None if status == "M" => State::Changed,
            None => State::There,
        },
        _ => State::Missing,
    }
}

/// Notes that the contact never goes to this service.
pub fn keep_from(service: Service, contact: &mut Contact) {
    let word = match service {
        // For cards N only means that none was sent yet.
        Service::Lotw | Service::Eqsl => "I",
        _ => "N",
    };
    contact.set(fields(service)[0], word);
}

/// Notes that the service has the contact as `sent` says. `contact` can have been changed meanwhile, and is to be sent
/// again then. `today` is as `20261224`.
pub fn note_sent(
    service: Service,
    contact: &mut Contact,
    sent: &Contact,
    number: &str,
    today: &str,
) {
    let [status, date] = fields(service);
    contact.set(status, "Y");
    contact.set(date, today);
    let old = Mark::read(service, contact).map(|m| m.number);
    let number = match number {
        "" => old.unwrap_or_default(),
        number => number.replace('|', ""),
    };
    let mark = Mark {
        sum: sum(sent),
        number,
        key: key(sent),
    };
    mark.write(service, contact);
}

/// Changes something that the services need not know, for example what they said themselves.
pub(crate) fn alter_quietly(contact: &mut Contact, run: impl FnOnce(&mut Contact)) {
    let before = sum(contact);
    let marks = Service::ALL.map(|s| Mark::read(s, contact).filter(|m| m.sum == before));
    run(contact);
    let after = sum(contact);
    for (service, mark) in Service::ALL.into_iter().zip(marks) {
        if let Some(mark) = mark {
            let sum = after.clone();
            Mark { sum, ..mark }.write(service, contact);
        }
    }
}

/// The contact as a line of ADIF with what is meant for everybody. Without the note who made it, it is `call`.
pub(crate) fn record(contact: &Contact, call: &str) -> String {
    let mut public = Contact::default();
    for name in PUBLIC {
        public.set(name, contact.get(name));
    }
    if public.get("STATION_CALLSIGN").is_empty() {
        public.set("STATION_CALLSIGN", &call.to_uppercase());
    }
    line(&public)
}

/// Everything in the contact, for a server of the person.
pub(crate) fn full_record(contact: &Contact, call: &str) -> String {
    let mut full = contact.clone();
    full.fields
        .retain(|name, _| !name.starts_with("APP_PERFECTSDR_"));
    if full.get("STATION_CALLSIGN").is_empty() {
        full.set("STATION_CALLSIGN", &call.to_uppercase());
    }
    line(&full)
}

pub(crate) fn line(contact: &Contact) -> String {
    // The programs that read this count letters, not bytes.
    let field =
        |(name, text): (&String, &String)| format!("<{name}:{}>{text} ", text.chars().count());
    let fields: String = contact.fields.iter().map(field).collect();
    fields + "<EOR>"
}

/// A file with a head for these lines.
pub(crate) fn file(lines: &[String]) -> String {
    format!(
        "Logbook of Perfect SDR\n<ADIF_VER:5>3.1.4 <PROGRAMID:11>Perfect SDR <EOH>\n{}\n",
        lines.join("\n")
    )
}
