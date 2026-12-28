// SPDX-License-Identifier: MPL-2.0

//! Club Log, written from its pages about the REST API at
//! <https://clublog.org/support/knowledgebase/rest-api/>, mainly the one with all operations:
//! <https://clublog.org/support/knowledgebase/rest-api/for-llms/club-log-api-information-for-llms/>.
//!
//! The older way with an e-mail address, a password and a key of the program is not for new programs any more.
//!
//! They lock out programs that go on after an error. So after most of them nothing more is sent before the person has
//! done something, and after "wait" as long as they say.

use perfect_sdr_logbook::Contact;
use serde_json::{Value, json};

use crate::mark::{Mark, record};
use crate::report::moment;
use crate::web::{Reply, as_sent, plain, query};
use crate::{Account, Answer, Confirmed, Halt, Item, Service, Tell, Web, is_call};

const NAME: &str = "Club Log";
/// The most they take in one request.
const GROUP: usize = 100;
const PAGE: &str = "1000";

fn ask(
    web: &Web,
    account: &Account,
    method: &str,
    path: &str,
    body: &Value,
) -> Result<Reply, Halt> {
    let address = format!("{}/api/v1/{path}", web.places.club_log);
    let key = format!("Bearer {}", account.secret());
    // They want the callsign of the account, which can have logs of other callsigns too.
    let owner = Some(account.user()).filter(|user| is_call(user));
    let name = web.name_with(owner.unwrap_or(account.call.trim()));
    let headers = [
        ("Authorization", key.as_str()),
        ("User-Agent", &name),
        ("Content-Type", "application/json"),
    ];
    web.ask(
        NAME,
        method,
        &address,
        &headers,
        body.to_string().as_bytes(),
    )
}

fn message(value: &Value) -> String {
    let places = [
        &value["message"],
        &value["error"]["message"],
        &value["error"],
    ];
    let text = places.into_iter().find_map(Value::as_str);
    plain(text.unwrap_or_default())
}

/// They allow 60 requests in a minute.
fn wait(web: &Web) {
    std::thread::sleep(web.pause * 5);
}

fn is_test(answer: &Value) -> bool {
    answer["test_mode"] == true
}

fn only_for_tests() -> Halt {
    Halt::Stop(format!(
        "{NAME}: this key is only for tests, nothing was kept. Make another one"
    ))
}

/// The answer of a request that has to work.
fn fine(reply: &Reply) -> Result<Value, Halt> {
    let answer = reply.json();
    match reply.status {
        200 if is_test(&answer) => Err(only_for_tests()),
        200 => Ok(answer),
        _ => Err(reply.halt(NAME, &message(&answer))),
    }
}

/// Deletes up to a hundred contacts by their numbers, and tells which of them were not there.
fn delete(web: &Web, account: &Account, numbers: &[u64]) -> Result<Vec<u64>, Halt> {
    let body = json!({"qsoids": numbers});
    let answer = fine(&ask(web, account, "POST", "qso/deletions", &body)?)?;
    let mut rows = answer["results"].as_array().into_iter().flatten();
    if rows.clone().any(is_test) {
        return Err(only_for_tests());
    }
    // Each comes back as deleted or as not found.
    let missing = rows.by_ref().filter(|r| r["status"] == "not_found");
    Ok(missing
        .filter_map(|r| number(&r["qsoid"])?.parse().ok())
        .collect())
}

