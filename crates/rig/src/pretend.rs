// SPDX-License-Identifier: MPL-2.0

//! A made-up radio inside the program, for trying everything without one. It has the controls and modes of the file it
//! is made from, keeps what it is told, and hears a signal that comes and goes. Nothing here transmits.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::definition::{Definition, Kind, When, like};
use crate::link::{Link, Portrait};
use crate::notation::{makes_it_send, typed};
use crate::scope::Sweep;
use crate::{Error, RadioMode, Result, trace};

/// Time between two lines of its spectrum.
const LINE: Duration = Duration::from_millis(100);
/// Width of its spectrum in Hz.
const WIDTH: f64 = 100_000.0;
const POINTS: usize = 475;

pub struct Pretend {
    radio: Arc<Definition>,
    since: Instant,
    frequency: f64,
    mode: String,
    values: HashMap<String, f64>,
    keyed: bool,
    morse_until: Instant,
    spectrum: Option<Instant>,
    second: Option<Sweep>,
    menu: HashMap<u32, String>,
}

impl Pretend {
    pub fn new(radio: Arc<Definition>) -> Self {
        let mode = radio.mode("USB").or(radio.modes.first());
        let mode = mode.map(|m| m.0.clone()).unwrap_or_default();
        let mut values = HashMap::new();
        for control in radio.controls() {
            let value = match &control.kind {
                Kind::Frequency => 14_250_000.0,
                // Half open, but offsets in the middle and nothing louder than needed.
                Kind::Level {
                    low, high, step, ..
                } => low + ((high - low) / 2.0 / step).round() * step,
                Kind::Meter { low, .. } => *low,
                Kind::Switch | Kind::Choice(_) | Kind::Action => 0.0,
            };
            values.insert(control.name, value);
        }
        for control in radio.controls() {
            let usual = match (control.name.as_str(), &control.kind) {
                ("squelch", _) => 0.0,
                ("busy", _) => 1.0,
                ("low_cut", _) => 100.0,
                ("high_cut", _) => 2_800.0,
                ("width", _) => 2_400.0,
                ("repeater_offset", _) => 600_000.0,
                ("memory", _) => 1.0,
                ("tone_hz", Kind::Choice(all)) => {
                    let usual = all.iter().position(|t| t.starts_with("88.5"));
                    usual.unwrap_or(0) as f64
                }
                _ => continue,
            };
            let usual = match control.kind {
                Kind::Level { low, high, .. } => usual.clamp(low, high),
                _ => usual,
            };
            values.insert(control.name, usual);
        }
        let now = Instant::now();
        Self {
            radio,
            since: now,
            frequency: 14_200_000.0,
            mode,
            values,
            keyed: false,
            morse_until: now,
            spectrum: None,
            second: None,
            menu: HashMap::new(),
        }
    }

    fn has_second_spectrum(&self) -> bool {
        self.radio.scope.as_ref().is_some_and(|s| s.sub)
    }

    /// What the spectrum shows around this frequency.
    fn around(&self, center: f64) -> Sweep {
        let from = center - WIDTH / 2.0;
        let step = WIDTH / (POINTS - 1) as f64;
        // Signals stay where they are when the radio is tuned.
        let levels = (0..POINTS).map(|i| {
            let hz = from + i as f64 * step;
            let near = hz.rem_euclid(9_000.0) - 4_500.0;
            let strength = 25.0 + (hz / 9_000.0).floor().rem_euclid(5.0) * 6.0;
            let signal = strength * (-(near / 900.0).powi(2)).exp() * (0.6 + 0.4 * self.swing());
            let noise = (hz * 0.013 + self.since.elapsed().as_secs_f64() * 90.0).sin() * 2.0;
            (-70.0 + signal + noise) as f32
        });
        Sweep {
            from,
            to: from + WIDTH,
            levels: levels.collect(),
        }
    }

    fn is_sending(&self) -> bool {
        self.keyed || Instant::now() < self.morse_until
    }

    /// Goes up and down between 0 and 1, slowly and with some restlessness.
    fn swing(&self) -> f64 {
        let t = self.since.elapsed().as_secs_f64();
        let wave = (t * 0.9).sin() * 0.6 + (t * 3.7).sin() * 0.3 + (t * 11.0).sin() * 0.1;
        (wave + 1.0) / 2.0
    }

    fn meter(&self, name: &str, low: f64, high: f64) -> Option<f64> {
        let part = |from: f64, to: f64| from + (to - from) * self.swing();
        let sends = self.is_sending();
        let power = self.values.get("power").copied().unwrap_or(50.0);
        let value = match name {
            "s" if sends => return None,
            "s" => part(-36.0, 12.0),
            "volts" => 13.8,
            "amps" if !sends => 1.2,
            _ if !sends => return None,
            "power_out" => power * part(0.6, 1.0),
            "swr" => 1.3,
            "alc" => part(20.0, 60.0),
            "comp" => part(2.0, 8.0),
            "amps" => part(8.0, 18.0),
            _ => low,
        };
        Some(value.clamp(low, high))
    }
}

