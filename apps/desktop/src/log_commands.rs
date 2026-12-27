// SPDX-License-Identifier: MPL-2.0

//! What other programs can do with the logbook beside single contacts: contests, files, changes to many contacts. It is a
//! part of `commands.rs`.

use std::path::Path;

use perfect_sdr_logbook::fields::{self, Kind};
use perfect_sdr_logbook::{Restore, STATES};

use super::*;
use crate::log_tools::*;

pub const CONTEST_TOOL: Tool = tool(
    "contest",
    false,
    "Logs contacts of a contest with running numbers. start needs the contest by its ADIF name, such as CQ-WW-SSB or \
     DARC-WAG, or by what people call it. While it runs, log takes the callsign and what was heard, such as Q1ABC 59 023, \
     on the frequency of the receiver or that of the options Quick MHz and Quick mode, and says if the station was worked \
     already. The state has the next number, the contacts by band and the rate. The file for the organizers is made with \
     logbook, action=export and format=Cabrillo; its categories are options such as CATEGORY-POWER.",
    &[
        (
            "action",
            "string",
            "state (default), start, stop, log or correct",
        ),
        ("contest", "string", "For start: the name of the contest"),
        (
            "exchange",
            "string",
            "For start: what is sent after the report, # is the running number. Default: #",
        ),
        (
            "again",
            "string",
            "For start: when the same station counts again: On each band, On each band and mode, or Never",
        ),
        (
            "since",
            "string",
            "For start: when it began, as 2026-12-24 12:00 in UTC. Default: now",
        ),
        (
            "line",
            "string",
            "For log and correct: callsign, report if it was given, and exchange",
        ),
        ("id", "string", "For correct: the id of the contact"),
    ],
);

/// More of what the tool for the logbook does.
pub const MORE_ACTIONS: &str = "import, export, backup, restore, save_cards, print_cards, print_labels, mark_cards, \
     statistics, change, delete, undo, fields or programs";

fn shown(station: &Station, search: Option<&str>) -> Vec<usize> {
    let fits = station.find(search.unwrap_or_default());
    let places = fits.iter().enumerate().filter(|f| *f.1);
    places.map(|f| f.0).collect()
}

impl Station {
    pub(super) fn contest_command(&mut self, given: &Given) -> Result<Value, String> {
        let action = given.text("action")?;
        let (line, id) = (given.text("line")?, given.text("id")?);
        let mut texts = Vec::new();
        for (argument, name) in [
            ("contest", CONTEST),
            ("exchange", EXCHANGE),
            ("since", SINCE),
        ] {
            if let Some(text) = given.text(argument)? {
                texts.push((name, text));
            }
        }
        let again = given.text("again")?;
        let wanted = |line: Option<String>| line.ok_or("Which callsign? Give it as line");
        match action.as_deref() {
            None | Some("state") => {}
            Some("start") => {
                if let Some(again) = again {
                    self.set_by_name(AGAIN, &again.into())?;
                }
                // The time of the contest before is over.
                self.texts.insert(SINCE, String::new());
                for (name, text) in texts {
                    self.texts.insert(name, text);
                }
                self.start_contest()?;
            }
            Some("stop") => _ = self.stop_contest()?,
            Some("log") => {
                let (id, done) = self.log_in_contest(&wanted(line)?, None)?;
                return Ok(json!({"id": id, "done": done, "send_next": self.next_exchange()}));
            }
            Some("correct") => {
                let id = id.ok_or("correct needs an id")?;
                if self.entry(&id).is_none() {
                    return Err(format!("There is no contact with the id \"{id}\""));
                }
                let (id, done) = self.log_in_contest(&wanted(line)?, Some(&id))?;
                return Ok(json!({"id": id, "done": done}));
            }
            Some(_) => return Err("action must be state, start, stop, log or correct".into()),
        }
        let tally = self.in_contest(|s| s.tally(now() as i64));
        Ok(json!({
            "runs": self.is_on(RUNS),
            "contest": self.contest_id(),
            "since": self.text(SINCE),
            "same_station_counts": self.option(AGAIN),
            "send_next": self.next_exchange(),
            "contacts": tally.contacts,
            "worked_twice": tally.twice,
            "by_band": tally.bands,
            "in_the_last_hour": tally.rates.1,
            "per_hour_in_the_last_ten_minutes": tally.rates.0,
        }))
    }

