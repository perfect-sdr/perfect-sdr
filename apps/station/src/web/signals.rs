// SPDX-License-Identifier: MPL-2.0

//! What is on the air now: the strongest signals of the band, so that nobody has to begin in noise.

use perfect_sdr_cluster::guess_mode;
use perfect_sdr_engine::{Mode, ft8};
use serde_json::{Value, json};

use super::picture::Row;

/// The list has at most so many.
const MOST: usize = 12;
/// A signal stands so far above the noise beside it, in dB.
const ABOVE: f32 = 9.0;
/// The noise is not the same everywhere, so it is measured in parts of this width in Hz.
const PART: f64 = 25_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Voice,
    Morse,
    /// Many narrow signals side by side, where FT8 is at home.
    Data,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Signal {
    /// Where to tune to, in Hz.
    pub frequency: f64,
    pub mode: Mode,
    pub kind: Kind,
    /// Above the noise, in dB.
    pub above: f32,
}

impl Signal {
    pub fn json(&self) -> Value {
        json!({
            "frequency": self.frequency,
            "mode": self.mode.label(),
            "kind": match self.kind {
                Kind::Voice => "voice",
                Kind::Morse => "morse",
                Kind::Data => "data",
            },
            "above": self.above.round(),
        })
    }
}

/// The mean of the last seconds.
#[derive(Default)]
pub struct Signals {
    mean: Option<Row>,
    rows: u32,
}

impl Signals {
    /// So many rows are looked at before there is an answer, a little more than 3 seconds.
    const ROWS: u32 = 25;

    /// What was seen in the last seconds, with less noise than a single row.
    pub fn mean(&self) -> Option<&Row> {
        self.mean.as_ref()
    }

    /// Now and then returns what is on the air.
    pub fn add(&mut self, row: &Row) -> Option<Vec<Signal>> {
        let same = |mean: &&mut Row| {
            (mean.low, mean.step, mean.levels.len()) == (row.low, row.step, row.levels.len())
        };
        match self.mean.as_mut().filter(same) {
            Some(mean) => {
                for (mean, now) in mean.levels.iter_mut().zip(&row.levels) {
                    // What is closed stays so.
                    if now.is_finite() {
                        *mean += (now - *mean) * 0.08;
                    }
                }
                self.rows += 1;
            }
            None => (self.mean, self.rows) = (Some(row.clone()), 0),
        }
        if self.rows == 0 || !self.rows.is_multiple_of(Self::ROWS) {
            return None;
        }
        self.mean.as_ref().map(find)
    }
}

/// A run of levels above the noise: the edges in Hz of what is not much weaker than its strongest part, and that part.
#[derive(Clone, Copy)]
struct Run {
    low: f64,
    high: f64,
    above: f32,
}

fn find(row: &Row) -> Vec<Signal> {
    let part = ((PART / row.step) as usize).max(16);
    let mut runs: Vec<Run> = Vec::new();
    let mut noise = f32::INFINITY;
    let mut sorted = Vec::with_capacity(part);
    // Neighbours above the noise.
    let mut now: Vec<f32> = Vec::new();
    for i in 0..=row.levels.len() {
        if i.is_multiple_of(part) && i < row.levels.len() {
            sorted.clear();
            let levels = &row.levels[i..(i + part).min(row.levels.len())];
            sorted.extend(levels.iter().copied().filter(|l| l.is_finite()));
            // Below the middle, because a busy band has more signals than noise.
            let place = sorted.len() * 3 / 10;
            noise = match sorted.is_empty() {
                true => f32::INFINITY,
                false => *sorted.select_nth_unstable_by(place, f32::total_cmp).1,
            };
        }
        let above = row.levels.get(i).map_or(0.0, |level| level - noise);
        if above > ABOVE {
            now.push(above);
        } else if !now.is_empty() {
            let first = i - now.len();
            let most = now.iter().copied().fold(0.0, f32::max);
            // The clicks beside strong Morse code do not make it wide.
            let place = guess_mode(row.low + row.step * i as f64);
            let less = if place == "CW" { 20.0 } else { 32.0 };
            let counts = |a: &f32| *a > most - less;
            let from = now.iter().position(counts).unwrap_or(0);
            let to = now.iter().rposition(counts).unwrap_or(0) + 1;
            join(
                &mut runs,
                Run {
                    low: row.low + row.step * (first + from) as f64,
                    high: row.low + row.step * (first + to) as f64,
                    above: most,
                },
            );
            now.clear();
        }
    }
    let mut found: Vec<Signal> = runs.into_iter().map(signal).collect();
    found.sort_by(|a, b| b.above.total_cmp(&a.above));
    found.truncate(MOST);
    found
}

