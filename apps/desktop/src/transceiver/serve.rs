// SPDX-License-Identifier: MPL-2.0

//! Other programs use the radio through this one: the switches, what the radio is for them, and what they want from it.
//!
//! The switches and settings say what should be; [`Station::follow_programs`] makes it so. How each program speaks is
//! in `crates/serve`, the page in `tablet/rig/programs.rs`.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use perfect_sdr_rig::{Connection, Control, Kind, Portrait, RadioMode, Said, Status};
use perfect_sdr_serve::{
    About, HRD_PORT, Hub, KENWOOD_PORT, Model, Order, PLAIN_PORT, Port, RIGCTLD_PORT, Radio,
    SERIAL_PORT, Server, Setup, Way, Wish,
};
use serde_json::{Value, json};

use super::{SWITCH, for_radio, for_receiver};
use crate::choice::At;
use crate::config;
use crate::station::*;

pub const RIGCTLD: &str = "Serve as rigctld";
pub const HRD: &str = "Serve as Ham Radio Deluxe";
pub const KENWOOD: &str = "Serve as Kenwood";
pub const KENWOOD_MADE_UP: &str = "Serve as Kenwood on a made-up port";
pub const KENWOOD_SERIAL: &str = "Serve as Kenwood on a serial port";
pub const SCRIPTS: &str = "Serve scripts";
pub const SHARED: &str = "Share a serial port";
/// Whether other computers may connect. Only a person can switch this on.
pub const OPEN: &str = "Programs in the network";

pub const TARGET: &str = "What programs control";
const TRANSCEIVER: &str = "Transceiver";
const RECEIVER: &str = "Receiver";
pub const TARGETS: &[&str] = &[TRANSCEIVER, RECEIVER];
pub const MODEL: &str = "Kenwood for programs";
const TS_480: &str = "TS-480";
pub const MODELS: &[&str] = &["TS-2000", TS_480];
pub const SPEED: &str = "Speed for programs";
pub const SHARED_SPEED: &str = "Speed of the shared port";
pub const SPEEDS: &[&str] = &[
    "1200", "2400", "4800", "9600", "19200", "38400", "57600", "115200",
];
pub const FORMAT: &str = "Format of the shared port";
pub const FORMATS: &[&str] = &["8N1", "8N2", "7N1", "7N2", "7E1", "7O1", "8E1", "8O1"];
pub const PROTOCOL: &str = "Protocol of the shared port";
const RFC: &str = "RFC 2217";
pub const PROTOCOLS: &[&str] = &[RFC, "Only the bytes"];
pub const DTR: &str = "Shared port: DTR on";
pub const RTS: &str = "Shared port: RTS on";
pub const TRACE: &str = "Show the bytes";

pub const KENWOOD_PLACE: &str = "Serial port for programs";
pub const SHARED_PLACE: &str = "Shared serial port";

pub const SWITCHES: [&str; 11] = [
    RIGCTLD,
    HRD,
    KENWOOD,
    KENWOOD_MADE_UP,
    KENWOOD_SERIAL,
    SCRIPTS,
    SHARED,
    OPEN,
    DTR,
    RTS,
    TRACE,
];
pub const OPTIONS: [(&str, &str); 6] = [
    (TARGET, TRANSCEIVER),
    (MODEL, "TS-2000"),
    (SPEED, "9600"),
    (SHARED_SPEED, "9600"),
    (FORMAT, "8N1"),
    (PROTOCOL, RFC),
];
pub const TEXTS: [&str; 7] = [
    "Port of rigctld",
    "Port of Ham Radio Deluxe",
    "Port of the Kenwood",
    "Port for scripts",
    "Port of the shared port",
    KENWOOD_PLACE,
    SHARED_PLACE,
];

/// One way in, as the page shows it.
pub struct Card {
    pub switch: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    /// The field for its place in the network and the usual one.
    pub port: Option<(&'static str, u16)>,
    /// What there is to set besides.
    pub options: &'static [&'static str],
    /// The field for a serial port.
    pub serial: Option<&'static str>,
}