    /// Does what is not about ADIF files and cards. Nothing if the action is another one.
    pub(super) fn more_of_logbook(
        &mut self,
        given: &Given,
        cx: &mut Context<Self>,
    ) -> Result<Option<Value>, String> {
        let search = given.text("search")?;
        let (field, value) = (given.text("field")?, given.text("value")?);
        let exactly = given.truth("exactly")?.unwrap_or(false);
        let format = given.text("format")?;
        let sheet = given.text("sheet")?;
        let used = given.whole("labels_used")?;
        let file = given.text("file")?;
        let ids = |s: &Self| -> Result<Vec<String>, String> {
            let search = search.as_deref().map(str::trim).filter(|t| !t.is_empty());
            let search = search.ok_or("Say with search which contacts. * finds all of them")?;
            let found = match search {
                "*" => shown(s, None),
                search => shown(s, Some(search)),
            };
            match found.is_empty() {
                true => Err("No contact is found".into()),
                false => Ok(found
                    .into_iter()
                    .map(|i| s.contacts[i].id.clone())
                    .collect()),
            }
        };
        let done = match given.text("action")?.as_deref() {
            Some("export") if format.is_some() || search.is_some() => {
                let name = format.as_deref().unwrap_or("ADIF");
                let form = find("format", name, Form::ALL, |f| f.label())?;
                let own = given.text("own_callsign")?.map(|c| c.trim().to_uppercase());
                let first = self.first_callsign();
                let mut places = shown(self, search.as_deref());
                if let Some(own) = own {
                    places.retain(|i| own::made_as(&self.contacts[*i], &first) == own);
                }
                let (done, files) = self.write_files(form, &places)?;
                return Ok(Some(json!({"done": done, "files": files})));
            }
            Some("restore") => {
                let file = file.ok_or("restore needs a file")?;
                let how = match exactly {
                    true => Restore::Exactly,
                    false => Restore::Missing,
                };
                self.restore_file(Path::new(&file), how)?
            }
            Some("print_labels") => {
                if let Some(sheet) = sheet {
                    self.set_by_name(SHEET, &sheet.into())?;
                }
                if let Some(used) = used {
                    self.texts.insert(USED, used.to_string());
                }
                self.print_labels(cx)?
            }
            Some("statistics") => {
                let entries = shown(self, search.as_deref()).into_iter();
                let entries = entries.filter_map(|i| self.entry(&self.contacts[i].id));
                let entries: Vec<Entry> = entries.collect();
                return Ok(Some(stats_json(&Stats::of(&entries))));
            }
            Some("change") => {
                let name = field_named(&field.ok_or("change needs a field")?)?;
                let value = value.ok_or("change needs a value; an empty one clears the field")?;
                self.change_many(&ids(self)?, &name, &value)?
            }
            Some("delete") => self.delete_many(&ids(self)?)?,
            Some("undo") => self.undo_many()?,
            Some("fields") => {
                let find = search.unwrap_or_default().trim().to_uppercase();
                let fits = |f: &&fields::Field| {
                    f.name.contains(&find) || f.label.to_uppercase().contains(&find)
                };
                let some = fields::fields().iter().filter(fits).map(|f| {
                    let mut field = json!({"name": f.name, "about": f.label, "group": f.group});
                    if let Kind::One(values) = f.kind {
                        let values = values.iter().map(|v| (v.0.to_string(), json!(v.1)));
                        field["values"] = Value::Object(values.collect());
                    }
                    field
                });
                let some: Vec<Value> = some.collect();
                return Ok(Some(json!({"fields": some, "search_states": STATES})));
            }
            Some("programs") => {
                let programs = self.log.programs.iter().map(|p| {
                    json!({"program": p.name, "contacts": p.contacts, "last_heard_utc": utc(p.heard)})
                });
                let programs: Vec<Value> = programs.collect();
                return Ok(Some(
                    json!({"state": self.link_words(), "programs": programs}),
                ));
            }
            _ => return Ok(None),
        };
        Ok(Some(
            json!({"done": done, "in_logbook": self.contacts.len()}),
        ))
    }
}

fn stats_json(s: &Stats) -> Value {
    let counts = |counts: &[Count]| {
        let some = counts.iter().take(50);
        Value::Object(some.map(|c| (c.0.clone(), json!(c.1))).collect())
    };
    let [cw, phone, data] = s.groups;
    json!({
        "contacts": s.contacts, "callsigns": s.callsigns, "confirmed": s.confirmed, "grid_squares": s.grids,
        "morse": cw, "voice": phone, "data": data,
        "bands": counts(&s.bands), "modes": counts(&s.modes), "countries": counts(&s.countries),
        "continents": counts(&s.continents), "satellites": counts(&s.satellites), "contests": counts(&s.contests),
        "own_callsigns": counts(&s.own), "most_often": counts(&s.people), "years": counts(&s.years),
        "months": counts(&s.months), "hours_utc": s.hours, "first_and_last_day": s.days, "best_day": s.best_day,
    })
}
