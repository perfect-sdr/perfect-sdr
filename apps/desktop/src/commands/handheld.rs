// SPDX-License-Identifier: MPL-2.0

//! Handheld radios for other programs.

use serde_json::{Value, json};

use super::{Given, Tool, find, tool};
use crate::handheld::{
    ADDRESS, BROAD, CALLED, FORM, LABEL, POWER, RECEIVE, RECEIVE_TONE, SATELLITE, SCANNED, SEND,
    SEND_TONE, WIDTH,
};
use crate::station::Station;

pub const TOOL: Tool = tool(
    "handheld",
    false,
    "Programs a handheld radio (Baofeng UV-5R) over its cable, without CHIRP. read fetches its memory and saves a backup. \
     set_channel, delete_channel, set_setting, add_satellite and import only change the copy in the app, undo forgets \
     that; write puts the changes into the radio after another backup, and checks them. restore writes a whole backup. \
     Only write or restore if the person asked for it and is beside the radio. Reading and writing take up to a minute: \
     ask again until busy is null, then look at problem. add_satellite makes a row of channels with the Doppler shift for \
     receiving and sending; next_pass says which channel fits when, in UTC.",
    &[
        (
            "action",
            "string",
            "list (default), read, write, undo, stop, set_channel, delete_channel, set_setting, add_satellite, restore, \
             open_backup (shows a backup), import or export",
        ),
        (
            "port",
            "string",
            "The serial port or the address of one in the network, such as 192.168.1.30:4001. Empty is the cable that is plugged in",
        ),
        ("label", "string", "What the person calls this radio"),
        ("number", "number", "The channel, 0 to 127"),
        ("name", "string", "Name of the channel, up to 7 letters"),
        ("receive_hz", "number", "Where the channel receives"),
        (
            "send_hz",
            "number",
            "Where it sends. 0 is a channel that only receives, default is the same as receive_hz",
        ),
        (
            "send_tone",
            "string",
            "Such as 67.0 or D023N, empty is none",
        ),
        ("receive_tone", "string", "The same for opening the squelch"),
        ("power", "string", "High or Low"),
        ("wide", "boolean", "25 kHz instead of 12.5 kHz"),
        ("scan", "boolean", "Whether the radio scans this channel"),
        ("setting", "string", "One of settings"),
        ("value", "string", "Its new value"),
        ("satellite", "string", "One of satellites"),
        ("step", "string", "5 kHz or 2.5 kHz between its channels"),
        ("backup", "string", "One of backups"),
        (
            "csv",
            "string",
            "For import: a list of channels with the columns of CHIRP. export returns one",
        ),
    ],
);

impl Station {
    pub(super) fn handheld_command(&mut self, given: &Given) -> Result<Value, String> {
        // Also those that the action does not use, before anything changes.
        for (name, kind, _) in TOOL.arguments {
            match *kind {
                "number" => _ = given.number(name)?,
                "boolean" => _ = given.truth(name)?,
                _ => _ = given.text(name)?,
            }
        }
        for (argument, name) in [("port", ADDRESS), ("label", LABEL)] {
            if let Some(text) = given.text(argument)? {
                self.texts.insert(name, text);
                self.unsaved = true;
            }
        }
        for (argument, name) in [("satellite", SATELLITE), ("step", WIDTH)] {
            if let Some(value) = given.text(argument)? {
                self.set_by_name(name, &value.into())?;
            }
        }
        let number = given.whole("number")?;
        let needs = |what: &str| format!("This action needs {what}");
        let backup = given.text("backup")?;
        let mut said = None;
        match given.text("action")?.as_deref() {
            None | Some("list") => {}
            Some("read") => self.read_handheld()?,
            Some("write") => self.write_handheld()?,
            Some("undo") => self.undo_handheld(),
            Some("stop") => self.stop_handheld(),
            Some("set_channel") => {
                self.set_channel_as(number.ok_or_else(|| needs("number"))?, given)?
            }
            Some("delete_channel") => {
                self.delete_channel(number.ok_or_else(|| needs("number"))?)?;
            }
            Some("set_setting") => {
                let wanted = given.text("setting")?.ok_or_else(|| needs("setting"))?;
                let value = given.text("value")?.ok_or_else(|| needs("value"))?;
                let all = perfect_sdr_handheld::SETTINGS.iter();
                let setting = find("setting", &wanted, all, |s| s.name)?;
                self.set_handheld_setting(setting, &value)?;
            }
            Some("add_satellite") => said = Some(self.add_satellite_channels()?),
            Some(action @ ("restore" | "open_backup")) => {
                let path = self.find_backup(&backup.ok_or_else(|| needs("backup"))?)?;
                match action {
                    "restore" => said = Some(self.restore_handheld(&path)?),
                    _ => self.open_handheld_backup(&path)?,
                }
            }
            Some("import") => {
                let csv = given.text("csv")?.ok_or_else(|| needs("csv"))?;
                said = Some(self.import_channels(&csv)?);
            }
            Some("export") => return Ok(json!({"csv": self.handheld_csv()?})),
            Some(_) => {
                return Err("action must be list, read, write, undo, stop, set_channel, delete_channel, set_setting, add_satellite, restore, open_backup, import or export".into());
            }
        }
        self.plan_handheld(crate::station::now());
        let mut state = self.handheld_details();
        state["done"] = json!(said);
        Ok(state)
    }

    /// Changes what is given of a channel, through the form that a person uses.
    fn set_channel_as(&mut self, number: usize, given: &Given) -> Result<(), String> {
        let image = self.handheld.wanted().ok_or("Read the handheld first")?;
        let new = image.channel(number).is_none();
        let form = FORM.map(|f| (f, self.text(f).to_string()));
        let chosen = self.handheld.chosen;
        self.fill_channel(number);
        let mut change = || {
            let shown = |hz: f64| format!("{:.6}", hz / 1e6);
            if let Some(hz) = given.number("receive_hz")? {
                self.texts.insert(RECEIVE, shown(hz));
                if new {
                    self.texts.insert(SEND, shown(hz));
                }
            }
            match given.number("send_hz")? {
                Some(0.0) => _ = self.texts.insert(SEND, String::new()),
                Some(hz) => _ = self.texts.insert(SEND, shown(hz)),
                None => {}
            }
            for (argument, name) in [
                ("name", CALLED),
                ("send_tone", SEND_TONE),
                ("receive_tone", RECEIVE_TONE),
            ] {
                if let Some(text) = given.text(argument)? {
                    self.texts.insert(name, text);
                }
            }
            if let Some(power) = given.text("power")? {
                self.set_by_name(POWER, &power.into())?;
            }
            for (argument, name) in [("wide", BROAD), ("scan", SCANNED)] {
                if let Some(on) = given.truth(argument)? {
                    let choices = Self::entries(name);
                    self.options.insert(name, choices[usize::from(!on)]);
                }
            }
            self.save_channel()
        };
        let result = change();
        if result.is_err() {
            // What the person is typing comes back.
            self.texts.extend(form);
            self.handheld.chosen = chosen;
        }
        result
    }
}
