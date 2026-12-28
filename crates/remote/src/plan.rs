// SPDX-License-Identifier: MPL-2.0

//! What a station records by itself, and when.

use perfect_sdr_dsp::Mode;
use serde_json::{Value, json};

use crate::message::{clean, mode_named};

const DAY: f64 = 86_400.0;
/// In minutes.
pub const LONGEST_PLAN: u32 = 24 * 60;
/// More frequencies in one plan are only a mistake.
pub const MOST_CHANNELS: usize = 16;

/// A frequency that is recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanChannel {
    /// In Hz.
    pub frequency: f64,
    pub mode: Mode,
    pub squelch_db: Option<f32>,
}

/// When something is recorded. All times are in seconds since 1970.
#[derive(Clone, Debug, PartialEq)]
pub enum When {
    /// At once, and for so many minutes or, with 0, until somebody ends it.
    Now { since: f64, minutes: u32 },
    /// At this time, and then again each day or week.
    At {
        start: f64,
        minutes: u32,
        repeat: Repeat,
    },
    /// Each time a satellite passes. Its frequencies are followed as it moves.
    Passes {
        /// In the catalog.
        satellite: u64,
        /// Where the station is, in degrees to the north and to the east, and its height in m.
        place: [f64; 3],
        /// Passes that do not get as high as this many degrees are left out.
        lowest: f64,
        /// Begin and end of the next ones. The station works them out.
        coming: Vec<(f64, f64)>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Once,
    Daily,
    Weekly,
}

impl Repeat {
    pub const ALL: [Self; 3] = [Self::Once, Self::Daily, Self::Weekly];

    pub fn name(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == name)
    }