pub const CARDS: &[Card] = &[
    Card {
        switch: RIGCTLD,
        title: "Hamlib (rigctld)",
        about: "For WSJT-X, JTDX, fldigi, CQRLog, Log4OM, GPredict and most others. In WSJT-X choose the rig Hamlib NET rigctl and \
                type the address below as Network Server.",
        port: Some((TEXTS[0], RIGCTLD_PORT)),
        options: &[],
        serial: None,
    },
    Card {
        switch: HRD,
        title: "Ham Radio Deluxe",
        about: "For programs that can use Ham Radio Deluxe. In WSJT-X, JTDX and MSHV choose the rig Ham Radio Deluxe. Do not run \
                its Rig Control at the same time.",
        port: Some((TEXTS[1], HRD_PORT)),
        options: &[],
        serial: None,
    },
    Card {
        switch: KENWOOD,
        title: "Kenwood in the network",
        about: "For programs that speak to a Kenwood over TCP, such as a logger on another computer.",
        port: Some((TEXTS[2], KENWOOD_PORT)),
        options: &[MODEL],
        serial: None,
    },
    Card {
        switch: KENWOOD_MADE_UP,
        title: "Kenwood on a made-up serial port",
        about: "For programs on this computer that only know serial ports. Choose the Kenwood there and type the name below as its \
                port. Any speed is right.",
        port: None,
        options: &[MODEL],
        serial: None,
    },
    Card {
        switch: KENWOOD_SERIAL,
        title: "Kenwood on a serial port",
        about: "For a cable to another computer or an amplifier, or one end of a pair of virtual ports, such as com0com makes on \
                Windows. The program gets the other end.",
        port: None,
        options: &[MODEL, SPEED],
        serial: Some(KENWOOD_PLACE),
    },
    Card {
        switch: SCRIPTS,
        title: "Scripts",
        about: "For your own programs: one line of JSON for each question, such as these.",
        port: Some((TEXTS[3], PLAIN_PORT)),
        options: &[],
        serial: None,
    },
    Card {
        switch: SHARED,
        title: "Serial port in the network",
        about: "Offers what is connected to a serial port of this computer to other programs, such as a WinKeyer or a rotator. This is \
                not the radio, and what goes through is not checked.",
        port: Some((TEXTS[4], SERIAL_PORT)),
        options: &[SHARED_SPEED, FORMAT, PROTOCOL],
        serial: Some(SHARED_PLACE),
    },
];

pub const HELP: &[(&str, &str)] = &[
    (
        TARGET,
        "Transceiver is the radio you have connected here. Without one, programs get the selected receiver of the app. Receiver \
         always gives them that one, which cannot transmit.",
    ),
    (
        OPEN,
        "Off, only programs on this computer can connect. On, other devices in your network can too, without a password. Switch it on \
         only in a network you trust. No program can do it.",
    ),
    (
        RIGCTLD,
        "Speaks like rigctld, the program with which Hamlib shares a radio. Several programs can use the radio at the same time. They \
         transmit only while Allow transmitting is on, and one at a time.",
    ),
    (
        HRD,
        "Speaks like the Rig Control of Ham Radio Deluxe from version 4 to 6, so that programs made for it work without it.",
    ),
    (
        KENWOOD,
        "Speaks like a Kenwood TS-2000 or TS-480, over the network. Loggers know these two best, whatever radio you have.",
    ),
    (
        KENWOOD_MADE_UP,
        "Makes a serial port that has no plug. A program opens it by its name and finds a Kenwood there. The name stays the same \
         after a restart.",
    ),
    (
        KENWOOD_SERIAL,
        "Speaks like a Kenwood on a serial port of this computer. The program and this app each need their own end of a cable or of a \
         virtual pair.",
    ),
    (
        SCRIPTS,
        "A plain way in for your own programs. do can be state, about, set, key, morse, stop, command, subscribe or unsubscribe. set \
         takes frequency_hz, second_frequency_hz, mode, split, or control with value; about lists the controls.",
    ),
    (
        SHARED,
        "Puts a serial port of this computer into the network, for a keyer or a rotator that a program elsewhere uses. Not the port of the \
         radio: a port can be open only once.",
    ),
    (
        MODEL,
        "As which radio it answers. TS-2000 is known by nearly every program. Take TS-480 if yours has only that one.",
    ),
    (
        SPEED,
        "Has to be the same in the other program. On a pair of virtual ports it does not matter.",
    ),
    (
        SHARED_SPEED,
        "How fast the device on the port talks. A WinKeyer takes 1200. A program that speaks RFC 2217 can change it.",
    ),
    (
        FORMAT,
        "Data bits, parity and stop bits. 8N1 fits most devices, a WinKeyer needs 8N2.",
    ),
    (
        PROTOCOL,
        "With RFC 2217 the other program can also set the speed and the wires, as if the port were its own. If it does not know that, \
         take Only the bytes.",
    ),
    (
        DTR,
        "Switches this wire on while nobody else says otherwise. Some keyers take their power from it.",
    ),
    (
        RTS,
        "Switches this wire on while nobody else says otherwise. Some interfaces key a radio with it, so leave it off if you do \
         not know.",
    ),
    (
        TRACE,
        "Shows the last bytes that went through the shared port, in both directions.",
    ),
    (
        KENWOOD_PLACE,
        "The end of the cable or of the virtual pair that belongs to this app, such as COM10 or /dev/ttyUSB1.",
    ),
    (
        SHARED_PLACE,
        "The port with the device to share, such as COM4 or /dev/ttyUSB1.",
    ),
    (
        TEXTS[0],
        "The usual one is 4532. Take another one if a rigctld of its own runs on this computer.",
    ),
    (
        TEXTS[1],
        "Programs expect 7809. Change it only if you can change it there too.",
    ),
    (
        TEXTS[2],
        "Any number from 1024 to 65535 that no other program uses.",
    ),
    (
        TEXTS[3],
        "Any number from 1024 to 65535 that no other program uses.",
    ),
    (
        TEXTS[4],
        "Any number from 1024 to 65535 that no other program uses.",
    ),
    (
        "Programs with MCP",
        "Claude and other assistants use the whole app, not only the radio. This is set up in the settings, at Control.",
    ),
];

