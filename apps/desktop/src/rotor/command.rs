// SPDX-License-Identifier: MPL-2.0

//! The rotator for assistants: the tool `rotator`, and its part of the state.

use serde_json::{Value, json};

use super::*;
use crate::commands::Given;
use places::Goal;

/// So much of the record is told at most.
const LINES: usize = 200;

const ACTIONS: &str = "action must be state, connect, disconnect, stop, stop_all, park, long_path, contact, follow, stay, \
     add, delete, move_up, move_down, keep, forget, countries, bearing, log, clear_log, save_log, send or speed";

impl Station {
    pub fn rotator_state(&self) -> Value {
        let status = &self.antenna.status;
        let tenth = |n: f64| (n * 10.0).round() / 10.0;
        let place = |aim: Option<Aim>| {
            aim.map(|a| {
                let (azimuth, elevation) = a.looks();
                json!({
                    "azimuth": tenth(azimuth),
                    "elevation": a.elevation.map(|_| tenth(elevation)),
                    "over_the_top": a.elevation.is_some_and(|e| e > 90.0),
                })
            })
        };
        let plan = self.antenna.plan.as_ref().map(|p| {
            json!({
                "satellite": SATELLITES[p.satellite].name,
                "way": match p.route.way {
                    Way::Straight => "straight",
                    Way::Flipped => "flipped",
                    Way::Over => "over the top",
                },
                "largest_error": tenth(p.route.worst),
            })
        });
        let rotators = self.rotators();
        let name = rotators.iter().find(|r| r.chosen).map(|r| r.name.clone());
        let rotators: Vec<_> = rotators
            .into_iter()
            .map(|r| {
                json!({
                    "name": r.name, "chosen": r.chosen, "on": r.on, "connected": r.connected, "points": r.place,
                    "bands": r.bands,
                })
            })
            .collect();
        let headings: Vec<_> = self
            .headings()
            .into_iter()
            .map(|h| json!({"name": h.name, "place": h.place}))
            .collect();
        let doors = self.doors().into_iter();
        let doors: serde_json::Map<_, _> = doors
            .map(|(name, state)| (name.to_string(), json!(state.unwrap_or("Closed".into()))))
            .collect();
        json!({
            "name": name,
            "on": self.is_on(SWITCH),
            "connected": status.connection == Connection::Connected,
            "status": self.rotator_words(),
            "position": place(status.position),
            "target": place(status.target),
            "moving": status.moving,
            "path": if self.takes_long_path() { "long" } else { "short" },
            "follows": self.is_on(FOLLOW).then(|| SATELLITES[self.tracked].name),
            "pass": plan,
            "rotators": rotators,
            "kept_directions": headings,
            "other_programs": doors,
            "tracks_with": self.tracker_words(),
        })
    }

    fn bearing_state(&self, text: &str) -> Result<Value, String> {
        let way = |w: perfect_sdr_entity::Way| json!({"azimuth": w.bearing.round() % 360.0, "km": w.km.round()});
        Ok(match self.read_goal(text)? {
            Goal::Direction(azimuth, elevation) => {
                json!({"azimuth": azimuth, "elevation": elevation})
            }
            Goal::Place { name, at } => {
                let short = self.way_to_place(&at);
                let short = short.ok_or("Enter the grid locator of your station first")?;
                json!({
                    "place": name, "grid": at.grid(), "short_path": way(short), "long_path": way(short.long()),
                })
            }
        })
    }

