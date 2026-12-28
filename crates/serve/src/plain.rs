// SPDX-License-Identifier: MPL-2.0

//! The interface for scripts: lines of JSON, one for each question and one for each answer.
//!
//! ```text
//! {"do": "state"}
//! {"do": "set", "frequency_hz": 14074000, "mode": "USB-D"}
//! {"do": "set", "control": "nb", "value": "on"}
//! {"do": "key", "on": true}
//! {"do": "subscribe"}
//! ```
//!
//! Every answer has `ok`, an `error` in words if it is false, and the `id` of the question if that had one. After
//! `subscribe` a line with `"event": "state"` and what is new comes whenever something changes.

use std::time::{Duration, Instant};

use perfect_sdr_rig::{Control, Kind};
use serde_json::{Map, Value, json};

use crate::desk::{Desk, Done, No, Vfo};
use crate::hub::Radio;
use crate::server::Talk;

/// The next one after that of the MCP server.
pub const PORT: u16 = 7374;

/// Time between two looks for somebody who wants to hear what changes.
const TELL: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Plain {
    heard: Vec<u8>,
    /// What a subscriber was told last.
    told: Option<(Map<String, Value>, Instant)>,
}

impl Talk for Plain {
    fn hear(&mut self, bytes: &[u8], answer: &mut Vec<u8>, desk: &Desk) -> bool {
        self.heard.extend(bytes);
        while let Some(end) = self.heard.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.heard.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            desk.note(line);
            let (id, result) = match serde_json::from_str::<Value>(line) {
                Ok(question) => (question.get("id").cloned(), self.obey(&question, desk)),
                Err(e) => (None, Err(No::Refused(format!("This is no JSON: {e}")))),
            };
            let mut said = match result {
                Ok(mut all) => {
                    all.insert("ok".into(), true.into());
                    all
                }
                Err(no) => {
                    let mut all = Map::new();
                    all.insert("ok".into(), false.into());
                    all.insert("error".into(), no.words().into());
                    all
                }
            };
            if let Some(id) = id {
                said.insert("id".into(), id);
            }
            answer.extend(format!("{}\n", Value::from(said)).as_bytes());
        }
        self.heard.len() < 65_536
    }

    fn idle(&mut self, answer: &mut Vec<u8>, desk: &Desk) {
        let Some((told, when)) = &mut self.told else {
            return;
        };
        if when.elapsed() < TELL {
            return;
        }
        let now = state(&desk.radio());
        let mut news = Map::new();
        for (name, value) in &now {
            let before = told.get(name);
            if before == Some(value) {
                continue;
            }
            // Of the controls only those that are new.
            let part = match (value, before) {
                (Value::Object(all), Some(Value::Object(before))) => {
                    let new = all.iter().filter(|(k, v)| before.get(*k) != Some(*v));
                    new.map(|(k, v)| (k.clone(), v.clone())).collect()
                }
                _ => value.clone(),
            };
            news.insert(name.clone(), part);
        }
        (*told, *when) = (now, Instant::now());
        if !news.is_empty() {
            news.insert("event".into(), "state".into());
            answer.extend(format!("{}\n", Value::from(news)).as_bytes());
        }
    }
}

impl Plain {
    fn obey(&mut self, question: &Value, desk: &Desk) -> Done<Map<String, Value>> {
        let text = |name: &str| question.get(name).and_then(Value::as_str);
        let hz = |name: &str| match question.get(name) {
            None => Ok(None),
            Some(value) => value.as_f64().map(Some).ok_or(No::Wrong),
        };
        match text("do").unwrap_or("state") {
            "state" => {}
            "about" => return Ok(about(&desk.connected()?)),
            "set" => {
                if let Some(mode) = text("mode") {
                    // Its own name first, then what others call it.
                    desk.choose_named(mode).or_else(|no| {
                        let known = crate::modes::plain(mode).filter(|_| no == No::Missing);
                        desk.choose(known.ok_or(no)?)
                    })?;
                }
                if let Some(hz) = hz("frequency_hz")? {
                    desk.tune(Vfo::A, hz)?;
                }
                if let Some(hz) = hz("second_frequency_hz")? {
                    desk.tune(Vfo::B, hz)?;
                }
                if let Some(split) = question.get("split") {
                    desk.split(split.as_bool().ok_or(No::Wrong)?)?;
                }
                if let Some(name) = text("control") {
                    let radio = desk.connected()?;
                    let same = |c: &&Control| {
                        c.name.eq_ignore_ascii_case(name) || c.label.eq_ignore_ascii_case(name)
                    };
                    let control = radio.status.portrait.controls.iter().find(same);
                    let control = control.ok_or(No::Missing)?;
                    let value = meant(control, question.get("value"))?;
                    desk.set(&control.name, value)?;
                }
            }
            "key" => {
                let on = question
                    .get("on")
                    .and_then(Value::as_bool)
                    .ok_or(No::Wrong)?;
                let sound = question.get("sound").and_then(Value::as_bool);
                desk.key(on, sound.unwrap_or(false))?;
            }
            "morse" => desk.morse(text("text").ok_or(No::Wrong)?)?,
            "stop" => {
                desk.key(false, false)?;
                desk.stop_morse()?;
            }
            "command" => {
                let answer = desk.raw(text("command").ok_or(No::Wrong)?)?;
                let mut all = Map::new();
                all.insert("answer".into(), answer.into());
                return Ok(all);
            }
            "subscribe" => {
                let now = state(&desk.radio());
                self.told = Some((now.clone(), Instant::now()));
                return Ok(now);
            }
            "unsubscribe" => {
                self.told = None;
                return Ok(Map::new());
            }
            _ => {
                return Err(No::Refused(
                    "do must be state, about, set, key, morse, stop, command, subscribe or unsubscribe".into(),
                ));
            }
        }
        Ok(state(&desk.radio()))
    }
}