/// Adds it, or makes the last one longer if both belong together.
fn join(runs: &mut Vec<Run>, new: Run) {
    let gap = match guess_mode(new.low) {
        // A voice has holes between its tones.
        "SSB" => 1200.0,
        "CW" | "DATA" => 100.0,
        // All of FT8 is one entry.
        _ => 3000.0,
    };
    match runs.last_mut() {
        Some(last)
            if new.low - last.high < gap
                && new.high - last.low < 3500.0
                && guess_mode(last.low) == guess_mode(new.low) =>
        {
            last.high = new.high;
            last.above = last.above.max(new.above);
        }
        _ => runs.push(new),
    }
}

fn signal(run: Run) -> Signal {
    let Run { low, high, above } = run;
    let middle = (low + high) / 2.0;
    let place = guess_mode(middle);
    if place == "FT8"
        && let Some(dial) =
            (ft8::FREQUENCIES[0].1.iter()).find(|d| (0.0..3000.0).contains(&(middle - **d)))
    {
        return Signal {
            frequency: *dial,
            mode: Mode::Usb,
            kind: Kind::Data,
            above,
        };
    }
    let mode = match place == "CW" && high - low < 1000.0 {
        true => Mode::Cw,
        false => usual_mode(middle, high - low),
    };
    let (frequency, grid) = match mode {
        // A voice begins about 300 Hz beside its frequency.
        Mode::Usb => (low - 300.0, 100.0),
        Mode::Lsb => (high + 300.0, 100.0),
        Mode::Cw => (middle, 10.0),
        Mode::Am => (middle, 1000.0),
        Mode::Nfm => (middle, 500.0),
        Mode::Wfm => (middle, 50_000.0),
    };
    // Most people talk on whole kilohertz, and the edge of a voice is not exact.
    let whole = (frequency / 1e3).round() * 1e3;
    let is_voice = matches!(mode, Mode::Usb | Mode::Lsb);
    Signal {
        frequency: match is_voice && (whole - frequency).abs() < 250.0 {
            true => whole,
            false => (frequency / grid).round() * grid,
        },
        mode,
        kind: match mode {
            Mode::Cw => Kind::Morse,
            _ => Kind::Voice,
        },
        above,
    }
}

/// The mode that people use there for something of this width.
pub fn usual_mode(hz: f64, width: f64) -> Mode {
    let mhz = hz / 1e6;
    let voice = if mhz < 10.0 { Mode::Lsb } else { Mode::Usb };
    // Short waves for the public. The amateur bands lie between.
    let broadcast = [
        (0.0, 1.8),
        (4.7, 5.1),
        (5.9, 6.2),
        (7.2, 7.45),
        (9.4, 9.9),
        (11.6, 12.1),
        (13.57, 13.87),
        (15.1, 15.8),
        (17.48, 17.9),
        (21.45, 21.85),
    ];
    let is_in = |ranges: &[(f64, f64)]| ranges.iter().any(|r| (r.0..r.1).contains(&mhz));
    if is_in(&[(87.5, 108.0)]) {
        Mode::Wfm
    } else if is_in(&broadcast) {
        Mode::Am
    } else if width < 200.0
        && (mhz < 30.0 || is_in(&[(50.0, 50.1), (144.0, 144.15), (432.0, 432.1)]))
    {
        Mode::Cw
    } else if mhz < 29.5
        || is_in(&[
            (50.0, 50.5),
            (144.0, 144.4),
            (432.0, 432.4),
            (1296.0, 1296.4),
        ])
    {
        voice
    } else {
        Mode::Nfm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_voice_and_morse_code() {
        let step = 25.0;
        let mut row = Row {
            low: 7e6,
            step,
            levels: (0..8000).map(|i| -100.0 + (i * 7 % 5) as f32).collect(),
        };
        let mut put = |from: f64, to: f64, level: f32| {
            let place = |hz: f64| ((hz - 7e6) / step) as usize;
            row.levels[place(from)..place(to)].fill(level);
        };
        put(7_020_000.0, 7_020_050.0, -60.0);
        // With a hole, as between two vowels.
        put(7_087_300.0, 7_088_300.0, -80.0);
        put(7_088_500.0, 7_089_700.0, -75.0);
        put(7_150_000.0, 7_160_000.0, f32::NEG_INFINITY);
        let mut signals = Signals::default();
        let all: Vec<_> = (0..=Signals::ROWS)
            .filter_map(|_| signals.add(&row))
            .collect();
        assert_eq!(all.len(), 1);
        let [morse, voice] = &all[0][..] else {
            panic!("{all:?}")
        };
        assert_eq!((morse.mode, morse.frequency), (Mode::Cw, 7_020_030.0));
        assert_eq!((voice.mode, voice.frequency), (Mode::Lsb, 7_090_000.0));
        assert!((20.0..28.0).contains(&voice.above));
    }

    #[test]
    fn an_empty_or_closed_band_has_nothing() {
        for level in [-100.0, f32::NEG_INFINITY] {
            let row = Row {
                low: 14e6,
                step: 30.0,
                levels: vec![level; 5000],
            };
            assert_eq!(find(&row), []);
        }
    }
}
