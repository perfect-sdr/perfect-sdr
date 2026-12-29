// SPDX-License-Identifier: MPL-2.0

//! A transceiver that is connected to another computer, such as a remote station.
//!
//! There a [`Teller`] says what the radio is like and does what is wanted of it. Here a [`Far`] stands behind a [`Rig`]
//! that looks like any other. Both speak in short texts of JSON, which somebody else carries over in the right order.
//! How the radio is comes whole at first and then only with what is new, because there is little room on the road.
//!
//! Nobody transmits this way. That needs more care than a list of controls, and has a way of its own.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};

use serde_json::{Map, Value, json};

use crate::definition::{Control, Kind};
use crate::link::Portrait;
use crate::menu::MenuItem;
use crate::scope::Sweep;
use crate::trace::Trace;
use crate::{Connection, Mode, Order, RadioMode, Rig, Said, State, Status, Stop, lock};

/// Longer texts of a radio or a person are cut.
const LONGEST_TEXT: usize = 2_000;
/// So many controls, modes or choices are believed.
const MOST: usize = 1_000;

fn clean(v: &Value) -> Option<String> {
    let text = v.as_str()?.chars().filter(|c| !c.is_control());
    Some(text.take(LONGEST_TEXT).collect())
}

fn texts(v: &Value) -> Vec<String> {
    let all = v.as_array().into_iter().flatten();
    all.take(MOST).filter_map(clean).collect()
}

fn mode_named(name: &str) -> Option<Mode> {
    use Mode::*;
    [Lsb, Usb, Cw, Am, Fm, Wfm]
        .into_iter()
        .find(|m| m.name() == name)
}

fn control_json(control: &Control) -> Value {
    let (kind, more) = match &control.kind {
        Kind::Frequency => ("frequency", Value::Null),
        Kind::Level {
            low,
            high,
            step,
            unit,
        } => ("level", json!([low, high, step, unit])),
        Kind::Switch => ("switch", Value::Null),
        Kind::Choice(all) => ("choice", json!(all)),
        Kind::Meter { low, high, unit } => ("meter", json!([low, high, unit])),
        Kind::Action => ("action", Value::Null),
    };
    json!([control.name, control.label, control.settable, kind, more])
}

fn read_control(v: &Value) -> Option<Control> {
    let more = &v[4];
    let number = |i: usize| more[i].as_f64();
    let unit = |i: usize| clean(&more[i]).unwrap_or_default();
    Some(Control {
        name: clean(&v[0])?,
        label: clean(&v[1])?,
        settable: v[2].as_bool()?,
        kind: match v[3].as_str()? {
            "frequency" => Kind::Frequency,
            "level" => Kind::Level {
                low: number(0)?,
                high: number(1).filter(|high| *high >= number(0).unwrap_or(0.0))?,
                step: number(2).filter(|step| *step > 0.0)?,
                unit: unit(3),
            },
            "switch" => Kind::Switch,
            "choice" => Kind::Choice(texts(more)),
            "meter" => Kind::Meter {
                low: number(0)?,
                high: number(1)?,
                unit: unit(2),
            },
            "action" => Kind::Action,
            // From a newer version.
            _ => return None,
        },
    })
}

fn portrait_json(portrait: &Portrait) -> Value {
    let controls: Vec<Value> = portrait.controls.iter().map(control_json).collect();
    let items = portrait.menu_items.iter();
    let items: Vec<Value> = items
        .map(|i| json!([i.number, i.label, i.values]))
        .collect();
    json!({
        "name": portrait.name,
        "controls": controls,
        "modes": portrait.modes,
        "spectrum": portrait.spectrum,
        "raw": portrait.raw,
        "menu": portrait.menu,
        "menu_items": items,
        "step": portrait.step,
    })
}

fn read_item(v: &Value) -> Option<MenuItem> {
    Some(MenuItem {
        number: v[0].as_u64()?.try_into().ok()?,
        label: clean(&v[1])?,
        values: clean(&v[2]).unwrap_or_default(),
    })
}

fn read_portrait(v: &Value) -> Portrait {
    let items = v["menu_items"].as_array().into_iter().flatten();
    let controls = v["controls"].as_array().into_iter().flatten();
    Portrait {
        name: clean(&v["name"]),
        controls: controls.take(MOST).filter_map(read_control).collect(),
        modes: texts(&v["modes"]),
        keys: false,
        has_two_keys: false,
        morse: false,
        spectrum: v["spectrum"].as_bool().unwrap_or_default(),
        raw: v["raw"].as_bool().unwrap_or_default(),
        hold: false,
        // Only that of the main receiver comes over the line.
        sub_spectrum: false,
        menu: v["menu"].as_bool().unwrap_or_default(),
        menu_items: items.take(MOST).filter_map(read_item).collect(),
        step: v["step"].as_f64().filter(|s| *s >= 0.0).unwrap_or_default(),
    }
}

