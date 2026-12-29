// SPDX-License-Identifier: MPL-2.0

//! Which transceiver it is and how it is reached, as chosen on its page of the settings.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Div, px};
use perfect_sdr_rig::{self as rig, Address, Definition, Keying, Line, Place};

use super::*;
use crate::config;
use crate::dialogs::Item;
use crate::themes::keep;
use crate::words::prelude::*;

pub const CABLE: &str = "USB or serial cable";
pub const LAN: &str = "Network";
pub const FLRIG: &str = "flrig";
/// A radio that is made up, for trying everything.
pub const PRETEND: &str = "Made-up radio";
const OMNIRIG: [&str; 2] = ["OmniRig 1", "OmniRig 2"];

pub const MODEL: &str = "Transceiver model";
pub const NO_MODEL: &str = "Not chosen";
pub const PORT: &str = "Transceiver port";
pub const SPEED: &str = "Transceiver speed";
const BY_ITSELF: &str = "By itself";
pub const CIV: &str = "CI-V address";
pub const KEYING: &str = "Transceiver keying";
pub const KEY_PORT: &str = "Keying port";
pub const COMMAND: &str = "Command";
const RTS: &str = "RTS";
const DTR: &str = "DTR";
const BOTH_WIRES: &str = "RTS and DTR";
/// The radio hears that there is sound and keys itself.
pub const VOX: &str = "VOX";
pub const KEYINGS: &[&str] = match cfg!(any(target_os = "ios", target_os = "android")) {
    true => &[COMMAND, VOX],
    false => &[COMMAND, RTS, DTR, BOTH_WIRES, VOX],
};
/// While one of these is typed, nothing begins again with every letter.
pub const TYPED: &[&str] = &[ADDRESS, USER, PASSWORD, PORT, CIV, KEY_PORT];
pub const SPEEDS: &[&str] = &[
    BY_ITSELF, "1200", "2400", "4800", "9600", "19200", "38400", "57600", "115200",
];

/// How a transceiver can be reached from this device. Phones and tablets have no serial ports, and OmniRig is a program
/// for Windows.
pub fn ways() -> Vec<&'static str> {
    let mut all = Vec::new();
    if !cfg!(any(target_os = "ios", target_os = "android")) {
        all.push(CABLE);
    }
    all.extend([LAN, HAMLIB, ICOM, FLRIG]);
    all.extend([distant::STATION, PRETEND]);
    if cfg!(windows) {
        all.extend(OMNIRIG);
    }
    all
}

/// Where a person can put files for radios that the app does not know, see `crates/rig/src/radios/README.md`.
pub(super) fn folder() -> Option<PathBuf> {
    Some(config::folder()?.join("radios"))
}

/// Own files that were read last, from which folder and when.
type Read = (Option<PathBuf>, Instant, Vec<Arc<Definition>>);

thread_local! {
    static READ: RefCell<Option<Read>> = const { RefCell::new(None) };
}

/// A file has changed, so they are read again.
pub(super) fn forget_models() {
    READ.set(None);
}

/// The radios of the files in the own folder, and then of those from the website.
fn own_models() -> Vec<Arc<Definition>> {
    READ.with_borrow_mut(|read| {
        let folder = folder();
        let fresh = |r: &Read| r.0 == folder && r.1.elapsed() < Duration::from_secs(3);
        if !read.as_ref().is_some_and(fresh) {
            let there = folder.as_ref().filter(|f| f.is_dir());
            let (mut found, _) = there.map(|f| rig::definitions_in(f)).unwrap_or_default();
            found.extend(super::tools::web::models());
            *read = Some((folder, Instant::now(), found));
        }
        read.as_ref().map(|r| r.2.clone()).unwrap_or_default()
    })
}

/// The own ones first, so that a corrected file wins over the one of the app.
fn all_models() -> impl Iterator<Item = Arc<Definition>> {
    own_models()
        .into_iter()
        .chain(rig::definitions().iter().cloned())
}

pub fn models() -> Vec<&'static str> {
    let mut all: Vec<&'static str> = all_models().map(|d| keep(&d.title())).collect();
    all.sort_by_key(|name| name.to_lowercase());
    all.dedup();
    all.insert(0, NO_MODEL);
    all
}

