// SPDX-License-Identifier: MPL-2.0

//! The settings that the owner changes from the app: the name, the receivers, Tailscale and the public page. They are written into the
//! same file that can be changed by hand, and everything else in it stays as it is.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use perfect_sdr_engine::usb;
use perfect_sdr_tailnet::{State, Tailnet};
use serde_json::{Value, json};
use toml::Table;

use crate::config::{ALL, Config};
use crate::web::Public;
use crate::{import, save};

/// More are only a mistake.
const MOST_RADIOS: usize = 16;
/// So often it looks what is plugged in, while the owner looks at it.
const LOOK: Duration = Duration::from_secs(5);

/// What the station was started with.
pub struct Setup {
    /// `None` if the settings do not come from a file, or nobody starts the station again.
    file: Option<PathBuf>,
    name: String,
    radios: Vec<String>,
    has_transceiver: bool,
    has_tailscale: bool,
    /// What is plugged in, and when that was looked up.
    plugged: Mutex<Option<(Instant, Value)>>,
}

impl Setup {
    pub fn new(config: &Config) -> Self {
        Self {
            file: config.file.clone().filter(|_| config.restarts),
            name: config.name.clone(),
            radios: config.radios.clone(),
            has_transceiver: config.transceiver.is_some(),
            has_tailscale: config.tailnet.is_some(),
            plugged: Mutex::default(),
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
            "plugged": self.plugged(),
            "has_transceiver": self.has_transceiver,
            "tailscale": self.has_tailscale,
            "tailscale_sign_in": page,
            "tailscale_address": address,
            "tailscale_problem": problem,
        })
    }

    /// The receivers on USB, also those that the station leaves to other programs.
    fn plugged(&self) -> Value {
        let mut kept = self.plugged.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, known)) = kept.as_ref().filter(|(when, _)| when.elapsed() < LOOK) {
            return known.clone();
        }
        let sticks = usb::list().into_iter();
        let sticks = sticks.map(|s| json!({"address": s.address, "name": s.name}));
        let sticks: Value = sticks.collect();
        *kept = Some((Instant::now(), sticks.clone()));
        sticks
    }

    /// The settings of the public page as they are in the file, also while it is off. `Null` if they cannot be changed from
    /// here.
    pub fn page(&self) -> Value {
        let Some(file) = &self.file else {
            return Value::Null;
        };
        let table = std::fs::read_to_string(file).ok();
        let table = table.and_then(|t| t.parse::<Table>().ok());
        let public = table.and_then(|mut t| t.remove("public"));
        let told = public.and_then(|p| serde_json::to_value(p).ok());
        let mut told = told.unwrap_or_else(|| json!({}));
        // What is secret never leaves this computer again.
        if let Some(domain) = told.get_mut("domain").and_then(Value::as_object_mut) {
            let has_token = domain.remove("token").is_some();
            domain.insert("has_token".into(), has_token.into());
        }
        told
    }

    /// Like `change`, for the public page.
    pub fn change_page(&self, with: &Value) -> Result<(), String> {
        self.rewrite(|old, folder| page_changed(old, with, folder))
    }

    /// What another program on this computer has for the page, and takes it over if `saves`.
    pub fn move_in(&self, with: &Value, saves: bool) -> Result<Value, String> {
        let file = self.file.as_deref();
        let file = file.ok_or("The settings of this station are in the app on its computer")?;
        let from = with["folder"].as_str().map(str::trim);
        let from = from.filter(|f| !f.is_empty()).map(Path::new);
        import::move_in(file, from, saves).map(|found| found.json())
    }

    /// Writes what is given into the file. It counts after a new start.
    pub fn change(&self, with: &Value) -> Result<(), String> {
        self.rewrite(|old, folder| changed(old, with, folder))
    }

    fn rewrite(
        &self,
        change: impl FnOnce(&str, Option<&Path>) -> Result<String, String>,
    ) -> Result<(), String> {
        let file = self.file.as_deref();
        let file = file.ok_or("The settings of this station are in the app on its computer")?;
        let failed = |e: std::io::Error| format!("{}: {e}", file.display());
        let old = std::fs::read_to_string(file).map_err(failed)?;
        let text = change(&old, file.parent())?;
        save(file, &text).map_err(failed)
    }
}

