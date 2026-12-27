// SPDX-License-Identifier: MPL-2.0

//! Turns the antenna.
//!
//! A [`Rotor`] is connected to the controller of a rotator, on a serial port or in the network, or to a program that knows
//! others: rotctld of Hamlib and PstRotator. [`Route`] finds the way through the pass of a satellite, around the stop of
//! the rotator and over the top.
//!
//! Nothing turns by itself: neither when it is connected, nor when a lost connection is back.

mod limits;
mod line;
mod log;
mod programs;
mod route;
mod server;
mod spid;
mod text;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub use limits::{Aim, Limits};
pub use line::{Parity, Serial, is_serial, serial_ports};
pub use log::{Class, Entry};
pub use programs::{PST_PORT, ROTCTLD_PORT};
pub use route::{Route, Sight, Way};
pub use server::{Order, Seen, Server, Speaks};
pub use spid::PORT as SPID_PORT;

use line::Line;

/// Time between two looks at the rotator.
pub const POLL: Duration = Duration::from_millis(500);
/// Time until a lost connection is tried again.
const PAUSE: Duration = Duration::from_secs(4);
/// A rotator that has not moved for this long stands.
const STANDS: Duration = Duration::from_millis(1800);
/// Less than this is no movement, in degrees.
const STILL: f64 = 0.4;

/// What a controller understands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Protocol {
    /// GS-232A and GS-232B of Yaesu, and the many that imitate them.
    Yaesu,
    /// One line with everything, never an answer.
    EasyComm1,
    EasyComm2,
    /// With the commands of the SatNOGS rotators.
    EasyComm3,
    /// Rot2Prog and MD-01.
    Spid,
    Rotctld,
    PstRotator,
}

impl Protocol {
    pub const ALL: [Self; 7] = [
        Self::Yaesu,
        Self::EasyComm1,
        Self::EasyComm2,
        Self::EasyComm3,
        Self::Spid,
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
            Self::EasyComm3 => 19_200,
            _ => 9600,
        }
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
    /// The controller of the elevation, if it is another one, on a port of its own.
    pub elevation_address: Option<String>,
    /// What the controller says is this much less than the compass direction and the real elevation, in degrees.
    /// A controller whose 0 is in the south has 180.
    pub offset: (f64, f64),
    /// Time between two looks at the rotator.
    pub poll: Duration,
    /// How fast the motors are, in degrees a second.
    pub speed: (f64, f64),
}

