// SPDX-License-Identifier: MPL-2.0

//! The logbook of QRZ.com, written from <https://www.qrz.com/docs/logbook/QRZLogbookAPI.html>. It needs a subscription.

use std::collections::BTreeMap;

use perfect_sdr_logbook::Contact;

use crate::mark::{Mark, record};
use crate::report::{moment, read};
use crate::web::{as_sent, plain};
use crate::{Account, Answer, Confirmed, Halt, Item, Service, Tell, Web};

const NAME: &str = "QRZ";
/// Contacts in one answer, as they recommend.
const PAGE: usize = 250;

const FIELDS: [&str; 8] = [
    "RESULT", "REASON", "LOGIDS", "LOGID", "COUNT", "DATA", "ADIF", "EXTENDED",
];

type Fields = BTreeMap<&'static str, String>;

/// Reads `NAME=value&NAME=value`. Values are not encoded, and ADIF has `&` in it, so only the known names count.
fn understand(text: &str) -> Fields {
    let mut starts = Vec::new();
    for name in FIELDS {
        let start = format!("{name}=");
        for (at, _) in text.match_indices(&start) {
            if at == 0 || text.as_bytes()[at - 1] == b'&' {
                starts.push((at, name, at + start.len()));
            }
        }
    }
    starts.sort_unstable();
    let ends = starts.iter().skip(1).map(|s| s.0 - 1);
    let ends: Vec<usize> = ends.chain([text.len()]).collect();
    let values = starts.iter().zip(ends);
    values
        .map(|((_, name, from), to)| (*name, text[*from..to].trim().to_string()))
        .collect()
}

fn ask(web: &Web, account: &Account, action: &str, more: &[(&str, &str)]) -> Result<Fields, Halt> {
    let mut form = vec![("KEY", account.secret()), ("ACTION", action)];
    form.extend(more);
    let reply = web.form(NAME, &format!("{}/api", web.places.qrz), &form)?;
    if reply.status != 200 {
        return Err(reply.halt(NAME, ""));
    }
    let fields = understand(&reply.text());
    let why = fields.get("REASON").map_or("", String::as_str);
    // The key itself is nothing for the screen.
    let why = plain(&why.replace(account.secret(), "(key)"));
    let lower = why.to_lowercase();
    match fields.get("RESULT").map(String::as_str) {
        Some("AUTH") => Err(Halt::Stop(format!(
            "{NAME} refuses the access. Its logbook needs a subscription. {why}"
        ))),
        Some("FAIL")
            if ["api key", "access key", "subscription"]
                .iter()
                .any(|w| lower.contains(w)) =>
        {
            Err(Halt::Stop(format!("{NAME}: {why}")))
        }
        Some(_) => Ok(fields),
        None => Err(Halt::later(format!(
            "{NAME} gives an answer that makes no sense"
        ))),
    }
}

pub fn upload(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(web.pause);
        }
        let line = record(&item.contact, &account.call);
        let mut form = vec![("ADIF", line.as_str())];
        let before = Mark::read(Service::Qrz, &item.contact);
        // Only what this app has sent is written over.
        if before
            .as_ref()
            .is_some_and(|m| m.has_same_key(&item.contact))
        {
            form.push(("OPTION", "REPLACE"));
        }
        let fields = ask(web, account, "INSERT", &form)?;
        let get = |name: &str| fields.get(name).cloned().unwrap_or_default();
        let why = plain(&get("REASON"));
        let answer = match get("RESULT").as_str() {
            "OK" | "REPLACE" => {
                let number = match get("LOGID") {
                    number if number.is_empty() => get("LOGIDS"),
                    number => number,
                };
                Answer::Sent(number)
            }
            _ if why.to_lowercase().contains("duplicate") => Answer::Known,
            _ if why.is_empty() => Answer::Refused(format!("{NAME} does not say why")),
            _ => Answer::Refused(why),
        };
        // With another callsign, time or band it is a new contact there. The wrong one goes once the right one is in.
        let old = before.filter(|m| !m.has_same_key(&item.contact) && !m.number.is_empty());
        if let Some(old) = old
            && let Answer::Sent(new) = &answer
            && *new != old.number
        {
            ask(web, account, "DELETE", &[("LOGIDS", &old.number)])?;
        }
        if !tell(&item.id, answer) {
            return Ok(());
        }
    }
    Ok(())
}

pub fn confirmations(
    web: &Web,
    account: &Account,
    since: &str,
    now: f64,
) -> Result<Confirmed, Halt> {
    let mut which = "STATUS:CONFIRMED,".to_string();
    if !since.is_empty() {
        which += &format!("MODSINCE:{since},");
    }
    let contacts = fetch(web, account, &which)?;
    let next = moment(now - 86_400.0)[..10].to_string();
    Ok(Confirmed { contacts, next })
}

/// All that is there. Their option `ALL` does not go together with pages, and without it they give the same.
pub fn whole_log(web: &Web, account: &Account) -> Result<Vec<Contact>, Halt> {
    fetch(web, account, "")
}

