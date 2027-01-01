// SPDX-License-Identifier: MPL-2.0

//! A station that can be used from somewhere else: it lets in apps that know the password, does with its radios what
//! they want, and sends them the sound and a picture of the band.
//!
//! Each radio is a room of its own, see `room.rs`, so that one that fails does not disturb the others.
//!
//! It transmits only after a person at the station has allowed it, and that has to be done again after each start. The
//! antenna turns only if that is allowed too, see `rotator.rs`.

mod clerk;
pub mod config;
mod disk;
pub mod import;
pub mod install;
pub mod journal;
pub mod power;
mod room;
mod rotator;
mod sdr;
mod sending;
mod setup;
mod sky;
mod transceiver;
pub mod update;
mod users;
pub mod web;

use std::collections::HashSet;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use perfect_sdr_engine::usb;
use perfect_sdr_remote::{About, Door, Move, RadioName, Tag};
use perfect_sdr_tailnet::Tailnet;

use clerk::Clerk;
use config::{ALL, Config};
use room::Room;
pub use rotator::LentRotator;
use rotator::Mast;
use users::Users;
use web::Server;
use web::shifts::Shifts;

pub const VERSION: &str = env!("PERFECT_SDR_VERSION");

/// Time between two looks at the door.
const TURN: Duration = Duration::from_millis(20);
/// So often the station looks what is plugged in.
const LOOK: Duration = Duration::from_secs(3);
/// So often it looks what is to be recorded.
const TICK: Duration = Duration::from_secs(1);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes a file that only the user of the station can read, and that is never there with only a part of its content.
fn save(path: &Path, text: &str) -> io::Result<()> {
    let new = path.with_extension("new");
    let _ = std::fs::remove_file(&new);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&new)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&new, path)
}

/// Runs in threads of its own until it is dropped.
pub struct Station {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    tailnet: Option<Arc<Tailnet>>,
    rooms: Arc<Mutex<Vec<Room>>>,
    may_send: Arc<AtomicBool>,
    clerk: Arc<Clerk>,
    page: Option<Arc<Server>>,
    mast: Arc<Mast>,
}

/// What a receiver is called that does not say its name, because it is busy or not plugged in.
fn kind_of(address: &str) -> String {
    match usb::is_address(address) {
        true => usb::describe(address).0.into(),
        false => address.into(),
    }
}

impl Station {
    pub fn start(config: &Config) -> Result<Self, String> {
        config.check()?;
        let about = About {
            name: config.name.clone(),
            version: VERSION.into(),
            office: true,
            ..Default::default()
        };
        let address = SocketAddr::new(config.listen, config.port);
        let beside = |plans: &std::path::PathBuf| plans.with_file_name(config::USERS);
        let users = Arc::new(Users::load(config.plans.as_ref().map(beside)));
        let known = users.clone();
        let others = Arc::new(move |tag: &Tag| known.find(tag));
        let door = Door::open_with(
            address,
            &config.password,
            about.clone(),
            config.findable,
            others,
            Some(users.waiting.clone()),
        )
        .map_err(|e| format!("The port {} cannot be used: {e}", config.port))?;
        let address = door.address();
        let tailnet = config.tailnet.clone().map(Tailnet::start).transpose()?;
        let tailnet = tailnet.map(Arc::new);
        if let Some(tailnet) = &tailnet {
            // Its guests come from this computer, so the door does not have to be open to others.
            let near = match address.ip() {
                ip if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
                ip => ip,
            };
            tailnet.share((near, address.port()).into(), config.port);
        }
        let page = match config.public.clone() {
            Some(mut public) => {
                if public.about.title.is_empty() {
                    public.about.title = config.name.clone();
                }
                let file = config.plans.as_ref();
                let file = file.map(|p| p.with_file_name(config::VISITORS));
                Some(Arc::new(Server::start(public, file)?))
            }
            None => None,
        };
        let stop = Arc::<AtomicBool>::default();
        let may_send = Arc::<AtomicBool>::default();
        let rooms = Arc::<Mutex<Vec<Room>>>::default();
        let folder = config.recordings.clone();
        let folder = folder.unwrap_or_else(config::usual_recordings);
        let clerk = Arc::new(Clerk::new(
            config,
            folder,
            rooms.clone(),
            users.clone(),
            tailnet.clone(),
            page.clone(),
        ));
        let mast = Arc::new(Mast::new(config.rotator.as_ref()));
        let mut hall = Hall {
            about,
            rooms: rooms.clone(),
            may_send: may_send.clone(),
            finds: config.radios.iter().any(|r| r == ALL),
            looked: None,
            clerk: clerk.clone(),
            mast: mast.clone(),
            users,
            ticked: None,
            page: page.clone(),
        };
        if let Some(transceiver) = &config.transceiver {
            let transceiver = transceiver.clone();
            let name = RadioName {
                id: "transceiver".into(),
                name: "Transceiver".into(),
            };
            hall.open(name, None, move || {
                Box::new(transceiver::Transceiver::new(&transceiver))
            });
        }
        for address in config.radios.iter().filter(|r| *r != ALL) {
            hall.open_sdr(address, None);
        }
        hall.look();
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("station".into())
            .spawn(move || {
                while !stopped.load(Ordering::Relaxed) {
                    if let Some((link, about)) = door.next(TURN) {
                        hall.lead(link, about);
                    }
                    hall.look();
                    hall.mast.follow();
                    if hall.ticked.is_none_or(|t| t.elapsed() >= TICK) {
                        hall.ticked = Some(Instant::now());
                        hall.clerk.tick();
                    }
                }
                hall.clerk.close();
                let rooms = std::mem::take(&mut *lock(&hall.rooms));
                drop(rooms);
                hall.mast.close();
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            address,
            stop,
            thread: Some(thread),
            tailnet,
            rooms,
            may_send,
            clerk,
            page,
            mast,
        })
    }

