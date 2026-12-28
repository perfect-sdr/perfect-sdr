// SPDX-License-Identifier: MPL-2.0

//! Turns the antenna.
//!
//! A [`Rotor`] is connected to the controller of a rotator, on a serial port or in the network, or to a program that knows
//! others: rotctld of Hamlib and PstRotator. [`Route`] finds the way through the pass of a satellite, around the stop of
//! the rotator and over the top.
//!
//! Nothing turns by itself: neither when it is connected, nor when a lost connection is back.

mod dcu;
pub mod dde;
mod joined;
mod limits;
mod line;
mod log;
mod m2;
mod programs;
mod prosistel;
mod radant;
mod radio;
mod route;
mod server;
mod spid;
mod text;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub use limits::{Aim, Limits};
pub use line::{Parity, Serial, is_serial, serial_ports};
pub use log::{Class, Entry};
pub use programs::{PST_PORT, ROTCTLD_PORT};
pub use route::{Route, Sight, Way};
pub use server::{N1MM_PORT, Order, Seen, Server, Speaks};
pub use spid::PORT as SPID_PORT;

use joined::Joined;
use line::Line;
use log::Log;

/// Time between two looks at the rotator.
pub const POLL: Duration = Duration::from_millis(500);
/// Time until a lost connection is tried again.
const PAUSE: Duration = Duration::from_secs(4);
/// A rotator that has not moved for this long stands.
const STANDS: Duration = Duration::from_millis(1800);
/// Less than this is no movement, in degrees.
const STILL: f64 = 0.4;

/// A controller that is only watched while it turns has to be looked at this often.
const STEERED: Duration = Duration::from_millis(150);
/// More often than this no controller can be asked.
const QUICKEST: Duration = Duration::from_millis(100);

/// What a controller understands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Protocol {
    /// GS-232A and GS-232B of Yaesu, and the many that imitate them: ERC, FoxDelta, ARS-USB of EA4TX and others.
    Yaesu,
    /// The same commands for a controller that never answers, or that has no wire back.
    YaesuSilent,
    /// One line with everything, never an answer.
    EasyComm1,
    EasyComm2,
    /// With the commands of the SatNOGS rotators.
    EasyComm3,
    /// Rot2Prog and MD-01.
    Spid,
    /// The older Rot1Prog, which only turns the direction.
    Rot1Prog,
    /// Hy-Gain DCU-1, DCU-2 and DCU-3, RC1 and YRC-1; Idiom Press Rotor-EZ and RotorCard; ERC set to DCU-1. Those of
    /// Hy-Gain itself do not tell where the antenna is.
    Dcu1,
    /// Green Heron RT-20 and RT-21, with tenths of a degree.
    GreenHeron,
    /// M2 RC2800PX and RC2800PRKX.
    M2,
    /// M2 RC2800PRKX2SU, which has a port of its own for each axis.
    M2Prkx,
    /// Prosistel control box D and the CBOX before it, for the direction, the elevation or both.
    Prosistel,
    /// Radant AZ and AZV.
    Radant,
    /// A rotator that is plugged into a Yaesu FT-2000, FTDX5000 or FTDX9000, over the CAT port of the radio.
    YaesuRadio,
    Rotctld,
    PstRotator,
}

/// What one connection turns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Axes {
    Azimuth,
    Both,
    /// It is the second controller, and the first one turns the direction.
    Elevation,
}

impl Protocol {
    pub const ALL: [Self; 16] = [
        Self::Yaesu,
        Self::YaesuSilent,
        Self::EasyComm1,
        Self::EasyComm2,
        Self::EasyComm3,
        Self::Spid,
        Self::Rot1Prog,
        Self::Dcu1,
        Self::GreenHeron,
        Self::M2,
        Self::M2Prkx,
        Self::Prosistel,
        Self::Radant,
        Self::YaesuRadio,
        Self::Rotctld,
        Self::PstRotator,
    ];

    /// Whether it is a program or a device in the network, never a serial port.
    pub fn is_program(self) -> bool {
        matches!(self, Self::Rotctld | Self::PstRotator)
    }

    /// The speed of the serial port that it has if nobody changed it.
    pub fn usual_baud(self) -> u32 {
        match self {
            Self::Spid => 600,
            Self::Rot1Prog => 1200,
            Self::Dcu1 | Self::GreenHeron | Self::YaesuRadio => 4800,
            Self::EasyComm3 => 19_200,
            _ => 9600,
        }
    }

