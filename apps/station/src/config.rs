// SPDX-License-Identifier: MPL-2.0

//! The settings of the station, a TOML file that is made at the first start.

use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

use perfect_sdr_engine::is_remote;
use perfect_sdr_remote::{DEFAULT_PORT, SHORTEST_PASSWORD, new_password};
use perfect_sdr_rig::Address;
use toml::{Table, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub name: String,
    pub password: String,
    pub listen: IpAddr,
    pub port: u16,
    /// Whether apps in the same network find it by its name.
    pub findable: bool,
    /// As the app writes it: `usb`, `usb:SERIAL`, `host:port` or `sdr://host:port`.
    pub radio: String,
    /// Used instead of `radio` if it is there.
    pub transceiver: Option<Transceiver>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transceiver {
    pub address: Address,
    /// Id of the sound card that hears it, empty for the default of the system.
    pub sound: String,
    pub volume_db: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            name: "Remote station".into(),
            password: new_password(),
            listen: Ipv4Addr::UNSPECIFIED.into(),
            port: DEFAULT_PORT,
            findable: true,
            radio: "usb".into(),
            transceiver: None,
        }
    }
}

/// The usual place of the file.
pub fn usual_path() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let named = |variable: &str, usual: &str| {
        std::env::var_os(variable).map_or_else(|| home.join(usual), PathBuf::from)
    };
    let folder = if cfg!(target_vendor = "apple") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        named("APPDATA", "AppData/Roaming")
    } else {
        named("XDG_CONFIG_HOME", ".config")
    };
    Some(folder.join("perfect-sdr/station.toml"))
}

impl Config {
    /// Reads the file. If there is none, it is made with a new password.
    pub fn load(path: &Path) -> Result<Self, String> {
        let failed = |e: io::Error| format!("{}: {e}", path.display());
        match std::fs::read_to_string(path) {
            Ok(text) => Self::read(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let config = Self::default();
                config.save(path).map_err(failed)?;
                Ok(config)
            }
            Err(e) => Err(failed(e)),
        }
    }

    /// Writes a new file that only this user can read, because of the password.
    fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path)?.write_all(self.text().as_bytes())
    }

    fn text(&self) -> String {
        let quoted = |text: &str| Value::String(text.into()).to_string();
        format!(
            "\
# Settings of the remote station of Perfect SDR. Start it again after a change.

# How the station is called in the app.
name = {}

# The app asks for it. Everything between the app and the station is encrypted. One of your own needs at least {SHORTEST_PASSWORD}
# characters.
password = {}

# Where it listens. \"0.0.0.0\" is every network with IPv4, \"::\" also with IPv6, \"127.0.0.1\" only this computer.
listen = {}
port = {}

# Whether apps in the same network find it by itself.
findable = {}

# The receiver: \"usb\" for the first RTL-SDR stick on USB; perfect-sdr-station --sticks shows the names of others.
# \"host:port\" is rtl_tcp and
# \"sdr://host:port\" a SpyServer.
radio = {}

# A transceiver instead of the receiver. Its sound comes in through a sound card; perfect-sdr-station --sounds shows
# the names to write here, and \"\" is the one the system uses.
#[transceiver]
#control = \"rigctld\"          # or \"icom\" for the network port of an Icom
#address = \"localhost:4532\"
#user = \"\"                    # only for \"icom\"
#password = \"\"
#sound = \"\"
#volume_db = 0
",
            quoted(&self.name),
            quoted(&self.password),
            quoted(&self.listen.to_string()),
            self.port,
            self.findable,
            quoted(&self.radio),
        )
    }

    fn read(text: &str) -> Result<Self, String> {
        let table: Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
        let known = [
            "name",
            "password",
            "listen",
            "port",
            "findable",
            "radio",
            "transceiver",
        ];
        only(&table, &known)?;
        let config = Self {
            name: string(&table, "name", "Remote station")?,
            password: string(&table, "password", "")?,
            listen: string(&table, "listen", "0.0.0.0")?
                .parse()
                .map_err(|_| "listen has to be an address such as \"0.0.0.0\"")?,
            port: match table.get("port") {
                None => DEFAULT_PORT,
                Some(port) => port
                    .as_integer()
                    .and_then(|p| p.try_into().ok())
                    .ok_or("port has to be a number up to 65535")?,
            },
            findable: match table.get("findable") {
                None => true,
                Some(on) => on.as_bool().ok_or("findable has to be true or false")?,
            },
            radio: string(&table, "radio", "usb")?,
            transceiver: match table.get("transceiver") {
                None => None,
                Some(Value::Table(table)) => Some(Transceiver::read(table)?),
                Some(_) => return Err("[transceiver] has to be a section".into()),
            },
        };
        config.check()?;
        Ok(config)
    }

    /// Whether a station can run with it.
    pub fn check(&self) -> Result<(), String> {
        if self.password.trim().chars().count() < SHORTEST_PASSWORD {
            return Err(format!(
                "the password needs at least {SHORTEST_PASSWORD} characters"
            ));
        }
        if self.radio.trim().is_empty() {
            return Err("radio is empty".into());
        }
        if is_remote(&self.radio) {
            return Err("radio cannot be another remote station".into());
        }
        Ok(())
    }
}

