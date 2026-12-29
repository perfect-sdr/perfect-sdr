// SPDX-License-Identifier: MPL-2.0

//! Controls a transceiver beside the computer: its frequencies and mode, everything it lets a program change, and the
//! key.
//!
//! The ways to it are its own commands over a serial port or the network, as the files in `radios/` describe them, the
//! network port of newer Icom radios, and three programs that know radios themselves: rigctld of Hamlib, flrig and
//! OmniRig. Those stay programs of their own that are only spoken to.
//!
//! # Transmitting
//!
//! Nothing here makes a radio transmit before [`Rig::allow_sending`] was called, which nobody does for the user. After
//! that a radio that was keyed is let go again when the program ends the connection, does not call [`Rig::status`] for
//! a few seconds, or transmits for longer than [`Rig::set_longest`] allows. If the connection was lost meanwhile,
//! letting go is the first thing that happens when it is back.

mod cable;
mod definition;
mod far;
mod find;
mod flrig;
mod icom;
mod keyline;
mod link;
mod menu;
mod notation;
mod omnirig;
mod pattern;
mod pretend;
mod rigctld;
mod scope;
mod scripted;
pub mod shack;
mod trace;
mod tuning;
mod winkey;
mod wire;
pub mod workshop;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub use cable::Cable;
pub use definition::{
    Control, Definition, Kind, Protocol, definition, definitions, definitions_in, like,
};
pub use far::{Far, Teller};
pub use find::{Found, Progress, Search, Tried};
pub use flrig::PORT as FLRIG_PORT;
pub use icom::PORT as ICOM_PORT;
pub use keyline::{
    CwLine, Fsk, FskPin, KeyClock, KeyLine, KeyerStatus, LinePort, Lines, MorseStyle, Switch,
    fit_fsk, fit_morse,
};
use link::Link;
pub use link::Portrait;
pub use menu::MenuItem;
pub use rigctld::PORT as RIGCTLD_PORT;
pub use scope::Sweep;
use scripted::{Manner, Scripted};
use trace::Trace;
pub use trace::Traced;
pub use tuning::Tuning;
pub use winkey::{Output, Paddle, WinKeyer, WinKeyerPlace, WinKeyerSettings};
pub use wire::{Line, serial_ports};
use wire::{Serial, Setting, Tcp, Wire};

/// Time until a lost connection is tried again.
const PAUSE: Duration = Duration::from_secs(4);
/// A value the radio does not tell is asked for again after this, because it may depend on the mode. The next time it
/// takes four times as long.
const LATER: Duration = Duration::from_secs(20);
/// Without a sign of life of the program for this long the radio is let go.
const ALIVE: Duration = Duration::from_secs(5);
/// For radios that stop by themselves unless they are keyed again and again.
const AGAIN: Duration = Duration::from_secs(2);
/// How long the radio may transmit in one go, unless something else is chosen.
pub const LONGEST: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Lsb,
    Usb,
    Cw,
    Am,
    Fm,
    Wfm,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Lsb => "LSB",
            Mode::Usb => "USB",
            Mode::Cw => "CW",
            Mode::Am => "AM",
            Mode::Fm => "FM",
            Mode::Wfm => "WFM",
        }
    }
}

/// The mode a radio is in. Radios have more than a receiver needs, for example USB for data.
#[derive(Clone, PartialEq, Debug)]
pub struct RadioMode {
    /// As the radio or the program in between calls it.
    pub name: String,
    /// With which mode a receiver hears the same, if there is one.
    pub like: Option<Mode>,
}

/// Where the transceiver is.
#[derive(Clone, PartialEq, Debug)]
pub enum Address {
    /// `host` or `host:port` of a rigctld.
    Rigctld(String),
    /// `host` or `host:port` of an Icom radio, and the user that is set up in its menu.
    Icom {
        host: String,
        user: String,
        password: String,
    },
    /// A radio that is spoken to directly, as its file says.
    Radio {
        radio: Arc<Definition>,
        place: Place,
        /// On the CI-V bus, if somebody has changed it.
        civ: Option<u8>,
    },
    /// `host` or `host:port` of flrig.
    Flrig(String),
    /// Radio 1 or 2 of OmniRig, on Windows.
    OmniRig(u8),
    /// A made-up radio with the controls of this one, for trying everything without a radio.
    Pretend(Arc<Definition>),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    /// The name of a serial port. Without a speed the usual ones of the radio are tried.
    Serial { port: String, baud: Option<u32> },
    /// `host:port` of a serial port that is offered on the network, or of the radio itself.
    Network {
        host: String,
        user: String,
        password: String,
    },
}

/// What keys the radio.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Keying {
    /// The same connection as everything else.
    #[default]
    Command,
    /// A wire of a serial port, without a name the one the radio is connected to.
    Wire { line: Line, port: Option<String> },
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
    /// What the radio calls itself, if it does.
    pub name: Option<String>,
    /// In Hz.
    pub frequency: Option<f64>,
    pub mode: Option<RadioMode>,
    /// Strength of the signal in dB above S9.
    pub level: Option<f32>,
    /// How often the signal was measured since it was connected.
    pub rounds: u64,
    /// False while something was asked for that the values above do not show yet.
    pub settled: bool,
    /// The radio transmits, no matter who has keyed it.
    pub sending: bool,
    /// It was keyed by this program.
    pub keyed: bool,
    /// How much of a Morse text is left.
    pub morse_left: usize,
    /// Of its controls, by name, as far as it tells them.
    pub values: BTreeMap<String, f64>,
    /// What it can do.
    pub portrait: Arc<Portrait>,
}