    /// The other details of the serial port that it has.
    pub fn usual_serial(self) -> Serial {
        Serial {
            // As the radios of Yaesu have it. Who only expects one does not notice the second.
            stop_bits: if self == Self::YaesuRadio { 2 } else { 1 },
            ..Serial::default()
        }
    }

    /// Whether one connection can turn the direction and the elevation. The others need a second one for the elevation.
    pub fn turns_both(self) -> bool {
        !matches!(
            self,
            Self::Rot1Prog | Self::Dcu1 | Self::GreenHeron | Self::M2Prkx | Self::YaesuRadio
        )
    }

    /// How many speeds of the motor can be chosen, 0 if none.
    pub fn speeds(self) -> u8 {
        match self {
            Self::Yaesu | Self::YaesuSilent => 4,
            Self::M2 => 9,
            _ => 0,
        }
    }

    /// What is sent for something that a person typed, with the end that this protocol wants.
    fn typed(self, text: &str) -> std::result::Result<Vec<u8>, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("There is nothing to send".into());
        }
        let text = match self {
            Self::Spid | Self::Rot1Prog => {
                return spid::bytes_of(text)
                    .ok_or_else(|| "Type bytes such as 57 00 1f 20 for this controller".into());
            }
            Self::Dcu1 | Self::GreenHeron | Self::M2Prkx | Self::YaesuRadio => {
                match text.ends_with(';') {
                    true => text.into(),
                    false => format!("{text};"),
                }
            }
            Self::Prosistel => format!("\x02{text}\r"),
            Self::Yaesu | Self::YaesuSilent | Self::M2 | Self::Radant => format!("{text}\r"),
            Self::EasyComm1 | Self::EasyComm2 | Self::EasyComm3 | Self::Rotctld => {
                format!("{text}\n")
            }
            Self::PstRotator if text.starts_with("<PST>") => text.into(),
            Self::PstRotator => format!("<PST>{text}</PST>"),
        };
        Ok(text.into_bytes())
    }
}

/// Everything about a rotator that has to be known to use it.
#[derive(Clone, PartialEq, Debug)]
pub struct Setup {
    pub protocol: Protocol,
    /// A serial port such as COM3 or /dev/ttyUSB0, or `host:port`.
    pub address: String,
    /// Only for serial ports.
    pub baud: u32,
    pub limits: Limits,
    pub serial: Serial,
    /// The controller of the elevation, if it is another one of the same kind, on a port of its own.
    pub elevation_address: Option<String>,
    /// What the controller says is this much less than the compass direction and the real elevation, in degrees.
    /// A controller whose 0 is in the south has 180. The [`Limits`] are always real directions, here -180 and 180.
    pub offset: (f64, f64),
    /// Time between two looks at the rotator.
    pub poll: Duration,
    /// How fast the motors are, in degrees a second.
    pub speed: (f64, f64),
    /// The antenna works forwards and backwards, so the shorter turn to either of its ends is taken.
    pub both_ways: bool,
}

impl Setup {
    /// With everything as it usually is.
    pub fn new(protocol: Protocol, address: impl Into<String>, limits: Limits) -> Self {
        Self {
            protocol,
            address: address.into(),
            baud: protocol.usual_baud(),
            limits,
            serial: protocol.usual_serial(),
            elevation_address: None,
            offset: (0.0, 0.0),
            poll: POLL,
            speed: (3.0, 2.0),
            both_ways: false,
        }
    }

