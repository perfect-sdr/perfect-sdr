// SPDX-License-Identifier: MPL-2.0

//! The online logbooks for other programs.

use serde_json::Value;

use super::{Given, Tool, tool};
use crate::online_logs::service;
use crate::station::Station;

pub const TOOL: Tool = tool(
    "online_logs",
    false,
    "Sends contacts to online logbooks and fetches which were confirmed there: LoTW, eQSL, QRZ, Club Log, HRDLog, Wavelog \
     (also Cloudlog) and HamQTH. Without action it tells what is set up for which own callsign, how many contacts are not \
     there yet, which were refused and why, and whether there is a problem. Sending and fetching go on in the background, \
     so ask again for how it went. set_up needs what the person has at the service; keys and passwords stay on this \
     device and are never shown. send makes the contacts visible to others, so do it only if the person wants that. If a \
     service refuses the access everything stops until retry: do not repeat that without another key.",
    &[
        (
            "action",
            "string",
            "state (default), set_up, forget, send, fetch or retry",
        ),
        (
            "service",
            "string",
            "LoTW, eQSL, QRZ, Club Log, HRDLog, Wavelog or HamQTH",
        ),
        (
            "own_callsign",
            "string",
            "For set_up, forget, send, fetch and retry. Default: the one in use",
        ),
        (
            "secret",
            "string",
            "For set_up: the password of LoTW or eQSL, the upload code of HRDLog, or the API key of the others",
        ),
        (
            "user",
            "string",
            "For set_up of LoTW and eQSL: the user name, if it is not the callsign",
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
            "contact",
            "string",
            "For send: the id of a single contact. Default: all that are not there",
        ),
        (
            "everything",
            "boolean",
            "For fetch: all confirmations since the beginning instead of the new ones",
        ),
    ],
);

impl Station {
    pub(super) fn online_logs_command(&mut self, given: &Given) -> Result<Value, String> {
        let action = given.text("action")?.unwrap_or("state".into());
        let name = given.text("service")?;
        let call = given.text("own_callsign")?;
        let texts = ["secret", "user", "place", "station"].map(|n| given.text(n));
        let [secret, user, place, station] = texts;
        let (secret, user, place, station) = (secret?, user?, place?, station?);
        let (send_new, fetch_daily) = (given.truth("send_new")?, given.truth("fetch_daily")?);
        let contact = given.text("contact")?;
        let everything = given.truth("everything")?.unwrap_or(false);

        let sets = [&secret, &user, &place, &station]
            .iter()
            .any(|t| t.is_some())
            || send_new.is_some()
            || fetch_daily.is_some();
        if sets && action != "set_up" {
            return Err("This can be changed only with the action set_up".into());
        }
        if contact.is_some() && action != "send" {
            return Err("contact is only for the action send".into());
        }
        if action == "state" {
            // Something may have been logged a moment ago.
            self.follow_online_logs();
            return Ok(self.online_state());
        }
        let name = name.ok_or("Which service?")?;
        let service = service(&name).ok_or(format!("There is no service \"{name}\""))?;
        let call = call.unwrap_or_else(|| self.text("Callsign").into());
        let call = call.trim().to_uppercase();
        match action.as_str() {
            "set_up" => {
                self.set_up_online(service, &call, |account| {
                    for (field, new) in [
                        (&mut account.secret, secret),
                        (&mut account.user, user),
                        (&mut account.place, place),
                        (&mut account.station, station),
                    ] {
                        if let Some(new) = new {
                            *field = new.trim().into();
                        }
                    }
                })?;
                self.switch_online(service, send_new, fetch_daily);
                self.follow_online_logs();
            }
            "forget" => self.forget_online(service, &call)?,
            "send" => _ = self.send_online(service, &call, contact.as_deref())?,
            "fetch" => self.fetch_online(service, &call, everything)?,
            "retry" => self.retry_online(service, &call)?,
            _ => {
                return Err("action must be state, set_up, forget, send, fetch or retry".into());
            }
        }
        Ok(self.online_state())
    }
}
