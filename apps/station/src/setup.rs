// SPDX-License-Identifier: MPL-2.0

//! The settings that the owner changes from the app: the name, the receivers, and Tailscale. They are written into the
//! same file that can be changed by hand, and everything else in it stays as it is.

use std::path::{Path, PathBuf};

use perfect_sdr_tailnet::{State, Tailnet};
use serde_json::{Value, json};
use toml::Table;

use crate::config::{ALL, Config};

/// More are only a mistake.
const MOST_RADIOS: usize = 16;

/// What the station was started with.
pub struct Setup {
    /// `None` if the settings do not come from a file, or nobody starts the station again.
    file: Option<PathBuf>,
    name: String,
    radios: Vec<String>,
    has_transceiver: bool,
    has_tailscale: bool,
}

impl Setup {
    pub fn new(config: &Config) -> Self {
        Self {
            file: config.file.clone().filter(|_| config.restarts),
            name: config.name.clone(),
            radios: config.radios.clone(),
            has_transceiver: config.transceiver.is_some(),
            has_tailscale: config.tailnet.is_some(),
        }
    }

    /// `Null` if it cannot be changed from here.
    pub fn json(&self, tailnet: Option<&Tailnet>) -> Value {
        if self.file.is_none() {
            return Value::Null;
        }
        let (mut page, mut address, mut problem) = (None, None, None);
        match tailnet.map(Tailnet::state) {
            Some(State::SignIn(to)) => page = Some(to),
            Some(State::Ready(own)) => address = Some(own.to_string()),
            Some(State::Starting(why)) => problem = why,
            Some(State::Failed(why)) => problem = Some(why),
            None => {}
        }
        json!({
            "name": self.name,
            "radios": self.radios,
            "has_transceiver": self.has_transceiver,
            "tailscale": self.has_tailscale,
            "tailscale_sign_in": page,
            "tailscale_address": address,
            "tailscale_problem": problem,
        })
    }

    /// Writes what is given into the file. It counts after a new start.
    pub fn change(&self, with: &Value) -> Result<(), String> {
        let file = self.file.as_deref();
        let file = file.ok_or("The settings of this station are in the app on its computer")?;
        let failed = |e: std::io::Error| format!("{}: {e}", file.display());
        let old = std::fs::read_to_string(file).map_err(failed)?;
        let text = changed(&old, with)?;
        write(file, &text).map_err(failed)
    }
}

/// The text of the file with what is given.
fn changed(old: &str, with: &Value) -> Result<String, String> {
    let mut text = old.to_string();
    let quoted = |text: &str| toml::Value::String(text.into()).to_string();
    if let Some(name) = with["name"].as_str().map(str::trim) {
        if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
            return Err("The station needs a short name".into());
        }
        text = set(&text, "name", &quoted(name));
    }
    if let Some(all) = with["radios"].as_array() {
        let all = all.iter().filter_map(Value::as_str).map(str::trim);
        let mut radios: Vec<&str> = Vec::new();
        for radio in all.filter(|r| !r.is_empty()) {
            if !radios.contains(&radio) {
                radios.push(radio);
            }
        }
        if radios.len() > MOST_RADIOS {
            return Err("These are too many receivers".into());
        }
        if let Some(wrong) = radios.iter().find(|r| !is_possible(r)) {
            return Err(format!("{wrong} is no address of a receiver"));
        }
        if radios.is_empty() {
            radios.push(ALL);
        }
        // A list also leaves a transceiver in use.
        let all: Vec<String> = radios.iter().map(|r| quoted(r)).collect();
        text = set(&text, "radio", &format!("[{}]", all.join(", ")));
    }
    if let Some(on) = with["tailscale"].as_bool() {
        text = set(&text, "tailscale", if on { "true" } else { "false" });
    }
    // The station must be able to start with it, or nobody could reach it any more.
    Config::read(&text)?;
    Ok(text)
}

/// Whether it looks like something the station can connect to.
fn is_possible(radio: &str) -> bool {
    let is_clean = !radio.chars().any(|c| c.is_whitespace() || c.is_control());
    is_clean && (radio == ALL || radio == "usb" || radio.contains(':'))
}

/// Gives a setting outside of the sections another value.
fn set(text: &str, key: &str, value: &str) -> String {
    let new = format!("{key} = {value}");
    let mut lines: Vec<&str> = text.lines().collect();
    let sections = lines.iter().position(|l| l.trim_start().starts_with('['));
    let named = |line: &&str| line.split('=').next().is_some_and(|n| n.trim() == key);
    let first = &lines[..sections.unwrap_or(lines.len())];
    match first.iter().position(named) {
        Some(place) => {
            // A list may go over several lines.
            let ends = (place + 1..=lines.len())
                .find(|end| lines[place..*end].join("\n").parse::<Table>().is_ok());
            lines.splice(place..ends.unwrap_or(place + 1), [new.as_str()]);
        }
        // Behind a section it would belong to that.
        None => lines.insert(0, &new),
    }
    lines.join("\n") + "\n"
}

/// The file is never there with only a part of its content, and only this user can read it.
fn write(file: &Path, text: &str) -> std::io::Result<()> {
    let new = file.with_extension("new");
    let _ = std::fs::remove_file(&new);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(&new)?;
    std::io::Write::write_all(&mut out, text.as_bytes())?;
    out.sync_all()?;
    std::fs::rename(&new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "# Mine\nname = \"Shack\"\npassword = \"abcd-efgh-ijkm\"\n# These\nradio = [\n  \"usb:1\",\n  \"usb:2\",\n]\nport = 7400\n[transceiver]\naddress = \"localhost:4532\"\n";

    #[test]
    fn changes_only_what_is_given() {
        let with = json!({"name": "Hill \"2\"", "radios": ["sdr://a:5555", " ", "sdr://a:5555", "all"], "tailscale": true});
        let new = changed(OLD, &with).unwrap();
        for line in [
            "# Mine",
            "# These",
            "port = 7400",
            "address = \"localhost:4532\"",
        ] {
            assert!(new.contains(line), "{new}");
        }
        let config = Config::read(&new).unwrap();
        assert_eq!(config.name, "Hill \"2\"");
        assert_eq!(config.password, "abcd-efgh-ijkm");
        assert_eq!(config.radios, ["sdr://a:5555", "all"]);
        assert!(config.tailnet.is_some() && config.transceiver.is_some());
        let off = changed(&new, &json!({"tailscale": false})).unwrap();
        assert!(Config::read(&off).unwrap().tailnet.is_none());
        let none = changed(&off, &json!({"radios": []})).unwrap();
        assert_eq!(Config::read(&none).unwrap().radios, [ALL]);
    }

    #[test]
    fn nothing_that_would_lock_the_owner_out() {
        for wrong in [
            json!({"name": " "}),
            json!({"radios": ["what is this"]}),
            json!({"radios": ["station://other"]}),
        ] {
            assert!(changed(OLD, &wrong).is_err(), "{wrong}");
        }
    }
}
