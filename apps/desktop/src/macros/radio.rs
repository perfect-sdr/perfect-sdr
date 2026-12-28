// SPDX-License-Identifier: MPL-2.0

//! Commands for the transceiver and the receiver in a macro: a block between `{{radio` and `}}` with one command in a
//! line. A line that begins with `#` is a remark.

use perfect_sdr_rig::{Connection, Control, Kind};

use super::WORDS;
use crate::choice::At;
use crate::station::*;

/// One line, understood.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// A button or a switch of the transceiver.
    Press(String),
    /// A control and its value, as a person writes it.
    Set(String, String),
    /// The name that the radio has for a mode, such as USB-D.
    Mode(String),
    /// Width of the filter in Hz.
    Filter(f64),
    /// Moves the dial so that the decoded signal lies so many Hz beside it.
    CenterOn(f64),
    CenterOff,
    /// Something from the manual of the radio.
    Command(String),
    /// One of the transceiver macros.
    Named(String),
}

/// What people have at the end of a line to explain it.
fn without_remark(line: &str) -> &str {
    let line = line.split(" //").next().unwrap_or(line);
    line.trim()
}

/// Ham Radio Deluxe writes `~` for a space in the name of a control.
fn plain(name: &str) -> String {
    name.trim().trim_matches('"').replace('~', " ")
}

/// Reads a line. `None` for one that says nothing.
pub fn read(line: &str) -> Result<Option<Order>, String> {
    let line = without_remark(line);
    if line.is_empty() || line.starts_with('#') {
        return Ok(None);
    }
    let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    let wrong = |example: &str| {
        Err(format!(
            "\"{line}\" is not complete, write it like {example}"
        ))
    };
    let hz = |low: f64, high: f64| {
        let number = rest.trim_end_matches("Hz").trim().parse::<f64>().ok();
        number.filter(|n| (low..=high).contains(n))
    };
    Ok(Some(match word.to_lowercase().as_str() {
        "press" if rest.is_empty() => return wrong("press Tuner"),
        "press" => Order::Press(plain(rest)),
        "mode" if rest.is_empty() => return wrong("mode USB-D"),
        "mode" => Order::Mode(rest.into()),
        "filter" => match hz(10.0, 20_000.0) {
            Some(hz) => Order::Filter(hz),
            None => return wrong("filter 500"),
        },
        "center-on" | "centre-on" => match hz(300.0, 2_700.0) {
            Some(hz) => Order::CenterOn(hz),
            None => return wrong("center-on 1500"),
        },
        "center-off" | "centre-off" => Order::CenterOff,
        "command" if rest.is_empty() => return wrong("command FA00014070000;"),
        "command" => Order::Command(rest.into()),
        "macro" if rest.is_empty() => return wrong("macro Name of the macro"),
        "macro" => Order::Named(plain(rest)),
        "set" => {
            let words: Vec<&str> = rest.split_whitespace().collect();
            let first = words.first().map(|w| w.to_lowercase()).unwrap_or_default();
            match (first.as_str(), &words[..]) {
                // Slider, radio, name and place.
                ("slider-pos", [_, _, name @ .., value]) if !name.is_empty() => {
                    Order::Set(plain(&name.join(" ")), value.to_string())
                }
                // Name, choice and its number, which is another one in every program.
                ("dropdown", [_, name, value]) | ("dropdown", [_, name, value, _]) => {
                    Order::Set(plain(name), plain(value))
                }
                ("button-select", [_, name @ .., "1"]) if !name.is_empty() => {
                    Order::Set(plain(&name.join(" ")), "on".into())
                }
                ("button-select", [_, name @ .., "0"]) if !name.is_empty() => {
                    Order::Set(plain(&name.join(" ")), "off".into())
                }
                ("slider-pos" | "dropdown" | "button-select", _) => {
                    return wrong("set AF gain = 30");
                }
                _ => match rest.split_once('=') {
                    Some((name, value)) if !name.trim().is_empty() && !value.trim().is_empty() => {
                        Order::Set(plain(name), plain(value))
                    }
                    Some(_) => return wrong("set AF gain = 30"),
                    None => match rest.rsplit_once(char::is_whitespace) {
                        Some((name, value)) => Order::Set(plain(name), plain(value)),
                        None => return wrong("set AF gain = 30"),
                    },
                },
            }
        }
        _ => {
            return Err(format!(
                "\"{word}\" is no command. Possible: press, set, mode, filter, center-on, center-off, command and macro"
            ));
        }
    }))
}

