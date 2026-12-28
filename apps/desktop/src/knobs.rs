// SPDX-License-Identifier: MPL-2.0

//! Tuning knobs, jog wheels and MIDI controllers: what each of their controls does.
//!
//! `crates/knob` finds them and says what is turned and pressed. What that does is chosen from the same functions as for
//! keys, see `keys.rs`: the person turns or presses something, which is learning, and then chooses. A control with the
//! name Dial or Ring tunes until something else is chosen for it. Off until it is switched on.

pub mod page;

use std::collections::{HashMap, HashSet};

use gpui::Context;
use perfect_sdr_knob::{Device, Event, Knobs, Way, What};
use serde_json::{Value, json};

use crate::keys::Named;
use crate::keys::deeds::{Turn, Whose};
use crate::keys::talk::{self, By};
use crate::station::*;

pub const PAGE: &str = "Knobs and pads";
pub const SWITCH: &str = "Use knobs and pads";
/// What each control does, as JSON.
pub const KNOBS: &str = "Own knobs";
pub const FIND: &str = "Function for a knob";
pub const NOTE: &str = "Works with the Griffin PowerMate, Contour ShuttleXpress and ShuttlePro, FlexControl, and every controller that speaks \
    MIDI. One that is unplugged works again when it is back.";

/// More controls than anybody has.
const MOST: usize = 500;
/// So long a MIDI control is watched to find out how it tells its turns, in frames of 25 ms.
const WATCH: u64 = 80;
/// Of one frame. The rest waits for the next.
const AT_ONCE: usize = 200;
/// Steps in a second for each position of a ring with a spring.
const PACE: [f64; 8] = [0.0, 1.0, 2.0, 4.0, 8.0, 15.0, 30.0, 60.0];

/// Programs can also send MIDI, and none of them may switch these on.
const ONLY_BY_HAND: [&str; 3] = [
    crate::transceiver::send::ALLOWED,
    crate::transmit::ON_AIR,
    crate::sharing::MAY_SEND,
];

/// A control and what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub device: String,
    pub control: String,
    pub way: Way,
    pub does: Named,
    /// To the left is more.
    pub round: bool,
}

/// What was turned or pressed to be learned.
#[derive(Clone, Debug, PartialEq)]
pub struct Learned {
    pub device: String,
    pub control: String,
    pub way: Way,
    /// It is turned, not pressed.
    pub turns: bool,
}

enum Learning {
    /// For anything to be touched.
    Waits,
    /// A MIDI control, its values so far and when it began.
    Watches(String, String, Vec<u8>, u64),
}

type Place = (String, String);

#[derive(Default)]
pub struct Pads {
    knobs: Option<Knobs>,
    #[cfg(test)]
    pub hand: Option<perfect_sdr_knob::Hand>,
    list: Vec<Own>,
    read: Option<String>,
    learning: Option<Learning>,
    pub learned: Option<Learned>,
    /// The last thing each device said.
    said: HashMap<String, String>,
    /// Buttons that tell with a value whether they are down.
    down: HashSet<Place>,
    /// Rings that are held, and what is left of a step.
    rings: HashMap<Place, (i8, f64)>,
    /// Where a slider was before.
    places: HashMap<Place, f64>,
}

fn read(text: &str) -> Vec<Own> {
    let all: Value = serde_json::from_str(text).unwrap_or_default();
    let own = |v: &Value| {
        let text = |name: &str| v[name].as_str().unwrap_or_default().to_string();
        let own = Own {
            device: text("device"),
            control: text("control"),
            way: Way::named(&text("way")).unwrap_or_default(),
            does: Named::new(text("function"), text("group")),
            round: v["reversed"].as_bool().unwrap_or(false),
        };
        let whole = !own.device.is_empty() && !own.control.is_empty() && !own.does.name.is_empty();
        let allowed = !ONLY_BY_HAND.contains(&own.does.name.as_str());
        (whole && allowed).then_some(own)
    };
    let all = all.as_array().into_iter().flatten();
    all.filter_map(own).take(MOST).collect()
}

fn to_json(own: &Own) -> Value {
    json!({
        "device": own.device, "control": own.control, "way": own.way.name(),
        "function": own.does.name, "group": own.does.group, "reversed": own.round,
    })
}

/// In words, for the settings.
fn words(event: &Event) -> String {
    let control = &event.control;
    match event.what {
        What::Turned(n) if n > 0 => format!("{control}: {n} to the right"),
        What::Turned(n) => format!("{control}: {} to the left", -n),
        What::Held(n) => format!("{control}: at {n}"),
        What::Down => format!("{control}: pressed"),
        What::Up => format!("{control}: let go"),
        What::Tapped => format!("{control}: pressed"),
        What::Value(n) => format!("{control}: {n}"),
        What::Place(part) => format!("{control}: {:.0} %", part * 100.0),
    }
}

