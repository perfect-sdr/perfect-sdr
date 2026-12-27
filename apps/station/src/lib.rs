// SPDX-License-Identifier: MPL-2.0

//! A station that can be used from somewhere else: it lets in one app at a time that knows the password, does with its
//! radio what the app wants, and sends the sound and a picture of the band.
//!
//! It transmits only after a person at the station has allowed it, and that has to be done again after each start.

pub mod config;
mod sdr;
mod sending;
mod transceiver;

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use perfect_sdr_engine::SendInfo;
use perfect_sdr_remote::{
    About, Door, Encoder, Message, Mouth, Order, Quality, Report, State, Steer, View, Wanted,
};
use perfect_sdr_tailnet::Tailnet;

use config::Config;
use sdr::Sdr;
use sending::{Desk, Progress};
use transceiver::Transceiver;

pub const VERSION: &str = env!("PERFECT_SDR_VERSION");

/// Time between two looks at everything.
const TURN: Duration = Duration::from_millis(20);
/// The state is told at least so often.
const NEWS: Duration = Duration::from_secs(1);
/// The radio stays on for so long after the app has gone, in case it comes back.
const GRACE: Duration = Duration::from_secs(30);

/// What the station listens with.
trait Radio {
    /// Somebody is there, or nobody any more.
    fn switch(&mut self, on: bool);
    fn want(&mut self, wanted: &Wanted);
    /// `None` until something was wanted.
    fn state(&mut self) -> Option<State>;
    /// The sound since the last time, the level and whether the squelch is open.
    fn hear(&mut self) -> (Vec<f32>, f32, bool);
    /// The pictures of the band since the last time.
    fn views(&mut self) -> Vec<View>;
    /// What it can send with, if it can now.
    fn sender(&mut self) -> Option<SendInfo>;
    /// Begins to send. Whether that is allowed was looked at before.
    fn send(&mut self, order: &Order) -> Result<(), String>;
    /// Sound for that, at 48 kHz.
    fn speak(&mut self, sound: &[f32]);
    fn steer(&mut self, steer: &Steer);
    /// Lets it end after the last sound, or takes the power off at once.
    fn end(&mut self, at_once: bool);
    /// `None` if nothing was sent.
    fn sent(&mut self) -> Option<Progress>;
}

/// Runs in a thread of its own until it is dropped.
pub struct Station {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    tailnet: Option<Tailnet>,
    guest: Arc<Mutex<Option<String>>>,
    may_send: Arc<AtomicBool>,
}

impl Station {
    pub fn start(config: &Config) -> Result<Self, String> {
        config.check()?;
        let about = About {
            name: config.name.clone(),
            version: VERSION.into(),
        };
        let address = SocketAddr::new(config.listen, config.port);
        let door = Door::open(address, &config.password, about, config.findable)
            .map_err(|e| format!("The port {} cannot be used: {e}", config.port))?;
        let address = door.address();
        let tailnet = config.tailnet.clone().map(Tailnet::start).transpose()?;
        if let Some(tailnet) = &tailnet {
            // Its guests come from this computer, so the door does not have to be open to others.
            let near = match address.ip() {
                ip if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
                ip => ip,
            };
            tailnet.share((near, address.port()).into(), config.port);
        }
        let stop = Arc::<AtomicBool>::default();
        let guest = Arc::<Mutex<Option<String>>>::default();
        let (stopped, config) = (stop.clone(), config.clone());
        let told = guest.clone();
        let may_send = Arc::<AtomicBool>::default();
        let allowed = may_send.clone();
        let thread = std::thread::Builder::new()
            .name("station".into())
            .spawn(move || {
                // Some sound cards have to stay in the thread that has opened them.
                let radio: Box<dyn Radio> = match &config.transceiver {
                    Some(transceiver) => Box::new(Transceiver::new(transceiver)),
                    None => Box::new(Sdr::new(&config.radio)),
                };
                run(&door, radio, &stopped, &allowed, |name| {
                    *told.lock().unwrap_or_else(PoisonError::into_inner) = name;
                });
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            address,
            stop,
            thread: Some(thread),
            tailnet,
            guest,
            may_send,
        })
    }

    /// The private network it can also be reached through, if that was chosen.
    pub fn tailnet(&self) -> Option<&Tailnet> {
        self.tailnet.as_ref()
    }

    /// Whether those who use the station may transmit with it. Never at the start: a person at the station has to allow it.
    pub fn allow_sending(&self, allowed: bool) {
        self.may_send.store(allowed, Ordering::Relaxed);
    }

    pub fn allows_sending(&self) -> bool {
        self.may_send.load(Ordering::Relaxed)
    }

