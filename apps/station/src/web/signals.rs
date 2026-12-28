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
/// Where stations with wide FM are, in Hz.
const BROADCAST: std::ops::Range<f64> = 87.5e6..108e6;
/// Morse code comes and goes: it is this far from its mean, in dB, in more than this part of the time. What is not is a
/// carrier, mostly a disturbance from a computer or a power supply. Such a one has short holes too, but few.
const AWAY: f32 = 4.0;
const KEYED: f32 = 0.15;
/// What is narrower has no voice on it, in Hz.
const NARROW: f64 = 200.0;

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
    /// In which part of a longer time each level was far away from it.
    moves: Vec<f32>,
    /// The part of `moves` that is known so far. It grows to 1.
    known: f32,
    rows: u32,
}

impl Signals {
    /// So many rows are looked at before there is an answer, a little more than 3 seconds.
    const ROWS: u32 = 25;
    /// How much of `moves` is new in each row. Beacons send a long tone too, so it is about half a minute.
    const SLOW: f32 = 0.005;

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
                let means = mean.levels.iter_mut().zip(&mut self.moves);
                for ((mean, moves), now) in means.zip(&row.levels) {
                    // What is closed stays so.
                    if now.is_finite() {
                        let away = now - *mean;
                        *mean += away * 0.08;
                        let is_away = f32::from(u8::from(away.abs() > AWAY));
                        *moves += (is_away - *moves) * Self::SLOW;
                    }
                }
                self.known += (1.0 - self.known) * Self::SLOW;
                self.rows += 1;
            }
            None => {
                self.moves = vec![0.0; row.levels.len()];
                (self.mean, self.known, self.rows) = (Some(row.clone()), 0.0, 0);
            }
        }
        if self.rows == 0 || !self.rows.is_multiple_of(Self::ROWS) {
            return None;
        }
        let is_keyed = |i: usize| self.moves[i] > KEYED * self.known;
        self.mean.as_ref().map(|mean| find(mean, is_keyed))
    }
}

/// A run of levels above the noise: the edges in Hz of what is not much weaker than its strongest part, and that part.
#[derive(Clone, Copy)]
struct Run {
    low: f64,
    high: f64,
    above: f32,
    /// Whether the strongest part comes and goes.
    is_keyed: bool,
}

/// `is_keyed` says whether a level comes and goes.
fn find(row: &Row, is_keyed: impl Fn(usize) -> bool) -> Vec<Signal> {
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
        let is_broadcast = BROADCAST.contains(&(row.low + row.step * i as f64));
        let above = match row.levels.get(i) {
            Some(level) if !is_broadcast => level - noise,
            _ => 0.0,
        };
        if above > ABOVE {
            now.push(above);
        } else if !now.is_empty() {
            let first = i - now.len();
            let strongest = (0..now.len()).max_by(|a, b| now[*a].total_cmp(&now[*b]));
            let strongest = strongest.unwrap_or(0);
            let most = now[strongest];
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
                    is_keyed: is_keyed(first + strongest),
                },
            );
            now.clear();
        }
    }
    let mut found: Vec<Signal> = runs.into_iter().filter_map(signal).collect();
    found.extend(stations(row));
    found.sort_by(|a, b| b.above.total_cmp(&a.above));
    found.truncate(MOST);
    found
}

