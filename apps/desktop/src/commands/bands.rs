// SPDX-License-Identifier: MPL-2.0

//! Band layouts for other programs.

use serde_json::{Value, json};

use super::{Given, Tool, find, tool};
use crate::bands::{Band, Layout, mode_named, read_parts};
use crate::station::*;

pub const TOOL: Tool = tool(
    "bands",
    false,
    "The bands of the band buttons and of the strip above the spectrum. Returns the layout that counts with its bands \
     and their parts, the three places that each band remembers, and where the receiver and the transceiver are. go \
     to the band where a radio already is takes the next of its three places. The layouts of the app cannot be \
     changed, only copies of them. With set: the text Band layout (empty: that of the region), the switches Mode by itself and \
     Send only inside the bands (only the person can switch that one off) and the option Sound outside the bands.",
    &[
        (
            "action",
            "string",
            "list (default), choose, go, next, before, new, copy, rename, delete, set_band, move_band, delete_band, \
             import or export",
        ),
        (
            "layout",
            "string",
            "For choose and delete: its name, or By itself. For new, copy and rename: the new name",
        ),
        ("band", "string", "Name of the band, such as 40 m"),
        (
            "transceiver",
            "boolean",
            "For go, next and before: tune the transceiver itself and not the receiver",
        ),
        ("name", "string", "For set_band: a new name for the band"),
        ("from_khz", "number", "For set_band: where it begins"),
        ("to_khz", "number", "For set_band: where it ends"),
        (
            "first_khz",
            "number",
            "For set_band: where the button goes the first time",
        ),
        (
            "mode",
            "string",
            "For set_band: AM, NFM, WFM, USB, LSB or CW",
        ),
        (
            "on",
            "boolean",
            "For set_band: false takes away the button, and nothing is sent there",
        ),
        (
            "service",
            "boolean",
            "For set_band: true if it is for listening only",
        ),
        (
            "parts",
            "string",
            "For set_band: such as \"7000-7040 CW; 7040-7050 Digital; 7050-7200 All\"",
        ),
        ("step", "number", "For move_band: -1 is up, 1 is down"),
        (
            "text",
            "string",
            "For import: a layout as export returns it",
        ),
    ],
);

impl Station {
    pub(super) fn bands_command(&mut self, given: &Given) -> Result<Value, String> {
        given.check(&TOOL)?;
        let layout = given.text("layout")?;
        let band = given.text("band")?;
        let radio = given.truth("transceiver")?.unwrap_or(false);
        let action = given.text("action")?.unwrap_or("list".into());
        match action.as_str() {
            "list" => {}
            "choose" => self.choose_band_layout(&layout.ok_or("choose needs a layout")?)?,
            "go" => {
                if radio && self.band_words(true).is_none() {
                    return Err("The transceiver is not connected".into());
                }
                if !radio && !self.has_radio() {
                    return Err("There is no receiver".into());
                }
                self.go_to_band(&band.ok_or("go needs a band")?, radio)?;
            }
            "next" => self.next_band(1, radio)?,
            "before" => self.next_band(-1, radio)?,
            "new" => drop(self.new_band_layout(layout.as_deref())?),
            "copy" => drop(self.copy_band_layout(layout.as_deref())?),
            "rename" => {
                let name = layout.ok_or("rename needs a layout, which is the new name")?;
                self.rename_band_layout(&name)?;
            }
            "delete" => drop(self.delete_band_layout(&layout.ok_or("delete needs a layout")?)?),
            "set_band" => self.set_band(&band.ok_or("set_band needs a band")?, given)?,
            "move_band" => {
                let at = self.place_of_band(band)?;
                let step = given.number("step")?.unwrap_or(1.0).signum() as isize;
                self.change_bands(|all| {
                    if let Some(to) = at.checked_add_signed(step).filter(|to| *to < all.len()) {
                        all.swap(at, to);
                    }
                })?;
            }
            "delete_band" => {
                let at = self.place_of_band(band)?;
                self.change_bands(|all| drop(all.remove(at)))?;
            }
            "import" => {
                let text = given.text("text")?.ok_or("import needs a text")?;
                self.import_band_layout(&text)?;
            }
            "export" => {
                let layout: Layout = (*self.band_layout()).clone();
                return Ok(json!({"name": layout.name, "text": layout.text()}));
            }
            _ => return Err("action is not one of those that bands has".into()),
        }
        Ok(self.bands_state())
    }

    fn place_of_band(&self, band: Option<String>) -> Result<usize, String> {
        let name = band.ok_or("This needs a band")?;
        let layout = self.band_layout();
        let at = layout
            .bands
            .iter()
            .position(|b| b.name.eq_ignore_ascii_case(&name));
        at.ok_or(format!("There is no band \"{name}\""))
    }

    /// Changes a band of an own layout, or adds it.
    fn set_band(&mut self, name: &str, given: &Given) -> Result<(), String> {
        let hz =
            |field| Ok::<_, String>(given.number(field)?.map(|khz| (khz * 1e4).round() / 10.0));
        let (from, to, home) = (hz("from_khz")?, hz("to_khz")?, hz("first_khz")?);
        let mode = match given.text("mode")? {
            Some(name) => Some(match mode_named(&name) {
                Some(mode) => mode,
                None => find("mode", &name, Mode::ALL, |m| m.label())?,
            }),
            None => None,
        };
        let parts = given.text("parts")?.map(|t| read_parts(&t)).transpose()?;
        let (on, service) = (given.truth("on")?, given.truth("service")?);
        let new_name = given.text("name")?;
        let layout = self.band_layout();
        let old = layout
            .bands
            .iter()
            .position(|b| b.name.eq_ignore_ascii_case(name));
        let mut band = match (old, from, to) {
            (Some(at), ..) => layout.bands[at].clone(),
            (None, Some(from), Some(to)) => Band {
                name: name.trim().into(),
                from,
                to,
                mode: Mode::Usb,
                home: from,
                on: true,
                service: false,
                segments: Vec::new(),
            },
            _ => return Err("A new band needs from_khz and to_khz".into()),
        };
        band.name = new_name.unwrap_or(band.name);
        band.from = from.unwrap_or(band.from);
        band.to = to.unwrap_or(band.to);
        band.home = home.unwrap_or(band.home.clamp(band.from, band.to.max(band.from)));
        band.mode = mode.unwrap_or(band.mode);
        band.segments = parts.unwrap_or(band.segments);
        band.on = on.unwrap_or(band.on);
        band.service = service.unwrap_or(band.service);
        let mut others = layout
            .bands
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != old);
        if others.any(|(_, b)| b.name.eq_ignore_ascii_case(&band.name)) {
            return Err(format!("There is already a band {}", band.name));
        }
        self.change_bands(|all| match old {
            Some(at) => all[at] = band,
            None => all.push(band),
        })
    }
}