/// The text of the file with what is given.
pub(crate) fn changed(old: &str, with: &Value, folder: Option<&Path>) -> Result<String, String> {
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
    Config::read(&text, folder)?;
    Ok(text)
}

/// The text of the file with these settings of the public page. What is not named stays, and what is null or empty is
/// forgotten. Bands are told apart by their order.
pub(crate) fn page_changed(
    old: &str,
    with: &Value,
    folder: Option<&Path>,
) -> Result<String, String> {
    let whole: Table = old.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let mut public = match whole.get("public") {
        Some(toml::Value::Table(public)) => public.clone(),
        _ => Table::new(),
    };
    let with = with.as_object().ok_or("This needs settings")?;
    for (key, value) in with {
        if let (true, Some(new)) = (key == "band", value.as_array()) {
            let old = public.get("band").and_then(|b| b.as_array()).cloned();
            let mut old = old.unwrap_or_default().into_iter();
            let mut bands = Vec::new();
            for new in new {
                let mut band = match old.next() {
                    Some(toml::Value::Table(band)) => band,
                    _ => Table::new(),
                };
                for (key, value) in new.as_object().ok_or("A band needs settings")? {
                    put(&mut band, key, value)?;
                }
                bands.push(toml::Value::Table(band));
            }
            public.insert("band".into(), toml::Value::Array(bands));
        } else if let (true, Some(new)) = (key == "domain", value.as_object()) {
            let mut domain = match public.remove("domain") {
                Some(toml::Value::Table(domain)) => domain,
                _ => Table::new(),
            };
            let was = domain.get("service").cloned();
            for (key, value) in new.iter().filter(|(key, _)| *key != "has_token") {
                put(&mut domain, key, value)?;
            }
            // The secret of one service is not told to another.
            if domain.get("service") != was.as_ref() && !new.contains_key("token") {
                domain.remove("token");
            }
            public.insert("domain".into(), toml::Value::Table(domain));
        } else {
            put(&mut public, key, value)?;
        }
    }
    let section = Table::from_iter([("public".to_string(), toml::Value::Table(public.clone()))]);
    let section = toml::to_string(&section).map_err(|e| e.to_string())?;
    let text = format!("{}\n\n{section}", without_page(old).trim_end());
    // Also what is off has to be right, or it could not be switched on.
    if public.contains_key("band") {
        Public::read(&public)?;
    }
    Config::read(&text, folder)?;
    Ok(text)
}

fn put(table: &mut Table, key: &str, value: &Value) -> Result<(), String> {
    if value.is_null() || value.as_str().is_some_and(|v| v.trim().is_empty()) {
        table.remove(key);
        return Ok(());
    }
    let value = toml::Value::try_from(value).map_err(|e| e.to_string())?;
    table.insert(key.into(), value);
    Ok(())
}

