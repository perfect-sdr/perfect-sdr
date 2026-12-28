// SPDX-License-Identifier: MPL-2.0

//! What is listened to on the public page and when, never by whom. Kept for a few weeks.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

/// So many days are kept, and so many are added up for the owner.
const DAYS: usize = 60;
const SHOWN: usize = 30;
/// Different names of each kind in a day. What was heard least is left out.
const MOST: usize = 300;
/// Names of each kind that are told.
const TOLD: usize = 12;
/// Frequencies are counted in steps of so many Hz.
const STEP: f64 = 500.0;
/// People who hear the same station are not tuned to exactly the same frequency.
const NEAR: f64 = 1_000.0;
const DAY: f64 = 86_400.0;

/// What one listener heard in the last moments.
pub struct Heard<'a> {
    pub seconds: f64,
    pub band: &'a str,
    /// In Hz, with the mode.
    pub tuned: Option<(f64, &'a str)>,
    /// The website they came through.
    pub site: Option<&'a str>,
    /// Two letters, if the service in front of the page knows it.
    pub country: Option<&'a str>,
}

/// Seconds for each name.
type Sums = BTreeMap<String, f64>;

/// The kinds, as they are written down.
const KINDS: [&str; 4] = ["bands", "spots", "sites", "countries"];

#[derive(Clone, Debug, Default, PartialEq)]
struct Day {
    /// Days since 1970, in UTC.
    day: u64,
    hours: [f64; 24],
    sums: [Sums; 4],
}

impl Day {
    fn read(value: &Value) -> Option<Self> {
        let mut hours = [0.0; 24];
        let told = value["hours"].as_array()?;
        for (hour, told) in hours.iter_mut().zip(told) {
            *hour = told.as_f64()?;
        }
        let sums = KINDS.map(|kind| {
            let all = value[kind].as_object().into_iter().flatten();
            all.filter_map(|(name, s)| Some((name.clone(), s.as_f64()?)))
                .collect()
        });
        Some(Self {
            day: value["day"].as_u64()?,
            hours,
            sums,
        })
    }

    fn json(&self) -> Value {
        let mut told = json!({"day": self.day, "hours": self.hours.map(f64::round)});
        for (kind, sums) in KINDS.iter().zip(&self.sums) {
            let sums = sums
                .iter()
                .map(|(name, s)| (name.clone(), json!(s.round())));
            told[kind] = Value::Object(sums.collect::<Map<_, _>>());
        }
        told
    }
}

/// The strongest first.
fn sorted(sums: Sums) -> Vec<(String, f64)> {
    let mut all: Vec<_> = sums.into_iter().collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all
}

#[derive(Default)]
pub struct Statistics(Vec<Day>);

impl Statistics {
    pub fn read(value: &Value) -> Self {
        let days = value.as_array().into_iter().flatten();
        Self(days.filter_map(Day::read).collect())
    }

    /// As it is written down.
    pub fn days(&self) -> Value {
        self.0.iter().map(Day::json).collect()
    }

    /// `now` is in seconds since 1970.
    pub fn add(&mut self, now: f64, heard: &Heard) {
        let day = (now / DAY) as u64;
        if self.0.last().is_none_or(|d| d.day != day) {
            self.0.push(Day {
                day,
                ..Default::default()
            });
            let old = self.0.len().saturating_sub(DAYS);
            self.0.drain(..old);
        }
        let last = self.0.len() - 1;
        let today = &mut self.0[last];
        today.hours[(now % DAY / 3600.0) as usize % 24] += heard.seconds;
        let spot = heard.tuned.map(|(hz, mode)| {
            let hz = (hz / STEP).round() * STEP;
            format!("{hz} {mode}")
        });
        let names = [Some(heard.band), spot.as_deref(), heard.site, heard.country];
        for (sums, name) in today.sums.iter_mut().zip(names) {
            let Some(name) = name else { continue };
            if !sums.contains_key(name) && sums.len() >= MOST {
                let least = sums.iter().min_by(|a, b| a.1.total_cmp(b.1));
                if let Some(least) = least.map(|l| l.0.clone()) {
                    sums.remove(&least);
                }
            }
            *sums.entry(name.into()).or_default() += heard.seconds;
        }
    }