/// Fetches page by page. `which` has options that choose, each with a comma after it.
fn fetch(web: &Web, account: &Account, which: &str) -> Result<Vec<Contact>, Halt> {
    let mut contacts = Vec::new();
    let mut from = 0u64;
    loop {
        let option = format!("{which}MAX:{PAGE},AFTERLOGID:{from}");
        let fields = ask(web, account, "FETCH", &[("OPTION", &option)])?;
        let adif = fields.get("ADIF").map_or("", String::as_str);
        // They write it as for a web page.
        let adif = adif
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&");
        if adif.trim().is_empty() {
            let failed = fields.get("RESULT").is_some_and(|r| r == "FAIL");
            let none = fields.get("COUNT").is_some_and(|c| c == "0");
            match fields.get("REASON").filter(|_| failed && !none) {
                Some(why) if !means_none(why) => {
                    return Err(Halt::later(format!("{NAME}: {}", plain(why))));
                }
                _ => break,
            }
        }
        let found = numbers(&adif);
        let page = read(adif.as_bytes()).map_err(|e| Halt::later(format!("{NAME}: {e}")))?;
        contacts.extend(page);
        match found.iter().max() {
            Some(last) if found.len() >= PAGE && *last >= from => from = last + 1,
            _ => break,
        }
        std::thread::sleep(web.pause);
    }
    Ok(contacts)
}

/// They say `FAIL` for nothing found as well as for a real problem, and do not write down the words.
fn means_none(why: &str) -> bool {
    let why = why.to_lowercase();
    why.trim().is_empty() || why.contains("found") || why.contains("exist")
}

/// The numbers of the contacts in a file. Two that look the same count as two.
fn numbers(adif: &str) -> Vec<u64> {
    let lower = adif.to_ascii_lowercase();
    let parts = lower.split("<app_qrzlog_logid:").skip(1);
    let number = |part: &str| {
        let text = part.split_once('>')?.1;
        let end = text
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(text.len());
        text[..end].parse().ok()
    };
    parts.filter_map(number).collect()
}

pub fn remove(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(web.pause);
        }
        let mark = Mark::read(Service::Qrz, &item.contact);
        let numbers = match mark.map(|m| m.number).filter(|n| !n.is_empty()) {
            Some(number) => vec![number],
            None => look_up(web, account, &as_sent(Service::Qrz, &item.contact))?,
        };
        let answer = match numbers.as_slice() {
            [] => Answer::Known,
            [number] => delete(web, account, number)?,
            _ => Answer::Refused(format!(
                "{NAME} has several contacts like this, delete the right one there"
            )),
        };
        if !tell(&item.id, answer) {
            return Ok(());
        }
    }
    Ok(())
}

fn delete(web: &Web, account: &Account, number: &str) -> Result<Answer, Halt> {
    let fields = ask(web, account, "DELETE", &[("LOGIDS", number)])?;
    let why = fields.get("REASON").map_or("", String::as_str);
    Ok(match fields.get("RESULT").map(String::as_str) {
        Some("OK") => Answer::Sent(String::new()),
        // Some of those that were asked for are not there, and only one was.
        Some("PARTIAL") => Answer::Known,
        _ if means_none(why) => Answer::Known,
        _ => Answer::Refused(plain(why)),
    })
}

/// The numbers of a contact that was there before the app sent it, or that another program has sent.
fn look_up(web: &Web, account: &Account, contact: &Contact) -> Result<Vec<String>, Halt> {
    let call = contact.get("CALL").to_uppercase();
    let found = fetch(web, account, &format!("CALL:{call},"))?;
    let band = |c: &Contact| c.get("BAND").to_lowercase();
    let same = |c: &&Contact| {
        c.get("CALL").eq_ignore_ascii_case(&call)
            && c.date() == contact.date()
            && c.time().get(..5) == contact.time().get(..5)
            && (band(contact).is_empty() || band(c) == band(contact))
    };
    let number = |c: &Contact| c.get("APP_QRZLOG_LOGID").to_string();
    let numbers = found.iter().filter(same).map(number);
    Ok(numbers.filter(|n| !n.is_empty()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_with_signs_in_them() {
        let fields = understand("ADIF=&lt;call:4&gt;XX1X&lt;eor&gt;&RESULT=OK&COUNT=1&LOGIDS=7");
        assert_eq!(fields["ADIF"], "&lt;call:4&gt;XX1X&lt;eor&gt;");
        assert_eq!(
            (fields["RESULT"].as_str(), fields["LOGIDS"].as_str()),
            ("OK", "7")
        );
        assert!(!fields.contains_key("LOGID"));
        assert!(understand("<html>").is_empty());
    }

    #[test]
    fn finds_the_numbers() {
        assert_eq!(
            numbers("<app_qrzlog_logid:2>17<eor><APP_QRZLOG_LOGID:1>9 <eor>"),
            [17, 9]
        );
    }
}
