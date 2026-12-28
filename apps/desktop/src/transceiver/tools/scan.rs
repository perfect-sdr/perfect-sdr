// SPDX-License-Identifier: MPL-2.0

//! Searching with the transceiver: through a range or through the memories, until a signal is there. It only listens.

use std::time::Instant;

use super::super::*;
use super::roam::{self, Arrival, Goal};
use super::tune::number;
use crate::station::now;

pub const WHERE: &str = "Search with the radio";
pub const THRESHOLD: &str = "Stop at";
pub const GO_ON: &str = "Go on";
pub const SKIPPED: &str = "Radio leaves out, MHz";

pub const PLACES: &[&str] = &["Range", "Memories"];
pub const SQUELCH: &str = "Squelch opens";
pub const THRESHOLDS: &[&str] = &["S3", "S5", "S7", "S9", "S9 +10 dB", "S9 +20 dB", SQUELCH];
pub const GO_ONS: &[&str] = &[
    "When it is gone",
    "5 s later",
    "10 s later",
    "30 s later",
    "Stay there",
];

/// A signal has to be gone for so long, in seconds, because voices have breaks.
const GONE: f64 = 3.0;
/// Signals in the list.
const MOST: usize = 200;
/// What a radio calls the state of its squelch, if it tells.
const OPEN: [&str; 2] = ["squelch_open", "busy"];
/// The radio's own search.
pub const OWN: &str = "scan";

/// A signal in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub hz: f64,
    /// Of a memory.
    pub name: String,
    pub highest: f32,
    /// In seconds since 1970.
    pub last: f64,
    pub times: u32,
}

#[derive(Default)]
pub struct Scan {
    pub found: Vec<Found>,
}

/// A frequency to look at.
#[derive(Clone)]
struct Stop {
    hz: f64,
    mode: Option<Mode>,
    name: String,
}

/// The search that is running.
pub struct Run {
    stops: Vec<Stop>,
    at: usize,
    goal: Goal,
    /// Since when a signal is there, and since when it is gone.
    heard: Option<(Instant, Option<Instant>)>,
    any: bool,
}

/// The level of a threshold in dB above S9.
pub(super) fn level_of(text: &str) -> Option<f32> {
    let rest = text.strip_prefix('S')?;
    if let Some(more) = rest.strip_prefix("9 +") {
        return more.trim_end_matches(" dB").parse().ok();
    }
    Some((rest.parse::<f32>().ok()? - 9.0) * 6.0)
}

fn numbers(text: &str) -> Vec<f64> {
    text.split([' ', ';'])
        .filter_map(|n| n.replace(',', ".").parse::<f64>().ok())
        .map(|mhz| (mhz * 1e6).round())
        .collect()
}

impl Station {
    /// Whether the squelch of the radio is open, if it tells.
    pub(super) fn squelch_open(&self) -> Option<bool> {
        let values = &self.transceiver.status.values;
        OPEN.iter().find_map(|n| values.get(*n)).map(|v| *v > 0.0)
    }

    /// Whether this level counts as a signal for a threshold.
    pub(super) fn is_signal(&self, threshold: &str, level: f32) -> bool {
        match level_of(threshold) {
            Some(least) => level >= least,
            None => self.squelch_open() == Some(true),
        }
    }

    pub fn is_searching(&self) -> bool {
        matches!(self.tools.roam.run, Some(roam::Run::Scan(_)))
    }

    /// Whether it has stopped at a signal.
    pub fn is_listening(&self) -> bool {
        matches!(&self.tools.roam.run, Some(roam::Run::Scan(r)) if r.heard.is_some())
    }

    fn left_out(&self) -> Vec<f64> {
        numbers(self.text(SKIPPED))
    }

    pub fn start_search(&mut self) -> Result<(), String> {
        if self.option(THRESHOLD) == SQUELCH && self.squelch_open().is_none() {
            return Err(
                "This radio does not tell whether its squelch is open. Choose a level".into(),
            );
        }
        let mut stops: Vec<Stop> = match self.option(WHERE) {
            "Memories" => {
                let all = self.memories.iter().map(|m| Stop {
                    hz: m.frequency,
                    mode: Some(m.mode),
                    name: m.name.clone(),
                });
                all.collect()
            }
            _ => {
                let all = self.radio_range()?.into_iter();
                all.map(|hz| Stop {
                    hz,
                    mode: None,
                    name: String::new(),
                })
                .collect()
            }
        };
        let left_out = self.left_out();
        stops.retain(|s| !left_out.iter().any(|hz| (hz - s.hz).abs() < 50.0));
        let first = stops.first().cloned();
        let first = first.ok_or("There is nothing to look at. Save memories first")?;
        self.begin_to_roam()?;
        let goal = self.send_radio(first.hz, first.mode);
        self.tools.roam.run = Some(roam::Run::Scan(Run {
            stops,
            at: 0,
            goal,
            heard: None,
            any: false,
        }));
        Ok(())
    }

    /// Starts it, or ends it: on a signal the radio stays there, otherwise it goes back.
    pub fn toggle_search(&mut self) {
        if self.is_searching() {
            let back = !self.is_listening();
            return self.stop_roaming(back);
        }
        let done = self.start_search();
        self.or_say(done);
    }

    fn further(&mut self, mut run: Run) -> Option<Run> {
        run.at += 1;
        if run.at >= run.stops.len() {
            if !run.any {
                self.end_roaming(true);
                self.say("The radio does not go to any of these frequencies");
                return None;
            }
            run.at = 0;
        }
        let next = run.stops[run.at].clone();
        run.goal = self.send_radio(next.hz, next.mode);
        run.heard = None;
        Some(run)
    }

