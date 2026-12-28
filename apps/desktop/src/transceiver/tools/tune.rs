// SPDX-License-Identifier: MPL-2.0

//! A carrier for tuning an amplifier or an antenna tuner. It is weak and short, and afterwards power and mode are as they
//! were, also after an error, a lost connection or a new start of the app: they are noted before anything is changed.

use std::time::{Duration, Instant};

use super::super::*;
use perfect_sdr_rig::{Kind, like};

pub const POWER: &str = "Tuning power";
pub const TIME: &str = "Tuning time";
pub const MODE: &str = "Tuning mode";
pub const WITH_DEVICE: &str = "Start the antenna tuner too";
/// Where power and mode are noted. Nobody types into it.
pub const BEFORE: &str = "Before tuning";

pub const POWERS: &[&str] = &["5 %", "10 %", "15 %", "20 %", "30 %", "50 %"];
pub const TIMES: &[&str] = &["5 s", "10 s", "20 s", "30 s", "60 s"];
pub const MODES: &[&str] = &["By itself", "FM", "AM", "RTTY", "CW"];

/// So long the radio may take to change its settings.
const PATIENCE: Duration = Duration::from_secs(4);
/// So often it is told again how it was before.
const ATTEMPTS: u32 = 5;

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    /// Power and mode are being set.
    Setting {
        since: Instant,
        tick: u64,
        power: Option<f64>,
        mode: String,
    },
    /// The carrier is on. The tuner beside the radio has said that it works.
    Sending { since: Instant, tuner: bool },
    /// Power and mode are being put back.
    Restoring { since: Instant, attempt: u32 },
}

#[derive(Default)]
pub struct Tune {
    phase: Phase,
    /// The last SWR while it was sending.
    pub swr: Option<f64>,
}

/// The number at the start of an entry such as `10 s`.
pub(super) fn number(entry: &str) -> f64 {
    let first = entry.split(' ').next();
    first.and_then(|n| n.parse().ok()).unwrap_or(0.0)
}

/// The mode of the radio that gives a carrier.
fn carrier(wanted: &str, modes: &[String]) -> Option<String> {
    let find = |kind: &str| {
        let mut all: Vec<&String> = modes
            .iter()
            .filter(|m| match kind {
                "RTTY" => ["RTTY", "FSK"]
                    .iter()
                    .any(|r| m.to_uppercase().starts_with(r)),
                "AM" => like(m) == Some(rig::Mode::Am),
                "CW" => like(m) == Some(rig::Mode::Cw),
                _ => like(m) == Some(rig::Mode::Fm),
            })
            .collect();
        // The plain one of several.
        all.sort_by_key(|m| m.len());
        all.first().map(|m| m.to_string())
    };
    match wanted {
        "By itself" => ["FM", "AM", "RTTY", "CW"].into_iter().find_map(find),
        wanted => find(wanted),
    }
}

impl Station {
    /// Whether the carrier is on, or about to be.
    pub fn tunes_up(&self) -> bool {
        matches!(
            self.tools.tune.phase,
            Phase::Setting { .. } | Phase::Sending { .. }
        )
    }

