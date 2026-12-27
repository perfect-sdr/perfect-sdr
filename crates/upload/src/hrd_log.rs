// SPDX-License-Identifier: MPL-2.0

//! HRDLog.net, written from <http://www.iw1qlh.net/projects/hrdlog/HRDLognet_3.pdf>. It takes one contact at a time.

use crate::mark::{Mark, line, record};
use crate::web::plain;
use crate::{Account, Answer, Halt, Item, Service, Tell, Web};

const NAME: &str = "HRDLog";

/// The name and the text of what the server answers with.
fn understand(text: &str) -> Option<(String, String)> {
    let document = roxmltree::Document::parse(text.trim()).ok()?;
    let mut parts = document.descendants().filter(|n| n.is_element());
    let answer = parts.find(|n| {
        let name = n.tag_name().name();
        ["insert", "update", "error"].contains(&name)
    })?;
    let words = answer.text().unwrap_or_default();
    Some((answer.tag_name().name().into(), plain(words)))
}

fn ask(web: &Web, account: &Account, more: &[(&str, &str)]) -> Result<(String, String), Halt> {
    let mut form = vec![
        ("Callsign", account.user()),
        ("Code", account.secret()),
        ("App", "Perfect SDR"),
    ];
    form.extend(more);
    let address = format!("{}/NewEntry.aspx", web.places.hrd_log);
    let reply = web.form(NAME, &address, &form)?;
    if reply.status != 200 {
        return Err(reply.halt(NAME, ""));
    }
    let answer = understand(&reply.text())
        .ok_or_else(|| Halt::later(format!("{NAME} gives an answer that makes no sense")))?;
    let refused = ["unknown user", "invalid token", "upload code"];
    let lower = answer.1.to_lowercase();
    match answer.0 == "error" && refused.iter().any(|r| lower.contains(r)) {
        true => Err(Halt::Stop(format!(
            "{NAME} does not know this callsign with this upload code"
        ))),
        false => Ok(answer),
    }
}

pub fn upload(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(web.pause);
        }
        let text = record(&item.contact, &account.call);
        let before = Mark::read(Service::HrdLog, &item.contact);
        let mut answer = None;
        if let Some(before) = before {
            let key = line(&before.before());
            let change = [("Cmd", "UPDATE"), ("ADIFKey", &key), ("ADIFData", &text)];
            let (kind, words) = ask(web, account, &change)?;
            // Somebody can have deleted it there.
            if !(kind == "error" && words.to_lowercase().contains("unable to find")) {
                answer = Some((kind, words));
            }
        }
        let answer = match answer {
            Some(answer) => answer,
            None => ask(web, account, &[("ADIFData", &text)])?,
        };
        let answer = match (answer.0.as_str(), answer.1.as_str()) {
            ("error", why) => Answer::Refused(why.into()),
            ("insert", "0") => Answer::Known,
            _ => Answer::Sent(String::new()),
        };
        if !tell(&item.id, answer) {
            return Ok(());
        }
    }
    Ok(())
}
