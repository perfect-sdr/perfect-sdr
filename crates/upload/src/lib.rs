// SPDX-License-Identifier: MPL-2.0

//! Sends contacts to online logbooks and fetches which of them were confirmed there.
//!
//! [`upload`] tells after each contact what became of it, and stops the whole work with a [`Halt`] if going on makes no
//! sense. What was sent is noted in the contact itself, see [`State`], so a contact that waits is simply one without
//! such a note: nothing is lost without a connection, and other devices of the person know it too.
//!
//! The services are written from their public descriptions. `docs/online-logs.md` names them.

mod club_log;
mod eqsl;
mod ham_qth;
mod hrd_log;
mod lotw;
mod mark;
mod qrz;
mod report;
mod wavelog;
mod web;

#[cfg(test)]
mod test;

use std::time::Duration;

use perfect_sdr_logbook::Contact;

pub use lotw::{Location, find_tqsl, locations};
pub use mark::{Mark, State, note_sent, state, sum};
pub use report::{Index, confirm, is_confirmed, minutes};
pub use web::{Places, Web};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub enum Service {
    Lotw,
    Eqsl,
    Qrz,
    ClubLog,
    HrdLog,
    Wavelog,
    HamQth,
}

impl Service {
    pub const ALL: [Self; 7] = [
        Self::Lotw,
        Self::Eqsl,
        Self::Qrz,
        Self::ClubLog,
        Self::HrdLog,
        Self::Wavelog,
        Self::HamQth,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Lotw => "LoTW",
            Self::Eqsl => "eQSL",
            Self::Qrz => "QRZ",
            Self::ClubLog => "Club Log",
            Self::HrdLog => "HRDLog",
            Self::Wavelog => "Wavelog",
            Self::HamQth => "HamQTH",
        }
    }

    /// LoTW takes only what the program TQSL has signed, and there is none for phones and tablets.
    pub fn can_send(self) -> bool {
        self != Self::Lotw || !cfg!(any(target_os = "ios", target_os = "android"))
    }

    /// Whether it tells which contacts were confirmed.
    pub fn can_confirm(self) -> bool {
        !matches!(self, Self::HrdLog | Self::HamQth)
    }

    /// Whether the band that somebody has sent on has to be known.
    fn wants_band(self) -> bool {
        self != Self::HrdLog
    }
}

/// How to get into one service with one own callsign.
#[derive(Clone, PartialEq, Default)]
pub struct Account {
    /// The own callsign that the contacts were made with.
    pub call: String,
    /// The name for signing in, if it is not the callsign.
    pub user: String,
    /// A password, a key or a code.
    pub secret: String,
    /// The address of the server, or for LoTW where the program TQSL is, if it cannot be found.
    pub place: String,
    /// The station location in TQSL, the QTH nickname at eQSL, or the number of the station in Wavelog.
    pub station: String,
}

impl Account {
    fn user(&self) -> &str {
        match self.user.trim() {
            "" => self.call.trim(),
            user => user,
        }
    }

    fn secret(&self) -> &str {
        self.secret.trim()
    }

    /// What is missing before anything can be sent.
    pub fn can_send(&self, service: Service) -> Result<(), String> {
        if !service.can_send() {
            return Err(
                "Sending to LoTW needs the program TQSL, which runs only on computers".into(),
            );
        }
        match service {
            Service::Lotw => lotw::check(self),
            _ => self.has_access(service),
        }
    }

    /// What is missing before confirmations can be fetched.
    pub fn can_confirm(&self, service: Service) -> Result<(), String> {
        match service.can_confirm() {
            true => self.has_access(service),
            false => Err(format!(
                "{} does not tell which contacts are confirmed",
                service.label()
            )),
        }
    }

    fn has_access(&self, service: Service) -> Result<(), String> {
        if !is_call(self.call.trim()) {
            return Err("Enter your callsign in Callsign and place first".into());
        }
        if self.secret().is_empty() {
            let what = match service {
                Service::Lotw => "the user name and the password of the LoTW website",
                Service::Eqsl => "the password of eQSL",
                Service::HrdLog => "the upload code that HRDLog has sent you",
                Service::Wavelog => "the address, the API key and the station ID of your server",
                _ => "the API key",
            };
            return Err(format!("Enter {what}"));
        }
        // The keys of these are a part of the head, which takes nothing else.
        let in_head = matches!(service, Service::ClubLog | Service::HamQth);
        if in_head && !self.secret().chars().all(|c| c.is_ascii_graphic()) {
            return Err("This is not an API key, look for spaces or other letters in it".into());
        }
        match service {
            Service::Wavelog => wavelog::check(self),
            _ => Ok(()),
        }
    }
}

