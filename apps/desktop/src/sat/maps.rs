// SPDX-License-Identifier: MPL-2.0

//! The sky at another time, several satellites on the map, sun and moon, and a file for Google Earth.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use perfect_sdr_orbit::{Location, next_passes};

use super::{Part, View, units};
use crate::dialogs::Item;
use crate::orbit::{Outlook, Pass, SATELLITES};
use crate::station::{Station, now};
use crate::windows::Module;

pub mod earth;
pub mod scene;

pub const BEFORE: &str = "Track before now";
pub const AFTER: &str = "Track after now";
pub const USUAL: &str = "Usual";
pub const LABELS: &str = "Labels on the map";
pub const NAME_ONLY: &str = "Name only";
pub const ANGLES: &str = "Azimuth and elevation";
pub const FAR: &str = "Distance and height";
pub const POSITION: &str = "Position";
pub const PICTURE: &str = "Picture of the satellite map";
pub const PLAIN: &str = "Plain";
pub const RELIEF: &str = "Relief";
pub const BODIES: &str = "Sun and moon on the map";
/// Those that are drawn with their track, by their numbers.
pub const PLOTTED: &str = "Satellites on the map";
/// Where a time is typed.
pub const AT: &str = "Another time";
/// Where the own place is typed exactly.
pub const PLACE: &str = "Latitude and longitude";

/// More satellites than this beside the followed one would be a tangle.
pub const MOST: usize = 5;
const HOUR: f64 = 3600.0;
const DAY: f64 = 24.0 * HOUR;
/// Nobody knows where a satellite is so many days from now.
const FURTHEST: f64 = 3660.0 * DAY;
/// How far ahead the next pass is looked for.
const AHEAD: f64 = 10.0 * DAY;

/// What the clock of the sky can do: seconds in a second.
pub const SPEEDS: [(f64, &str); 4] = [(0.0, "Stopped"), (1.0, "×1"), (10.0, "×10"), (60.0, "×60")];
/// How far one press of a button goes.
pub const STEPS: [(f64, &str, &str); 4] = [
    (DAY, "1 day", "day"),
    (HOUR, "1 h", "hour"),
    (600.0, "10 min", "10 minutes"),
    (60.0, "1 min", "minute"),
];

