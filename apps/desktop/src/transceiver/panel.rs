// SPDX-License-Identifier: MPL-2.0

//! Everything the connected transceiver can do, on the screen, in the search and for other programs.
//!
//! Which controls there are says the radio itself (see `crates/rig/src/radios`), so nothing here knows a model.

use std::sync::mpsc::{Receiver, TryRecvError};

use gpui::{Context, Div, Stateful};
use perfect_sdr_rig::{Control, Kind};
use serde_json::{Map, Value, json};

use super::*;
use crate::words::prelude::*;

/// Named commands of the person, as JSON.
pub const MACROS: &str = "Transceiver macros";
pub const MACRO_NAME: &str = "Macro name";
pub const COMMAND: &str = "Command to the radio";
/// The fields that are only typed into.
pub const TYPED: [&str; 2] = [MACRO_NAME, COMMAND];

/// What pressing something does.
pub type Run = Box<dyn Fn(&mut Station)>;

/// The last command of the person and what the radio said.
#[derive(Default)]
pub struct Asked {
    command: String,
    waits: Option<Receiver<Result<String, String>>>,
    answer: Option<Result<String, String>>,
}

impl Asked {
    fn words(&self) -> Option<String> {
        if self.command.is_empty() {
            return None;
        }
        Some(match &self.answer {
            None => format!("{}: waiting for the answer", self.command),
            Some(Ok(answer)) if answer.is_empty() => format!("{}: done", self.command),
            Some(Ok(answer)) => format!("{}: {answer}", self.command),
            Some(Err(reason)) => format!("{}: {reason}", self.command),
        })
    }
}

impl Transceiver {
    /// The last command and its answer.
    pub fn command_words(&self) -> Option<String> {
        self.asked.words()
    }
}

/// A value in words.
pub fn shown(kind: &Kind, value: f64) -> String {
    let number = |value: f64, step: f64| match step.fract() == 0.0 {
        true => format!("{value:.0}"),
        false => format!("{value:.1}"),
    };
    match kind {
        Kind::Frequency => format!("{} MHz", mhz(value)),
        Kind::Level { step, unit, .. } => format!("{} {unit}", number(value, *step)),
        Kind::Meter { unit, .. } => format!("{value:.1} {unit}"),
        Kind::Switch => if value > 0.0 { "On" } else { "Off" }.into(),
        Kind::Choice(all) => all.get(value as usize).cloned().unwrap_or_default(),
        Kind::Action => String::new(),
    }
    .trim()
    .to_string()
}

/// The value one press further, up or down.
pub fn further(kind: &Kind, value: f64, up: bool) -> f64 {
    let sign = if up { 1.0 } else { -1.0 };
    match kind {
        Kind::Level {
            low, high, step, ..
        } => {
            // From one end to the other in about twenty presses.
            let coarse = ((high - low) / 20.0 / step).round().max(1.0) * step;
            let to = ((value - low) / coarse).round() + sign;
            (low + to * coarse).clamp(*low, *high)
        }
        Kind::Choice(all) => (value + sign).rem_euclid(all.len().max(1) as f64),
        Kind::Frequency => (value + sign * 100.0).max(1e3),
        _ => 1.0 - value,
    }
}

/// Reads a value as a person or a program writes it: a number, on or off, or the name of a choice.
fn meant(control: &Control, text: &str) -> Result<f64, String> {
    let text = text.trim();
    if let Kind::Choice(all) = &control.kind {
        let same = |c: &String| c.eq_ignore_ascii_case(text);
        return match all.iter().position(same) {
            Some(place) => Ok(place as f64),
            None => Err(format!("{} can be {}", control.label, all.join(", "))),
        };
    }
    match text.to_lowercase().as_str() {
        "on" | "true" => return Ok(1.0),
        "off" | "false" => return Ok(0.0),
        "" if control.kind == Kind::Action => return Ok(1.0),
        _ => {}
    }
    text.parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
        .ok_or(format!("{} needs a value", control.label))
}

