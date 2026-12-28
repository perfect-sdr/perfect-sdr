// SPDX-License-Identifier: MPL-2.0

//! The tables of the satellites for other programs: where they are, the next passes, and the schedule of all.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Given, Tool, find, tool, utc};
use crate::orbit::{Pass, SATELLITES};
use crate::sat::View;
use crate::sat::tables::{Here, Way, heading};
use crate::station::{Station, now};

/// Lines of an answer if no other number is asked for.
const USUAL: usize = 20;
/// The window stands still while a program waits, so not for long.
const PATIENCE: Duration = Duration::from_millis(1500);
/// Points along a pass in an answer.
const POINTS: usize = 40;

pub const TOOL: Tool = tool(
    "passes",
    false,
    "Tables of the satellites in the list: which are in the sky now and where, the next passes of one satellite up to a year ahead, all \
     passes of the next hours, or the course of one pass. Times are in UTC, distances in km. Azimuths are at the rise, at the highest \
     point and at the set. doubtful means that the orbit data is more than two weeks from that time. It can also choose a pass \
     on the screen, and copy, save or print the table that is shown there. What the screen shows is set with set: In the sky now \
     shows, Number of passes, Schedule length, Second curve, Lowest pass, Pass chart.",
    &[
        (
            "table",
            "string",
            "now, next (default), schedule or pass (the course of the chosen pass)",
        ),
        (
            "satellite",
            "string",
            "For next: its name. Default is the one that is followed",
        ),
        ("count", "integer", "For next: 1 to 1000 passes, default 20"),
        (
            "lowest_degrees",
            "number",
            "For next and schedule: leaves out passes that stay below. Default as in the app",
        ),
        ("hours", "number", "For schedule: 1 to 96, default 24"),
        (
            "within_min",
            "number",
            "For now: only satellites in view, or that rise within so many minutes",
        ),
        (
            "format",
            "string",
            "json (default), text, csv, or calendar for next and schedule. The others than json have the units and the kind of time chosen in the app",
        ),
        (
            "action",
            "string",
            "list (default), choose (the first pass of the satellite that ends after at_utc), next or previous (from the chosen pass), \
             show (opens the table in the app), copy, save_text, save_csv, save_calendar or print (what the app shows)",
        ),
        (
            "at_utc",
            "string",
            "For choose, such as 2026-12-24T18:30. Default is now",
        ),
    ],
);

/// Seconds since 1970 of a time such as 2026-12-24T18:30, with or without seconds and Z.
fn moment(text: &str) -> Option<f64> {
    let text = text.trim().trim_end_matches('Z').replace(' ', "T");
    let time: jiff::civil::DateTime = text.parse().ok()?;
    let time = jiff::tz::TimeZone::UTC.to_timestamp(time).ok()?;
    Some(time.as_second() as f64)
}

impl Station {
    pub(super) fn passes_command(&mut self, given: &Given) -> Result<Value, String> {
        let table = given.text("table")?.unwrap_or("next".into());
        let satellite = match given.text("satellite")? {
            Some(name) => {
                find("satellite", &name, SATELLITES.iter().enumerate(), |s| {
                    s.1.name
                })?
                .0
            }
            None => self.tracked,
        };
        let action = given.text("action")?.unwrap_or("list".into());
        let way = match action.as_str() {
            "copy" => Some(Way::Copy),
            "save_text" => Some(Way::Text),
            "save_csv" => Some(Way::Csv),
            "save_calendar" => Some(Way::Calendar),
            "print" => Some(Way::Print),
            _ => None,
        };
        if way.is_some() || action == "show" {
            let view = match table.as_str() {
                "now" => View::Now,
                "schedule" => View::Schedule,
                "next" => View::Passes,
                _ => View::Map,
            };
            if satellite != self.tracked {
                self.track(satellite);
            }
            self.show_sat(view);
            if let Some(way) = way {
                self.take_along(way);
            }
            return Ok(json!({"shown": view.label()}));
        }
        match action.as_str() {
            "list" => {}
            "next" => self.step_pass(1),
            "previous" => self.step_pass(-1),
            "choose" => {
                let time = match given.text("at_utc")? {
                    Some(text) => moment(&text).ok_or("Write at_utc like 2026-12-24T18:30")?,
                    None => now(),
                };
                let mut question = self
                    .next_question(satellite, 1)
                    .ok_or("Your location is missing, or the orbit of the satellite")?;
                (question.from, question.until) = (time, time + 20.0 * 86_400.0);
                question.lowest = given.number("lowest_degrees")?.unwrap_or(0.0);
                self.sat.tables.asked.ask(question);
                self.sat.tables.asked.wait(PATIENCE);
                let pass = self.sat.tables.asked.passes().first().copied();
                self.choose_sat_pass(&pass.ok_or("There is no such pass")?);
            }
            _ => {
                return Err("action must be list, choose, next, previous, show, copy, save_text, save_csv, save_calendar or print".into());
            }
        }
        let format = given.text("format")?.unwrap_or("json".into());
        if !["json", "text", "csv", "calendar"].contains(&format.as_str()) {
            return Err("format must be json, text, csv or calendar".into());
        }
        let table = match action.as_str() {
            "list" => table.as_str(),
            _ => "pass",
        };
        match table {
            "now" => self.now_answer(given.number("within_min")?, &format),
            "pass" => {
                let pass = self.pass_in_view().ok_or("No pass is chosen")?;
                Ok(self.pass_course(&pass))
            }
            "next" | "schedule" => {
                let one = table == "next";
                let mut question = match one {
                    true => {
                        let count = given.whole("count")?.unwrap_or(USUAL);
                        self.next_question(satellite, count.clamp(1, 1000))
                    }
                    false => {
                        let hours = given.number("hours")?.unwrap_or(24.0).clamp(1.0, 96.0);
                        self.question(&self.satellites_wanted(), hours * 3600.0)
                    }
                }
                .ok_or("Your location is missing")?;
                if let Some(lowest) = given.number("lowest_degrees")? {
                    question.lowest = lowest.clamp(0.0, 90.0);
                }
                let time = question.from;
                if one && question.orbits.is_empty() {
                    return Err(self.orbit_note(satellite));
                }
                self.sat.tables.asked.ask(question);
                self.sat.tables.asked.wait(PATIENCE);
                let complete = !self.sat.tables.asked.is_busy();
                let passes: Vec<Pass> = self.sat.tables.asked.passes().to_vec();
                let sheet = |s: &Self| s.pass_sheet(&passes, one.then_some(satellite));
                Ok(match format.as_str() {
                    "text" => json!({"complete": complete, "text": sheet(self).text()}),
                    "csv" => json!({"complete": complete, "csv": sheet(self).csv()}),
                    "calendar" => {
                        json!({"complete": complete, "calendar": self.pass_calendar(&passes)})
                    }
                    _ => {
                        let passes: Vec<Value> =
                            passes.iter().map(|p| self.pass_json(p, time)).collect();
                        json!({
                            "complete": complete,
                            "satellite": one.then(|| SATELLITES[satellite].name),
                            "orbit_data": one.then(|| self.orbit_note(satellite)),
                            "found": passes.len(),
                            "passes": passes,
                        })
                    }
                })
            }
            _ => Err("table must be now, next, schedule or pass".into()),
        }
    }

