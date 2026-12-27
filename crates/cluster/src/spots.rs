// SPDX-License-Identifier: MPL-2.0

//! The spots of the last day, one for each station on a frequency.
//!
//! A skimmer misreads a callsign now and then, but seldom do two misread it in the same way. A spot is doubtful as long
//! as only skimmers reported the callsign on the band, and
//!
//! - only one of them did, or
//! - at least three times as many heard a callsign on the same frequency that differs in one letter.
//!
//! FT8 and FT4 are never doubtful, because they check what they decode.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Value, json};

use crate::{BANDS, Kind, Program, Source, Spot, is_call, web::Report};

/// More are not kept, whatever their age. A cluster with skimmers sends several hundred a minute in a contest.
const MOST: usize = 10_000;
/// Older ones are forgotten, in seconds.
const OLDEST: f64 = 24.0 * 3600.0;
/// Two spots of a station are the same if they are this close, in Hz. Skimmers do not agree on the last digit, and
/// people round to whole kHz.
const SAME: f64 = 1500.0;
/// Whoever reported a station within this time before the last report counts as one who hears it now, in seconds.
const LATELY: f64 = 1800.0;
/// So many who heard a station are remembered.
const HEARD: usize = 100;
/// Two skimmers mean the same signal if they are this close, in Hz.
const SIGNAL: i64 = 300;
/// A tuned receiver is on a spot if it is this close, in Hz.
const ON: i64 = 10;

/// The time in milliseconds, and a number that goes up with every spot. The greatest is the newest.
type Key = (i64, u64);

/// One who heard a station.
struct Heard {
    who: String,
    grid: String,
    time: f64,
    level: Option<i32>,
    frequency: f64,
    skimmer: bool,
}

struct Entry {
    spot: Spot,
    /// Each one once, with the last report.
    heard: Vec<Heard>,
    /// Somebody who is no skimmer reported it too.
    sure: bool,
}

#[derive(Default)]
pub struct Spots {
    all: BTreeMap<Key, Entry>,
    by_call: HashMap<String, Vec<Key>>,
    by_frequency: BTreeSet<(i64, Key)>,
    number: u64,
    /// Goes up with every change.
    version: u64,
    /// Who heard the user, the newest first.
    pub heard_by: Vec<Report>,
}

impl Spots {
    /// Takes a new spot into the list. Returns whether it is news: not too old, not older than what is known of the
    /// station there, and not the same report over another way.
    ///
    /// The list knows more than the single report, so an alarm should look at what [`Spots::get`] has afterwards.
    pub fn add(&mut self, mut spot: Spot, now: f64) -> bool {
        let numbers = spot.time.is_finite() && spot.frequency.is_finite();
        if !numbers || now - spot.time > OLDEST {
            return false;
        }
        // The clock of whoever sent it may be ahead.
        spot.time = spot.time.min(now);
        let mut entry = Entry::of(spot);
        let mut news = true;
        for key in self.same(&entry.spot.call, entry.spot.frequency) {
            let Some(old) = self.take(key) else { continue };
            news &= old.spot.time <= entry.spot.time && !entry.repeats(&old);
            entry = entry.merged(old);
        }
        let Some(key) = self.put(entry) else {
            return false;
        };
        self.judge(key);
        self.version += 1;
        news
    }

    /// The entries of a station near a frequency, the newest first.
    fn same(&self, call: &str, hz: f64) -> Vec<Key> {
        let keys = self.by_call.get(call).into_iter().flatten();
        let mut keys: Vec<Key> = keys
            .filter(|k| (self.all[k].spot.frequency - hz).abs() <= SAME)
            .copied()
            .collect();
        keys.sort_unstable_by(|a, b| b.cmp(a));
        keys
    }

    /// Returns `None` if the list is full of newer ones.
    fn put(&mut self, entry: Entry) -> Option<Key> {
        self.number += 1;
        let key = ((entry.spot.time * 1e3) as i64, self.number);
        self.by_frequency.insert((hertz(&entry.spot), key));
        match self.by_call.get_mut(&entry.spot.call) {
            Some(keys) => keys.push(key),
            None => {
                self.by_call.insert(entry.spot.call.clone(), vec![key]);
            }
        }
        self.all.insert(key, entry);
        while self.all.len() > MOST {
            let oldest = *self.all.first_key_value()?.0;
            self.take(oldest);
        }
        self.all.contains_key(&key).then_some(key)
    }

