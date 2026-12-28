// SPDX-License-Identifier: MPL-2.0

//! Moving the radio through many frequencies for a tool, and back to where it was at the end. It never transmits.

use std::time::{Duration, Instant};

use super::super::*;
use super::{scan, sweep};

/// So long the radio may take to reach a frequency.
const PATIENCE: Duration = Duration::from_millis(1500);

/// What moves the radio at the moment.
pub enum Run {
    Sweep(sweep::Run),
    Scan(scan::Run),
}

/// How the radio was before.
#[derive(Clone, PartialEq, Debug)]
pub struct Before {
    radio: Option<String>,
    hz: f64,
    mode: Option<String>,
}

#[derive(Default)]
pub struct Roam {
    pub run: Option<Run>,
    before: Option<Before>,
    /// It has to go back as soon as it can.
    returns: bool,
}

/// A frequency the radio was sent to.
#[derive(Clone, Copy)]
pub struct Goal {
    pub hz: f64,
    asked: Instant,
    tick: u64,
    /// The number of the last measurement before it was there.
    there: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Arrival {
    Waiting,
    /// With the strength of the signal in dB above S9.
    There(f32),
    /// The radio did not go there.
    Refused,
}

impl Station {
    /// Whether a tool moves the radio, so that nothing may follow it.
    pub fn roams(&self) -> bool {
        self.tools.roam.run.is_some() || self.tools.roam.returns
    }

    /// Notes where the radio is. Fails if it cannot go through frequencies now.
    pub(super) fn begin_to_roam(&mut self) -> Result<(), String> {
        let there = self.connected_transceiver()?;
        let status = &self.transceiver.status;
        if status.sending || self.is_over() || self.tunes_up() {
            return Err("The radio transmits at the moment".into());
        }
        if status.level.is_none() {
            return Err("This radio does not tell how strong a signal is".into());
        }
        if self.roams() {
            return Err("The radio is being moved by another tool".into());
        }
        self.tools.roam.before = Some(Before {
            radio: status.name.clone(),
            hz: there.hz,
            mode: status.mode.as_ref().map(|m| m.name.clone()),
        });
        Ok(())
    }

    pub(super) fn send_radio(&mut self, hz: f64, mode: Option<Mode>) -> Goal {
        self.transceiver.ask(Some(hz), mode);
        Goal {
            hz,
            asked: Instant::now(),
            tick: self.ticks,
            there: None,
        }
    }

    /// Whether the radio has arrived, and what it hears there: measured after it has arrived.
    pub(super) fn arrival(&self, goal: &mut Goal) -> Arrival {
        let status = &self.transceiver.status;
        if self.ticks <= goal.tick || !status.settled {
            return match goal.asked.elapsed() > PATIENCE * 4 {
                true => Arrival::Refused,
                false => Arrival::Waiting,
            };
        }
        let is_there = status
            .frequency
            .is_some_and(|hz| (hz - goal.hz).abs() < 60.0);
        match (is_there, goal.there) {
            (false, _) if goal.asked.elapsed() > PATIENCE => Arrival::Refused,
            (false, _) => Arrival::Waiting,
            (true, None) => {
                goal.there = Some(status.rounds);
                Arrival::Waiting
            }
            (true, Some(since)) if status.rounds > since => match status.level {
                Some(level) => Arrival::There(level),
                None => Arrival::Waiting,
            },
            _ => Arrival::Waiting,
        }
    }

    /// Ends what moves the radio. `back` brings it to where it was.
    pub fn stop_roaming(&mut self, back: bool) {
        if self.tools.roam.run.take().is_some() {
            self.tools.roam.returns = back;
            if !back {
                self.tools.roam.before = None;
            }
        }
    }

    pub(super) fn follow_roaming(&mut self) {
        let connected = self.transceiver.status.connection == Connection::Connected;
        if self.tools.roam.returns {
            // It may take a while until it is there again. Another radio stays where it is.
            if !connected || self.transceiver.status.sending {
                return;
            }
            self.tools.roam.returns = false;
            if let Some(before) = self.tools.roam.before.take()
                && before.radio == self.transceiver.status.name
                && let Some((_, rig)) = &self.transceiver.rig
            {
                rig.set_frequency(before.hz);
                let now = self.transceiver.status.mode.as_ref().map(|m| &m.name);
                if let Some(mode) = before.mode.filter(|m| Some(m) != now) {
                    rig.set_mode_named(&mode);
                }
            }
            return;
        }
        if self.tools.roam.run.is_none() {
            return;
        }
        if !connected {
            self.stop_roaming(true);
            return self.say("The transceiver is gone, so the search has ended");
        }
        if self.transceiver.status.sending || self.is_over() {
            // Whoever transmits means the frequency it is on.
            self.stop_roaming(false);
            return self.say("Somebody transmits, so the search has ended");
        }
        let run = self.tools.roam.run.take();
        self.tools.roam.run = match run {
            Some(Run::Sweep(run)) => self.step_sweep(run).map(Run::Sweep),
            Some(Run::Scan(run)) => self.step_scan(run).map(Run::Scan),
            None => None,
        };
    }

    /// Ends the search from inside of a step.
    pub(super) fn end_roaming(&mut self, back: bool) {
        self.tools.roam.returns = back;
        if !back {
            self.tools.roam.before = None;
        }
    }
}