    fn now_answer(&mut self, within: Option<f64>, format: &str) -> Result<Value, String> {
        let time = self.sky_time();
        let mut sheet = self.sky_sheet();
        let mut rows = self.sky_rows();
        if let Some(minutes) = within {
            let near =
                |h: &Here| h.is_up() || h.pass.is_some_and(|p| p.rise - time <= minutes * 60.0);
            rows.retain(near);
            sheet.rows = rows.iter().map(|h| self.sky_cells(h)).collect();
        }
        Ok(match format {
            "text" => json!({"text": sheet.text()}),
            "csv" => json!({"csv": sheet.csv()}),
            "calendar" => return Err("The table now has no calendar".into()),
            _ => {
                let rows = rows.iter().map(|h| self.here_json(h, time));
                json!({"time": utc(time), "satellites": rows.collect::<Vec<_>>()})
            }
        })
    }

    fn here_json(&self, h: &Here, time: f64) -> Value {
        let round = |n: f64| (n * 100.0).round() / 100.0;
        json!({
            "satellite": SATELLITES[h.satellite].name,
            "in_view": h.is_up(),
            "azimuth": h.seen.map(|v| round(v.azimuth)),
            "elevation": h.seen.map(|v| round(v.elevation)),
            "direction": h.at.filter(|_| h.fixed.is_none()).map(|p| heading(&p)),
            "stands_still": h.fixed.is_some(),
            "rises_in_s": h.pass.filter(|_| !h.is_up()).map(|p| (p.rise - time).round()),
            "sets_in_s": h.pass.map(|p| (p.set - time).round()),
            "latitude": h.at.map(|p| round(p.latitude)),
            "longitude": h.at.map(|p| round(p.longitude)),
            "distance_km": h.seen.map(|v| v.distance.round()),
            "height_km": h.at.map(|p| p.height.round()),
            "range_rate_km_s": h.seen.map(|v| round(v.speed)),
            "doppler_khz": h.doppler.map(round),
        })
    }

    fn pass_json(&self, p: &Pass, time: f64) -> Value {
        let [rise, top, set] = p.azimuths.map(f64::round);
        json!({
            "satellite": p.satellite().name,
            "rises_utc": utc(p.rise),
            "highest_utc": utc(p.top),
            "sets_utc": utc(p.set),
            "rises_in_s": (p.rise - time).round(),
            "highest_degrees": (p.highest * 10.0).round() / 10.0,
            "azimuth_rise": rise,
            "azimuth_highest": top,
            "azimuth_set": set,
            "length_s": (p.set - p.rise).round(),
            "record": self.will_record(p),
            "doubtful": self.is_doubtful(p.satellite, p.rise),
        })
    }

    /// The chosen pass and where the satellite is during it.
    fn pass_course(&self, pass: &Pass) -> Value {
        let spots = self.curve(pass);
        let every = (spots.len() / POINTS).max(1);
        let round = |n: f64| (n * 10.0).round() / 10.0;
        let points = spots.iter().step_by(every).map(|s| {
            json!({
                "utc": utc(s.time), "azimuth": round(s.azimuth), "elevation": round(s.elevation),
                "height_km": s.height.round(), "distance_km": s.distance.round(),
            })
        });
        let mut answer = self.pass_json(pass, self.sky_time());
        answer["course"] = points.collect();
        answer["shown_moment"] = json!(self.spot_words(pass));
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::moment;

    #[test]
    fn reads_a_moment() {
        for text in ["2026-12-24T12:34:56Z", "2026-12-24 12:34:56"] {
            assert_eq!(moment(text), Some(1_798_115_696.0));
        }
        assert_eq!(moment("2026-12-24T12:34"), Some(1_798_115_640.0));
        assert_eq!(moment("tomorrow"), None);
    }
}