impl Transceiver {
    fn read(table: &Table) -> Result<Self, String> {
        let known = [
            "control",
            "address",
            "user",
            "password",
            "sound",
            "volume_db",
        ];
        only(table, &known)?;
        let address = string(table, "address", "localhost")?;
        let address = match string(table, "control", "rigctld")?.as_str() {
            "rigctld" => Address::Rigctld(address),
            "icom" => Address::Icom {
                host: address,
                user: string(table, "user", "")?,
                password: string(table, "password", "")?,
            },
            _ => return Err("control has to be \"rigctld\" or \"icom\"".into()),
        };
        Ok(Self {
            address,
            sound: string(table, "sound", "")?,
            volume_db: match table.get("volume_db") {
                None => 0.0,
                Some(v) => v
                    .as_float()
                    .or(v.as_integer().map(|i| i as f64))
                    .filter(|v| (-60.0..=60.0).contains(v))
                    .ok_or("volume_db has to be a number from -60 to 60")?
                    as f32,
            },
        })
    }
}

fn string(table: &Table, name: &str, usual: &str) -> Result<String, String> {
    match table.get(name) {
        None => Ok(usual.into()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(format!("{name} has to be in quotes")),
    }
}

/// A name with a mistake in it would otherwise do nothing, silently.
fn only(table: &Table, known: &[&str]) -> Result<(), String> {
    match table.keys().find(|k| !known.contains(&k.as_str())) {
        Some(other) => Err(format!("there is no setting \"{other}\"")),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_a_file_and_reads_it_again() {
        let folder = std::env::temp_dir().join(format!("psdr-station-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.join("deep/station.toml");
        let first = Config::load(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), first);
        assert!(first.password.len() >= SHORTEST_PASSWORD);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // The example in the comments works too.
        let text = std::fs::read_to_string(&path).unwrap();
        let (before, example) = text.split_once("#[transceiver]").unwrap();
        let example = example.replace("\n#", "\n");
        let config = Config::read(&format!("{before}[transceiver]{example}")).unwrap();
        let expected = Transceiver {
            address: Address::Rigctld("localhost:4532".into()),
            sound: String::new(),
            volume_db: 0.0,
        };
        assert_eq!(config.transceiver, Some(expected));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn names_with_quotes_survive() {
        let config = Config {
            name: "Ham \"shack\" \\ 1".into(),
            ..Default::default()
        };
        assert_eq!(Config::read(&config.text()).unwrap(), config);
    }

    #[test]
    fn says_what_is_wrong() {
        let password = "password = \"long enough\"\n";
        for (text, part) in [
            ("", "password"),
            ("password = \"short\"", "10 characters"),
            ("pasword = \"long enough\"", "pasword"),
            ("password = 1234567890", "quotes"),
            ("password", "line 1"),
        ] {
            let error = Config::read(text).unwrap_err();
            assert!(error.contains(part), "{text}: {error}");
        }
        for (text, part) in [
            ("port = 70000", "65535"),
            ("listen = \"here\"", "0.0.0.0"),
            ("findable = 1", "true or false"),
            ("radio = \"\"", "empty"),
            ("radio = \"station://a\"", "another"),
            ("transceiver = 1", "section"),
            ("[transceiver]\ncontrol = \"cat\"", "icom"),
            ("[transceiver]\nvolume_db = 99", "-60 to 60"),
            ("[transceiver]\nspeed = 1", "speed"),
        ] {
            let error = Config::read(&format!("{password}{text}")).unwrap_err();
            assert!(error.contains(part), "{text}: {error}");
        }
        assert!(Config::read(password).is_ok());
    }
}