/// Why something did not work.
#[derive(Clone, PartialEq, Debug)]
enum Error {
    /// The radio does not do this, but everything else goes on.
    Rejected,
    /// The connection is gone.
    Lost(String),
    /// Trying again will not help.
    Refused(String),
}

type Result<T> = std::result::Result<T, Error>;
/// For whoever uses this crate, with the reason in words.
pub type Said<T> = std::result::Result<T, String>;

fn lost(e: impl std::fmt::Display) -> Error {
    Error::Lost(e.to_string())
}

/// Tells a connection that nobody needs it any more.
#[derive(Clone, Default)]
struct Stop(Arc<AtomicBool>);

impl Stop {
    fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Ends whatever is waiting.
    fn check(&self) -> Result<()> {
        if self.is_set() {
            return Err(lost("stopped"));
        }
        Ok(())
    }
}

/// Something the radio shall do.
enum Order {
    Frequency(f64),
    Mode(String),
    Set(String, f64),
    Key {
        on: bool,
        sound: bool,
    },
    Morse(String),
    StopMorse,
    Raw(String, Sender<Said<String>>),
    Spectrum(bool),
    /// Reads a setting of the menu, or changes it.
    Menu(u32, Option<String>, Sender<Said<String>>),
}

impl Order {
    /// Whether a later order makes this one pointless.
    fn is_replaced_by(&self, later: &Order) -> bool {
        match (self, later) {
            (Order::Frequency(_), Order::Frequency(_)) | (Order::Mode(_), Order::Mode(_)) => true,
            // Actions count each time.
            (Order::Set(a, _), Order::Set(b, _)) => {
                a == b
                    && !matches!(
                        a.as_str(),
                        "swap" | "equal" | "band_up" | "band_down" | "memory_up" | "memory_down"
                    )
            }
            (Order::Key { .. } | Order::Morse(_), Order::Key { on: false, .. }) => true,
            (Order::Morse(_), Order::StopMorse) => true,
            _ => false,
        }
    }
}

struct Shared {
    status: Status,
    orders: VecDeque<Order>,
    rejected: Option<String>,
    allowed: bool,
    longest: Duration,
    /// When the program has last looked at the status.
    alive: Instant,
    sweep: Option<Sweep>,
    sub_sweep: Option<Sweep>,
    /// The radio is not asked anything by itself.
    paused: bool,
    /// It shall be switched on when the next connection is tried.
    wake: bool,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            status: Status::default(),
            orders: VecDeque::new(),
            rejected: None,
            allowed: false,
            longest: LONGEST,
            alive: Instant::now(),
            sweep: None,
            sub_sweep: None,
            paused: false,
            wake: false,
        }
    }
}

type State = Arc<(Mutex<Shared>, Condvar)>;

fn lock(state: &State) -> MutexGuard<'_, Shared> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// A transceiver, connected in a thread of its own until this is dropped.
pub struct Rig {
    state: State,
    stop: Stop,
    ended: Receiver<()>,
    trace: Trace,
    cable: Option<Arc<Cable>>,
}

const NOT_ALLOWED: &str = "Transmitting is not switched on";
const NOT_CONNECTED: &str = "The transceiver is not connected";

impl Rig {
    pub fn connect(address: Address) -> Self {
        Self::connect_keyed_by(address, Keying::Command)
    }

    pub fn connect_keyed_by(address: Address, keying: Keying) -> Self {
        Self::connect_tuned(address, keying, Tuning::default())
    }

    /// With settings of ones own for the port and the questions.
    pub fn connect_tuned(address: Address, keying: Keying, tuning: Tuning) -> Self {
        let tuning = tuning.sane();
        let (state, stop) = (State::default(), Stop::default());
        let (end, ended) = channel::<()>();
        let (shared, stopped) = (state.clone(), stop.clone());
        let trace = Trace::default();
        let traced = trace.clone();
        let cable = match &address {
            Address::Radio { radio, .. } => radio.sound.clone().map(|s| Arc::new(Cable::new(s))),
            _ => None,
        };
        let sound = cable.clone();
        std::thread::spawn(move || {
            traced.follow();
            run(&address, &keying, &tuning, &sound, &shared, &stopped);
            drop(end);
        });
        Self {
            state,
            stop,
            ended,
            trace,
            cable,
        }
    }

    /// The sound of a radio that sends it over the same cable as its commands.
    pub fn cable(&self) -> Option<Arc<Cable>> {
        self.cable.clone()
    }

    /// Has to be called again and again while the radio transmits. It is let go when nobody does.
    pub fn status(&self) -> Status {
        let mut shared = lock(&self.state);
        shared.alive = Instant::now();
        shared.status.clone()
    }

    /// Asks for a frequency in Hz. Only the last of several quick changes reaches the radio.
    pub fn set_frequency(&self, hz: f64) {
        let _ = self.order(Order::Frequency(hz.round()));
    }

    pub fn set_mode(&self, mode: Mode) {
        let _ = self.order(Order::Mode(mode.name().into()));
    }

    /// Asks for one of the modes in the portrait, by its name.
    pub fn set_mode_named(&self, name: &str) {
        let _ = self.order(Order::Mode(name.into()));
    }

