// SPDX-License-Identifier: MPL-2.0

//! A picture of a band from the S meter: the radio steps through it again and again, so it works with every radio that
//! tells how strong a signal is. It only listens.

use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Instant;

use gpui::{Bounds, Pixels, Point};
use perfect_sdr_cluster::BANDS;

use super::super::*;
use super::roam::{self, Arrival, Goal};
use super::tune::number;
use crate::station::now;

pub const RANGE: &str = "Range to look through";
pub const OWN: &str = "Own range";
pub const FROM: &str = "Range from, MHz";
pub const TO: &str = "Range to, MHz";
pub const STEP: &str = "Step of the radio";
pub const DWELL: &str = "Time per step";
pub const PASSES: &str = "How often";
pub const ONCE: &str = "Once";

pub const STEPS: &[&str] = &[
    "0.5 kHz", "1 kHz", "2.5 kHz", "5 kHz", "10 kHz", "12.5 kHz", "25 kHz", "50 kHz", "100 kHz",
];
pub const DWELLS: &[&str] = &["As short as possible", "0.5 s", "1 s", "2 s", "5 s"];
pub const PASS: &[&str] = &[ONCE, "Again and again"];

/// More steps than this take too long and cannot be told apart.
const MOST: usize = 1000;
/// Passes that are kept.
const KEPT: usize = 40;

pub fn ranges() -> Vec<&'static str> {
    [OWN]
        .into_iter()
        .chain(BANDS.iter().map(|b| b.name))
        .collect()
}

/// The frequencies between two, in Hz.
pub fn places(from: f64, to: f64, step: f64) -> Result<Vec<f64>, String> {
    if from >= to || step <= 0.0 {
        return Err("The range has to begin below its end".into());
    }
    let count = ((to - from) / step + 1e-6).floor() as usize + 1;
    if count > MOST {
        return Err(format!(
            "These are {count} steps, and {MOST} are the most. Choose a larger step or a smaller range"
        ));
    }
    Ok((0..count)
        .map(|i| (from + i as f64 * step).round())
        .collect())
}

