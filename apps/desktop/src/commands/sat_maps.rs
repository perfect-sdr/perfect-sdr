// SPDX-License-Identifier: MPL-2.0

//! The sky at another time, what is on the maps, and other stations, for other programs.

use serde_json::{Value, json};

use super::{Given, Tool, find, tool, utc};
use crate::orbit::{MOON, SATELLITES, SUN};
use crate::sat::maps::{MOST, PLOTTED, scene::place_words};
use crate::sat::together::{self, DAYS, LOWEST, WHICH};
use crate::station::Station;

/// Times with others in an answer if no other number is asked for.
const USUAL: usize = 50;

pub const TOOL: Tool = tool(
    "sky",
    false,
    "The sky at any time, the maps of the satellites, and other stations. Returns where the satellites of the map, the sun \
     and the moon are, seen from the station of the user, and the other stations. Setting time changes what the Satellites \
     screen shows (maps, tables, sky plot), not the radio, the antenna, alarms or recordings; time=now ends that. How the \
     maps look is changed with set: Track before now, Track after now, Labels on the map, Picture of the satellite map, Sun and moon on the \
     map, Other stations on the map, Footprint, Names, Night, Google Earth file.",
    &[
        (
            "time",
            "string",
            "now, a time in UTC as 2026-12-24T19:30 or 19:30, or a step from the time that is shown, as +10 min, -1 h or +2 d",
        ),
        (
            "speed",
            "number",
            "How fast the clock of the sky runs after a time was set: 0 (it stands), 1, 10 or 60",
        ),
        (
            "satellites",
            "string",
            "Names, with commas, of the satellites drawn with their track beside the followed one, up to five. none draws only that one",
        ),
        (
            "window",
            "string",
            "Name of a satellite that gets a window of its own with map, numbers and passes. The followed one keeps the radio",
        ),
        (
            "add_station",
            "string",
            "Callsign or name of another station to add or to change",
        ),
        (
            "place",
            "string",
            "For add_station: a grid locator, or latitude and longitude as 50.45, 9.10. Without it the place comes from the logbook, a spot or the country",
        ),
        (
            "remove_station",
            "string",
            "Name of a station to take off the list",
        ),
        (
            "tick",
            "string",
            "Names, with commas, of the stations that count for the map and for with_others. none unticks all",
        ),
        (
            "with_others",
            "boolean",
            "Also returns when a satellite is in view of the user and of all ticked stations at the same time. If calculating is true, ask again a second later",
        ),
        (
            "which",
            "string",
            "For with_others: The followed one, or All in the list",
        ),
        (
            "days",
            "integer",
            "For with_others: 1, 2, 3, 7, 14, 30 or 99 days ahead",
        ),
        (
            "lowest_degrees",
            "integer",
            "For with_others: the lowest elevation for everybody: 0, 3, 5, 10, 15, 20 or 30",
        ),
        ("limit", "integer", "Most times to return, default 50"),
        (
            "google_earth",
            "boolean",
            "true writes the file for Google Earth and opens it with the program installed for it",
        ),
    ],
);

fn names(list: &str) -> impl Iterator<Item = &str> {
    let all = list.split(',').map(str::trim);
    all.filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("none"))
}

fn satellite(name: &str) -> Result<usize, String> {
    let all = SATELLITES.iter().enumerate();
    Ok(find("satellite", name, all, |s| s.1.name)?.0)
}

impl Station {
    pub(super) fn sky_command(&mut self, given: &Given) -> Result<Value, String> {
        if let Some(list) = given.text("satellites")? {
            let all = names(&list).map(satellite);
            let all = all.collect::<Result<Vec<_>, _>>()?;
            if all.len() > MOST {
                return Err(format!("{MOST} satellites are the most"));
            }
            self.plot(&all);
        }
        if let Some(time) = given.text("time")? {
            match time.trim().eq_ignore_ascii_case("now") {
                true => self.back_to_now(),
                false => {
                    let time = self.read_time_in_utc(&time)?;
                    self.set_sky_time(time);
                }
            }
        }
        if let Some(speed) = given.number("speed")? {
            if !(0.0..=3600.0).contains(&speed) {
                return Err("speed must be 0 to 3600".into());
            }
            self.set_sky_speed(speed);
        }
        let place = given.text("place")?;
        let mut note = None;
        match given.text("add_station")? {
            Some(name) => {
                note = Some(self.put_station(None, &name, &place.unwrap_or_default())?);
            }
            None if place.is_some() => return Err("place needs add_station".into()),
            None => {}
        }
        if let Some(name) = given.text("remove_station")? {
            let index = self.station_named(&name)?;
            self.remove_station(index);
        }
        if let Some(list) = given.text("tick")? {
            let on = names(&list).map(|n| self.station_named(n));
            let on = on.collect::<Result<Vec<_>, _>>()?;
            for (i, station) in self.other_stations().into_iter().enumerate() {
                if station.on != on.contains(&i) {
                    self.tick_station(i);
                }
            }
        }
        if let Some(which) = given.text("which")? {
            self.set_by_name(WHICH, &which.into())?;
        }
        if let Some(days) = given.whole("days")? {
            let words = if days == 1 { "day" } else { "days" };
            self.set_by_name(DAYS, &format!("{days} {words}").into())?;
        }
        if let Some(lowest) = given.whole("lowest_degrees")? {
            self.set_by_name(LOWEST, &format!("{lowest}°").into())?;
        }
        if let Some(name) = given.text("window")? {
            self.open_satellite_window(satellite(&name)?);
        }
        if given.truth("google_earth")? == Some(true) {
            self.open_earth();
        }
        let mut state = self.sky_state();
        if let Some(note) = note {
            state["note"] = note.into();
        }
        if given.truth("with_others")? == Some(true) {
            self.ask_together();
            let limit = given.whole("limit")?.unwrap_or(USUAL);
            state["with_others"] = self.together_state(limit);
        }
        Ok(state)
    }