    fn take(&mut self, key: Key) -> Option<Entry> {
        let entry = self.all.remove(&key)?;
        self.by_frequency.remove(&(hertz(&entry.spot), key));
        if let Some(keys) = self.by_call.get_mut(&entry.spot.call) {
            keys.retain(|k| *k != key);
            if keys.is_empty() {
                self.by_call.remove(&entry.spot.call);
            }
        }
        Some(entry)
    }

    /// Finds out again what is doubtful, for a spot that has changed and all that it has to do with.
    fn judge(&mut self, key: Key) {
        let Some(entry) = self.all.get(&key) else {
            return;
        };
        let mut keys = self.on_band(&entry.spot);
        keys.extend(self.alike(&entry.spot));
        for key in keys {
            let doubtful = self.is_doubtful(&self.all[&key].spot);
            if let Some(entry) = self.all.get_mut(&key) {
                entry.spot.doubtful = doubtful;
            }
        }
    }

    fn is_doubtful(&self, spot: &Spot) -> bool {
        let keys = self.on_band(spot);
        if spot.kind() == Some(Kind::Ft) || keys.iter().any(|k| self.all[k].sure) {
            return false;
        }
        let heard = keys.iter().flat_map(|k| &self.all[k].heard);
        let many = heard.map(|h| h.who.as_str()).collect::<HashSet<_>>().len();
        let others = self.alike(spot).into_iter();
        let most = others.map(|k| self.all[&k].heard.len()).max().unwrap_or(0);
        many < 2 || most >= 3 * many
    }

    /// The same callsign on the band.
    fn on_band(&self, spot: &Spot) -> Vec<Key> {
        let keys = self.by_call.get(&spot.call).into_iter().flatten();
        let band = spot.band();
        keys.filter(|k| self.all[k].spot.band() == band)
            .copied()
            .collect()
    }

    /// Callsigns on the same frequency that differ in one letter.
    fn alike(&self, spot: &Spot) -> Vec<Key> {
        if spot.kind() == Some(Kind::Ft) {
            return Vec::new();
        }
        let hz = hertz(spot);
        let near = (hz - SIGNAL, (i64::MIN, 0))..=(hz + SIGNAL, (i64::MAX, u64::MAX));
        self.by_frequency
            .range(near)
            .map(|(_, key)| *key)
            .filter(|key| {
                let other = &self.all[key].spot;
                one_apart(&other.call, &spot.call) && other.kind() != Some(Kind::Ft)
            })
            .collect()
    }

    /// What is known of a station near a frequency.
    pub fn get(&self, call: &str, hz: f64) -> Option<&Spot> {
        let key = self.same(call, hz).into_iter().next()?;
        Some(&self.all[&key].spot)
    }

    /// Takes a station near a frequency out of the list. Returns whether it was there.
    pub fn remove(&mut self, call: &str, hz: f64) -> bool {
        let keys = self.same(call, hz);
        for key in &keys {
            self.take(*key);
        }
        self.version += u64::from(!keys.is_empty());
        !keys.is_empty()
    }

    /// Everywhere a station was, the newest first.
    pub fn of(&self, call: &str) -> Vec<&Spot> {
        let mut keys = self.by_call.get(call).cloned().unwrap_or_default();
        keys.sort_unstable_by(|a, b| b.cmp(a));
        keys.iter().map(|k| &self.all[k].spot).collect()
    }

    /// The skimmers that heard a station, also as DL/Q1ABC/P, the newest first.
    pub fn who_hears(&self, call: &str) -> Vec<Report> {
        let call = call.trim().to_ascii_uppercase();
        let mine = |s: &Spot| s.call == call || s.call.split('/').any(|part| part == call);
        let entries = self.all.values().filter(|e| mine(&e.spot));
        let mut reports: Vec<Report> = entries
            .flat_map(|e| (e.heard.iter().filter(|h| h.skimmer)).map(|h| h.report(&e.spot)))
            .collect();
        reports.sort_by(|a, b| b.time.total_cmp(&a.time));
        reports
    }

