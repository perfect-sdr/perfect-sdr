// SPDX-License-Identifier: MPL-2.0

//! eQSL.cc, written from <https://www.eqsl.cc/qslcard/ImportADIF.txt> and
//! <https://www.eqsl.cc/qslcard/DownloadInBox.txt>.

use perfect_sdr_logbook::Contact;

use crate::mark::{file, record};
use crate::report::{moment, read};
use crate::web::{plain, query};
use crate::{Account, Answer, Confirmed, Halt, Item, Tell, Web, in_groups};

const NAME: &str = "eQSL";
const GROUP: usize = 100;

pub fn upload(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    let address = format!("{}/qslcard/ImportADIF.cfm", web.places.eqsl);
    let login = [
        ("EQSL_USER", account.user()),
        ("EQSL_PSWD", account.secret()),
    ];
    in_groups(items, GROUP, tell, &mut |group| {
        let lines: Vec<String> = group
            .iter()
            .map(|item| card(&item.contact, account))
            .collect();
        let reply = web.file(NAME, &address, &login, ("Filename", &file(&lines)))?;
        if reply.status != 200 {
            return Err(reply.halt(NAME, ""));
        }
        understand(&reply.text(), group.len())
    })
}

fn card(contact: &Contact, account: &Account) -> String {
    let mut line = record(contact, &account.call);
    let mut more = Vec::new();
    // Written to the other station, so it may go there.
    if !contact.get("QSLMSG").is_empty() {
        more.push(("QSLMSG", contact.get("QSLMSG")));
    }
    if !account.station.trim().is_empty() {
        more.push(("APP_EQSL_QTH_NICKNAME", account.station.trim()));
    }
    for (name, text) in more {
        line.insert_str(0, &format!("<{name}:{}>{text} ", text.chars().count()));
    }
    line
}

/// The answer for the whole group, or nothing if not all contacts share it.
fn understand(page: &str, count: usize) -> Result<Option<Answer>, Halt> {
    let says = |start: &str| {
        let from = page.find(start)?;
        let text = &page[from + start.len()..];
        // Each message ends with a line break.
        let end = text.to_ascii_lowercase().find("<br").unwrap_or(text.len());
        Some(plain(&text[..end]))
    };
    if let Some(error) = says("Error:") {
        let lower = error.to_lowercase();
        // One contact at a time that no account was meant for. The others can be fine.
        if lower.contains("for date") {
            return Ok((count == 1).then_some(Answer::Refused(error)));
        }
        if lower.contains("down") || lower.contains("not saved") {
            return Err(Halt::later(format!("{NAME}: {error}")));
        }
        return Err(Halt::Stop(format!("{NAME}: {error}")));
    }
    let Some(result) = says("Result:") else {
        return Err(Halt::later(format!(
            "{NAME} gives an answer that makes no sense"
        )));
    };
    let mut words = result.split_whitespace();
    let added = words.next().and_then(|w| w.parse::<usize>().ok());
    let known = page.matches("Bad record: Duplicate").count();
    match added {
        Some(added) if added == count => Ok(Some(Answer::Sent(String::new()))),
        // Which ones are new does not matter, all are there.
        Some(added) if added + known == count => Ok(Some(Answer::Known)),
        Some(_) if count == 1 => {
            let why = says("Warning:").unwrap_or("eQSL does not say why".into());
            Ok(Some(Answer::Refused(why)))
        }
        _ => Ok(None),
    }
}

