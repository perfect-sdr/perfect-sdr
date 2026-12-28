// SPDX-License-Identifier: MPL-2.0

//! The settings of the station, a TOML file that is made at the first start.

use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

use perfect_sdr_engine::is_remote;
use perfect_sdr_remote::{DEFAULT_PORT, SHORTEST_PASSWORD, new_password};
use perfect_sdr_rig::Address;
use toml::{Table, Value};

use crate::web::Public;

/// Every receiver on USB, also one that is plugged in later.
pub const ALL: &str = "all";

/// The file beside that with the settings.
pub const PLANS: &str = "station-recordings.json";
/// The file with those whom the owner lets in, beside it.
pub const USERS: &str = "station-users.json";

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub name: String,
    pub password: String,
    pub listen: IpAddr,
    pub port: u16,
    /// Whether apps in the same network find it by its name.
    pub findable: bool,
    /// As the app writes them: `usb`, `usb:SERIAL`, `host:port` or `sdr://host:port`, or [`ALL`]. Those who do not say
    /// which one they want get the first.
    pub radios: Vec<String>,
    /// The first radio, if it is there.
    pub transceiver: Option<Transceiver>,
    /// The private network it can also be reached through.
    pub tailnet: Option<perfect_sdr_tailnet::Settings>,
    /// Where recordings go. Nothing is a folder in the home of the user.
    pub recordings: Option<PathBuf>,
    /// The file in which the station remembers what it is to record.
    pub plans: Option<PathBuf>,
    /// Whether the program around it starts it again when the owner asks for that.
    pub restarts: bool,
    /// Where this was read from.
    pub file: Option<PathBuf>,
    /// The page for everybody, off without it.
    pub public: Option<Public>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transceiver {
    pub address: Address,
    /// Id of the sound card that hears it, empty for the default of the system.
    pub sound: String,
    pub volume_db: f32,
    /// Id of the sound card that leads to it, empty if there is none. Never a default: that would be a loudspeaker.
    pub send_sound: String,
    pub send_volume_db: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            name: "Remote station".into(),
            password: new_password(),
            listen: Ipv4Addr::UNSPECIFIED.into(),
            port: DEFAULT_PORT,
            findable: true,
            radios: vec![ALL.into()],
            transceiver: None,
            tailnet: None,
            recordings: None,
            plans: None,
            restarts: false,
            file: None,
            public: None,
        }
    }
}

