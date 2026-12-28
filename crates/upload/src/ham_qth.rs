// SPDX-License-Identifier: MPL-2.0

//! HamQTH.com, written from <https://www.hamqth.com/developers.php>. Uploading a file would replace the whole log there,
//! so contacts go one by one.

use std::time::Duration;

use perfect_sdr_logbook::{Contact, band_of};
use serde_json::{Map, Value, json};

use crate::mark::Mark;
use crate::web::{Reply, as_sent, plain, query};
use crate::{Account, Answer, Halt, Item, OnAir, Service, Tell, Web};

const NAME: &str = "HamQTH";
/// How soon to try again if it did not like what was on the air. They want 5 seconds at least.
const SOON: Duration = Duration::from_secs(30);

/// Where single contacts are added, changed and deleted.
const QSO: &str = "log/qso";

/// What it keeps of a contact.
const KEPT: [&str; 20] = [
    "CALL",
    "QSO_DATE",
    "TIME_ON",
    "TIME_OFF",
    "BAND",
    "FREQ",
    "MODE",
    "SUBMODE",
    "RST_SENT",
    "RST_RCVD",
    "GRIDSQUARE",
    "MY_GRIDSQUARE",
    "IOTA",
    "TX_PWR",
    "DXCC",
    "CQZ",
    "ITUZ",
    "CONT",
    "STATE",
    "CNTY",
];

fn fields(contact: &Contact) -> Value {
    let one = |name: &&str| {
        let text = match (*name, contact.get(name)) {
            // It knows hours and minutes.
            ("TIME_ON" | "TIME_OFF", time) => time.get(..4).unwrap_or(time),
            (_, text) => text,
        };
        let there = !text.is_empty();
        there.then(|| (name.to_lowercase(), Value::from(text)))
    };
    KEPT.iter().filter_map(one).collect::<Map<_, _>>().into()
}

/// By these it finds a contact.
fn key(contact: &Contact) -> [(&'static str, String); 5] {
    let time = contact.get("TIME_ON");
    // Not every contact names its band.
    let band = match contact.get("BAND") {
        "" => contact.frequency().and_then(band_of).unwrap_or_default(),
        band => band,
    };
    // It keeps both sidebands as one mode.
    let mode = match contact.get("MODE") {
        "USB" | "LSB" => "SSB",
        mode => mode,
    };
    [
        ("call", contact.get("CALL").into()),
        ("qso_date", contact.get("QSO_DATE").into()),
        ("time_on", time.get(..4).unwrap_or(time).into()),
        ("band", band.into()),
        ("mode", mode.into()),
    ]
}

/// What it says is wrong.
fn problem(reply: &Reply) -> String {
    let problem = reply.json();
    let mut names = ["detail", "title"].into_iter();
    plain(names.find_map(|n| problem[n].as_str()).unwrap_or_default())
}

fn refusal(why: String) -> Answer {
    match why.is_empty() {
        true => Answer::Refused(format!("{NAME} does not say why")),
        false => Answer::Refused(why),
    }
}

fn ask(
    web: &Web,
    account: &Account,
    method: &str,
    path: &str,
    body: &Value,
) -> Result<Reply, Halt> {
    let address = format!("{}/api/v2/{path}", web.places.ham_qth);
    let key = format!("Bearer {}", account.secret());
    let headers = [
        ("Authorization", key.as_str()),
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

pub fn upload(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    let call = account.call.trim().to_uppercase();
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(web.pause);
        }
        let new = json!({"callsign": call, "qso": fields(&item.contact)});
        let mut reply = None;
        if let Some(before) = Mark::read(Service::HamQth, &item.contact) {
            let mut change = new.clone();
            let before = key(&before.before()).map(|(name, text)| (name.into(), text.into()));
            change["original"] = Value::Object(before.into_iter().collect());
            // Without it the contact is not there any more and has to be added again.
            reply = Some(ask(web, account, "PUT", QSO, &change)?).filter(|r| r.status != 404);
        }
        let reply = match reply {
            Some(reply) => reply,
            None => ask(web, account, "POST", QSO, &new)?,
        };
        let why = problem(&reply);
        let answer = match reply.status {
            200 | 201 | 204 => Answer::Sent(String::new()),
            409 => Answer::Known,
            400 | 422 => refusal(why),
            _ => return Err(reply.halt(NAME, &why)),
        };
        if !tell(&item.id, answer) {
            return Ok(());
        }
    }
    Ok(())
}

pub fn remove(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    let call = account.call.trim().to_uppercase();
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(web.pause);
        }
        let key = key(&as_sent(Service::HamQth, &item.contact));
        let mut fields = vec![("callsign", call.as_str())];
        fields.extend(key.iter().map(|(name, text)| (*name, text.as_str())));
        let path = format!("{QSO}?{}", query(&fields));
        let reply = ask(web, account, "DELETE", &path, &Value::Null)?;
        let why = problem(&reply);
        let answer = match reply.status {
            200 | 204 => Answer::Sent(String::new()),
            404 => Answer::Known,
            400 | 422 => refusal(why),
            _ => return Err(reply.halt(NAME, &why)),
        };
        if !tell(&item.id, answer) {
            return Ok(());
        }
    }
    Ok(())
}

/// They show it for a minute, and want to hear it about every 30 seconds.
pub fn on_air(web: &Web, account: &Account, now: &OnAir) -> Result<(), Halt> {
    let body = json!({
        "freq": (now.hz / 100.0).round() / 10.0,
        "mode": now.mode.trim(),
        "callsign": account.call.trim().to_uppercase(),
    });
    let reply = ask(web, account, "POST", "rig", &body)?;
    let why = problem(&reply);
    let answer = reply.json();
    match reply.status {
        200 if answer["stored"] == false => Err(Halt::Stop(match answer["reason"].as_str() {
            Some("disabled") => format!(
                "{NAME} does not show your radio yet. Switch on Rig status there under Edit profile"
            ),
            why => format!(
                "{NAME} does not show your radio. {}",
                plain(why.unwrap_or_default())
            ),
        })),
        200 => Ok(()),
        // Outside of the amateur bands, or twice within a few seconds. The next time it can be fine.
        422 | 429 => Err(Halt::Later(format!("{NAME}: {why}"), Some(SOON))),
        _ => Err(reply.halt(NAME, &why)),
    }
}
