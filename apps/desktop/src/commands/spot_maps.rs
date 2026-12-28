// SPDX-License-Identifier: MPL-2.0

//! The band maps, the overview and the console of the DX cluster for other programs.

use perfect_sdr_cluster::{BANDS, Bulletin, Node, Topic};
use serde_json::{Value, json};

use super::{Given, utc};
use crate::cluster::maps;
use crate::station::Station;

/// So many lines and bulletins are in an answer if no other number is asked for.
const USUAL: usize = 100;

fn one_of(all: Vec<&'static str>, given: &str, what: &str) -> Result<&'static str, String> {
    let found = all.iter().find(|a| a.eq_ignore_ascii_case(given.trim()));
    let names = || format!("{what} must be one of {}", all.join(", "));
    found.copied().ok_or_else(names)
}

fn bulletin(b: &Bulletin) -> Value {
    let mut value = json!({
        "time": utc(b.time), "from": b.from, "kind": b.topic.label(), "text": b.text,
    });
    match &b.topic {
        Topic::Announcement { to } => value["to"] = json!(to),
        Topic::Wwv { sfi, a, k } => {
            (value["sfi"], value["a"], value["k"]) = (json!(sfi), json!(a), json!(k));
        }
        Topic::Wcy {
            k,
            expected_k,
            a,
            r,
            sfi,
            sa,
            gmf,
            aurora,
        } => {
            (value["sfi"], value["a"], value["k"]) = (json!(sfi), json!(a), json!(k));
            (value["expected_k"], value["sunspots"]) = (json!(expected_k), json!(r));
            (value["sun"], value["field"]) = (json!(sa), json!(gmf));
            value["aurora"] = json!(aurora);
        }
        Topic::Talk => {}
    }
    value
}

impl Station {
    /// Does what the tool `spots` was asked for if it is one of the things here.
    pub(super) fn spot_maps_command(&mut self, given: &Given) -> Result<Option<Value>, String> {
        let action = given.text("action")?;
        let limit = given.whole("limit")?.unwrap_or(USUAL);
        Ok(Some(match action.as_deref() {
            Some("maps") => self.maps_state(),
            Some("add_map") => {
                let map = self.add_map().ok_or("There are ten band maps already")?;
                self.cluster.maps.open = None;
                self.map_from(map, given)?;
                self.maps_state()
            }
            Some("change_map") => {
                let map = self.given_map(given)?;
                self.map_from(map, given)?;
                self.maps_state()
            }
            Some("remove_map") => {
                let map = self.given_map(given)?;
                self.remove_map(map)?;
                self.maps_state()
            }
            Some(step @ ("next" | "previous" | "next_new" | "previous_new")) => {
                self.step_spot(step.starts_with("next"), step.ends_with("_new"));
                let said = self.notice.as_ref().map(|n| n.0.clone());
                json!({"said": said, "frequency_hz": self.receiver_hz()})
            }
            Some("fill") => json!({"said": self.take_here()?}),
            Some("overview") => self.overview_state(limit),
            Some("announce") => {
                let text = given.text("comment")?.ok_or("announce needs comment")?;
                let everywhere = given.truth("everywhere")?.unwrap_or(false);
                self.choose_given_node(given)?;
                json!({"said": self.announce(&text, everywhere)?})
            }
            Some("console") => {
                self.choose_given_node(given)?;
                if let Some(line) = given.text("line")? {
                    self.send_to_node(&line)?;
                }
                let nodes = self.cluster.nodes.iter();
                let nodes: Vec<_> = nodes.map(|n| n.login().address.clone()).collect();
                let mut lines = self.console_node().map(Node::lines).unwrap_or_default();
                let lines = lines.split_off(lines.len().saturating_sub(limit));
                json!({"nodes": nodes, "lines": lines})
            }
            _ => return Ok(None),
        }))
    }

    fn receiver_hz(&self) -> Option<f64> {
        let at = crate::choice::At::On(crate::station::Screen::Receive);
        self.seen_at(at, |s| Some(s.on_air(s.receiver()?)))
    }

    fn choose_given_node(&mut self, given: &Given) -> Result<(), String> {
        let Some(address) = given.text("node")? else {
            return Ok(());
        };
        let mut nodes = self.cluster.nodes.iter();
        let same = |n: &Node| n.login().address == address.trim();
        let place = nodes.position(same).ok_or("This node is not connected")?;
        self.choose_console(place);
        Ok(())
    }

    fn given_map(&self, given: &Given) -> Result<usize, String> {
        let number = given.whole("map")?.unwrap_or(1);
        let count = self.band_maps().len();
        match (1..=count).contains(&number) {
            true => Ok(number - 1),
            false => Err(format!("map must be from 1 to {count}")),
        }
    }

    fn map_from(&mut self, map: usize, given: &Given) -> Result<(), String> {
        let chosen = |name, all, what| -> Result<Option<&'static str>, String> {
            let text = given.text(name)?;
            text.map(|t| one_of(all, &t, what)).transpose()
        };
        let band = chosen("map_band", maps::bands(), "map_band")?;
        let filter = chosen("map_filter", maps::filters(), "map_filter")?;
        let age = chosen("map_age", maps::ages(), "map_age")?;
        let part = given.number("from_hz")?.zip(given.number("to_hz")?);
        let whole = given.truth("whole")? == Some(true) || band.is_some();
        self.change_map(map, |m| {
            m.band = band.unwrap_or(m.band);
            m.age = age.unwrap_or(m.age);
            if let Some(filter) = filter {
                m.filter = filter.into();
            }
        });
        if whole || part.is_some() {
            self.show_part(map, part);
        }
        Ok(())
    }

    fn maps_state(&self) -> Value {
        let maps = self.band_maps();
        let all = maps.iter().enumerate().map(|(i, m)| {
            let (low, high) = self.part_of_map(i);
            json!({
                "map": i + 1, "map_band": m.band, "shows": BANDS[self.band_of_map(i)].name, "map_filter": m.filter,
                "map_age": m.age, "from_hz": low, "to_hz": high,
            })
        });
        json!({"maps": all.collect::<Vec<_>>()})
    }

    fn overview_state(&self, limit: usize) -> Value {
        let bands = self.action().into_iter();
        let bands = bands.map(|(b, count)| json!({"band": BANDS[b].name, "spots": count}));
        let hearers = self.hearers();
        let heard = hearers.iter().take(limit).map(|r| {
            json!({
                "time": utc(r.time), "receiver": r.receiver, "grid": r.receiver_grid, "frequency_hz": r.frequency,
                "mode": r.mode, "snr_db": r.level,
            })
        });
        let bulletins = self.cluster.bulletins.iter().take(limit).map(bulletin);
        json!({
            "bands_last_hour": bands.collect::<Vec<_>>(),
            "bulletins": bulletins.collect::<Vec<_>>(),
            "who_hears_me": heard.collect::<Vec<_>>(),
            "callsign_here": self.spot_here().map(|s| &s.call),
        })
    }
}