/// Questions of a script, to try them.
pub const EXAMPLES: [&str; 3] = [
    r#"{"do": "state"}"#,
    r#"{"do": "set", "frequency_hz": 14074000, "mode": "USB"}"#,
    r#"{"do": "subscribe"}"#,
];

/// Ticks until a way that failed is tried again.
const AGAIN: u64 = 160;

struct Served {
    switch: &'static str,
    setup: Setup,
    server: Said<Server>,
    tried: u64,
}

#[derive(Default)]
pub struct Programs {
    hub: Arc<Hub>,
    served: Vec<Served>,
    /// Commands of the radio that are on their way, each with the one who asked.
    raw: Vec<(Order, Receiver<Said<String>>)>,
    /// Whether what is being sent now is the key of a program.
    keyed: bool,
}

/// What a card says about its way.
pub struct Shown {
    pub words: String,
    /// The address or the name of the port a program needs.
    pub address: Option<String>,
    pub about: About,
}

/// The ways this device has.
pub fn cards() -> impl Iterator<Item = &'static Card> {
    let serial = !crate::MOBILE && !super::phone();
    CARDS.iter().filter(move |c| match c.switch {
        KENWOOD_MADE_UP => serial && cfg!(unix),
        KENWOOD_SERIAL | SHARED => serial,
        _ => true,
    })
}

/// "7E1" and the like.
fn format(text: &str) -> (u8, char, u8) {
    let sign = |place| text.chars().nth(place);
    let digit = |place| sign(place).and_then(|c| c.to_digit(10)).map(|d| d as u8);
    (
        digit(0).unwrap_or(8),
        sign(1).unwrap_or('N'),
        digit(2).unwrap_or(1),
    )
}

impl Station {
    fn programs_model(&self) -> Model {
        match self.option(MODEL) {
            TS_480 => Model::Ts480,
            _ => Model::Ts2000,
        }
    }

    fn port_named(&self, name: &str, speed: &str) -> Result<Port, String> {
        let place = self.text(name).trim();
        if place.is_empty() {
            return Err("Choose the serial port".into());
        }
        Ok(Port::new(place, self.option(speed).parse().unwrap_or(9600)))
    }

