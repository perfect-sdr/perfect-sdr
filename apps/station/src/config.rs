// SPDX-License-Identifier: MPL-2.0

//! The settings of the station, a TOML file that is made at the first start.

use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

use perfect_sdr_engine::is_remote;
use perfect_sdr_remote::{DEFAULT_PORT, SHORTEST_PASSWORD, new_password};
use perfect_sdr_rig::{self as rig, Address, Definition, Keying, Line, Place};
use perfect_sdr_rotor::{Limits, Protocol, Setup, is_serial};
use toml::{Table, Value};

use crate::web::{Public, Ranges};

/// Every receiver on USB, also one that is plugged in later.
pub const ALL: &str = "all";

/// The file beside that with the settings.
pub const PLANS: &str = "station-recordings.json";
/// The file with those whom the owner lets in, beside it.
pub const USERS: &str = "station-users.json";
/// Whom the owner has blocked on the public page, and its numbers.
pub const VISITORS: &str = "station-visitors.json";
/// Names of frequencies that the public page shows.
pub const LABELS: &str = "station-labels.txt";
/// Certificate of the public page with its keys.
pub const CERTIFICATE: &str = "station-certificate.json";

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
    pub rotator: Option<Rotator>,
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
    /// What makes it transmit.
    pub keying: Keying,
    /// Id of the sound card that hears it, empty for the default of the system.
    pub sound: String,
    pub volume_db: f32,
    /// Id of the sound card that leads to it, empty if there is none. Never a default: that would be a loudspeaker.
    pub send_sound: String,
    pub send_volume_db: f32,
}