    /// Where the second controller is, if there is something to turn for it.
    fn second_address(&self) -> Option<&str> {
        let address = self.elevation_address.as_deref()?.trim();
        (self.limits.elevation.is_some() && !address.is_empty()).then_some(address)
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub enum Connection {
    #[default]
    Connecting,
    Connected,
    /// It failed for this reason and is tried again.
    Retrying(String),
    /// It makes no sense to try again before something is changed.
    Refused(String),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Status {
    pub connection: Connection,
    /// Where it is. `None` if the controller does not tell.
    pub position: Option<Aim>,
    /// Where it was told to turn to.
    pub target: Option<Aim>,
    pub moving: bool,
    /// What the controller says is broken.
    pub fault: Option<String>,
}

/// Why something did not work.
#[derive(Clone, PartialEq, Debug)]
enum Error {
    /// The controller does not do this, but everything else goes on.
    Rejected,
    /// The connection is gone.
    Lost(String),
    /// Trying again will not help.
    Refused(String),
}

type Result<T> = std::result::Result<T, Error>;

fn lost(e: impl std::fmt::Display) -> Error {
    Error::Lost(e.to_string())
}

/// What a controller says about itself.
struct Reading {
    azimuth: f64,
    elevation: Option<f64>,
    fault: Option<String>,
}

impl Reading {
    fn of_azimuth(azimuth: f64) -> Self {
        Self {
            azimuth,
            elevation: None,
            fault: None,
        }
    }
}

/// The compass direction for a controller that counts from 0 to 360 and finds the way by itself.
fn compass(azimuth: f64) -> f64 {
    match (0.0..=360.0).contains(&azimuth) {
        true => azimuth,
        false => azimuth.rem_euclid(360.0),
    }
}

/// A connection to a controller.
trait Link {
    /// The line it is on, if it has one.
    fn line(&mut self) -> Option<&mut Line> {
        None
    }

    /// `None` if it does not tell where it is.
    fn read(&mut self) -> Result<Option<Reading>>;
    fn turn(&mut self, to: Aim) -> Result<()>;
    fn stop(&mut self) -> Result<()>;
    /// Goes to the place that is set in the controller itself, if there is one.
    fn park(&mut self) -> Result<()> {
        Err(Error::Rejected)
    }
    /// Sets the speed of the motor, from 1 to [`Protocol::speeds`].
    fn set_speed(&mut self, _step: u8) -> Result<()> {
        Err(Error::Rejected)
    }
    /// Sends what a person has typed.
    fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        self.line().map_or(Err(Error::Rejected), |l| l.raw(bytes))
    }
    /// Whether it has to be watched because it would not stop by itself.
    fn is_steered(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Wish {
    Turn(Aim),
    Stop,
    Park,
}

/// What a [`Rotor::relay`] was told.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Errand {
    Turn(Aim),
    Stop,
    Park,
}

/// What is done beside turning, one after the other.
enum Extra {
    Speed(u8),
    Raw { bytes: Vec<u8>, to_second: bool },
}

#[derive(Default)]
struct Shared {
    status: Status,
    /// Only the last of several quick ones matters.
    wish: Option<Wish>,
    extras: VecDeque<Extra>,
    rejected: Option<String>,
    /// When a [`Rotor::relay`] was told to turn there, until the news about it can have come back.
    told: Option<(Option<Aim>, Instant)>,
}

/// The way of an order to a rotator far away and back.
const THERE_AND_BACK: Duration = Duration::from_secs(2);

type State = Arc<(Mutex<Shared>, Condvar)>;

fn lock(state: &State) -> MutexGuard<'_, Shared> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// A rotator, connected in a thread of its own until this is dropped.
pub struct Rotor {
    state: State,
    stop: Arc<AtomicBool>,
    ended: Receiver<()>,
    protocol: Protocol,
    limits: Limits,
    both_ways: bool,
    has_second: bool,
    is_relay: bool,
    log: Log,
}

impl Rotor {
    /// One that somebody else is connected to, such as a program far away. The program around this carries what it is told
    /// there with [`Self::take_errand`], and says with [`Self::report`] how the rotator is.
    pub fn relay(setup: &Setup) -> Self {
        Self {
            state: State::default(),
            stop: Arc::default(),
            ended: channel().1,
            protocol: setup.protocol,
            limits: setup.limits,
            both_ways: setup.both_ways,
            has_second: false,
            is_relay: true,
            log: Log::default(),
        }
    }

    pub fn report(&self, mut status: Status) {
        let mut shared = lock(&self.state);
        shared.told.take_if(|t| t.1.elapsed() > THERE_AND_BACK);
        if let Some((target, _)) = shared.told {
            status.target = target;
        }
        if status.connection != Connection::Connected {
            shared.wish = None;
        }
        shared.status = status;
    }

    pub fn take_errand(&self) -> Option<Errand> {
        lock(&self.state).wish.take().map(|wish| match wish {
            Wish::Turn(aim) => Errand::Turn(aim),
            Wish::Stop => Errand::Stop,
            Wish::Park => Errand::Park,
        })
    }

    /// Why the rotator far away did not do it.
    pub fn refuse(&self, why: String) {
        let mut shared = lock(&self.state);
        (shared.rejected, shared.told) = (Some(why), None);
    }

    pub fn connect(setup: Setup) -> Self {
        let (state, stop) = (State::default(), Arc::new(AtomicBool::new(false)));
        let (end, ended) = channel::<()>();
        let log = Log::default();
        let rotor = Self {
            state: state.clone(),
            stop: stop.clone(),
            ended,
            protocol: setup.protocol,
            limits: setup.limits,
            both_ways: setup.both_ways,
            has_second: setup.second_address().is_some(),
            is_relay: false,
            log: log.clone(),
        };
        std::thread::spawn(move || {
            run(&setup, &state, &stop, &log);
            drop(end);
        });
        rotor
    }

    pub fn status(&self) -> Status {
        lock(&self.state).status.clone()
    }

    /// The state, if there is a rotator. Otherwise it would begin to turn when it is switched on much later.
    fn connected(&self) -> std::result::Result<MutexGuard<'_, Shared>, String> {
        let shared = lock(&self.state);
        match shared.status.connection {
            Connection::Connected => Ok(shared),
            _ => Err("The rotator is not connected".into()),
        }
    }

    fn ask(&self, wish: Wish) -> std::result::Result<(), String> {
        let mut shared = self.connected()?;
        shared.status.target = match wish {
            Wish::Turn(aim) => Some(aim),
            Wish::Stop | Wish::Park => None,
        };
        if self.is_relay {
            shared.told = Some((shared.status.target, Instant::now()));
        }
        shared.wish = Some(wish);
        self.state.1.notify_all();
        Ok(())
    }

    fn ask_extra(&self, extra: Extra) -> std::result::Result<(), String> {
        if self.is_relay {
            return Err("This only goes where the rotator is connected".into());
        }
        self.connected()?.extras.push_back(extra);
        self.state.1.notify_all();
        Ok(())
    }

    /// Turns to a direction on the shortest way that the limits allow, and returns where that is. With
    /// [`Setup::both_ways`] that may be the opposite direction.
    pub fn turn(&self, azimuth: f64, elevation: Option<f64>) -> std::result::Result<Aim, String> {
        let from = {
            let status = &lock(&self.state).status;
            status.position.or(status.target)
        };
        let aim = self.aim(azimuth, elevation, from)?;
        self.ask(Wish::Turn(aim))?;
        Ok(aim)
    }

    fn aim(
        &self,
        azimuth: f64,
        elevation: Option<f64>,
        from: Option<Aim>,
    ) -> std::result::Result<Aim, String> {
        let there = from.map(|f| f.azimuth);
        let nearest = match self.both_ways && azimuth.is_finite() {
            true => self.limits.nearest_of_both(azimuth, there),
            false => None,
        };
        // An antenna that looks up looks somewhere else with its back.
        let flat = |aim: &Aim| aim.elevation.is_none_or(|e| e.abs() < 10.0);
        nearest
            .and_then(|n| self.limits.aim(n, elevation, from).ok())
            .filter(flat)
            .map_or_else(|| self.limits.aim(azimuth, elevation, from), Ok)
    }

    /// Turns to a place of a [`Route`].
    pub fn go(&self, aim: Aim) -> std::result::Result<(), String> {
        let (left, right) = (self.limits.left, self.limits.right);
        self.ask(Wish::Turn(Aim {
            azimuth: aim.azimuth.clamp(left, right),
            elevation: self
                .limits
                .elevation
                .map(|(low, high)| aim.elevation.unwrap_or(low).clamp(low, high)),
        }))
    }

    pub fn stop(&self) -> std::result::Result<(), String> {
        self.ask(Wish::Stop)
    }

    /// Turns to the place that is set in the controller itself.
    pub fn park(&self) -> std::result::Result<(), String> {
        self.ask(Wish::Park)
    }

    /// Sets how fast the motor turns, from 1 to [`Protocol::speeds`].
    pub fn set_speed(&self, step: u8) -> std::result::Result<(), String> {
        match self.protocol.speeds() {
            0 => Err("The speed of this rotator cannot be set from here".into()),
            most if !(1..=most).contains(&step) => {
                Err(format!("The speed of this rotator goes from 1 to {most}"))
            }
            _ => self.ask_extra(Extra::Speed(step)),
        }
    }

    /// Sends something as it is typed, for example to calibrate. What comes back is in the [`Self::log`]. The end that
    /// the protocol wants is added. For the controllers of SPID it is bytes such as "57 00 1f 20".
    pub fn send(&self, text: &str) -> std::result::Result<(), String> {
        let bytes = self.protocol.typed(text)?;
        self.ask_extra(Extra::Raw {
            bytes,
            to_second: false,
        })
    }

    /// The same for the second controller, which turns the elevation.
    pub fn send_to_elevation(&self, text: &str) -> std::result::Result<(), String> {
        if !self.has_second {
            return Err("The elevation has no controller of its own".into());
        }
        let bytes = self.protocol.typed(text)?;
        self.ask_extra(Extra::Raw {
            bytes,
            to_second: true,
        })
    }

    /// What was sent and received, the oldest first. It goes on when a lost connection is back.
    pub fn log(&self) -> Vec<Entry> {
        self.log.entries()
    }

    pub fn clear_log(&self) {
        self.log.clear();
    }

    /// What the controller did not want to do since the last call.
    pub fn take_rejected(&self) -> Option<String> {
        lock(&self.state).rejected.take()
    }

    /// Ends the connection after the last command was sent, but does not wait long.
    pub fn close(self) {
        self.stop.store(true, Ordering::Relaxed);
        self.state.1.notify_all();
        let _ = self.ended.recv_timeout(Duration::from_secs(1));
    }
}

impl Drop for Rotor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.state.1.notify_all();
    }
}