/// Maker and whole name of each, sorted. Those without a maker come last.
pub fn models_by_maker() -> Vec<(&'static str, &'static str)> {
    let all = all_models().map(|d| (keep(&d.maker), keep(&d.title())));
    let mut all: Vec<(&'static str, &'static str)> = all.collect();
    all.sort_by_key(|(maker, title)| {
        (maker.is_empty(), maker.to_lowercase(), title.to_lowercase())
    });
    all.dedup();
    all
}

/// How this model has to be set.
pub fn note_about(title: &str) -> Option<&'static super::notes::Note> {
    let radio = model(title)?;
    super::notes::note(&radio.id, &radio.maker)
}

/// The one with this maker and name.
pub(super) fn model(title: &str) -> Option<Arc<Definition>> {
    all_models().find(|d| d.title() == title)
}

/// Whether what is chosen for this way has a login of its own.
fn has_login(way: &str, model: Option<&Definition>) -> bool {
    way == ICOM || way == LAN && model.is_some_and(|m| m.login)
}

/// What there is to set, which depends on the way.
pub fn items(way: &str) -> Vec<(&'static str, Item)> {
    use Item::*;
    let mut all = vec![
        (
            "Active radio",
            State(Station::transceiver_name, |_| {
                Some(("Saved radios", Station::open_connections))
            }),
        ),
        (SWITCH, Check),
        (WAY, Options),
    ];
    if way == distant::STATION {
        // The rest is set up at the station.
        all.extend([(beside::SPECTRUM, Check), (beside::UPLINK, Options)]);
        return all;
    }
    let own = [CABLE, LAN].contains(&way);
    if own || way == PRETEND {
        all.push((MODEL, Options));
    }
    if way == CABLE {
        all.extend([
            (
                PORT,
                Ports(if cfg!(windows) {
                    "COM3"
                } else {
                    "/dev/ttyUSB0"
                }),
            ),
            (SPEED, Options),
        ]);
    }
    if [LAN, HAMLIB, ICOM, FLRIG].contains(&way) {
        let example = match way {
            LAN => "192.168.1.20:4001",
            ICOM => "192.168.1.20",
            FLRIG => "localhost:12345",
            _ => "localhost:4532",
        };
        all.push((ADDRESS, Text(example)));
    }
    if [ICOM, LAN].contains(&way) {
        all.extend([(USER, Text("")), (PASSWORD, Text(""))]);
    }
    if own {
        all.push((CIV, Text(BY_ITSELF)));
    }
    all.extend([
        (FOLLOW, Options),
        (beside::SPECTRUM, Check),
        (beside::SUB_SPECTRUM, Check),
        (beside::UPLINK, Options),
    ]);
    all.extend(crate::sound_card::items());
    all.extend([
        ("Transmitting", Heading),
        (send::ALLOWED, Check),
        (KEYING, Options),
        (KEY_PORT, Text("The same port")),
        (send::SOUND, Devices),
        (send::LEVEL, Slide(Slider::Radio)),
        (send::DATA_KEY, Options),
    ]);
    all.push(("Options", Heading));
    all.extend(garage::options(way));
    if own {
        all.extend([
            ("Own radio files", Heading),
            (
                "Problems",
                State(
                    |_| problems(),
                    |_| Some(("Open folder", Station::open_radio_folder)),
                ),
            ),
        ]);
    }
    all
}

/// What is wrong with the own files.
fn problems() -> String {
    let Some(folder) = folder().filter(|f| f.is_dir()) else {
        return "No files yet".into();
    };
    let (found, errors) = rig::definitions_in(&folder);
    match errors.is_empty() {
        true => format!("{} files, no problems", found.len()),
        false => errors.join("; "),
    }
}

/// A way to reach a radio in one line, for somebody who chooses between them.
pub fn in_short(way: &str) -> &'static str {
    match way {
        CABLE => "The USB cable of the radio, or a CI-V or CAT cable",
        LAN => "A radio with a network port, or a serial server",
        ICOM => "IC-705, IC-7610, IC-9700 and IC-905 over the network",
        HAMLIB => "Through rigctld, for several hundred radios",
        FLRIG => "Through the program flrig",
        PRETEND => "An IC-7300 inside the app, to try everything",
        _ => "The radio of a station that runs this app somewhere else",
    }
}

