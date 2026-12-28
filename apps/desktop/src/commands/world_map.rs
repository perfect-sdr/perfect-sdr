// SPDX-License-Identifier: MPL-2.0

//! The maps of the world and the Radio Screen for other programs.

use std::path::Path;

use perfect_sdr_orbit::Location;
use perfect_sdr_propagation::sun;
use serde_json::{Value, json};

use super::{Given, Tool, tool};
use crate::station::Station;

pub const TOOL: Tool = tool(
    "world_map",
    false,
    "The maps of the world on the Propagation screen and in the logbook. Tells day and night: where the sun is straight \
     above, sunrise, sunset and the grey line at the station and at a place, for now or another time. Marks a place on the \
     map with its distance and direction, and can turn the antenna there. How the maps look are options and switches for \
     set: Map view (Flat or Around me), Night, Grey line, Grey line by day, Grey line by night, Place of the sun, Grid \
     squares, Highest frequency, Frequency for nearby, Coverage, Aurora, Absorption. Contacts for Google Earth: the logbook \
     tool exports them as Map (KML) or Map (GeoJSON).",
    &[
        (
            "time",
            "string",
            "The maps show this time, such as 2026-12-28 14:00 in UTC, until it is set to now",
        ),
        (
            "place",
            "string",
            "Grid locator of the place to mark, or none",
        ),
        (
            "turn_antenna",
            "boolean",
            "Also turn the antenna to the marked place",
        ),
        (
            "picture",
            "string",
            "Path of a picture of the whole earth, twice as wide as high, as the ground of the maps, or none",
        ),
        (
            "radio_screen",
            "boolean",
            "Show or close the Radio Screen, a map with the clocks and the frequencies of the radio in large letters",
        ),
    ],
);

fn is_none(text: &str) -> bool {
    text.trim().is_empty() || text.trim().eq_ignore_ascii_case("none")
}

impl Station {
    pub(super) fn world_map_command(&mut self, given: &Given) -> Result<Value, String> {
        if let Some(time) = given.text("time")? {
            self.read_map_time(&time)?;
        }
        if let Some(place) = given.text("place")? {
            let place = match is_none(&place) {
                true => None,
                false => {
                    let found = Location::from_grid(place.trim());
                    let found = found.ok_or(format!("\"{place}\" is no grid locator"))?;
                    Some((found.latitude, found.longitude))
                }
            };
            self.pick_place(place);
        }
        if given.truth("turn_antenna")? == Some(true) {
            let picked = self.picked().ok_or("There is no marked place")?;
            let way = picked
                .way
                .ok_or("Enter the grid locator of your station first")?;
            self.turn_antenna(way.1, None)?;
        }
        if let Some(picture) = given.text("picture")? {
            match is_none(&picture) {
                true => self.drop_map_picture(),
                false => drop(self.use_map_picture(Path::new(&picture))?),
            }
        }
        match given.truth("radio_screen")? {
            Some(true) => self.show_radio_screen(),
            Some(false) => self.close_radio_screen(),
            None => {}
        }
        Ok(self.world_map_state())
    }

    fn world_map_state(&self) -> Value {
        let time = self.map_time();
        let above = sun::place(time);
        let round = |v: f64| (v * 10.0).round() / 10.0;
        let hour = crate::station::clock_at;
        let light = |at| {
            let day = sun::day(at, time);
            json!({
                "light": sun::light(at, time).label(), "sun_height_degrees": round(sun::height(at, time)),
                "sunrise_utc": day.rise.map(hour), "sunset_utc": day.set.map(hour),
            })
        };
        let place = self.picked().map(|p| {
            json!({
                "grid": p.grid, "km": p.way.map(|w| w.0.round()), "bearing": p.way.map(|w| w.1.round()),
                "sun": light(p.at),
                "grey_line_at_both_ends_utc": p.both.map(|b| [hour(b.0), hour(b.1)]),
            })
        });
        json!({
            "time": self.map_time_words(),
            "sun_above": {"latitude": round(above.0), "longitude": round(above.1)},
            "station": self.home_point().map(light),
            "place": place,
            "own_picture": self.has_map_picture(),
            "radio_screen": self.radio_screen.open,
        })
    }
}