impl Station {
    /// Shows everything about the transceiver, wherever this device has it.
    pub fn open_transceiver(&mut self) {
        self.show(Screen::Rig);
        self.set_option(PAGE, PAGES[0]);
    }

    fn control(&self, name: &str) -> Result<Control, String> {
        let all = &self.transceiver.status.portrait.controls;
        let same =
            |c: &&Control| c.name.eq_ignore_ascii_case(name) || c.label.eq_ignore_ascii_case(name);
        if self.transceiver.status.connection != Connection::Connected {
            return Err("The transceiver is not connected".into());
        }
        all.iter().find(same).cloned().ok_or_else(|| {
            let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
            format!("There is no \"{name}\". Possible: {}", names.join(", "))
        })
    }

    pub fn set_transceiver_control(&mut self, name: &str, value: f64) -> Result<(), String> {
        let rig = self.transceiver.rig.as_ref();
        let (_, rig) = rig.ok_or("The transceiver is not connected")?;
        rig.set(name, value)?;
        self.note_control(name, value);
        Ok(())
    }

    /// Chooses a mode by the name the radio has for it, such as `USB-D` for digital modes.
    pub fn set_transceiver_mode(&mut self, name: &str) -> Result<(), String> {
        self.connected_transceiver_at_all()?;
        let all = &self.transceiver.status.portrait.modes;
        let mode = all.iter().find(|m| m.eq_ignore_ascii_case(name));
        let mode = mode.cloned().ok_or_else(|| {
            let names: Vec<&str> = all.iter().map(|m| m.as_str()).collect();
            format!(
                "The radio has no mode \"{name}\". Possible: {}",
                names.join(", ")
            )
        })?;
        if let Some((_, rig)) = &self.transceiver.rig {
            rig.set_mode_named(&mode);
        }
        self.note_order("mode", Some(&mode));
        Ok(())
    }

    /// Also a radio that tells no frequency can be connected.
    pub(super) fn connected_transceiver_at_all(&self) -> Result<(), String> {
        match self.is_on(SWITCH) && self.transceiver.status.connection == Connection::Connected {
            true => Ok(()),
            false => Err("The transceiver is not connected".into()),
        }
    }

    /// Sends a command as the manual of the radio has it. What it answers is shown a moment later.
    pub fn command_transceiver(&mut self, command: &str) -> Result<(), String> {
        self.connected_transceiver_at_all()?;
        if !self.transceiver.status.portrait.raw {
            return Err("This connection takes no commands".into());
        }
        let command = command.trim();
        if command.is_empty() {
            return Err("Type a command from the manual of your radio".into());
        }
        if let Some((_, rig)) = &self.transceiver.rig {
            self.transceiver.asked = Asked {
                command: command.into(),
                waits: Some(rig.raw(command)),
                answer: None,
            };
        }
        Ok(())
    }

