// SPDX-License-Identifier: MPL-2.0

//! The rotator of the antenna: connecting it, turning it by hand, and letting it follow a satellite.
//!
//! The switch "Rotator" and the settings say what should be; [`Station::follow_rotator`] makes it so. The antenna only
//! moves after somebody asked for it in this run of the app: following a satellite is off at every start, because
//! somebody may stand at the mast.

use gpui::{Context, Div, Stateful, div, px, rgb};
use perfect_sdr_orbit::Location;
use perfect_sdr_rotor::{
    Aim, Connection, Limits, Protocol, Rotor, Route, Setup, Sight, Status, Way, is_serial,
    serial_ports,
};
use serde_json::{Value, json};

use crate::dialogs::Item;
use crate::orbit::{Outlook, SATELLITES};
use crate::ribbon::{Action::*, Entry};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// The switch that connects it.
pub const SWITCH: &str = "Rotator";
pub const PAGE: &str = "Rotator";
pub const TYPE: &str = "Rotator type";
pub const ADDRESS: &str = "Rotator address";
pub const PORTS: &str = "Serial ports";
pub const BAUD: &str = "Rotator port speed";
pub const AXES: &str = "Rotator turns";
pub const LEFT: &str = "Rotator left end";
pub const RIGHT: &str = "Rotator right end";
pub const LOWEST: &str = "Rotator lowest elevation";
pub const HIGHEST: &str = "Rotator highest elevation";
pub const PARKING: &str = "Rotator parking place";
pub const STEP: &str = "Rotator step";
/// Both are switches.
pub const FOLLOW: &str = "Rotator follows the satellite";
pub const PARK_AFTER: &str = "Park after a pass";
/// What is typed to turn by hand.
pub const TURN: &str = "Turn the antenna to";

/// Not connected again while one of them is being typed.
const FIELDS: [&str; 5] = [ADDRESS, LEFT, RIGHT, LOWEST, HIGHEST];
pub const TEXTS: [&str; 7] = [ADDRESS, LEFT, RIGHT, LOWEST, HIGHEST, PARKING, TURN];

const YAESU: &str = "Yaesu GS-232";
const EASYCOMM_1: &str = "EasyComm 1";
const EASYCOMM_2: &str = "EasyComm 2";
const EASYCOMM_3: &str = "EasyComm 3, SatNOGS";
const SPID: &str = "SPID Rot2Prog, MD-01";
const HAMLIB: &str = "Hamlib";
const PST: &str = "PstRotator";
pub const TYPES: &[&str] = &[YAESU, EASYCOMM_1, EASYCOMM_2, EASYCOMM_3, SPID, HAMLIB, PST];
const USUAL: &str = "Usual";
pub const BAUDS: &[&str] = &[
    USUAL, "600", "1200", "2400", "4800", "9600", "19200", "38400", "57600", "115200", "460800",
];
pub const BOTH: &str = "Direction and elevation";
const FLAT: &str = "Direction only";
pub const AXES_ALL: &[&str] = &[BOTH, FLAT];
pub const STEPS: &[&str] = &["1°", "2°", "3°", "5°", "10°"];

/// The values of the options at the first start.
pub const OPTIONS: [(&str, &str); 4] = [(TYPE, YAESU), (BAUD, USUAL), (AXES, BOTH), (STEP, "2°")];

