// SPDX-License-Identifier: MPL-2.0

//! What is known of each satellite, for other programs: the table, frequencies, groups, links.

use serde_json::{Value, json};

use super::{Given, Tool, find, tool, utc};
use crate::catalog::Only;
use crate::orbit::SATELLITES;
use crate::sat::lists::{
    ARM, COMMENT, Column, DOWN, Kind, MODES, NAME, SEND_MODES, Scope, TONE, UP, WIDTH, mhz_text,
};
use crate::station::Station;

/// Satellites in an answer if no other number is asked for.
const USUAL: usize = 50;

pub const TOOL: Tool = tool(
    "satellite_data",
    false,
    "What is known of the satellites, and changes of it: the view Satellite data. Returns the table (favorites, all satellites or one group, sorted) \
     and everything about the followed satellite: its frequencies with their numbers, groups, links and the age of its orbit. \
     Changed frequencies are used everywhere at once and stay until reset. A satellite is a favorite or not apart from that. \
     The option Satellites shown of set limits lists, map and passes to All, Amateur, Weather or the name of a group.",
    &[
        (
            "action",
            "string",
            "table (default), add_frequency, change_frequency, delete_frequency, move_up, move_down, reset (back to the values of the database), \
             add_satellite (number and name), delete_satellite (one that was added by hand), star, unstar, star_table, unstar_table (all in the table), \
             star_working (every satellite that works in the amateur service), add_group, rename_group, delete_group, put_in_group, take_out_of_group, \
             add_link, delete_link, open_link (in the browser) or undo (the last change)",
        ),
        (
            "satellite",
            "string",
            "Name or catalog number. It is followed from then on; default is the followed one",
        ),
        (
            "number",
            "number",
            "For add_satellite: the NORAD catalog number",
        ),
        (
            "name",
            "string",
            "Of the frequency, the new satellite, the link, or the new name of the group",
        ),
        (
            "frequency",
            "number",
            "Which frequency of the satellite, the first is 1. For delete_link and open_link: which link",
        ),
        ("kind", "string", "Beacon, Repeater or Transponder"),
        ("down_mhz", "number", "On which the satellite sends"),
        ("up_mhz", "number", "On which one sends to it"),
        ("width_khz", "number", "How wide a transponder is"),
        (
            "inverting",
            "boolean",
            "Whether a transponder turns the band around",
        ),
        ("mode", "string", "To receive, such as NFM, USB, CW or SSTV"),
        (
            "send_mode",
            "string",
            "NFM, USB, LSB, CW, AM, or an empty text if it follows from mode",
        ),
        ("tone_hz", "number", "CTCSS tone of a repeater, 0 for none"),
        (
            "arming_tone_hz",
            "number",
            "The tone that switches a repeater on before, 0 for none",
        ),
        ("comment", "string", "About the frequency"),
        ("group", "string", "The name of a group"),
        ("address", "string", "For add_link: http or https"),
        (
            "show",
            "string",
            "Which satellites the table has: Favorites, All satellites, or the name of a group",
        ),
        (
            "only",
            "string",
            "All, Working, RX+TX, SSTV, Weather or Fixed",
        ),
        ("find", "string", "A part of the name, or the number"),
        (
            "sort",
            "string",
            "Favorite, Name, Number, Frequencies, State, Age of orbit, Source, Groups or Links",
        ),
        ("descending", "boolean", "Turns the order around"),
        ("limit", "number", "Most lines to return, default 50"),
    ],
);

