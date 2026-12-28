// SPDX-License-Identifier: MPL-2.0

//! eQSL.cc, written from <https://www.eqsl.cc/qslcard/ImportADIF.txt>,
//! <https://www.eqsl.cc/qslcard/DownloadInBox.txt> and <https://www.eqsl.cc/qslcard/GeteQSL.txt>.

use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use perfect_sdr_logbook::{Contact, band_of};

use crate::mark::{file, record};
use crate::report::{moment, read};
use crate::web::{plain, query};
use crate::{Account, Answer, Confirmed, Halt, Item, Tell, Web, in_groups};

const NAME: &str = "eQSL";
const GROUP: usize = 100;
/// Everybody may use it to try things out.
const TEST: (&str, &str) = ("TEST-SWL", "Testpswd1");
/// More bytes than any card has.
const LARGEST_CARD: u64 = 20 << 20;

fn login(account: &Account) -> (&str, &str) {
    match account.test {
        true => TEST,
        false => (account.user(), account.secret()),
    }
}

/// The name of the place, which the account for tests does not have.
fn nickname(account: &Account) -> &str {
    match account.test {
        true => "",
        false => account.station.trim(),
    }
}

pub fn upload(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    let address = format!("{}/qslcard/ImportADIF.cfm", web.places.eqsl);
    let (user, password) = login(account);
    let login = [("EQSL_USER", user), ("EQSL_PSWD", password)];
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
    let message = match contact.get("QSLMSG").trim() {
        "" => account.message.trim(),
        message => message,
    };
    if !message.is_empty() {
        more.push(("QSLMSG", message));
    }
    if !nickname(account).is_empty() {
        more.push(("APP_EQSL_QTH_NICKNAME", nickname(account)));
    }
    for (name, text) in more {
        line.insert_str(0, &format!("<{name}:{}>{text} ", text.chars().count()));
    }
    line
}

/// The message on a page that begins like this. Each ends with a line break.
fn says(page: &str, start: &str) -> Option<String> {
    let text = &page[page.find(start)? + start.len()..];
    let end = text.to_ascii_lowercase().find("<br").unwrap_or(text.len());
    Some(plain(&text[..end]))
}

