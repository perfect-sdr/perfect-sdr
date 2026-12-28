// SPDX-License-Identifier: MPL-2.0

//! The forecast for shortwave: to which place, on which band and at what time a contact is likely. The calculation is in
//! `perfect_sdr_propagation::forecast`; here is where the question comes from, and what the answer is called.

use std::cell::RefCell;
use std::rc::Rc;

use chrono::{DateTime, Local, Offset};
use gpui::{TextAlign, rgb};
use perfect_sdr_orbit::Location;
use perfect_sdr_propagation::forecast::{
    self, Hour, LIKELY, Mode as Way, Noise, Path, REGIONS, Setup,
};
use perfect_sdr_propagation::reports::BANDS;
use perfect_sdr_propagation::{Point, around, sun};
use serde_json::{Value, json};

use crate::draw::{Brush, drawing};
use crate::station::*;
use crate::theme::*;
use crate::units;

/// What is typed: a callsign or a locator.
pub const GOAL: &str = "Forecast to";
pub const WAY: &str = "Forecast way";
pub const WAYS: [&str; 2] = ["Short path", "Long path"];
pub const POWER: &str = "Forecast power";
pub const POWERS: [&str; 6] = ["1 W", "5 W", "10 W", "100 W", "400 W", "1000 W"];
pub const MODE: &str = "Forecast mode";
pub const MODES: [&str; 3] = ["SSB", "CW", "FT8"];
pub const ANTENNA: &str = "Forecast antenna";
pub const ANTENNAS: [&str; 4] = ["Small", "Vertical", "Dipole", "Beam"];
pub const NOISE: &str = "Forecast noise";
pub const NOISES: [&str; 4] = ["Quiet place", "Countryside", "Town", "City"];
/// All of them, with what is chosen at first.
pub const OPTIONS: [(&str, &str); 5] = [
    (WAY, WAYS[0]),
    (POWER, POWERS[3]),
    (MODE, MODES[0]),
    (ANTENNA, ANTENNAS[2]),
    (NOISE, NOISES[2]),
];

pub const HELP: &[(&str, &str)] = &[
    (
        GOAL,
        "Type a callsign, the beginning of one, such as JA, or a grid locator. For every band and hour you see how likely a contact is, in percent of the days. Without a place you see how the bands are around you.",
    ),
    (
        "Forecast",
        "An estimate that this app works out by itself from the height of the sun, the sunspot number and the magnetic field. It is right on average, but not for every day: short outbreaks of the sun, thunderstorms and sudden openings are not in it. Listen before you give up.",
    ),
    (
        WAY,
        "The short path is the direct one. The long path goes around the other side of the earth. It is often better around sunrise and sunset.",
    ),
    (POWER, "How strong your transmitter is."),
    (
        MODE,
        "FT8 still works when nothing can be heard. Morse code (CW) needs less than voice (SSB).",
    ),
    (
        ANTENNA,
        "Small is a short or indoor antenna. A beam is turned to the other station.",
    ),
    (
        NOISE,
        "How much the power supplies, lamps and devices around you disturb the reception. In a city it is much louder than in the countryside.",
    ),
    (
        "Highest and lowest frequency",
        "Above the upper line signals go out into space instead of coming back. Below the lower line too little of them arrives. What is between both lines works best close to the upper one.",
    ),
    (
        "Bands around you",
        "How likely a contact over 500 to 2500 km is on each band, at noon and at midnight.",
    ),
    (
        "Around the world",
        "How likely a contact with each part of the world is at this moment.",
    ),
];

/// A place that a forecast is made for.
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    /// What was typed.
    pub name: String,
    /// The country, or nothing for a locator.
    pub country: String,
    pub at: Point,
}

/// What is expected on the way to a place, one for each hour of the day in UTC. The hours that are over are those of
/// tomorrow.
#[derive(Clone, Debug, PartialEq)]
pub struct Outlook {
    pub path: Path,
    pub hours: Vec<Hour>,
    /// Which of the hours it is.
    pub now: usize,
}