/// What was measured.
#[derive(Default)]
pub struct Picture {
    pub places: Vec<f64>,
    /// The newest pass is first, in dB above S9. `None` where nothing was measured.
    pub lines: VecDeque<Vec<Option<f32>>>,
    pub marks: Vec<f64>,
    /// When the newest pass has begun, in seconds since 1970.
    pub began: f64,
    /// Where it was drawn last.
    pub bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Picture {
    /// The strongest place of the newest whole pass, or of the one that is going on.
    pub fn strongest(&self) -> Option<(f64, f32)> {
        let line = self
            .lines
            .iter()
            .take(2)
            .max_by_key(|l| l.iter().flatten().count())?;
        let known = line.iter().zip(&self.places);
        let known = known.filter_map(|(level, hz)| Some((*hz, (*level)?)));
        known.max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The frequency at a place in the picture.
    pub fn frequency_at(&self, place: Point<Pixels>) -> Option<f64> {
        let bounds = self.bounds.get()?;
        let part = (place.x - bounds.left()) / bounds.size.width;
        let count = self.places.len();
        let index = (part.clamp(0.0, 1.0) * count as f32) as usize;
        self.places.get(index.min(count.checked_sub(1)?)).copied()
    }
}

/// The sweep that is running.
pub struct Run {
    at: usize,
    goal: Goal,
    arrived: Option<Instant>,
    highest: f32,
    /// Whether any place could be reached.
    any: bool,
}

impl Station {
    /// The range both tools go through, in Hz.
    pub(super) fn radio_range(&self) -> Result<Vec<f64>, String> {
        let step = number(self.option(STEP)) * 1e3;
        if let Some(band) = BANDS.iter().find(|b| b.name == self.option(RANGE)) {
            return places(band.low, band.high, step);
        }
        let mhz = |name: &str| {
            let text = self.text(name).trim().replace(',', ".");
            let mhz = text.parse::<f64>().ok();
            mhz.filter(|m| (0.03..=300_000.0).contains(m))
                .map(|m| (m * 1e6).round())
                .ok_or(format!("Type a frequency in MHz at \"{name}\""))
        };
        places(mhz(FROM)?, mhz(TO)?, step)
    }

    pub fn is_sweeping(&self) -> bool {
        matches!(self.tools.roam.run, Some(roam::Run::Sweep(_)))
    }

    pub fn start_sweep(&mut self) -> Result<(), String> {
        let places = self.radio_range()?;
        self.begin_to_roam()?;
        if self.tools.sweep.places != places {
            self.tools.sweep.lines.clear();
            self.tools.sweep.marks.clear();
            self.tools.sweep.places = places.clone();
        }
        self.begin_sweep_pass();
        let goal = self.send_radio(places[0], None);
        self.tools.roam.run = Some(roam::Run::Sweep(Run {
            at: 0,
            goal,
            arrived: None,
            highest: f32::MIN,
            any: false,
        }));
        Ok(())
    }

    pub fn toggle_sweep(&mut self) {
        if self.is_sweeping() {
            return self.stop_roaming(true);
        }
        let done = self.start_sweep();
        self.or_say(done);
    }

    fn begin_sweep_pass(&mut self) {
        let picture = &mut self.tools.sweep;
        picture.lines.push_front(vec![None; picture.places.len()]);
        picture.lines.truncate(KEPT);
        picture.began = now();
    }

    pub(super) fn step_sweep(&mut self, mut run: Run) -> Option<Run> {
        let level = match self.arrival(&mut run.goal) {
            Arrival::Waiting => return Some(run),
            Arrival::There(level) => {
                run.any = true;
                run.highest = run.highest.max(level);
                let since = *run.arrived.get_or_insert_with(Instant::now);
                if since.elapsed().as_secs_f64() < number(self.option(DWELL)) {
                    return Some(run);
                }
                Some(run.highest)
            }
            // Somebody has turned the knob.
            Arrival::Refused if run.arrived.is_some() => {
                self.end_roaming(false);
                self.say("Somebody has tuned the radio, so the sweep has ended");
                return None;
            }
            Arrival::Refused if !run.any => {
                self.end_roaming(true);
                self.say("The radio does not go to this frequency");
                return None;
            }
            Arrival::Refused => None,
        };
        let picture = &mut self.tools.sweep;
        if let Some(cell) = picture.lines.front_mut().and_then(|l| l.get_mut(run.at)) {
            *cell = level;
        }
        run.at += 1;
        if run.at >= picture.places.len() {
            if self.option(PASSES) == ONCE {
                self.end_roaming(true);
                return None;
            }
            run.at = 0;
            self.begin_sweep_pass();
        }
        let next = self.tools.sweep.places[run.at];
        run.goal = self.send_radio(next, None);
        (run.arrived, run.highest) = (None, f32::MIN);
        Some(run)
    }

    /// Tunes the radio to a place of the picture, which ends the sweep.
    pub fn tune_from_sweep(&mut self, hz: f64) {
        self.stop_roaming(false);
        let done = self.set_transceiver(Some(hz), None);
        self.or_say(done);
    }

    /// Marks a frequency, or takes its mark away.
    pub fn mark_in_sweep(&mut self, hz: f64) {
        let marks = &mut self.tools.sweep.marks;
        match marks.iter().position(|m| *m == hz) {
            Some(place) => _ = marks.remove(place),
            None => marks.push(hz),
        }
        marks.sort_by(f64::total_cmp);
        marks.truncate(20);
    }

    pub fn mark_strongest(&mut self) -> Result<(), String> {
        let strongest = self.tools.sweep.strongest();
        let (hz, _) = strongest.ok_or("Nothing was measured yet")?;
        if !self.tools.sweep.marks.contains(&hz) {
            self.mark_in_sweep(hz);
        }
        Ok(())
    }

    pub fn sweep_words(&self) -> String {
        let picture = &self.tools.sweep;
        if self.is_sweeping() {
            let done = picture
                .lines
                .front()
                .map_or(0, |l| l.iter().flatten().count());
            return format!("{done} of {} steps", picture.places.len());
        }
        match picture.strongest() {
            Some((hz, level)) => format!("Strongest: {} MHz, {}", mhz(hz), strength(level)),
            None => "Nothing was measured yet".into(),
        }
    }

    pub(super) fn sweep_state(&self) -> Value {
        let picture = &self.tools.sweep;
        let round = |l: &Option<f32>| l.map(|l| (f64::from(l) * 10.0).round() / 10.0);
        json!({
            "on": self.is_sweeping(),
            "status": self.sweep_words(),
            "passes": picture.lines.len(),
            "from_hz": picture.places.first(),
            "to_hz": picture.places.last(),
            "steps": picture.places.len(),
            "db_above_s9": picture.lines.front().map(|l| l.iter().map(round).collect::<Vec<_>>()),
            "strongest_hz": picture.strongest().map(|s| s.0),
            "marks_hz": picture.marks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_from_end_to_end() {
        assert_eq!(places(7e6, 7.002e6, 1e3), Ok(vec![7e6, 7.001e6, 7.002e6]));
        assert_eq!(places(7e6, 7.0025e6, 1e3).unwrap().len(), 3);
        assert!(places(7e6, 7e6, 1e3).is_err());
        assert!(places(7e6, 14e6, 1e3).unwrap_err().contains("7001"));
        // Every band can be looked through with some step.
        for band in BANDS.iter().filter(|b| b.high < 1e9) {
            assert!(places(band.low, band.high, 50e3).is_ok(), "{}", band.name);
        }
    }

    #[test]
    fn finds_the_strongest() {
        let mut picture = Picture {
            places: vec![1.0, 2.0, 3.0],
            ..Default::default()
        };
        assert_eq!(picture.strongest(), None);
        picture
            .lines
            .push_front(vec![Some(-20.0), Some(-5.0), Some(-30.0)]);
        // The new pass has only begun.
        picture.lines.push_front(vec![Some(-10.0), None, None]);
        assert_eq!(picture.strongest(), Some((2.0, -5.0)));
    }
}