/// Opens one connection. The limits are as this controller counts.
fn open_link(
    setup: &Setup,
    address: &str,
    axes: Axes,
    limits: Limits,
    log: Log,
) -> Result<Box<dyn Link>> {
    let both = axes == Axes::Both;
    let line = |usual| Line::open(address, setup.baud, &setup.serial, usual, log.clone());
    let protocol = setup.protocol;
    Ok(match protocol {
        Protocol::Yaesu => Box::new(text::Yaesu::connect(line(None)?, both, false)?),
        Protocol::YaesuSilent => Box::new(text::Yaesu::connect(line(None)?, both, true)?),
        Protocol::EasyComm1 | Protocol::EasyComm2 | Protocol::EasyComm3 => {
            Box::new(text::EasyComm::connect(line(None)?, protocol, axes)?)
        }
        Protocol::Spid => Box::new(spid::Spid::connect(line(Some(SPID_PORT))?, axes)?),
        Protocol::Rot1Prog => Box::new(spid::Rot1Prog::connect(line(None)?)?),
        Protocol::Dcu1 | Protocol::GreenHeron | Protocol::M2Prkx => {
            Box::new(dcu::Dcu::connect(line(None)?, protocol)?)
        }
        Protocol::M2 => Box::new(m2::M2::connect(line(None)?, axes)?),
        Protocol::Prosistel => Box::new(prosistel::Prosistel::connect(line(None)?, axes)?),
        Protocol::Radant => Box::new(radant::Radant::connect(line(None)?, both)?),
        Protocol::YaesuRadio => Box::new(radio::Radio::connect(line(None)?, limits)?),
        Protocol::Rotctld => {
            let log = log.clone();
            Box::new(programs::Rotctld::connect(address, axes, log)?)
        }
        Protocol::PstRotator => {
            let log = log.clone();
            Box::new(programs::PstRotator::connect(address, axes, log)?)
        }
    })
}

