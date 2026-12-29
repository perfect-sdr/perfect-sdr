// SPDX-License-Identifier: MPL-2.0

//! Handheld radios for other programs.

use serde_json::{Value, json};

use super::{Given, Tool, find, tool};
use crate::handheld::{
    ADDRESS, BROAD, CALLED, CODE, FORM, KIND, LABEL, MODEL, NOTE, PLACE, POWER, RECEIVE,
    RECEIVE_TONE, SATELLITE, SCANNED, SEND, SEND_TONE, SERIAL, WIDTH,
};
use crate::station::Station;

pub const TOOL: Tool = tool(
    "handheld",
    false,
    "The handheld radios the person owns, and programming them over their cable, without CHIRP: most radios of \
     Baofeng, TIDRADIO TD-H3 and TD-H8, Quansheng UV-K5, Radtel RT-470 and RT-900, TYT TH-UV88, Wouxun, Yaesu FT-4X \
     and FT-65, FT-60, Icom IC-V80 and IC-T70, AnyTone AT-778UV, BTECH and QYT for the car, the small ones of Retevis \
     and radios of the same kinds; set kind before reading. numbers are the channels it has. list shows them with \
     what is in each one, and everything else is about the chosen radio: choose_radio takes another one. change_radio \
     writes down label, code, serial, place and so on. read fetches its memory and saves a backup. set_channel, \
     delete_channel, set_setting, add_satellite and import only change the copy in the app, undo forgets that; write \
     puts the changes into the radio after another backup, and checks them. restore writes a whole backup. Only write \
     or restore if the person asked for it and is beside the radio. Reading and writing take up to a minute: ask \
     again until busy is null, then look at problem. If by_hand is set, the radio only sends and takes when a key on \
     it is pressed: tell the person what by_hand says before, and what busy says while it runs. add_satellite makes a \
     row of channels with the Doppler shift for receiving and sending; next_pass says which channel fits when, in \
     UTC, and passes are the ones that can be chosen. guide shows the person outside which channel to switch to, and \
     says it aloud.",
    &[
        (
            "action",
            "string",
            "list (default), read, write, undo, stop, set_channel, delete_channel, set_setting, add_satellite, restore, \
             open_backup (shows a backup), import, export, choose_pass, guide, stop_guide, print_plan (the channels of the \
             pass on paper), add_radio, choose_radio, change_radio or remove_radio \
             (its backups stay; ask the person first)",
        ),
        (
            "port",
            "string",
            "The serial port or the address of one in the network, such as 192.168.1.30:4001. Empty is the cable that is plugged in",
        ),
        (
            "radio",
            "string",
            "Code or name of one of radios, for any action. Default: the chosen one",
        ),
        ("label", "string", "What the person calls this radio"),
        (
            "code",
            "string",
            "Its short number or word, such as 001, the same as on its sticker",
        ),
        (
            "kind",
            "string",
            "Maker and model, such as Yaesu FT-60R, or Another radio",
        ),
        ("model", "string", "Its exact name"),
        ("serial", "string", "Its serial number"),
        ("place", "string", "Where it is, or who has it"),
        ("note", "string", "Anything else about it"),
        ("number", "number", "The channel, one of numbers"),
        ("name", "string", "Name of the channel, up to name_letters"),
        ("receive_hz", "number", "Where the channel receives"),
        (
            "send_hz",
            "number",
            "Where it sends. 0 is a channel that only receives, if the radio has that, default is the same as receive_hz",
        ),
        (
            "send_tone",
            "string",
            "Such as 67.0 or D023N, empty is none",
        ),
        ("receive_tone", "string", "The same for opening the squelch"),
        (
            "power",
            "string",
            "High or Low, and Medium for the radios that have it",
        ),
        ("wide", "boolean", "25 kHz instead of 12.5 kHz"),
        ("scan", "boolean", "Whether the radio scans this channel"),
        ("setting", "string", "One of settings"),
        ("value", "string", "Its new value"),
        ("satellite", "string", "One of satellites"),
        ("step", "string", "5 kHz or 2.5 kHz between its channels"),
        (
            "pass",
            "number",
            "For choose_pass: its place in passes, 1 is the first",
        ),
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
        if let Some(port) = given.text("port")? {
            self.texts.insert(ADDRESS, port);
            self.unsaved = true;
        }
        let action = given.text("action")?;
        self.take_over_handhelds();
        if let Some(radio) = given.text("radio")? {
            let id = self.find_handheld(&radio)?;
            self.choose_handheld(&id)?;
        }
        let details = [
            ("label", LABEL),
            ("code", CODE),
            ("model", MODEL),
            ("serial", SERIAL),
            ("place", PLACE),
            ("note", NOTE),
        ];
        let mut typed = Vec::new();
        for (argument, name) in details {
            typed.extend(given.text(argument)?.map(|text| (name, text)));
        }
        let kind = given.text("kind")?;
        let is_new = action.as_deref() == Some("add_radio");
        let changes = !typed.is_empty() || kind.is_some();
        if is_new || changes && self.handhelds().is_empty() {
            self.add_handheld()?;
        }
        self.texts.extend(typed);
        if let Some(kind) = kind {
            self.set_by_name(KIND, &kind.into())?;
        }
        self.save_handheld_details()?;
        for (argument, name) in [("satellite", SATELLITE), ("step", WIDTH)] {
            if let Some(value) = given.text(argument)? {
                self.set_by_name(name, &value.into())?;
            }
        }
        let number = given.whole("number")?;
        let needs = |what: &str| format!("This action needs {what}");
        let backup = given.text("backup")?;
        let mut said = None;
        match action.as_deref() {
            None | Some("list" | "add_radio" | "choose_radio" | "change_radio") => {}
            Some("remove_radio") => {
                let chosen = self
                    .handheld
                    .radio
                    .clone()
                    .ok_or("There is no radio in the list")?;
                self.remove_handheld(&chosen)?;
            }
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
                let image = self.handheld.wanted().ok_or("Read the handheld first")?;
                let all = image.family().settings().iter();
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
            Some("choose_pass") => {
                let place = given.whole("pass")?.ok_or_else(|| needs("pass"))?;
                self.plan_handheld(crate::station::now());
                let pass = place.checked_sub(1);
                let pass = pass.and_then(|i| self.handheld_passes().get(i)).copied();
                self.choose_handheld_pass(pass.ok_or("There is no such pass in passes")?);
            }
            Some("guide") => self.show_guide()?,
            Some("stop_guide") => self.leave_guide(),
            Some("print_plan") => self.print_handheld_plan(),
            Some("export") => return Ok(json!({"csv": self.handheld_csv()?})),
            Some(_) => {
                return Err("action must be list, read, write, undo, stop, set_channel, delete_channel, set_setting, add_satellite, restore, open_backup, import, export, choose_pass, guide, stop_guide, print_plan, add_radio, choose_radio, change_radio or remove_radio".into());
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
