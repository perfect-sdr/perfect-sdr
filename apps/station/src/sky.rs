// SPDX-License-Identifier: MPL-2.0

//! The satellites that the station records: their orbits, when they pass, and how their signals shift.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use perfect_sdr_orbit::{Location, Orbit, passes};
use perfect_sdr_orbit_data::{self as data, Download};
use perfect_sdr_remote::{Plan, When};

/// Orbits change a little all the time, and are loaded again when they are this old, in seconds.
const OLD: f64 = 86_400.0;
/// Time between two tries to load one.
const AGAIN: Duration = Duration::from_secs(3 * 3600);
/// So often the passes are worked out again.
const REFRESH: Duration = Duration::from_secs(600);
/// How far ahead, in seconds.
const AHEAD: f64 = 3.0 * 86_400.0;

/// A satellite and who listens to it.
#[derive(Clone)]
pub struct Flight {
    orbit: Arc<Orbit>,
    place: Location,
}

impl fmt::Debug for Flight {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Flight of {} over {:?}", self.orbit.number, self.place)
    }
}

/// Newer elements of the same satellite do not make it another flight.
impl PartialEq for Flight {
    fn eq(&self, other: &Self) -> bool {
        (self.orbit.number, self.place) == (other.orbit.number, other.place)
    }
}

impl Flight {
    /// How much higher a signal of this frequency arrives at the moment, in Hz.
    pub fn shift(&self, frequency: f64) -> f64 {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let at = self.orbit.at(now.unwrap_or_default().as_secs_f64());
        at.map_or(0.0, |p| p.seen_from(&self.place).doppler(frequency))
    }
}

fn location([latitude, longitude, height]: [f64; 3]) -> Location {
    Location {
        latitude,
        longitude,
        height,
    }
}

pub struct Sky {
    /// Where the orbits are kept.
    folder: PathBuf,
    /// With the time each was loaded.
    orbits: HashMap<u64, (Arc<Orbit>, f64)>,
    download: Option<Download>,
    tried: Option<Instant>,
    /// When the passes were worked out last, and for which plans.
    looked: Option<(Instant, Vec<u64>)>,
}

impl Sky {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            orbits: HashMap::new(),
            download: None,
            tried: None,
            looked: None,
        }
    }

    /// Takes the orbit that an app knows, for a station without internet.
    pub fn learn(&mut self, number: u64, text: &str) {
        let is_known = data::read(&self.folder, number).is_some();
        if is_known || data::pick(text, number).is_none() {
            return;
        }
        let kept = std::fs::create_dir_all(&self.folder)
            .map_err(|e| e.to_string())
            .and_then(|()| data::keep(&self.folder, &format!("{number}.csv"), text));
        if let Err(e) = kept {
            log::warn!("The orbit of a satellite cannot be kept: {e}");
        }
    }

    pub fn flight(&self, plan: &Plan) -> Option<Flight> {
        let When::Passes {
            satellite, place, ..
        } = &plan.when
        else {
            return None;
        };
        Some(Flight {
            orbit: self.orbits.get(satellite)?.0.clone(),
            place: location(*place),
        })
    }

    /// Why nothing of this plan comes, if so.
    pub fn problem(&self, plan: &Plan) -> Option<&'static str> {
        let When::Passes {
            satellite, coming, ..
        } = &plan.when
        else {
            return None;
        };
        match self.orbits.get(satellite) {
            None if self.download.is_some() => Some("Loading the orbit"),
            None => Some("The orbit is not known. The station needs the internet once"),
            Some((orbit, _)) if orbit.stationary => Some("This satellite is always in the sky"),
            Some(_) if coming.is_empty() => Some("No pass in the next days"),
            Some(_) => None,
        }
    }

    /// Keeps the orbits young and works out the next passes. Runs once a second.
    pub fn follow(&mut self, plans: &mut [Plan], now: f64) {
        let mut wanted: Vec<u64> = (plans.iter())
            .filter_map(|p| match p.when {
                When::Passes { satellite, .. } => Some(satellite),
                _ => None,
            })
            .collect();
        if wanted.is_empty() {
            return;
        }
        wanted.sort_unstable();
        wanted.dedup();
        if let Some(result) = self.download.as_ref().and_then(Download::finished) {
            if let Err(e) = result {
                log::warn!("Orbits of satellites: {e}");
            }
            self.download = None;
            self.looked = None;
        }
        let ids: Vec<u64> = plans.iter().map(|p| p.id).collect();
        let is_fresh = |(at, known): &(Instant, Vec<u64>)| at.elapsed() < REFRESH && *known == ids;
        if self.looked.as_ref().is_some_and(is_fresh) {
            return;
        }
        self.looked = Some((Instant::now(), ids));
        let mut old = Vec::new();
        for number in wanted {
            if let Some((orbit, loaded)) = data::read(&self.folder, number) {
                self.orbits.insert(number, (Arc::new(orbit), loaded));
            }
            // The clock may have been wrong when it was loaded.
            let is_old = |o: &(_, f64)| (now - o.1).abs() > OLD;
            if self.orbits.get(&number).is_none_or(is_old) {
                old.push(number);
            }
        }
        let is_missing = old.iter().any(|n| !self.orbits.contains_key(n));
        let pause = if is_missing { REFRESH } else { AGAIN };
        let may_try = self.tried.is_none_or(|t| t.elapsed() > pause);
        if !old.is_empty() && self.download.is_none() && may_try {
            self.tried = Some(Instant::now());
            let agent = data::agent(env!("CARGO_PKG_VERSION"), ureq::Proxy::try_from_env());
            self.download = Some(Download::start(agent, Some(self.folder.clone()), old));
        }
        for plan in plans {
            let When::Passes {
                satellite,
                place,
                lowest,
                coming,
            } = &mut plan.when
            else {
                continue;
            };
            if let Some((orbit, _)) = self.orbits.get(satellite) {
                let all = passes(orbit, &location(*place), now, now + AHEAD);
                let high = all.iter().filter(|p| p.highest >= *lowest);
                *coming = high.map(|p| (p.rise, p.set)).collect();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_a_satellite() {
        let orbit = Orbit::from_tle(
            "ISS (ZARYA)",
            "1 25544U 98067A   26357.25255720  .00004839  00000-0  92815-4 0  9994",
            "2 25544  51.6325  84.3206 0006709 158.3556 201.7718 15.49963127601068",
        );
        let flight = Flight {
            orbit: Arc::new(orbit.unwrap()),
            place: location([40.5, 29.0, 0.0]),
        };
        // It is never faster than 8 km/s.
        assert!(flight.shift(145.8e6).abs() < 4_000.0);
        let (low, high) = (flight.shift(145.8e6), flight.shift(437.4e6));
        assert!((high / 3.0 - low).abs() < 20.0, "{low} {high}");
    }
}