/// Only what is safe as a part of an address.
fn is_call(call: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || c == '/';
    !call.is_empty() && call.chars().all(fits) && call.split('/').all(|part| !part.is_empty())
}

/// A contact that is to be sent.
pub struct Item {
    /// Its id in the logbook.
    pub id: String,
    pub contact: Contact,
}

/// What became of one contact.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// It is there, with the number that the service has given it.
    Sent(String),
    /// It was there already.
    Known,
    /// The service does not want it, and says why.
    Refused(String),
}

/// Why none of the other contacts can be sent either.
#[derive(Clone, Debug, PartialEq)]
pub enum Halt {
    /// It may work later, for example with a connection. Some services say how long to wait.
    Later(String, Option<Duration>),
    /// It cannot work before the person has changed something. Asking again and again would get them locked out.
    Stop(String),
}

impl Halt {
    fn later(why: impl Into<String>) -> Self {
        Self::Later(why.into(), None)
    }
}

/// Takes what became of a contact, by its id, and says whether to go on.
pub type Tell<'a> = &'a mut dyn FnMut(&str, Answer) -> bool;

/// Sends these contacts, all made with the callsign of the account.
pub fn upload(
    web: &Web,
    service: Service,
    account: &Account,
    items: &[Item],
    tell: Tell,
) -> Result<(), Halt> {
    account.can_send(service).map_err(Halt::Stop)?;
    let mut fine = Vec::new();
    for item in items {
        match check(service, &item.contact) {
            Ok(()) => fine.push(item),
            Err(why) => {
                if !tell(&item.id, Answer::Refused(why)) {
                    return Ok(());
                }
            }
        }
    }
    if fine.is_empty() {
        return Ok(());
    }
    match service {
        Service::Lotw => lotw::upload(web, account, &fine, tell),
        Service::Eqsl => eqsl::upload(web, account, &fine, tell),
        Service::Qrz => qrz::upload(web, account, &fine, tell),
        Service::ClubLog => club_log::upload(web, account, &fine, tell),
        Service::HrdLog => hrd_log::upload(web, account, &fine, tell),
        Service::Wavelog => wavelog::upload(web, account, &fine, tell),
        Service::HamQth => ham_qth::upload(web, account, &fine, tell),
    }
}

/// What every service needs to know.
fn check(service: Service, contact: &Contact) -> Result<(), String> {
    contact.check()?;
    if contact.time().is_empty() {
        return Err("The time is missing".into());
    }
    if contact.get("MODE").is_empty() {
        return Err("The mode is missing".into());
    }
    if service.wants_band() && contact.get("BAND").is_empty() && contact.get("FREQ").is_empty() {
        return Err("The band you sent on is missing".into());
    }
    Ok(())
}

/// Contacts that were confirmed, as the service has them.
#[derive(Debug, Default)]
pub struct Confirmed {
    pub contacts: Vec<Contact>,
    /// What to give the next time as `since`. Empty if the service always sends all.
    pub next: String,
}

/// Fetches what was confirmed since the last time; `since` is empty the first time. `now` is in seconds since 1970.
pub fn confirmations(
    web: &Web,
    service: Service,
    account: &Account,
    since: &str,
    now: f64,
) -> Result<Confirmed, Halt> {
    account.can_confirm(service).map_err(Halt::Stop)?;
    match service {
        Service::Lotw => lotw::confirmations(web, account, since),
        Service::Eqsl => eqsl::confirmations(web, account, since, now),
        Service::Qrz => qrz::confirmations(web, account, since, now),
        Service::ClubLog => club_log::confirmations(web, account, since, now),
        Service::Wavelog => wavelog::confirmations(web, account),
        Service::HrdLog | Service::HamQth => Ok(Confirmed::default()),
    }
}

/// Sends a group and tells what became of all of it, or nothing if they did not all fare the same.
type SendGroup<'a> = &'a mut dyn FnMut(&[&Item]) -> Result<Option<Answer>, Halt>;

/// Sends in groups to a service that only says how many of a group it has taken. If it does not want all, the group is
/// halved until it is clear which ones. Those that arrived meanwhile are known the second time, which does no harm.
fn in_groups(items: &[&Item], size: usize, tell: Tell, send: SendGroup) -> Result<(), Halt> {
    let mut groups: Vec<&[&Item]> = items.chunks(size).rev().collect();
    while let Some(group) = groups.pop() {
        match send(group)? {
            Some(answer) => {
                for item in group {
                    if !tell(&item.id, answer.clone()) {
                        return Ok(());
                    }
                }
            }
            None if group.len() > 1 => {
                let (first, second) = group.split_at(group.len() / 2);
                groups.extend([second, first]);
            }
            None => return Err(Halt::later("The answer makes no sense")),
        }
    }
    Ok(())
}