/// Where recordings go if nothing else was chosen.
pub fn usual_recordings() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
    home.join(crate::disk::FOLDER)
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
            Ok(text) => {
                let mut config =
                    Self::read(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                config.plans = Some(path.with_file_name(PLANS));
                config.file = Some(path.into());
                if let Some(tailnet) = &mut config.tailnet {
                    tailnet.file = path.with_file_name("station-tailscale.json");
                }
                Ok(config)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut config = Self::default();
                config.save(path).map_err(failed)?;
                config.plans = Some(path.with_file_name(PLANS));
                config.file = Some(path.into());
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

# The receivers. \"all\" is every one on USB, also those that are plugged in later. A list names them, and the first one
# is the usual one: [\"usb:00000001\", \"localhost:1234\", \"sdr://localhost:5555\"]. perfect-sdr-station --sticks shows the
# names of those on USB, \"host:port\" is rtl_tcp and \"sdr://host:port\" a SpyServer.
radio = {}

# Where recordings go, for example \"/srv/radio\". Empty is the folder \"Perfect SDR recordings\" of this user. What is recorded
# and when is chosen in the app, also another disk that is plugged in.
recordings = \"\"

# true: the station can be reached from everywhere with your own Tailscale account, without opening a port. It shows a page
# to sign in at the next start.
tailscale = false
# The https:// address of a Headscale server of your own, instead of Tailscale.
tailscale_server = \"\"
# A key from the settings of the account, instead of the page to sign in.
tailscale_key = \"\"

# A page for everybody: whoever opens it in a browser listens to a band, each on a frequency of their own, without a
# password. It is off until the lines below stand here without the # in front. Visitors only listen: they cannot move the
# band and never transmit. Before others can reach it from the internet, one port of the router has to lead to it.
#[public]
#port = 7389
#listeners = 10                # most people at the same time
#open = [\"amateur\"]           # what they may hear; also \"amateur americas\", \"amateur asia-pacific\", \"broadcast\", \"cb\"
#                              # or a range in kHz such as \"7000-7200\". In many countries other services may not be shared.
#title = \"\"                    # the rest is shown on the page, each only if it is not empty
#callsign = \"\"
#locator = \"\"
#antenna = \"\"
#radio = \"\"
#computer = \"\"
#text = \"\"
#link = \"\"
#[[public.band]]               # one for each radio that visitors may use
#name = \"40 m\"
#radio = \"\"                    # as in the list above, \"\" is the first one
#center = 7100                 # middle of the band in kHz
#width = 960                   # or 1920 or 2400, in kHz
#gain = \"auto\"                # or a number in dB
#frequency = 7090              # where a visitor begins, in kHz
#mode = \"LSB\"
#antenna = \"\"

# A transceiver. It is used instead of the receivers, or beside them if radio is a list. Its sound comes in through a sound card; perfect-sdr-station --sounds shows
# the names to write here, and \"\" is the one the system uses.
#[transceiver]
#control = \"rigctld\"          # or \"icom\" for the network port of an Icom
#address = \"localhost:4532\"
#user = \"\"                    # only for \"icom\"
#password = \"\"
#sound = \"\"
#volume_db = 0
#send_sound = \"\"              # the sound card that leads to it, to speak and send tones; \"\" is none
#send_volume_db = 0
",
            quoted(&self.name),
            quoted(&self.password),
            quoted(&self.listen.to_string()),
            self.port,
            self.findable,
            match self.radios.as_slice() {
                [one] => quoted(one),
                all => {
                    let all: Vec<String> = all.iter().map(|r| quoted(r)).collect();
                    format!("[{}]", all.join(", "))
                }
            },
        )
    }

    pub(crate) fn read(text: &str) -> Result<Self, String> {
        let table: Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
        let known = [
            "name",
            "password",
            "listen",
            "port",
            "findable",
            "radio",
            "transceiver",
            "tailscale",
            "tailscale_server",
            "tailscale_key",
            "recordings",
            "public",
        ];
        only(&table, &known)?;
        let (transceiver, radios) = (table.contains_key("transceiver"), table.get("radio"));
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
            radios: match radios {
                // Files from before there could be several mean one of both.
                Some(Value::String(_)) | None if transceiver => Vec::new(),
                Some(Value::Array(all)) => all
                    .iter()
                    .map(|r| r.as_str().map(Into::into))
                    .collect::<Option<_>>()
                    .ok_or("radio has to be a list of names in quotes")?,
                _ => vec![string(&table, "radio", ALL)?],
            },
            transceiver: match table.get("transceiver") {
                None => None,
                Some(Value::Table(table)) => Some(Transceiver::read(table)?),
                Some(_) => return Err("[transceiver] has to be a section".into()),
            },
            tailnet: match table.get("tailscale") {
                None | Some(Value::Boolean(false)) => None,
                Some(Value::Boolean(true)) => Some(perfect_sdr_tailnet::Settings {
                    file: "station-tailscale.json".into(),
                    server: string(&table, "tailscale_server", "")?,
                    name: perfect_sdr_tailnet::STATION.into(),
                    key: string(&table, "tailscale_key", "")?,
                }),
                Some(_) => return Err("tailscale has to be true or false".into()),
            },
            recordings: Some(string(&table, "recordings", "")?)
                .filter(|r| !r.trim().is_empty())
                .map(Into::into),
            plans: None,
            restarts: false,
            file: None,
            public: match table.get("public") {
                None => None,
                Some(Value::Table(table)) => Some(Public::read(table)?),
                Some(_) => return Err("[public] has to be a section".into()),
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
        if self.radios.is_empty() && self.transceiver.is_none()
            || self.radios.iter().any(|r| r.trim().is_empty())
        {
            return Err("radio is empty".into());
        }
        if self.radios.iter().any(|r| is_remote(r)) {
            return Err("radio cannot be another remote station".into());
        }
        if let Some(public) = &self.public {
            public.check()?;
            let is_known = |radio: &String| self.radios.contains(radio);
            let all = is_known(&ALL.into());
            let named = public.bands.iter().map(|b| &b.radio);
            if let Some(other) = named
                .filter(|r| !r.is_empty() && !all)
                .find(|r| !is_known(r))
            {
                return Err(format!(
                    "[[public.band]] names \"{other}\", which is not in radio"
                ));
            }
        }
        Ok(())
    }
}

/// Switches Tailscale on in the file, which is made if there is none.
pub fn switch_tailscale_on(path: &Path) -> Result<(), String> {
    Config::load(path)?;
    let failed = |e: io::Error| format!("{}: {e}", path.display());
    let text = std::fs::read_to_string(path).map_err(failed)?;
    let mut lines: Vec<&str> = text.lines().collect();
    let is_switch = |line: &&str| {
        line.split('=')
            .next()
            .is_some_and(|n| n.trim() == "tailscale")
    };
    match lines.iter().position(is_switch) {
        Some(place) => lines[place] = "tailscale = true",
        // Behind a section it would belong to that.
        None => lines.insert(0, "tailscale = true"),
    }
    std::fs::write(path, lines.join("\n") + "\n").map_err(failed)
}