fn open(setup: &Setup, log: &Log) -> Result<Joined> {
    setup.limits.check().map_err(Error::Refused)?;
    let second = setup.second_address();
    let serial = |address: &str| setup.protocol.is_program() && is_serial(address);
    if serial(&setup.address) || second.is_some_and(serial) {
        return Err(Error::Refused(
            "This needs the address of a program in the network, not a serial port".into(),
        ));
    }
    if setup.limits.elevation.is_some() && second.is_none() && !setup.protocol.turns_both() {
        return Err(Error::Refused(
            "This controller only turns the direction. The elevation needs the address of a second one".into(),
        ));
    }
    Joined::connect(setup, log)
}

/// Connects again and again until it is stopped or there is no point in it.
fn run(setup: &Setup, state: &State, stop: &AtomicBool, log: &Log) {
    let stopped = || stop.load(Ordering::Relaxed);
    // The same reason every few seconds would bury everything else.
    let mut said = None;
    while !stopped() {
        // What is asked first is where the antenna is.
        log.set_routine(true);
        let opened = open(setup, log);
        log.set_routine(false);
        let error = match opened {
            Ok(mut link) => {
                said = None;
                log.note("Connected");
                serve(&mut link, setup, state, stop, log)
            }
            Err(e) => e,
        };
        if stopped() {
            return;
        }
        let mut shared = lock(state);
        (shared.wish, shared.extras) = (None, VecDeque::new());
        let (connection, again) = match error {
            Error::Refused(reason) => (Connection::Refused(reason), false),
            Error::Lost(reason) => (Connection::Retrying(reason), true),
            Error::Rejected => (
                Connection::Retrying("the controller does not tell where it is".into()),
                true,
            ),
        };
        let note = match &connection {
            Connection::Refused(reason) => format!("Not possible: {reason}"),
            Connection::Retrying(reason) => format!("No connection: {reason}"),
            _ => String::new(),
        };
        if said.as_ref() != Some(&note) {
            log.note(&note);
            said = Some(note);
        }
        shared.status = Status {
            connection,
            ..Default::default()
        };
        if !again {
            return;
        }
        let end = Instant::now() + PAUSE;
        while !stopped() && Instant::now() < end {
            shared = match state.1.wait_timeout(shared, Duration::from_millis(100)) {
                Ok(woken) => woken.0,
                Err(e) => e.into_inner().0,
            };
        }
    }
}