    /// Changes one of its controls, or does what it stands for.
    pub fn set(&self, name: &str, value: f64) -> Said<()> {
        let portrait = lock(&self.state).status.portrait.clone();
        let control = portrait.controls.iter().find(|c| c.name == name);
        let control = control.ok_or(format!("This transceiver has no \"{name}\""))?;
        if !control.settable {
            return Err(format!("{} can only be read", control.label));
        }
        let possible = match &control.kind {
            Kind::Level { low, high, .. } => (*low..=*high).contains(&value),
            Kind::Choice(all) => value.fract() == 0.0 && (0.0..all.len() as f64).contains(&value),
            Kind::Switch => value == 0.0 || value == 1.0,
            Kind::Frequency => (1e3..=1e12).contains(&value),
            Kind::Action | Kind::Meter { .. } => true,
        };
        if !possible {
            return Err(format!("{} cannot be {value}", control.label));
        }
        self.order(Order::Set(name.into(), value))
    }

    /// Leaves the radio alone, for example while another program on the same cable talks to it. It still does what it is
    /// told. While it transmits because of this program it is asked nevertheless.
    pub fn pause(&self, paused: bool) {
        lock(&self.state).paused = paused;
        self.state.1.notify_all();
    }

    /// Switches a radio on that is asleep and keeps its port alive. The connection follows as soon as it has started,
    /// which can take several seconds. Does nothing for a radio without a control of the name "power_on".
    pub fn switch_on(&self) {
        let mut shared = lock(&self.state);
        shared.wake = shared.status.connection != Connection::Connected;
        self.state.1.notify_all();
    }

    /// Whether the user lets this program make the radio transmit. It never does before.
    pub fn allow_sending(&self, allowed: bool) {
        lock(&self.state).allowed = allowed;
        self.state.1.notify_all();
    }

    /// How long it may transmit in one go.
    pub fn set_longest(&self, time: Duration) {
        lock(&self.state).longest = time;
    }

    /// Keys the radio or lets it go. With `sound` it takes the sound of the computer instead of its microphone, if it
    /// knows the difference.
    pub fn key(&self, on: bool, sound: bool) -> Said<()> {
        if on {
            self.may_send()?;
        }
        self.order(Order::Key { on, sound })
    }

    /// Lets the radio send this text in Morse code. More can be added while it sends.
    pub fn send_morse(&self, text: &str) -> Said<()> {
        self.may_send()?;
        if !lock(&self.state).status.portrait.morse {
            return Err("This transceiver cannot send Morse code by itself".into());
        }
        self.order(Order::Morse(text.into()))
    }

    /// Lets the radio go and forgets what is left of a Morse text.
    pub fn stop_sending(&self) {
        let _ = self.order(Order::StopMorse);
        let _ = self.order(Order::Key {
            on: false,
            sound: false,
        });
    }

    /// Sends a command as the manual of the radio has it. The answer comes a little later.
    pub fn raw(&self, command: &str) -> Receiver<Said<String>> {
        let (answer, receiver) = channel();
        if let Err(e) = self.order(Order::Raw(command.into(), answer.clone())) {
            let _ = answer.send(Err(e));
        }
        receiver
    }

    /// Whether to remember what goes to the radio and comes back. Switched off it is forgotten.
    pub fn watch(&self, on: bool) {
        self.trace.switch(on);
    }

    /// What was remembered, the oldest first. Without any login.
    pub fn trace(&self) -> Vec<Traced> {
        self.trace.all()
    }

    /// Asks the radio for the spectrum it shows itself, see [`Rig::take_sweep`].
    pub fn show_spectrum(&self, on: bool) -> Said<()> {
        self.order(Order::Spectrum(on))
    }

    /// The newest line of its spectrum since the last call.
    pub fn take_sweep(&self) -> Option<Sweep> {
        lock(&self.state).sweep.take()
    }

    /// The same of its second receiver, see [`Portrait::sub_spectrum`].
    pub fn take_sub_sweep(&self) -> Option<Sweep> {
        lock(&self.state).sub_sweep.take()
    }

    /// Asks for a setting of its menu by the number in its manual, see [`Portrait::menu`] and
    /// [`Definition::menu_items`]. The answer comes a little later: text, or bytes in hexadecimal digits for a radio
    /// that speaks in bytes.
    pub fn read_menu(&self, number: u32) -> Receiver<Said<String>> {
        self.menu(number, None)
    }

    /// Changes a setting of its menu. The value is written as `read_menu` gives it.
    pub fn write_menu(&self, number: u32, value: &str) -> Receiver<Said<String>> {
        self.menu(number, Some(value.into()))
    }

    fn menu(&self, number: u32, value: Option<String>) -> Receiver<Said<String>> {
        let (answer, receiver) = channel();
        if let Err(e) = self.order(Order::Menu(number, value, answer.clone())) {
            let _ = answer.send(Err(e));
        }
        receiver
    }

    fn may_send(&self) -> Said<()> {
        let shared = lock(&self.state);
        match (&shared.status.connection, shared.allowed) {
            (_, false) => Err(NOT_ALLOWED.into()),
            (Connection::Connected, true) => Ok(()),
            _ => Err(NOT_CONNECTED.into()),
        }
    }

    fn order(&self, order: Order) -> Said<()> {
        let mut shared = lock(&self.state);
        // A radio that is not there would otherwise jump when it is switched on much later.
        if shared.status.connection != Connection::Connected {
            return Err(NOT_CONNECTED.into());
        }
        shared.orders.retain(|o| !o.is_replaced_by(&order));
        if let Order::Morse(text) = &order {
            shared.status.morse_left += text.len();
        }
        match order {
            // Nothing is more urgent.
            Order::Key { on: false, .. } | Order::StopMorse => shared.orders.push_front(order),
            // Some radios shift the frequency when the mode changes.
            Order::Mode(_) => {
                let at = shared
                    .orders
                    .iter()
                    .position(|o| matches!(o, Order::Frequency(_)));
                let at = at.unwrap_or(shared.orders.len());
                shared.orders.insert(at, order);
            }
            _ => shared.orders.push_back(order),
        }
        shared.status.settled = false;
        self.state.1.notify_all();
        Ok(())
    }