/// What is said below the settings.
pub fn note(way: &str) -> &'static str {
    match way {
        CABLE => {
            "Choose your radio and the port of its cable. The speed is found by itself. The driver of the cable has to be installed, \
             and on Linux your user has to be allowed to use serial ports (group dialout or uucp). The app transmits only while Allow \
             transmitting is on, and that is off after every start."
        }
        LAN => {
            "For radios with a network port of their own, such as the Elecraft K4 and Kenwood TS-890, and for every other radio whose serial port \
             is offered on the network by ser2net, a Raspberry Pi or a serial server. This also works from a phone or a tablet."
        }
        ICOM => {
            "For Icom radios with a network port, such as IC-705, IC-7610, IC-9700 and IC-905. Switch on network control in \
             the menu of the radio and set up a user there."
        }
        PRETEND => {
            "For trying everything without a radio: the app makes one up with the buttons, sliders and modes of the model you choose. \
             Nothing is sent."
        }
        distant::STATION => {
            "The transceiver at the remote station that you use: its buttons, meters, second frequency and commands. It appears by itself \
             as soon as the station is connected under Settings, Remote access. Which one it is and its cable are set up at the station."
        }
        FLRIG => {
            "flrig is a free program that controls many radios. Start it first; it answers on port 12345."
        }
        way if OMNIRIG.contains(&way) => {
            "OmniRig is a free program for Windows that shares one radio between several programs. Set up the radio in its window first."
        }
        _ => {
            "For several hundred radios, and to share one radio between programs. Install Hamlib and start its program rigctld \
             with the number of your radio first, for example: rigctld -m 3073 -r /dev/ttyUSB0 for an IC-7300."
        }
    }
}

impl Station {
    fn open_radio_folder(&mut self) {
        let Some(folder) = folder() else { return };
        match std::fs::create_dir_all(&folder) {
            Ok(()) => self.transceiver.open_folder = Some(folder),
            Err(e) => self.say(format!("{}: {e}", folder.display())),
        }
    }

    /// Where the transceiver is, or what is missing in the settings.
    pub(super) fn transceiver_address(&self) -> Result<Address, String> {
        address_of(Fields {
            way: self.option(WAY),
            model: self.option(MODEL),
            port: self.text(PORT),
            speed: self.option(SPEED),
            address: self.text(ADDRESS),
            user: self.text(USER),
            password: self.text(PASSWORD),
            civ: self.text(CIV),
        })
    }

    pub(super) fn transceiver_keying(&self) -> Keying {
        let line = match self.option(KEYING) {
            RTS => Line::Rts,
            DTR => Line::Dtr,
            BOTH_WIRES => Line::Both,
            _ => return Keying::Command,
        };
        let port = Some(self.text(KEY_PORT).trim().to_string()).filter(|p| !p.is_empty());
        Keying::Wire { line, port }
    }

    /// The serial ports there are, below the field with the chosen one.
    pub fn port_list(
        &self,
        name: &'static str,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let field = name;
        let chosen = self.text(field).trim().to_string();
        let ports = ports().into_iter().enumerate();
        let ports = ports.map(|(i, (name, what))| {
            let label = match what.is_empty() {
                true => name.clone(),
                false => format!("{name}, {what}"),
            };
            button(("port", i), "", name == chosen)
                .w_full()
                .justify_start()
                .child(div().min_w_0().truncate().child(label))
                .on_click(Self::act(cx, move |s| {
                    s.texts.insert(field, name.clone());
                    s.unsaved = true;
                }))
        });
        let ports: Vec<_> = ports.collect();
        column()
            .w(px(if phone() { 390.0 } else { 380.0 }))
            .py(px(4.0))
            .gap(px(3.0))
            .children(ports)
            .child(self.field(field, empty, cx))
    }
}