pub fn confirmations(
    web: &Web,
    account: &Account,
    since: &str,
    now: f64,
) -> Result<Confirmed, Halt> {
    let mut fields = vec![
        ("UserName", account.user()),
        ("Password", account.secret()),
        ("HamOnly", "1"),
    ];
    if !since.is_empty() {
        fields.push(("RcvdSince", since));
    }
    if !account.station.trim().is_empty() {
        fields.push(("QTHNickname", account.station.trim()));
    }
    let base = &web.places.eqsl;
    let address = format!("{base}/qslcard/DownloadInBox.cfm?{}", query(&fields));
    let reply = web.get(NAME, &address)?;
    let page = reply.text();
    if reply.status != 200 {
        return Err(reply.halt(NAME, ""));
    }
    // A day earlier, because their clock is not ours. What comes twice does no harm.
    let next = moment(now - 86_400.0).replace(['-', ' ', ':'], "");
    if page.to_lowercase().contains("no log entries") {
        let contacts = Vec::new();
        return Ok(Confirmed { contacts, next });
    }
    if !page.contains("Your ADIF log file has been built") {
        let error = page.find("Error:").map(|at| plain(&page[at + 6..]));
        return Err(match error {
            Some(error) if error.to_lowercase().contains("down") => {
                Halt::later(format!("{NAME}: {error}"))
            }
            Some(error) => Halt::Stop(format!("{NAME}: {error}")),
            None => Halt::later(format!("{NAME} gives an answer that makes no sense")),
        });
    }
    let link = link(&page).ok_or_else(|| Halt::later(format!("{NAME} has made no file")))?;
    let reply = web.get(NAME, &format!("{base}/{link}"))?;
    if reply.status != 200 {
        return Err(reply.halt(NAME, ""));
    }
    let contacts = read(&reply.body).map_err(|e| Halt::later(format!("{NAME}: {e}")))?;
    Ok(Confirmed { contacts, next })
}

/// The path of the file on the page. It must be on the same server, whatever the page says.
fn link(page: &str) -> Option<String> {
    let mut links = page.split(['"', '\'']).filter(|part| {
        let part = part.to_ascii_lowercase();
        part.ends_with(".adi") && !part.contains("//") && !part.contains(char::is_whitespace)
    });
    let mut path = vec!["qslcard"];
    let link = links.next()?;
    if link.starts_with('/') {
        path.clear();
    }
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => _ = path.pop(),
            part => path.push(part),
        }
    }
    Some(path.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_on_the_server() {
        let link = |href: &str| link(&format!("<A HREF=\"{href}\">.ADI file</A>"));
        assert_eq!(
            link("downloadedfiles/x.adi").as_deref(),
            Some("qslcard/downloadedfiles/x.adi")
        );
        assert_eq!(
            link("../downloadedfiles/x.adi").as_deref(),
            Some("downloadedfiles/x.adi")
        );
        assert_eq!(link("/files/x.adi").as_deref(), Some("files/x.adi"));
        assert_eq!(link("https://example.org/x.adi"), None);
        assert_eq!(link("x.txt"), None);
    }

    #[test]
    fn understands_every_answer() {
        let sent = Ok(Some(Answer::Sent(String::new())));
        assert_eq!(understand("Result: 2 out of 2 records added<BR>", 2), sent);
        let known = "Warning: Y=2026 M=12 D=24 DL0ABC 20M SSB Bad record: Duplicate<BR>\n";
        let page = format!("{known}Result: 1 out of 2 records added<BR>");
        assert_eq!(understand(&page, 2), Ok(Some(Answer::Known)));
        let bad = "Warning: Y=2026 M=12 D=24 Bad Mode: XYZ<BR>Result: 0 out of 1 records added<BR>";
        assert_eq!(
            understand(bad, 1),
            Ok(Some(Answer::Refused(
                "Y=2026 M=12 D=24 Bad Mode: XYZ".into()
            )))
        );
        assert_eq!(understand(bad, 3), Ok(None));
        let halts = |page| matches!(understand(page, 1), Err(Halt::Stop(_)));
        assert!(halts("Error: No match on eQSL_User/eQSL_Pswd<BR>"));
        assert!(!halts("Error: The system is down until 12:00<BR>"));
        assert!(!halts("<html>hello</html>"));
        let date = "Error: No match on eQSL_User/eQSL_Pswd for date 20261224 21:47<BR>";
        assert!(matches!(understand(date, 1), Ok(Some(Answer::Refused(_)))));
        assert_eq!(understand(date, 2), Ok(None));
    }
}