impl Station {
    pub fn own_knobs(&self) -> Vec<Own> {
        match self.knobs.read.as_deref() == Some(self.text(KNOBS)) {
            true => self.knobs.list.clone(),
            false => read(self.text(KNOBS)),
        }
    }

    fn keep_knobs(&mut self, list: &[Own]) {
        let text = match list.is_empty() {
            true => String::new(),
            false => Value::from_iter(list.iter().map(to_json)).to_string(),
        };
        self.texts.insert(KNOBS, text);
        self.unsaved = true;
    }

    /// The devices that are plugged in.
    pub fn knob_devices(&self) -> Vec<Device> {
        self.knobs
            .knobs
            .as_ref()
            .map(Knobs::devices)
            .unwrap_or_default()
    }

    pub fn has_knob(&self, device: &str) -> bool {
        let there = |d: &Device| d.name == device && d.problem.is_none();
        self.knob_devices().iter().any(there)
    }

    pub fn last_said(&self, device: &str) -> Option<&String> {
        self.knobs.said.get(device)
    }

    /// Lets this control do something else from now on.
    pub fn set_knob(&mut self, own: Own) -> Result<(), String> {
        if own.device.trim().is_empty() || own.control.trim().is_empty() {
            return Err("Name the device and the control, or learn it first".into());
        }
        if ONLY_BY_HAND.contains(&own.does.name.as_str()) {
            return Err("Only a person can switch this on, in the app".into());
        }
        let mut list = self.own_knobs();
        list.retain(|o| (&o.device, &o.control) != (&own.device, &own.control));
        if list.len() >= MOST {
            return Err("There are too many controls".into());
        }
        list.push(own);
        self.keep_knobs(&list);
        Ok(())
    }

    pub fn remove_knob(&mut self, device: &str, control: &str) -> Result<(), String> {
        let mut list = self.own_knobs();
        let before = list.len();
        list.retain(|o| (o.device.as_str(), o.control.as_str()) != (device, control));
        if list.len() == before {
            return Err(format!("Nothing was chosen for {control} of {device}"));
        }
        self.keep_knobs(&list);
        Ok(())
    }

    pub fn learn_knob(&mut self) -> Result<(), String> {
        if !self.is_on(SWITCH) {
            return Err("Switch on Use knobs and pads first".into());
        }
        self.knobs.learned = None;
        self.knobs.learning = Some(Learning::Waits);
        Ok(())
    }

    pub fn stop_learning(&mut self) {
        (self.knobs.learning, self.knobs.learned) = (None, None);
    }

    pub fn is_learning(&self) -> bool {
        self.knobs.learning.is_some()
    }

    /// Gives what was learned a function.
    pub fn choose_for_learned(&mut self, does: Named) {
        let Some(learned) = self.knobs.learned.take() else {
            return;
        };
        let done = self.set_knob(Own {
            device: learned.device,
            control: learned.control,
            way: learned.way,
            does,
            round: false,
        });
        self.texts.insert(FIND, String::new());
        self.editing = None;
        self.or_say(done);
    }

    fn learn(&mut self, event: &Event) {
        let place = (event.device.clone(), event.control.clone());
        let turns = match event.what {
            What::Up | What::Held(0) => return,
            What::Value(value) => {
                match &mut self.knobs.learning {
                    Some(Learning::Watches(device, control, values, _)) => {
                        if (&place.0, &place.1) == (&*device, &*control) {
                            values.push(value);
                        }
                    }
                    learning => {
                        *learning =
                            Some(Learning::Watches(place.0, place.1, vec![value], self.ticks));
                    }
                }
                return;
            }
            What::Turned(_) | What::Held(_) | What::Place(_) => true,
            What::Down | What::Tapped => false,
        };
        // Something else is being watched already.
        if let Some(Learning::Watches(..)) = self.knobs.learning {
            return;
        }
        self.finish_learning(place, Way::Place, turns);
    }

    fn finish_learning(&mut self, (device, control): Place, way: Way, turns: bool) {
        self.knobs.learning = None;
        self.knobs.learned = Some(Learned {
            device,
            control,
            way,
            turns,
        });
    }