/// The answer for the whole group, or nothing if not all contacts share it.
fn understand(page: &str, count: usize) -> Result<Option<Answer>, Halt> {
    let says = |start: &str| says(page, start);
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
    let (user, password) = login(account);
    let mut fields = vec![("UserName", user), ("Password", password), ("HamOnly", "1")];
    if !since.is_empty() {
        fields.push(("RcvdSince", since));
    }
    if !nickname(account).is_empty() {
        fields.push(("QTHNickname", nickname(account)));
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

/// The path of the file on the page.
fn link(page: &str) -> Option<String> {
    let mut links = page.split(['"', '\'']);
    links.find_map(|link| {
        let is_file = link.to_ascii_lowercase().ends_with(".adi");
        is_file.then(|| on_the_server(link)).flatten()
    })
}

/// The path of the picture on the page.
fn picture(page: &str) -> Option<String> {
    // The letters keep their places.
    let start = page.to_ascii_lowercase().find("<img src=")? + "<img src=".len();
    let link = &page[start..];
    let link = match link.chars().next()? {
        quote @ ('"' | '\'') => link[1..].split(quote).next()?,
        _ => link.split(|c: char| c == '>' || c.is_whitespace()).next()?,
    };
    on_the_server(link)
}

/// The path that a link on one of their pages leads to. It must be on the same server, whatever the page says.
fn on_the_server(link: &str) -> Option<String> {
    let odd = |c: char| c.is_whitespace() || c.is_control() || c == '\\' || c == ':';
    if link.is_empty() || link.contains("//") || link.contains(odd) {
        return None;
    }
    let mut path = vec!["qslcard"];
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

/// They draw a card when it is asked for, and want to be asked less often than six times in a minute, one after the
/// other. So this waits if the last time was just now.
fn wait_for_turn(web: &Web) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    // Twelve seconds.
    let gap = web.pause * 40;
    if let Some(last) = *last {
        std::thread::sleep(gap.saturating_sub(last.elapsed()));
    }
    *last = Some(Instant::now());
}

pub fn card_picture(web: &Web, account: &Account, contact: &Contact) -> Result<Vec<u8>, Halt> {
    let (date, time) = (contact.date(), contact.time());
    let band = match contact.get("BAND") {
        "" => contact.frequency().and_then(band_of).unwrap_or_default(),
        band => band,
    };
    let (mode, submode) = (contact.get("MODE"), contact.get("SUBMODE"));
    if date.len() < 10 || time.len() < 5 || band.is_empty() || mode.is_empty() {
        return Err(Halt::Stop(
            "To find the card the contact needs the date, the time, the band and the mode".into(),
        ));
    }
    let (user, password) = login(account);
    let ask = |mode: &str| -> Result<String, Halt> {
        let fields = [
            ("Username", user),
            ("Password", password),
            ("CallsignFrom", contact.get("CALL")),
            ("QSOBand", band),
            ("QSOMode", mode),
            ("QSOYear", &date[..4]),
            ("QSOMonth", &date[5..7]),
            ("QSODay", &date[8..10]),
            ("QSOHour", &time[..2]),
            ("QSOMinute", &time[3..5]),
        ];
        wait_for_turn(web);
        let address = format!("{}/qslcard/GeteQSL.cfm", web.places.eqsl);
        let reply = web.form(NAME, &address, &fields)?;
        match reply.status {
            200 => Ok(reply.text()),
            _ => Err(reply.halt(NAME, "")),
        }
    };
    // The mode has to be the one that the other station has sent, such as FT4, which ADIF puts below MFSK.
    let mut page = ask(match (mode, submode) {
        ("SSB", _) | (_, "") => mode,
        _ => submode,
    })?;
    let missing = page.contains("Error: I cannot find that log entry");
    if missing && mode != "SSB" && !submode.is_empty() {
        page = ask(mode)?;
    }
    if let Some(error) = says(&page, "Error:") {
        return Err(match error.to_lowercase() {
            lower if lower.contains("cannot find") => {
                Halt::Stop(format!("{NAME} has no card for this contact"))
            }
            lower if lower.contains("down") => Halt::later(format!("{NAME}: {error}")),
            _ => Halt::Stop(format!("{NAME}: {error}")),
        });
    }
    let link = picture(&page)
        .ok_or_else(|| Halt::later(format!("{NAME} gives an answer that makes no sense")))?;
    let address = format!("{}/{link}", web.places.eqsl);
    let reply = web.get_at_most(NAME, &address, LARGEST_CARD)?;
    match reply.status {
        200 if is_picture(&reply.body) => Ok(reply.body),
        200 => Err(Halt::Stop(format!("{NAME} has sent no picture"))),
        _ => Err(reply.halt(NAME, "")),
    }
}

/// PNG, JPEG or GIF.
fn is_picture(file: &[u8]) -> bool {
    let starts: [&[u8]; 4] = [b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff", b"GIF87a", b"GIF89a"];
    starts.iter().any(|start| file.starts_with(start))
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
        let picture = |html: &str| picture(&format!("<!-- x --><{html}>"));
        assert_eq!(
            picture("img src=\"/CFFileServlet/_cf_image/1.PNG\" alt=\"\"").as_deref(),
            Some("CFFileServlet/_cf_image/1.PNG")
        );
        assert_eq!(picture("IMG SRC=a.gif").as_deref(), Some("qslcard/a.gif"));
        for wrong in [
            "//example.org/a.png",
            "https:/a.png",
            "\\\\example.org\\a",
            "",
        ] {
            assert_eq!(picture(&format!("IMG SRC=\"{wrong}\"")), None, "{wrong}");
        }
    }

    #[test]
    fn knows_a_picture() {
        for start in [&b"\x89PNG\r\n\x1a\n1"[..], b"\xff\xd8\xff\xe0", b"GIF89a"] {
            assert!(is_picture(start));
        }
        assert!(!is_picture(b"<html>") && !is_picture(b""));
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