/// Says for one listener what the radio is like, and does what this one wants.
#[derive(Default)]
pub struct Teller {
    /// What was told last.
    told: Option<Status>,
    /// The number of the last wish that was done, and the one that was told.
    done: (u64, u64),
    problems: Vec<String>,
    raws: Vec<(u64, Receiver<Said<String>>)>,
    /// Whether this one wants the spectrum of the radio.
    pub spectrum: bool,
}

impl Teller {
    /// What is new, if there is anything. `rejected` is what the radio did not want to do.
    pub fn news(
        &mut self,
        status: &Status,
        rejected: Option<&str>,
        sweep: Option<&Sweep>,
    ) -> Option<String> {
        let mut news = Map::new();
        let mut tell = |name: &str, value: Value| _ = news.insert(name.into(), value);
        let is_there = status.connection == Connection::Connected;
        let old = self.told.take().filter(|_| is_there);
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        if !is_there {
            // Said once; the state of the station holds the reason.
            self.raws.clear();
            self.told = Some(Status {
                connection: status.connection.clone(),
                ..Default::default()
            });
            return None;
        }
        if is_new || !Arc::ptr_eq(&old.portrait, &status.portrait) {
            tell("portrait", portrait_json(&status.portrait));
        }
        if is_new || old.frequency != status.frequency {
            tell("frequency", json!(status.frequency));
        }
        if is_new || old.mode != status.mode {
            let mode = status.mode.as_ref();
            tell(
                "mode",
                json!(mode.map(|m| json!([m.name, m.like.map(Mode::name)]))),
            );
        }
        if is_new || old.level != status.level {
            tell("level", json!(status.level));
        }
        if is_new || old.sending != status.sending {
            tell("sending", json!(status.sending));
        }
        if is_new || old.settled != status.settled {
            tell("settled", json!(status.settled));
        }
        let changed = status.values.iter();
        let changed = changed.filter(|(name, value)| old.values.get(*name) != Some(value));
        let mut values: Map<String, Value> = changed
            .map(|(name, value)| (name.clone(), json!(value)))
            .collect();
        for gone in old.values.keys() {
            if !status.values.contains_key(gone) {
                values.insert(gone.clone(), Value::Null);
            }
        }
        if !values.is_empty() {
            tell("values", values.into());
        }
        if self.done.0 != self.done.1 {
            self.done.1 = self.done.0;
            tell("done", json!(self.done.0));
        }
        let mut problems = std::mem::take(&mut self.problems);
        problems.extend(rejected.map(Into::into));
        if !problems.is_empty() {
            tell("problems", json!(problems));
        }
        let mut answers = Vec::new();
        self.raws.retain(|(number, waits)| {
            let answer = match waits.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => Err("the connection is gone".into()),
            };
            answers.push(json!([
                number,
                answer.is_ok(),
                answer.unwrap_or_else(|e| e)
            ]));
            false
        });
        if !answers.is_empty() {
            tell("answers", answers.into());
        }
        if let Some(sweep) = sweep.filter(|_| self.spectrum) {
            let levels: Vec<i64> = sweep.levels.iter().map(|l| l.round() as i64).collect();
            tell("sweep", json!([sweep.from, sweep.to, levels]));
        }
        self.told = Some(status.clone());
        (!news.is_empty()).then(|| Value::Object(news).to_string())
    }

    /// Does what was wanted, or notes that it `may` not be done now. Nothing makes the radio transmit unless
    /// [`Rig::allow_sending`] was called for it.
    pub fn obey(&mut self, rig: &Rig, wishes: &str, may: Said<()>) {
        let Ok(wishes) = serde_json::from_str::<Value>(wishes) else {
            return;
        };
        let mut refused = None;
        for wish in wishes["wishes"].as_array().into_iter().flatten() {
            let what = &wish[1];
            // Everybody may ask to see the spectrum.
            if wish[0] == "spectrum" {
                self.spectrum = what.as_bool().unwrap_or_default();
                continue;
            }
            if let Err(why) = &may {
                if wish[0] == "raw" || wish[0] == "menu" {
                    let number = wish[2].as_u64().unwrap_or_default();
                    let (say, hear) = std::sync::mpsc::channel();
                    let _ = say.send(Err(why.clone()));
                    self.raws.push((number, hear));
                }
                refused = Some(why.clone());
                continue;
            }
            let done = match wish[0].as_str() {
                Some("frequency") => match what.as_f64() {
                    Some(hz) if (1e3..=1e12).contains(&hz) => {
                        rig.set_frequency(hz);
                        Ok(())
                    }
                    _ => Err("This frequency is not possible".into()),
                },
                Some("mode") => {
                    if let Some(name) = clean(what) {
                        rig.set_mode_named(&name);
                    }
                    Ok(())
                }
                Some("set") => {
                    let value = wish[2].as_f64().unwrap_or(f64::NAN);
                    rig.set(what.as_str().unwrap_or_default(), value)
                }
                Some("raw") => {
                    let number = wish[2].as_u64().unwrap_or_default();
                    if self.raws.len() < 32 {
                        let command = clean(what).unwrap_or_default();
                        self.raws.push((number, rig.raw(&command)));
                    }
                    Ok(())
                }
                Some("menu") => {
                    let number = wish[2].as_u64().unwrap_or_default();
                    let item = what.as_u64().and_then(|i| u32::try_from(i).ok());
                    if let Some(item) = item.filter(|_| self.raws.len() < 32) {
                        let answer = match clean(&wish[3]) {
                            Some(value) => rig.write_menu(item, &value),
                            None => rig.read_menu(item),
                        };
                        self.raws.push((number, answer));
                    }
                    Ok(())
                }
                _ => Err("The remote station is older than this app and does not know that".into()),
            };
            self.problems.extend(done.err());
        }
        self.problems.extend(refused);
        self.done.0 = wishes["number"].as_u64().unwrap_or(self.done.0);
    }
}