/// What was chosen and typed for a radio.
pub(super) struct Fields<'a> {
    pub way: &'static str,
    pub model: &'static str,
    pub port: &'a str,
    pub speed: &'static str,
    pub address: &'a str,
    pub user: &'a str,
    pub password: &'a str,
    pub civ: &'a str,
}

/// Where that radio is, or what is missing.
pub(super) fn address_of(fields: Fields) -> Result<Address, String> {
    let address = fields.address.trim().to_string();
    let user = fields.user.trim().to_string();
    let password = fields.password.to_string();
    let or_here = |address: String| match address.is_empty() {
        true => "localhost".into(),
        false => address,
    };
    Ok(match fields.way {
        ICOM => Address::Icom {
            host: address,
            user,
            password,
        },
        FLRIG => Address::Flrig(or_here(address)),
        PRETEND => Address::Pretend(model(fields.model).ok_or("Choose the model in the settings")?),
        way @ (CABLE | LAN) => {
            let radio = model(fields.model).ok_or("Choose the model in the settings")?;
            let login = has_login(way, Some(&radio));
            let place = match way {
                CABLE => Place::Serial {
                    port: Some(fields.port.trim().to_string())
                        .filter(|p| !p.is_empty())
                        .ok_or("Choose the port in the settings")?,
                    baud: fields.speed.parse().ok(),
                },
                _ => Place::Network {
                    host: Some(address)
                        .filter(|a| !a.is_empty())
                        .ok_or("Type the address of the radio in the settings")?,
                    user: if login { user } else { String::new() },
                    password: if login { password } else { String::new() },
                },
            };
            Address::Radio {
                radio,
                place,
                civ: civ(fields.civ)?,
            }
        }
        way => match OMNIRIG.iter().position(|o| *o == way) {
            Some(i) => Address::OmniRig(i as u8 + 1),
            None => Address::Rigctld(or_here(address)),
        },
    })
}

/// Name and description of each.
pub(super) type Ports = Vec<(String, String)>;

#[cfg(test)]
thread_local! {
    /// The ports a test makes up.
    pub static MADE_UP: RefCell<Ports> = const { RefCell::new(Vec::new()) };
}

/// Looks for the ports again only every two seconds, because the system takes a moment for it.
pub fn ports() -> Ports {
    // The tests are to be the same on every computer.
    #[cfg(test)]
    return MADE_UP.with_borrow(Clone::clone);
    #[cfg(not(test))]
    look_for_ports()
}

#[cfg(not(test))]
fn look_for_ports() -> Ports {
    thread_local! {
        static LAST: RefCell<Option<(Instant, Ports)>> = const { RefCell::new(None) };
    }
    LAST.with_borrow_mut(|last| {
        if !last
            .as_ref()
            .is_some_and(|l| l.0.elapsed() < Duration::from_secs(2))
        {
            *last = Some((Instant::now(), rig::serial_ports()));
        }
        last.as_ref().map(|l| l.1.clone()).unwrap_or_default()
    })
}

/// `94`, `94h` or `0x94`. Nothing is the usual address of the radio.
fn civ(text: &str) -> Result<Option<u8>, String> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return Ok(None);
    }
    let digits = text.trim_start_matches("0x").trim_end_matches('h');
    let address = u8::from_str_radix(digits, 16).ok();
    address
        .filter(|a| (1..0xe0).contains(a))
        .map(Some)
        .ok_or("The CI-V address must be 01 to DF, as the menu of the radio shows it".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses_on_the_bus() {
        assert_eq!(civ(""), Ok(None));
        for text in ["94", "94h", "0x94", " 94H "] {
            assert_eq!(civ(text), Ok(Some(0x94)), "{text}");
        }
        for text in ["E0", "0", "xyz", "194"] {
            assert!(civ(text).is_err(), "{text}");
        }
    }

    #[test]
    fn every_model_is_found_by_its_name() {
        let all = models();
        assert!(all.len() > 120);
        for name in &all[1..] {
            assert!(model(name).is_some(), "{name}");
        }
    }

    #[test]
    fn every_way_has_its_words() {
        for way in ways() {
            assert!(!note(way).is_empty());
            let least = if way == distant::STATION { 3 } else { 6 };
            assert!(items(way).len() > least, "{way}");
        }
    }
}