/// The antenna waits at the place of the rise from so many seconds before it. Slow rotators need two minutes for a turn.
const EARLY: f64 = 180.0;
/// It looks so far ahead, in seconds, because it is always a little late.
const AHEAD: f64 = 1.5;
/// Ticks between two looks at a satellite.
const LOOK: u64 = 10;

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        SWITCH,
        "Connects the rotator that is set up here, also after the next start. The antenna does not move until you turn it or let it follow a satellite.",
    ),
    (
        "Rotator settings",
        "Which rotator you have, where it is connected and how far it can turn.",
    ),
    (
        TYPE,
        "What the controller of your rotator understands. Many self-built and other controllers imitate the Yaesu GS-232. Hamlib and PstRotator are programs that know many more; they have to run.",
    ),
    (
        ADDRESS,
        "The serial port with the cable, such as COM3 or /dev/ttyUSB0, or the address of a controller in the network with its port, such as 192.168.1.30:4001. For Hamlib and PstRotator the computer on which they run; empty is this one.",
    ),
    (
        PORTS,
        "What is plugged into this computer now. Use takes the next one as the address.",
    ),
    (
        BAUD,
        "How fast controller and computer talk over the cable. Usual fits as long as nobody changed it in the controller.",
    ),
    (AXES, "Whether the rotator can also raise the antenna."),
    (
        LEFT,
        "Where the rotator stops when it turns to the left. 0 for a stop in the north, -180 for one in the south. Also keeps the antenna away from a wall or a cable.",
    ),
    (
        RIGHT,
        "Where it stops when it turns to the right: 360 for one turn from the north, 450 for a Yaesu with overlap, 180 for a stop in the south.",
    ),
    (LOWEST, "The antenna is never turned below this elevation."),
    (
        HIGHEST,
        "The antenna is never raised beyond this. With 180 it may go over the top: then a pass across the stop or straight overhead is followed without a gap.",
    ),
    (
        PARKING,
        "Where the antenna goes with Park, such as 180 for the south, or 0 90 for north and straight up. Empty is the place that is set in the controller, if it has one.",
    ),
    (
        STEP,
        "The antenna moves when the satellite is this far from it. Small steps are exact, large ones spare the motor. A third of the beam width of the antenna is enough.",
    ),
    (
        FOLLOW,
        "Turns the antenna to the satellite you have chosen. It waits at the place of the rise three minutes before. Off after every start of the app, so that nothing moves by surprise.",
    ),
    (
        PARK_AFTER,
        "Turns the antenna to its parking place when the satellite has set.",
    ),
    (
        TURN,
        "A direction such as 245, direction and elevation such as 245 30, or a grid locator such as JN58. This ends following a satellite.",
    ),
    (
        "Rotator now",
        "Where the antenna points and what it is doing.",
    ),
    ("Move the antenna", "Turns it a little, or stops it."),
    (
        "Stop the rotator",
        "Stops at once, also following a satellite.",
    ),
    (
        "Park the rotator",
        "Turns the antenna to its parking place.",
    ),
    ("Turn left", "Turns the antenna 10° to the left."),
    ("Turn right", "Turns the antenna 10° to the right."),
    ("Raise antenna", "Raises the antenna by 5°."),
    ("Lower antenna", "Lowers the antenna by 5°."),
    (
        "Long path",
        "Turns the antenna around, because shortwave also arrives the long way around the earth.",
    ),
    (
        "Turn to the contact",
        "Turns the antenna to the locator in the line of a new contact, or to the contact chosen in the logbook.",
    ),
    (
        "Follow with the antenna",
        "What the antenna does by itself.",
    ),
];

/// One sentence about a setting.
pub const ABOUT: &[(&str, &str)] = &[
    (TYPE, "What the controller understands."),
    (ADDRESS, "A serial port, or an address in the network."),
    (PORTS, "Plugged in now."),
    (AXES, "What the motors can do."),
    (LEFT, "In degrees. -180 for a stop in the south."),
    (RIGHT, "In degrees. More than 360 for an overlap."),
    (HIGHEST, "180 if the antenna may go over the top."),
    (PARKING, "Direction, and elevation behind it."),
    (STEP, "It moves when the satellite is so far away."),
    (FOLLOW, "Off after every start of the app."),
];

/// What there is to set. `way` is the chosen type.
pub fn settings(way: &str) -> Vec<(&'static str, Item)> {
    use Item::*;
    let program = [HAMLIB, PST].contains(&way);
    let mut items = vec![
        (SWITCH, Check),
        (TYPE, Options),
        (
            ADDRESS,
            Text(match way {
                HAMLIB => "localhost:4533",
                PST => "localhost:12000",
                _ if crate::MOBILE => "192.168.1.30:4001",
                _ if cfg!(windows) => "COM3",
                _ if cfg!(target_os = "macos") => "/dev/cu.usbserial",
                _ => "/dev/ttyUSB0",
            }),
        ),
    ];
    if !program && !crate::MOBILE {
        items.push((PORTS, State(Station::port_words, Station::port_deed)));
        items.push((BAUD, Options));
    }
    items.extend([
        ("How far it turns", Heading),
        (AXES, Options),
        (LEFT, Text("0")),
        (RIGHT, Text("360")),
        (LOWEST, Text("0")),
        (HIGHEST, Text("90")),
        (PARKING, Text("180 0")),
        ("Satellites", Heading),
        (STEP, Options),
        (FOLLOW, Check),
        (PARK_AFTER, Check),
    ]);
    items
}