    /// What the radio did not want to do since the last call, or why it stopped transmitting.
    pub fn take_rejected(&self) -> Option<String> {
        lock(&self.state).rejected.take()
    }

    /// Ends the connection and waits until the radio knows, but not long. An Icom keeps others out for a while if
    /// nobody told it.
    pub fn close(self) {
        self.stop.0.store(true, Ordering::Relaxed);
        self.state.1.notify_all();
        let _ = self.ended.recv_timeout(Duration::from_millis(1500));
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.stop.0.store(true, Ordering::Relaxed);
        self.state.1.notify_all();
    }
}

fn open(
    address: &Address,
    tuning: &Tuning,
    cable: &Option<Arc<Cable>>,
    wake: bool,
    stop: &Stop,
) -> Result<Box<dyn Link>> {
    let manner = |lan: bool, baud: u32| Manner {
        lan,
        wake: wake.then_some(baud),
        tuning: tuning.clone(),
        cable: cable.clone(),
    };
    Ok(match address {
        Address::Rigctld(host) => Box::new(rigctld::Rigctld::connect(host)?),
        Address::Flrig(host) => Box::new(flrig::Flrig::connect(host)?),
        Address::OmniRig(number) => Box::new(omnirig::OmniRig::connect(*number)?),
        Address::Pretend(radio) => Box::new(pretend::Pretend::new(radio.clone())),
        Address::Icom {
            host,
            user,
            password,
        } => {
            let wire = icom::Icom::connect(host, user, password, stop)?;
            let (name, civ) = wire.radio();
            let name = Some(name.to_string()).filter(|n| !n.is_empty());
            let known = definitions()
                .iter()
                .find(|d| d.maker == "Icom" && d.protocol == Protocol::Civ && d.address == civ);
            // Every Icom with a network port is one of the newer ones.
            let radio = known.cloned().or_else(|| definition("icom-modern"));
            let radio = radio.ok_or_else(|| lost("this Icom is not known"))?;
            Box::new(Scripted::connect(
                radio,
                Box::new(wire),
                name,
                Some(civ),
                manner(true, 0),
                stop,
            )?)
        }
        Address::Radio { radio, place, civ } => match place {
            Place::Serial { port, baud } => {
                let bauds = match baud {
                    Some(baud) => vec![*baud],
                    None if radio.baud.is_empty() => vec![9600],
                    None => radio.baud.clone(),
                };
                let mut last = lost("no speed is known for this radio");
                for baud in bauds {
                    let setting = Setting {
                        baud,
                        two_stop_bits: radio.two_stop_bits,
                        flow: tuning.flow.unwrap_or(radio.flow),
                        ready: tuning.rts.unwrap_or(radio.ready),
                        dtr: tuning.dtr.unwrap_or(radio.dtr),
                    };
                    let wire = Box::new(Serial::open(port, setting)?);
                    let radio = radio.clone();
                    match Scripted::connect(radio, wire, None, *civ, manner(false, baud), stop) {
                        Ok(link) => return Ok(Box::new(link)),
                        Err(e) => last = e,
                    }
                    stop.check()?;
                }
                return Err(last);
            }
            Place::Network {
                host,
                user,
                password,
            } => {
                let own = radio.port.is_some() && radio.login && !user.is_empty();
                let wire: Box<dyn Wire> = match radio.port {
                    Some(usual) => {
                        let (host, port) = host_and_port(host, usual)?;
                        match own {
                            true => Box::new(Tcp::login(&host, port, user, password, stop)?),
                            false => Box::new(Tcp::connect(&host, port)?),
                        }
                    }
                    None => {
                        let (host, port) = host_and_port(host, 0)?;
                        Box::new(Tcp::connect(&host, port)?)
                    }
                };
                let usual = radio.baud.first().copied().unwrap_or(9600);
                let manner = manner(own, usual);
                Box::new(Scripted::connect(
                    radio.clone(),
                    wire,
                    None,
                    *civ,
                    manner,
                    stop,
                )?)
            }
        },
    })
}

/// A serial port whose only task is to key the radio.
fn open_key(keying: &Keying) -> Result<Option<(Serial, Line)>> {
    let Keying::Wire {
        line,
        port: Some(port),
    } = keying
    else {
        return Ok(None);
    };
    let setting = Setting {
        baud: 9600,
        two_stop_bits: false,
        flow: false,
        ready: false,
        dtr: false,
    };
    Ok(Some((Serial::open(port, setting)?, *line)))
}