fn number(value: &Value) -> Option<String> {
    match value {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

pub fn upload(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    let call = account.call.trim().to_uppercase();
    for (i, group) in items.chunks(GROUP).enumerate() {
        if i > 0 {
            wait(web);
        }
        let one = |item: &&Item| json!({"call": call, "adif": record(&item.contact, &call)});
        let all: Vec<Value> = group.iter().map(one).collect();
        let reply = ask(web, account, "POST", "qso/batch", &json!({"qsos": all}))?;
        let answer = fine(&reply)?;
        let results = answer["results"]
            .as_array()
            .filter(|r| r.len() == group.len());
        let results = results
            .ok_or_else(|| Halt::Stop(format!("{NAME} gives an answer that makes no sense")))?;
        if results.iter().any(is_test) {
            return Err(only_for_tests());
        }
        let mut wrong = Vec::new();
        for (item, result) in group.iter().zip(results) {
            let number = number(&result["qsoid"]).unwrap_or_default();
            let why = message(result);
            let kept = !why.to_lowercase().contains("dropped");
            let answer = match result["status"].as_str() {
                Some("created" | "updated") if kept => Answer::Sent(number),
                Some("duplicate") => match number.is_empty() {
                    true => Answer::Known,
                    false => Answer::Sent(number),
                },
                _ if why.is_empty() => Answer::Refused(format!("{NAME} does not say why")),
                _ => Answer::Refused(why),
            };
            // One that was corrected is another contact there.
            if let Answer::Sent(new) = &answer
                && let Some(old) = Mark::read(Service::ClubLog, &item.contact)
                && !old.has_same_key(&item.contact)
                && old.number != *new
                && let Ok(old) = old.number.parse::<u64>()
            {
                wrong.push(old);
            }
            if !tell(&item.id, answer) {
                return Ok(());
            }
        }
        if !wrong.is_empty() {
            wait(web);
            delete(web, account, &wrong)?;
        }
    }
    Ok(())
}

/// Contacts that are in the logs of both stations.
pub fn confirmations(
    web: &Web,
    account: &Account,
    since: &str,
    now: f64,
) -> Result<Confirmed, Halt> {
    // A slash stays as it is, they say.
    let path = format!("logs/{}/matches", account.call.trim().to_uppercase());
    let mut contacts = Vec::new();
    let mut cursor = String::new();
    loop {
        let mut fields = vec![("limit", PAGE)];
        if !since.is_empty() {
            fields.push(("since", since));
        }
        if !cursor.is_empty() {
            fields.push(("cursor", &cursor));
        }
        let path = format!("{path}?{}", query(&fields));
        let reply = ask(web, account, "GET", &path, &Value::Null)?;
        let answer = fine(&reply)?;
        let rows = ["matches", "qsos", "results"].map(|name| answer[name].as_array());
        let rows = rows.into_iter().flatten().next();
        let rows =
            rows.ok_or_else(|| Halt::Stop(format!("{NAME} gives an answer that makes no sense")))?;
        contacts.extend(rows.iter().filter_map(read));
        match answer["next_cursor"].as_str() {
            Some(next) if !next.is_empty() && next != cursor => cursor = next.into(),
            _ => break,
        }
        wait(web);
    }
    let next = moment(now - 86_400.0)[..10].to_string();
    Ok(Confirmed { contacts, next })
}

/// Their description names what is in a row, but not how it is called there. These are the names of their other lists.
fn read(row: &Value) -> Option<Contact> {
    let text = |names: &[&str]| -> Option<String> {
        names.iter().find_map(|name| match &row[*name] {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
    };
    let mut contact = Contact::default();
    contact.set("CALL", &text(&["dxcall", "callsign", "call"])?);
    // 2026-01-02T14:03:00Z
    let time = text(&["datetime", "qso_date", "time"])?;
    contact.set_date(time.get(..10)?).ok()?;
    contact.set_time(time.get(11..16)?).ok()?;
    // 20 means 20 m, and 70, 23 and 13 mean centimetres.
    let band = text(&["band"]).unwrap_or_default().to_lowercase();
    let band = match band.as_str() {
        "70" | "23" | "13" => format!("{band}cm"),
        band if band.ends_with('m') || band.is_empty() => band.into(),
        band => format!("{band}m"),
    };
    contact.set("BAND", &band);
    // 1 is Morse, 2 is speech and 3 is data.
    let mode = match text(&["mode"]).unwrap_or_default().to_uppercase().as_str() {
        "1" | "C" | "CW" => "CW".into(),
        "2" | "P" => "PHONE".into(),
        "3" | "D" => "DATA".into(),
        mode => mode.to_string(),
    };
    contact.set("MODE", &mode);
    Some(contact)
}

/// They delete only by their own numbers. Without one the contact has to be looked up first.
pub fn remove(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    let mut asked = false;
    for group in items.chunks(GROUP) {
        let mut found = Vec::new();
        for item in group {
            let mark = Mark::read(Service::ClubLog, &item.contact);
            if let Some(number) = mark.and_then(|m| m.number.parse().ok()) {
                found.push((item, number));
                continue;
            }
            if std::mem::replace(&mut asked, true) {
                wait(web);
            }
            let sent = as_sent(Service::ClubLog, &item.contact);
            let answer = match look_up(web, account, &sent)?.as_slice() {
                [number] => {
                    found.push((item, *number));
                    continue;
                }
                [] => Answer::Known,
                _ => Answer::Refused(format!(
                    "{NAME} has several contacts like this, delete the right one there"
                )),
            };
            if !tell(&item.id, answer) {
                return Ok(());
            }
        }
        if found.is_empty() {
            continue;
        }
        if std::mem::replace(&mut asked, true) {
            wait(web);
        }
        let numbers: Vec<u64> = found.iter().map(|f| f.1).collect();
        let missing = delete(web, account, &numbers)?;
        for (item, number) in found {
            let answer = match missing.contains(&number) {
                true => Answer::Known,
                false => Answer::Sent(String::new()),
            };
            if !tell(&item.id, answer) {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// The numbers of the contacts with this station on this band within this minute.
fn look_up(web: &Web, account: &Account, contact: &Contact) -> Result<Vec<u64>, Halt> {
    let (date, time) = (contact.date(), contact.time());
    let Some(minute) = time.get(..5).filter(|_| !date.is_empty()) else {
        return Err(Halt::Stop(
            "The date and the time of the contact are missing".into(),
        ));
    };
    let [from, to] = ["00", "59"].map(|second| format!("{date}T{minute}:{second}Z"));
    let call = contact.get("CALL").to_uppercase();
    let mut fields = vec![("dxcall", call.as_str()), ("from", &from), ("to", &to)];
    if !contact.get("BAND").is_empty() {
        fields.push(("band", contact.get("BAND")));
    }
    let own = account.call.trim().to_uppercase();
    let path = format!("logs/{own}/qsos?{}", query(&fields));
    let answer = fine(&ask(web, account, "GET", &path, &Value::Null)?)?;
    let rows = answer["qsos"]
        .as_array()
        .ok_or_else(|| Halt::Stop(format!("{NAME} gives an answer that makes no sense")))?;
    let numbers = rows
        .iter()
        .filter_map(|r| number(&r["qsoid"])?.parse().ok());
    Ok(numbers.collect())
}