/// Stands behind a [`Rig`] whose radio is elsewhere.
pub struct Far {
    state: State,
    stop: Stop,
    /// Goes with this, so that nobody waits for a radio that is not here.
    _end: Sender<()>,
    number: u64,
    /// The last number that the other side has done, and whether its radio has settled.
    done: (u64, bool),
    raws: HashMap<u64, Sender<Said<String>>>,
}

impl Rig {
    /// A radio somewhere else, and what somebody has to keep going for it.
    pub fn far() -> (Self, Far) {
        let (state, stop) = (State::default(), Stop::default());
        let (end, ended) = std::sync::mpsc::channel();
        let far = Far {
            state: state.clone(),
            stop: stop.clone(),
            _end: end,
            number: 0,
            done: (0, false),
            raws: HashMap::new(),
        };
        let trace = Trace::default();
        let rig = Self {
            cable: None,
            state,
            stop,
            ended,
            trace,
        };
        (rig, far)
    }
}

impl Far {
    /// Whether nobody has the [`Rig`] any more.
    pub fn is_over(&self) -> bool {
        self.stop.0.load(Ordering::Relaxed)
    }

    /// The number under which the answer comes back.
    fn waits(&mut self, answer: Sender<Said<String>>) -> u64 {
        let number = self.raws.keys().max().map_or(self.number * 100, |n| n + 1);
        self.raws.insert(number, answer);
        number
    }

    /// What is wanted since the last time.
    pub fn wishes(&mut self) -> Option<String> {
        let orders = std::mem::take(&mut lock(&self.state).orders);
        let mut wishes = Vec::new();
        for order in orders {
            wishes.push(match order {
                Order::Frequency(hz) => json!(["frequency", hz]),
                Order::Mode(name) => json!(["mode", name]),
                Order::Set(name, value) => json!(["set", name, value]),
                Order::Spectrum(on) => json!(["spectrum", on]),
                Order::Raw(command, answer) => json!(["raw", command, self.waits(answer)]),
                Order::Menu(item, value, answer) => {
                    json!(["menu", item, self.waits(answer), value])
                }
                // See above.
                Order::Key { .. } | Order::Morse(_) | Order::StopMorse => continue,
            });
        }
        if wishes.is_empty() {
            return None;
        }
        self.number += 1;
        Some(json!({"number": self.number, "wishes": wishes}).to_string())
    }

