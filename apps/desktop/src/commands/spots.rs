// SPDX-License-Identifier: MPL-2.0

//! DX spots for other programs.

use perfect_sdr_cluster::Spot;
use serde_json::{Value, json};

use super::{Given, Tool, tool, utc};
use crate::cluster::{AGE, BAND, FIND, MODE, POTA, PROGRAM, SET, SOURCE, SWITCH, WORTH};
use crate::station::Station;

/// Spots in an answer if no other number is asked for.
const USUAL: usize = 50;

pub const TOOL: Tool = tool(
    "spots",
    false,
    "Who is on the air where: spots of a DX cluster, of Parks on the Air and of PSK Reporter. Returns the state of the \
     sources and the spots that fit the filters, the newest first; worked says what a contact would bring: New country, New band, New mode, New, Worked (another band or mode) or In log. \
     The filters stay and also count on the screen. The sources are off at first: set the switches DX cluster, Skimmer \
     spots and POTA spots and the option PSK Reporter with set. The switch Alarm for new countries, and the texts Cluster address, Cluster commands and Spot \
     alarm belong to it. A cluster gets the callsign of the user, PSK Reporter the callsign or four letters of the locator.",
    &[
        (
            "action",
            "string",
            "list (default), connect or disconnect (the DX cluster), tune (to the station in call), turn (the antenna to the station in call), send (tells \
             everybody on the cluster about a station, only for one that is really heard), command (a line for the \
             node), clear, look_up, log (begins a contact), earlier (its older spots), park (spots it in its park again at Parks on the \
             Air, only if it is heard now), remove, leave_out or leave_out_spotter (never shown again), all with call; \
             list_text, save (the list as a file), filters (the own ones as TOML), save_filter or delete_filter. Alarms: alarms (lists them), save_alarm (definition; with title it changes that one), delete_alarm, \
             switch_alarm, copy_alarm, move_alarm (title), silence (minutes 0, 15 or 60, without it until 0 comes), test_alarms (line: which would ring and why), \
             test_way (tells a test in the ways that are set on the page Alarms of the settings), test_mail. Nodes: nodes (lists them), save_node (definition, password), delete_node, move_node, \
             choose_node, connect_node_too (title or address), load_nodes (the newest list). For the band maps: maps \
             (lists them), add_map, change_map and remove_map; next, previous, \
             next_new and previous_new (tune to the next spot on the band, or the next that is new for the logbook); \
             fill (writes the callsign at the tuned frequency into the log line). Also overview (spots per band, \
             announcements, reports about the sun, who hears the user), console (the last lines of a node, and sends \
             line to it) and announce (says comment to everybody on the node)",
        ),
        ("map", "number", "Which band map, from 1, the default"),
        (
            "map_band",
            "string",
            "For a band map: such as 40 m, As the list, As received or Second receiver",
        ),
        (
            "map_filter",
            "string",
            "For a band map: As the list or the name of a filter, such as CW",
        ),
        (
            "map_age",
            "string",
            "For a band map: As the list, 5 min to 2 h, or No limit",
        ),
        (
            "from_hz",
            "number",
            "For a band map: shows the part of the band from here",
        ),
        ("to_hz", "number", "to here"),
        ("whole", "boolean", "For a band map: shows the whole band"),
        (
            "node",
            "string",
            "For console and announce: the address of the node, default is the chosen one",
        ),
        (
            "everywhere",
            "boolean",
            "For announce: to all nodes in the world and not only this one. Ask the user first",
        ),
        (
            "title",
            "string",
            "The title of an alarm, a node or, for delete_filter, a filter",
        ),
        (
            "definition",
            "string",
            "An alarm or a node in TOML, as the actions alarms and nodes return them",
        ),
        (
            "to",
            "string",
            "For move_alarm and move_node: up (default) or down",
        ),
        ("minutes", "number", "For silence"),
        ("password", "string", "For save_node. It is never returned"),
        ("call", "string", "For tune, turn and send: the callsign"),
        (
            "frequency_hz",
            "number",
            "For send: where it is heard, default is the frequency of the receiver. For tune and turn: which of its spots",
        ),
        (
            "qsx_hz",
            "number",
            "For send: where the station listens, if that is another frequency",
        ),
        (
            "comment",
            "string",
            "For send: up to 30 letters. Also for park",
        ),
        (
            "filter",
            "string",
            "The named filter of the list, such as All, HF or an own one",
        ),
        (
            "filter_text",
            "string",
            "For save_filter: TOML as filters returns it. One with the same title is replaced",
        ),
        (
            "line",
            "string",
            "For command, such as sh/dx 20. The answer is in cluster_lines a moment later",
        ),
        ("band", "string", "Such as 20 m, All or As received"),
        (
            "mode",
            "string",
            "All, CW, Voice, \"FT8, FT4\" (one choice) or Other data",
        ),
        ("activity", "string", "All, POTA, SOTA, IOTA or WWFF"),
        (
            "source",
            "string",
            "All, DX cluster, Skimmer, POTA or PSK Reporter",
        ),
        (
            "worth",
            "string",
            "All, New countries, \"New countries, bands, modes\" (one choice) or Not in the log",
        ),
        ("age", "string", "15 min, 30 min, 1 h or 2 h"),
        (
            "find",
            "string",
            "A part of the callsign, country, comment, reference or place",
        ),
        ("limit", "number", "Most spots to return, default 50"),
    ],
);