impl Outlook {
    pub fn chance(&self, band: usize, hour: usize) -> f64 {
        self.hours[hour].bands[band].chance
    }

    /// The band with the best chance now, if that is worth trying.
    pub fn best(&self) -> Option<usize> {
        let all = 0..BANDS.len();
        let best = all.max_by(|a, b| {
            self.chance(*a, self.now)
                .total_cmp(&self.chance(*b, self.now))
        })?;
        (self.chance(best, self.now) >= LIKELY).then_some(best)
    }

    /// From which hour to which one a contact is likely on a band. The end may be on the next day.
    pub fn times(&self, band: usize) -> Vec<(usize, usize)> {
        let good = |hour: usize| self.chance(band, hour % 24) >= LIKELY;
        if (0..24).all(good) {
            return vec![(0, 24)];
        }
        let begins = (0..24).filter(|h| good(*h) && !good(h + 23));
        begins
            .map(|start| {
                let length = (1..24).find(|n| !good(start + n)).unwrap_or(24);
                (start, (start + length) % 24)
            })
            .collect()
    }

    /// The same as a text.
    pub fn times_words(&self, band: usize) -> String {
        let times: Vec<_> = self.times(band);
        let words = |(start, end): &(usize, usize)| match end {
            24 => "All day".to_string(),
            _ => format!("{start:02}:00\u{2013}{end:02}:00"),
        };
        times.iter().map(words).collect::<Vec<_>>().join(", ")
    }

    /// The bands that work at some time, the best first.
    pub fn good_bands(&self) -> Vec<usize> {
        let most = |band: usize| {
            let all = (0..24).map(|h| self.chance(band, h));
            all.fold(0.0, f64::max)
        };
        let mut bands: Vec<usize> = (0..BANDS.len()).filter(|b| most(*b) >= LIKELY).collect();
        bands.sort_by(|a, b| most(*b).total_cmp(&most(*a)));
        bands
    }
}

/// How the bands are over middle distances.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub day: f64,
    pub night: f64,
}

/// What belongs to the forecast, the beacons and WSPR.
#[derive(Default)]
pub struct Air {
    cache: Cache,
    pub layers: crate::forecast_layers::Cache,
    pub beacons: crate::beacon_watch::Watch,
    pub wspr: crate::wspr_own::Reports,
}

type Kept<K, T> = RefCell<Option<(K, Rc<T>)>>;

/// What was worked out last. It is drawn many times until something changes.
#[derive(Default)]
pub struct Cache {
    outlook: Kept<(Path, Setup, u64), Outlook>,
    near: Kept<(Point, Setup, u64), [Near; BANDS.len()]>,
    world: Kept<(Point, Setup, u64), Vec<Hour>>,
}

fn kept<K: PartialEq, T>(place: &Kept<K, T>, key: K, make: impl FnOnce() -> T) -> Rc<T> {
    if let Some((_, value)) = place.borrow().as_ref().filter(|k| k.0 == key) {
        return value.clone();
    }
    let value = Rc::new(make());
    *place.borrow_mut() = Some((key, value.clone()));
    value
}

/// Seconds that the clock on the wall is ahead of UTC at this time.
pub fn ahead(time: f64) -> f64 {
    let time = DateTime::from_timestamp(time as i64, 0);
    time.map_or(0.0, |t| {
        f64::from(t.with_timezone(&Local).offset().fix().local_minus_utc())
    })
}

/// In words, for a chance from 0 to 1.
pub fn grade(chance: f64) -> &'static str {
    match chance {
        c if c >= 0.75 => "Very good",
        c if c >= LIKELY => "Good",
        c if c >= 0.25 => "Fair",
        c if c >= 0.08 => "Poor",
        _ => "Closed",
    }
}

/// The color behind a chance.
pub fn shade(chance: f64) -> gpui::Rgba {
    clear(hue().accent, (chance.clamp(0.0, 1.0) * 150.0) as u32)
}

/// 18 for 18 %.
pub fn percent(chance: f64) -> String {
    format!("{:.0}", chance * 100.0)
}

