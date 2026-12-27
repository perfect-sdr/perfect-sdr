// SPDX-License-Identifier: MPL-2.0

//! Club Log, written from its pages about the REST API at <https://clublog.org/support/knowledgebase/>.
//!
//! They lock out programs that go on after an error. So after most of them nothing more is sent before the person has
//! done something, and after "wait" as long as they say.

use perfect_sdr_logbook::Contact;
use serde_json::{Value, json};

use crate::mark::{Mark, record};
use crate::report::moment;
use crate::web::{Reply, plain, query};
use crate::{Account, Answer, Confirmed, Halt, Item, Service, Tell, Web};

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
    let name = web.name_with(account.call.trim());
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

pub fn upload(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    let call = account.call.trim().to_uppercase();
    for (i, group) in items.chunks(GROUP).enumerate() {
        if i > 0 {
            // They allow one in a second.
            std::thread::sleep(web.pause * 5);
        }
        let one = |item: &&Item| json!({"call": call, "adif": record(&item.contact, &call)});
        let all: Vec<Value> = group.iter().map(one).collect();
        let reply = ask(web, account, "POST", "qso/batch", &json!({"qsos": all}))?;
        let answer = reply.json();
        if reply.status != 200 {
            return Err(reply.halt(NAME, &message(&answer)));
        }
        let results = answer["results"]
            .as_array()
            .filter(|r| r.len() == group.len());
        let results = results
            .ok_or_else(|| Halt::Stop(format!("{NAME} gives an answer that makes no sense")))?;
        if results.iter().any(|r| r["test_mode"] == true) {
            return Err(Halt::Stop(format!(
                "{NAME}: this key is only for tests, nothing was kept. Make another one"
            )));
        }
        let mut wrong = Vec::new();
        for (item, result) in group.iter().zip(results) {
            let number = match &result["qsoid"] {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.clone(),
                _ => String::new(),
            };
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
            let reply = ask(
                web,
                account,
                "POST",
                "qso/deletions",
                &json!({"qsoids": wrong}),
            )?;
            if reply.status != 200 {
                return Err(reply.halt(NAME, &message(&reply.json())));
            }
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
        let answer = reply.json();
        if reply.status != 200 {
            return Err(reply.halt(NAME, &message(&answer)));
        }
        let rows = ["matches", "qsos", "results"].map(|name| answer[name].as_array());
        let rows = rows.into_iter().flatten().next();
        let rows =
            rows.ok_or_else(|| Halt::Stop(format!("{NAME} gives an answer that makes no sense")))?;
        contacts.extend(rows.iter().filter_map(read));
        match answer["next_cursor"].as_str() {
            Some(next) if !next.is_empty() && next != cursor => cursor = next.into(),
            _ => break,
        }
        std::thread::sleep(web.pause * 5);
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
