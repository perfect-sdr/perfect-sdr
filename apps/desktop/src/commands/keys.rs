// SPDX-License-Identifier: MPL-2.0

//! Own keys, and knobs and pads, for other programs.

use perfect_sdr_knob::Way;
use serde_json::{Value, json};

use super::{Given, Tool, tool};
use crate::knobs::Own;
use crate::station::Station;

pub const KEYS_TOOL: Tool = tool(
    "keys",
    false,
    "Own key combinations. Every function that search lists can have one, also Push to talk, which lasts as long as the key is down, \
     and Receiver 1 kHz up or Transceiver 100 Hz down for a digit of the frequency, Receiver step up for a step, and Volume, more or \
     Transceiver value: RF power, less. Returns all keys and those that nobody can change. To press a key, use input.",
    &[
        (
            "action",
            "string",
            "list (default), set, remove, usual (brings back the keys the app came with), export (returns them as text) or import",
        ),
        (
            "key",
            "string",
            "Such as ctrl-shift-a, alt-up or f5. secondary is Ctrl, on a Mac Cmd",
        ),
        ("function", "string", "For set: its name as in search"),
        (
            "group",
            "string",
            "For set: the last part of its place in search, if several functions have the name",
        ),
        (
            "replace",
            "boolean",
            "For set: take the key from the function that has it now",
        ),
        ("text", "string", "For import: keys as export returns them"),
    ],
);

pub const KNOBS_TOOL: Tool = tool(
    "knobs",
    false,
    "Tuning knobs, jog wheels and MIDI controllers on this computer, such as a Griffin PowerMate, a Contour Shuttle, a FlexControl or a \
     DJ controller. Switch them on with set: Use knobs and pads. Returns the devices with the last thing they said, what each control \
     does, and what can be turned. To learn a control, call learn, let the person turn or press it, and list again two seconds later: \
     learned has its device and control for set.",
    &[
        (
            "action",
            "string",
            "list (default), learn, set, remove or cancel (ends learning)",
        ),
        (
            "device",
            "string",
            "Its name in the list. Default for set: what was learned",
        ),
        (
            "control",
            "string",
            "Such as Dial, Ring, Button 2, Note 60 or Control 16, channel 2. Default for set: what was learned",
        ),
        (
            "function",
            "string",
            "For set: one of can_be_turned for something that is turned, or a name as in search",
        ),
        ("group", "string", "For set, as in keys"),
        (
            "way",
            "string",
            "For a MIDI control: Slider, Button, Steps 1/127, Steps 65/63, Steps 1/65 or Steps 65/1, by the values for one step \
             to the right and to the left. Default: what was learned",
        ),
        ("reversed", "boolean", "For set: to the left is more"),
    ],
);

impl Station {
    pub(super) fn keys_command(&mut self, given: &Given) -> Result<Value, String> {
        let key = || given.text("key")?.ok_or("key is missing".to_string());
        match given.text("action")?.as_deref() {
            None | Some("list") => {}
            Some("set") => {
                let name = given.text("function")?.ok_or("function is missing")?;
                let group = given.text("group")?.unwrap_or_default();
                let does = self.known_function(&name, &group)?;
                let replace = given.truth("replace")?.unwrap_or(false);
                self.set_key(&key()?, does, None, replace)?;
            }
            Some("remove") => self.remove_key(&key()?)?,
            Some("usual") => self.usual_keys(),
            Some("export") => return Ok(json!({"text": self.keys_text()})),
            Some("import") => {
                let done = self.take_keys(&given.text("text")?.ok_or("text is missing")?)?;
                self.say(done);
            }
            Some(_) => {
                return Err("action must be list, set, remove, usual, export or import".into());
            }
        }
        Ok(self.keys_state())
    }

    pub(super) fn knobs_command(&mut self, given: &Given) -> Result<Value, String> {
        let (device, control) = (given.text("device")?, given.text("control")?);
        match given.text("action")?.as_deref() {
            None | Some("list") => {}
            Some("learn") => self.learn_knob()?,
            Some("cancel") => self.stop_learning(),
            Some("set") => {
                let name = given.text("function")?.ok_or("function is missing")?;
                let group = given.text("group")?.unwrap_or_default();
                let does = self.known_for_knob(&name, &group)?;
                let way = match given.text("way")? {
                    Some(way) => Some(Way::named(&way).ok_or(format!(
                        "There is no way \"{way}\". Possible: {}",
                        Way::ALL.map(Way::name).join(", ")
                    ))?),
                    None => None,
                };
                let round = given.truth("reversed")?;
                let learned = self.knobs.learned.clone().filter(|l| {
                    device.as_ref().is_none_or(|d| *d == l.device)
                        && control.as_ref().is_none_or(|c| *c == l.control)
                });
                let device = device.or(learned.as_ref().map(|l| l.device.clone()));
                let control = control.or(learned.as_ref().map(|l| l.control.clone()));
                let (Some(device), Some(control)) = (device, control) else {
                    return Err("device and control are missing, and nothing was learned".into());
                };
                // Another function for it does not change how it is turned.
                let before = self.own_knobs();
                let before = before
                    .iter()
                    .find(|o| o.device == device && o.control == control);
                let way = way
                    .or(learned.as_ref().map(|l| l.way))
                    .or(before.map(|b| b.way));
                let round = round.or(before.map(|b| b.round)).unwrap_or(false);
                self.set_knob(Own {
                    device,
                    control,
                    way: way.unwrap_or_default(),
                    does,
                    round,
                })?;
                if learned.is_some() {
                    self.stop_learning();
                }
            }
            Some("remove") => {
                let device = device.ok_or("device is missing")?;
                self.remove_knob(&device, &control.ok_or("control is missing")?)?;
            }
            Some(_) => return Err("action must be list, learn, set, remove or cancel".into()),
        }
        Ok(self.knobs_state())
    }
}