pub fn note(way: &str) -> &'static str {
    match way {
        HAMLIB => {
            "Start its program rotctld with the number of your rotator first, for example: rotctld -m 603 -r /dev/ttyUSB0. \
             rotctl -l lists all numbers."
        }
        PST => {
            "Switch on UDP Control in the setup of PstRotator. Its answers arrive on the port behind its own."
        }
        EASYCOMM_1 => {
            "This version cannot tell where the antenna is and cannot stop it. Take a newer one if the controller has it."
        }
        _ if crate::MOBILE => {
            "This device has no serial ports. Use a controller in the network, a small box that puts a serial port into the \
             network, or Hamlib on a computer."
        }
        _ => {
            "Try the ends with somebody in sight of the antenna first. The rotator is only turned between them."
        }
    }
}

fn protocol(name: &str) -> Protocol {
    match name {
        EASYCOMM_1 => Protocol::EasyComm1,
        EASYCOMM_2 => Protocol::EasyComm2,
        EASYCOMM_3 => Protocol::EasyComm3,
        SPID => Protocol::Spid,
        HAMLIB => Protocol::Rotctld,
        PST => Protocol::PstRotator,
        _ => Protocol::Yaesu,
    }
}

/// One or two numbers in degrees, such as "245" or "245 30".
fn degrees(text: &str) -> Option<(f64, Option<f64>)> {
    let text = text.replace('\u{2212}', "-").replace(',', ".");
    let mut words = text
        .split(|c: char| c.is_whitespace() || c == '/' || c == '°')
        .filter(|w| !w.is_empty())
        .map(|w| w.parse::<f64>().ok().filter(|n| n.is_finite()));
    let first = words.next()??;
    let second = match words.next() {
        Some(second) => Some(second?),
        None => None,
    };
    let whole = words.next().is_none() && (-360.0..=720.0).contains(&first);
    whole.then_some((first, second))
}

/// The direction from one place to another in degrees.
pub fn bearing(from: &Location, to: &Location) -> f64 {
    let (a, b) = (from.latitude.to_radians(), to.latitude.to_radians());
    let turn = (to.longitude - from.longitude).to_radians();
    let east = turn.sin() * b.cos();
    let north = a.cos() * b.sin() - a.sin() * b.cos() * turn.cos();
    east.atan2(north).to_degrees().rem_euclid(360.0)
}

/// How the antenna goes through a pass.
struct Plan {
    satellite: usize,
    /// The number of the pass, and when it begins and ends. New orbits change these a little.
    pass: usize,
    times: (f64, f64),
    limits: Limits,
    route: Route,
}

#[derive(Default)]
pub struct Antenna {
    rotor: Option<(Setup, Rotor)>,
    pub status: Status,
    /// What is wrong with the settings.
    wrong: Option<String>,
    plan: Option<Plan>,
    /// Where it was sent last while it follows.
    sent: Option<Aim>,
    /// The satellite it follows is up until then.
    until: Option<f64>,
    /// Why it cannot follow, as far as that was said.
    said: Option<String>,
    /// Another time than now, to follow a pass that comes later.
    #[cfg(test)]
    pub clock: Option<f64>,
}

impl Antenna {
    /// Ends the connection, which takes a moment.
    pub fn close(&mut self) {
        if let Some((_, rotor)) = self.rotor.take() {
            rotor.close();
        }
    }

    fn rotor(&self) -> Result<&Rotor, String> {
        let there = self.status.connection == Connection::Connected;
        let rotor = self.rotor.as_ref().filter(|_| there);
        rotor
            .map(|r| &r.1)
            .ok_or("The rotator is not connected".into())
    }

    /// Where the antenna is, or should be if the controller does not tell.
    fn place(&self) -> Option<Aim> {
        self.status.position.or(self.status.target)
    }
}