impl Setup {
    /// With everything as it usually is.
    pub fn new(protocol: Protocol, address: impl Into<String>, limits: Limits) -> Self {
        Self {
            protocol,
            address: address.into(),
            baud: protocol.usual_baud(),
            limits,
            serial: Serial::default(),
            elevation_address: None,
            offset: (0.0, 0.0),
            poll: POLL,
            speed: (3.0, 2.0),
        }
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

/// A connection to a controller.
trait Link {
    /// `None` if it does not tell where it is.
    fn read(&mut self) -> Result<Option<Reading>>;
    fn turn(&mut self, to: Aim) -> Result<()>;
    fn stop(&mut self) -> Result<()>;
    /// Goes to the place that is set in the controller itself, if there is one.
    fn park(&mut self) -> Result<()>;
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Wish {
    Turn(Aim),
    Stop,
    Park,
}

#[derive(Default)]
struct Shared {
    status: Status,
    /// Only the last of several quick ones matters.
    wish: Option<Wish>,
    rejected: Option<String>,
}

type State = Arc<(Mutex<Shared>, Condvar)>;

fn lock(state: &State) -> MutexGuard<'_, Shared> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// A rotator, connected in a thread of its own until this is dropped.
pub struct Rotor {
    state: State,
    stop: Arc<AtomicBool>,
    ended: Receiver<()>,
    limits: Limits,
}

impl Rotor {
    pub fn connect(setup: Setup) -> Self {
        let (state, stop) = (State::default(), Arc::new(AtomicBool::new(false)));
        let (end, ended) = channel::<()>();
        let (shared, stopped, limits) = (state.clone(), stop.clone(), setup.limits);
        std::thread::spawn(move || {
            run(&setup, &shared, &stopped);
            drop(end);
        });
        Self {
            state,
            stop,
            ended,
            limits,
        }
    }

    pub fn status(&self) -> Status {
        lock(&self.state).status.clone()
    }

    fn ask(&self, wish: Wish) -> std::result::Result<(), String> {
        let mut shared = lock(&self.state);
        // A rotator that is not there would otherwise begin to turn when it is switched on much later.
        if shared.status.connection != Connection::Connected {
            return Err("The rotator is not connected".into());
        }
        shared.status.target = match wish {
            Wish::Turn(aim) => Some(aim),
            Wish::Stop | Wish::Park => None,
        };
        shared.wish = Some(wish);
        self.state.1.notify_all();
        Ok(())
    }

    /// Turns to a direction on the shortest way that the limits allow, and returns where that is.
    pub fn turn(&self, azimuth: f64, elevation: Option<f64>) -> std::result::Result<Aim, String> {
        let from = {
            let status = &lock(&self.state).status;
            status.position.or(status.target)
        };
        let aim = self.limits.aim(azimuth, elevation, from)?;
        self.ask(Wish::Turn(aim))?;
        Ok(aim)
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

    /// Sends something as it is typed, for example to calibrate. What comes back is in the [`Self::log`].
    pub fn send(&self, _text: &str) -> std::result::Result<(), String> {
        Err("This rotator takes no commands".into())
    }

    /// What was sent and received, the oldest first.
    pub fn log(&self) -> Vec<Entry> {
        Vec::new()
    }

    pub fn clear_log(&self) {}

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

fn open(setup: &Setup) -> Result<Box<dyn Link>> {
    setup.limits.check().map_err(Error::Refused)?;
    let elevation = setup.limits.elevation.is_some();
    let address = setup.address.as_str();
    if setup.protocol.is_program() && is_serial(address) {
        return Err(Error::Refused(
            "This needs the address of a program in the network, not a serial port".into(),
        ));
    }
    let line = |usual| Line::open(address, setup.baud, usual);
    Ok(match setup.protocol {
        Protocol::Yaesu => Box::new(text::Yaesu::connect(line(None)?, elevation)?),
        Protocol::EasyComm1 | Protocol::EasyComm2 | Protocol::EasyComm3 => Box::new(
            text::EasyComm::connect(line(None)?, setup.protocol, elevation)?,
        ),
        Protocol::Spid => Box::new(spid::Spid::connect(line(Some(SPID_PORT))?, elevation)?),
        Protocol::Rotctld => Box::new(programs::Rotctld::connect(address, elevation)?),
        Protocol::PstRotator => Box::new(programs::PstRotator::connect(address, elevation)?),
    })
}

/// Connects again and again until it is stopped or there is no point in it.
fn run(setup: &Setup, state: &State, stop: &AtomicBool) {
    let stopped = || stop.load(Ordering::Relaxed);
    while !stopped() {
        let error = match open(setup) {
            Ok(mut link) => serve(link.as_mut(), &setup.limits, state, stop),
            Err(e) => e,
        };
        let mut shared = lock(state);
        shared.wish = None;
        let (connection, again) = match error {
            Error::Refused(reason) => (Connection::Refused(reason), false),
            Error::Lost(reason) => (Connection::Retrying(reason), true),
            Error::Rejected => (
                Connection::Retrying("the controller does not tell where it is".into()),
                true,
            ),
        };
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
fn serve(link: &mut dyn Link, limits: &Limits, state: &State, stop: &AtomicBool) -> Error {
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
        if stop.load(Ordering::Relaxed) {
            return lost("stopped");
        }
        if wish.is_some() || Instant::now() >= next {
            let reading = match link.read() {
                Ok(reading) => reading,
                Err(e) => return e,
            };
            let now = Instant::now();
            next = now + POLL;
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
        if shared.wish.is_none() && !stop.load(Ordering::Relaxed) {
            drop(state.1.wait_timeout(shared, Duration::from_millis(50)));
        }
    }
}