impl Link for Pretend {
    fn portrait(&self) -> Portrait {
        Portrait {
            has_two_keys: false,
            name: Some(format!("{} (made up)", self.radio.name)),
            controls: self.radio.controls(),
            modes: self.radio.modes.iter().map(|m| m.0.clone()).collect(),
            keys: !self.radio.receiver,
            morse: self.radio.morse.is_some(),
            spectrum: self.radio.scope.is_some(),
            raw: true,
            hold: false,
            sub_spectrum: self.has_second_spectrum(),
            menu: self.radio.menu.is_some(),
            menu_items: self.radio.menu_items(),
            step: self.radio.step,
        }
    }

    fn frequency(&mut self) -> Result<Option<f64>> {
        Ok(Some(self.frequency))
    }

    fn mode(&mut self) -> Result<Option<RadioMode>> {
        Ok(Some(RadioMode {
            like: like(&self.mode),
            name: self.mode.clone(),
        }))
    }

    fn sending(&mut self) -> Result<Option<bool>> {
        Ok(Some(self.is_sending()))
    }

    fn when(&self, name: &str) -> When {
        self.radio.item(name).map_or(When::Always, |i| i.when)
    }

    fn value(&mut self, name: &str) -> Result<Option<f64>> {
        let item = self.radio.item(name).ok_or(Error::Rejected)?;
        match item.control.kind {
            Kind::Meter { low, high, .. } => {
                self.meter(name, low, high).map(Some).ok_or(Error::Rejected)
            }
            _ => Ok(self.values.get(name).copied()),
        }
    }

    fn set_frequency(&mut self, hz: f64) -> Result<()> {
        trace::sent(format!("frequency {hz}"));
        self.frequency = hz;
        Ok(())
    }

    fn set_mode(&mut self, name: &str) -> Result<()> {
        trace::sent(format!("mode {name}"));
        self.mode = self.radio.mode(name).ok_or(Error::Rejected)?.0.clone();
        Ok(())
    }

    fn set(&mut self, name: &str, value: f64) -> Result<()> {
        trace::sent(format!("{name} {value}"));
        let second = self.values.get("b").copied();
        match (name, second) {
            ("swap", Some(b)) => {
                self.values.insert("b".into(), self.frequency);
                self.frequency = b;
            }
            ("equal", Some(_)) => _ = self.values.insert("b".into(), self.frequency),
            ("memory_up" | "memory_down", _) => {
                let by = if name == "memory_up" { 1.0 } else { -1.0 };
                if let Some(memory) = self.values.get_mut("memory") {
                    *memory = (*memory + by).max(1.0);
                }
            }
            ("rit_clear", _) => _ = self.values.insert("rit_offset".into(), 0.0),
            _ => _ = self.values.insert(name.into(), value),
        }
        Ok(())
    }

    fn sends(&self, name: &str) -> bool {
        self.radio.item(name).is_some_and(|i| i.sends)
    }

    fn key(&mut self, on: bool, _sound: bool) -> Result<()> {
        if on && self.radio.receiver {
            return Err(Error::Rejected);
        }
        self.keyed = on;
        Ok(())
    }

    fn morse(&mut self, text: &str) -> Result<usize> {
        let morse = self.radio.morse.as_ref().ok_or(Error::Rejected)?;
        let size = text
            .char_indices()
            .nth(morse.size)
            .map_or(text.len(), |c| c.0);
        let speed = self.values.get("speed").copied().unwrap_or(20.0);
        self.morse_until = Instant::now() + crate::morse_time(&text[..size], speed);
        Ok(size)
    }

    fn stop_morse(&mut self) -> Result<()> {
        self.morse_until = Instant::now();
        Ok(())
    }

    /// Gives back what it was told, so that one sees what would go to a real radio. Refuses what is no command for it.
    fn raw(&mut self, text: &str) -> Result<String> {
        let commands = typed(&self.radio, text).ok_or(Error::Rejected)?;
        for command in commands {
            trace::sent(&command);
            trace::heard(&command);
        }
        Ok(text.to_string())
    }

    fn raw_sends(&self, text: &str) -> bool {
        makes_it_send(&self.radio, text)
    }

    fn menu(&mut self, number: u32) -> Result<String> {
        Ok(self.menu.get(&number).cloned().unwrap_or("0".into()))
    }

    fn set_menu(&mut self, number: u32, value: &str) -> Result<()> {
        self.menu.insert(number, value.into());
        Ok(())
    }

    fn spectrum(&mut self, on: bool) -> Result<()> {
        if self.radio.scope.is_none() {
            return Err(Error::Rejected);
        }
        self.spectrum = on.then(Instant::now);
        Ok(())
    }

    fn sweep(&mut self) -> Option<Sweep> {
        let last = self.spectrum.filter(|l| l.elapsed() >= LINE)?;
        self.spectrum = Some(last.max(Instant::now() - LINE) + LINE);
        if self.has_second_spectrum() {
            let second = self.values.get("sub").or(self.values.get("b"));
            self.second = second.map(|center| self.around(*center));
        }
        Some(self.around(self.frequency))
    }

    fn sub_sweep(&mut self) -> Option<Sweep> {
        self.second.take()
    }
}