    /// Takes in what a [`Teller`] has said.
    pub fn hear(&mut self, news: &str) {
        let Ok(news) = serde_json::from_str::<Value>(news) else {
            return;
        };
        let mut shared = lock(&self.state);
        if let Some(portrait) = news.get("portrait") {
            let portrait = Arc::new(read_portrait(portrait));
            shared.status = Status {
                connection: Connection::Connected,
                name: portrait.name.clone(),
                portrait,
                ..Default::default()
            };
        }
        if shared.status.connection != Connection::Connected {
            return;
        }
        let status = &mut shared.status;
        if let Some(hz) = news.get("frequency") {
            status.frequency = hz.as_f64();
        }
        if let Some(mode) = news.get("mode") {
            status.mode = clean(&mode[0]).map(|name| RadioMode {
                name,
                like: mode[1].as_str().and_then(mode_named),
            });
        }
        if let Some(level) = news.get("level") {
            status.level = level.as_f64().map(|l| l as f32);
        }
        if let Some(sending) = news.get("sending") {
            status.sending = sending.as_bool().unwrap_or_default();
        }
        for (name, value) in news["values"].as_object().into_iter().flatten() {
            match value.as_f64() {
                Some(value) if status.values.len() < MOST => {
                    status.values.insert(name.clone(), value);
                }
                _ => _ = status.values.remove(name),
            }
        }
        if let Some(settled) = news["settled"].as_bool() {
            self.done.1 = settled;
        }
        if let Some(done) = news["done"].as_u64() {
            self.done.0 = done;
        }
        let problems = texts(&news["problems"]);
        if let Some(problem) = problems.last() {
            shared.rejected = Some(problem.clone());
        }
        shared.status.settled = self.done == (self.number, true) && shared.orders.is_empty();
        if let Some(levels) = news["sweep"][2].as_array() {
            let (from, to) = (news["sweep"][0].as_f64(), news["sweep"][1].as_f64());
            let levels = levels.iter().filter_map(|l| Some(l.as_f64()? as f32));
            if let (Some(from), Some(to)) = (from, to)
                && to > from
            {
                shared.sweep = Some(Sweep {
                    from,
                    to,
                    levels: levels.collect(),
                });
            }
        }
        drop(shared);
        for answer in news["answers"].as_array().into_iter().flatten() {
            let waits = answer[0].as_u64().and_then(|n| self.raws.remove(&n));
            if let Some(waits) = waits {
                let text = clean(&answer[2]).unwrap_or_default();
                let _ = waits.send(match answer[1].as_bool() {
                    Some(true) => Ok(text),
                    _ => Err(text),
                });
            }
        }
    }