/// The types of rotators, called as in the app.
pub const ROTATORS: [(&str, Protocol); 16] = [
    ("Yaesu GS-232", Protocol::Yaesu),
    ("Yaesu GS-232, no answers", Protocol::YaesuSilent),
    ("EasyComm 1", Protocol::EasyComm1),
    ("EasyComm 2", Protocol::EasyComm2),
    ("EasyComm 3, SatNOGS", Protocol::EasyComm3),
    ("SPID Rot2Prog, MD-01", Protocol::Spid),
    ("SPID Rot1Prog", Protocol::Rot1Prog),
    ("Hy-Gain DCU-1, Rotor-EZ", Protocol::Dcu1),
    ("Green Heron RT-20, RT-21", Protocol::GreenHeron),
    ("M2 RC2800PX", Protocol::M2),
    ("M2 RC2800PRKX2SU", Protocol::M2Prkx),
    ("Prosistel D, CBOX", Protocol::Prosistel),
    ("Radant AZ, AZV", Protocol::Radant),
    ("Yaesu transceiver", Protocol::YaesuRadio),
    ("Hamlib", Protocol::Rotctld),
    ("PstRotator", Protocol::PstRotator),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Rotator {
    /// How it is called in the app.
    pub name: String,
    pub setup: Setup,
    /// Where it goes to be parked. Without it, to the place that is set in the controller.
    pub parking: Option<(f64, Option<f64>)>,
    /// Whether those who use the station may turn it.
    pub others_may_turn: bool,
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
            rotator: None,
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

/// What this computer is called in its network, which tells several stations apart from the start.
fn computer_name() -> Option<String> {
    let name = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else if cfg!(target_os = "macos") {
        let told = std::process::Command::new("scutil")
            .args(["--get", "ComputerName"])
            .output();
        let told = told.ok()?;
        String::from_utf8(told.stdout).ok()
    } else {
        std::fs::read_to_string("/proc/sys/kernel/hostname").ok()
    };
    let name = name?.trim().to_string();
    (!name.is_empty() && name != "localhost" && !name.contains(char::is_control)).then_some(name)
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
                let mut config = Self::read(&text, path.parent())
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                config.plans = Some(path.with_file_name(PLANS));
                config.file = Some(path.into());
                if let Some(tailnet) = &mut config.tailnet {
                    tailnet.file = path.with_file_name("station-tailscale.json");
                }
                Ok(config)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut config = Self::default();
                if let Some(name) = computer_name() {
                    config.name = name;
                }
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

    /// What visitors of the page may hear, also while it is off.
    pub(crate) fn open_to_visitors(&self) -> Ranges {
        let text = self
            .file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok());
        let table = text.and_then(|t| t.parse::<Table>().ok());
        let open = table
            .as_ref()
            .and_then(|t| t.get("public")?.get("open")?.as_array());
        let words = open.map(|all| all.iter().filter_map(Value::as_str));
        words
            .and_then(|words| Ranges::read(words).ok())
            .unwrap_or_default()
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
#on = true
#port = 7389
#listeners = 10                # most people at the same time
#each = 3                      # most of them from one address
#minutes = 0                   # most listening from one address in a day, 0 is no limit
#idle = 60                     # when all places are taken, who has touched nothing for so many minutes gives the place away
#open = [\"amateur\"]           # what they may hear; also \"amateur americas\", \"amateur asia-pacific\", \"broadcast\", \"cb\"
#                              # or a range in kHz such as \"7000-7200\". In many countries other services may not be shared.
#decode = [\"FT8\", \"FT4\", \"CW\"] # what the station reads for all visitors, [] is nothing
#rewind = 30                   # seconds that visitors can go back; a band of 960 kHz needs 2 MB of memory for each
#statistics = false            # true: visitors see what was heard most in the last 30 days, and at which hours
#messages = false              # true: visitors can write to you, and you read it in the app
#title = \"\"                    # the rest is shown on the page, each only if it is not empty
#callsign = \"\"
#locator = \"\"
#antenna = \"\"
#radio = \"\"
#computer = \"\"
#text = \"\"
#link = \"\"
#logo = \"\"                     # a picture beside this file, at most 1 MB
#donate = \"\"                   # a link where visitors can give something for the station
#color = \"\"                    # of buttons and links, such as \"#4f9de0\"
#[[public.band]]               # one for each radio that visitors may use, or several with times, see docs/public-page.md
#name = \"40 m\"
#radio = \"\"                    # as in the list above, \"\" is the first one
#center = 7100                 # middle of the band in kHz
#width = 960                   # what visitors see of it in kHz, at most 2400
#gain = \"auto\"                # or a number in dB
#frequency = 7090              # where a visitor begins, in kHz
#mode = \"LSB\"
#antenna = \"\"
#first = false                 # true: visitors who have not chosen begin here
#meter = 0                     # what is added to the strength of signals to have dBm; then the page also shows S
#[[public.event]]              # what the page announces, also with places that are kept, see docs/public-page.md
#name = \"Sunday net\"
#times = [\"Sun 09:00-10:30\"]
#[[public.station]]            # another station that the page shows too, such as one of the same club
#link = \"https://example.org\"
#[public.domain]               # a name on the internet that follows the address of the home, see docs/public-page.md
#name = \"q0abc.duckdns.org\"
#service = \"none\"             # \"duckdns\", \"desec\", \"cloudflare\" or \"dyndns2\", and then with its secret in token
#token = \"\"
#certificate = false           # true fetches one from Let's Encrypt, whose terms you accept with that
#[public.sites]                # other websites that may show the player and the receiver, and the most listeners from each
#\"club.example\" = 5            # 0 is no limit; \"*\" is every website. /widgets of the page makes the code for them

# A transceiver. It is used instead of the receivers, or beside them if radio is a list. Its sound comes in through a sound card; perfect-sdr-station --sounds shows
# the names to write here, and \"\" is the one the system uses.
#[transceiver]
## How it is reached: \"cable\" is USB or a serial port, \"network\" the network port of the radio or of a box with serial ports
## such as ser2net, \"icom\" the network port of an Icom. \"rigctld\", \"flrig\" and \"omnirig\" are programs that control the radio.
#control = \"rigctld\"
#address = \"localhost:4532\"    # with \"omnirig\" 1 or 2
#user = \"\"
#password = \"\"
## For \"cable\" and \"network\": which one it is. perfect-sdr-station --transceivers shows the names and the ports. Files of
## your own for other radios go into the folder radios beside this file.
#model = \"\"                   # such as \"icom-ic-7300\"
#port = \"\"                    # such as \"/dev/ttyUSB0\" or \"COM3\"
#speed = 0                    # 0 finds it by itself
#civ = \"\"                     # address of an Icom, if you have changed it, such as \"94\"
## What makes it transmit: \"command\", or the wire \"rts\" or \"dtr\" of key_port, where \"\" is the same port.
#keying = \"command\"
#key_port = \"\"
#sound = \"\"
#volume_db = 0
#send_sound = \"\"              # the sound card that leads to it, to speak and send tones; \"\" is none
#send_volume_db = 0

# The rotator of the antenna.
#[rotator]
#type = \"Yaesu GS-232\"       # or {}
#address = \"/dev/ttyUSB0\"    # a serial port such as \"COM3\", or \"host:port\"; \"\" is this computer for a program such as Hamlib
#speed = 0                   # of the serial port; 0 is the usual one of the type
#name = \"\"                   # how it is called in the app; \"\" is the type
#left = 0                    # its ends in degrees: -180 and 180 for a stop in the south, 0 and 450 for an overlap
#right = 360
#elevation = false           # true if it can also raise the antenna, between these two
#lowest = 0
#highest = 90
#offset = 0                  # what the controller says is so much less than the real direction
#elevation_offset = 0
#parking = \"\"                # such as \"180\", or \"180 90\" with the elevation; \"\" is the place set in the controller
#others_may_turn = false     # true: those who use the station may turn it. Make sure that nobody stands at the mast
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
            rotator_types(1),
        )
    }

    /// With files for other transceivers in the folder `radios` of `folder`.
    pub(crate) fn read(text: &str, folder: Option<&Path>) -> Result<Self, String> {
        let table: Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
        let known = [
            "name",
            "password",
            "listen",
            "port",
            "findable",
            "radio",
            "transceiver",
            "rotator",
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
                Some(Value::Table(table)) => Some(Transceiver::read(table, folder)?),
                Some(_) => return Err("[transceiver] has to be a section".into()),
            },
            rotator: match table.get("rotator") {
                None => None,
                Some(Value::Table(table)) => {
                    Some(Rotator::read(table).map_err(|e| format!("[rotator] {e}"))?)
                }
                Some(_) => return Err("[rotator] has to be a section".into()),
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
                // The app switches it off without forgetting the rest.
                Some(Value::Table(table)) if table.get("on") == Some(&Value::Boolean(false)) => {
                    None
                }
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
    fn read(table: &Table, folder: Option<&Path>) -> Result<Self, String> {
        let known = [
            "control",
            "address",
            "user",
            "password",
            "model",
            "port",
            "speed",
            "civ",
            "keying",
            "key_port",
            "sound",
            "volume_db",
            "send_sound",
            "send_volume_db",
        ];
        only(table, &known)?;
        let address = string(table, "address", "localhost")?;
        let (user, password) = (string(table, "user", "")?, string(table, "password", "")?);
        let control = string(table, "control", "rigctld")?;
        let address = match control.as_str() {
            "cable" | "network" => {
                let radio = model(&string(table, "model", "")?, folder)?;
                let place = match control.as_str() {
                    "cable" => Place::Serial {
                        port: Some(string(table, "port", "")?)
                            .filter(|p| !p.is_empty())
                            .ok_or("port is missing, such as \"/dev/ttyUSB0\"")?,
                        baud: match table.get("speed").map(Value::as_integer) {
                            None | Some(Some(0)) => None,
                            Some(speed) => Some(
                                speed
                                    .and_then(|s| u32::try_from(s).ok())
                                    .ok_or("speed has to be a number such as 9600")?,
                            ),
                        },
                    },
                    _ => Place::Network {
                        host: address,
                        user,
                        password,
                    },
                };
                let civ = string(table, "civ", "")?;
                let civ = match civ.trim().trim_start_matches("0x") {
                    "" => None,
                    digits => {
                        let civ = u8::from_str_radix(digits.trim_end_matches('h'), 16).ok();
                        let civ = civ.filter(|a| (1..0xe0).contains(a));
                        Some(civ.ok_or("civ has to be \"01\" to \"DF\"")?)
                    }
                };
                Address::Radio { radio, place, civ }
            }
            "flrig" => Address::Flrig(match table.contains_key("address") {
                true => address,
                false => "localhost".into(),
            }),
            "omnirig" => Address::OmniRig(match address.as_str() {
                "1" | "localhost" => 1,
                "2" => 2,
                _ => return Err("address has to be \"1\" or \"2\" with \"omnirig\"".into()),
            }),
            "rigctld" => Address::Rigctld(address),
            "icom" => Address::Icom {
                host: address,
                user,
                password,
            },
            _ => {
                let all = "\"cable\", \"network\", \"icom\", \"rigctld\", \"flrig\" or \"omnirig\"";
                return Err(format!("control has to be {all}"));
            }
        };
        let line = match string(table, "keying", "command")?.as_str() {
            "command" => None,
            "rts" => Some(Line::Rts),
            "dtr" => Some(Line::Dtr),
            _ => return Err("keying has to be \"command\", \"rts\" or \"dtr\"".into()),
        };
        let port = Some(string(table, "key_port", "")?).filter(|p| !p.is_empty());
        Ok(Self {
            address,
            keying: line.map_or(Keying::Command, |line| Keying::Wire { line, port }),
            sound: string(table, "sound", "")?,
            volume_db: volume(table, "volume_db")?,
            send_sound: string(table, "send_sound", "")?,
            send_volume_db: volume(table, "send_volume_db")?,
        })
    }
}

/// All names from this place in the list on, as they are written in the file.
fn rotator_types(from: usize) -> String {
    let names = ROTATORS[from..].iter().map(|r| format!("\"{}\"", r.0));
    names.collect::<Vec<_>>().join(", ")
}

impl Rotator {
    fn read(table: &Table) -> Result<Self, String> {
        let known = [
            "type",
            "address",
            "speed",
            "name",
            "left",
            "right",
            "elevation",
            "lowest",
            "highest",
            "offset",
            "elevation_offset",
            "parking",
            "others_may_turn",
        ];
        only(table, &known)?;
        let name = string(table, "type", ROTATORS[0].0)?;
        let is_it = |r: &&(&str, Protocol)| r.0.eq_ignore_ascii_case(name.trim());
        let (name, protocol) = *ROTATORS
            .iter()
            .find(is_it)
            .ok_or_else(|| format!("type has to be one of {}", rotator_types(0)))?;
        let address = string(table, "address", "")?;
        let address = match address.trim() {
            "" if protocol.is_program() => "localhost",
            "" => return Err("address is missing: a serial port, or \"host:port\"".into()),
            port if protocol.is_program() && is_serial(port) => {
                return Err(format!(
                    "address has to be that of the computer with {name}, not a serial port"
                ));
            }
            address => address,
        };
        let limits = Limits {
            left: degrees(table, "left", 0.0)?,
            right: degrees(table, "right", 360.0)?,
            elevation: match truth(table, "elevation")? {
                true => Some((
                    degrees(table, "lowest", 0.0)?,
                    degrees(table, "highest", 90.0)?,
                )),
                false => None,
            },
        };
        limits.check()?;
        let parking = parking(&string(table, "parking", "")?)?;
        if let Some((azimuth, elevation)) = parking {
            let aim = limits.aim(azimuth, elevation, None);
            aim.map_err(|e| format!("parking: {e}"))?;
        }
        let mut setup = Setup::new(protocol, address, limits);
        match table.get("speed").map(|s| s.as_integer()) {
            None | Some(Some(0)) => {}
            Some(Some(speed @ 50..=4_000_000)) => setup.baud = speed as u32,
            Some(_) => return Err("speed has to be a number such as 9600, or 0".into()),
        }
        setup.offset = (
            degrees(table, "offset", 0.0)?,
            degrees(table, "elevation_offset", 0.0)?,
        );
        Ok(Self {
            name: match string(table, "name", "")?.trim() {
                "" => name.into(),
                own => own.into(),
            },
            setup,
            parking,
            others_may_turn: truth(table, "others_may_turn")?,
        })
    }
}

/// Reads "180" or "180 90". Nothing is written for the place that the controller knows.
fn parking(text: &str) -> Result<Option<(f64, Option<f64>)>, String> {
    let wrong = || "parking has to be like \"180\" or \"180 90\"".to_string();
    let numbers: Option<Vec<f64>> = text.split_whitespace().map(|w| w.parse().ok()).collect();
    match numbers.ok_or_else(wrong)?[..] {
        [] => Ok(None),
        [azimuth] => Ok(Some((azimuth, None))),
        [azimuth, elevation] => Ok(Some((azimuth, Some(elevation)))),
        _ => Err(wrong()),
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_float().or(value.as_integer().map(|i| i as f64))
}

fn degrees(table: &Table, name: &str, usual: f64) -> Result<f64, String> {
    let value = table.get(name).map_or(Some(usual), number);
    let value = value.filter(|v| (-720.0..=720.0).contains(v));
    value.ok_or(format!("{name} has to be a number of degrees"))
}

pub(crate) fn truth(table: &Table, name: &str) -> Result<bool, String> {
    let value = table.get(name).map_or(Some(false), Value::as_bool);
    value.ok_or(format!("{name} has to be true or false"))
}

/// All transceivers that are known, those of the own files first.
pub fn models(folder: Option<&Path>) -> Vec<std::sync::Arc<Definition>> {
    let own = folder.map(|f| f.join("radios")).filter(|f| f.is_dir());
    let mut all = own.map(|f| rig::definitions_in(&f).0).unwrap_or_default();
    all.extend(rig::definitions().iter().cloned());
    all
}

fn model(name: &str, folder: Option<&Path>) -> Result<std::sync::Arc<Definition>, String> {
    let is_it = |d: &std::sync::Arc<Definition>| {
        d.id.eq_ignore_ascii_case(name) || d.title().eq_ignore_ascii_case(name)
    };
    models(folder).into_iter().find(is_it).ok_or(format!(
        "model = \"{name}\" is not known. perfect-sdr-station --transceivers shows all"
    ))
}

fn volume(table: &Table, name: &str) -> Result<f32, String> {
    let Some(value) = table.get(name) else {
        return Ok(0.0);
    };
    let db = number(value).filter(|v| (-60.0..=60.0).contains(v));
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
        // What is commented out begins right behind the sign, a remark after a space.
        let lines = example.lines().map(|l| match l.strip_prefix('#') {
            Some(setting) if !setting.starts_with(' ') => setting,
            _ => l,
        });
        let example = lines.collect::<Vec<_>>().join("\n");
        let config = Config::read(&format!("{before}[transceiver]{example}"), None).unwrap();
        let expected = Transceiver {
            address: Address::Rigctld("localhost:4532".into()),
            keying: Keying::Command,
            sound: String::new(),
            volume_db: 0.0,
            send_sound: String::new(),
            send_volume_db: 0.0,
        };
        assert_eq!(
            (&config.transceiver, &config.radios),
            (&Some(expected), &vec![])
        );
        let limits = Limits {
            left: 0.0,
            right: 360.0,
            elevation: None,
        };
        let expected = Rotator {
            name: "Yaesu GS-232".into(),
            setup: Setup::new(Protocol::Yaesu, "/dev/ttyUSB0", limits),
            parking: None,
            others_may_turn: false,
        };
        assert_eq!(config.rotator, Some(expected));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_example_of_a_public_page_works() {
        let text = Config::default().text();
        let (before, rest) = text.split_once("#[public]").unwrap();
        let (example, _) = rest.split_once("\n\n").unwrap();
        let example = example.replace("\n#", "\n");
        let whole = format!("{before}[public]{example}");
        let public = Config::read(&whole, None).unwrap().public.unwrap();
        assert_eq!(public.bands[0].name, "40 m");
        assert_eq!((public.port, public.listeners), (7389, 10));
        assert_eq!(
            Config::read(&text, None).unwrap().public,
            None,
            "off at first"
        );
        let elsewhere = whole
            .replace("radio = \"all\"", "radio = \"usb:1\"")
            .replace("name = \"40 m\"\nradio = \"\"", "radio = \"usb:2\"");
        assert!(
            Config::read(&elsewhere, None)
                .unwrap_err()
                .contains("usb:2")
        );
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
        assert_eq!(Config::read(&config.text(), None).unwrap(), config);
    }

    #[test]
    fn a_list_has_several_radios() {
        let several = Config {
            radios: vec!["usb:1".into(), "sdr://a".into()],
            ..Default::default()
        };
        assert_eq!(Config::read(&several.text(), None).unwrap(), several);
        let text = "password = \"long enough\"\nradio = [\"all\"]\n[transceiver]";
        let both = Config::read(text, None).unwrap();
        assert!(both.transceiver.is_some() && both.radios == [ALL]);
        assert_eq!(
            Config::read("password = \"long enough\"", None)
                .unwrap()
                .radios,
            [ALL]
        );
    }

    #[test]
    fn every_type_of_rotator_has_a_name() {
        for protocol in Protocol::ALL {
            assert!(ROTATORS.iter().any(|r| r.1 == protocol), "{protocol:?}");
        }
    }

    #[test]
    fn reads_a_rotator_with_everything() {
        let read = |text: &str| {
            Config::read(
                &format!("password = \"long enough\"\n[rotator]\n{text}"),
                None,
            )
            .unwrap()
            .rotator
            .unwrap()
        };
        let rotator = read(
            "type = \"spid rot2prog, md-01\"\naddress = \"COM3\"\nspeed = 1200\nname = \"Tower\"\n\
             left = -180\nright = 180.5\nelevation = true\nlowest = 5\nhighest = 180\n\
             offset = 180\nelevation_offset = -1.5\nparking = \"-90 45\"\nothers_may_turn = true",
        );
        let limits = Limits {
            left: -180.0,
            right: 180.5,
            elevation: Some((5.0, 180.0)),
        };
        let setup = Setup {
            baud: 1200,
            offset: (180.0, -1.5),
            ..Setup::new(Protocol::Spid, "COM3", limits)
        };
        let expected = Rotator {
            name: "Tower".into(),
            setup,
            parking: Some((-90.0, Some(45.0))),
            others_may_turn: true,
        };
        assert_eq!(rotator, expected);
        assert_eq!(read("type = \"Hamlib\"").setup.address, "localhost");
    }

    #[test]
    fn every_transceiver_can_be_at_the_station() {
        let read = |text: &str| {
            let text = format!("password = \"long enough\"\n[transceiver]\n{text}");
            Config::read(&text, None).map(|c| c.transceiver.unwrap())
        };
        for radio in rig::definitions() {
            for name in [radio.id.clone(), radio.title()] {
                let text = format!("control = \"cable\"\nmodel = {name:?}\nport = \"COM3\"");
                let Address::Radio { radio: found, .. } = read(&text).unwrap().address else {
                    panic!("{name}");
                };
                assert_eq!(found.title(), radio.title());
            }
        }
        let radio = rig::definitions()[0].clone();
        let id = &radio.id;
        let text = format!(
            "control = \"network\"\nmodel = {id:?}\naddress = \"box:4001\"\nciv = \"94h\"\nkeying = \"rts\"\nkey_port = \"COM4\""
        );
        let all = read(&text).unwrap();
        let place = Place::Network {
            host: "box:4001".into(),
            user: String::new(),
            password: String::new(),
        };
        let civ = Some(0x94);
        assert_eq!(all.address, Address::Radio { radio, place, civ });
        let port = Some("COM4".into());
        let line = Line::Rts;
        assert_eq!(all.keying, Keying::Wire { line, port });
        let there = |text: &str| read(text).unwrap().address;
        assert_eq!(
            there("control = \"flrig\""),
            Address::Flrig("localhost".into())
        );
        let second = "control = \"omnirig\"\naddress = \"2\"";
        assert_eq!(there(second), Address::OmniRig(2));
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
            let error = Config::read(text, None).unwrap_err();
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
            ("rotator = 1", "section"),
            ("[rotator]", "address is missing"),
            ("[rotator]\ntype = \"Rope\"", "\"PstRotator\""),
            (
                "[rotator]\ntype = \"Hamlib\"\naddress = \"COM3\"",
                "not a serial port",
            ),
            ("[rotator]\naddress = \"COM3\"\nspeed = \"fast\"", "9600"),
            (
                "[rotator]\naddress = \"COM3\"\nleft = \"a\"",
                "left has to be",
            ),
            ("[rotator]\naddress = \"COM3\"\nleft = 400", "right end"),
            (
                "[rotator]\naddress = \"COM3\"\nparking = \"south\"",
                "parking",
            ),
            (
                "[rotator]\naddress = \"COM3\"\nright = 90\nparking = \"180\"",
                "does not reach",
            ),
            (
                "[rotator]\naddress = \"COM3\"\nothers_may_turn = 1",
                "true or false",
            ),
            ("[rotator]\naddress = \"COM3\"\nbaud = 1", "\"baud\""),
            ("[transceiver]\nspead = 1", "spead"),
            ("[transceiver]\ncontrol = \"cable\"", "--transceivers"),
            ("[transceiver]\nkeying = \"vox\"", "rts"),
        ] {
            let error = Config::read(&format!("{password}{text}"), None).unwrap_err();
            assert!(error.contains(part), "{text}: {error}");
        }
        assert!(Config::read(password, None).is_ok());
    }
}