impl Station {
    pub(super) fn satellite_data_command(&mut self, given: &Given) -> Result<Value, String> {
        let limit = given.whole("limit")?.unwrap_or(USUAL);
        let action = given.text("action")?.unwrap_or("table".into());
        if let Some(name) = given.text("satellite")? {
            self.follow_named(&name)?;
        }
        self.table_command(given)?;
        let index = self.tracked;
        let name = given.text("name")?;
        let named = || name.clone().ok_or(format!("{action} needs name"));
        let group = |s: &Self| {
            let name = given
                .text("group")?
                .ok_or(format!("{action} needs group"))?;
            s.group_named(&name)
        };
        let place = |count: usize| -> Result<usize, String> {
            let place = given.whole("frequency")?;
            let place = place.ok_or(format!("{action} needs frequency"))?;
            let place = place.checked_sub(1).filter(|p| *p < count);
            place.ok_or(format!("There are {count}, the first is 1"))
        };
        let count = SATELLITES[index].channels.len();
        match action.as_str() {
            "table" => {}
            "add_frequency" => {
                self.new_sat_channel();
                self.fill_from(given, name)?;
            }
            "change_frequency" => {
                self.open_channel(place(count)?);
                self.fill_from(given, name)?;
            }
            "delete_frequency" => self.delete_sat_channel(place(count)?),
            "move_up" => self.move_channel(place(count)?, true),
            "move_down" => self.move_channel(place(count)?, false),
            "reset" => self.reset_channels(index),
            "add_satellite" => {
                let number = given
                    .text("number")?
                    .ok_or("add_satellite needs number and name")?;
                self.add_by_hand(&number, &name.unwrap_or_default())?;
            }
            "delete_satellite" => {
                if !self.is_by_hand(index) {
                    return Err(format!(
                        "{} was not added by hand. Use unstar",
                        SATELLITES[index].name
                    ));
                }
                self.delete_by_hand(index);
            }
            "star" => self.set_favorite(index, true),
            "unstar" => self.set_favorite(index, false),
            "star_table" => self.star_rows(true),
            "unstar_table" => self.star_rows(false),
            "star_working" => self.star_working(),
            "add_group" => {
                let name = given.text("group")?.or(name);
                self.add_group(&name.ok_or("add_group needs group")?)?;
            }
            "rename_group" => {
                let id = group(self)?;
                self.rename_group(&id, &named()?)?;
            }
            "delete_group" => {
                let id = group(self)?;
                self.delete_group(&id);
            }
            "put_in_group" | "take_out_of_group" => {
                let id = group(self)?;
                let number = SATELLITES[index].number;
                self.put_in_group(&id, number, action == "put_in_group");
            }
            "add_link" => {
                let address = given.text("address")?.ok_or("add_link needs address")?;
                self.add_link(index, &address, &name.unwrap_or_default())?;
            }
            "delete_link" => {
                let links = self.satellite_links(index);
                let own = links[place(links.len())?].own;
                self.remove_link(index, own.ok_or("Only links that were added can go")?);
            }
            "open_link" => {
                let links = self.satellite_links(index);
                let link = links[place(links.len())?].clone();
                self.open_satellite_link(&link);
            }
            "undo" => self.undo_satellites(),
            _ => return Err(format!("There is no action \"{action}\"")),
        }
        Ok(self.satellite_data(limit))
    }

    /// Follows a satellite by its name or its number, also one of the whole list.
    fn follow_named(&mut self, name: &str) -> Result<(), String> {
        let same = |other: &str| other.to_lowercase() == name.trim().to_lowercase();
        let number = name.trim().parse::<u64>().ok();
        let known = SATELLITES.iter().enumerate();
        let known = known
            .filter(|(i, _)| !self.is_deleted(*i))
            .find(|(_, s)| Some(s.number) == number || same(s.name))
            .map(|s| s.0);
        if let Some(index) = known {
            self.track(index);
            return Ok(());
        }
        let entry = self.all_satellites(name, Only::All).into_iter().next();
        let entry = entry.ok_or(format!("There is no satellite \"{name}\""))?;
        self.open_entry(&entry);
        Ok(())
    }

    fn group_named(&self, name: &str) -> Result<String, String> {
        let groups = self.sat.lists.groups.iter();
        Ok(find("group", name, groups, |g| g.name)?.id.clone())
    }

    /// What the table shows and how it is sorted.
    fn table_command(&mut self, given: &Given) -> Result<(), String> {
        if let Some(name) = given.text("show")? {
            self.sat.lists.scope = match name.to_lowercase().as_str() {
                "favorites" => Scope::Favorites,
                "all" | "all satellites" => Scope::All,
                _ => Scope::Group(self.group_named(&name)?),
            };
        }
        if let Some(name) = given.text("only")? {
            let all = [
                ("All", Only::All),
                ("Working", Only::Working),
                ("RX+TX", Only::Talk),
                ("SSTV", Only::Pictures),
                ("Weather", Only::Weather),
                ("Fixed", Only::Fixed),
            ];
            self.sat.lists.only = find("filter", &name, all, |o| o.0)?.1;
        }
        if let Some(text) = given.text("find")? {
            self.texts.insert(crate::sat::lists::FIND, text);
        }
        if let Some(name) = given.text("sort")? {
            let column = find("column", &name, Column::ALL, |c| c.label())?;
            self.sat.lists.sort = (column, false);
        }
        if let Some(back) = given.truth("descending")? {
            self.sat.lists.sort.1 = back;
        }
        if self.sat.lists.scope == Scope::All {
            self.load_catalog();
        }
        Ok(())
    }