/// The value of a control that is nearest to a width in Hz.
fn width_for(control: &Control, hz: f64) -> Option<f64> {
    let is_khz = |text: &str| text.to_lowercase().contains("khz");
    match &control.kind {
        Kind::Level {
            low, high, unit, ..
        } => {
            let value = match () {
                () if is_khz(unit) => hz / 1e3,
                () if unit.to_lowercase().contains("hz") => hz,
                () => return None,
            };
            Some(value.clamp(*low, *high))
        }
        Kind::Choice(all) => {
            let widths = all.iter().enumerate().filter_map(|(i, name)| {
                let digits: String = name
                    .chars()
                    .skip_while(|c| !c.is_ascii_digit())
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                let number = digits.parse::<f64>().ok()?;
                let number = if is_khz(name) { number * 1e3 } else { number };
                // Below that it is the number of a filter, not its width.
                (number >= 50.0).then_some((i, (number - hz).abs()))
            });
            let near = widths.min_by(|a, b| a.1.total_cmp(&b.1))?;
            Some(near.0 as f64)
        }
        _ => None,
    }
}

impl Station {
    /// Does what the lines of a block say, one after the other.
    pub fn run_radio_lines(&mut self, lines: &[String]) -> Result<(), String> {
        // All of them have to make sense before the first one is done.
        let orders: Result<Vec<_>, _> = lines.iter().map(|l| read(l)).collect();
        for order in orders?.into_iter().flatten() {
            self.run_order(order)?;
        }
        Ok(())
    }

    fn run_order(&mut self, order: Order) -> Result<(), String> {
        match order {
            Order::Press(name) => {
                let known = self.named_control(&name)?;
                let now = self.transceiver.status.values.get(&known.name).copied();
                let to = match known.kind {
                    Kind::Switch => 1.0 - now.unwrap_or(0.0),
                    Kind::Action => 1.0,
                    // As on the radio, each press goes to the next one.
                    Kind::Choice(ref all) => {
                        let next = now.unwrap_or(0.0) as usize + 1;
                        (next % all.len().max(1)) as f64
                    }
                    _ => return Err(format!("{} is no button, set it to a value", known.label)),
                };
                self.set_transceiver_control(&known.name, to)
            }
            Order::Set(name, value) => {
                let known = self.named_control(&name)?;
                self.set_control_from_text(&known.name, &value)
            }
            Order::Mode(name) => {
                let own = Mode::ALL
                    .into_iter()
                    .find(|m| m.label().eq_ignore_ascii_case(&name));
                let has_radio = self.transceiver.status.connection == Connection::Connected
                    && self.has_transceiver();
                if let Some(mode) = own {
                    self.at(At::On(self.digital_place()), |s| s.set_mode(mode));
                }
                match has_radio {
                    true => self.set_transceiver_mode(&name),
                    false if own.is_some() => Ok(()),
                    false => Err("The transceiver is not connected".into()),
                }
            }
            Order::Filter(hz) => self.set_filter(hz),
            Order::CenterOn(hz) => self.center_on(hz),
            Order::CenterOff => self.center_back(),
            Order::Command(command) => self.command_transceiver(&command),
            Order::Named(name) => self.run_macro(&name),
        }
    }

    /// A control of the connected transceiver by its name or label, spaces and capitals aside.
    fn named_control(&self, name: &str) -> Result<Control, String> {
        let bare = |text: &str| -> String {
            let letters = text.chars().filter(|c| c.is_alphanumeric());
            letters.flat_map(char::to_lowercase).collect()
        };
        let status = &self.transceiver.status;
        if status.connection != Connection::Connected {
            return Err("The transceiver is not connected".into());
        }
        let all = status.portrait.controls.iter().filter(|c| c.settable);
        let wanted = bare(name);
        let found = all
            .clone()
            .find(|c| bare(&c.name) == wanted || bare(&c.label) == wanted);
        found.cloned().ok_or_else(|| {
            let names: Vec<&str> = all.map(|c| c.label.as_str()).collect();
            format!(
                "The transceiver has no \"{name}\". Possible: {}",
                names.join(", ")
            )
        })
    }

