// SPDX-License-Identifier: MPL-2.0

//! QRZCQ, written from <https://www.qrzcq.com/page/developers>.
//!
//! It puts what it gets in a queue and does not tell what becomes of each contact. There is no way to correct or delete
//! one from here: a contact that was changed is simply sent again.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::mark::{file, record};
use crate::web::plain;
use crate::{Account, Answer, Halt, Item, Tell, Web};

const NAME: &str = "QRZCQ";
/// They take a whole logbook at once and do not name a limit. This many are well below what a server usually takes.
const GROUP: usize = 1000;
/// They want no more than one request in a minute, which is so many of the usual pauses.
const PAUSES: u32 = 200;

/// When the last request ended. It is for the whole app, because every contact made on the air is an upload of its own.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// How long to wait before the next request.
fn wait(last: Option<Instant>, now: Instant, every: Duration) -> Duration {
    last.map_or(Duration::ZERO, |last| {
        every.saturating_sub(now.saturating_duration_since(last))
    })
}

fn send(web: &Web, account: &Account, group: &[&Item]) -> Result<(), Halt> {
    let lines: Vec<String> = group
        .iter()
        .map(|item| record(&item.contact, &account.call))
        .collect();
    let body = json!({
        "auth": {"call": account.user().to_uppercase(), "key": account.secret()},
        "data": {"adif": file(&lines)},
    });
    let address = format!("{}/api/logupload", web.places.qrzcq);
    let headers = [("Content-Type", "application/json")];
    let reply = web.ask(
        NAME,
        "POST",
        &address,
        &headers,
        body.to_string().as_bytes(),
    )?;
    let answer = reply.json();
    let why = answer["message"].as_str().unwrap_or_default();
    // The key itself is nothing for the screen.
    let why = plain(&why.replace(account.secret(), "(key)"));
    if reply.status != 200 {
        return Err(reply.halt(NAME, &why));
    }
    match answer["status"].as_str() {
        Some("OK") => Ok(()),
        // Their errors are not described and never name a contact, so going on could only make it worse.
        Some(_) if why.is_empty() => Err(Halt::Stop(format!(
            "{NAME} does not take the contacts and does not say why"
        ))),
        Some(_) => Err(Halt::Stop(format!(
            "{NAME} does not take the contacts: {why}"
        ))),
        None => Err(Halt::later(format!(
            "{NAME} gives an answer that makes no sense"
        ))),
    }
}

pub fn upload(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    for group in items.chunks(GROUP) {
        {
            // Others who want to send wait here for their turn.
            let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
            std::thread::sleep(wait(*last, Instant::now(), web.pause * PAUSES));
            let result = send(web, account, group);
            *last = Some(Instant::now());
            result?;
        }
        let mut goes_on = true;
        for item in group {
            // All of the group has arrived, so all of it is told even if nothing more is wanted.
            goes_on &= tell(&item.id, Answer::Sent(String::new()));
        }
        if !goes_on {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_a_minute_between_two_requests() {
        let every = Duration::from_millis(300) * PAUSES;
        assert_eq!(every, Duration::from_secs(60));
        let start = Instant::now();
        let after = |seconds| wait(Some(start), start + Duration::from_secs(seconds), every);
        assert_eq!(wait(None, start, every), Duration::ZERO);
        assert_eq!(after(0), Duration::from_secs(60));
        assert_eq!(after(45), Duration::from_secs(15));
        assert_eq!(after(61), Duration::ZERO);
    }
}