/// Stations with wide FM. Such a signal is wider than the parts in which the noise is measured, and has holes that move with
/// the music, so it is looked for by its power as a whole.
fn stations(row: &Row) -> Vec<Signal> {
    // Cells of about 5 kHz.
    const CELL: f64 = 5_000.0;
    let place = |hz: f64| (((hz - row.low) / row.step).max(0.0) as usize).min(row.levels.len());
    let levels = &row.levels[place(BROADCAST.start)..place(BROADCAST.end)];
    let size = ((CELL / row.step) as usize).max(1);
    let low = row.low + row.step * place(BROADCAST.start) as f64;
    let power = |cell: &[f32]| -> f32 { cell.iter().map(|db| 10f32.powf(db / 10.0)).sum() };
    let cells: Vec<f32> = levels.chunks_exact(size).map(power).collect();
    let width = row.step * size as f64;
    // 40 kHz to each side. Twice, so that the middle of a station is the highest place.
    let half = (40_000.0 / width).round() as usize;
    let smooth = |cells: &[f32]| -> Vec<f32> {
        let part = |i: usize| &cells[i.saturating_sub(half)..(i + half + 1).min(cells.len())];
        let mean = |i| part(i).iter().sum::<f32>() / (2 * half + 1) as f32;
        (0..cells.len()).map(mean).collect()
    };
    let sums = smooth(&smooth(&cells));
    let mut sorted: Vec<f32> = sums.iter().copied().filter(|s| *s > 0.0).collect();
    if sorted.is_empty() {
        return Vec::new();
    }
    let place = sorted.len() / 5;
    let noise = *sorted.select_nth_unstable_by(place, f32::total_cmp).1;
    let is_highest = |i: usize| {
        let before = &sums[i.saturating_sub(half)..i];
        let behind = &sums[i + 1..(i + 1 + half).min(sums.len())];
        before.iter().all(|s| *s < sums[i]) && behind.iter().all(|s| *s <= sums[i])
    };
    let above = |i: usize| 10.0 * (sums[i] / noise).log10();
    let mut found: Vec<Signal> = (0..sums.len())
        .filter(|&i| above(i) > ABOVE && is_highest(i))
        .map(|i| Signal {
            frequency: ((low + width * (i as f64 + 0.5)) / 50_000.0).round() * 50_000.0,
            mode: Mode::Wfm,
            kind: Kind::Voice,
            above: above(i),
        })
        .collect();
    found.sort_by(|a, b| b.above.total_cmp(&a.above));
    // Two stations are never that close to each other. It is the edge of the stronger one.
    let mut kept: Vec<Signal> = Vec::new();
    for signal in found {
        if (kept.iter()).all(|k| (k.frequency - signal.frequency).abs() > 150_000.0) {
            kept.push(signal);
        }
    }
    kept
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
            if new.above > last.above {
                (last.above, last.is_keyed) = (new.above, new.is_keyed);
            }
        }
        _ => runs.push(new),
    }
}

/// `None` if nobody sends anything with it.
fn signal(run: Run) -> Option<Signal> {
    let Run {
        low,
        high,
        above,
        is_keyed,
    } = run;
    let middle = (low + high) / 2.0;
    let place = guess_mode(middle);
    if place == "FT8"
        && let Some(dial) =
            (ft8::FREQUENCIES[0].1.iter()).find(|d| (0.0..3000.0).contains(&(middle - **d)))
    {
        return Some(Signal {
            frequency: *dial,
            mode: Mode::Usb,
            kind: Kind::Data,
            above,
        });
    }
    let mode = match place == "CW" && high - low < 1000.0 {
        true => Mode::Cw,
        false => usual_mode(middle, high - low),
    };
    // A weak station with AM may show nothing but its carrier.
    if !is_keyed && (mode == Mode::Cw || high - low < NARROW && mode != Mode::Am) {
        return None;
    }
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
    Some(Signal {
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
    })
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
    if BROADCAST.contains(&hz) {
        Mode::Wfm
    } else if is_in(&broadcast) {
        Mode::Am
    } else if width < NARROW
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
        // Somebody's power supply, among Morse code and voices.
        put(7_010_000.0, 7_010_050.0, -50.0);
        put(7_120_000.0, 7_120_050.0, -50.0);
        let mut pause = row.clone();
        // A short hole in it.
        let mut hole = row.clone();
        hole.levels[400..403].fill(-70.0);
        pause.levels[800..803].fill(-100.0);
        let mut signals = Signals::default();
        let all: Vec<_> = (0..=Signals::ROWS)
            .filter_map(|i| {
                signals.add(match i {
                    11 => &hole,
                    i if i % 5 < 3 => &row,
                    _ => &pause,
                })
            })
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
            assert_eq!(find(&row, |_| true), []);
        }
    }

    #[test]
    fn a_station_with_wide_fm_is_one_entry() {
        let step = 40.0;
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32 * 6.0 - 3.0
        };
        // Loud, quiet and silent, one of them close to a much stronger one.
        let all = [
            (97.0e6, 70e3, -60.0),
            (97.3e6, 80e3, -35.0),
            (97.5e6, 60e3, -47.0),
            (98.6e6, 2e3, -40.0),
        ];
        let level = |hz: f64, noise: f32| {
            let mut power = 10f32.powf(-10.0);
            for (middle, half, top) in all {
                let away = ((hz - middle) / half) as f32;
                // With holes between the tones.
                let hole = if ((hz / 1700.0) as u64).is_multiple_of(3) {
                    15.0
                } else {
                    0.0
                };
                power += 10f32.powf((top - 12.0 * away * away - hole) / 10.0);
            }
            10.0 * power.log10() + noise
        };
        let row = Row {
            low: 96.7e6,
            step,
            levels: (0..60_000)
                .map(|i| level(96.7e6 + step * f64::from(i), noise()))
                .collect(),
        };
        let mut found = find(&row, |_| true);
        found.sort_by(|a, b| a.frequency.total_cmp(&b.frequency));
        let places: Vec<_> = found.iter().map(|s| (s.frequency, s.mode)).collect();
        assert_eq!(places, all.map(|a| (a.0, Mode::Wfm)));
    }
}
