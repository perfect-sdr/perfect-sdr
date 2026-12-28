// SPDX-License-Identifier: MPL-2.0

//! Where the orbits of the satellites come from, for other programs.

use std::path::Path;

use serde_json::{Value, json};

use super::{Given, Tool, tool, utc};
use crate::orbit::SATELLITES;
use crate::sat::sources::{FOLDER, READY, label};
use crate::station::Station;

pub const TOOL: Tool = tool(
    "orbits",
    false,
    "Orbital elements of the satellites: where they come from, how old they are, own files and own addresses with whole \
     lists. Of each satellite the newest elements count, wherever they come from. Always returns the state: the sources \
     with the time of the last download and what went wrong, the files, the age and source of each satellite in the list, and \
     which satellites could be removed. Files and downloads are read behind it, so call it again a second later. How often \
     it loads by itself is the option Orbit data; the switches Orbits from CelesTrak and Orbits from SatNOGS belong to \
     it, and the option Remove when older than. Satellites from files and lists are found with find of the tool satellite.",
    &[
        (
            "action",
            "string",
            "state (default), update (loads what can be newer), elements (all numbers and the lines of a satellite), \
             add_address, remove_address, use_address (with on), add_text (elements as TLE, CSV or JSON), add_file (copies a \
             file into the folder), folder (reads another folder), reload (reads the files again), remove_old (takes \
             the satellites named in satellites out of the list) or reload_list (loads the list of all satellites again)",
        ),
        (
            "satellite",
            "string",
            "For elements: name or catalog number, default is the followed one",
        ),
        (
            "address",
            "string",
            "An http or https address, or the name of one of the ready ones, such as AMSAT or CelesTrak, weather",
        ),
        (
            "instead",
            "string",
            "For add_address: the address in the list that it replaces",
        ),
        ("on", "boolean", "For use_address: whether it is used"),
        ("text", "string", "For add_text"),
        (
            "path",
            "string",
            "For add_file and folder. An empty path is the usual folder",
        ),
        (
            "satellites",
            "string",
            "For remove_old: names from can_be_removed, separated by commas",
        ),
    ],
);

/// An address, or the one that a short name stands for.
fn address(text: &str) -> String {
    let ready = READY.iter().find(|r| r.0.eq_ignore_ascii_case(text.trim()));
    ready.map_or(text.trim(), |r| r.1).into()
}

impl Station {
    pub(super) fn orbits_command(&mut self, given: &Given) -> Result<Value, String> {
        let text = |name: &str| given.text(name);
        let needs = |name: &str| text(name)?.ok_or(format!("This needs {name}"));
        let mut done = None;
        match text("action")?.as_deref() {
            None | Some("state") => {}
            Some("update") => self.update_orbits(),
            Some("elements") => return self.elements_state(text("satellite")?),
            Some("add_address") => {
                let instead = text("instead")?.map(|a| address(&a));
                let new = address(&needs("address")?);
                done = Some(self.add_orbit_address(&new, instead.as_deref())?);
            }
            Some("remove_address") => {
                done = Some(self.remove_orbit_address(&address(&needs("address")?))?);
            }
            Some("use_address") => {
                let on = given.truth("on")?.ok_or("This needs on")?;
                self.use_orbit_address(&address(&needs("address")?), on)?;
            }
            Some("add_text") => done = Some(self.add_orbit_text(&needs("text")?)?),
            Some("add_file") => done = Some(self.add_orbit_file(Path::new(&needs("path")?))?),
            Some("folder") => match needs("path")?.trim() {
                "" => {
                    self.texts.insert(FOLDER, String::new());
                    self.unsaved = true;
                }
                path if Path::new(path).is_dir() => self.use_orbit_folder(Path::new(path)),
                path => return Err(format!("There is no folder {path}")),
            },
            Some("reload") => self.reload_orbit_files(),
            Some("remove_old") => {
                let names = needs("satellites")?;
                let names: Vec<&str> = names.split(',').map(str::trim).collect();
                let old = self.old_satellites().into_iter();
                let old = old.filter(|o| names.contains(&SATELLITES[o.0].name));
                let numbers: Vec<u64> = old.map(|o| SATELLITES[o.0].number).collect();
                if numbers.len() < names.len() {
                    return Err("Only satellites in can_be_removed can be removed".into());
                }
                done = Some(self.remove_satellites(&numbers)?);
            }
            Some("reload_list") => self.reload_catalog(),
            Some(_) => {
                return Err(
                    "action must be state, update, elements, add_address, remove_address, use_address, add_text, \
                     add_file, folder, reload, remove_old or reload_list"
                        .into(),
                );
            }
        }
        let mut state = self.orbits_state();
        if let Some(done) = done {
            state["done"] = done.into();
        }
        Ok(state)
    }