    /// Makes the filter of the receiver as wide as this, and that of the transceiver if it has one that can be set.
    pub fn set_filter(&mut self, hz: f64) -> Result<(), String> {
        let index = self.selected_on(self.digital_place());
        let has_receiver = index < self.receivers.len();
        if let Some(rx) = self.receivers.get_mut(index) {
            rx.width = (hz / 1e3).clamp(0.2, rx.mode.widest());
            self.sync();
        }
        let status = &self.transceiver.status;
        if status.connection != Connection::Connected || !self.has_transceiver() {
            return match has_receiver {
                true => Ok(()),
                false => Err("There is no receiver".into()),
            };
        }
        let named = |c: &&Control| {
            let label = c.label.to_lowercase();
            c.settable && ["width", "filter"].iter().any(|w| label.contains(w))
        };
        let mut all = status.portrait.controls.iter().filter(named);
        let found = all.find_map(|c| Some((c.name.clone(), width_for(c, hz)?)));
        match found {
            Some((name, value)) => self.set_transceiver_control(&name, value),
            None => Ok(()),
        }
    }

    /// Moves the dial so that the signal that is read lies so many Hz beside it, in the middle of a narrow filter.
    pub fn center_on(&mut self, hz: f64) -> Result<(), String> {
        self.at(At::On(self.digital_place()), |s| {
            let rx = s.receiver().ok_or("Connect a radio first")?;
            let (device, dial, id) = (rx.device, rx.frequency, rx.id);
            if !s.picks_digital(device) {
                return Err(
                    "A signal can be centered while a digital mode is read in USB or LSB".into(),
                );
            }
            let offset = s.digital_offset(s.receiver().ok_or("There is no receiver")?);
            let to = dial + offset - hz * offset.signum();
            // Pressed twice it is still the first place that comes back.
            if s.macros.centered.is_none_or(|c| c.0 != id) {
                s.macros.centered = Some((id, dial));
            }
            s.tune(to);
            s.pick_digital(device, dial + offset);
            Ok(())
        })
    }

    /// Goes back to where the dial was, and the signal with it.
    pub fn center_back(&mut self) -> Result<(), String> {
        let Some((id, before)) = self.macros.centered.take() else {
            return Ok(());
        };
        self.at(At::On(self.digital_place()), |s| {
            let Some(rx) = s.receiver().filter(|rx| rx.id == id) else {
                return Ok(());
            };
            let (device, signal) = (rx.device, rx.frequency + s.digital_offset(rx));
            // Somebody went to another band meanwhile.
            if (rx.frequency - before).abs() > 10e3 {
                return Ok(());
            }
            s.tune(before);
            s.pick_digital(device, signal);
            Ok(())
        })
    }

    // Recording

    /// Writes down what is changed at the transceiver from now on, for the macro that is being written.
    pub fn record_radio(&mut self) {
        self.macros.recorded = Some(Vec::new());
        self.dialog = None;
        self.open_transceiver();
    }

    pub fn is_recording_radio(&self) -> bool {
        self.macros.recorded.is_some()
    }

    /// Puts what was written down into the macro.
    pub fn stop_recording_radio(&mut self) {
        let lines = self.macros.recorded.take().unwrap_or_default();
        self.open_macros();
        if lines.is_empty() {
            return self.say("Nothing was changed at the transceiver");
        }
        self.insert_into_macro(&format!("{{{{radio\n{}\n}}}}\n", lines.join("\n")));
        self.edit(WORDS);
    }

    /// The value of a control in words, as [`read`] understands them. Nothing for one that is only pressed.
    fn control_words(control: &Control, value: f64) -> Option<String> {
        match &control.kind {
            Kind::Action => None,
            Kind::Switch => Some(if value > 0.5 { "on" } else { "off" }.into()),
            Kind::Choice(all) => all.get(value as usize).cloned(),
            _ => Some(format!("{}", (value * 100.0).round() / 100.0)),
        }
    }