pub const PART: Part = Part {
    help: &[
        (
            AT,
            "Shows the sky at another time: the maps, the tables and the sky plot. Press a step, let the clock run faster, or type a time such as 19:30, 2027-01-31 19:30 or +3 h. Radio, antenna, alarms and recordings go on with the real time.",
        ),
        (
            BEFORE,
            "How much of its way a satellite on the map has behind it. Usual is a little less than half a turn around the earth.",
        ),
        (
            AFTER,
            "How far ahead the way of a satellite is drawn. Usual is one and a half turns around the earth.",
        ),
        (
            LABELS,
            "What stands beside the satellites that are drawn with their track, if Names is on.",
        ),
        (
            PICTURE,
            "Relief shows the mountains on the maps of the Satellites screen.",
        ),
        (
            BODIES,
            "Marks the places above which the sun and the moon stand. In the sky plot they are there while they are up.",
        ),
        (
            PLOTTED,
            "Satellites that are drawn with track, footprint and a color of their own, up to five beside the followed one. Without a choice all others are gray points.",
        ),
        (
            PLACE,
            "The exact place of your station, such as 50.4512, 9.1034 or 50° 27' 4\" N, 9° 6' 12\" E. It fills in the grid locator. If you change the locator by hand later, that one counts again.",
        ),
        (
            earth::SWITCH,
            "Keeps a file up to date that Google Earth shows: the satellites of the map with footprint and track, your station and the others. Google Earth loads it again every few seconds. The file stays on this computer.",
        ),
        (
            earth::TILT,
            "How the camera of Google Earth looks at the satellite: 0° from straight above, 75° almost along the ground.",
        ),
        (
            earth::TURN,
            "The direction in which the camera of Google Earth looks.",
        ),
        (
            earth::FOLLOWS,
            "Lets the camera of Google Earth go along with the followed satellite. Off, you move it yourself.",
        ),
        (
            "Satellite windows",
            "Opens a window for one more satellite with its map, numbers and passes, as many as you like. The radio stays with the followed satellite.",
        ),
    ],
    options: &[
        (BEFORE, USUAL),
        (AFTER, USUAL),
        (LABELS, NAME_ONLY),
        (PICTURE, PLAIN),
        (earth::TILT, "45°"),
        (earth::TURN, "North"),
    ],
    switches: &[
        (BODIES, true),
        (earth::SWITCH, false),
        (earth::FOLLOWS, true),
    ],
    texts: &[(PLOTTED, ""), (PLACE, ""), (AT, "")],
    typed: &[AT],
    entries: |name| match name {
        BEFORE => Some(vec![USUAL, "0 min", "2 min", "5 min", "15 min", "45 min"]),
        AFTER => Some(vec![
            USUAL, "10 min", "20 min", "45 min", "90 min", "180 min",
        ]),
        LABELS => Some(vec![NAME_ONLY, ANGLES, FAR, POSITION]),
        PICTURE => Some(vec![PLAIN, RELIEF]),
        earth::TILT => Some(vec!["0°", "15°", "30°", "45°", "60°", "75°"]),
        earth::TURN => Some(earth::DIRECTIONS.to_vec()),
        _ => None,
    },
    settings: || {
        let mut all = vec![
            ("Map of the satellites", Item::Heading),
            (PICTURE, Item::Options),
            (LABELS, Item::Options),
            (BEFORE, Item::Options),
            (AFTER, Item::Options),
            (BODIES, Item::Check),
        ];
        if !crate::MOBILE {
            all.extend([
                ("Google Earth", Item::Heading),
                (earth::SWITCH, Item::Check),
                (
                    "Open it",
                    Item::State(Station::earth_words, |_| {
                        Some((earth::OPEN, Station::open_earth))
                    }),
                ),
                (earth::FOLLOWS, Item::Check),
                (earth::TILT, Item::Options),
                (earth::TURN, Item::Options),
            ]);
        }
        all
    },
    functions: &[
        ("Sky at another time", "Satellites", AT, |s| {
            s.show_sat(View::Map);
            s.sat.maps.open = true;
            s.edit(AT);
        }),
        ("Sky as it is now", "Satellites", AT, Station::back_to_now),
        ("Sky one hour later", "Satellites", AT, |s| s.step_sky(HOUR)),
        ("Sky one hour earlier", "Satellites", AT, |s| {
            s.step_sky(-HOUR)
        }),
        ("Sky one day later", "Satellites", AT, |s| s.step_sky(DAY)),
        ("Sky one day earlier", "Satellites", AT, |s| {
            s.step_sky(-DAY)
        }),
        ("Sky sixty times as fast", "Satellites", AT, |s| {
            s.set_sky_speed(60.0)
        }),
        (
            "New window for the followed satellite",
            "Satellites",
            "Satellite windows",
            |s| s.open_satellite_window(s.tracked),
        ),
        (
            earth::OPEN,
            "Satellites",
            earth::SWITCH,
            Station::open_earth,
        ),
    ],
    follow: Station::follow_maps,
};

/// The clock of the sky, if somebody set another time.
#[derive(Clone, Copy, Debug)]
struct Clock {
    /// What it showed at the real time `set`.
    shown: f64,
    set: f64,
    speed: f64,
}

impl Clock {
    fn time(&self, now: f64) -> f64 {
        self.shown + (now - self.set) * self.speed
    }
}

/// What a kept pass was calculated from: from and until when it is right, for which place and which orbit.
#[derive(Clone, Copy)]
struct Known {
    from: f64,
    until: f64,
    home: Location,
    epoch: f64,
    pass: Option<Pass>,
}

type Ways = Rc<[Vec<Vec<(f32, f32)>>; 2]>;
/// The moment, the lengths and the orbit of a track.
type WaysOf = (i64, &'static str, &'static str, u64);