/// 05:12
pub fn minutes(time: f64) -> String {
    clock_at(time)[..5].to_string()
}

impl Station {
    /// Own station and sun as they are now.
    pub fn forecast_setup(&self) -> Setup {
        let now = now();
        let number = |text: &str| text.trim_end_matches(" W").parse().unwrap_or(100.0);
        let (flux, spots) = self.propagation.sun_now(now);
        Setup {
            watts: number(self.option(POWER)),
            gain: match self.option(ANTENNA) {
                "Small" => -8.0,
                "Vertical" => 0.0,
                "Beam" => 8.0,
                _ => 3.0,
            },
            mode: match self.option(MODE) {
                "CW" => Way::Cw,
                "FT8" => Way::Ft8,
                _ => Way::Ssb,
            },
            noise: match self.option(NOISE) {
                "Quiet place" => Noise::Quiet,
                "Countryside" => Noise::Country,
                "City" => Noise::City,
                _ => Noise::Town,
            },
            // The flux swings less from day to day. Without both, the middle of a cycle.
            spots: flux
                .map(forecast::spots_from_flux)
                .or(spots)
                .unwrap_or(70.0),
            kp: self.propagation.kp_now(now),
        }
    }

    /// Where something typed is: a locator, a callsign or how one begins.
    pub fn place_of(&self, text: &str) -> Option<Goal> {
        let name = text.trim().to_uppercase();
        let grid = Location::from_grid(&name).filter(|_| name.len() >= 4);
        if let Some(place) = grid {
            return Some(Goal {
                name,
                country: String::new(),
                at: (place.latitude, place.longitude),
            });
        }
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '/') {
            return None;
        }
        let facts = self.facts_of(&name);
        let person = facts.person.as_deref().filter(|p| p.call == name);
        let exact = person.and_then(|p| {
            let grid = Location::from_grid(&p.grid).map(|l| (l.latitude, l.longitude));
            grid.or(p.place)
        });
        let countries = self.countries();
        let usual = countries.find(&name).map(|p| (p.latitude, p.longitude));
        Some(Goal {
            at: exact.or(usual)?,
            name,
            country: facts.country,
        })
    }

    /// The place that was typed for the forecast.
    pub fn forecast_goal(&self) -> Option<Goal> {
        self.place_of(self.text(GOAL))
    }

    pub fn is_long_way(&self) -> bool {
        self.option(WAY) == WAYS[1]
    }

    /// How likely a contact with a place is, on each band and in each hour. Needs the own place.
    pub fn forecast_to(&self, place: Point, long_way: bool) -> Option<Rc<Outlook>> {
        let path = Path {
            from: self.home_point()?,
            to: place,
            long: long_way,
        };
        let time = now();
        let hour = (time / 3600.0) as u64;
        let setup = self.forecast_setup();
        let key = (path, setup, hour);
        Some(kept(&self.air.cache.outlook, key, || {
            let current = (hour % 24) as usize;
            let today = (hour - current as u64) as f64 * 3600.0;
            let hours = (0..24).map(|h| {
                let day = if h < current { 24 } else { 0 };
                // The middle of the hour stands for all of it.
                let at = today + (h + day) as f64 * 3600.0 + 1800.0;
                forecast::hour(&path, at, &setup)
            });
            Outlook {
                path,
                hours: hours.collect(),
                now: current,
            }
        }))
    }

    /// How likely contacts over middle distances are, for each band.
    pub fn bands_around(&self) -> Option<Rc<[Near; BANDS.len()]>> {
        let (home, setup) = (self.home_point()?, self.forecast_setup());
        let day = (now() / 86_400.0) as u64;
        Some(kept(&self.air.cache.near, (home, setup, day), || {
            let noon = sun::day(home, now()).noon;
            let at = |time: f64| {
                let mut sum = [0.0; BANDS.len()];
                let ways = [500.0, 1000.0, 1700.0, 2500.0]
                    .into_iter()
                    .flat_map(|km| (0..8).map(move |i| (km, f64::from(i) * 45.0)));
                for (km, bearing) in ways {
                    let path = Path {
                        from: home,
                        to: around::beyond(home, bearing, km),
                        long: false,
                    };
                    let hour = forecast::hour(&path, time, &setup);
                    for (sum, band) in sum.iter_mut().zip(hour.bands) {
                        *sum += band.chance / 32.0;
                    }
                }
                sum
            };
            let (day, night) = (at(noon), at(noon + 43_200.0));
            std::array::from_fn(|i| Near {
                day: day[i],
                night: night[i],
            })
        }))
    }

    /// What is expected now to each of the [`REGIONS`].
    pub fn bands_far(&self) -> Option<Rc<Vec<Hour>>> {
        let (home, setup) = (self.home_point()?, self.forecast_setup());
        let quarter = (now() / 900.0) as u64;
        Some(kept(&self.air.cache.world, (home, setup, quarter), || {
            let to = |to: Point| {
                let path = Path {
                    from: home,
                    to,
                    long: false,
                };
                forecast::hour(&path, now(), &setup)
            };
            REGIONS.map(|r| to(r.1)).to_vec()
        }))
    }

    /// The result in a sentence.
    pub fn outlook_words(&self, outlook: &Outlook) -> (String, String) {
        let title = match outlook.best() {
            Some(band) => format!("{} is best now", BANDS[band].name),
            None => "A contact is not likely now".into(),
        };
        let times: Vec<String> = outlook
            .good_bands()
            .into_iter()
            .take(3)
            .map(|b| format!("{}: {}", BANDS[b].name, outlook.times_words(b)))
            .collect();
        let text = match times.is_empty() {
            true => {
                "No band is likely to work today. Try FT8, more power or the other path.".into()
            }
            false => format!("Best times in UTC. {}.", times.join(". ")),
        };
        (title, text)
    }

    /// Distance and direction, with the way back.
    pub fn way_words(&self, path: &Path) -> String {
        let back = around::bearing(path.to, path.from) + if path.long { 180.0 } else { 0.0 };
        format!(
            "{} at {:.0}°, from there {:.0}°",
            units::about(path.km()),
            path.bearing(),
            back % 360.0
        )
    }

    /// Sunrise and sunset at both ends, and when both are at dawn or dusk together.
    pub fn sun_words(&self, path: &Path) -> Vec<(&'static str, String)> {
        let time = now();
        let at = |place: Point| {
            let day = sun::day(place, time);
            match (day.rise, day.set) {
                (Some(rise), Some(set)) => format!("{}\u{2013}{}", minutes(rise), minutes(set)),
                _ if day.up => "All day".into(),
                _ => "No sun today".into(),
            }
        };
        let grey = match sun::both_grey(path.from, path.to, time) {
            Some((start, end)) => format!("{}\u{2013}{}", minutes(start), minutes(end)),
            None => "Not today".into(),
        };
        vec![
            ("Daylight here", at(path.from)),
            ("Daylight there", at(path.to)),
            ("Dawn or dusk at both", grey),
        ]
    }

    /// Takes the station that is typed for the logbook as the goal.
    pub fn forecast_to_log(&mut self) {
        match self.typed_call() {
            Some(call) => self.set_goal(call),
            None => self.say("Type a callsign into the line of the logbook first"),
        }
    }

    pub fn forecast_to_spot(&mut self) {
        let spot = self.meant_spot().map(|s| s.call.clone());
        match spot {
            Some(call) => self.set_goal(call),
            None => self.say("There are no DX spots at the moment"),
        }
    }

    /// The spot that was chosen in the list, or the one whose frequency the receiver is on, or the newest one.
    fn meant_spot(&self) -> Option<&perfect_sdr_cluster::Spot> {
        let hz = self.receiver().map(|r| self.on_air(r));
        let shown = self.shown_spots();
        let near =
            |s: &&&perfect_sdr_cluster::Spot| hz.is_some_and(|hz| (hz - s.frequency).abs() < 500.0);
        let tuned = || shown.iter().find(near).or(shown.first()).copied();
        self.chosen_spot().or_else(tuned)
    }

    /// For a place on a map.
    pub fn forecast_at(&mut self, (latitude, longitude): Point) {
        let mut place = Location::from_grid("JJ00").expect("a locator");
        (place.latitude, place.longitude) = (latitude, longitude);
        self.set_goal(place.grid());
    }

    pub fn set_goal(&mut self, goal: String) {
        self.texts.insert(GOAL, goal);
        self.unsaved = true;
    }

    pub fn clear_goal(&mut self) {
        self.set_goal(String::new());
        self.editing = None;
    }

    pub fn turn_to_goal(&mut self) {
        let Some((goal, home)) = self.forecast_goal().zip(self.home_point()) else {
            return self.say("Type a callsign or a locator first");
        };
        let path = Path {
            from: home,
            to: goal.at,
            long: self.is_long_way(),
        };
        let result = self.turn_antenna(path.bearing(), None);
        let done = format!("The antenna turns to {:.0}°", path.bearing());
        self.tell(result.map(|()| done));
    }

    /// The highest and the lowest frequency over the day.
    pub fn muf_chart(&self, outlook: &Outlook) -> impl gpui::IntoElement + use<> {
        let (hours, current) = (outlook.hours.clone(), outlook.now);
        drawing(1.0, move |b: &mut Brush| {
            b.scale = 1.0;
            let (w, h) = b.size;
            let (left, bottom) = (30.0, h - 20.0);
            let most = hours.iter().map(|h| h.muf).fold(15.0, f64::max) * 1.1;
            let x = |hour: f32| left + (w - left - 8.0) * hour / 24.0;
            let y = |mhz: f64| bottom - (bottom - 8.0) * (mhz / most) as f32;
            for mhz in [7.0, 14.0, 21.0, 28.0].into_iter().filter(|m| *m < most) {
                b.rect(left, y(mhz), w - left - 8.0, 1.0, rgb(hue().line));
                let at = (left - 6.0, y(mhz) + 4.0);
                b.text(
                    &format!("{mhz:.0}"),
                    at,
                    11.0,
                    TextAlign::Right,
                    hue().text_dim,
                    None,
                );
            }
            b.rect(
                x(current as f32),
                8.0,
                x(1.0) - x(0.0),
                bottom - 8.0,
                clear(hue().text_strong, 0x18),
            );
            let line = |value: &dyn Fn(&Hour) -> Option<f64>| -> Vec<Vec<(f32, f32)>> {
                let mut parts = vec![Vec::new()];
                for (i, hour) in hours.iter().enumerate() {
                    match value(hour) {
                        Some(mhz) => parts
                            .last_mut()
                            .expect("at least one")
                            .push((x(i as f32 + 0.5), y(mhz))),
                        None => parts.push(Vec::new()),
                    }
                }
                parts
            };
            b.lines(&line(&|h| Some(h.muf)), 2.0, rgb(hue().accent));
            b.lines(&line(&|h| h.luf), 2.0, rgb(hue().text_dim));
            for hour in [0, 6, 12, 18] {
                let at = (x(hour as f32), h - 5.0);
                b.text(
                    &format!("{hour:02}"),
                    at,
                    11.0,
                    TextAlign::Left,
                    hue().text_dim,
                    None,
                );
            }
        })
    }

    /// For other programs.
    pub fn forecast_state(&self, to: Option<&str>, long: bool) -> Result<Value, String> {
        let setup = self.forecast_setup();
        let home = self.home_point();
        home.ok_or("Enter the grid locator of your station first")?;
        let own = json!({
            "watts": setup.watts, "antenna": self.option(ANTENNA), "mode": self.option(MODE),
            "noise": self.option(NOISE), "sunspots": setup.spots.round(), "kp": setup.kp,
        });
        let note = "An own estimate from sun, sunspots and magnetic field, not a promise. Chances are parts of the days.";
        let whole = |chance: f64| (chance * 100.0).round();
        let typed = to.unwrap_or_else(|| self.text(GOAL)).to_string();
        if typed.trim().is_empty() {
            let near = self.bands_around().expect("the place is known");
            let far = self.bands_far().expect("the place is known");
            let bands: Vec<Value> = BANDS
                .iter()
                .enumerate()
                .map(|(i, band)| {
                    let regions = REGIONS.iter().zip(far.iter());
                    let regions: serde_json::Map<String, Value> = regions
                        .map(|(r, h)| (r.0.to_string(), whole(h.bands[i].chance).into()))
                        .collect();
                    json!({
                        "band": band.name, "day": grade(near[i].day), "night": grade(near[i].night),
                        "day_percent": whole(near[i].day), "night_percent": whole(near[i].night),
                        "now_percent_to": regions,
                    })
                })
                .collect();
            return Ok(json!({"station": own, "note": note, "bands": bands}));
        }
        let goal = self.place_of(&typed);
        let goal = goal.ok_or(format!("\"{typed}\" is no callsign and no grid locator"))?;
        let outlook = self.forecast_to(goal.at, long);
        let outlook = outlook.expect("the place is known");
        let bands: Vec<Value> = BANDS
            .iter()
            .enumerate()
            .map(|(i, band)| {
                let hours: Vec<f64> = (0..24).map(|h| whole(outlook.chance(i, h))).collect();
                json!({
                    "band": band.name, "percent_by_utc_hour": hours, "likely_utc": outlook.times_words(i),
                    "snr_db_now": outlook.hours[outlook.now].bands[i].snr.round(),
                })
            })
            .collect();
        let tenths = |mhz: f64| (mhz * 10.0).round() / 10.0;
        let (title, text) = self.outlook_words(&outlook);
        let sun: serde_json::Map<String, Value> = self
            .sun_words(&outlook.path)
            .into_iter()
            .map(|(name, text)| (name.to_string(), text.into()))
            .collect();
        Ok(json!({
            "to": goal.name, "country": goal.country, "latitude": goal.at.0, "longitude": goal.at.1,
            "way": WAYS[usize::from(long)], "km": outlook.path.km().round(),
            "bearing": outlook.path.bearing().round(), "station": own, "note": note,
            "result": title, "explanation": text, "bands": bands,
            "highest_mhz_by_utc_hour": outlook.hours.iter().map(|h| tenths(h.muf)).collect::<Vec<_>>(),
            "lowest_mhz_by_utc_hour": outlook.hours.iter().map(|h| h.luf.map(tenths)).collect::<Vec<_>>(),
            "sun_utc": sun,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With these chances on 160 m.
    fn outlook(good: impl Fn(usize) -> bool) -> Outlook {
        let path = Path {
            from: (41.0, 29.0),
            to: (50.0, 8.0),
            long: false,
        };
        let setup = Setup {
            watts: 100.0,
            gain: 0.0,
            mode: Way::Cw,
            noise: Noise::Town,
            spots: 50.0,
            kp: None,
        };
        let mut hours = forecast::day(&path, 0.0, &setup);
        for (i, hour) in hours.iter_mut().enumerate() {
            hour.bands[0].chance = if good(i) { 0.9 } else { 0.1 };
        }
        Outlook {
            path,
            hours,
            now: 3,
        }
    }

    #[test]
    fn says_from_when_to_when() {
        let night = outlook(|h| !(5..22).contains(&h));
        assert_eq!(night.times(0), [(22, 5)]);
        assert_eq!(night.times_words(0), "22:00\u{2013}05:00");
        assert!(night.best().is_some());
        let twice = outlook(|h| [4, 5, 23].contains(&h));
        assert_eq!(
            twice.times_words(0),
            "04:00\u{2013}06:00, 23:00\u{2013}00:00"
        );
        assert_eq!(outlook(|_| true).times_words(0), "All day");
        assert_eq!(outlook(|_| false).times_words(0), "");
    }

    #[test]
    fn the_clock_on_the_wall_is_close_to_utc() {
        let ahead = ahead(1_798_070_400.0);
        assert!(ahead.abs() <= 14.0 * 3600.0 && ahead % 900.0 == 0.0);
    }
}