    fn programs_setup(&self, card: &Card) -> Result<Setup, String> {
        let model = self.programs_model();
        let way = match card.switch {
            RIGCTLD => Way::Rigctld,
            HRD => Way::Hrd,
            KENWOOD => Way::Kenwood(model),
            KENWOOD_MADE_UP => {
                // Otherwise it would have another name each time.
                let folder = config::folder().filter(|f| std::fs::create_dir_all(f).is_ok());
                Way::KenwoodMadeUp(model, folder.map(|f| f.join("serial-port")))
            }
            KENWOOD_SERIAL => Way::KenwoodSerial(model, self.port_named(KENWOOD_PLACE, SPEED)?),
            SCRIPTS => Way::Plain,
            _ => {
                let mut port = self.port_named(SHARED_PLACE, SHARED_SPEED)?;
                (port.data, port.parity, port.stop) = format(self.option(FORMAT));
                (port.dtr, port.rts) = (self.is_on(DTR), self.is_on(RTS));
                Way::Serial {
                    port,
                    telnet: self.option(PROTOCOL) == RFC,
                }
            }
        };
        let port = match card.port {
            None => 0,
            Some((field, usual)) => match self.text(field).trim() {
                // The tests run beside each other, and perhaps beside the real app.
                "" if cfg!(test) => 0,
                "" => usual,
                text => {
                    let number = text.parse().ok().filter(|p| *p >= 1024);
                    number.ok_or("The port must be a number from 1024 to 65535")?
                }
            },
        };
        Ok(Setup {
            way,
            port,
            open: self.is_on(OPEN) && !cfg!(test),
        })
    }

    /// Tells the programs how the radio is and does what they want. Runs all the time.
    pub fn follow_programs(&mut self) {
        let wanted = cards().any(|c| self.is_on(c.switch));
        if !wanted && self.programs.served.is_empty() {
            return;
        }
        if self.transceiver.now.is_none() {
            self.programs.keyed = false;
        }
        let hub = self.programs.hub.clone();
        hub.publish(self.radio_for_programs());
        for order in hub.take() {
            if !order.is_fresh() {
                hub.answer(&order, Err("Too late".into()));
                continue;
            }
            if let Some(why) = self.refuses_programs() {
                hub.answer(&order, Err(why.into()));
                continue;
            }
            if let Wish::Raw(command) = &order.wish {
                match &self.transceiver.rig {
                    Some((_, rig)) if self.programs_use_transceiver() => {
                        let answer = rig.raw(command);
                        self.programs.raw.push((order, answer));
                    }
                    _ => hub.answer(&order, Err("The transceiver is not connected".into())),
                }
                continue;
            }
            let done = match self.programs_use_transceiver() {
                true => self.do_with_transceiver(&order.wish),
                false => self.do_with_receiver(&order.wish),
            };
            hub.answer(&order, done.map(|()| String::new()));
        }
        self.programs.raw.retain(|(order, answer)| {
            let said = match answer.try_recv() {
                Ok(said) => said,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => Err("The connection is gone".into()),
            };
            hub.answer(order, said);
            false
        });
        if self.ticks.is_multiple_of(10) {
            self.open_and_close_ways();
        }
    }

    fn open_and_close_ways(&mut self) {
        for card in CARDS {
            let place = self
                .programs
                .served
                .iter()
                .position(|s| s.switch == card.switch);
            let there = cards().any(|c| c.switch == card.switch);
            if !there || !self.is_on(card.switch) {
                if let Some(place) = place {
                    self.programs.served.remove(place);
                }
                continue;
            }
            // Not with half an address.
            let field = |f: &str| card.port.is_some_and(|p| p.0 == f) || card.serial == Some(f);
            if self.editing.is_some_and(field) {
                continue;
            }
            let setup = self.programs_setup(card);
            if let (Some(place), Ok(setup)) = (place, &setup) {
                let served = &self.programs.served[place];
                let fails = match &served.server {
                    Ok(server) => server.about().problem.is_some(),
                    Err(_) => true,
                };
                let waits = self.ticks < served.tried + AGAIN;
                if served.setup == *setup && (!fails || waits) {
                    continue;
                }
            }
            if let Some(place) = place {
                // The port has to be free before it is taken again.
                self.programs.served.remove(place);
            }
            let Ok(setup) = setup else { continue };
            let server = Server::start(&setup, self.programs.hub.clone());
            self.programs.served.push(Served {
                switch: card.switch,
                setup,
                server,
                tried: self.ticks,
            });
        }
    }

    /// Whether programs get the transceiver. Without one they get the receiver.
    fn programs_use_transceiver(&self) -> bool {
        self.option(TARGET) == TRANSCEIVER && self.is_on(SWITCH)
    }

    fn radio_for_programs(&mut self) -> Radio {
        let allowed = self.is_on(super::send::ALLOWED);
        if self.programs_use_transceiver() {
            return Radio {
                status: self.transceiver.status.clone(),
                allowed,
            };
        }
        let status = self.at(At::On(Screen::Receive), |s| s.receiver_as_radio());
        Radio {
            status: status.unwrap_or_default(),
            allowed: false,
        }
    }