#[derive(Default)]
pub struct Maps {
    clock: Option<Clock>,
    /// Whether the buttons for another time are open.
    pub open: bool,
    /// The passes of another time, by satellite.
    passes: RefCell<HashMap<usize, Known>>,
    ways: RefCell<HashMap<usize, (WaysOf, Ways)>>,
    /// The typed place that was looked at last.
    place: String,
    pub earth: earth::Earth,
}

/// Reads "19:30", "2027-01-31 19:30", "31.1.2027 19:30", "31.1. 19:30" or "+3 h". Without a date it is the next such
/// time.
fn read_time(text: &str, now: f64, zone: TimeZone) -> Option<f64> {
    let text = text.trim().to_lowercase().replace('t', " ");
    if let Some(rest) = text.strip_prefix(['+', '-', '\u{2212}']) {
        let letters = rest.find(|c: char| c.is_alphabetic())?;
        let (count, unit) = rest.split_at(letters);
        let unit = match unit {
            "s" | "sec" => 1.0,
            "m" | "min" => 60.0,
            "h" => HOUR,
            "d" | "day" | "days" => DAY,
            "w" => 7.0 * DAY,
            _ => return None,
        };
        let by = count.trim().parse::<f64>().ok().filter(|n| *n >= 0.0)? * unit;
        return Some(if text.starts_with('+') {
            now + by
        } else {
            now - by
        });
    }
    let numbers = |text: &str, mark: char| -> Option<Vec<i16>> {
        text.split(mark)
            .filter(|p| !p.is_empty())
            .map(|p| p.parse().ok())
            .collect()
    };
    let here = zone.to_datetime(Timestamp::from_second(now as i64).ok()?);
    let day = |text: &str| match text.contains('-') {
        true => match numbers(text, '-')?[..] {
            [year, month, day] => Date::new(year, month as i8, day as i8).ok(),
            _ => None,
        },
        false => match numbers(text, '.')?[..] {
            [day, month] => Date::new(here.year(), month as i8, day as i8).ok(),
            [day, month, year] => Date::new(year, month as i8, day as i8).ok(),
            _ => None,
        },
    };
    let hour = |text: &str| match numbers(text, ':')?[..] {
        [hour, minute] => Time::new(hour as i8, minute as i8, 0, 0).ok(),
        [hour, minute, second] => Time::new(hour as i8, minute as i8, second as i8, 0).ok(),
        _ => None,
    };
    let at = |date: Date, time: Time| {
        let moment = zone.to_ambiguous_timestamp(date.to_datetime(time));
        Some(moment.compatible().ok()?.as_second() as f64)
    };
    let parts: Vec<&str> = text.trim_end_matches('z').split_whitespace().collect();
    match parts[..] {
        [time] if time.contains(':') => {
            let time = hour(time)?;
            let today = at(here.date(), time)?;
            match today < now {
                true => at(
                    here.date()
                        .checked_add(SignedDuration::from_hours(24))
                        .ok()?,
                    time,
                ),
                false => Some(today),
            }
        }
        [date] => at(day(date)?, Time::midnight()),
        [date, time] => at(day(date)?, hour(time)?),
        _ => None,
    }
}

/// A height in m from "120", "120 m" or "400 ft".
pub fn read_height(text: &str) -> Option<f64> {
    let text = text.trim().to_lowercase().replace(',', ".");
    let number = text.trim_end_matches(|c: char| c.is_alphabetic() || c == '\'');
    let unit = match text[number.len()..].trim() {
        "" | "m" => 1.0,
        "ft" | "feet" | "foot" | "fuß" | "'" => 0.3048,
        _ => return None,
    };
    let height = number.trim().parse::<f64>().ok()? * unit;
    (height.abs() < 9000.0).then_some(height)
}

/// The length of a track, if it is not as long as usual.
fn seconds(choice: &str) -> Option<f64> {
    let number = choice.trim_end_matches(" min").parse::<f64>();
    number.ok().map(|m| m * 60.0)
}

/// Whether a place is in the square of a grid locator.
fn fits(grid: &str, place: &Location) -> bool {
    let grid = grid.trim().to_ascii_uppercase();
    Location::from_grid(&grid).is_some()
        && place.fine_grid().to_ascii_uppercase().starts_with(&grid)
}