    /// Puts what was given into the open form and saves it.
    fn fill_from(&mut self, given: &Given, name: Option<String>) -> Result<(), String> {
        let done = self.fill_and_save(given, name);
        self.sat.lists.form = None;
        done
    }

    fn fill_and_save(&mut self, given: &Given, name: Option<String>) -> Result<(), String> {
        for (argument, field) in [
            ("down_mhz", DOWN),
            ("up_mhz", UP),
            ("width_khz", WIDTH),
            ("tone_hz", TONE),
            ("arming_tone_hz", ARM),
        ] {
            if let Some(value) = given.number(argument)? {
                let text = match argument {
                    "down_mhz" | "up_mhz" => mhz_text(value),
                    _ => value.to_string(),
                };
                self.texts.insert(field, text);
            }
        }
        for (value, field) in [(name, NAME), (given.text("comment")?, COMMENT)] {
            if let Some(value) = value {
                self.texts.insert(field, value);
            }
        }
        let kind = given.text("kind")?;
        let kind = kind.map(|k| find("kind", &k, Kind::ALL, |k| k.label()));
        let kind = kind.transpose()?;
        let inverting = given.truth("inverting")?;
        let mode = given.text("mode")?;
        let mode = mode.map(|m| find("mode", &m, MODES, |m| m)).transpose()?;
        let send = given.text("send_mode")?;
        let send = send.map(|m| match m.trim().is_empty() {
            true => Ok(""),
            false => find("send_mode", &m, SEND_MODES, |m| m),
        });
        let send = send.transpose()?;
        let up = given.number("up_mhz")?.is_some();
        if let Some(form) = &mut self.sat.lists.form {
            if up && form.kind == Kind::Beacon {
                form.kind = Kind::Repeater;
            }
            form.kind = kind.unwrap_or(form.kind);
            form.straight = inverting.map_or(form.straight, |i| !i);
            form.mode = mode.unwrap_or(form.mode);
            form.send_mode = send.unwrap_or(form.send_mode);
        }
        self.save_sat_channel()
    }

    fn satellite_data(&self, limit: usize) -> Value {
        let lists = &self.sat.lists;
        let rows = self.data_rows();
        let table: Vec<Value> = rows
            .iter()
            .take(limit)
            .map(|r| {
                json!({
                    "number": r.number(), "name": r.entry.name, "favorite": r.favorite,
                    "frequencies": r.entry.frequencies(), "bands": r.entry.bands(), "state": r.state,
                    "age_of_orbit_days": r.age.map(|a| (a / 864.0).round() / 100.0), "source": r.source,
                    "groups": self.groups_of(r.number()), "links": r.links,
                })
            })
            .collect();
        let groups = lists.groups.iter();
        let groups: Vec<Value> = groups
            .map(|g| json!({"name": g.name, "satellites": g.numbers}))
            .collect();
        json!({
            "loading": self.catalog.is_loading(),
            "problem": self.catalog.problem,
            "show": match &lists.scope {
                Scope::Favorites => "Favorites",
                Scope::All => "All satellites",
                Scope::Group(id) => lists.group(id).map_or("", |g| g.name),
            },
            "found": rows.len(),
            "table": table,
            "groups": groups,
            "can_undo": lists.can_undo(),
            "satellite": self.known_data(self.tracked),
        })
    }

    fn known_data(&self, index: usize) -> Value {
        let satellite = &SATELLITES[index];
        let channels = satellite.channels.iter().enumerate();
        let channels = channels.map(|(i, c)| {
            json!({
                "frequency": i + 1, "name": c.name, "kind": Kind::of(c).label(), "down_mhz": c.down,
                "up_mhz": c.up.parse::<f64>().ok(), "width_khz": c.width, "inverting": c.width > 0.0 && !c.straight,
                "mode": c.mode, "send_mode": c.send_mode, "tone_hz": c.tone, "arming_tone_hz": c.arm,
                "comment": c.comment,
            })
        });
        let links = self.satellite_links(index).into_iter().enumerate();
        let links = links.map(|(i, l)| {
            json!({"link": i + 1, "name": l.name, "address": l.address, "added": l.own.is_some()})
        });
        let now = crate::station::now();
        json!({
            "name": satellite.name,
            "number": satellite.number,
            "favorite": self.has_satellite(index),
            "added_by_hand": self.is_by_hand(index),
            "own_frequencies": self.has_own_channels(index),
            "frequencies": channels.collect::<Vec<_>>(),
            "groups": self.groups_of(satellite.number),
            "links": links.collect::<Vec<_>>(),
            "orbit_from_utc": self.sky.epoch(index, now).map(|e| utc(e.0)),
            "source": self.orbit_source(index),
        })
    }
}
