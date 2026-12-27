// SPDX-License-Identifier: MPL-2.0

//! HamQTH.com, written from <https://www.hamqth.com/developers.php>. Uploading a file would replace the whole log there,
//! so contacts go one by one.

use perfect_sdr_logbook::Contact;
use serde_json::{Map, Value, json};

use crate::mark::Mark;
use crate::web::{Reply, plain};
use crate::{Account, Answer, Halt, Item, Service, Tell, Web};

const NAME: &str = "HamQTH";

/// What it keeps of a contact.
const KEPT: [&str; 17] = [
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

fn ask(web: &Web, account: &Account, method: &str, body: &Value) -> Result<Reply, Halt> {
    let address = format!("{}/api/v2/log/qso", web.places.ham_qth);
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
            change["original"] = fields(&before.before());
            // Without it the contact is not there any more and has to be added again.
            reply = Some(ask(web, account, "PUT", &change)?).filter(|r| r.status != 404);
        }
        let reply = match reply {
            Some(reply) => reply,
            None => ask(web, account, "POST", &new)?,
        };
        let problem = reply.json();
        let why = ["detail", "title"]
            .into_iter()
            .find_map(|n| problem[n].as_str());
        let why = plain(why.unwrap_or_default());
        let answer = match reply.status {
            200 | 201 | 204 => Answer::Sent(String::new()),
            409 => Answer::Known,
            400 | 422 if why.is_empty() => Answer::Refused(format!("{NAME} does not say why")),
            400 | 422 => Answer::Refused(why),
            _ => return Err(reply.halt(NAME, &why)),
        };
        if !tell(&item.id, answer) {
            return Ok(());
        }
    }
    Ok(())
}