    fn orbits_state(&self) -> Value {
        let log = &self.sky.log.sources;
        let source = |name: &str, on: bool| {
            let fetch = log.get(name).cloned().unwrap_or_default();
            let time = |t: f64| (t > 0.0).then(|| utc(t));
            json!({
                "name": if name.contains("://") { label(name) } else { name.into() }, "used": on,
                "loaded": time(fetch.time), "tried": time(fetch.tried), "satellites": fetch.count,
                "problem": fetch.problem,
            })
        };
        let usual = &self.sky.sources;
        let usual = [
            source(crate::orbit_data::FIRST, usual.first.is_some()),
            source(crate::orbit_data::SECOND, usual.second.is_some()),
        ];
        let addresses = self.orbit_addresses().into_iter().map(|a| {
            let mut it = source(&a.address, a.on);
            it["address"] = a.address.into();
            it
        });
        let own = self.sat.sources.parts.iter().filter(|p| p.own);
        let files = own.map(|p| {
            json!({"name": p.label, "satellites": p.count, "written": utc(p.time), "problem": p.problem})
        });
        let mut shown = self.satellites_wanted();
        if !shown.contains(&self.tracked) {
            shown.push(self.tracked);
        }
        let satellites = shown.into_iter().map(|i| {
            let days = self.orbit_age(i).map(|a| (a / 8640.0).round() / 10.0);
            json!({
                "name": SATELLITES[i].name, "number": SATELLITES[i].number, "source": self.orbit_source(i),
                "age_days": days, "old": self.has_old_orbit(i),
            })
        });
        let old = self.old_satellites().into_iter();
        let old = old.map(|(i, why)| json!({"name": SATELLITES[i].name, "why": why}));
        json!({
            "loading": self.sky.is_loading(),
            "reading_files": self.is_reading_orbits(),
            "sources": usual,
            "addresses": addresses.collect::<Vec<_>>(),
            "ready_addresses": READY.map(|r| r.0),
            "folder": self.orbit_folder(),
            "files": files.collect::<Vec<_>>(),
            "satellites": satellites.collect::<Vec<_>>(),
            "can_be_removed": old.collect::<Vec<_>>(),
            "list_of_all_satellites": self.list_words(),
            "message": self.notice.as_ref().map(|n| n.0.as_str()),
        })
    }

    fn elements_state(&mut self, wanted: Option<String>) -> Result<Value, String> {
        let index = match wanted {
            None => self.tracked,
            Some(name) => {
                let known = SATELLITES
                    .iter()
                    .position(|s| s.name.eq_ignore_ascii_case(name.trim()));
                let number = name.trim().parse().ok();
                known
                    .or_else(|| self.learn_orbit(number?))
                    .ok_or(format!("There is no satellite {name}"))?
            }
        };
        let satellite = &SATELLITES[index];
        let (element, k) = self
            .elements(index)
            .ok_or(format!("There are no elements of {}", satellite.name))?;
        Ok(json!({
            "name": satellite.name, "number": element.number, "epoch": utc(element.epoch),
            "age_days": self.orbit_age(index).map(|a| (a / 8640.0).round() / 10.0),
            "old": self.has_old_orbit(index),
            "inclination_deg": k.inclination, "ascending_node_deg": k.node, "eccentricity": k.eccentricity,
            "argument_of_perigee_deg": k.perigee, "mean_anomaly_deg": k.anomaly, "turns_per_day": k.motion,
            "change_of_turns_per_day2": k.change, "drag": k.drag,
            "source": self.orbit_source(index), "loaded": utc(element.time), "lines": element.text,
        }))
    }
}
