// SPDX-License-Identifier: MPL-2.0

//! The calendar for other programs.

use serde_json::{Value, json};

use super::{Given, Tool, tool, utc};
use crate::calendar::{
    ACTS, AHEAD, Appointment, DATE, FREQUENCY, MINUTES, MODE, NOTE, OPENS, RECORD, REMIND, REPEAT,
    RUN, TIME, TITLE, TUNES, UNTIL, What, ZONE,
};
use crate::station::Station;

const DAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

pub const TOOL: Tool = tool(
    "calendar",
    false,
    "The calendar of the user: appointments such as nets and contests with a reminder, and what the app does when their time comes. \
     Returns the appointments and what happens in the next days, with planned recordings (tool schedule) and satellite passes that are recorded. \
     Nothing in it can allow transmitting; a macro that transmits is held back until the user allows it.",
    &[
        (
            "action",
            "string",
            "list (default), add (needs title and time), change (needs uid, and only what is new), delete (needs uid), import (needs ics) or \
             export (returns all as iCalendar)",
        ),
        ("uid", "string", "Which appointment, from the list"),
        ("title", "string", "What it is called"),
        (
            "date",
            "string",
            "Such as 2026-12-24. Default is today in UTC",
        ),
        ("time", "string", "The start, such as 19:30"),
        (
            "zone",
            "string",
            "UTC (default) or Local, the time of the place where the app runs",
        ),
        ("minutes", "number", "How long it is, default 60"),
        (
            "repeat",
            "string",
            "Once (default), Daily, Weekly, Chosen days, Monthly, \"Monthly, same weekday\" (one choice) or Yearly",
        ),
        ("days", "string", "For Chosen days: such as Mo, We, Fr"),
        ("until", "string", "The last date of one that repeats"),
        (
            "remind",
            "string",
            "None, At the start, or 5 min, 10 min, 15 min, 30 min, 1 h, 2 h or 1 day with the word before after it, such as 10 min before",
        ),
        ("note", "string", "More about it"),
        (
            "tune",
            "string",
            "What is tuned: Nothing (default), Receiver, Transceiver or Both. Needs frequency_hz",
        ),
        ("frequency_hz", "number", "Where to"),
        ("mode", "string", "Such as USB, default USB"),
        ("macro", "string", "The name of a macro of the transceiver"),
        (
            "record",
            "string",
            "Nothing (default), Sound, Spectrum, Sound and spectrum, or Stop (what is being recorded)",
        ),
        ("screen", "string", "The screen that opens, or None"),
        (
            "acts",
            "boolean",
            "Whether it does this by itself or only reminds. Off for what was imported",
        ),
        ("ics", "string", "For import: the content of a file .ics"),
        (
            "days_ahead",
            "number",
            "For list: how far to look, default 60",
        ),
    ],
);

impl Station {
    pub(super) fn calendar_command(&mut self, given: &Given) -> Result<Value, String> {
        let uid = given.text("uid")?;
        let mut done = None;
        match given.text("action")?.as_deref() {
            None | Some("list") => {}
            Some("add") => {
                // The fields are those of the form. What the user has open there is not lost without a word.
                self.is_form_free()?;
                self.new_appointment();
                self.set_by_name(DATE, &crate::station::date().into())?;
                done = Some(self.fill_and_keep(given)?);
            }
            Some("change") => {
                self.is_form_free()?;
                let uid = uid.ok_or("change needs uid")?;
                self.appointment(&uid)
                    .ok_or("There is no such appointment")?;
                self.edit_appointment(&uid);
                done = Some(self.fill_and_keep(given)?);
            }
            Some("delete") => {
                done = Some(self.delete_appointment(&uid.ok_or("delete needs uid")?)?);
            }
            Some("import") => {
                let text = given.text("ics")?.ok_or("import needs ics")?;
                done = Some(self.import_calendar(&text)?);
            }
            Some("export") => return Ok(json!({"ics": self.calendar_file()})),
            Some(_) => {
                return Err("action must be list, add, change, delete, import or export".into());
            }
        }
        let ahead = given.number("days_ahead")?.unwrap_or(AHEAD);
        let now = crate::station::now();
        let coming = self.happenings(now, now + ahead.clamp(0.0, 400.0) * 86_400.0);
        let coming = coming.iter().take(200).map(|h| {
            let (kind, uid) = match &h.what {
                What::Appointment(uid) => ("appointment", Some(uid)),
                What::Recording => ("planned recording", None),
                What::Pass(_) => ("satellite pass", None),
            };
            json!({"start": utc(h.start), "end": utc(h.end), "title": h.title, "kind": kind, "uid": uid})
        });
        let coming: Vec<Value> = coming.collect();
        let all = self.appointments().iter();
        let all: Vec<Value> = all.map(|a| Self::appointment_json(a, now)).collect();
        Ok(json!({"done": done, "appointments": all, "coming": coming}))
    }

    fn is_form_free(&self) -> Result<(), String> {
        match self.calendar.form.is_some() {
            true => Err("The user has an appointment open. Try again when it is closed".into()),
            false => Ok(()),
        }
    }

    fn fill_and_keep(&mut self, given: &Given) -> Result<String, String> {
        let done = self
            .fill_appointment(given)
            .and_then(|()| self.keep_typed_appointment());
        self.close_appointment();
        done
    }

    fn fill_appointment(&mut self, given: &Given) -> Result<(), String> {
        for (argument, name) in [
            ("title", TITLE),
            ("date", DATE),
            ("time", TIME),
            ("until", UNTIL),
            ("note", NOTE),
            ("macro", RUN),
            ("zone", ZONE),
            ("repeat", REPEAT),
            ("remind", REMIND),
            ("tune", TUNES),
            ("mode", MODE),
            ("record", RECORD),
            ("screen", OPENS),
        ] {
            if let Some(value) = given.text(argument)? {
                self.set_by_name(name, &value.into())?;
            }
        }
        if let Some(minutes) = given.whole("minutes")? {
            self.texts.insert(MINUTES, minutes.to_string());
        }
        if let Some(hz) = given.number("frequency_hz")? {
            self.texts.insert(FREQUENCY, format!("{}", hz / 1e6));
        }
        if let Some(acts) = given.truth("acts")? {
            self.set_by_name(ACTS, &acts.into())?;
        }
        if let Some(days) = given.text("days")? {
            let mut chosen = 0;
            for name in days.split([',', ' ']).filter(|n| !n.is_empty()) {
                let short = name.get(..2).unwrap_or(name);
                let day = DAYS.iter().position(|d| d.eq_ignore_ascii_case(short));
                chosen |= 1 << day.ok_or(format!("\"{name}\" is no day such as Mo"))?;
            }
            self.calendar.weekdays = chosen;
        }
        Ok(())
    }

    fn appointment_json(a: &Appointment, now: f64) -> Value {
        json!({
            "uid": a.uid, "title": a.title, "note": a.note, "start": a.start.to_string(),
            "zone": match &a.zone {
                crate::calendar::Zone::Utc => "UTC",
                crate::calendar::Zone::Here => "Local",
                crate::calendar::Zone::Named(name) => name,
            },
            "minutes": a.minutes, "repeat": a.repeats(), "remind_minutes_before": a.remind,
            "next": a.next(now).map(utc), "acts": !a.rests, "tune": a.deeds.with,
            "frequency_hz": a.deeds.tune.map(|t| t.0), "mode": a.deeds.tune.map(|t| t.1.label()),
            "macro": a.deeds.run, "record": a.deeds.record, "screen": a.deeds.screen.map(|s| s.label()),
        })
    }
}