/// While this file is there, those who use the station may transmit with it. A person makes it, with `--transmitting on`.
pub fn permission(path: &Path) -> PathBuf {
    path.with_file_name("station-may-transmit")
}

/// Allows it or takes it back. The station that runs looks every moment.
pub fn permit(path: &Path, allowed: bool) -> Result<(), String> {
    let file = permission(path);
    let done = match allowed {
        true => std::fs::write(&file, "Until the station ends\n"),
        false => std::fs::remove_file(&file),
    };
    match done {
        Err(e) if allowed || e.kind() != io::ErrorKind::NotFound => {
            Err(format!("{}: {e}", file.display()))
        }
        _ => Ok(()),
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
            "send_sound",
            "send_volume_db",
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
            volume_db: volume(table, "volume_db")?,
            send_sound: string(table, "send_sound", "")?,
            send_volume_db: volume(table, "send_volume_db")?,
        })
    }
}

fn volume(table: &Table, name: &str) -> Result<f32, String> {
    let Some(value) = table.get(name) else {
        return Ok(0.0);
    };
    let db = value.as_float().or(value.as_integer().map(|i| i as f64));
    let db = db.filter(|v| (-60.0..=60.0).contains(v));
    db.map(|v| v as f32)
        .ok_or(format!("{name} has to be a number from -60 to 60"))
}

pub(crate) fn string(table: &Table, name: &str, usual: &str) -> Result<String, String> {
    match table.get(name) {
        None => Ok(usual.into()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(format!("{name} has to be in quotes")),
    }
}

/// A name with a mistake in it would otherwise do nothing, silently.
pub(crate) fn only(table: &Table, known: &[&str]) -> Result<(), String> {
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
            send_sound: String::new(),
            send_volume_db: 0.0,
        };
        assert_eq!(
            (config.transceiver, config.radios),
            (Some(expected), vec![])
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_example_of_a_public_page_works() {
        let text = Config::default().text();
        let (before, rest) = text.split_once("#[public]").unwrap();
        let (example, _) = rest.split_once("\n\n").unwrap();
        let example = example.replace("\n#", "\n");
        let whole = format!("{before}[public]{example}");
        let public = Config::read(&whole).unwrap().public.unwrap();
        assert_eq!(public.bands[0].name, "40 m");
        assert_eq!((public.port, public.listeners), (7389, 10));
        assert_eq!(Config::read(&text).unwrap().public, None, "off at first");
        let elsewhere = whole
            .replace("radio = \"all\"", "radio = \"usb:1\"")
            .replace("name = \"40 m\"\nradio = \"\"", "radio = \"usb:2\"");
        assert!(Config::read(&elsewhere).unwrap_err().contains("usb:2"));
    }

    #[test]
    fn a_person_permits_to_transmit() {
        let folder = std::env::temp_dir().join(format!("psdr-station-may-{}", std::process::id()));
        let path = folder.join("station.toml");
        assert!(permit(&path, true).is_err(), "there is no such folder");
        std::fs::create_dir_all(&folder).unwrap();
        permit(&path, false).unwrap();
        permit(&path, true).unwrap();
        assert!(permission(&path).exists());
        permit(&path, false).unwrap();
        assert!(!permission(&path).exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn tailscale_is_switched_on_in_the_file() {
        let folder = std::env::temp_dir().join(format!("psdr-station-tail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.join("station.toml");
        assert_eq!(Config::load(&path).unwrap().tailnet, None);
        switch_tailscale_on(&path).unwrap();
        let config = Config::load(&path).unwrap();
        let tailnet = config.tailnet.unwrap();
        assert_eq!(tailnet.file, folder.join("station-tailscale.json"));
        assert_eq!(tailnet.server, "");
        // Older files do not have the line.
        let old = "password = \"long enough\"\n[transceiver]\nsound = \"\"\n";
        std::fs::write(&path, old).unwrap();
        switch_tailscale_on(&path).unwrap();
        let config = Config::load(&path).unwrap();
        assert!(config.tailnet.is_some() && config.transceiver.is_some());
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
    fn a_list_has_several_radios() {
        let several = Config {
            radios: vec!["usb:1".into(), "sdr://a".into()],
            ..Default::default()
        };
        assert_eq!(Config::read(&several.text()).unwrap(), several);
        let text = "password = \"long enough\"\nradio = [\"all\"]\n[transceiver]";
        let both = Config::read(text).unwrap();
        assert!(both.transceiver.is_some() && both.radios == [ALL]);
        assert_eq!(
            Config::read("password = \"long enough\"").unwrap().radios,
            [ALL]
        );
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
            ("radio = []", "empty"),
            ("radio = [1]", "quotes"),
            ("radio = [\"station://a\"]", "another"),
            ("radio = \"station://a\"", "another"),
            ("transceiver = 1", "section"),
            ("tailscale = 1", "true or false"),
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