impl Station {
    /// The time that the maps, tables and charts are about: now, or the one somebody chose.
    pub fn sky_time(&self) -> f64 {
        let now = now();
        self.sat.maps.clock.map_or(now, |c| c.time(now))
    }

    /// Whether that is another time than now.
    pub fn is_sky_elsewhen(&self) -> bool {
        self.sat.maps.clock.is_some()
    }

    /// Seconds of the sky in a second.
    pub fn sky_speed(&self) -> f64 {
        self.sat.maps.clock.map_or(1.0, |c| c.speed)
    }

    pub fn set_sky_time(&mut self, time: f64) {
        let now = now();
        self.sat.maps.clock = Some(Clock {
            shown: time.clamp(now - FURTHEST, now + FURTHEST),
            set: now,
            speed: self.sky_speed(),
        });
        self.sat.maps.open = true;
        self.tablet.ahead = false;
    }

    /// Goes so many seconds on, or back.
    pub fn step_sky(&mut self, seconds: f64) {
        self.set_sky_time(self.sky_time() + seconds);
    }

    pub fn set_sky_speed(&mut self, speed: f64) {
        self.set_sky_time(self.sky_time());
        if let Some(clock) = &mut self.sat.maps.clock {
            clock.speed = speed;
        }
    }

    /// The maps show what is there now, and the slider goes along with the time again.
    pub fn back_to_now(&mut self) {
        self.sat.maps.clock = None;
        self.sat.maps.open = false;
        self.tablet.ahead = false;
        if self.editing == Some(AT) {
            self.editing = None;
        }
    }

    /// Takes a time as somebody writes it, in the zone of the other times on the screen.
    pub fn read_sky_time(&self, text: &str) -> Result<f64, String> {
        let zone = match self.option(units::TIMES) {
            units::LOCAL => TimeZone::system(),
            _ => TimeZone::UTC,
        };
        self.read_time_in(text, zone)
    }

    /// The same for other programs, whose times are always in UTC.
    pub fn read_time_in_utc(&self, text: &str) -> Result<f64, String> {
        self.read_time_in(text, TimeZone::UTC)
    }

    fn read_time_in(&self, text: &str, zone: TimeZone) -> Result<f64, String> {
        let from = match text.trim().starts_with(['+', '-']) {
            true => self.sky_time(),
            false => now(),
        };
        read_time(text, from, zone)
            .ok_or_else(|| format!("\"{text}\" is no time such as 19:30 or 2027-01-31 19:30"))
    }

    /// The same with what was typed.
    pub fn go_to_typed_time(&mut self) {
        let typed = self.text(AT).trim().to_string();
        if typed.is_empty() {
            return self.back_to_now();
        }
        match self.read_sky_time(&typed) {
            Ok(time) => {
                self.texts.insert(AT, String::new());
                self.editing = None;
                self.set_sky_time(time);
            }
            Err(e) => self.say(e),
        }
    }

    /// The pass of a satellite that is running at a time or comes next, also if that time is another one than now.
    pub fn pass_at(&self, satellite: usize, time: f64) -> Option<Pass> {
        if !self.is_sky_elsewhen() {
            return match self.sky.outlook(satellite, now()) {
                Outlook::Pass(pass) => Some(*pass),
                _ => None,
            };
        }
        let (home, orbit) = (self.sky.home()?, self.sky.orbit(satellite)?);
        if orbit.stationary {
            return None;
        }
        let mut known = self.sat.maps.passes.borrow_mut();
        let old = known.get(&satellite).filter(|k| {
            (k.from..k.until).contains(&time) && k.home == home && k.epoch == orbit.epoch
        });
        if let Some(old) = old {
            return old.pass;
        }
        let next = next_passes(orbit, &home, time, time + AHEAD, 0.0, 1);
        let pass = next.first().map(|p| Pass {
            // It is none of those in the list.
            number: usize::MAX,
            satellite,
            rise: p.rise,
            set: p.set,
            top: p.top,
            highest: p.highest,
            azimuths: p.azimuths,
        });
        let known_now = Known {
            from: time,
            until: pass.map_or(time + DAY, |p| p.set),
            home,
            epoch: orbit.epoch,
            pass,
        };
        known.insert(satellite, known_now);
        pass
    }

