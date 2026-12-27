// SPDX-License-Identifier: MPL-2.0

//! The spots of the last hours, one for each station on a frequency.

use std::collections::VecDeque;

use crate::{Alarm, Spot, web::Report};

/// More are not kept, whatever their age. A cluster with skimmers sends several hundred a minute in a contest.
const MOST: usize = 4000;
/// Older ones are forgotten, in seconds.
const OLDEST: f64 = 2.0 * 3600.0;
/// Two spots of a station are the same if they are this close, in Hz. Skimmers do not agree on the last digit, and
/// people round to whole kHz.
const SAME: f64 = 1500.0;
/// The alarm does not ring again for the same station on the same band before this time, in seconds.
const QUIET: f64 = 1800.0;

#[derive(Default)]
pub struct Spots {
    /// The newest first.
    all: VecDeque<Spot>,
    /// Goes up with every change.
    version: u64,
    /// Callsign or what else was wanted, band and time of the alarms.
    rung: Vec<(String, Option<usize>, f64)>,
    /// Who heard the user, the newest first.
    pub heard_by: Vec<Report>,
}

impl Spots {
    /// Takes a new spot into the list. Returns whether the alarm rings for it.
    pub fn add(&mut self, spot: Spot, alarm: &Alarm, now: f64) -> bool {
        self.add_wanted(spot, alarm, None, now)
    }

    /// The same, but it also rings if the spot is wanted for something else, such as the name of a country. That rings
    /// once for all stations that are wanted for the same.
    pub fn add_wanted(
        &mut self,
        mut spot: Spot,
        alarm: &Alarm,
        wanted: Option<&str>,
        now: f64,
    ) -> bool {
        if now - spot.time > OLDEST {
            return false;
        }
        let same = |s: &Spot| s.call == spot.call && (s.frequency - spot.frequency).abs() <= SAME;
        if let Some(at) = self.all.iter().position(same) {
            if self.all[at].time > spot.time {
                return false;
            }
            // What another source knows about it stays.
            if let Some(old) = self.all.remove(at) {
                spot.reference = spot.reference.or(old.reference);
                if spot.place.is_empty() {
                    spot.place = old.place;
                }
                if spot.mode.is_empty() {
                    spot.mode = old.mode;
                }
            }
        }
        let rings = match (alarm.rings(&spot), wanted) {
            (Some(_), _) => self.may_ring(&spot.call, spot.band(), now),
            (None, Some(what)) => self.may_ring(what, None, now),
            (None, None) => false,
        };
        let at = self.all.partition_point(|s| s.time > spot.time);
        self.all.insert(at, spot);
        self.all.truncate(MOST);
        self.version += 1;
        rings
    }

    fn may_ring(&mut self, name: &str, band: Option<usize>, now: f64) -> bool {
        self.rung.retain(|r| now - r.2 < QUIET);
        if self.rung.iter().any(|r| r.0 == name && r.1 == band) {
            return false;
        }
        self.rung.push((name.into(), band, now));
        true
    }

    /// Forgets what is too old.
    pub fn forget(&mut self, now: f64) {
        let before = self.all.len();
        while self.all.back().is_some_and(|s| now - s.time > OLDEST) {
            self.all.pop_back();
        }
        if self.all.len() != before {
            self.version += 1;
        }
    }

    pub fn clear(&mut self) {
        self.all.clear();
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
        self.all.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Source, read_line};

    const NOW: f64 = 1_798_342_500.0;

    fn spot(text: &str) -> Spot {
        read_line(&format!("DX de {text}"), NOW).unwrap()
    }

    #[test]
    fn a_station_is_there_once() {
        let (mut spots, alarm) = (Spots::default(), Alarm::default());
        spots.add(spot("Q2XYZ: 14025.0 Q1ABC POTA DE-0001 0330Z"), &alarm, NOW);
        spots.add(spot("Q3XYZ: 14030.0 Q4ABC 0331Z"), &alarm, NOW);
        spots.add(spot("Q3XYZ-#: 14025.2 Q1ABC CW 0332Z"), &alarm, NOW);
        // Another band is another entry, and one that comes late changes nothing.
        spots.add(spot("Q3XYZ: 7010.0 Q1ABC 0329Z"), &alarm, NOW);
        spots.add(spot("Q3XYZ: 14025.0 Q1ABC 0320Z"), &alarm, NOW);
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
    }

    #[test]
    fn forgets_what_is_old() {
        let (mut spots, alarm) = (Spots::default(), Alarm::default());
        spots.add(spot("Q2XYZ: 14025.0 Q1ABC 0300Z"), &alarm, NOW);
        spots.add(spot("Q2XYZ: 14035.0 Q3ABC 0330Z"), &alarm, NOW);
        spots.add(spot("Q2XYZ: 14045.0 Q4ABC 0100Z"), &alarm, NOW);
        assert_eq!(spots.len(), 2);
        let version = spots.version();
        spots.forget(NOW + 6000.0);
        assert_eq!(spots.len(), 1);
        assert_ne!(spots.version(), version);
        for i in 0..MOST + 10 {
            spots.add(spot(&format!("Q2XYZ: 14025.0 Q{i}ABC 0335Z")), &alarm, NOW);
        }
        assert_eq!(spots.len(), MOST);
        spots.clear();
        assert!(spots.is_empty());
    }

    #[test]
    fn rings_once_for_a_band() {
        let (mut spots, alarm) = (Spots::default(), Alarm::read("Q1*"));
        let mut rings = |text: &str, later: f64| {
            let mut spot = spot(text);
            spot.time += later;
            spots.add(spot, &alarm, NOW + later)
        };
        assert!(rings("Q2XYZ: 14025.0 Q1ABC", 0.0));
        assert!(!rings("Q3XYZ: 14040.0 Q1ABC", 60.0));
        assert!(rings("Q3XYZ: 7010.0 Q1ABC", 60.0));
        assert!(!rings("Q3XYZ: 7010.0 Q3ABC", 60.0));
        assert!(rings("Q3XYZ: 14040.0 Q1ABC", 1900.0));
    }

    #[test]
    fn rings_once_for_what_else_is_wanted() {
        let (mut spots, alarm) = (Spots::default(), Alarm::read("Q3ABC"));
        let mut rings = |text: &str, wanted| spots.add_wanted(spot(text), &alarm, wanted, NOW);
        assert!(!rings("Q2XYZ: 14025.0 Q1ABC", None));
        assert!(rings("Q2XYZ: 14025.0 Q1ABC", Some("An island")));
        assert!(!rings("Q2XYZ: 7010.0 Q4ABC", Some("An island")));
        assert!(rings("Q2XYZ: 7010.0 Q3ABC", Some("An island")));
        assert!(rings("Q2XYZ: 7012.0 Q5ABC", Some("Another island")));
    }
}