    /// The name of the device that uses the station now.
    pub fn guest(&self) -> Option<String> {
        let guest = self.guest.lock().unwrap_or_else(PoisonError::into_inner);
        guest.clone()
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for Station {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The app that uses the station.
struct Guest {
    name: String,
    mouth: Mouth,
    messages: Receiver<Message>,
    encoder: Encoder,
    quality: Quality,
    /// What it was told last, and when.
    told: Option<(State, Instant)>,
    /// When the last picture was sent.
    seen: Instant,
    desk: Desk,
}

impl Guest {
    fn new(mut link: perfect_sdr_remote::Link, about: About) -> Self {
        let mouth = link.mouth();
        let (sender, messages) = sync_channel(64);
        std::thread::spawn(move || {
            while let Ok(message) = link.hear() {
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        let quality = Quality::default();
        Self {
            name: match about.name.trim() {
                "" => "A device without a name".into(),
                name => name.into(),
            },
            mouth,
            messages,
            encoder: Encoder::new(quality, perfect_sdr_dsp::Mode::Nfm),
            quality,
            told: None,
            seen: Instant::now(),
            desk: Desk::default(),
        }
    }

    /// Does what it wants. False when it is gone.
    fn listen(&mut self, radio: &mut dyn Radio, allowed: bool) -> bool {
        // Of several wishes that have piled up only the last one counts.
        let mut wanted = None;
        let there = loop {
            match self.messages.try_recv() {
                Ok(Message::Wanted(w)) => wanted = Some(w),
                Ok(message) => self.desk.take(message, radio, allowed),
                Err(TryRecvError::Empty) => break true,
                Err(TryRecvError::Disconnected) => break false,
            }
        };
        if let Some(wanted) = wanted {
            self.quality = wanted.quality;
            if !self.encoder.fits(wanted.quality, wanted.mode) {
                self.encoder = Encoder::new(wanted.quality, wanted.mode);
            }
            radio.want(&wanted);
        }
        there
    }

    fn tell(&mut self, radio: &mut dyn Radio, allowed: bool) {
        let (sound, level_db, open) = radio.hear();
        let mouth = &self.mouth;
        self.encoder.encode(&sound, |wave| {
            mouth.say(Message::Sound(Report {
                level_db,
                open,
                wave,
            }));
        });
        let pause = Duration::from_secs_f64(1.0 / self.quality.picture().1);
        if let Some(view) = radio.views().pop()
            // The radio does not keep exactly to the time either.
            && self.seen.elapsed() + TURN >= pause
        {
            self.seen = Instant::now();
            self.mouth.say(Message::View(view));
        }
        let sender = self.desk.follow(radio, allowed);
        let Some(mut state) = radio.state() else {
            return;
        };
        state.sender = sender;
        let is_old = |told: &(State, Instant)| told.0 != state || told.1.elapsed() > NEWS;
        if self.told.as_ref().is_none_or(is_old) {
            self.mouth.say(Message::State(state.clone()));
            self.told = Some((state, Instant::now()));
        }
    }
}

fn run(
    door: &Door,
    mut radio: Box<dyn Radio>,
    stop: &AtomicBool,
    may_send: &AtomicBool,
    tell: impl Fn(Option<String>),
) {
    let mut guest: Option<Guest> = None;
    // Since when nobody is there, while the radio is still on.
    let mut left: Option<Instant> = None;
    while !stop.load(Ordering::Relaxed) {
        if let Some((link, about)) = door.next(TURN) {
            let next = Guest::new(link, about);
            log::info!("{} is connected", next.name);
            tell(Some(next.name.clone()));
            if let Some(mut before) = guest.replace(next) {
                before.desk.leave(radio.as_mut());
                // It is mostly the same person with another device. The old one must not come back by itself.
                before.mouth.say(Message::Goodbye(
                    "Another device uses the remote station now".into(),
                ));
                std::thread::spawn(move || before.mouth.close_gently());
            }
            left = None;
            radio.switch(true);
        }
        match &mut guest {
            Some(there) => {
                let allowed = may_send.load(Ordering::Relaxed);
                if there.listen(radio.as_mut(), allowed) {
                    there.tell(radio.as_mut(), allowed);
                } else {
                    there.desk.leave(radio.as_mut());
                    log::info!("{} is gone", there.name);
                    tell(None);
                    guest = None;
                    left = Some(Instant::now());
                }
            }
            None => {
                // Otherwise the next one would hear what is long over.
                let _ = (radio.hear(), radio.views());
            }
        }
        if left.is_some_and(|t| t.elapsed() > GRACE) {
            radio.switch(false);
            left = None;
        }
    }
    if let Some(mut guest) = guest {
        guest.desk.leave(radio.as_mut());
        guest.mouth.close_gently();
    }
}