    pub fn start_tuning_up(&mut self) -> Result<(), String> {
        self.can_send_over()?;
        if self.tunes_up() {
            return Err("The carrier is on already".into());
        }
        self.transceiver_may_send()?;
        if self.roams() {
            return Err("The radio is being moved by another tool".into());
        }
        if !self.text(BEFORE).is_empty() {
            return Err("The radio is still being set as it was. Try again in a moment".into());
        }
        let status = &self.transceiver.status;
        let mode = carrier(self.option(MODE), &status.portrait.modes);
        let mode = mode.ok_or("The radio does not have this mode")?;
        let share = number(self.option(POWER)) / 100.0;
        let power = status.portrait.controls.iter().find(|c| c.name == "power");
        let power = power.filter(|c| c.settable).and_then(|c| match c.kind {
            Kind::Level {
                low, high, step, ..
            } => {
                let step = if step > 0.0 { step } else { 1.0 };
                Some((high * share / step).round() * step).map(|p| p.clamp(low, high))
            }
            _ => None,
        });
        let now = status.values.get("power").copied();
        if power.is_some() && now.is_none() {
            return Err("The power of the radio is not known yet. Try again in a moment".into());
        }
        let was = status.mode.as_ref().map(|m| m.name.clone());
        let before = json!({
            "radio": status.name,
            "power": power.and(now),
            "mode": was.as_ref().filter(|m| **m != mode),
        });
        self.texts.insert(BEFORE, before.to_string());
        self.unsaved = true;
        self.transceiver.said = None;
        if let Some((_, rig)) = &self.transceiver.rig {
            // First weaker, then in a mode that sends by itself.
            if let Some(power) = power {
                let done = rig.set("power", power);
                if let Err(e) = done {
                    self.texts.insert(BEFORE, String::new());
                    return Err(e);
                }
            }
            if was.as_ref() != Some(&mode) {
                rig.set_mode_named(&mode);
            }
        }
        self.tools.tune.swr = None;
        self.tools.tune.phase = Phase::Setting {
            since: Instant::now(),
            tick: self.ticks,
            power,
            mode,
        };
        Ok(())
    }

    pub fn stop_tuning_up(&mut self) {
        if matches!(self.tools.tune.phase, Phase::Sending { .. }) {
            self.stop_over();
        }
        if self.tunes_up() {
            self.tools.tune.phase = Phase::Idle;
        }
    }

    pub fn toggle_tuning_up(&mut self) {
        match self.tunes_up() {
            true => self.stop_tuning_up(),
            false => {
                let done = self.start_tuning_up();
                self.or_say(done);
            }
        }
    }

    pub(super) fn follow_tuning_up(&mut self) {
        let connected = self.transceiver.status.connection == Connection::Connected;
        match std::mem::take(&mut self.tools.tune.phase) {
            Phase::Idle if self.text(BEFORE).is_empty() => {}
            Phase::Idle if !connected || self.transceiver.status.sending || self.is_over() => {}
            Phase::Idle => self.put_power_back(0),
            Phase::Setting {
                since,
                tick,
                power,
                mode,
            } => {
                let status = &self.transceiver.status;
                let has = |name: &str| status.values.get(name).copied();
                let is_weak = power.is_none_or(|p| has("power").is_some_and(|now| now <= p + 2.0));
                let is_set = status.mode.as_ref().is_some_and(|m| m.name == mode) && is_weak;
                if !connected {
                    self.say("The transceiver is gone, so tuning has ended");
                } else if !self.is_on(send::ALLOWED) {
                    self.say("Transmitting was switched off");
                } else if let Some(said) = self.transceiver.said.clone() {
                    // It must not send with more power than was chosen.
                    self.say(said);
                } else if self.ticks > tick + 2 && status.settled && is_set {
                    match self.key_over(true) {
                        Ok(()) => {
                            if self.is_on(WITH_DEVICE) {
                                let done = self.act_beside(0, "tune", None);
                                self.or_say(done);
                            }
                            self.tools.tune.phase = Phase::Sending {
                                since: Instant::now(),
                                tuner: false,
                            };
                        }
                        Err(e) => self.say(e),
                    }
                } else if since.elapsed() > PATIENCE {
                    self.say("The radio did not take the power or the mode for tuning");
                } else {
                    self.tools.tune.phase = Phase::Setting {
                        since,
                        tick,
                        power,
                        mode,
                    };
                }
            }
            Phase::Sending { since, tuner } => {
                if let Some(swr) = self.transceiver.status.values.get("swr") {
                    self.tools.tune.swr = Some(*swr);
                }
                let works = self.is_on(WITH_DEVICE) && self.device_says(0, "tuning", "1");
                let longest = number(self.option(TIME)).clamp(1.0, 60.0);
                if !self.is_over() {
                    // It has ended for a reason that was said already.
                } else if since.elapsed().as_secs_f64() >= longest || tuner && !works {
                    self.stop_over();
                } else {
                    let tuner = tuner || works;
                    self.tools.tune.phase = Phase::Sending { since, tuner };
                }
            }
            Phase::Restoring { since, attempt } => {
                let status = &self.transceiver.status;
                if !connected {
                    // Once more when it is there again.
                } else if since.elapsed() < Duration::from_millis(700) || !status.settled {
                    self.tools.tune.phase = Phase::Restoring { since, attempt };
                } else if self.is_as_before() {
                    self.forget_before();
                } else if attempt >= ATTEMPTS {
                    self.forget_before();
                    self.say(
                        "The radio did not take back its power or mode. Look at it before you transmit",
                    );
                } else {
                    self.put_power_back(attempt);
                }
            }
        }
    }