    /// The tool `rotator`.
    pub fn rotator_command(&mut self, given: &Given) -> Result<Value, String> {
        let action = given.text("action")?;
        let (azimuth, elevation) = (given.number("azimuth")?, given.number("elevation")?);
        let (grid, to) = (given.text("grid")?, given.text("to")?);
        let name = given.text("name")?;
        if usize::from(azimuth.is_some()) + usize::from(grid.is_some()) + usize::from(to.is_some())
            > 1
        {
            return Err("Give one of azimuth, grid and to".into());
        }
        if azimuth.is_none() && elevation.is_some() {
            return Err("elevation needs azimuth".into());
        }
        if azimuth.is_some_and(|a| !(-360.0..=720.0).contains(&a)) {
            return Err("azimuth is not possible".into());
        }
        let action = action.as_deref();
        let long = match given.text("path")?.as_deref() {
            None => None,
            Some("short") => Some(SHORT),
            Some("long") => Some(LONG),
            Some(_) => return Err("path must be short or long".into()),
        };
        if action == Some("add") {
            self.add_rotator(name.as_deref().unwrap_or_default())?;
            return Ok(self.rotator_state());
        }
        if let Some(name) = name {
            self.choose_rotator_named(&name)?;
        }
        if let Some(path) = long {
            self.set_option(PATH, path);
        }
        let chosen = |s: &Self| s.rotators().iter().position(|r| r.chosen).unwrap_or(0);
        let need = |to: &Option<String>| to.clone().ok_or("to is missing");
        match action {
            None | Some("state") => {}
            Some("connect" | "disconnect") => {
                if self.is_on(SWITCH) != (action == Some("connect")) {
                    self.toggle(SWITCH);
                }
                self.follow_rotator();
            }
            Some("stop") => self.stop_antenna()?,
            Some("stop_all") => self.stop_all_rotators()?,
            Some("park") => self.park_antenna_now()?,
            Some("long_path") => self.turn_antenna_around()?,
            Some("contact") => self.turn_antenna_to_contact()?,
            Some("follow" | "stay") => {
                if self.is_on(FOLLOW) != (action == Some("follow")) {
                    self.toggle(FOLLOW);
                }
            }
            Some("delete") => {
                self.remove_rotator(chosen(self))?;
            }
            Some("move_up" | "move_down") => {
                self.move_rotator(chosen(self), action == Some("move_up"));
            }
            Some("keep") => {
                let name = given.text("heading")?.unwrap_or_default();
                let place = to.or(grid).or(azimuth.map(|a| match elevation {
                    Some(e) => format!("{a} {e}"),
                    None => a.to_string(),
                }));
                self.add_heading(&name, &place.unwrap_or_default())?;
                return Ok(self.rotator_state());
            }
            Some("forget") => {
                let name = given.text("heading")?;
                self.remove_heading(&name.ok_or("heading is missing")?)?;
            }
            Some("countries") => {
                self.texts.insert(FOUND, to.unwrap_or_default());
                let all = self.antenna_countries().into_iter().map(|(entity, way)| {
                    json!({
                        "name": entity.name, "prefix": entity.prefix,
                        "azimuth": way.map(|w| w.bearing.round() % 360.0), "km": way.map(|w| w.km.round()),
                    })
                });
                return Ok(json!({"countries": all.collect::<Vec<_>>()}));
            }
            Some("bearing") => {
                let text = match grid {
                    Some(grid) => grid,
                    None => need(&to)?,
                };
                return self.bearing_state(&text);
            }
            Some("log") => {
                let text = self.rotator_log_text();
                let lines: Vec<_> = text.lines().rev().take(LINES).collect();
                return Ok(json!({"newest_first": lines}));
            }
            Some("clear_log") => self.clear_rotator_log(),
            Some("save_log") => {
                let folder = crate::files::folder(crate::files::Folder::Documents)?;
                let path = self.write_rotator_log(&folder)?;
                return Ok(json!({"file": path.display().to_string()}));
            }
            Some("send") => {
                let text = given.text("command")?.ok_or("command is missing")?;
                self.send_to_rotator(&text, false)?;
            }
            Some("speed") => {
                let step = given.number("speed")?.ok_or("speed is missing")?;
                let most = protocol(self.option(TYPE)).speeds();
                if most == 0 {
                    return Err("The speed of this rotator cannot be set from here".into());
                }
                let step = format!("{step}");
                let all = Self::entries(MOTOR).into_iter().take(usize::from(most) + 1);
                let step = all.into_iter().skip(1).find(|e| *e == step);
                let step = step.ok_or(format!("speed goes from 1 to {most}"))?;
                self.set_option(MOTOR, step);
            }
            Some(_) => return Err(ACTIONS.into()),
        }
        if let Some(azimuth) = azimuth {
            self.turn_antenna(azimuth, elevation)?;
        }
        if let Some(grid) = grid {
            let place = Location::from_grid(&grid);
            self.turn_antenna_to(&place.ok_or(format!("\"{grid}\" is no grid locator"))?)?;
        }
        if let Some(to) = to {
            self.turn_antenna_as(&to)?;
        }
        Ok(self.rotator_state())
    }
}
