// SPDX-License-Identifier: MPL-2.0

//! The transceiver and the converters for a satellite, for other programs.

use serde_json::{Value, json};

use super::{Given, Tool, tool};
use crate::orbit::SATELLITES;
use crate::sat::tuning::{Converter, DOWNLINK, Used};
use crate::station::Station;
use crate::transceiver::beside::UPLINK;
use crate::transceiver::second;

pub const TOOL: Tool = tool(
    "satellite_radio",
    false,
    "What a transceiver and the receivers do for the followed satellite: both frequencies with the Doppler shift, where they go, corrections in \
     Hz, converters, tones and the second radio that only sends. Returns the state after the action. Set the switches and options with set: \
     Satellite receive frequency, Satellite send frequency, Satellite mode of the radio, Set the modes for the satellite, Set the tone for the \
     satellite, Satellite tuning step, Satellite tuning every, Doppler while sending, and Way up connection, model, port, speed and address. arm \
     and key transmit, so they need the permission of the person.",
    &[
        (
            "action",
            "string",
            "state (default), suggest (chooses where the frequencies go from what the radio can do), channel (goes to the signal in channel), move \
             (the receive frequency by hz, the send frequency goes along), correct (sets send_hz and receive_hz), add_converter, \
             remove_converter, arm (sends the tone that switches the satellite on for two seconds), connect_second, disconnect_second, \
             key_second or release_second",
        ),
        (
            "channel",
            "string",
            "Name of a signal of the followed satellite",
        ),
        ("hz", "number", "For move: how far, also negative"),
        (
            "send_hz",
            "number",
            "For correct: what is added to the send frequency of this satellite",
        ),
        (
            "receive_hz",
            "number",
            "For correct: what is added to the receive frequency of this satellite",
        ),
        ("link", "string", "For add_converter: down or up"),
        (
            "from_mhz",
            "number",
            "For add_converter: lower end of its band on the satellite's side",
        ),
        (
            "to_mhz",
            "number",
            "For add_converter: upper end of its band on the satellite's side",
        ),
        (
            "offset_mhz",
            "number",
            "For add_converter: difference between both sides, such as 1968 from 2400 to 432 MHz",
        ),
        (
            "radio_is",
            "string",
            "For add_converter: lower (default) or higher than the satellite's frequency",
        ),
        (
            "used_by",
            "string",
            "For add_converter: Both (default), SDR or Transceiver",
        ),
        (
            "index",
            "number",
            "For remove_converter: its place in converters, from 0",
        ),
    ],
);

impl Station {
    pub(super) fn satellite_radio_command(&mut self, given: &Given) -> Result<Value, String> {
        match given.text("action")?.as_deref() {
            None | Some("state") => {}
            Some("suggest") => {
                if !self.radio_answers() {
                    return Err("Connect the transceiver first".into());
                }
                self.suggest_ways();
            }
            Some("channel") => {
                let name = given.text("channel")?.ok_or("channel needs channel")?;
                let all = SATELLITES[self.tracked].channels.iter().enumerate();
                let found = super::find("channel", &name, all, |c| c.1.name)?.0;
                self.go_to_channel(found);
            }
            Some("move") => {
                self.move_downlink(given.number("hz")?.ok_or("move needs hz")?);
            }
            Some("correct") => {
                let (up, down) = (given.number("send_hz")?, given.number("receive_hz")?);
                if up.is_none() && down.is_none() {
                    return Err("correct needs send_hz or receive_hz".into());
                }
                for (up, hz) in [(true, up), (false, down)] {
                    if let Some(hz) = hz {
                        self.set_link_correction(up, hz);
                    }
                }
            }
            Some("add_converter") => {
                let mhz = |name: &str| {
                    let number = given.number(name)?;
                    number.ok_or(format!("add_converter needs {name}"))
                };
                let one_of = |name: &str, all: [&str; 2]| {
                    let text = given.text(name)?.unwrap_or(all[0].into());
                    let found = all.iter().position(|a| a.eq_ignore_ascii_case(&text));
                    found.ok_or(format!("{name} must be {} or {}", all[0], all[1]))
                };
                let used = given.text("used_by")?.unwrap_or("Both".into());
                self.add_converter(Converter {
                    up: one_of("link", ["down", "up"])? == 1,
                    from: mhz("from_mhz")?,
                    to: mhz("to_mhz")?,
                    offset: mhz("offset_mhz")?,
                    higher: one_of("radio_is", ["lower", "higher"])? == 1,
                    used: Used::named(&used).ok_or("used_by must be Both, SDR or Transceiver")?,
                })?;
            }
            Some("remove_converter") => {
                let index = given
                    .whole("index")?
                    .ok_or("remove_converter needs index")?;
                self.remove_converter(index)?;
            }
            Some("arm") => self.arm_satellite()?,
            Some(action @ ("connect_second" | "disconnect_second")) => {
                if self.is_on(second::SWITCH) != (action == "connect_second") {
                    self.toggle(second::SWITCH);
                }
            }
            Some("key_second") => self.key_second(true)?,
            Some("release_second") => self.key_second(false)?,
            Some(_) => {
                return Err(
                    "action must be state, suggest, channel, move, correct, add_converter, remove_converter, arm, connect_second, \
                     disconnect_second, key_second or release_second"
                        .into(),
                );
            }
        }
        Ok(self.satellite_radio_state())
    }

    fn satellite_radio_state(&self) -> Value {
        let links = self.sat_links();
        let round = |hz: Option<f64>| hz.map(f64::round);
        let converters = self.converters();
        json!({
            "satellite": SATELLITES[self.tracked].name,
            "now": self.radio_words(),
            "down_hz": round(links.down_hz),
            "up_hz": round(links.up_hz),
            "radio_down_hz": round(links.radio_down_hz),
            "radio_up_hz": round(links.radio_up_hz),
            "down_mode": links.down_mode,
            "up_mode": links.up_mode,
            "tone_hz": links.tone,
            "receive_goes_to": self.option(DOWNLINK),
            "send_goes_to": self.option(UPLINK),
            "with_satellite": self.is_radio_with_satellite(),
            "arming": self.is_arming(),
            "send_correction_hz": self.link_correction(true),
            "receive_correction_hz": self.link_correction(false),
            "converters": converters.iter().map(Converter::json).collect::<Vec<_>>(),
            "second_radio": self.second_state(),
        })
    }
}