    /// Runs all the time.
    pub fn follow_knobs(&mut self, cx: &mut Context<Self>) {
        if !self.is_on(SWITCH) {
            if self.knobs.knobs.is_some() {
                self.knobs = Pads::default();
            }
            return;
        }
        if self.knobs.knobs.is_none() {
            #[cfg(not(test))]
            let knobs = Knobs::start();
            #[cfg(test)]
            let knobs = {
                let (knobs, hand) = Knobs::pretend();
                self.knobs.hand = Some(hand);
                knobs
            };
            self.knobs.knobs = Some(knobs);
            // Then the first button does not have to wait.
            self.want_functions();
        }
        if self.knobs.read.as_deref() != Some(self.text(KNOBS)) {
            let text = self.text(KNOBS).to_string();
            (self.knobs.list, self.knobs.read) = (read(&text), Some(text));
        }
        let mut events: Vec<Event> = Vec::new();
        while events.len() < AT_ONCE
            && let Some(event) = self.knobs.knobs.as_ref().and_then(Knobs::next)
        {
            // A fast turn is one long way, not many short ones.
            if let (Some(before), What::Turned(more)) = (events.last_mut(), event.what)
                && (&before.device, &before.control) == (&event.device, &event.control)
                && let What::Turned(n) = &mut before.what
            {
                *n = n.saturating_add(more);
                continue;
            }
            events.push(event);
        }
        let any = !events.is_empty();
        for event in events {
            self.knobs.said.insert(event.device.clone(), words(&event));
            match self.is_learning() {
                true => self.learn(&event),
                false => self.knob_says(event, cx),
            }
        }
        if let Some(Learning::Watches(device, control, values, since)) = &self.knobs.learning
            && self.ticks > since + WATCH
        {
            let way = Way::guess(values);
            let place = (device.clone(), control.clone());
            self.finish_learning(place, way, way != Way::Button);
            cx.notify();
        }
        self.follow_rings();
        if any || (self.page == PAGE && self.ticks.is_multiple_of(40)) {
            cx.notify();
        }
    }

    /// What was chosen for a control, or what it does by itself.
    fn knob_does(&self, device: &str, control: &str) -> Option<Own> {
        let chosen = |o: &&Own| (o.device.as_str(), o.control.as_str()) == (device, control);
        if let Some(own) = self.knobs.list.iter().find(chosen) {
            return Some(own.clone());
        }
        let whose = match self.receiver() {
            None if self.transceiver.status.frequency.is_some() => Whose::Transceiver,
            _ => Whose::Receiver,
        };
        ["Dial", "Ring"].contains(&control).then(|| Own {
            device: device.into(),
            control: control.into(),
            way: Way::Place,
            does: Named::new(Turn::Step(whose).name(), ""),
            round: false,
        })
    }

    fn knob_says(&mut self, event: Event, cx: &mut Context<Self>) {
        let place = (event.device.clone(), event.control.clone());
        let Some(own) = self.knob_does(&place.0, &place.1) else {
            return;
        };
        // Nobody is meant to use the station then.
        if self.lock.is_on() && !matches!(event.what, What::Up | What::Held(0)) {
            return;
        }
        match event.what {
            What::Turned(steps) => self.knob_turned(&own, f64::from(steps)),
            What::Held(0) => _ = self.knobs.rings.remove(&place),
            What::Held(at) => {
                let turned = Turn::named(&own.does.name).is_some();
                let ring = self.knobs.rings.entry(place).or_default();
                let begins = ring.0 == 0;
                ring.0 = at;
                // Something that is done once is not done again and again.
                if begins && !turned {
                    self.knob_turned(&own, f64::from(at));
                }
            }
            What::Down => self.knob_pressed(&own, true, cx),
            What::Tapped => self.knob_pressed(&own, false, cx),
            What::Up => self.knob_up(&place.0, &place.1),
            What::Value(value) => match own.way.steps(value) {
                Some(steps) => self.knob_turned(&own, f64::from(steps)),
                None if own.way == Way::Button => {
                    if value < 64 {
                        self.knobs.down.remove(&place);
                        self.knob_up(&place.0, &place.1);
                    } else if self.knobs.down.insert(place) {
                        self.knob_pressed(&own, true, cx);
                    }
                }
                None => self.knob_placed(&own, f64::from(value) / 127.0),
            },
            What::Place(part) => self.knob_placed(&own, f64::from(part)),
        }
    }

    fn knob_turned(&mut self, own: &Own, steps: f64) {
        let steps = if own.round { -steps } else { steps };
        if steps == 0.0 {
            return;
        }
        match Turn::named(&own.does.name) {
            Some(turn) => {
                let done = self.turn(&turn, steps);
                self.or_say(done);
            }
            None if talk::is_talk(&own.does.name) => {
                self.say("Something that is turned cannot be used to talk");
            }
            None if steps > 0.0 => self.do_named(&own.does),
            None => {}
        }
    }