    pub(super) fn step_scan(&mut self, mut run: Run) -> Option<Run> {
        let level = match self.arrival(&mut run.goal) {
            Arrival::Waiting => return Some(run),
            Arrival::Refused if run.heard.is_some() => {
                self.end_roaming(false);
                self.say("Somebody has tuned the radio, so the search has ended");
                return None;
            }
            Arrival::Refused => return self.further(run),
            Arrival::There(level) => level,
        };
        run.any = true;
        let is_there = self.is_signal(self.option(THRESHOLD), level);
        let time = Instant::now();
        let is_new = run.heard.is_none();
        let (since, gone) = match (run.heard, is_there) {
            (None, false) => return self.further(run),
            (None, true) => (time, None),
            (Some((since, _)), true) => (since, None),
            (Some((since, gone)), false) => (since, gone.or(Some(time))),
        };
        run.heard = Some((since, gone));
        if is_there {
            self.note_found(&run.stops[run.at], level, is_new);
        }
        let ends = match self.option(GO_ON) {
            "When it is gone" => gone.is_some_and(|g| g.elapsed().as_secs_f64() > GONE),
            "Stay there" => {
                self.end_roaming(false);
                return None;
            }
            later => since.elapsed().as_secs_f64() > number(later),
        };
        match ends {
            true => self.further(run),
            false => Some(run),
        }
    }

    fn note_found(&mut self, stop: &Stop, level: f32, is_new: bool) {
        let all = &mut self.tools.scan.found;
        let place = all.iter().position(|f| f.hz == stop.hz);
        let mut found = match place {
            Some(place) => all.remove(place),
            None => Found {
                hz: stop.hz,
                name: stop.name.clone(),
                highest: level,
                last: 0.0,
                times: 0,
            },
        };
        found.highest = found.highest.max(level);
        found.last = now();
        found.times += u32::from(is_new);
        // The newest is first.
        all.insert(0, found);
        all.truncate(MOST);
    }

    /// Leaves the signal it has stopped at.
    pub fn search_on(&mut self) {
        match self.tools.roam.run.take() {
            Some(roam::Run::Scan(run)) => {
                self.tools.roam.run = self.further(run).map(roam::Run::Scan);
            }
            other => self.tools.roam.run = other,
        }
    }

    /// Leaves a frequency out from now on, or takes it back.
    pub fn leave_out_of_search(&mut self, hz: f64, out: bool) {
        let mut all = self.left_out();
        all.retain(|f| (f - hz).abs() >= 50.0);
        if out {
            all.push(hz);
        }
        all.sort_by(f64::total_cmp);
        let all: Vec<String> = all.iter().map(|hz| (hz / 1e6).to_string()).collect();
        self.texts.insert(SKIPPED, all.join(" "));
        self.unsaved = true;
        if let Some(roam::Run::Scan(run)) = &mut self.tools.roam.run
            && out
            && run.stops.len() > 1
        {
            let here = run.stops[run.at].hz;
            let before = run.stops[..run.at]
                .iter()
                .filter(|s| (s.hz - hz).abs() < 50.0);
            let before = before.count();
            run.stops.retain(|s| (s.hz - hz).abs() >= 50.0);
            if run.stops.is_empty() {
                return self.stop_roaming(true);
            }
            run.at -= before;
            if (here - hz).abs() < 50.0 {
                // The next one is where this one was.
                run.at = (run.at + run.stops.len() - 1) % run.stops.len();
                self.search_on();
            }
        }
    }

    pub fn is_left_out(&self, hz: f64) -> bool {
        self.left_out().iter().any(|f| (f - hz).abs() < 50.0)
    }

    /// Leaves out where the radio is now.
    pub fn leave_out_here(&mut self) {
        if let Some(there) = self.transceiver.there() {
            self.leave_out_of_search(there.hz, true);
        }
    }

    /// Goes to a signal in the list, which ends the search.
    pub fn go_to_found(&mut self, hz: f64) {
        self.stop_roaming(false);
        let done = self.set_transceiver(Some(hz), None);
        self.or_say(done);
    }

    pub fn search_words(&self) -> String {
        let Some(roam::Run::Scan(run)) = &self.tools.roam.run else {
            return match self.tools.scan.found.len() {
                0 => "Nothing was found yet".into(),
                1 => "1 signal found".into(),
                n => format!("{n} signals found"),
            };
        };
        match run.heard {
            Some(_) => format!("Listens on {} MHz", mhz(run.goal.hz)),
            None => format!("Looks at {} MHz", mhz(run.goal.hz)),
        }
    }

    pub(super) fn scan_tool_state(&self) -> Value {
        let found = |f: &Found| {
            json!({
                "frequency_hz": f.hz,
                "name": f.name,
                "highest_db_above_s9": f.highest,
                "last": f.last,
                "times": f.times,
                "left_out": self.is_left_out(f.hz),
            })
        };
        json!({
            "on": self.is_searching(),
            "listens": self.is_listening(),
            "status": self.search_words(),
            "found": self.tools.scan.found.iter().map(found).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_are_levels() {
        assert_eq!(level_of("S9"), Some(0.0));
        assert_eq!(level_of("S7"), Some(-12.0));
        assert_eq!(level_of("S9 +20 dB"), Some(20.0));
        for text in THRESHOLDS {
            assert_eq!(level_of(text).is_none(), *text == SQUELCH, "{text}");
        }
    }

    #[test]
    fn frequencies_are_read() {
        assert_eq!(numbers("7.1 14,2 x"), [7.1e6, 14.2e6]);
        assert!(numbers("").is_empty());
    }
}
