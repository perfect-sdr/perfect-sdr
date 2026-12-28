// SPDX-License-Identifier: MPL-2.0

//! The online logbooks for other programs.

use serde_json::{Value, json};

use super::{Given, Tool, find, tool};
use crate::online_logs::{WHICH, Want, extras, lists, service};
use crate::station::Station;

pub const TOOL: Tool = tool(
    "online_logs",
    false,
    "Sends contacts to online logbooks and fetches which were confirmed there: LoTW, eQSL, QRZ, Club Log, HRDLog, Wavelog \
     (also Cloudlog), HamQTH and QRZCQ. Without action it tells what is set up for which own callsign, how many contacts \
     are not there yet, which were refused and why, and whether there is a problem. Sending and fetching go on in the \
     background, so ask again for how it went. set_up needs what the person has at the service; keys and passwords stay \
     on this device and are never shown. send makes the contacts visible to others and delete_there cannot be undone, so \
     do them only if the person wants that. If a service refuses the access everything stops until retry: do not repeat \
     that without another key.",
    &[
        (
            "action",
            "string",
            "state (default), set_up, forget, send, fetch, compare (fetches all contacts of LoTW, eQSL, QRZ or Wavelog and \
             lists those that are not in the logbook), retry, list (the lines of a list), add (contacts that are only \
             there to the logbook), delete_there (contacts that were deleted here), leave_there (the same contacts stay), \
             never_send, save (what is not there yet as a file), save_fetched, sign (for LoTW, without sending) or card \
             (the picture of an eQSL card)",
        ),
        (
            "service",
            "string",
            "LoTW, eQSL, QRZ, Club Log, HRDLog, Wavelog, HamQTH or QRZCQ",
        ),
        (
            "own_callsign",
            "string",
            "For every action but state, list and card. Default: the one in use",
        ),
        (
            "secret",
            "string",
            "For set_up: the password of LoTW, eQSL or QRZCQ, the upload code of HRDLog, or the API key of the others",
        ),
        (
            "user",
            "string",
            "For set_up: the user name, if it is not the callsign",
        ),
        (
            "place",
            "string",
            "For set_up: the address of the Wavelog server, or the path of the program TQSL if it is not found",
        ),
        (
            "station",
            "string",
            "For set_up: the station location in TQSL, the QTH nickname at eQSL, or the station ID in Wavelog",
        ),
        (
            "certificate",
            "string",
            "For set_up of LoTW: the password of the certificate in TQSL, if it has one",
        ),
        (
            "message",
            "string",
            "For set_up of eQSL: what the cards say if the contact has no text for it",
        ),
        (
            "send_new",
            "boolean",
            "For set_up: whether new contacts are sent by themselves. It counts for all own callsigns",
        ),
        (
            "fetch_daily",
            "boolean",
            "For set_up: whether confirmations are fetched once a day",
        ),
        (
            "on_air",
            "boolean",
            "For set_up of HRDLog, HamQTH and Wavelog: shows there on which frequency the transceiver is",
        ),
        (
            "test_account",
            "boolean",
            "For set_up of eQSL and HRDLog: sends to their account for trying things out",
        ),
        (
            "contact",
            "string",
            "The ids of contacts with commas between them, for send, delete_there, leave_there, never_send and card. \
             Without it all are sent, deleted or left",
        ),
        (
            "number",
            "number",
            "For add: the number of a line in the list Only there. Default: all",
        ),
        (
            "everything",
            "boolean",
            "For fetch: all confirmations since the beginning instead of the new ones",
        ),
        (
            "since",
            "string",
            "For fetch: from this day on, such as 2026-01-31",
        ),
        (
            "list",
            "string",
            "For list: Not there yet, Refused, Only there, Deleted here, Confirmed, History or TQSL says. The screen \
             Online logs shows it too",
        ),
    ],
);

