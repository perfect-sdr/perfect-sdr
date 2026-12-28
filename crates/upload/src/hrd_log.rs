// SPDX-License-Identifier: MPL-2.0

//! HRDLog.net, written from <http://www.iw1qlh.net/projects/hrdlog/HRDLognet_3.pdf>. It takes one contact at a time.

use perfect_sdr_logbook::Contact;

use crate::mark::{KEY, Mark, line, record};
use crate::web::{as_sent, plain};
use crate::{Account, Answer, Halt, Item, OnAir, Service, Tell, Web};

const NAME: &str = "HRDLog";
/// Everybody may use it to try things out.
const TEST: (&str, &str) = ("TEST", "0000000000");

/// The page that adds, changes and deletes contacts.
const ENTRY: &str = "NewEntry.aspx";

fn is_gone(kind: &str, words: &str) -> bool {
    kind == "error" && words.to_lowercase().contains("unable to find")
}

/// The name and the text of what the server answers with.
fn understand(text: &str) -> Option<(String, String)> {
    let document = roxmltree::Document::parse(text.trim()).ok()?;
    let mut parts = document.descendants().filter(|n| n.is_element());
    let answer = parts.find(|n| {
        let name = n.tag_name().name();
        ["insert", "update", "delete", "error"].contains(&name)
    })?;
    let words = answer.text().unwrap_or_default();
    Some((answer.tag_name().name().into(), plain(words)))
}

fn login(account: &Account) -> (&str, &str) {
    match account.test {
        true => TEST,
        false => (account.user(), account.secret()),
    }
}

fn ask(
    web: &Web,
    account: &Account,
    page: &str,
    more: &[(&str, &str)],
) -> Result<(String, String), Halt> {
    let (user, code) = login(account);
    let mut form = vec![("Callsign", user), ("Code", code), ("App", "Perfect SDR")];
    form.extend(more);
    let address = format!("{}/{page}", web.places.hrd_log);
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
            let (kind, words) = ask(web, account, ENTRY, &change)?;
            // Somebody can have deleted it there.
            if !is_gone(&kind, &words) {
                answer = Some((kind, words));
            }
        }
        let answer = match answer {
            Some(answer) => answer,
            None => ask(web, account, ENTRY, &[("ADIFData", &text)])?,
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

pub fn remove(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(web.pause);
        }
        let sent = as_sent(Service::HrdLog, &item.contact);
        let mut key = Contact::default();
        for name in KEY {
            key.set(name, sent.get(name));
        }
        let which = [("Cmd", "DELETE"), ("ADIFKey", &line(&key))];
        let (kind, words) = ask(web, account, ENTRY, &which)?;
        let answer = match (kind.as_str(), words.as_str()) {
            (kind, words) if is_gone(kind, words) => Answer::Known,
            ("delete", "0") => Answer::Known,
            ("delete", _) => Answer::Sent(String::new()),
            (_, "") => Answer::Refused(format!("{NAME} does not say why")),
            (_, why) => Answer::Refused(why.into()),
        };
        if !tell(&item.id, answer) {
            return Ok(());
        }
    }
    Ok(())
}

pub fn on_air(web: &Web, account: &Account, now: &OnAir) -> Result<(), Halt> {
    let hz = format!("{:.0}", now.hz);
    let mut fields = vec![
        ("Frequency", hz.as_str()),
        ("Mode", now.mode.trim()),
        ("Radio", now.radio.trim()),
    ];
    let call = account.call.trim();
    if !account.test && !call.eq_ignore_ascii_case(account.user()) {
        fields.push(("Station", call));
    }
    match ask(web, account, "OnAir.aspx", &fields)? {
        (kind, words) if kind == "error" => Err(Halt::later(format!("{NAME}: {words}"))),
        _ => Ok(()),
    }
}