    fn station_named(&self, name: &str) -> Result<usize, String> {
        let all = self.other_stations().into_iter().enumerate();
        Ok(find("station", name, all, |s| &s.1.name)?.0)
    }

    fn sky_state(&self) -> Value {
        let time = self.sky_time();
        let place = |index: usize| {
            let (at, view) = (self.sky.at(index, time), self.sky.view(index, time));
            json!({
                "name": SATELLITES[index].name,
                "above": at.as_ref().map(|p| place_words(p.latitude, p.longitude)),
                "latitude": at.as_ref().map(|p| hundredth(p.latitude)),
                "longitude": at.as_ref().map(|p| hundredth(p.longitude)),
                "height_km": at.as_ref().map(|p| p.height.round()),
                "azimuth": view.as_ref().map(|v| hundredth(v.azimuth)),
                "elevation": view.as_ref().map(|v| hundredth(v.elevation)),
                "distance_km": view.as_ref().map(|v| v.distance.round()),
            })
        };
        let body = |number: u64| {
            let index = SATELLITES.iter().position(|s| s.number == number);
            index.map(place)
        };
        let next = self.pass_at(self.tracked, time).map(|p| {
            json!({
                "rises_utc": utc(p.rise), "sets_utc": utc(p.set), "highest_degrees": p.highest.round(),
            })
        });
        let stations = self.other_stations().into_iter().map(|s| {
            let at = s.location();
            json!({
                "name": s.name, "place": s.place, "ticked": s.on, "grid": at.map(|l| l.grid()),
                "latitude": at.map(|l| l.latitude), "longitude": at.map(|l| l.longitude),
            })
        });
        json!({
            "time_utc": utc(time),
            "is_now": !self.is_sky_elsewhen(),
            "speed": self.sky_speed(),
            "orbit_data_too_far": self.is_sky_too_far(self.tracked),
            "satellites": self.plotted().into_iter().map(place).collect::<Vec<_>>(),
            "drawn_beside_the_followed": self.text(PLOTTED),
            "pass_of_the_followed": next,
            "sun": body(SUN),
            "moon": body(MOON),
            "stations": stations.collect::<Vec<_>>(),
            "windows": self.satellite_windows().iter().map(|i| SATELLITES[*i].name).collect::<Vec<_>>(),
            "google_earth": self.earth_state(),
            "view": self.sat.view.label(),
        })
    }

    fn together_state(&self, limit: usize) -> Value {
        let found = self.together_now();
        let mut names = vec![self.own_name()];
        names.extend(self.stations_ticked().into_iter().map(|s| s.name));
        let times = found.iter().take(limit).map(|c| {
            let views = names.iter().zip(&c.views).map(|(name, v)| {
                json!({"station": name, "azimuth": v.0.round(), "elevation": v.1.round()})
            });
            json!({
                "satellite": SATELLITES[c.satellite].name, "from_utc": utc(c.from), "to_utc": utc(c.to),
                "seconds": (c.to - c.from).round(), "best_utc": utc(c.best), "at_best": views.collect::<Vec<_>>(),
            })
        });
        let calculating = self.together_progress().is_some();
        json!({
            "calculating": calculating,
            "note": found.is_empty().then(|| self.together_note()),
            "which": self.option(together::WHICH),
            "days": self.option(DAYS),
            "lowest": self.option(LOWEST),
            "count": found.len(),
            "times": times.collect::<Vec<_>>(),
        })
    }
}

fn hundredth(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}