    /// Whether the orbit of a satellite is too old or too new for the time that is shown.
    pub fn is_sky_too_far(&self, satellite: usize) -> bool {
        let epoch = self.sky.epoch(satellite, self.sky_time());
        self.is_sky_elsewhen() && epoch.is_some_and(|e| e.1)
    }

    /// The satellites that are drawn with their track, the followed one first.
    pub fn plotted(&self) -> Vec<usize> {
        let mut all = vec![self.tracked];
        all.extend(
            self.plotted_too()
                .into_iter()
                .filter(|i| *i != self.tracked),
        );
        all
    }

    /// Those of them that somebody chose.
    pub fn plotted_too(&self) -> Vec<usize> {
        let numbers = self.text(PLOTTED).split(',');
        let numbers = numbers.filter_map(|n| n.trim().parse::<u64>().ok());
        numbers
            .filter_map(|n| SATELLITES.iter().position(|s| s.number == n))
            .take(MOST)
            .collect()
    }

    /// Draws a satellite with its track, or as a point again.
    pub fn plot_or_not(&mut self, satellite: usize) {
        let mut all = self.plotted_too();
        match all.iter().position(|i| *i == satellite) {
            Some(place) => _ = all.remove(place),
            None if all.len() >= MOST => {
                return self.say(format!(
                    "{MOST} satellites beside the followed one are the most"
                ));
            }
            None => all.push(satellite),
        }
        self.plot(&all);
    }

    pub fn plot(&mut self, satellites: &[usize]) {
        let numbers = satellites.iter().take(MOST).map(|i| SATELLITES[*i].number);
        let numbers: Vec<_> = numbers.map(|n| n.to_string()).collect();
        self.texts.insert(PLOTTED, numbers.join(","));
        self.unsaved = true;
    }

    /// Satellites whose orbit is needed although they need not be in the list.
    pub fn satellites_on_maps(&self) -> Vec<usize> {
        let mut all = self.plotted_too();
        all.extend(self.satellite_windows());
        all
    }

    /// The way over the ground before and after a time, as long as somebody wants it.
    pub fn sat_ways(&self, satellite: usize, time: f64) -> Ways {
        let (before, after) = (self.option(BEFORE), self.option(AFTER));
        let epoch = self.sky.orbit(satellite).map_or(0.0, |o| o.epoch);
        let key = ((time / 2.0).floor() as i64, before, after, epoch.to_bits());
        let mut kept = self.sat.maps.ways.borrow_mut();
        if let Some((_, ways)) = kept.get(&satellite).filter(|w| w.0 == key) {
            return ways.clone();
        }
        let [before, after] = [before, after].map(seconds);
        let ways = self.sky.track(satellite, time, before, after);
        let ways = Rc::new(ways);
        kept.insert(satellite, (key, ways.clone()));
        ways
    }

    /// The same in seconds, for one that moves.
    fn track_seconds(&self, satellite: usize) -> [f64; 2] {
        let orbit = self.sky.orbit(satellite).filter(|o| !o.stationary);
        let turn = orbit.map_or(0.0, |o| o.period.min(12.0 * HOUR));
        let wanted = [BEFORE, AFTER].map(|name| seconds(self.option(name)));
        match orbit {
            Some(_) => [
                wanted[0].unwrap_or(turn * 0.45),
                wanted[1].unwrap_or(turn * 1.5),
            ],
            None => [0.0; 2],
        }
    }

    // Windows

    /// The satellites that have a window of their own.
    pub fn satellite_windows(&self) -> Vec<usize> {
        let keys = self.config.windows.keys();
        let numbers = keys.filter_map(|key| match Module::from_key(key) {
            Some(Module::Satellite(number)) => Some(number),
            _ => None,
        });
        numbers
            .filter_map(|n| SATELLITES.iter().position(|s| s.number == n))
            .collect()
    }