    /// The selected receiver, in the words of a radio.
    fn receiver_as_radio(&self) -> Option<Status> {
        let rx = self.receiver()?;
        let level = |name: &str, label: &str, high: f64, unit: &str| Control {
            name: name.into(),
            label: label.into(),
            kind: Kind::Level {
                low: 0.0,
                high,
                step: 1.0,
                unit: unit.into(),
            },
            settable: true,
        };
        let name = |mode: Mode| match mode {
            Mode::Lsb => "LSB",
            Mode::Usb => "USB",
            Mode::Cw => "CW",
            Mode::Am => "AM",
            Mode::Nfm => "FM",
            Mode::Wfm => "WFM",
        };
        let portrait = Portrait {
            name: Some("Perfect SDR receiver".into()),
            controls: vec![
                level("af", "Volume", 100.0, "%"),
                level("squelch", "Squelch", 100.0, "%"),
                level("width", "Filter width", rx.mode.widest() * 1e3, "Hz"),
            ],
            modes: Mode::ALL.map(|m| name(m).to_string()).to_vec(),
            ..Portrait::default()
        };
        let values = [
            ("af", f64::from(rx.volume)),
            ("squelch", f64::from(rx.squelch)),
            ("width", rx.width * 1e3),
        ];
        Some(Status {
            connection: Connection::Connected,
            name: portrait.name.clone(),
            frequency: Some(rx.frequency),
            mode: Some(RadioMode {
                name: name(rx.mode).into(),
                like: Some(for_radio(rx.mode)),
            }),
            settled: true,
            values: values.map(|(k, v)| (k.to_string(), v)).into(),
            portrait: Arc::new(portrait),
            ..Status::default()
        })
    }

    fn do_with_receiver(&mut self, wish: &Wish) -> Result<(), String> {
        self.at(At::On(Screen::Receive), |s| {
            s.receiver().ok_or("There is no receiver")?;
            match wish {
                Wish::Frequency(hz) => {
                    s.tune(*hz);
                    let there = s.receiver().map(|r| r.frequency);
                    if there.is_none_or(|t| (t - hz).abs() > 1.0) {
                        return Err("The receiver cannot be tuned there".into());
                    }
                }
                Wish::Mode(name) => {
                    let mode = perfect_sdr_rig::like(name).and_then(for_receiver);
                    s.set_mode(mode.ok_or("The receiver does not have this mode")?);
                }
                Wish::Set(name, value) => {
                    let Some(rx) = s.receiver_mut() else {
                        return Ok(());
                    };
                    match name.as_str() {
                        "af" => rx.volume = *value as f32,
                        "squelch" => rx.squelch = *value as f32,
                        "width" => rx.width = (value / 1e3).clamp(0.2, rx.mode.widest()),
                        _ => return Err("The receiver does not have this".into()),
                    }
                    s.sync();
                }
                // It never transmits, so there is nothing to end.
                Wish::Key { on: false, .. } | Wish::StopMorse => {}
                _ => return Err("A receiver cannot transmit".into()),
            }
            Ok(())
        })
    }

    fn do_with_transceiver(&mut self, wish: &Wish) -> Result<(), String> {
        match wish {
            Wish::Key { on: true, sound } => {
                self.key_for_program(*sound)?;
                self.programs.keyed = true;
                return Ok(());
            }
            Wish::Key { on: false, .. } => {
                // What the person sends from here is not theirs to end.
                if self.programs.keyed {
                    self.stop_over();
                }
                self.programs.keyed = false;
                return Ok(());
            }
            Wish::Morse(text) => return self.send_morse_over(text),
            Wish::StopMorse if self.transceiver.now.is_some() => return Ok(()),
            _ => {}
        }
        let rig = self.transceiver.rig.as_ref();
        let (_, rig) = rig.ok_or("The transceiver is not connected")?;
        match wish {
            Wish::Frequency(hz) => rig.set_frequency(*hz),
            Wish::Mode(name) => rig.set_mode_named(name),
            Wish::Set(name, value) => rig.set(name, *value)?,
            Wish::StopMorse => rig.stop_sending(),
            _ => {}
        }
        Ok(())
    }

    /// Ends all ways, so that no program holds the key when the app is closed.
    pub fn close_programs(&mut self) {
        self.programs.served.clear();
    }