impl Station {
    pub(super) fn online_logs_command(&mut self, given: &Given) -> Result<Value, String> {
        let action = given.text("action")?.unwrap_or("state".into());
        let name = given.text("service")?;
        let own = given.text("own_callsign")?;
        let mut sets = false;
        let mut texts = Vec::new();
        for name in [
            "secret",
            "user",
            "place",
            "station",
            "certificate",
            "message",
        ] {
            let text = given.text(name)?;
            sets |= text.is_some();
            texts.push(text);
        }
        let since = given.text("since")?;
        let everything = given.truth("everything")? == Some(true);
        let list = given.text("list")?;
        let number = given.number("number")?.map(|n| n as usize);
        let mut switches = [None; 4];
        let names = ["send_new", "fetch_daily", "on_air", "test_account"];
        for (switch, name) in switches.iter_mut().zip(names) {
            *switch = given.truth(name)?;
            sets |= switch.is_some();
        }
        if sets && action != "set_up" {
            return Err("This can be changed only with the action set_up".into());
        }
        let ids: Option<Vec<String>> = given.text("contact")?.map(|t| {
            let ids = t.split([',', ' ']).filter(|t| !t.is_empty());
            ids.map(String::from).collect()
        });
        let for_ids = ["send", "delete_there", "leave_there", "never_send", "card"];
        if ids.is_some() && !for_ids.contains(&action.as_str()) {
            return Err(format!("contact is only for {}", for_ids.join(", ")));
        }
        if action == "state" {
            // Something may have been logged a moment ago.
            self.follow_online_logs();
            return Ok(self.online_state());
        }
        let needs_ids = || ids.clone().ok_or("Which contact?");
        if action == "card" {
            for id in needs_ids()?.iter().take(1) {
                self.show_eqsl_card(id)?;
            }
            self.show(crate::station::Screen::Online);
            let card = self.online_card();
            return Ok(json!({
                "card_of": card.map(|c| c.0),
                "shown": card.is_some_and(|c| c.1.picture.is_some()),
                "words": card.map(|c| c.1.words.as_str()),
            }));
        }
        let name = name.ok_or("Which service?")?;
        let service = service(&name).ok_or(format!("There is no service \"{name}\""))?;
        let call = own.unwrap_or_else(|| self.text("Callsign").into());
        let call = call.trim().to_uppercase();
        let ids = ids.as_deref();
        let said = |words: String| Ok(json!({"done": words}));
        match action.as_str() {
            "set_up" => {
                self.set_up_online(service, &call, |a| {
                    let fields = [
                        &mut a.secret,
                        &mut a.user,
                        &mut a.place,
                        &mut a.station,
                        &mut a.certificate,
                        &mut a.message,
                    ];
                    for (field, new) in fields.into_iter().zip(texts) {
                        if let Some(new) = new {
                            *field = new.trim().into();
                        }
                    }
                })?;
                self.switch_online(service, switches);
                self.follow_online_logs();
            }
            "forget" => self.forget_online(service, &call)?,
            "send" => {
                _ = match ids {
                    Some(ids) => self.send_these(service, ids)?,
                    None => self.send_online(service, &call)?,
                }
            }
            "fetch" => {
                let want = match since {
                    Some(day) => Want::Since(extras::day(&day)?),
                    None if everything => Want::All,
                    None => Want::New,
                };
                self.fetch_online(service, &call, want)?;
            }
            "compare" => self.fetch_online(service, &call, Want::Log)?,
            "retry" => self.retry_online(service, &call)?,
            "list" => {
                let list = list.unwrap_or(lists::NOT_THERE.into());
                let list = find("list", &list, lists::of(service), |l| l)?;
                self.follow_online_logs();
                self.set_option(WHICH, service.label());
                self.set_option(lists::LIST, list);
                return Ok(self.online_list_state(service, list));
            }
            "add" => {
                return said(self.add_from_online(service, &call, number)?);
            }
            "delete_there" => _ = self.remove_online(service, &call, ids)?,
            "leave_there" => self.leave_online(service, &call, ids)?,
            "never_send" => {
                for id in needs_ids()? {
                    self.keep_from_online(service, &id)?;
                }
            }
            "save" => return said(self.save_unsent(service, &call)?),
            "save_fetched" => return said(self.save_fetched(service)?),
            "sign" => self.sign_for_lotw(&call)?,
            other => return Err(format!("There is no action \"{other}\"")),
        }
        Ok(self.online_state())
    }
}