/// The text without the section of the public page. Comments in front of the next section stay there.
fn without_page(text: &str) -> String {
    let mut left: Vec<&str> = Vec::new();
    let mut inside = false;
    // Comments that may belong to the next section.
    let mut maybe: Vec<&str> = Vec::new();
    for line in text.lines() {
        let begins = line.trim_start();
        if begins.starts_with('[') {
            let name = begins.trim_start_matches('[').trim_start();
            inside = name.starts_with("public]") || name.starts_with("public.");
            if !inside {
                left.append(&mut maybe);
            }
            maybe.clear();
        }
        match (inside, begins.is_empty() || begins.starts_with('#')) {
            (false, _) => left.push(line),
            (true, true) => maybe.push(line),
            (true, false) => maybe.clear(),
        }
    }
    left.join("\n") + "\n"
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

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "# Mine\nname = \"Shack\"\npassword = \"abcd-efgh-ijkm\"\n# These\nradio = [\n  \"usb:1\",\n  \"usb:2\",\n]\nport = 7400\n[transceiver]\naddress = \"localhost:4532\"\n";

    #[test]
    fn changes_only_what_is_given() {
        let with = json!({"name": "Hill \"2\"", "radios": ["sdr://a:5555", " ", "sdr://a:5555", "all"], "tailscale": true});
        let new = changed(OLD, &with, None).unwrap();
        for line in [
            "# Mine",
            "# These",
            "port = 7400",
            "address = \"localhost:4532\"",
        ] {
            assert!(new.contains(line), "{new}");
        }
        let config = Config::read(&new, None).unwrap();
        assert_eq!(config.name, "Hill \"2\"");
        assert_eq!(config.password, "abcd-efgh-ijkm");
        assert_eq!(config.radios, ["sdr://a:5555", "all"]);
        assert!(config.tailnet.is_some() && config.transceiver.is_some());
        let off = changed(&new, &json!({"tailscale": false}), None).unwrap();
        assert!(Config::read(&off, None).unwrap().tailnet.is_none());
        let none = changed(&off, &json!({"radios": []}), None).unwrap();
        assert_eq!(Config::read(&none, None).unwrap().radios, [ALL]);
    }

    #[test]
    fn changes_the_page_and_nothing_else() {
        let with = json!({
            "callsign": "Q0ABC", "each": 2, "open": ["amateur", "7000-7200"], "sites": {"club.example": 5},
            "band": [{"center": 7100, "mode": "LSB", "frequency": 7090.5}, {"center": 145000, "radio": "usb:2"}],
        });
        let new = page_changed(OLD, &with, None).unwrap();
        for line in [
            "# Mine",
            "# These",
            "port = 7400",
            "address = \"localhost:4532\"",
        ] {
            assert!(new.contains(line), "{new}");
        }
        let public = Config::read(&new, None).unwrap().public.unwrap();
        assert_eq!(public.about.callsign, "Q0ABC");
        assert_eq!(public.site("club.example").unwrap().1, 5);
        assert_eq!(
            (public.bands.len(), public.bands[0].frequency),
            (2, 7_090_500.0)
        );

        // Another section behind it, and then only some of it changes.
        let more = format!("{new}lost = 1\n# Mine too\n[transceiver]\n");
        let more = more.replacen("[transceiver]\naddress = \"localhost:4532\"\n", "", 1);
        let more = more.replace("lost = 1\n", "") + "address = \"localhost:4532\"\n";
        let with = json!({"callsign": "", "sites": null, "on": false, "band": [{"center": 7150}]});
        let off = page_changed(&more, &with, None).unwrap();
        assert!(off.contains("# Mine too\n[transceiver]"), "{off}");
        assert!(Config::read(&off, None).unwrap().public.is_none());
        let on = page_changed(&off, &json!({"on": true}), None).unwrap();
        assert_eq!(on.matches("[public]").count(), 1);
        let config = Config::read(&on, None).unwrap();
        assert!(config.transceiver.is_some());
        let public = config.public.unwrap();
        assert_eq!(public.about.callsign, "");
        assert_eq!(public.site("club.example"), None);
        assert_eq!((public.bands.len(), public.bands[0].center), (1, 7.15e6));
        assert_eq!(public.bands[0].frequency, 7_090_500.0);

        let with = json!({"domain": {"name": "q0abc.duckdns.org", "service": "duckdns", "token": "secret"}});
        let named = page_changed(&on, &with, None).unwrap();
        let some = json!({"domain": {"has_token": true, "certificate": true}});
        let some = page_changed(&named, &some, None).unwrap();
        assert!(some.contains("token = \"secret\""), "{some}");
        let domain = Config::read(&some, None)
            .unwrap()
            .public
            .unwrap()
            .domain
            .unwrap();
        assert!(domain.certificate && domain.name == "q0abc.duckdns.org");
        // The secret of one service is not told to another.
        let other = json!({"domain": {"service": "desec"}});
        assert!(
            page_changed(&some, &other, None)
                .unwrap_err()
                .contains("token")
        );
        let without = page_changed(&some, &json!({"domain": null}), None).unwrap();
        assert!(!without.contains("secret"), "{without}");

        for wrong in [
            json!({}),
            json!({"band": []}),
            json!({"band": [{"center": 99700}]}),
            json!({"band": [{"center": 7100}], "colour": "red"}),
            json!({"on": false, "band": [{"center": "x"}]}),
        ] {
            assert!(page_changed(OLD, &wrong, None).is_err(), "{wrong}");
        }
    }

    #[test]
    fn nothing_that_would_lock_the_owner_out() {
        for wrong in [
            json!({"name": " "}),
            json!({"radios": ["what is this"]}),
            json!({"radios": ["station://other"]}),
        ] {
            assert!(changed(OLD, &wrong, None).is_err(), "{wrong}");
        }
    }
}