    /// How it is with one of the ways.
    pub fn served_way(&self, card: &Card) -> Shown {
        let off = |words: &str| Shown {
            words: words.into(),
            address: None,
            about: About::default(),
        };
        if !self.is_on(card.switch) {
            return off("Off");
        }
        if let Err(missing) = self.programs_setup(card) {
            return off(&missing);
        }
        let mut served = self.programs.served.iter();
        let Some(served) = served.find(|s| s.switch == card.switch) else {
            return off("Starting");
        };
        let about = match &served.server {
            Err(problem) => return off(problem),
            Ok(server) => server.about(),
        };
        let words = match (&about.problem, about.clients.len()) {
            (Some(problem), _) => problem.clone(),
            (None, _) if card.port.is_none() => "Ready".into(),
            (None, 0) => "Ready, no program is connected".into(),
            (None, 1) => "1 program is connected".into(),
            (None, count) => format!("{count} programs are connected"),
        };
        let place = match card.port {
            Some(_) => Some(format!("localhost:{}", about.port)),
            None => about.path.clone(),
        };
        Shown {
            words,
            address: place.filter(|_| about.problem.is_none()),
            about,
        }
    }

    /// The last bytes that went through the shared port, as lines, the newest last.
    pub fn shared_bytes(&self, most: usize) -> Vec<String> {
        let served = self.programs.served.iter().find(|s| s.switch == SHARED);
        let Some(Ok(server)) = served.map(|s| &s.server) else {
            return Vec::new();
        };
        let trace = server.trace();
        let skip = trace.len().saturating_sub(most);
        let lines = trace.into_iter().skip(skip).map(|passed| {
            let ago = Instant::now().duration_since(passed.when).as_secs_f64();
            let hex: Vec<String> = passed.bytes.iter().map(|b| format!("{b:02X}")).collect();
            let text: String = passed
                .bytes
                .iter()
                .map(|b| {
                    if (32..127).contains(b) {
                        *b as char
                    } else {
                        '.'
                    }
                })
                .collect();
            // To the device or from it.
            let way = if passed.into { "\u{2192}" } else { "\u{2190}" };
            format!("-{ago:.1} s {way} {}  {text}", hex.join(" "))
        });
        lines.collect()
    }

    /// The tool `programs`.
    pub fn programs_command(
        &mut self,
        action: Option<&str>,
        way: Option<&str>,
    ) -> Result<Value, String> {
        match action {
            None | Some("state") => {}
            Some(action @ ("start" | "stop")) => {
                let way = way.ok_or("way is missing")?;
                let all: Vec<&str> = cards().map(|c| c.switch).collect();
                let same = |c: &&Card| {
                    c.switch.eq_ignore_ascii_case(way) || c.title.eq_ignore_ascii_case(way)
                };
                let card = cards().find(same);
                let card = card.ok_or(format!("way can be {}", all.join(", ")))?;
                if self.is_on(card.switch) != (action == "start") {
                    self.toggle(card.switch);
                }
                self.open_and_close_ways();
            }
            Some(_) => return Err("action must be state, start or stop".into()),
        }
        let ways: Vec<Value> = cards()
            .map(|card| {
                let served = self.served_way(card);
                let requests = served.about.requests.iter();
                let requests: Vec<Value> = requests
                    .map(|r| json!({"from": r.who, "text": r.text, "count": r.count}))
                    .collect();
                let clients: Vec<&str> = served
                    .about
                    .clients
                    .iter()
                    .map(|c| c.who.as_str())
                    .collect();
                json!({
                    "way": card.switch,
                    "on": self.is_on(card.switch),
                    "status": served.words,
                    "address": served.address,
                    "connected": clients,
                    "last_requests": requests,
                })
            })
            .collect();
        Ok(json!({
            "controls": match self.programs_use_transceiver() {
                true => TRANSCEIVER,
                false => RECEIVER,
            },
            "other_computers": self.is_on(OPEN),
            "may_transmit": self.is_on(super::send::ALLOWED),
            "ways": ways,
            "bytes_of_the_shared_port": self.shared_bytes(100),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_read() {
        for text in FORMATS {
            let (data, parity, stop) = format(text);
            assert_eq!(std::format!("{data}{parity}{stop}"), *text);
        }
    }

    #[test]
    fn everything_is_explained() {
        let names = SWITCHES
            .iter()
            .chain(&TEXTS)
            .chain(OPTIONS.iter().map(|o| &o.0));
        for name in names {
            assert!(HELP.iter().any(|h| h.0 == *name), "{name}");
        }
    }
}