    /// How many stations there are on each of the [`BANDS`], among the last ones that are not older than a moment.
    /// The logbook of the user does not count.
    pub fn per_band(&self, last: usize, since: f64) -> [usize; BANDS.len()] {
        let mut bands = [0; BANDS.len()];
        let newest = self.iter().filter(|s| s.source != Source::Own);
        for band in newest
            .take_while(|s| s.time >= since)
            .take(last)
            .filter_map(Spot::band)
        {
            bands[band] += 1;
        }
        bands
    }

    /// The nearest spot above or below a frequency, in Hz, that fits.
    pub fn next(&self, from: f64, up: bool, fits: impl Fn(&Spot) -> bool) -> Option<&Spot> {
        let from = from.round() as i64;
        let spot = |(_, key): &(i64, Key)| &self.all[key].spot;
        let newest = (i64::MAX, u64::MAX);
        if up {
            let above = self.by_frequency.range((from + ON, newest)..);
            let mut above = above.filter(|e| fits(spot(e))).peekable();
            let hz = above.peek()?.0;
            // Among several on the same frequency the newest is the last.
            above.take_while(|e| e.0 == hz).last().map(spot)
        } else {
            let mut below = self.by_frequency.range(..(from - ON, (i64::MIN, 0))).rev();
            below.find(|e| fits(spot(e))).map(spot)
        }
    }

    /// Who is at a frequency, if somebody is that close: the nearest, and one that is not doubtful before others.
    pub fn at(&self, hz: f64, within: f64) -> Option<&Spot> {
        let (from, to) = ((hz - within).floor() as i64, (hz + within).ceil() as i64);
        if from > to {
            return None;
        }
        self.by_frequency
            .range((from, (i64::MIN, 0))..=(to, (i64::MAX, u64::MAX)))
            .rev()
            .map(|(_, key)| &self.all[key].spot)
            .filter(|s| (s.frequency - hz).abs() <= within)
            .min_by(|a, b| {
                let apart = |s: &Spot| (s.frequency - hz).abs();
                (a.doubtful.cmp(&b.doubtful)).then(apart(a).total_cmp(&apart(b)))
            })
    }

    /// Forgets what is too old.
    pub fn forget(&mut self, now: f64) {
        while let Some((key, entry)) = self.all.first_key_value() {
            if now - entry.spot.time <= OLDEST {
                break;
            }
            let key = *key;
            self.take(key);
            self.version += 1;
        }
    }

    pub fn clear(&mut self) {
        self.all.clear();
        self.by_call.clear();
        self.by_frequency.clear();
        self.heard_by.clear();
        self.version += 1;
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// The newest first.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Spot> {
        self.all.values().rev().map(|e| &e.spot)
    }

    /// All spots for a file, one JSON object on a line, the oldest first.
    pub fn write(&self) -> String {
        let lines = self.all.values().map(|e| e.write().to_string() + "\n");
        lines.collect()
    }

    /// Reads such a file. Lines that are damaged or too old are left out.
    pub fn read(text: &str, now: f64) -> Self {
        let mut spots = Self::default();
        let lines = text.lines().filter_map(|l| serde_json::from_str(l).ok());
        for entry in lines.filter_map(|value| Entry::read(&value)) {
            if (0.0..=OLDEST).contains(&(now - entry.spot.time)) {
                spots.put(entry);
            }
        }
        spots.version = 1;
        spots
    }
}

impl Entry {
    fn of(spot: Spot) -> Self {
        let mut entry = Self {
            heard: Vec::new(),
            sure: spot.source != Source::Skimmer,
            spot,
        };
        let spot = &entry.spot;
        if !spot.spotter.is_empty() && spot.source != Source::Own {
            entry.heard.push(Heard {
                who: spot.spotter.clone(),
                grid: spot.spotter_grid.clone(),
                time: spot.time,
                level: spot.level,
                frequency: spot.frequency,
                skimmer: spot.source == Source::Skimmer,
            });
        }
        entry.count();
        entry
    }

    /// Whether everything in this one was in the other.
    fn repeats(&self, old: &Self) -> bool {
        let known = |h: &Heard| old.heard.iter().any(|o| o.who == h.who && o.time == h.time);
        !self.heard.is_empty() && self.heard.iter().all(known)
    }