    pub fn open_satellite_window(&mut self, satellite: usize) {
        if crate::MOBILE {
            return self.say("There is room for one window only here");
        }
        // Only what is in the list is known again after a start.
        if !self.has_satellite(satellite) && !SATELLITES[satellite].is_body() {
            self.star(satellite);
        }
        self.take_out(Module::Satellite(SATELLITES[satellite].number));
    }

    // The own place

    /// The place that was typed exactly, as long as it is in the square of the grid locator.
    pub fn exact_place(&self) -> Option<Location> {
        let place = Location::read(self.text(PLACE))?;
        fits(self.text("Grid locator"), &place).then_some(place)
    }

    /// Fills in the grid locator of a typed place, and forgets the place after another locator was entered.
    pub fn fit_place(&mut self) {
        let typed = self.text(PLACE).trim().to_string();
        let new = typed != self.sat.maps.place;
        self.sat.maps.place.clone_from(&typed);
        let Some(place) = Location::read(&typed) else {
            return;
        };
        if fits(self.text("Grid locator"), &place) {
            return;
        }
        if new {
            let grid = place.fine_grid().to_ascii_uppercase();
            self.texts.insert("Grid locator", grid);
            self.unsaved = true;
        } else if self.editing != Some("Grid locator") {
            self.texts.insert(PLACE, String::new());
            self.sat.maps.place.clear();
            self.unsaved = true;
        }
    }

    /// Runs all the time.
    fn follow_maps(&mut self, now: f64) {
        if self.ticks == 1 {
            // A locator from another device can be newer than what was typed here.
            self.sat.maps.place = self.text(PLACE).trim().to_string();
        }
        self.fit_place();
        self.follow_earth(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 24 December 2026, 12:34:56 UTC.
    const NOW: f64 = 1_798_115_696.0;

    #[test]
    fn reads_times_as_people_write_them() {
        let read = |text| read_time(text, NOW, TimeZone::UTC);
        let day = NOW - NOW % DAY;
        assert_eq!(read("19:30"), Some(day + 19.5 * HOUR));
        // Already over, so it is tomorrow.
        assert_eq!(read("6:00"), Some(day + 30.0 * HOUR));
        assert_eq!(read("2026-12-25 01:02:03"), Some(day + DAY + 3723.0));
        assert_eq!(read("2026-12-25T01:02Z"), Some(day + DAY + 3720.0));
        assert_eq!(read("25.12.2026 1:02"), Some(day + DAY + 3720.0));
        assert_eq!(read("25.12."), Some(day + DAY));
        assert_eq!(read("+3 h"), Some(NOW + 3.0 * HOUR));
        assert_eq!(read("-90min"), Some(NOW - 1.5 * HOUR));
        for wrong in ["", "soon", "25:00", "2026-02-30 12:00", "+3 x", "1 2 3"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
        // Berlin is an hour ahead in winter.
        if let Ok(zone) = TimeZone::get("Europe/Berlin") {
            assert_eq!(read_time("19:30", NOW, zone), Some(day + 18.5 * HOUR));
        }
    }

    #[test]
    fn reads_heights_in_metres_and_feet() {
        assert_eq!(read_height("120"), Some(120.0));
        assert_eq!(read_height("120,5 m"), Some(120.5));
        assert_eq!(read_height("1000 ft").map(f64::round), Some(305.0));
        assert_eq!(read_height("1000ft").map(f64::round), Some(305.0));
        for wrong in ["", "high", "12 km", "99999"] {
            assert_eq!(read_height(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_locator_counts_until_it_is_another_square() {
        let place = Location::read("50.4512, 9.1034").unwrap();
        assert!(fits("JO40", &place) && fits(" jo40nk", &place));
        assert!(!fits("JO41", &place) && !fits("", &place) && !fits("JO4", &place));
    }

    #[test]
    fn the_clock_runs_at_its_speed() {
        let clock = |speed| Clock {
            shown: 1000.0,
            set: NOW,
            speed,
        };
        let after = |speed| clock(speed).time(NOW + 10.0);
        assert_eq!(
            [after(0.0), after(1.0), after(60.0)],
            [1000.0, 1010.0, 1600.0]
        );
    }
}