    fn before_tuning(&self) -> Value {
        serde_json::from_str(self.text(BEFORE)).unwrap_or_default()
    }

    fn forget_before(&mut self) {
        self.texts.insert(BEFORE, String::new());
        self.unsaved = true;
    }

    fn is_as_before(&self) -> bool {
        let before = self.before_tuning();
        let status = &self.transceiver.status;
        let power = before["power"].as_f64();
        let mode = before["mode"].as_str();
        let now = status.values.get("power");
        power.is_none_or(|p| now.is_some_and(|now| (now - p).abs() <= 2.0))
            && mode.is_none_or(|m| status.mode.as_ref().is_some_and(|now| now.name == m))
    }

    fn put_power_back(&mut self, attempt: u32) {
        let before = self.before_tuning();
        if before["radio"].as_str() != self.transceiver.status.name.as_deref() {
            // Another radio has its own settings.
            return;
        }
        let Some((_, rig)) = &self.transceiver.rig else {
            return;
        };
        if let Some(mode) = before["mode"].as_str() {
            rig.set_mode_named(mode);
        }
        let done = match before["power"].as_f64() {
            Some(power) => rig.set("power", power),
            None => Ok(()),
        };
        self.or_say(done);
        self.tools.tune.phase = Phase::Restoring {
            since: Instant::now(),
            attempt: attempt + 1,
        };
    }

    pub fn tuning_words(&self) -> String {
        let status = &self.transceiver.status;
        match &self.tools.tune.phase {
            Phase::Setting { .. } => "Sets power and mode".into(),
            Phase::Sending { since, .. } => {
                let left = number(self.option(TIME)) - since.elapsed().as_secs_f64();
                format!("The carrier is on, {:.0} s left", left.max(0.0))
            }
            _ if !self.text(BEFORE).is_empty() => {
                "Power and mode are put back as soon as the radio is there".into()
            }
            _ if status.connection != Connection::Connected => {
                "Connect the transceiver first".into()
            }
            _ if !status.portrait.keys => "This radio cannot transmit".into(),
            _ if !self.is_on(send::ALLOWED) => "Switch on Allow transmitting first".into(),
            _ if !status
                .portrait
                .controls
                .iter()
                .any(|c| c.name == "power" && c.settable) =>
            {
                "The app cannot set the power of this radio. Turn it down at the radio first".into()
            }
            _ => match self.tools.tune.swr {
                Some(swr) => format!("The last SWR was {swr:.1}"),
                None => "Ready".into(),
            },
        }
    }

    pub(super) fn tune_state(&self) -> Value {
        json!({
            "on": self.tunes_up(),
            "status": self.tuning_words(),
            "swr": self.tools.tune.swr,
            "puts_back": !self.text(BEFORE).is_empty(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_mode_with_a_carrier() {
        let modes = |all: &[&str]| all.iter().map(|m| m.to_string()).collect::<Vec<_>>();
        let all = modes(&["LSB", "USB", "AM", "CW", "RTTY", "FM-D", "FM", "CW-R"]);
        for (wanted, mode) in [
            ("By itself", Some("FM")),
            ("AM", Some("AM")),
            ("RTTY", Some("RTTY")),
            ("CW", Some("CW")),
        ] {
            assert_eq!(carrier(wanted, &all).as_deref(), mode, "{wanted}");
        }
        assert_eq!(
            carrier("By itself", &modes(&["USB", "CW"])).as_deref(),
            Some("CW")
        );
        assert_eq!(carrier("FM", &modes(&["USB", "CW"])), None);
        assert_eq!(number("10 s"), 10.0);
    }
}