    /// The newer one of two spots of a station, with what only the other one knows.
    fn merged(self, other: Self) -> Self {
        let (mut new, old) = match self.spot.time >= other.spot.time {
            true => (self, other),
            false => (other, self),
        };
        let spot = &mut new.spot;
        // The line, the comment and the place of the spotter stay with the report they belong to.
        let moved = spot.reference.is_some() && spot.reference != old.spot.reference;
        if !moved {
            spot.reference = old.spot.reference;
            for (new, old) in [
                (&mut spot.place, old.spot.place),
                (&mut spot.grid, old.spot.grid),
            ] {
                if new.is_empty() {
                    *new = old;
                }
            }
        }
        if spot.mode.is_empty() {
            spot.mode = old.spot.mode;
        }
        if spot.time - old.spot.time <= LATELY {
            spot.qsx = spot.qsx.or(old.spot.qsx);
        }
        new.sure |= old.sure;
        for heard in old.heard {
            match new.heard.iter_mut().find(|h| h.who == heard.who) {
                Some(known) if known.time < heard.time => *known = heard,
                Some(_) => {}
                None => new.heard.push(heard),
            }
        }
        if new.heard.len() > HEARD {
            new.heard.sort_by(|a, b| b.time.total_cmp(&a.time));
            new.heard.truncate(HEARD);
        }
        new.count();
        new
    }

    fn count(&mut self) {
        let time = self.spot.time;
        let lately = self.heard.iter().filter(|h| time - h.time <= LATELY);
        self.spot.spotters = lately.count() as u16;
    }

    fn write(&self) -> Value {
        let spot = &self.spot;
        let mut all = json!({
            "call": spot.call,
            "hz": spot.frequency,
            "time": spot.time,
            "source": spot.source.label(),
        });
        for (name, text) in [
            ("mode", &spot.mode),
            ("spotter", &spot.spotter),
            ("comment", &spot.comment),
            ("place", &spot.place),
            ("grid", &spot.grid),
            ("spotter_grid", &spot.spotter_grid),
            ("raw", &spot.raw),
        ] {
            if !text.is_empty() {
                all[name] = json!(text);
            }
        }
        if let Some((program, name)) = &spot.reference {
            all["program"] = json!(program.label());
            all["reference"] = json!(name);
        }
        if let Some(qsx) = spot.qsx {
            all["qsx"] = json!(qsx);
        }
        if let Some(level) = spot.level {
            all["level"] = json!(level);
        }
        if spot.doubtful {
            all["doubtful"] = json!(true);
        }
        if self.sure {
            all["sure"] = json!(true);
        }
        let heard = self.heard.iter();
        all["heard"] = heard
            .map(|h| json!([h.who, h.time, h.frequency, h.skimmer, h.level, h.grid]))
            .collect();
        all
    }

    fn read(all: &Value) -> Option<Self> {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        let whole = |value: &Value| value.as_i64().and_then(|l| i32::try_from(l).ok());
        let hz = |value: &Value| value.as_f64().filter(|hz| (1e5..=300e9).contains(hz));
        let source = all["source"].as_str()?;
        let reference = || {
            let program = Program::ALL
                .into_iter()
                .find(|p| all["program"] == p.label())?;
            Some((program, all["reference"].as_str()?.to_string()))
        };
        let spot = Spot {
            call: text(&all["call"]),
            frequency: hz(&all["hz"])?,
            mode: text(&all["mode"]),
            spotter: text(&all["spotter"]),
            comment: text(&all["comment"]),
            time: all["time"].as_f64()?,
            source: Source::ALL.into_iter().find(|s| s.label() == source)?,
            reference: reference(),
            place: text(&all["place"]),
            grid: text(&all["grid"]),
            spotter_grid: text(&all["spotter_grid"]),
            qsx: hz(&all["qsx"]),
            raw: text(&all["raw"]),
            level: whole(&all["level"]),
            doubtful: all["doubtful"] == true,
            ..Spot::default()
        };
        let heard = all["heard"].as_array().into_iter().flatten();
        let mut entry = Self {
            heard: heard
                .take(HEARD)
                .filter_map(|h| {
                    Some(Heard {
                        who: h[0].as_str()?.into(),
                        time: h[1].as_f64()?,
                        frequency: h[2].as_f64()?,
                        skimmer: h[3] == true,
                        level: whole(&h[4]),
                        grid: text(&h[5]),
                    })
                })
                .collect(),
            sure: all["sure"] == true,
            spot,
        };
        entry.count();
        is_call(&entry.spot.call).then_some(entry)
    }
}