    pub(super) fn follow_command(&mut self) {
        let asked = &mut self.transceiver.asked;
        let Some(waits) = &asked.waits else { return };
        asked.answer = match waits.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Some(Err("the connection is gone".into())),
        };
        asked.waits = None;
    }

    /// The named commands of the person.
    pub fn macros(&self) -> Vec<(String, String)> {
        serde_json::from_str(self.text(MACROS)).unwrap_or_default()
    }

    /// Keeps a command under a name. An empty command forgets the name.
    pub fn save_macro(&mut self, name: &str, command: &str) -> Result<(), String> {
        let (name, command) = (name.trim(), command.trim());
        if name.is_empty() {
            return Err("Give the macro a name".into());
        }
        let mut all = self.macros();
        let there = all.iter().position(|m| m.0.eq_ignore_ascii_case(name));
        match (there, command.is_empty()) {
            (Some(i), true) => _ = all.remove(i),
            (None, true) => return Err(format!("There is no macro \"{name}\"")),
            (Some(i), false) => all[i].1 = command.into(),
            (None, false) => all.push((name.into(), command.into())),
        }
        self.texts.insert(MACROS, json!(all).to_string());
        self.unsaved = true;
        Ok(())
    }

    pub fn run_macro(&mut self, name: &str) -> Result<(), String> {
        let all = self.macros();
        let found = all.iter().find(|m| m.0.eq_ignore_ascii_case(name.trim()));
        let (_, command) = found.ok_or(format!("There is no macro \"{name}\""))?;
        self.command_transceiver(command)
    }

    /// What Ctrl+K finds of the connected radio: a name and what it does.
    pub fn transceiver_functions(&self) -> Vec<(String, Run)> {
        let mut all: Vec<(String, Run)> = Vec::new();
        for (name, _) in self.macros() {
            let label = format!("Transceiver macro: {name}");
            let run = move |s: &mut Self| {
                let done = s.run_macro(&name);
                s.or_say(done);
            };
            all.push((label, Box::new(run)));
        }
        all.extend(
            self.rig_is_there()
                .then(|| self.face_functions())
                .into_iter()
                .flatten(),
        );
        if self.can_switch_on() {
            let run: Run = Box::new(Self::switch_radio_on);
            all.push(("Transceiver: Switch the radio on".into(), run));
        }
        all.extend(self.menu_functions());
        let portrait = &self.transceiver.status.portrait;
        for mode in &portrait.modes {
            let name = mode.clone();
            let run = move |s: &mut Self| {
                let done = s.set_transceiver_mode(&name);
                s.or_say(done);
            };
            all.push((format!("Transceiver mode: {mode}"), Box::new(run)));
        }
        let set = |name: String, value: Option<f64>| -> Run {
            Box::new(move |s| {
                let now = s.transceiver.status.values.get(&name).copied();
                let value = value.unwrap_or(1.0 - now.unwrap_or(0.0));
                let done = s.set_transceiver_control(&name, value);
                s.or_say(done);
            })
        };
        for control in portrait.controls.iter().filter(|c| c.settable) {
            let (name, label) = (control.name.clone(), &control.label);
            match &control.kind {
                Kind::Switch => all.push((format!("Transceiver: {label}"), set(name, None))),
                Kind::Action => all.push((format!("Transceiver: {label}"), set(name, Some(1.0)))),
                Kind::Choice(choices) => {
                    all.extend(choices.iter().enumerate().map(|(i, choice)| {
                        let label = format!("Transceiver {label}: {choice}");
                        (label, set(name.clone(), Some(i as f64)))
                    }))
                }
                _ => {}
            }
        }
        all
    }

    /// Transmitting: whether it is allowed, what is being sent, and the keys for it.
    pub fn sending_keys(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        use crate::search::Kind as Found;
        let keyed = self.transceiver.now.is_some() || self.transceiver.status.keyed;
        let allowed = self.is_on(send::ALLOWED);
        let key =
            |name: &'static str, help, on: bool, run: fn(&mut Self), cx: &mut Context<Self>| {
                let does = self.does(cx, format!("Transceiver: {name}"), help, Found::Do, run);
                button(name, name, on).on_click(does)
            };
        let allow = button(send::ALLOWED, send::ALLOWED, allowed).on_click(self.does(
            cx,
            send::ALLOWED,
            send::ALLOWED,
            Found::Switch(send::ALLOWED),
            |s| s.toggle(send::ALLOWED),
        ));
        vec![
            allow,
            key(
                "Transmit",
                "Transceiver transmit",
                keyed,
                |s| {
                    let sends = s.transceiver.status.keyed || s.transceiver.now.is_some();
                    let done = s.key_over(!sends);
                    s.or_say(done);
                },
                cx,
            ),
            key(
                "Speak here",
                "Transceiver speak",
                false,
                |s| {
                    let done = match s.transceiver.now.is_some() {
                        true => s.key_over(false),
                        false => s.speak_over(),
                    };
                    s.or_say(done);
                },
                cx,
            ),
            key("Stop", "Transceiver stop", false, Self::stop_over, cx),
        ]
    }

    pub fn over_words(&self) -> Option<String> {
        let now = self.over_state()?;
        let time = match now.total {
            Some(total) => format!("{:.0} of {total:.0} s", now.seconds),
            None if now.seconds > 0.0 => format!("{:.0} s", now.seconds),
            None => String::new(),
        };
        let what = match now.on_air {
            true => format!("On air: {}", now.what),
            false => format!("About to send: {}", now.what),
        };
        Some(format!("{what} {time}").trim().to_string())
    }

    /// Everything about it, for other programs.
    pub fn transceiver_details(&self) -> Value {
        let mut all = self.transceiver_state();
        let status = &self.transceiver.status;
        let portrait = &status.portrait;
        let mut controls = Map::new();
        for control in &portrait.controls {
            let value = status.values.get(&control.name).copied();
            let mut about = json!({"label": control.label, "settable": control.settable});
            if let Some(value) = value {
                about["value"] = json!(shown(&control.kind, value));
            }
            match &control.kind {
                Kind::Level {
                    low, high, unit, ..
                } => about["range"] = json!([low, high, unit]),
                Kind::Choice(choices) => about["choices"] = json!(choices),
                _ => {}
            }
            controls.insert(control.name.clone(), about);
        }
        let modes: Vec<&str> = portrait.modes.iter().map(|m| m.as_str()).collect();
        all["controls"] = controls.into();
        all["radio_modes"] = json!(modes);
        all["morse_keyer"] = json!(portrait.morse);
        all["macros"] = self
            .macros()
            .into_iter()
            .map(|(name, command)| json!({"name": name, "command": command}))
            .collect();
        all["menu_values"] = self.transceiver.menu.values();
        all["last_command"] = json!(self.transceiver.asked.words());
        all
    }

    /// Changes one control for another program.
    pub fn set_control_from_text(&mut self, name: &str, value: &str) -> Result<(), String> {
        let control = self.control(name)?;
        let value = meant(&control, value)?;
        self.set_transceiver_control(&control.name, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level() -> Kind {
        Kind::Level {
            low: 0.0,
            high: 100.0,
            step: 1.0,
            unit: "%".into(),
        }
    }

    #[test]
    fn buttons_go_from_end_to_end() {
        assert_eq!(further(&level(), 50.0, true), 55.0);
        assert_eq!(further(&level(), 98.0, true), 100.0);
        assert_eq!(further(&level(), 0.0, false), 0.0);
        let speed = Kind::Level {
            low: 4.0,
            high: 60.0,
            step: 1.0,
            unit: "wpm".into(),
        };
        assert_eq!(further(&speed, 19.0, true), 22.0);
        let agc = Kind::Choice(vec!["Off".into(), "Slow".into(), "Fast".into()]);
        assert_eq!(further(&agc, 2.0, true), 0.0);
        assert_eq!(further(&agc, 0.0, false), 2.0);
    }

    #[test]
    fn values_are_understood_and_shown() {
        let control = |kind| Control {
            name: "x".into(),
            label: "X".into(),
            kind,
            settable: true,
        };
        let agc = control(Kind::Choice(vec!["Off".into(), "Fast".into()]));
        assert_eq!(meant(&agc, "fast"), Ok(1.0));
        assert!(meant(&agc, "medium").unwrap_err().contains("Off, Fast"));
        assert_eq!(meant(&control(Kind::Switch), "on"), Ok(1.0));
        assert_eq!(meant(&control(Kind::Action), ""), Ok(1.0));
        assert_eq!(meant(&control(level()), "35"), Ok(35.0));
        assert!(meant(&control(level()), "loud").is_err());
        assert_eq!(shown(&level(), 35.0), "35 %");
        assert_eq!(shown(&agc.kind, 1.0), "Fast");
    }
}