impl Station {
    pub(super) fn spots_command(&mut self, given: &Given) -> Result<Value, String> {
        given.check(&TOOL)?;
        if let Some(answer) = self.alarm_command(given)? {
            return Ok(answer);
        }
        for (argument, name) in [
            ("filter", SET),
            ("band", BAND),
            ("mode", MODE),
            ("activity", PROGRAM),
            ("source", SOURCE),
            ("worth", WORTH),
            ("age", AGE),
            ("find", FIND),
        ] {
            if let Some(value) = given.text(argument)? {
                self.set_by_name(name, &value.into())?;
            }
        }
        if let Some(answer) = self.spot_list_command(given)? {
            return Ok(answer);
        }
        if let Some(answer) = self.spot_maps_command(given)? {
            return Ok(answer);
        }
        let call = given.text("call")?.map(|c| c.trim().to_uppercase());
        let hz = given.number("frequency_hz")?;
        let comment = given.text("comment")?.unwrap_or_default();
        let line = given.text("line")?;
        match given.text("action")?.as_deref() {
            None | Some("list") => {}
            Some("connect") => self.set_by_name(SWITCH, &true.into())?,
            Some("disconnect") => self.set_by_name(SWITCH, &false.into())?,
            Some(action @ ("tune" | "turn")) => {
                let call = call.ok_or(format!("{action} needs call"))?;
                let spot = self.spot_of(&call, hz)?;
                match action {
                    "turn" => self.turn_to_spot(&spot)?,
                    _ => self.hear_spot(&spot),
                }
            }
            Some("send") => {
                let call = call.ok_or("send needs call")?;
                self.send_split_spot(hz, given.number("qsx_hz")?, &call, &comment)?;
            }
            Some("command") => {
                self.send_cluster_line(&line.ok_or("command needs line")?)?;
            }
            Some("clear") => self.cluster.spots.clear(),
            Some(_) => {
                return Err(
                    "action is not known. The description of the tool names all of them".into(),
                );
            }
        }
        Ok(self.spots_state(given.whole("limit")?.unwrap_or(USUAL)))
    }

    fn spots_state(&self, limit: usize) -> Value {
        let shown = self.shown_spots();
        let spots: Vec<Value> = shown
            .iter()
            .take(limit)
            .map(|s| self.spot_json(s))
            .collect();
        let heard = self.cluster.spots.heard_by.iter().take(limit).map(|r| {
            json!({
                "time": utc(r.time), "receiver": r.receiver, "grid": r.receiver_grid, "frequency_hz": r.frequency,
                "mode": r.mode, "snr_db": r.level,
            })
        });
        json!({
            "sources": {
                "cluster": self.cluster_words().0,
                "pota": self.pota_words().0,
                "psk_reporter": self.reporter_words().0,
                "skimmers": self.is_on(crate::cluster::SKIMMERS),
                "pota_on": self.is_on(POTA),
            },
            "cluster_lines": self.cluster_lines(),
            "known": self.cluster.spots.len(),
            "fitting": shown.len(),
            "spots": spots,
            "who_hears_me": heard.collect::<Vec<_>>(),
        })
    }

    pub(super) fn spot_json(&self, spot: &Spot) -> Value {
        json!({
            "time": utc(spot.time), "call": spot.call, "frequency_hz": spot.frequency, "band": spot.band_name(),
            "mode": spot.mode, "heard_by": spot.spotter, "comment": spot.comment, "source": spot.source.label(),
            "activity": spot.reference.as_ref().map(|r| r.0.label()),
            "reference": spot.reference.as_ref().map(|r| &r.1), "place": spot.place, "grid": spot.grid, "heard_from": spot.spotter_grid,
            "snr_db": spot.level,
            "country": self.spot_country(spot), "worked": self.worked(spot).label(), "details": self.spot_details(spot),
        })
    }
}