/// Keeps the state up to date and does what is asked for, until something fails.
fn serve(link: &mut Joined, setup: &Setup, state: &State, stop: &AtomicBool, log: &Log) -> Error {
    let limits = &setup.limits;
    let mut next = Instant::now();
    // Where it was when it last moved, and when that was.
    let mut moved: Option<(Aim, Instant)> = None;
    let mut before: Option<Aim> = None;
    loop {
        let wish = lock(state).wish.take();
        if let Some(wish) = wish {
            let (what, done) = match wish {
                Wish::Turn(aim) => (
                    format!("turn to {:.0}°", aim.azimuth.rem_euclid(360.0)),
                    link.turn(aim),
                ),
                Wish::Stop => ("stop".into(), link.stop()),
                Wish::Park => ("park by itself".into(), link.park()),
            };
            match done {
                Ok(()) => {
                    // It needs a moment until it moves.
                    if let (Wish::Turn(aim), Some(now)) = (wish, before)
                        && !aim.is_near(&now, 1.0)
                    {
                        moved = Some((now, Instant::now()));
                    }
                }
                Err(Error::Rejected) => {
                    let mut shared = lock(state);
                    shared.rejected = Some(format!("The rotator does not {what}"));
                    if shared.wish.is_none() {
                        shared.status.target = None;
                    }
                }
                Err(e) => return e,
            }
        }
        let extra = lock(state).extras.pop_front();
        if let Some(extra) = extra {
            let done = match &extra {
                Extra::Speed(step) => link.set_speed(*step),
                Extra::Raw { bytes, to_second } => link.raw(bytes, *to_second),
            };
            match done {
                Ok(()) => {}
                Err(Error::Rejected) => {
                    let what = match extra {
                        Extra::Speed(_) => "set its speed",
                        Extra::Raw { .. } => "take typed commands",
                    };
                    lock(state).rejected = Some(format!("The rotator does not {what}"));
                }
                Err(e) => return e,
            }
        }
        if stop.load(Ordering::Relaxed) {
            return lost("stopped");
        }
        if wish.is_some() || Instant::now() >= next {
            log.set_routine(true);
            let read = link.read();
            log.set_routine(false);
            let reading = match read {
                Ok(reading) => reading,
                Err(e) => return e,
            };
            let now = Instant::now();
            next = now
                + match link.is_steered() {
                    true => STEERED,
                    false => setup.poll.max(QUICKEST),
                };
            let position = reading.as_ref().map(|r| Aim {
                azimuth: limits.counted(r.azimuth, before.map(|b| b.azimuth)),
                elevation: r.elevation,
            });
            if let Some(position) = position {
                match &mut moved {
                    Some((place, _)) if position.is_near(place, STILL) => {}
                    // The first look says nothing about movement.
                    None => moved = Some((position, now - STANDS)),
                    Some(other) => *other = (position, now),
                }
                before = Some(position);
            }
            let status = &mut lock(state).status;
            status.connection = Connection::Connected;
            status.position = position;
            status.moving = position.is_some() && moved.is_some_and(|m| m.1 + STANDS > now);
            status.fault = reading.and_then(|r| r.fault);
        }
        let shared = lock(state);
        if shared.wish.is_none() && shared.extras.is_empty() && !stop.load(Ordering::Relaxed) {
            drop(state.1.wait_timeout(shared, Duration::from_millis(50)));
        }
    }
}