    /// The last weeks together: seconds of listening in each hour of the day in UTC, and what was heard most.
    pub fn json(&self) -> Value {
        let mut hours = [0.0; 24];
        let mut sums: [Sums; 4] = Default::default();
        for day in self.0.iter().rev().take(SHOWN) {
            (hours.iter_mut().zip(day.hours)).for_each(|(sum, h)| *sum += h);
            for (sums, more) in sums.iter_mut().zip(&day.sums) {
                for (name, seconds) in more {
                    *sums.entry(name.clone()).or_default() += seconds;
                }
            }
        }
        let [bands, spots, sites, countries] = sums;
        let list = |sums: Sums| -> Value {
            let all = sorted(sums).into_iter().take(TOLD);
            all.map(|(name, s)| json!({"name": name, "heard": s.round()}))
                .collect()
        };
        json!({
            "hours": hours.map(f64::round),
            "bands": list(bands),
            "spots": joined(spots),
            "sites": list(sites),
            "countries": list(countries),
        })
    }
}

/// The frequencies that were heard most, those of the same station together.
fn joined(spots: Sums) -> Vec<Value> {
    let mut all: Vec<(f64, String, f64)> = Vec::new();
    for (name, seconds) in sorted(spots) {
        let Some((hz, mode)) = name.split_once(' ') else {
            continue;
        };
        let Ok(hz) = hz.parse::<f64>() else { continue };
        let same = |a: &&mut (f64, String, f64)| (a.0 - hz).abs() <= NEAR && a.1 == mode;
        match all.iter_mut().find(same) {
            Some(known) => known.2 += seconds,
            None => all.push((hz, mode.into(), seconds)),
        }
    }
    all.sort_by(|a, b| b.2.total_cmp(&a.2));
    let told = all.into_iter().take(TOLD);
    told.map(|(hz, mode, s)| json!({"frequency": hz, "mode": mode, "heard": s.round()}))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(seconds: f64, hz: f64) -> Heard<'static> {
        Heard {
            seconds,
            band: "40 m",
            tuned: Some((hz, "LSB")),
            site: None,
            country: Some("DE"),
        }
    }

    #[test]
    fn adds_up_and_remembers() {
        let mut all = Statistics::default();
        let noon = 20_000.0 * DAY + 12.5 * 3600.0;
        all.add(noon, &heard(60.0, 7.090e6));
        all.add(noon, &heard(50.0, 7.120e6));
        all.add(noon + DAY, &heard(30.0, 7.090_62e6));
        let all = Statistics::read(&all.days());
        assert_eq!(all.0.len(), 2);
        let told = all.json();
        assert_eq!(told["hours"][12], 140.0);
        assert_eq!(told["hours"][11], 0.0);
        let spots = told["spots"].as_array().unwrap();
        assert_eq!(spots.len(), 2);
        assert_eq!(
            (&spots[0]["frequency"], &spots[0]["heard"]),
            (&json!(7.09e6), &json!(90.0))
        );
        assert_eq!(told["bands"], json!([{"name": "40 m", "heard": 140.0}]));
        assert_eq!(told["countries"][0]["name"], "DE");
        assert_eq!(told["sites"], json!([]));
    }

    #[test]
    fn stays_small() {
        let mut all = Statistics::default();
        for day in 0..100 {
            all.add(f64::from(day) * DAY, &heard(1.0, 7e6));
        }
        assert_eq!(all.0.len(), DAYS);
        for i in 0..2_000 {
            all.add(99.0 * DAY, &heard(f64::from(i), f64::from(i) * STEP));
        }
        assert_eq!(all.0.last().unwrap().sums[1].len(), MOST);
        assert_eq!(Statistics::read(&json!([{"day": "x"}, 5])).0.len(), 0);
    }
}