/// A value as a script writes it: a number, true or false, on or off, or the name of a choice.
fn meant(control: &Control, value: Option<&Value>) -> Done<f64> {
    let value = match value {
        None if control.kind == Kind::Action => return Ok(1.0),
        None => return Err(No::Wrong),
        Some(Value::Bool(on)) => return Ok((*on).into()),
        Some(Value::Number(number)) => return number.as_f64().ok_or(No::Wrong),
        Some(Value::String(text)) => text.trim(),
        Some(_) => return Err(No::Wrong),
    };
    if let Kind::Choice(all) = &control.kind {
        let place = all.iter().position(|c| c.eq_ignore_ascii_case(value));
        return place.map(|p| p as f64).ok_or(No::Wrong);
    }
    match value.to_lowercase().as_str() {
        "on" => Ok(1.0),
        "off" => Ok(0.0),
        text => text.parse().map_err(|_| No::Wrong),
    }
}

fn shown(control: &Control, value: f64) -> Value {
    match &control.kind {
        Kind::Switch => (value > 0.0).into(),
        Kind::Choice(all) => json!(all.get(value as usize)),
        _ => json!((value * 10.0).round() / 10.0),
    }
}

fn state(radio: &Radio) -> Map<String, Value> {
    let status = &radio.status;
    let mut all = Map::new();
    let mut put = |name: &str, value: Value| _ = all.insert(name.into(), value);
    put("connected", radio.is_connected().into());
    put("radio", json!(status.name));
    put("frequency_hz", json!(status.frequency));
    put("second_frequency_hz", json!(radio.value("b")));
    put("split", radio.is_split().into());
    put("mode", json!(status.mode.as_ref().map(|m| &m.name)));
    put("transmitting", status.sending.into());
    put(
        "may_transmit",
        (radio.allowed && status.portrait.keys).into(),
    );
    let controls = status.portrait.controls.iter();
    let controls = controls.filter_map(|c| {
        let value = radio.value(&c.name)?;
        Some((c.name.clone(), shown(c, value)))
    });
    put("controls", Value::Object(controls.collect()));
    all
}

/// What does not change while the radio is connected.
fn about(radio: &Radio) -> Map<String, Value> {
    let portrait = &radio.status.portrait;
    let controls = portrait.controls.iter().map(|c| {
        let mut about = json!({"label": c.label, "settable": c.settable});
        let (kind, more) = match &c.kind {
            Kind::Frequency => ("frequency", None),
            Kind::Level {
                low, high, unit, ..
            } => ("level", Some(("range", json!([low, high, unit])))),
            Kind::Meter { low, high, unit } => ("meter", Some(("range", json!([low, high, unit])))),
            Kind::Switch => ("switch", None),
            Kind::Choice(all) => ("choice", Some(("choices", json!(all)))),
            Kind::Action => ("action", None),
        };
        about["kind"] = kind.into();
        if let Some((name, value)) = more {
            about[name] = value;
        }
        (c.name.clone(), about)
    });
    let mut all = Map::new();
    all.insert("radio".into(), json!(radio.status.name));
    all.insert("modes".into(), json!(portrait.modes));
    all.insert("controls".into(), Value::Object(controls.collect()));
    all.insert("transmits".into(), portrait.keys.into());
    all.insert("morse".into(), portrait.morse.into());
    all.insert("commands".into(), portrait.raw.into());
    all
}
