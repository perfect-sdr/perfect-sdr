// SPDX-License-Identifier: MPL-2.0

//! Shortwave stations for other programs.

use serde_json::{Value, json};

use super::{Given, Tool, tool};
use crate::broadcast::{BAND, FIND, HERE, LANGUAGE, ON_NOW, ORDER, mode_of};
use crate::station::Station;

/// Programs in an answer if no other number is asked for.
const USUAL: usize = 50;

pub const TOOL: Tool = tool(
    "broadcasts",
    false,
    "Which shortwave stations send when, on which frequency, in which language and from where, from the schedules of \
     EiBi (Eike Bierwirth, eibispace.de). Returns the programs that fit the filters. The filters stay and also count on \
     the screen, where the list is a view of Propagation. Times and days are UTC. With the setting Propagation data on \
     By itself the schedule is loaded when the list is opened for the first time, and every week from then on.",
    &[
        (
            "action",
            "string",
            "list (default), tune (the receiver of the Listen screen to the station in frequency_khz, or to the only one that fits), \
             update (loads the schedule again if it is older than an hour)",
        ),
        (
            "on_now",
            "boolean",
            "Only stations that send at this minute, which is the start value",
        ),
        (
            "on_my_frequency",
            "boolean",
            "Only stations on the frequency of the receiver of the Listen screen",
        ),
        (
            "frequency_khz",
            "number",
            "Only stations within 2.5 kHz of this. It counts for this answer only",
        ),
        (
            "band",
            "string",
            "A band of the broadcasters such as 49 m, All or Other frequencies",
        ),
        ("language", "string", "Such as English, or All"),
        (
            "find",
            "string",
            "A part of the station, language, country, transmitter site or frequency in kHz",
        ),
        ("order", "string", "Frequency, Time or Station"),
        ("limit", "number", "Most programs to return, default 50"),
    ],
);

impl Station {
    pub(super) fn broadcasts_command(&mut self, given: &Given) -> Result<Value, String> {
        for (argument, name) in [
            ("band", BAND),
            ("language", LANGUAGE),
            ("order", ORDER),
            ("find", FIND),
        ] {
            if let Some(value) = given.text(argument)? {
                self.set_by_name(name, &value.into())?;
            }
        }
        for (argument, name) in [("on_now", ON_NOW), ("on_my_frequency", HERE)] {
            if let Some(on) = given.truth(argument)? {
                self.set_by_name(name, &on.into())?;
            }
        }
        let khz = given.number("frequency_khz")?;
        let near = |s: &Self, i: &usize| {
            khz.is_none_or(|khz| (s.broadcasts.entries[*i].khz - khz).abs() <= 2.5)
        };
        let shown = self.shown_broadcasts();
        let fitting: Vec<usize> = shown.iter().copied().filter(|i| near(self, i)).collect();
        match given.text("action")?.as_deref() {
            None | Some("list") => {}
            Some("update") => self.update_broadcasts(),
            Some("tune") => {
                let nearest = khz.and_then(|khz| {
                    let away = |i: &&usize| (self.broadcasts.entries[**i].khz - khz).abs();
                    fitting.iter().min_by(|a, b| away(a).total_cmp(&away(b)))
                });
                let found = match (nearest, &fitting[..]) {
                    (Some(i), _) | (None, [i]) => *i,
                    (_, []) => return Err("No station fits".into()),
                    _ => return Err("Several stations fit. tune needs frequency_khz".into()),
                };
                self.hear_broadcast(found);
            }
            Some(_) => return Err("action must be list, tune or update".into()),
        }
        let limit = given.whole("limit")?.unwrap_or(USUAL);
        let list: Vec<Value> = fitting
            .iter()
            .take(limit)
            .map(|i| self.broadcast_json(*i))
            .collect();
        Ok(json!({
            "source": self.broadcast_source(),
            "loading": self.broadcasts.is_loading(),
            "known": self.broadcasts.entries.len(),
            "fitting": fitting.len(),
            "broadcasts": list,
        }))
    }

    fn broadcast_json(&self, i: usize) -> Value {
        let entry = &self.broadcasts.entries[i];
        let (site, far) = self.broadcast_way(entry);
        json!({
            "frequency_khz": entry.khz, "station": entry.station, "country": entry.country_name(),
            "language": entry.languages(), "time_utc": entry.times(), "days": entry.days_text,
            "target": entry.target_name(), "transmitter": site, "distance_km": far.map(f64::round),
            "mode": mode_of(entry).label(), "on_now": self.broadcasts.is_on(i), "state": self.broadcast_state(i).0,
        })
    }
}