    /// The private network it can also be reached through, if that was chosen.
    pub fn tailnet(&self) -> Option<&Tailnet> {
        self.tailnet.as_deref()
    }

    /// Whether those who use the station may transmit with it. Never at the start: a person at the station has to allow it.
    pub fn allow_sending(&self, allowed: bool) {
        self.may_send.store(allowed, Ordering::Relaxed);
    }

    pub fn allows_sending(&self) -> bool {
        self.may_send.load(Ordering::Relaxed)
    }

    /// Whether those who use the station may turn its antenna. At the start as the settings of the rotator say. Taking it
    /// back also ends a turn that they have begun.
    pub fn allow_turning(&self, allowed: bool) {
        self.mast.allow(allowed);
    }

    pub fn allows_turning(&self) -> bool {
        self.mast.allows()
    }

    /// Shows a rotator that is not connected by the station but by the program around it, as it is now. Meant to be called
    /// often, together with [`Self::take_move`]. A rotator in the settings of the station comes first.
    pub fn lend_rotator(&self, rotator: Option<LentRotator>) {
        self.mast.lend(rotator);
    }

    /// Where that rotator has to go. The permission was looked at before.
    pub fn take_move(&self) -> Option<Move> {
        self.mast.take_move()
    }

    /// Says why that rotator did not do the last [`Self::take_move`].
    pub fn refuse_move(&self, why: String) {
        self.mast.refuse(why);
    }

    /// Whether the owner wants it to start again.
    pub fn wants_restart(&self) -> bool {
        self.clerk.wants_restart()
    }

    /// The names of the devices that use the station now, each once.
    pub fn guests(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let all: Vec<String> = lock(&self.rooms).iter().flat_map(Room::guests).collect();
        all.into_iter()
            .filter(|name| seen.insert(name.clone()))
            .collect()
    }

    pub fn radios(&self) -> Vec<RadioName> {
        lock(&self.rooms).iter().map(Room::name).collect()
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Where the page for everybody is, if there is one.
    pub fn page(&self) -> Option<SocketAddr> {
        self.page.as_ref().map(|page| page.address())
    }

    /// How many people listen in a browser.
    pub fn listeners(&self) -> usize {
        self.page.as_ref().map_or(0, |page| page.listeners())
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

/// Where guests come in and are led to the radio they want.
struct Hall {
    about: About,
    rooms: Arc<Mutex<Vec<Room>>>,
    may_send: Arc<AtomicBool>,
    /// Whether radios that are plugged in are used by themselves.
    finds: bool,
    looked: Option<Instant>,
    clerk: Arc<Clerk>,
    mast: Arc<Mast>,
    users: Arc<Users>,
    ticked: Option<Instant>,
    page: Option<Arc<Server>>,
}

impl Hall {
    fn open(
        &self,
        name: RadioName,
        crowd: Option<Shifts>,
        radio: impl FnOnce() -> Box<dyn room::Radio> + Send + 'static,
    ) {
        log::info!("Radio: {} ({})", name.name, name.id);
        let room = Room::open(
            name,
            self.may_send.clone(),
            self.users.clone(),
            crowd,
            self.mast.clone(),
            radio,
        );
        lock(&self.rooms).push(room);
    }

    fn open_sdr(&self, address: &str, name: Option<String>) {
        let known = || {
            let sticks = usb::list().into_iter();
            sticks
                .filter(|s| s.address == address)
                .map(|s| s.name)
                .next()
        };
        let name = RadioName {
            id: perfect_sdr_remote::radio_name(address),
            name: name.or_else(known).unwrap_or_else(|| kind_of(address)),
        };
        let address = address.to_string();
        let is_first = lock(&self.rooms).is_empty();
        let page = self.page.as_ref();
        let crowd = page.and_then(|page| page.crowd(&address, is_first));
        self.open(name, crowd, move || Box::new(sdr::Sdr::new(&address)));
    }

    /// Uses radios that were plugged in since the last time. One that is gone keeps its room and is waited for.
    fn look(&mut self) {
        if !self.finds || self.looked.is_some_and(|l| l.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        for stick in usb::list() {
            let id = perfect_sdr_remote::radio_name(&stick.address);
            let is_new = lock(&self.rooms).iter().all(|r| r.name().id != id);
            if is_new {
                self.open_sdr(&stick.address, Some(stick.name));
            }
        }
    }

    fn lead(&self, link: perfect_sdr_remote::Link, guest: About) {
        if guest.office {
            return self.clerk.serve(link, guest.user);
        }
        let rooms = lock(&self.rooms);
        let radios: Vec<RadioName> = rooms.iter().map(Room::name).collect();
        let wanted = match guest.radio.is_empty() {
            true => rooms.first(),
            false => rooms.iter().find(|r| r.name().id == guest.radio),
        };
        let Some(room) = wanted else {
            let why = match radios.is_empty() {
                true => "No radio is plugged in at the remote station",
                false => "The remote station does not have this radio any more",
            };
            link.leave(why);
            return;
        };
        link.say(perfect_sdr_remote::Message::About(About {
            radio: room.name().id,
            radios,
            user: guest.user.clone(),
            rights: guest.rights,
            welcome: self.clerk.welcome(),
            ..self.about.clone()
        }));
        room.let_in(link, guest);
    }
}
