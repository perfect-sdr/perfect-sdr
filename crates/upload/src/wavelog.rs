// SPDX-License-Identifier: MPL-2.0

//! Wavelog and Cloudlog, which people run on servers of their own. Written from <https://docs.wavelog.org/developer/api/>
//! and from how both, which are under the MIT license, answer.

use perfect_sdr_logbook::Contact;
use serde_json::{Value, json};

use crate::mark::full_record;
use crate::report::read;
use crate::web::{Reply, plain};
use crate::{Account, Answer, Confirmed, Halt, Item, OnAir, Tell, Web, in_groups};

const NAME: &str = "Wavelog";
const GROUP: usize = 50;
/// Contacts in one answer, as many as they give by themselves. Older ones order them by time and not by number, so
/// that smaller pages would leave some out.
const PAGE: usize = 20_000;

/// The address of the server without what people copy along with it.
fn base(account: &Account) -> String {
    let address = account.place.trim().trim_end_matches('/');
    let address = address.strip_suffix("/index.php").unwrap_or(address);
    match address.contains("://") {
        true => address.into(),
        false => format!("https://{address}"),
    }
}

pub fn check(account: &Account) -> Result<(), String> {
    let address = base(account);
    if account.place.trim().is_empty() {
        return Err("Enter the address of your server".into());
    }
    if !address.starts_with("https://")
        && !(address.starts_with("http://") && perfect_sdr_sync::is_private(&address))
    {
        return Err(
            "Without https:// everybody on the way could read the key. http:// is only for your own network".into(),
        );
    }
    match account.station.trim().parse::<u32>() {
        Ok(_) => Ok(()),
        Err(_) => {
            Err("Enter the station ID, the number in the address of the station location".into())
        }
    }
}

fn ask(web: &Web, account: &Account, what: &str, body: &Value) -> Result<Reply, Halt> {
    let address = format!("{}/index.php/api/{what}", base(account));
    let headers = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
    ];
    web.ask(
        NAME,
        "POST",
        &address,
        &headers,
        body.to_string().as_bytes(),
    )
}

pub fn upload(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    in_groups(items, GROUP, tell, &mut |group| {
        let line = |item: &&Item| full_record(&item.contact, &account.call);
        let body = json!({
            "key": account.secret(),
            "station_profile_id": account.station.trim(),
            "type": "adif",
            "string": group.iter().map(line).collect::<Vec<_>>().join("\n"),
        });
        understand(&ask(web, account, "qso", &body)?, group.len())
    })
}

fn understand(reply: &Reply, count: usize) -> Result<Option<Answer>, Halt> {
    let answer = reply.json();
    let messages = answer["messages"].as_array().into_iter().flatten();
    let messages: Vec<_> = messages.filter_map(Value::as_str).collect();
    let why = plain(&messages.join(" "));
    match (reply.status, answer["status"].as_str()) {
        (200 | 201, Some("created")) => {
            // Cloudlog says created and tells only in the messages that it was not.
            let taken = answer["imported_count"].as_u64();
            if taken.is_none_or(|n| n as usize >= count) {
                return Ok(Some(Answer::Sent(String::new())));
            }
        }
        (400, Some("abort")) => {}
        (200 | 201 | 400, None) => {
            return Err(Halt::Stop(format!(
                "{NAME} gives an answer that makes no sense. Is it the right address?"
            )));
        }
        (200, _) => {
            let why = plain(answer["reason"].as_str().unwrap_or_default());
            return Err(Halt::Stop(format!("{NAME}: {why}")));
        }
        _ => {
            let why = answer["reason"].as_str().unwrap_or_default();
            return Err(reply.halt(NAME, why));
        }
    }
    if count > 1 {
        return Ok(None);
    }
    Ok(Some(if why.to_lowercase().contains("duplicate") {
        Answer::Known
    } else if why.is_empty() {
        Answer::Refused(format!("{NAME} does not say why"))
    } else {
        Answer::Refused(why)
    }))
}

/// Fetches all confirmed contacts each time. Its list goes by when a contact was entered, not when it was confirmed.
pub fn confirmations(web: &Web, account: &Account) -> Result<Confirmed, Halt> {
    let filter = json!(["lotw", "eqsl", "qsl"]);
    let contacts = fetch(web, account, Some(filter), "tell what is confirmed")?;
    let next = String::new();
    Ok(Confirmed { contacts, next })
}

pub fn whole_log(web: &Web, account: &Account) -> Result<Vec<Contact>, Halt> {
    fetch(web, account, None, "give its contacts back")
}

/// Fetches page by page. `what` is what a server that is too old cannot do.
fn fetch(
    web: &Web,
    account: &Account,
    filter: Option<Value>,
    what: &str,
) -> Result<Vec<Contact>, Halt> {
    let mut contacts = Vec::new();
    let mut from = 0;
    loop {
        let mut body = json!({
            "key": account.secret(),
            "station_id": account.station.trim(),
            "fetchfromid": from,
            "limit": PAGE,
        });
        if let Some(filter) = &filter {
            body["qsl_filter"] = filter.clone();
        }
        let reply = ask(web, account, "get_contacts_adif", &body)?;
        let answer = reply.json();
        match reply.status {
            200 if answer.is_object() => {}
            404 => {
                return Err(Halt::Stop(format!(
                    "{NAME}: this server is too old to {what}"
                )));
            }
            _ => {
                let why = answer["reason"].as_str().unwrap_or_default();
                return Err(reply.halt(NAME, why));
            }
        }
        let adif = answer["adif"].as_str().unwrap_or_default();
        if adif.is_empty() {
            break;
        }
        contacts.extend(read(adif.as_bytes()).map_err(|e| Halt::later(format!("{NAME}: {e}")))?);
        let number = |name: &str| {
            let value = &answer[name];
            value.as_u64().or_else(|| value.as_str()?.parse().ok())
        };
        match (number("lastfetchedid"), number("exported_qsos")) {
            (Some(last), Some(count)) if last > from && count as usize >= PAGE => from = last,
            _ => break,
        }
    }
    Ok(contacts)
}

/// They ask for it when the frequency or the mode changes, not every second.
pub fn on_air(web: &Web, account: &Account, now: &OnAir) -> Result<(), Halt> {
    let radio = match now.radio.trim() {
        "" => "Perfect SDR",
        radio => radio,
    };
    let body = json!({
        "key": account.secret(),
        "radio": radio,
        "frequency": now.hz.round() as u64,
        "mode": now.mode.trim(),
    });
    let reply = ask(web, account, "radio", &body)?;
    let answer = reply.json();
    let why = plain(answer["reason"].as_str().unwrap_or_default());
    match (reply.status, answer["status"].as_str()) {
        (200, Some("success")) => Ok(()),
        (200, Some(_)) => Err(Halt::Stop(format!("{NAME}: {why}"))),
        (200, None) => Err(Halt::Stop(format!(
            "{NAME} gives an answer that makes no sense. Is it the right address?"
        ))),
        _ => Err(reply.halt(NAME, &why)),
    }
}