    /// Something with two ends stands here now.
    fn knob_placed(&mut self, own: &Own, part: f64) {
        let place = (own.device.clone(), own.control.clone());
        let part = if own.round { 1.0 - part } else { part };
        let before = self.knobs.places.insert(place, part);
        match Turn::named(&own.does.name) {
            Some(turn @ (Turn::Step(_) | Turn::Digit(..))) => {
                // Its way is as long as a wheel turned a hundred times.
                let steps = before.map_or(0.0, |b| ((part - b) * 127.0).round());
                if steps != 0.0 {
                    let done = self.turn(&turn, steps);
                    self.or_say(done);
                }
            }
            Some(turn) => {
                let done = self.turn_to(&turn, part);
                self.or_say(done);
            }
            None if talk::is_talk(&own.does.name) => {
                self.say("Something that is turned cannot be used to talk");
            }
            // Pushed over the middle.
            None if part >= 0.5 && before.is_some_and(|b| b < 0.5) => self.do_named(&own.does),
            None => {}
        }
    }

    fn knob_pressed(&mut self, own: &Own, tells_when_up: bool, cx: &mut Context<Self>) {
        if talk::is_talk(&own.does.name) {
            if !tells_when_up {
                return self.say(
                    "This button does not tell when it is let go, so it cannot be used to talk",
                );
            }
            let by = By::Knob(own.device.clone(), own.control.clone());
            return self.begin_talk(&own.does.name, by, cx);
        }
        match Turn::named(&own.does.name) {
            Some(_) => self.knob_turned(own, 1.0),
            None => self.do_named(&own.does),
        }
    }

    /// A ring that is held goes on turning.
    fn follow_rings(&mut self) {
        let gone: Vec<Place> = self
            .knobs
            .rings
            .keys()
            .filter(|p| !self.has_knob(&p.0))
            .cloned()
            .collect();
        for place in gone {
            self.knobs.rings.remove(&place);
        }
        let mut turned = Vec::new();
        for (place, (at, rest)) in &mut self.knobs.rings {
            let pace = PACE[usize::from(at.unsigned_abs()).min(PACE.len() - 1)];
            *rest += pace * 0.025 * f64::from(at.signum());
            let steps = rest.trunc();
            *rest -= steps;
            if steps != 0.0 {
                turned.push((place.clone(), steps));
            }
        }
        for ((device, control), steps) in turned {
            if let Some(own) = self.knob_does(&device, &control)
                && Turn::named(&own.does.name).is_some()
            {
                self.knob_turned(&own, steps);
            }
        }
    }

    pub fn knobs_state(&self) -> Value {
        let device = |d: Device| {
            json!({
                "name": d.name, "problem": d.problem, "last": self.last_said(&d.name),
            })
        };
        let devices: Vec<Value> = self.knob_devices().into_iter().map(device).collect();
        let learned = self.knobs.learned.as_ref().map(|l| {
            json!({"device": l.device, "control": l.control, "way": l.way.name(), "turns": l.turns})
        });
        json!({
            "on": self.is_on(SWITCH),
            "devices": devices,
            "controls": self.own_knobs().iter().map(to_json).collect::<Vec<_>>(),
            "learning": self.is_learning(),
            "learned": learned,
            "can_be_turned": self.turns().iter().map(Turn::name).collect::<Vec<_>>(),
        })
    }

    /// What is learned or typed can be a function to turn as well as any other.
    pub fn known_for_knob(&self, name: &str, group: &str) -> Result<Named, String> {
        match Turn::named(name.trim()) {
            Some(turn) => Ok(Named::new(turn.name(), "")),
            None => self.known_function(name, group),
        }
    }
}

/// For the texts of an info button.
pub const HELP: &[(&str, &str)] = &[
    (
        SWITCH,
        "Listens to tuning knobs, jog wheels and MIDI controllers on this computer. A dial tunes at once; what everything else does \
         is up to you.",
    ),
    (
        page::DEVICES,
        "What is plugged in and what it said last. If something is turned and nothing appears here, another program may be using it.",
    ),
    (
        page::CONTROLS,
        "Press Learn, then turn or press something on the device, and choose what it does. Turn a MIDI knob a little to the right and \
         back, so that the app finds out how it tells its steps.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_read_as_it_was_written() {
        let own = Own {
            device: "Pad".into(),
            control: "Control 16, channel 2".into(),
            way: Way::Offset,
            does: Named::new("Volume", ""),
            round: true,
        };
        let text = json!([to_json(&own), {"device": "Pad"}, 5]).to_string();
        assert_eq!(read(&text), [own.clone()]);
        assert!(read("nonsense").is_empty());
        // Nobody can switch transmitting on through a changed file either.
        let does = Named::new(ONLY_BY_HAND[0], "");
        assert!(read(&json!([to_json(&Own { does, ..own })]).to_string()).is_empty());
    }
}