/// Connects again and again until it is stopped or there is no point in it.
fn run(
    address: &Address,
    keying: &Keying,
    tuning: &Tuning,
    cable: &Option<Arc<Cable>>,
    state: &State,
    stop: &Stop,
) {
    // The radio may still transmit, because the connection broke at the wrong moment.
    let mut keyed = false;
    while !stop.is_set() {
        let wake = std::mem::take(&mut lock(state).wake);
        let connected =
            open(address, tuning, cable, wake, stop).and_then(|link| Ok((link, open_key(keying)?)));
        let error = match connected {
            Ok((link, own)) => {
                let key = match (own, keying) {
                    (Some((port, line)), _) => Key::Port(port, line),
                    (None, Keying::Wire { line, .. }) => Key::Same(*line),
                    (None, Keying::Command) => Key::Command,
                };
                let mut worker = Worker::new(link, key, keyed, tuning.clone());
                let error = worker.serve(state, stop);
                keyed = !worker.let_go();
                error
            }
            Err(e) => e,
        };
        let mut shared = lock(state);
        for order in std::mem::take(&mut shared.orders) {
            if let Order::Raw(_, answer) | Order::Menu(_, _, answer) = order {
                let _ = answer.send(Err(NOT_CONNECTED.into()));
            }
        }
        (shared.sweep, shared.sub_sweep) = (None, None);
        let (connection, again) = match error {
            Error::Refused(reason) => (Connection::Refused(reason), false),
            Error::Lost(reason) => (Connection::Retrying(reason), true),
            Error::Rejected => (
                Connection::Retrying("the radio does not tell its frequency".into()),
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
        while !stop.is_set() && !shared.wake && Instant::now() < end {
            let wait = Duration::from_millis(100);
            shared = match state.1.wait_timeout(shared, wait) {
                Ok(woken) => woken.0,
                Err(e) => e.into_inner().0,
            };
        }
    }
}

/// What keys the radio, once it is connected.
enum Key {
    Command,
    /// A wire of the port everything else goes through.
    Same(Line),
    Port(Serial, Line),
}

/// The questions of one round.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Frequency,
    Mode,
    Sending,
    Meters,
    Controls,
}

/// Does what is asked for and keeps the status up to date, one small thing after the other, so that the key never waits
/// for long.
struct Worker {
    link: Box<dyn Link>,
    key: Key,
    portrait: Arc<Portrait>,
    step: Step,
    /// When the next round begins.
    next: Instant,
    /// The names of the controls that can be read: those one changes all the time, those one hardly ever does, and
    /// those that were just changed.
    often: Turns,
    seldom: Turns,
    /// How many of the last kind were not asked for yet.
    unseen: usize,
    soon: VecDeque<String>,
    tuning: Tuning,
    /// It tells whether its squelch is open.
    busy: bool,
    /// Only what is asked for, no questions of our own.
    paused: bool,
    /// Values that are not told now: when to ask again, and how long that was.
    later: HashMap<String, (Instant, Duration)>,
    /// Since when the radio is keyed by us, and whether it takes the sound of the computer.
    keyed: Option<(Instant, bool)>,
    /// Since when it may transmit because of a command somebody has typed, or because it tunes the antenna.
    loose: Option<Instant>,
    /// It has to be let go before anything else.
    letting_go: bool,
    renewed: Instant,
    morse: String,
    morse_since: Instant,
    /// When there is room for more, of a radio that does not tell.
    morse_next: Instant,
    /// What is known by now.
    frequency: Option<f64>,
    mode: Option<RadioMode>,
    /// Whether both of them were read since the last order.
    fresh: bool,
    /// Whether one round with the meters is done.
    complete: bool,
    rounds: u64,
    sending: bool,
    values: BTreeMap<String, f64>,
}

/// Names that have their turn one after the other.
struct Turns {
    names: Vec<String>,
    place: usize,
}

impl Turns {
    fn new(names: Vec<String>) -> Self {
        Self { names, place: 0 }
    }

    fn next(&mut self) -> Option<String> {
        let name = self.names.get(self.place % self.names.len().max(1))?;
        self.place = (self.place + 1) % self.names.len();
        Some(name.clone())
    }
}

impl Worker {
    fn new(link: Box<dyn Link>, key: Key, letting_go: bool, tuning: Tuning) -> Self {
        let mut portrait = link.portrait();
        portrait.keys |= !matches!(key, Key::Command);
        let readable = portrait
            .controls
            .iter()
            .filter(|c| {
                let name = c.name.as_str();
                !matches!(c.kind, Kind::Action) && !METERS.contains(&name) && name != "busy"
            })
            .map(|c| c.name.clone());
        let busy = portrait.controls.iter().any(|c| c.name == "busy");
        let (often, seldom) = readable.partition(|n| OFTEN.contains(&n.as_str()));
        let now = Instant::now();
        Self {
            link,
            key,
            portrait: Arc::new(portrait),
            step: Step::Frequency,
            next: now,
            often: Turns::new(often),
            unseen: seldom.len(),
            seldom: Turns::new(seldom),
            soon: VecDeque::new(),
            tuning,
            busy,
            paused: false,
            later: HashMap::new(),
            keyed: None,
            loose: None,
            letting_go,
            renewed: now,
            morse: String::new(),
            morse_since: now,
            morse_next: now,
            frequency: None,
            mode: None,
            fresh: false,
            complete: false,
            rounds: 0,
            sending: false,
            values: BTreeMap::new(),
        }
    }

    /// Goes on until something fails.
    fn serve(&mut self, state: &State, stop: &Stop) -> Error {
        loop {
            if stop.is_set() {
                return lost("stopped");
            }
            if let Err(e) = self.turn(state) {
                return e;
            }
            let shared = lock(state);
            if shared.orders.is_empty() && self.is_idle() && !stop.is_set() {
                drop(state.1.wait_timeout(shared, Duration::from_millis(15)));
            }
        }
    }

    fn is_idle(&self) -> bool {
        let resting = self.step == Step::Frequency && Instant::now() < self.next;
        (resting || self.is_paused()) && !self.letting_go
    }

    /// What has made the radio transmit wants to know when it stops.
    fn is_paused(&self) -> bool {
        self.paused && self.complete && self.keyed.is_none() && self.loose.is_none()
    }

    fn turn(&mut self, state: &State) -> Result<()> {
        self.guard(state)?;
        let order = {
            let mut shared = lock(state);
            self.paused = shared.paused;
            shared.orders.pop_front()
        };
        match order {
            Some(order) => {
                self.obey(order, state)?;
                self.publish(state);
                self.pass_on_sweep(state);
                return Ok(());
            }
            None if !self.is_paused()
                && (self.step != Step::Frequency || Instant::now() >= self.next) =>
            {
                self.look()?;
                self.publish(state);
            }
            None => {}
        }
        self.send_morse(state)?;
        self.link.idle()?;
        self.pass_on_sweep(state);
        Ok(())
    }

    fn pass_on_sweep(&mut self, state: &State) {
        if let Some(sweep) = self.link.sweep() {
            lock(state).sweep = Some(sweep);
        }
        if let Some(sweep) = self.link.sub_sweep() {
            lock(state).sub_sweep = Some(sweep);
        }
    }

    fn publish(&self, state: &State) {
        // The first time everything has to be there.
        let mut shared = lock(state);
        if !self.complete && shared.status.connection != Connection::Connected {
            return;
        }
        let waiting = shared
            .orders
            .iter()
            .map(|o| {
                if let Order::Morse(text) = o {
                    text.len()
                } else {
                    0
                }
            })
            .sum::<usize>();
        shared.status = Status {
            connection: Connection::Connected,
            name: self.portrait.name.clone(),
            frequency: self.frequency,
            mode: self.mode.clone(),
            level: self.values.get("s").map(|s| *s as f32),
            rounds: self.rounds,
            // Something may have been asked for in the meantime.
            settled: self.fresh && shared.orders.is_empty(),
            sending: self.sending || self.keyed.is_some(),
            keyed: self.keyed.is_some(),
            morse_left: self.morse.len() + waiting,
            values: self.values.clone(),
            portrait: self.portrait.clone(),
        };
    }

    /// Lets the radio go when it has to be.
    fn guard(&mut self, state: &State) -> Result<()> {
        let (allowed, longest, alive) = {
            let shared = lock(state);
            (shared.allowed, shared.longest, shared.alive)
        };
        let morse = (!self.morse.is_empty()).then_some(self.morse_since);
        let since = self.keyed.map(|k| k.0).or(morse).or(self.loose);
        let reason = match since {
            None => None,
            Some(_) if !allowed => Some(String::new()),
            Some(since) if since.elapsed() > longest => Some(format!(
                "The transceiver stopped transmitting after {} seconds, the longest time allowed",
                longest.as_secs()
            )),
            Some(_) if alive.elapsed() > ALIVE => Some(String::new()),
            Some(_) => None,
        };
        if let Some(reason) = reason {
            let mut shared = lock(state);
            shared
                .orders
                .retain(|o| !matches!(o, Order::Key { on: true, .. } | Order::Morse(_)));
            if !reason.is_empty() {
                shared.rejected = Some(reason);
            }
            drop(shared);
            self.letting_go = true;
        }
        if self.letting_go {
            self.stop_all()?;
            self.publish(state);
        }
        if let Some((_, sound)) = self.keyed
            && self.portrait.hold
            && self.renewed.elapsed() >= AGAIN
        {
            self.switch(true, sound)?;
            self.renewed = Instant::now();
        }
        Ok(())
    }

    fn switch(&mut self, on: bool, sound: bool) -> Result<()> {
        if self.link.has_sound_to_send() {
            return self.link.key(on, sound);
        }
        match &mut self.key {
            Key::Command => self.link.key(on, sound),
            Key::Same(line) => self.link.line(*line, on),
            Key::Port(port, line) => port.line(*line, on),
        }
    }

    /// Ends the text and lets the radio go.
    fn stop_all(&mut self) -> Result<()> {
        if !self.morse.is_empty() || self.morse_next > Instant::now() {
            self.morse.clear();
            self.morse_next = Instant::now();
            match self.link.stop_morse() {
                Ok(()) | Err(Error::Rejected) => {}
                Err(e) => return Err(e),
            }
        }
        match self.switch(false, false) {
            // One that cannot be keyed cannot be let go either.
            Ok(()) | Err(Error::Rejected) => {}
            Err(e) => return Err(e),
        }
        (self.keyed, self.loose, self.letting_go, self.sending) = (None, None, false, false);
        Ok(())
    }

    /// At the end of a connection. False if the radio might still transmit.
    fn let_go(&mut self) -> bool {
        let needed = self.keyed.is_some()
            || self.loose.is_some()
            || self.letting_go
            || !self.morse.is_empty();
        !needed || self.stop_all().is_ok()
    }

    fn obey(&mut self, order: Order, state: &State) -> Result<()> {
        // Everything may be different afterwards.
        self.fresh = self.is_paused();
        self.step = Step::Frequency;
        self.next = Instant::now();
        let allowed = lock(state).allowed;
        let (what, done) = match order {
            Order::Frequency(hz) => {
                let done = self.link.set_frequency(hz);
                if done.is_ok() && self.fresh {
                    self.frequency = Some(hz);
                }
                (format!("{} MHz", hz / 1e6), done)
            }
            Order::Mode(name) => {
                let done = self.link.set_mode(&name);
                // What the last mode did not have may be there now.
                self.later.retain(|name, _| METERS.contains(&name.as_str()));
                if done.is_ok() && self.fresh {
                    let like = like(&name);
                    self.mode = Some(RadioMode {
                        name: name.clone(),
                        like,
                    });
                }
                (format!("the mode {name}"), done)
            }
            Order::Set(name, value) => {
                let control = self.portrait.controls.iter().find(|c| c.name == name);
                let label = control.map_or(name.clone(), |c| c.label.clone());
                let switches_on =
                    value != 0.0 || matches!(control.map(|c| &c.kind), Some(Kind::Action));
                if switches_on && self.link.sends(&name) && !allowed {
                    lock(state).rejected = Some(format!("{label}: {NOT_ALLOWED}"));
                    return Ok(());
                }
                let done = self.link.set(&name, value);
                if switches_on && self.link.sends(&name) && name != "vox" {
                    self.loose = Some(Instant::now());
                }
                if done.is_ok() && !matches!(control.map(|c| &c.kind), Some(Kind::Action)) {
                    // Until it is read again, and for good if it cannot be read.
                    self.values.insert(name.clone(), value);
                    self.later.remove(&name);
                    self.soon.retain(|n| *n != name);
                    self.soon.push_back(name.clone());
                }
                (format!("\"{label}\""), done)
            }
            Order::Key { on: false, .. } => {
                self.stop_all()?;
                return Ok(());
            }
            Order::Key { on: true, sound } => {
                if !allowed {
                    return Ok(());
                }
                // From now on it may transmit, even if the answer is lost.
                self.letting_go = true;
                let done = self.switch(true, sound);
                self.letting_go = false;
                match &done {
                    Ok(()) => {
                        let since = self.keyed.map_or(Instant::now(), |k| k.0);
                        self.keyed = Some((since, sound));
                        self.renewed = Instant::now();
                    }
                    Err(Error::Rejected) => {}
                    Err(_) => self.letting_go = true,
                }
                ("being keyed".into(), done)
            }
            Order::Morse(text) => {
                if allowed {
                    if self.morse.is_empty() {
                        self.morse_since = Instant::now();
                    }
                    self.morse.push_str(&text);
                }
                return Ok(());
            }
            Order::StopMorse => {
                self.morse.clear();
                self.morse_next = Instant::now();
                ("a stop".into(), self.link.stop_morse())
            }
            Order::Raw(text, answer) => {
                let sends = self.link.raw_sends(&text);
                if sends && allowed {
                    self.loose = Some(Instant::now());
                }
                let result = if sends && !allowed {
                    Err(format!(
                        "This command can make the radio transmit. {NOT_ALLOWED}"
                    ))
                } else {
                    match self.link.raw(&text) {
                        Ok(text) => Ok(text),
                        Err(Error::Rejected) => Err("The transceiver does not accept it".into()),
                        Err(e) => {
                            let _ = answer.send(Err(NOT_CONNECTED.into()));
                            return Err(e);
                        }
                    }
                };
                let _ = answer.send(result);
                return Ok(());
            }
            Order::Menu(number, value, answer) => {
                let result = match &value {
                    None => self.link.menu(number),
                    Some(value) => self.link.set_menu(number, value).map(|()| value.clone()),
                };
                let (told, ended) = match result {
                    Ok(value) => (Ok(value), Ok(())),
                    Err(Error::Rejected) => {
                        (Err("The transceiver does not accept it".into()), Ok(()))
                    }
                    Err(e) => (Err(NOT_CONNECTED.into()), Err(e)),
                };
                let _ = answer.send(told);
                return ended;
            }
            Order::Spectrum(on) => ("a request for its spectrum".into(), self.link.spectrum(on)),
        };
        match done {
            Ok(()) => Ok(()),
            Err(Error::Rejected) => {
                lock(state).rejected = Some(format!("The transceiver does not accept {what}"));
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Hands over the next part of a text when there is room.
    fn send_morse(&mut self, state: &State) -> Result<()> {
        if self.morse.is_empty() || Instant::now() < self.morse_next {
            return Ok(());
        }
        let taken = match self.link.morse(&self.morse) {
            Ok(taken) => taken,
            Err(Error::Rejected) => {
                self.morse.clear();
                lock(state).rejected =
                    Some("The transceiver does not accept the Morse text".into());
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let part: String = self.morse.drain(..taken.min(self.morse.len())).collect();
        let wait = if self.link.morse_is_counted() {
            Duration::from_millis(150)
        } else {
            morse_time(&part, self.values.get("speed").copied().unwrap_or(20.0))
        };
        self.morse_next = Instant::now() + wait;
        self.publish(state);
        Ok(())
    }

    /// Asks the next question of the round.
    fn look(&mut self) -> Result<()> {
        // A radio may not tell one or the other.
        fn soft<T>(answer: Result<Option<T>>) -> Result<Option<T>> {
            match answer {
                Err(Error::Rejected) => Ok(None),
                other => other,
            }
        }
        match self.step {
            Step::Frequency => {
                self.frequency = self.link.frequency()?;
                self.next = Instant::now() + self.tuning.poll.max(self.link.calm());
                self.step = Step::Mode;
            }
            Step::Mode => {
                let mode = soft(self.link.mode())?;
                if mode != self.mode {
                    self.later.retain(|name, _| METERS.contains(&name.as_str()));
                }
                self.mode = mode;
                self.fresh = true;
                self.step = Step::Sending;
            }
            Step::Sending => {
                let sending = soft(self.link.sending())?;
                self.sending = sending.unwrap_or(false);
                // It has had time to begin, and says that it does not transmit any more.
                if sending == Some(false) && self.loose.is_some_and(|t| t.elapsed() > AGAIN) {
                    self.loose = None;
                }
                self.step = Step::Meters;
            }
            Step::Meters => {
                let (now, others) = match self.sending || self.keyed.is_some() {
                    true => (&METERS[1..], &METERS[..1]),
                    false => (&METERS[..1], &METERS[1..]),
                };
                for name in others {
                    if self.link.when(name) != definition::When::Always {
                        self.values.remove(*name);
                    }
                }
                for name in now {
                    self.read(name)?;
                }
                if self.busy {
                    self.read("busy")?;
                }
                self.complete = true;
                self.rounds += 1;
                self.step = Step::Controls;
            }
            Step::Controls => {
                // A few each time, so that all have their turn.
                let mut next = vec![
                    self.soon.pop_front().or_else(|| self.often.next()),
                    self.often.next(),
                    self.seldom.next(),
                ];
                // At the beginning everything should be there soon.
                if self.unseen > 0 {
                    next.extend((0..AT_FIRST).map(|_| self.seldom.next()));
                    self.unseen = self.unseen.saturating_sub(AT_FIRST + 1);
                }
                for name in next.into_iter().flatten() {
                    self.read(&name)?;
                }
                self.step = Step::Frequency;
            }
        }
        Ok(())
    }

    fn read(&mut self, name: &str) -> Result<()> {
        if self.later.get(name).is_some_and(|l| Instant::now() < l.0) {
            return Ok(());
        }
        match self.link.value(name) {
            Ok(Some(mut value)) => {
                self.later.remove(name);
                if name == "s" {
                    value = self.tuning.signal(value);
                }
                self.values.insert(name.into(), value);
            }
            // What was set and cannot be read stays as it was set.
            Ok(None) => {}
            Err(Error::Rejected) => {
                self.values.remove(name);
                let wait = self.later.get(name).map_or(LATER, |l| l.1 * 4);
                self.later
                    .insert(name.into(), (Instant::now() + wait, wait));
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }
}

/// The meters of each round: the signal while it receives, the others while it transmits.
const METERS: &[&str] = &["s", "power_out", "swr", "alc", "comp", "amps"];

/// So many more of the others are asked for in each round until all were.
const AT_FIRST: usize = 4;

/// The controls somebody turns all the time, at the radio or here. They have two of three turns, all others the third.
const OFTEN: &[&str] = &[
    "b",
    "b_mode",
    "sub",
    "split",
    "vfo",
    "band",
    "satellite",
    "main_sub",
    "af",
    "rf",
    "squelch",
    "power",
    "speed",
    "shift",
    "width",
    "low_cut",
    "high_cut",
    "rit",
    "xit",
    "rit_offset",
    "xit_offset",
    "filter",
    "agc",
    "preamp",
    "att",
    "antenna",
    "nb",
    "nr",
    "notch",
    "tuner",
    "scope_span",
    "memory",
];

/// About how long a text takes in Morse code.
fn morse_time(text: &str, speed: f64) -> Duration {
    // PARIS and a gap are 50 dots, about 8 for a letter.
    let dots: f64 = text
        .chars()
        .map(|c| match c {
            ' ' => 4.0,
            c if c.is_ascii_digit() => 17.0,
            c if c.is_ascii_alphabetic() => 9.0,
            _ => 18.0,
        })
        .sum();
    Duration::from_secs_f64(dots * 1.2 / speed.clamp(4.0, 60.0))
}

/// Splits an address into host and port. Without a usual port it has to be given.
fn host_and_port(address: &str, usual: u16) -> Result<(String, u16)> {
    let address = address.trim();
    let wrong = || Error::Refused(format!("\"{address}\" is no address"));
    let (host, port) = match address.rsplit_once(':') {
        // More than one colon without brackets is an IPv6 address without a port.
        Some((host, port)) if !host.contains(':') || host.ends_with(']') => {
            (host, port.parse().map_err(|_| wrong())?)
        }
        _ => (address, usual),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err(wrong());
    }
    if port == 0 {
        return Err(Error::Refused(format!(
            "\"{address}\" needs a port, for example {host}:4000"
        )));
    }
    Ok((host.into(), port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let read = |text| host_and_port(text, 4532).ok();
        assert_eq!(read("shack.local"), Some(("shack.local".into(), 4532)));
        assert_eq!(read(" 10.0.0.2:4533 "), Some(("10.0.0.2".into(), 4533)));
        assert_eq!(read("[::1]:4533"), Some(("::1".into(), 4533)));
        assert_eq!(read("::1"), Some(("::1".into(), 4532)));
        assert_eq!(read("[::1]"), Some(("::1".into(), 4532)));
        for wrong in ["", ":4532", "a:b", "a b", "a:0", "a:99999"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
        assert!(host_and_port("shack.local", 0).is_err());
    }

    #[test]
    fn a_word_takes_as_long_as_it_should() {
        // At 20 words a minute PARIS takes three seconds.
        let time = morse_time("PARIS ", 20.0).as_secs_f64();
        assert!((2.7..3.3).contains(&time), "{time}");
    }

    #[test]
    fn later_orders_replace_earlier_ones() {
        let set = |name: &str| Order::Set(name.into(), 1.0);
        assert!(Order::Frequency(1.0).is_replaced_by(&Order::Frequency(2.0)));
        assert!(set("af").is_replaced_by(&set("af")));
        assert!(!set("af").is_replaced_by(&set("rf")));
        assert!(!set("band_up").is_replaced_by(&set("band_up")));
        let (on, off) = (
            Order::Key {
                on: true,
                sound: false,
            },
            Order::Key {
                on: false,
                sound: false,
            },
        );
        assert!(on.is_replaced_by(&off));
        assert!(!off.is_replaced_by(&on));
    }
}