impl Station {
    fn rotator_limits(&self) -> Result<Limits, String> {
        let end = |name: &'static str, usual: f64| match self.text(name).trim() {
            "" => Ok(usual),
            text => match degrees(text) {
                Some((number, None)) => Ok(number),
                _ => Err(format!("{name}: \"{text}\" is no number of degrees")),
            },
        };
        let limits = Limits {
            left: end(LEFT, 0.0)?,
            right: end(RIGHT, 360.0)?,
            elevation: match self.option(AXES) {
                FLAT => None,
                _ => Some((end(LOWEST, 0.0)?, end(HIGHEST, 90.0)?)),
            },
        };
        limits.check()?;
        Ok(limits)
    }

    fn rotator_setup(&self) -> Result<Setup, String> {
        let protocol = protocol(self.option(TYPE));
        let address = match self.text(ADDRESS).trim() {
            "" if protocol.is_program() => "localhost",
            address => address,
        };
        Ok(Setup {
            baud: self
                .option(BAUD)
                .parse()
                .unwrap_or_else(|_| protocol.usual_baud()),
            ..Setup::new(protocol, address, self.rotator_limits()?)
        })
    }

    /// Connects or disconnects as the switch says, and turns the antenna after the satellite. Runs all the time.
    pub fn follow_rotator(&mut self) {
        if !self.is_on(SWITCH) {
            if self.antenna.rotor.is_some() || self.antenna.wrong.is_some() {
                self.antenna = Antenna::default();
            }
            return;
        }
        if !self.editing.is_some_and(|f| FIELDS.contains(&f)) {
            match self.rotator_setup() {
                Err(wrong) => {
                    if self.antenna.wrong.as_ref() != Some(&wrong) {
                        self.antenna = Antenna {
                            wrong: Some(wrong),
                            ..Default::default()
                        };
                    }
                    return;
                }
                Ok(setup) if self.antenna.rotor.as_ref().map(|r| &r.0) != Some(&setup) => {
                    self.antenna = Antenna {
                        rotor: Some((setup.clone(), Rotor::connect(setup))),
                        ..Default::default()
                    };
                }
                Ok(_) => {}
            }
        }
        let Some((_, rotor)) = &self.antenna.rotor else {
            return;
        };
        if let Some(text) = rotor.take_rejected() {
            self.notice = Some((text, self.ticks));
        }
        let before = std::mem::replace(&mut self.antenna.status, rotor.status());
        let fault = self.antenna.status.fault.clone();
        if let Some(fault) = fault.filter(|f| before.fault.as_ref() != Some(f)) {
            self.complain("rotator", format!("The rotator says that {fault}"));
        }
        if self.antenna.status.connection != Connection::Connected {
            // It may have been turned by hand until it is back.
            self.antenna.sent = None;
            return;
        }
        if !self.is_on(FOLLOW) {
            (self.antenna.sent, self.antenna.until) = (None, None);
            (self.antenna.plan, self.antenna.said) = (None, None);
        } else if self.ticks.is_multiple_of(LOOK) {
            #[cfg(test)]
            let now = self.antenna.clock.unwrap_or_else(now);
            #[cfg(not(test))]
            let now = now();
            self.follow_with_antenna(now);
        }
    }

    /// Turns the antenna to where the tracked satellite is or will rise.
    pub fn follow_with_antenna(&mut self, now: f64) {
        if self.antenna.until.is_some_and(|until| now > until) {
            (self.antenna.until, self.antenna.sent) = (None, None);
            if self.is_on(PARK_AFTER)
                && let Err(e) = self.park_antenna()
            {
                self.notice = Some((e, self.ticks));
            }
        }
        let satellite = self.tracked;
        let aim = match self.sky.outlook(satellite, now) {
            Outlook::Fixed(true) => {
                let limits = self.rotator_limits();
                let view = self.sky.view(satellite, now);
                self.antenna.until = None;
                match (limits, view) {
                    (Ok(limits), Some(view)) => {
                        let from = self.antenna.sent.or(self.antenna.place());
                        limits.aim(view.azimuth, Some(view.elevation), from)
                    }
                    _ => return,
                }
            }
            Outlook::Pass(pass) => {
                let (number, times) = (pass.number, (pass.rise, pass.set));
                if now < times.0 - EARLY {
                    return;
                }
                let Some(aim) = self.aim_at_pass(satellite, number, times, now) else {
                    return;
                };
                if now >= times.0 {
                    self.antenna.until = Some(times.1);
                }
                Ok(aim)
            }
            _ => return,
        };
        let step = self.option(STEP).trim_end_matches('°');
        let step = step.parse::<f64>().unwrap_or(2.0);
        let done = aim.and_then(|aim| {
            if self.antenna.sent.is_some_and(|s| aim.is_near(&s, step)) {
                return Ok(());
            }
            self.antenna.rotor()?.go(aim)?;
            self.antenna.sent = Some(aim);
            Ok(())
        });
        // Only once, not four times a second.
        let wrong = done.err();
        if wrong != self.antenna.said {
            if let Some(text) = &wrong {
                self.notice = Some((text.clone(), self.ticks));
            }
            self.antenna.said = wrong;
        }
    }

    fn aim_at_pass(
        &mut self,
        satellite: usize,
        pass: usize,
        times: (f64, f64),
        now: f64,
    ) -> Option<Aim> {
        let limits = self.rotator_limits().ok()?;
        let close = |a: f64, b: f64| (a - b).abs() < 1.0;
        let fits = |p: &&Plan| {
            let same = p.satellite == satellite && p.pass == pass && p.limits == limits;
            same && close(p.times.0, times.0) && close(p.times.1, times.1)
        };
        if self.antenna.plan.as_ref().filter(fits).is_none() {
            // A satellite far away stays for hours, and moves slowly.
            let count = ((times.1 - times.0) as usize).clamp(2, 1500);
            let step = (times.1 - times.0) / count as f64;
            let sights: Vec<Sight> = (0..=count)
                .filter_map(|i| {
                    let time = times.0 + i as f64 * step;
                    let view = self.sky.view(satellite, time)?;
                    Some(Sight {
                        time,
                        azimuth: view.azimuth,
                        elevation: view.elevation.max(0.0),
                    })
                })
                .collect();
            self.antenna.plan = Some(Plan {
                satellite,
                pass,
                times,
                limits,
                route: Route::plan(
                    &sights,
                    &limits,
                    self.antenna
                        .rotor
                        .as_ref()
                        .map_or((3.0, 2.0), |r| r.0.speed),
                )?,
            });
        }
        Some(self.antenna.plan.as_ref()?.route.at(now + AHEAD))
    }

    /// The antenna belongs to the person now.
    fn take_antenna(&mut self) {
        if self.is_on(FOLLOW) {
            self.toggle(FOLLOW);
        }
        (self.antenna.sent, self.antenna.until) = (None, None);
        (self.antenna.plan, self.antenna.said) = (None, None);
    }

    /// Turns the antenna to a direction, by hand or for a station that was heard there.
    pub fn turn_antenna(&mut self, azimuth: f64, elevation: Option<f64>) -> Result<(), String> {
        self.antenna.rotor()?.turn(azimuth, elevation)?;
        self.take_antenna();
        Ok(())
    }

    /// Turns the antenna to a place on the earth.
    pub fn turn_antenna_to(&mut self, place: &Location) -> Result<(), String> {
        let home = self.sky.home();
        let home = home.ok_or("Enter the grid locator of your station first")?;
        self.turn_antenna(bearing(&home, place), None)
    }

    /// Turns it to a station, as well as its place is known: by its locator, or by the country of its callsign.
    /// `long` is the way around the back of the earth.
    pub fn turn_antenna_to_station(
        &mut self,
        call: &str,
        grid: &str,
        long: bool,
    ) -> Result<(), String> {
        let place = self.place_of_station(call, grid)?;
        let home = self.sky.home();
        let home = home.ok_or("Enter the grid locator of your station first")?;
        let turn = if long { 180.0 } else { 0.0 };
        self.turn_antenna((bearing(&home, &place) + turn).rem_euclid(360.0), None)
    }

    /// Where a station is, as well as that is known.
    pub fn place_of_station(&self, call: &str, grid: &str) -> Result<Location, String> {
        if let Some(place) = Location::from_grid(grid.trim()) {
            return Ok(place);
        }
        let call = call.trim().to_uppercase();
        // From an earlier contact, which is what the other station said itself.
        let earlier = self.contacts.iter().filter(|c| c.call == call);
        let mut earlier = earlier.filter_map(|c| Location::from_grid(c.grid.trim()));
        if let Some(place) = earlier.next().or_else(|| self.place_in_callbook(&call)) {
            return Ok(place);
        }
        let countries = self.countries();
        let country = countries.find(&call).map(|p| Location {
            latitude: p.latitude,
            longitude: p.longitude,
            height: 0.0,
        });
        country.ok_or(format!("Nobody knows where {call} is"))
    }

    /// Whether a rotator could turn now.
    pub fn can_turn_antenna(&self) -> bool {
        self.antenna.status.connection == Connection::Connected
    }

    /// Turns it by so many degrees, without going beyond an end.
    pub fn nudge_antenna(&mut self, across: f64, up: f64) -> Result<(), String> {
        let limits = self.rotator_limits()?;
        let place = self.antenna.status.target.or(self.antenna.place());
        let place = place.ok_or("The rotator does not tell where it is. Type a direction")?;
        let aim = Aim {
            azimuth: (place.azimuth + across).clamp(limits.left, limits.right),
            elevation: place.elevation.map(|e| e + up),
        };
        self.antenna.rotor()?.go(aim)?;
        self.take_antenna();
        Ok(())
    }

    pub fn stop_antenna(&mut self) -> Result<(), String> {
        // First, so that it does not go on by itself whatever happens.
        self.take_antenna();
        self.antenna.rotor()?.stop()
    }

    fn park_antenna(&mut self) -> Result<(), String> {
        let rotor = self.antenna.rotor()?;
        match self.text(PARKING).trim() {
            "" => rotor.park(),
            text => {
                let place = degrees(text);
                let (azimuth, elevation) =
                    place.ok_or(format!("{PARKING}: \"{text}\" is no direction"))?;
                rotor.turn(azimuth, elevation).map(|_| ())
            }
        }
    }

    /// Parks it now. A satellite is not followed any more.
    pub fn park_antenna_now(&mut self) -> Result<(), String> {
        self.park_antenna()?;
        self.take_antenna();
        Ok(())
    }

    /// The other way around the earth.
    pub fn turn_antenna_around(&mut self) -> Result<(), String> {
        let place = self.antenna.status.target.or(self.antenna.place());
        let place = place.ok_or("The rotator does not tell where it is. Type a direction")?;
        let (azimuth, elevation) = place.looks();
        let elevation = place.elevation.map(|_| elevation);
        self.turn_antenna(azimuth + 180.0, elevation)
    }

    /// Turns it to the direction or the grid locator that was typed.
    pub fn turn_antenna_as(&mut self, text: &str) -> Result<(), String> {
        if let Some((azimuth, elevation)) = degrees(text) {
            return self.turn_antenna(azimuth, elevation);
        }
        let place = Location::from_grid(text);
        let place = place.ok_or("Type a direction such as 245 or 245 30, or a grid locator")?;
        self.turn_antenna_to(&place)
    }

    pub fn turn_antenna_as_typed(&mut self) {
        let text = self.text(TURN).to_string();
        let done = self.turn_antenna_as(&text);
        if done.is_ok() {
            self.texts.insert(TURN, String::new());
        }
        self.or_say(done);
    }

    /// Turns it to the locator of the contact that is typed or chosen.
    pub fn turn_antenna_to_contact(&mut self) -> Result<(), String> {
        let typed = self.typed_grid();
        let chosen = || self.contacts.get(self.contact).map(|c| c.grid.clone());
        let grid = typed.or_else(chosen).filter(|g| !g.trim().is_empty());
        let grid = grid.ok_or("This contact has no grid locator")?;
        let place = Location::from_grid(&grid);
        self.turn_antenna_to(&place.ok_or(format!("\"{grid}\" is no grid locator"))?)
    }

    fn port_words(&self) -> String {
        let ports = serial_ports();
        match ports.len() {
            0 => "None found".into(),
            1..5 => ports.join(", "),
            n => format!("{} and {} more", ports[..3].join(", "), n - 3),
        }
    }

    fn port_deed(&self) -> Option<crate::dialogs::Deed> {
        (!serial_ports().is_empty()).then_some(("Use", |s: &mut Self| {
            let ports = serial_ports();
            let now = ports.iter().position(|p| p == s.text(ADDRESS).trim());
            let next = now.map_or(0, |i| i + 1) % ports.len().max(1);
            if let Some(port) = ports.get(next) {
                s.texts.insert(ADDRESS, port.clone());
                s.unsaved = true;
            }
        }))
    }

    /// The address for the log, if it says something about the network of the person.
    pub fn rotator_host(&self) -> Option<&str> {
        let address = self.text(ADDRESS).trim();
        (!address.is_empty() && !is_serial(address)).then_some(address)
    }

    /// Where the antenna points, such as "245°, 30° up".
    pub fn antenna_place(&self) -> Option<String> {
        let place = self.antenna.place()?;
        let (azimuth, elevation) = place.looks();
        let azimuth = format!("{:.0}°", azimuth.round() % 360.0);
        Some(match place.elevation {
            Some(_) => format!("{azimuth}, {elevation:.0}° up").replace('-', "\u{2212}"),
            None => azimuth,
        })
    }

    /// What it is doing, in a few words.
    pub fn rotator_words(&self) -> String {
        if !self.is_on(SWITCH) {
            return "Not connected".into();
        }
        if let Some(wrong) = &self.antenna.wrong {
            return wrong.clone();
        }
        let status = &self.antenna.status;
        match &status.connection {
            Connection::Connecting => return "Connecting".into(),
            Connection::Retrying(reason) => return format!("Trying again: {reason}"),
            Connection::Refused(reason) => return reason.clone(),
            Connection::Connected => {}
        }
        if let Some(fault) = &status.fault {
            return format!("The rotator says that {fault}");
        }
        if self.is_on(FOLLOW) {
            return self.following_words(now());
        }
        match status.target {
            Some(to) if status.moving => format!("Turns to {:.0}°", to.looks().0),
            _ if status.moving => "Turns".into(),
            _ => "Connected".into(),
        }
    }

    fn following_words(&self, now: f64) -> String {
        let name = SATELLITES[self.tracked].name;
        if let Some(reason) = &self.antenna.said {
            return reason.clone();
        }
        let how = match self.antenna.plan.as_ref().map(|p| p.route.way) {
            Some(Way::Flipped) => ", backwards over the top",
            Some(Way::Over) => ", over the top",
            _ => "",
        };
        match self.sky.outlook(self.tracked, now) {
            Outlook::Fixed(true) => format!("Points to {name}"),
            Outlook::Pass(p) if p.rise <= now => format!("Follows {name}{how}"),
            Outlook::Pass(p) if p.rise - now < EARLY => {
                format!("Waits where {name} rises{how}")
            }
            Outlook::Pass(_) => format!("Waits for {name}"),
            Outlook::NoData => format!("No orbit data of {name}"),
            Outlook::NoLocation => "Enter the grid locator of your station".into(),
            _ => format!("{name} does not come by"),
        }
    }

    /// The tab Rotator, from which a phone and the search take their buttons.
    pub fn rotator_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let entry = |name, picture, help, action| -> Entry { (name, picture, help, action) };
        let place = self.antenna_place();
        let now = column()
            .w(px(270.0))
            .gap(px(4.0))
            .justify_center()
            .children(place.map(|p| bold(p).text_size(px(17.0)).line_height(px(22.0))))
            .child(
                div()
                    .text_color(rgb(hue().text_soft))
                    .line_clamp(3)
                    .child(self.rotator_words()),
            );
        let typed = row()
            .w(px(270.0))
            .gap(px(6.0))
            .child(self.field(TURN, "245 30 or JN58", cx))
            .child(button("turn there", "Turn", false).on_click(self.does(
                cx,
                "Turn the antenna as typed",
                TURN,
                crate::search::Kind::Do,
                Self::turn_antenna_as_typed,
            )));
        vec![
            self.pictures(
                "Rotator connection",
                vec![
                    entry("Connect", "own", SWITCH, Switch(SWITCH)),
                    entry(
                        "Settings",
                        "dsp",
                        "Rotator settings",
                        Do(|s| s.open_settings(PAGE)),
                    ),
                ],
                cx,
            ),
            self.group("Rotator now", now, cx),
            self.group(TURN, typed, cx),
            self.pictures(
                "Move the antenna",
                DEEDS
                    .into_iter()
                    .filter(|d| self.option(AXES) == BOTH || !UP_AND_DOWN.contains(&d.0))
                    .map(|(name, picture, run)| entry(name, picture, name, Do(run)))
                    .collect(),
                cx,
            ),
            self.pictures(
                "Follow with the antenna",
                vec![
                    entry("Satellite", "sat", FOLLOW, Switch(FOLLOW)),
                    entry("Park after it", "home", PARK_AFTER, Switch(PARK_AFTER)),
                ],
                cx,
            ),
        ]
    }

    pub fn rotator_state(&self) -> Value {
        let status = &self.antenna.status;
        let tenth = |n: f64| (n * 10.0).round() / 10.0;
        let place = |aim: Option<Aim>| {
            aim.map(|a| {
                let (azimuth, elevation) = a.looks();
                json!({
                    "azimuth": tenth(azimuth),
                    "elevation": a.elevation.map(|_| tenth(elevation)),
                    "over_the_top": a.elevation.is_some_and(|e| e > 90.0),
                })
            })
        };
        let plan = self.antenna.plan.as_ref().map(|p| {
            json!({
                "satellite": SATELLITES[p.satellite].name,
                "way": match p.route.way {
                    Way::Straight => "straight",
                    Way::Flipped => "flipped",
                    Way::Over => "over the top",
                },
                "largest_error": tenth(p.route.worst),
            })
        });
        json!({
            "on": self.is_on(SWITCH),
            "connected": status.connection == Connection::Connected,
            "status": self.rotator_words(),
            "position": place(status.position),
            "target": place(status.target),
            "moving": status.moving,
            "follows": self.is_on(FOLLOW).then(|| SATELLITES[self.tracked].name),
            "pass": plan,
        })
    }

    /// The tool `rotator`.
    pub fn rotator_command(
        &mut self,
        action: Option<&str>,
        azimuth: Option<f64>,
        elevation: Option<f64>,
        grid: Option<String>,
    ) -> Result<Value, String> {
        if azimuth.is_some() && grid.is_some() {
            return Err("Give azimuth or grid, not both".into());
        }
        if azimuth.is_none() && elevation.is_some() {
            return Err("elevation needs azimuth".into());
        }
        if azimuth.is_some_and(|a| !(-360.0..=720.0).contains(&a)) {
            return Err("azimuth is not possible".into());
        }
        match action {
            None | Some("state") => {}
            Some("connect" | "disconnect") => {
                if self.is_on(SWITCH) != (action == Some("connect")) {
                    self.toggle(SWITCH);
                }
                self.follow_rotator();
            }
            Some("stop") => self.stop_antenna()?,
            Some("park") => self.park_antenna_now()?,
            Some("long_path") => self.turn_antenna_around()?,
            Some("contact") => self.turn_antenna_to_contact()?,
            Some("follow" | "stay") => {
                if self.is_on(FOLLOW) != (action == Some("follow")) {
                    self.toggle(FOLLOW);
                }
            }
            Some(_) => {
                return Err(
                    "action must be state, connect, disconnect, stop, park, long_path, contact, follow or stay".into(),
                );
            }
        }
        if let Some(azimuth) = azimuth {
            self.turn_antenna(azimuth, elevation)?;
        }
        if let Some(grid) = grid {
            let place = Location::from_grid(&grid);
            self.turn_antenna_to(&place.ok_or(format!("\"{grid}\" is no grid locator"))?)?;
        }
        Ok(self.rotator_state())
    }
}