    fn seconds(self) -> Option<f64> {
        match self {
            Self::Once => None,
            Self::Daily => Some(DAY),
            Self::Weekly => Some(7.0 * DAY),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The station gives it.
    pub id: u64,
    /// Goes into the names of the files. May be empty.
    pub name: String,
    /// Which radio of the station. Empty is the first one.
    pub radio: String,
    pub channels: Vec<PlanChannel>,
    /// Leaves out silence.
    pub only_signals: bool,
    /// Records the sound of the channels.
    pub sound: bool,
    /// Records the whole band, from which everything can be received later. That needs a lot of space.
    pub raw: bool,
    pub when: When,
    /// What began before this is over, because somebody ended it.
    pub over: f64,
}

impl Plan {
    /// Begin and end of the recording that runs at this time, or else of the next one. Nothing if none comes any more.
    pub fn next(&self, now: f64) -> Option<(f64, f64)> {
        let (start, minutes, every) = match &self.when {
            When::Passes { coming, .. } => {
                let is_left = |p: &&(f64, f64)| p.1 > now && p.0 > self.over;
                return coming.iter().find(is_left).copied();
            }
            When::Now { since, minutes: 0 } => {
                return (*since > self.over).then_some((*since, f64::INFINITY));
            }
            When::Now { since, minutes } => (*since, *minutes, None),
            When::At {
                start,
                minutes,
                repeat,
            } => (*start, *minutes, repeat.seconds()),
        };
        let length = f64::from(minutes) * 60.0;
        let is_left = |begin: f64| begin + length > now && begin > self.over;
        let Some(every) = every else {
            return is_left(start).then_some((start, start + length));
        };
        let past = ((now.max(self.over) - start - length) / every).floor();
        let mut begin = start + past.max(0.0) * every;
        while !is_left(begin) {
            begin += every;
        }
        Some((begin, begin + length))
    }

    /// All recordings that begin or run between these times.
    pub fn between(&self, from: f64, to: f64) -> Vec<(f64, f64)> {
        let mut all = Vec::new();
        let mut at = from;
        while let Some((start, end)) = self.next(at) {
            if start >= to {
                break;
            }
            all.push((start, end));
            at = end;
            if !end.is_finite() {
                break;
            }
        }
        all
    }

    /// Whether it goes on although nothing is known to come.
    pub fn waits(&self) -> bool {
        matches!(self.when, When::Passes { .. })
    }

    /// Why it makes no sense, if so.
    pub fn check(&self) -> Result<(), String> {
        let minutes = match self.when {
            When::Passes {
                satellite,
                place: [north, east, height],
                lowest,
                ..
            } => {
                let is_place = north.abs() <= 90.0 && east.abs() <= 180.0 && height.abs() < 1e4;
                if satellite == 0 || !is_place || !(0.0..90.0).contains(&lowest) {
                    return Err("The satellite or the place is not known".into());
                }
                (0.0, 1, 1)
            }
            When::Now { since, minutes } => (since, minutes, 0),
            When::At { start, minutes, .. } => (start, minutes, 1),
        };
        if !minutes.0.is_finite() || minutes.0 < 0.0 {
            return Err("This time is not possible".into());
        }
        if !(minutes.2..=LONGEST_PLAN).contains(&minutes.1) {
            return Err("A recording lasts 1 to 1440 minutes".into());
        }
        if self.channels.is_empty() {
            return Err("There is no frequency to record".into());
        }
        if self.channels.len() > MOST_CHANNELS {
            return Err(format!(
                "At most {MOST_CHANNELS} frequencies fit into a plan"
            ));
        }
        let possible = |c: &PlanChannel| (1e3..=1e11).contains(&c.frequency);
        if !self.channels.iter().all(possible) {
            return Err("This frequency is not possible".into());
        }
        if !self.sound && !self.raw {
            return Err("Nothing was chosen to be recorded".into());
        }
        Ok(())
    }

    pub fn json(&self) -> Value {
        let channels: Vec<Value> = (self.channels.iter())
            .map(|c| json!({"frequency": c.frequency, "mode": c.mode.label(), "squelch_db": c.squelch_db}))
            .collect();
        let when = match &self.when {
            When::Passes {
                satellite,
                place,
                lowest,
                coming,
            } => json!({
                "kind": "passes",
                "satellite": satellite,
                "place": place,
                "lowest": lowest,
                "coming": coming,
            }),
            When::Now { since, minutes } => {
                json!({"kind": "now", "start": since, "minutes": minutes})
            }
            When::At {
                start,
                minutes,
                repeat,
            } => json!({"kind": repeat.name(), "start": start, "minutes": minutes}),
        };
        json!({
            "id": self.id,
            "name": self.name,
            "radio": self.radio,
            "channels": channels,
            "only_signals": self.only_signals,
            "sound": self.sound,
            "raw": self.raw,
            "when": when,
            "over": self.over,
        })
    }

    /// Nothing if it has parts that this version does not know.
    pub fn read(value: &Value) -> Option<Self> {
        let text = |name: &str| clean(value[name].as_str().unwrap_or_default());
        let channels = value["channels"].as_array()?.iter().map(|c| {
            Some(PlanChannel {
                frequency: c["frequency"].as_f64()?,
                mode: mode_named(c["mode"].as_str()?)?,
                squelch_db: c["squelch_db"].as_f64().map(|s| s as f32),
            })
        });
        let when = &value["when"];
        let start = || when["start"].as_f64();
        let minutes = || when["minutes"].as_u64()?.try_into().ok();
        let pair = |v: &Value| Some((v[0].as_f64()?, v[1].as_f64()?));
        Some(Self {
            id: value["id"].as_u64().unwrap_or(0),
            name: text("name"),
            radio: text("radio"),
            channels: channels.collect::<Option<_>>()?,
            only_signals: value["only_signals"].as_bool().unwrap_or(false),
            sound: value["sound"].as_bool().unwrap_or(true),
            raw: value["raw"].as_bool().unwrap_or(false),
            when: match when["kind"].as_str()? {
                "now" => When::Now {
                    since: start()?,
                    minutes: minutes()?,
                },
                "passes" => When::Passes {
                    satellite: when["satellite"].as_u64()?,
                    place: [
                        when["place"][0].as_f64()?,
                        when["place"][1].as_f64()?,
                        when["place"][2].as_f64()?,
                    ],
                    lowest: when["lowest"].as_f64().unwrap_or(0.0),
                    coming: (when["coming"].as_array().into_iter().flatten())
                        .filter_map(pair)
                        .collect(),
                },
                kind => When::At {
                    start: start()?,
                    minutes: minutes()?,
                    repeat: Repeat::named(kind)?,
                },
            },
            over: value["over"].as_f64().unwrap_or(0.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(when: When) -> Plan {
        Plan {
            id: 7,
            name: "Net".into(),
            radio: "usb-1".into(),
            channels: vec![PlanChannel {
                frequency: 145.5e6,
                mode: Mode::Nfm,
                squelch_db: Some(-60.0),
            }],
            only_signals: true,
            sound: true,
            raw: false,
            when,
            over: 0.0,
        }
    }

    #[test]
    fn comes_again_until_it_is_over() {
        let start = 1_800_000_000.0;
        let at = |repeat| {
            plan(When::At {
                start,
                minutes: 60,
                repeat,
            })
        };
        let once = at(Repeat::Once);
        assert_eq!(once.next(start - 9.0), Some((start, start + 3600.0)));
        assert_eq!(once.next(start + 9.0), Some((start, start + 3600.0)));
        assert_eq!(once.next(start + 3600.0), None);
        let mut daily = at(Repeat::Daily);
        assert_eq!(daily.next(start + 3600.0).unwrap().0, start + DAY);
        assert_eq!(
            daily.next(start + 10.5 * DAY).unwrap().0,
            start + 11.0 * DAY
        );
        assert_eq!(daily.between(start, start + 3.0 * DAY).len(), 3);
        // Ended in the middle: the next one is tomorrow.
        daily.over = start + 100.0;
        assert_eq!(daily.next(start + 101.0).unwrap().0, start + DAY);
        assert_eq!(
            at(Repeat::Weekly).next(start + DAY).unwrap().0,
            start + 7.0 * DAY
        );
        let mut open = plan(When::Now {
            since: start,
            minutes: 0,
        });
        assert_eq!(open.next(start + 99.0 * DAY), Some((start, f64::INFINITY)));
        assert_eq!(open.between(start, start + DAY).len(), 1);
        open.over = start + 5.0;
        assert_eq!(open.next(start + 6.0), None);
    }

    #[test]
    fn waits_for_the_next_pass() {
        let mut plan = plan(When::Passes {
            satellite: 25544,
            place: [40.5, 29.0, 0.0],
            lowest: 0.0,
            coming: vec![(100.0, 200.0), (300.0, 400.0)],
        });
        assert_eq!(plan.next(50.0), Some((100.0, 200.0)));
        assert_eq!(plan.next(200.0), Some((300.0, 400.0)));
        assert_eq!(plan.between(0.0, 1e4).len(), 2);
        // Somebody ended the first one.
        plan.over = 150.0;
        assert_eq!(plan.next(151.0), Some((300.0, 400.0)));
        assert_eq!(plan.next(500.0), None);
        assert!(plan.waits());
    }

    #[test]
    fn goes_there_and_back_and_is_checked() {
        for when in [
            When::Now {
                since: 5.0,
                minutes: 0,
            },
            When::At {
                start: 1.8e9,
                minutes: 30,
                repeat: Repeat::Weekly,
            },
            When::Passes {
                satellite: 25544,
                place: [40.5, 29.0, 12.0],
                lowest: 20.0,
                coming: vec![(1.8e9, 1.8e9 + 600.0)],
            },
        ] {
            let plan = plan(when);
            assert_eq!(Plan::read(&plan.json()), Some(plan.clone()));
            assert_eq!(plan.check(), Ok(()));
        }
        let mut wrong = plan(When::At {
            start: 1.8e9,
            minutes: 0,
            repeat: Repeat::Once,
        });
        assert!(wrong.check().unwrap_err().contains("minutes"));
        wrong.when = When::Now {
            since: 1.8e9,
            minutes: 5,
        };
        wrong.channels[0].frequency = f64::NAN;
        assert!(wrong.check().unwrap_err().contains("frequency"));
        assert_eq!(
            Plan::read(&json!({"when": {"kind": "when the moon is full"}})),
            None
        );
    }
}
