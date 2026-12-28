// SPDX-License-Identifier: MPL-2.0

//! Alarms before a satellite pass, what is said aloud, and the data for other programs.

use serde_json::{Value, json};

use super::{Given, Tool, find, tool, utc};
use crate::orbit::SATELLITES;
use crate::sat::alarms::{self, Of, Rule, SOUNDS};
use crate::station::Station;

/// Coming passes in an answer.
const COMING: usize = 20;

pub const TOOL: Tool = tool(
    "satellite_alarms",
    false,
    "Alarms before a satellite rises, spoken announcements, and the lines about the followed satellite that other \
     programs can read from a TCP port, by UDP or by DDE. Returns the alarms, the passes that will ring, the alarms that \
     rang, what was said last, and the state of the feed with the line it sends now. The pass numbers are those of \
     state. The switches Spoken announcements and Send satellite data to programs, and the options that belong to them, \
     are set with set.",
    &[
        (
            "action",
            "string",
            "list (default), set (makes or changes the alarm of satellite; what is not given stays), remove, pass (switches \
             the alarm of one pass), try_sound, try_voice, say_place (says where the followed satellite is) or show (opens \
             the list on the screen)",
        ),
        (
            "satellite",
            "string",
            "For set and remove: the name of a satellite, Sun or Moon, followed for whichever satellite is followed, or \
             single for passes that were switched on one by one",
        ),
        (
            "minutes",
            "string",
            "For set: how long before the rise, one or several of 1, 2, 5, 10, 15, 30, 60, such as \"10, 2\"",
        ),
        (
            "lowest",
            "number",
            "For set: passes that stay below this height in degrees do not ring: 0, 10, 20, 30, 45 or 60",
        ),
        (
            "hours",
            "string",
            "For set: the hours in local time at which it may ring, such as 8-22, or always",
        ),
        (
            "sound",
            "string",
            "For set and try_sound: Bell, Chime, Two tones, Rising, Beeps, Morse or No sound",
        ),
        ("on", "boolean", "For set and pass: on or off"),
        ("pass", "number", "For pass: its number"),
    ],
);

fn hours(text: &str) -> Result<Option<(u32, u32)>, String> {
    if text.trim().eq_ignore_ascii_case("always") {
        return Ok(None);
    }
    let hour = |t: &str| t.trim().parse::<u32>().ok().filter(|h| *h < 24);
    let both = text.split_once('-');
    let both = both.and_then(|(from, to)| Some((hour(from)?, hour(to)?)));
    both.map(Some)
        .ok_or("hours must be always or two hours from 0 to 23 such as 8-22".into())
}

fn minutes(text: &str) -> Result<Vec<u32>, String> {
    let words = text.split([',', ' ']).filter(|w| !w.is_empty());
    let one = |w: &str| w.parse().ok().filter(|m| alarms::LEADS.contains(m));
    words
        .map(|w| one(w).ok_or(format!("{w} is none of 1, 2, 5, 10, 15, 30, 60")))
        .collect()
}

impl Station {
    fn alarm_of(&self, given: &Given) -> Result<Of, String> {
        let name = given.text("satellite")?.ok_or("satellite is missing")?;
        match name.trim().to_lowercase().as_str() {
            "followed" => Ok(Of::Followed),
            "single" => Ok(Of::Single),
            _ => {
                let found = find("satellite", &name, SATELLITES.iter(), |s| s.name)?;
                Ok(Of::Satellite(found.number))
            }
        }
    }

    pub(super) fn sat_alarms_command(&mut self, given: &Given) -> Result<Value, String> {
        let on = given.truth("on")?;
        let sound = match given.text("sound")? {
            Some(name) => Some(find("sound", &name, SOUNDS, |s| s.0)?.0),
            None => None,
        };
        match given.text("action")?.as_deref() {
            None | Some("list") => {}
            Some("set") => {
                let of = self.alarm_of(given)?;
                let minutes = given.text("minutes")?.map(|m| minutes(&m)).transpose()?;
                let hours = given.text("hours")?.map(|h| hours(&h)).transpose()?;
                let lowest = given.whole("lowest")?.map(|l| l as u32);
                if lowest.is_some_and(|l| !alarms::LOWEST.contains(&l)) {
                    return Err("lowest must be 0, 10, 20, 30, 45 or 60".into());
                }
                self.change_alarm(of, |rule| {
                    if let Some(minutes) = minutes {
                        rule.set_leads(minutes.into_iter());
                    }
                    rule.hours = hours.unwrap_or(rule.hours);
                    rule.lowest = lowest.unwrap_or(rule.lowest);
                    rule.on = on.unwrap_or(rule.on);
                    rule.sound = sound.unwrap_or(rule.sound);
                });
            }
            Some("remove") => {
                let of = self.alarm_of(given)?;
                self.remove_alarm(of);
            }
            Some("pass") => {
                let number = given.whole("pass")?.ok_or("pass is missing")?;
                self.sky
                    .pass(number)
                    .ok_or("There is no pass with this number")?;
                self.set_pass_alarm(number, on.unwrap_or(true));
            }
            Some("try_sound") => self.try_alarm(sound.unwrap_or(SOUNDS[0].0)),
            Some("try_voice") => self.try_voice(),
            Some("say_place") => self.say_place(),
            Some("show") => self.show_alarms(),
            Some(_) => {
                return Err(
                    "action must be list, set, remove, pass, try_sound, try_voice, say_place or show"
                        .into(),
                );
            }
        }
        Ok(self.sat_alarms_state())
    }

    fn sat_alarms_state(&self) -> Value {
        let rule = |r: &Rule| {
            json!({
                "satellite": match r.of {
                    Of::Followed => "followed".into(),
                    Of::Single => "single".into(),
                    Of::Satellite(_) => self.alarm_name(r.of),
                },
                "on": r.on, "minutes": r.leads, "lowest": r.lowest,
                "hours": r.hours.map_or("always".into(), |(from, to)| format!("{from}-{to}")),
                "sound": r.sound,
            })
        };
        let rules: Vec<Value> = self.alarm_rules().iter().map(rule).collect();
        let coming = self.coming_alarms().into_iter().take(COMING);
        let coming: Vec<Value> = coming
            .map(|(p, a)| {
                json!({
                    "pass": p.number, "satellite": p.satellite().name, "rises_utc": utc(p.rise), "highest": p.highest.round(),
                    "minutes": a.leads, "sound": a.sound,
                })
            })
            .collect();
        let state = &self.sat.alarms;
        let rang = state.last.iter();
        let rang = rang.map(|r| json!({"utc": utc(r.time), "text": r.text, "sound": r.sound}));
        json!({
            "alarms": rules,
            "coming": coming,
            "rang": rang.collect::<Vec<_>>(),
            "voice": {
                "on": self.is_on(alarms::SPEAK), "there": self.has_voice(), "state": self.voice_words(),
                "said": state.voice.said.iter().collect::<Vec<_>>(),
            },
            "feed": self.feed_state(),
        })
    }
}