impl Heard {
    fn report(&self, spot: &Spot) -> Report {
        Report {
            sender: spot.call.clone(),
            sender_grid: spot.grid.clone(),
            receiver: self.who.clone(),
            receiver_grid: self.grid.clone(),
            frequency: self.frequency,
            mode: spot.mode.clone(),
            time: self.time,
            level: self.level,
        }
    }
}

fn hertz(spot: &Spot) -> i64 {
    spot.frequency.round() as i64
}

/// Whether one letter is changed, missing or too much.
fn one_apart(a: &str, b: &str) -> bool {
    let (a, b) = match a.len() <= b.len() {
        true => (a.as_bytes(), b.as_bytes()),
        false => (b.as_bytes(), a.as_bytes()),
    };
    let start = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    match b.len() - a.len() {
        0 => start < a.len() && a[start + 1..] == b[start + 1..],
        1 => a[start..] == b[start + 1..],
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read_line;

    const NOW: f64 = 1_798_342_500.0;

    fn spot(text: &str) -> Spot {
        read_line(&format!("DX de {text}"), NOW).unwrap()
    }

    fn spots(all: &[&str]) -> Spots {
        let mut spots = Spots::default();
        for text in all {
            spots.add(spot(text), NOW);
        }
        spots
    }

    #[test]
    fn a_station_is_there_once() {
        let mut spots = Spots::default();
        let mut add = |text: &str| spots.add(spot(text), NOW);
        assert!(add("Q2XYZ: 14025.0 Q1ABC POTA DE-0001 0330Z"));
        assert!(add("Q3XYZ: 14030.0 Q4ABC 0331Z"));
        assert!(add("Q3XYZ-#: 14025.2 Q1ABC CW 0332Z"));
        // Another band is another entry, and one that comes late or over another way is no news.
        assert!(add("Q3XYZ: 7010.0 Q1ABC 0329Z"));
        assert!(!add("Q3XYZ: 14025.0 Q1ABC 0320Z"));
        assert!(!add("Q3XYZ-#: 14025.2 Q1ABC CW 0332Z"));
        let all: Vec<_> = spots.iter().map(|s| (&*s.call, s.frequency)).collect();
        assert_eq!(
            all,
            [
                ("Q1ABC", 14_025_200.0),
                ("Q4ABC", 14.03e6),
                ("Q1ABC", 7.01e6)
            ]
        );
        let first = spots.iter().next().unwrap();
        assert_eq!(first.source, Source::Skimmer);
        assert_eq!(first.reference.as_ref().unwrap().1, "DE-0001");
        assert_eq!((first.spotters, first.doubtful), (3, false));
    }

    #[test]
    fn keeps_what_the_other_spot_knew() {
        let mut spots = Spots::default();
        let old = Spot {
            grid: "JO40".into(),
            place: "Made-up Forest".into(),
            qsx: Some(14.027e6),
            raw: "the old line".into(),
            spotter_grid: "KN41".into(),
            ..spot("Q2XYZ: 14025.0 Q1ABC DE-0001 0330Z")
        };
        spots.add(old, NOW);
        spots.add(spot("Q3XYZ: 14025.0 Q1ABC loud 0332Z"), NOW);
        let known = spots.get("Q1ABC", 14.025e6).unwrap();
        assert_eq!(
            (&*known.grid, &*known.place, known.qsx),
            ("JO40", "Made-up Forest", Some(14.027e6))
        );
        // These belong to the report.
        assert_eq!((&*known.spotter, &*known.comment), ("Q3XYZ", "loud"));
        assert_ne!(known.raw, "the old line");
        assert_eq!(known.spotter_grid, "");
        // In another park the old place is wrong, and after a while nobody knows where the station listens.
        let mut moved = spot("Q3XYZ: 14025.0 Q1ABC DE-0002 0332Z");
        moved.time += 7200.0;
        spots.add(moved, NOW + 7200.0);
        let known = spots.get("Q1ABC", 14.025e6).unwrap();
        assert_eq!((&*known.grid, &*known.place, known.qsx), ("", "", None));
        assert_eq!(known.spotters, 1);
    }

    #[test]
    fn forgets_what_is_old() {
        let mut spots = Spots::default();
        let mut add = |text: &str, ago: f64| {
            let mut spot = spot(text);
            spot.time = NOW - ago;
            spots.add(spot, NOW)
        };
        assert!(add("Q2XYZ: 14025.0 Q1ABC", 23.0 * 3600.0));
        assert!(add("Q2XYZ: 14035.0 Q3ABC", 0.0));
        assert!(!add("Q2XYZ: 14045.0 Q4ABC", 25.0 * 3600.0));
        assert!(!add("Q2XYZ: 14045.0 Q4ABC", f64::NAN));
        // A clock that is ahead.
        assert!(add("Q2XYZ: 14045.0 Q5ABC", -3600.0));
        assert_eq!(spots.iter().next().unwrap().time, NOW);
        assert_eq!(spots.len(), 3);
        let version = spots.version();
        spots.forget(NOW + 2.0 * 3600.0);
        assert_eq!(spots.len(), 2);
        assert_ne!(spots.version(), version);
        assert!(spots.of("Q1ABC").is_empty());
        spots.clear();
        assert!(spots.is_empty() && spots.at(14.035e6, 1e3).is_none());
    }

    #[test]
    fn ten_thousand_are_no_trouble() {
        let make = |i: usize| Spot {
            call: format!("Q{}{}ABC", i % 10, i),
            frequency: 14e6 + (i % 3500) as f64 * 100.0,
            mode: "CW".into(),
            spotter: format!("Q{}XYZ-#", i % 200),
            source: Source::Skimmer,
            time: NOW - 20_000.0 + i as f64,
            ..Spot::default()
        };
        let mut spots = Spots::default();
        let start = std::time::Instant::now();
        for i in 0..MOST {
            assert!(spots.add(make(i), NOW));
        }
        let first = start.elapsed();
        for i in MOST..MOST * 2 {
            assert!(spots.add(make(i), NOW));
        }
        println!("{first:?} for the first, {:?} for all", start.elapsed());
        assert_eq!(spots.len(), MOST);
        assert_eq!(spots.by_frequency.len(), MOST);
        assert_eq!(spots.by_call.len(), MOST);
        assert_eq!(spots.iter().next_back().unwrap().time, NOW - 10_000.0);
        // Full of newer ones.
        assert!(!spots.add(make(0), NOW));
        // It takes well under a second; a busy machine gets much more.
        assert!(start.elapsed().as_secs() < 20);
    }

    #[test]
    fn doubts_a_lone_skimmer() {
        let doubtful = |all: &[&str]| spots(all).iter().next_back().unwrap().doubtful;
        let lone = "Q2XYZ-#: 14025.0 Q1ABC CW 0330Z";
        assert!(doubtful(&[lone]));
        assert!(doubtful(&[lone, "Q2XYZ-#: 14025.1 Q1ABC CW 0331Z"]));
        assert!(!doubtful(&[lone, "Q3XYZ-#: 14025.1 Q1ABC CW 0331Z"]));
        assert!(!doubtful(&[lone, "Q3XYZ: 14025.0 Q1ABC 0331Z"]));
        // Another frequency on the band is as good, another band is not.
        assert!(!doubtful(&[lone, "Q3XYZ-#: 14035.0 Q1ABC CW 0331Z"]));
        assert!(doubtful(&[lone, "Q3XYZ-#: 7025.0 Q1ABC CW 0331Z"]));
        assert!(!doubtful(&["Q2XYZ: 14025.0 Q1ABC 0330Z"]));
        assert!(!doubtful(&["Q2XYZ-#: 14074.0 Q1ABC FT8 0330Z"]));
    }

    #[test]
    fn doubts_a_callsign_that_most_read_differently() {
        let mut spots = spots(&[
            "Q2XYZ-#: 14025.0 Q1ABC CW 0330Z",
            "Q3XYZ-#: 14025.0 Q1ABC CW 0330Z",
        ]);
        let doubtful = |spots: &Spots, call| spots.of(call)[0].doubtful;
        for i in 0..6 {
            assert!(!doubtful(&spots, "Q1ABC"), "{i}");
            let right = spot(&format!("Q{i}ZZZ-#: 14025.1 Q1ABD CW 0331Z"));
            spots.add(right, NOW);
        }
        assert!(doubtful(&spots, "Q1ABC"));
        assert!(!doubtful(&spots, "Q1ABD"));
        // A person is believed.
        spots.add(spot("Q9XYZ: 14025.0 Q1ABC 0332Z"), NOW);
        assert!(!doubtful(&spots, "Q1ABC"));
    }

    #[test]
    fn callsigns_differ_in_one_letter() {
        for (a, b, apart) in [
            ("Q1ABC", "Q1ABD", true),
            ("Q1ABC", "Q2ABC", true),
            ("Q1ABC", "Q1AB", true),
            ("1ABC", "Q1ABC", true),
            ("Q1ABC", "Q1ABBC", true),
            ("Q1ABC", "Q1ABC", false),
            ("Q1ABC", "Q2ABD", false),
            ("Q1ABC", "Q1ABC/P", false),
            ("Q1ABC", "Q1ACB", false),
        ] {
            assert_eq!(one_apart(a, b), apart, "{a} {b}");
            assert_eq!(one_apart(b, a), apart, "{b} {a}");
        }
    }

    #[test]
    fn one_can_be_removed() {
        let mut spots = spots(&[
            "Q2XYZ: 14025.0 Q1ABC 0330Z",
            "Q2XYZ: 7025.0 Q1ABC 0334Z",
            "Q2XYZ: 3525.0 Q1ABC 0332Z",
            "Q2XYZ: 14025.0 Q3ABC 0330Z",
        ]);
        let bands: Vec<_> = spots.of("Q1ABC").iter().map(|s| s.band_name()).collect();
        assert_eq!(bands, ["40 m", "80 m", "20 m"]);
        let version = spots.version();
        assert!(spots.remove("Q1ABC", 14.025e6));
        assert!(!spots.remove("Q1ABC", 14.025e6));
        assert_eq!((spots.version(), spots.len()), (version + 1, 3));
        assert!(spots.get("Q1ABC", 14.025e6).is_none());
        assert_eq!(spots.at(14.025e6, 0.0).unwrap().call, "Q3ABC");
    }

    #[test]
    fn counts_what_is_on_a_band() {
        let mut spots = spots(&[
            "Q2XYZ: 14025.0 Q1ABC 0300Z",
            "Q2XYZ: 14035.0 Q3ABC 0320Z",
            "Q2XYZ: 7025.0 Q1ABC 0325Z",
            "Q2XYZ: 100000.0 Q1ABC 0326Z",
        ]);
        let own = Spot {
            source: Source::Own,
            ..spot("Q2XYZ: 7035.0 Q7ABC 0335Z")
        };
        spots.add(own, NOW);
        let count = |last, since| {
            let bands = spots.per_band(last, since);
            let on = |name| bands[BANDS.iter().position(|b| b.name == name).unwrap()];
            (on("20 m"), on("40 m"), bands.iter().sum::<usize>())
        };
        assert_eq!(count(2000, 0.0), (2, 1, 3));
        assert_eq!(count(2000, NOW - 1000.0), (1, 1, 2));
        assert_eq!(count(2, 0.0), (0, 1, 1));
    }

    #[test]
    fn goes_from_one_to_the_next() {
        let spots = spots(&[
            "Q2XYZ: 14025.0 Q1ABC 0330Z",
            "Q2XYZ: 14030.0 Q3ABC 0330Z",
            "Q2XYZ: 14030.0 Q4ABC 0331Z",
            "Q2XYZ: 14035.0 Q5ABC 0331Z",
        ]);
        let next = |hz, up| spots.next(hz, up, |_| true).map(|s| &*s.call);
        assert_eq!(next(14e6, true), Some("Q1ABC"));
        assert_eq!(next(14.025e6, true), Some("Q4ABC"));
        assert_eq!(next(14.030002e6, true), Some("Q5ABC"));
        assert_eq!(next(14.035e6, true), None);
        assert_eq!(next(14.035e6, false), Some("Q4ABC"));
        assert_eq!(next(14.03e6, false), Some("Q1ABC"));
        assert_eq!(next(14.025e6, false), None);
        let some = spots.next(14.025e6, true, |s| s.call == "Q3ABC");
        assert_eq!(some.unwrap().call, "Q3ABC");
    }

    #[test]
    fn knows_who_is_at_a_frequency() {
        let spots = spots(&[
            "Q2XYZ: 14025.0 Q1ABC 0330Z",
            "Q2XYZ: 14025.4 Q3ABC 0330Z",
            "Q2XYZ-#: 14025.2 Q9ZZZ CW 0330Z",
        ]);
        let at = |hz, within| spots.at(hz, within).map(|s| &*s.call);
        assert_eq!(at(14.0251e6, 200.0), Some("Q1ABC"));
        assert_eq!(at(14.0253e6, 200.0), Some("Q3ABC"));
        assert_eq!(at(14.0252e6, 100.0), Some("Q9ZZZ"));
        assert_eq!(at(14.026e6, 200.0), None);
        assert_eq!((at(f64::NAN, 200.0), at(14.025e6, -1.0)), (None, None));
    }

    #[test]
    fn knows_which_skimmers_hear_somebody() {
        let spots = spots(&[
            "Q2XYZ-#: 14025.0 Q1ABC CW 24 dB 0330Z KN41",
            "Q3XYZ-#: 14025.1 Q1ABC CW 12 dB 0331Z",
            "Q4XYZ: 14025.0 Q1ABC 0332Z",
            "Q2XYZ-#: 7025.0 DL/Q1ABC/P CW 9 dB 0333Z",
            "Q2XYZ-#: 7025.0 Q1ABCD CW 9 dB 0333Z",
        ]);
        let reports = spots.who_hears(" q1abc");
        let all: Vec<_> = reports.iter().map(|r| (&*r.receiver, r.level)).collect();
        assert_eq!(
            all,
            [
                ("Q2XYZ-#", Some(9)),
                ("Q3XYZ-#", Some(12)),
                ("Q2XYZ-#", Some(24))
            ]
        );
        assert_eq!(reports[2].receiver_grid, "KN41");
        assert_eq!(reports[2].frequency, 14.025e6);
        assert_eq!(reports[0].sender, "DL/Q1ABC/P");
    }

    #[test]
    fn survives_a_restart() {
        let mut before = spots(&[
            "Q2XYZ-#: 14025.0 Q1ABC CW 24 dB 0330Z KN41",
            "Q3XYZ-#: 14025.0 Q1ABC CW 0331Z",
            "Q2XYZ-#: 14035.0 Q3ABC CW 0331Z",
            "Q4XYZ: 7025.0 Q4ABC \"ä\" DE-0001 0332Z",
        ]);
        before.add(
            Spot {
                source: Source::Own,
                qsx: Some(7.2e6),
                grid: "JO40".into(),
                place: "Forest".into(),
                raw: "line".into(),
                ..spot("Q4XYZ: 7035.0 Q5ABC 0333Z")
            },
            NOW,
        );
        let text = before.write();
        assert_eq!(text.lines().count(), 4);
        let mut after = Spots::read(&text, NOW);
        assert!(before.iter().eq(after.iter()));
        assert_eq!(after.who_hears("Q1ABC"), before.who_hears("Q1ABC"));
        // It goes on as if nothing had happened.
        assert!(!after.add(spot("Q3XYZ-#: 14025.0 Q1ABC CW 0331Z"), NOW));
        assert_eq!(after.of("Q1ABC")[0].spotters, 2);
        assert_eq!(Spots::read(&text, NOW + 25.0 * 3600.0).len(), 0);
    }

    #[test]
    fn leaves_out_damaged_lines() {
        let good = spots(&["Q2XYZ: 14025.0 Q1ABC 0330Z"]).write();
        let text = [
            &good[..20],
            "",
            "{}",
            "[]",
            "null",
            &good.replace("Q1ABC", "nobody"),
            &good.replace("Cluster", "Moon"),
            &good.replace("14025000.0", "\"high\""),
            &good.replace("14025000.0", "1e300"),
            &good.replace("[[", "[7, [], [null], ["),
        ]
        .join("\n");
        let spots = Spots::read(&text, NOW);
        assert_eq!(spots.len(), 1, "{text}");
        assert_eq!(spots.iter().next().unwrap().spotters, 1);
    }
}