const UP_AND_DOWN: [&str; 2] = ["Raise antenna", "Lower antenna"];

/// A button that moves it: name, picture and what it does.
type Deed = (&'static str, &'static str, fn(&mut Station));

pub const DEEDS: [Deed; 8] = [
    ("Turn left", "back", |s| {
        let done = s.nudge_antenna(-10.0, 0.0);
        s.or_say(done);
    }),
    ("Turn right", "fwd", |s| {
        let done = s.nudge_antenna(10.0, 0.0);
        s.or_say(done);
    }),
    (UP_AND_DOWN[0], "plus", |s| {
        let done = s.nudge_antenna(0.0, 5.0);
        s.or_say(done);
    }),
    (UP_AND_DOWN[1], "down", |s| {
        let done = s.nudge_antenna(0.0, -5.0);
        s.or_say(done);
    }),
    ("Long path", "loop", |s| {
        let done = s.turn_antenna_around();
        s.or_say(done);
    }),
    ("Turn to the contact", "log", |s| {
        let done = s.turn_antenna_to_contact();
        s.or_say(done);
    }),
    ("Park the rotator", "home", |s| {
        let done = s.park_antenna_now();
        s.or_say(done);
    }),
    ("Stop the rotator", "stop", |s| {
        let done = s.stop_antenna();
        s.or_say(done);
    }),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_directions() {
        assert_eq!(degrees("245"), Some((245.0, None)));
        assert_eq!(degrees(" 245° 30° "), Some((245.0, Some(30.0))));
        assert_eq!(degrees("12,5/3"), Some((12.5, Some(3.0))));
        assert_eq!(degrees("\u{2212}90"), Some((-90.0, None)));
        for wrong in ["", "JN58", "1 2 3", "1 x", "999", "nan", "inf"] {
            assert_eq!(degrees(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn finds_the_direction_of_a_place() {
        let place = |grid| Location::from_grid(grid).unwrap();
        // From Istanbul to Frankfurt, and to New York over the north.
        let west = bearing(&place("KN41"), &place("JO40"));
        assert!((west - 310.0).abs() < 5.0, "{west}");
        let america = bearing(&place("KN41"), &place("FN30"));
        assert!((america - 309.0).abs() < 6.0, "{america}");
        assert!(bearing(&place("JO40"), &place("JO30")) > 260.0);
    }

    #[test]
    fn everything_has_an_explanation() {
        let named = |name: &str| HELP.iter().any(|h| h.0 == name);
        for way in TYPES {
            for (name, item) in settings(way) {
                assert!(matches!(item, Item::Heading) || named(name), "{name}");
            }
            assert!(!note(way).is_empty());
        }
        for (name, ..) in DEEDS {
            assert!(named(name), "{name}");
        }
        let all: std::collections::HashSet<_> = TYPES
            .iter()
            .map(|t| protocol(t))
            .map(|p| format!("{p:?}"))
            .collect();
        assert_eq!(all.len(), Protocol::ALL.len());
    }
}