    /// A control of the transceiver was set.
    pub fn note_control(&mut self, name: &str, value: f64) {
        if self.macros.recorded.is_none() {
            return;
        }
        let all = &self.transceiver.status.portrait.controls;
        if let Some(control) = all.iter().find(|c| c.name == name).cloned() {
            let words = Self::control_words(&control, value);
            self.note_order(&control.label, words.as_deref());
        }
    }

    /// The commands that bring the transceiver to where it is now, one for each thing that can be set.
    pub fn transceiver_orders(&self) -> Vec<String> {
        let status = &self.transceiver.status;
        if status.connection != Connection::Connected {
            return Vec::new();
        }
        let mode = status.mode.iter().map(|m| format!("mode {}", m.name));
        let all = status.portrait.controls.iter().filter(|c| c.settable);
        let all = all.filter_map(|c| {
            let value = status.values.get(&c.name).copied();
            Some(match (&c.kind, value) {
                (Kind::Action, _) => format!("press {}", c.label),
                (_, value) => format!("set {} = {}", c.label, Self::control_words(c, value?)?),
            })
        });
        mode.chain(all).collect()
    }

    /// Something was changed at the transceiver.
    pub fn note_order(&mut self, name: &str, value: Option<&str>) {
        let Some(all) = &mut self.macros.recorded else {
            return;
        };
        let line = match (name, value) {
            ("mode", Some(value)) => format!("mode {value}"),
            (name, Some(value)) => {
                // Only the last place of a slider counts.
                let before = format!("set {name} = ");
                all.retain(|l| !l.starts_with(&before));
                format!("{before}{value}")
            }
            (name, None) => format!("press {name}"),
        };
        all.push(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_understood() {
        let set = |name: &str, value: &str| Order::Set(name.into(), value.into());
        for (line, order) in [
            ("press TUNE", Order::Press("TUNE".into())),
            ("Press Noise~blanker", Order::Press("Noise blanker".into())),
            ("set AF gain = 30", set("AF gain", "30")),
            ("set AF gain 30", set("AF gain", "30")),
            ("set AGC = Very slow", set("AGC", "Very slow")),
            (
                "Set slider-pos TS-2000 DSP~low~cut 11   // DSP low cut = 11",
                set("DSP low cut", "11"),
            ),
            ("Set dropdown AGC Slow 2", set("AGC", "Slow")),
            ("Set button-select NB 1", set("NB", "on")),
            ("Set button-select NB 0", set("NB", "off")),
            ("mode USB-D", Order::Mode("USB-D".into())),
            ("filter 500 Hz", Order::Filter(500.0)),
            ("Center-on 1250", Order::CenterOn(1250.0)),
            ("center-off", Order::CenterOff),
            (
                "command FA00014070000;",
                Order::Command("FA00014070000;".into()),
            ),
            ("macro Tune up", Order::Named("Tune up".into())),
        ] {
            assert_eq!(read(line), Ok(Some(order)), "{line}");
        }
        for nothing in ["", "  ", "# a remark", " // only this"] {
            assert_eq!(read(nothing), Ok(None), "{nothing}");
        }
        for wrong in [
            "press",
            "set",
            "set AF",
            "set = 3",
            "set slider-pos X",
            "filter wide",
            "center-on 9000",
            "jump 3",
            "mode",
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn finds_the_nearest_filter() {
        let control = |kind| Control {
            name: "width".into(),
            label: "Width".into(),
            kind,
            settable: true,
        };
        let names = |all: &[&str]| Kind::Choice(all.iter().map(|n| n.to_string()).collect());
        let level = |unit: &str| Kind::Level {
            low: 0.1,
            high: 3_000.0,
            step: 0.1,
            unit: unit.into(),
        };
        for (kind, value) in [
            (names(&["250 Hz", "500 Hz", "2.4 kHz"]), Some(1.0)),
            (names(&["2.4 kHz", "3.0 kHz"]), Some(0.0)),
            (names(&["FIL1", "FIL2"]), None),
            (level("Hz"), Some(600.0)),
            (level("kHz"), Some(0.6)),
            (level("%"), None),
            (Kind::Switch, None),
        ] {
            assert_eq!(width_for(&control(kind), 600.0), value);
        }
    }
}