    /// The radio cannot be reached now, for this reason if there is one.
    pub fn lose(&mut self, why: Option<String>) {
        self.raws.clear();
        self.done = (self.number, false);
        let mut shared = lock(&self.state);
        shared.orders.clear();
        shared.sweep = None;
        shared.status = Status {
            connection: why.map_or(Connection::Connecting, Connection::Retrying),
            values: BTreeMap::new(),
            ..Default::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> Status {
        let control = |name: &str, kind: Kind, settable: bool| Control {
            name: name.into(),
            label: format!("The {name}"),
            kind,
            settable,
        };
        let level = Kind::Level {
            low: 0.0,
            high: 100.0,
            step: 0.5,
            unit: "W".into(),
        };
        let meter = Kind::Meter {
            low: 1.0,
            high: 5.0,
            unit: String::new(),
        };
        Status {
            connection: Connection::Connected,
            name: Some("Q-1".into()),
            frequency: Some(7_100_000.0),
            mode: Some(RadioMode {
                name: "USB-D".into(),
                like: Some(Mode::Usb),
            }),
            level: Some(-12.0),
            settled: true,
            values: [("power", 50.0), ("split", 0.0)]
                .map(|(n, v)| (n.into(), v))
                .into(),
            portrait: Arc::new(Portrait {
                name: Some("Q-1".into()),
                controls: vec![
                    control("b", Kind::Frequency, true),
                    control("power", level, true),
                    control("split", Kind::Switch, true),
                    control(
                        "agc",
                        Kind::Choice(vec!["Slow".into(), "Fast".into()]),
                        true,
                    ),
                    control("swr", meter, false),
                    control("swap", Kind::Action, true),
                ],
                modes: vec!["USB".into(), "USB-D".into()],
                keys: true,
                morse: true,
                spectrum: true,
                raw: true,
                hold: true,
                menu: true,
                menu_items: vec![MenuItem {
                    number: 7,
                    label: "Beep".into(),
                    values: "0 to 20".into(),
                }],
                step: 10.0,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn the_radio_looks_the_same_from_afar() {
        let (rig, mut far) = Rig::far();
        let (mut teller, mut now) = (Teller::default(), status());
        assert_eq!(rig.status().connection, Connection::Connecting);
        far.hear(&teller.news(&now, None, None).unwrap());
        let seen = rig.status();
        assert_eq!(seen.portrait.controls, now.portrait.controls);
        assert_eq!(seen.portrait.modes, now.portrait.modes);
        assert_eq!(seen.portrait.menu_items, now.portrait.menu_items);
        assert_eq!((seen.portrait.menu, seen.portrait.step), (true, 10.0));
        // Transmitting goes another way.
        assert!(!seen.portrait.keys && !seen.portrait.morse);
        assert!(rig.key(true, false).is_err());
        let same = |a: &Status, b: &Status| {
            assert_eq!(
                (&a.name, a.frequency, &a.mode, a.level, &a.values),
                (&b.name, b.frequency, &b.mode, b.level, &b.values)
            );
        };
        same(&seen, &now);
        assert!(seen.settled);

        // Only what is new is said again.
        assert_eq!(teller.news(&now, None, None), None);
        now.values.insert("power".into(), 55.5);
        now.values.remove("split");
        let news = teller.news(&now, None, None).unwrap();
        assert_eq!(news, r#"{"values":{"power":55.5,"split":null}}"#);
        far.hear(&news);
        same(&rig.status(), &now);

        let news = teller.news(&now, Some("The radio says no"), None).unwrap();
        far.hear(&news);
        assert_eq!(rig.take_rejected().unwrap(), "The radio says no");

        // The spectrum comes only to those who want it.
        let sweep = Sweep {
            from: 7e6,
            to: 7.2e6,
            levels: vec![-60.0, -10.0],
        };
        assert_eq!(teller.news(&now, None, Some(&sweep)), None);
        teller.spectrum = true;
        far.hear(&teller.news(&now, None, Some(&sweep)).unwrap());
        assert_eq!(rig.take_sweep(), Some(sweep));

        far.lose(Some("no line".into()));
        let lost = Connection::Retrying("no line".into());
        assert_eq!(rig.status().connection, lost);
        assert!(rig.set("power", 1.0).is_err());
        // What changed without the rest makes no sense.
        far.hear(r#"{"frequency":1}"#);
        assert_eq!(rig.status().frequency, None);
        assert!(!far.is_over());
        rig.close();
        assert!(far.is_over());
    }

    #[test]
    fn wishes_arrive_in_order_and_count() {
        let (rig, mut far) = Rig::far();
        let mut teller = Teller::default();
        far.hear(&teller.news(&status(), None, None).unwrap());
        assert_eq!(far.wishes(), None);
        assert!(rig.set("swr", 2.0).is_err());
        assert!(rig.set("power", 101.0).is_err());
        rig.set("power", 10.0).unwrap();
        rig.set("power", 20.0).unwrap();
        rig.set_mode_named("USB");
        let answer = rig.raw("FA;");
        let menu = rig.write_menu(7, "12");
        assert!(!rig.status().settled);
        let wishes = far.wishes().unwrap();
        let expected = json!({"number": 1, "wishes": [["set", "power", 20.0], ["mode", "USB"], ["raw", "FA;", 0], ["menu", 7, 1, "12"]]});
        assert_eq!(serde_json::from_str::<Value>(&wishes).unwrap(), expected);

        // Nobody at the other end lets it through.
        let (other, _) = Rig::far();
        teller.obey(&other, &wishes, Err("Somebody else holds it".into()));
        far.hear(&teller.news(&status(), None, None).unwrap());
        assert_eq!(rig.take_rejected().unwrap(), "Somebody else holds it");
        assert_eq!(
            answer.try_recv().unwrap(),
            Err("Somebody else holds it".into())
        );
        assert!(menu.try_recv().unwrap().is_err());
        assert!(rig.status().settled);
    }

    #[test]
    fn nonsense_does_no_harm() {
        let (rig, mut far) = Rig::far();
        let mut teller = Teller::default();
        for text in [
            "",
            "[]",
            "{}",
            "null",
            r#"{"portrait":7}"#,
            r#"{"values":[1]}"#,
        ] {
            far.hear(text);
            teller.obey(&rig, text, Ok(()));
        }
        let odd = r#"{"portrait":{"controls":[["a","A",true,"level",[1,0,0,""]],["b","B",true,"new",null],3]}}"#;
        far.hear(odd);
        assert!(rig.status().portrait.controls.is_empty());
        teller.obey(&rig, r#"{"wishes":[["dance",1],["frequency",-5]]}"#, Ok(()));
        assert_eq!(teller.problems.len(), 2);
    }
}
