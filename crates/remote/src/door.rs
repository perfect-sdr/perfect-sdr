// SPDX-License-Identifier: MPL-2.0

//! The way in: the station opens a [`Door`], and the app comes with [`dial`].
//!
//! The app says hello and begins the exchange of `secret.rs`. The station answers with one byte, whether it goes on, and
//! its part of the exchange. Then the app says who it is, encrypted. If the station can read that, the password was
//! right, and it says so with another byte, and who it is itself.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use perfect_sdr_source::station;

use crate::find::Answerer;
use crate::knock::{NO_PASSWORD, PATIENCE, Waiting, digits, promise};
use crate::link::Link;
use crate::message::{About, Answer, Message};
use crate::secret::{EXCHANGE, Exchange, Side, new_password};
use crate::user::{Tag, User, divide_code};

/// The last number is the version of the protocol.
const HELLO: [u8; 8] = *b"PSDRrem\x01";
/// The same from somebody who is not the owner. The [`Tag`] of the name follows.
const HELLO_AS: [u8; 8] = *b"PSDRrem\x02";
/// From a new device that asks the owner to let it in, see `knock.rs`. What it promises about its part of the exchange follows.
const HELLO_KNOCK: [u8; 8] = *b"PSDRrem\x03";

const COME_IN: u8 = 0;
const WRONG_PASSWORD: u8 = 1;
const TOO_MANY_TRIES: u8 = 2;
const OTHER_VERSION: u8 = 3;
/// No device of the owner is connected that could be asked.
const NOBODY_TO_ASK: u8 = 4;

/// Whoever does not say anything is not waited for.
const AT_THE_DOOR: Duration = Duration::from_secs(8);
/// So many may stand at the door at the same time.
const CROWD: usize = 8;

/// Wrong passwords are forgotten after this time.
const MEMORY: Duration = Duration::from_secs(60);
/// So many of them in that time are allowed from one address, and from all together.
const TRIES: usize = 5;
const TRIES_OF_ALL: usize = 30;

/// Remembers wrong passwords, so that nobody can try many.
#[derive(Default)]
struct Tries(HashMap<IpAddr, Vec<Instant>>);

/// Everybody with IPv6 has at least so many addresses, which count as one.
fn neighborhood(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => {
            let [a, b, c, d, ..] = v6.segments();
            Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0).into()
        }
        v4 => v4,
    }
}

impl Tries {
    /// Counts this try as wrong until it has proven right, or refuses it.
    fn begin(&mut self, from: IpAddr) -> bool {
        for tries in self.0.values_mut() {
            tries.retain(|t| t.elapsed() < MEMORY);
        }
        self.0.retain(|_, tries| !tries.is_empty());
        let all: usize = self.0.values().map(Vec::len).sum();
        let own = self.0.entry(neighborhood(from)).or_default();
        let allowed = own.len() < TRIES && all < TRIES_OF_ALL;
        if allowed {
            own.push(Instant::now());
        }
        allowed
    }

    fn was_right(&mut self, from: IpAddr) {
        self.0.remove(&neighborhood(from));
    }
}

/// Finds somebody whom the owner has let in.
pub type Guests = dyn Fn(&Tag) -> Option<User> + Send + Sync;

struct Keeper {
    password: String,
    others: Arc<Guests>,
    about: About,
    /// New devices that wait for the owner. Without it nobody can be asked.
    waiting: Option<Arc<Waiting>>,
    tries: Mutex<Tries>,
    crowd: AtomicUsize,
    guests: SyncSender<(Link, About)>,
}

impl Keeper {
    fn tries(&self) -> std::sync::MutexGuard<'_, Tries> {
        self.tries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn receive(&self, mut stream: TcpStream, from: SocketAddr) -> io::Result<()> {
        // On some systems it would inherit from the door that it does not wait.
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(AT_THE_DOOR))?;
        stream.set_write_timeout(Some(AT_THE_DOOR))?;
        let mut hello = [0; HELLO.len()];
        stream.read_exact(&mut hello)?;
        if hello[..7] != HELLO[..7] {
            return Ok(());
        }
        if hello == HELLO_KNOCK {
            return self.knocked(stream, from);
        }
        if hello != HELLO && hello != HELLO_AS {
            stream.write_all(&[OTHER_VERSION])?;
            // If the rest stayed unread, some systems would take the answer away again when this closes.
            stream.shutdown(Shutdown::Write)?;
            let _ = stream.read(&mut [0; 1024]);
            return Ok(());
        }
        let user = match hello == HELLO_AS {
            true => {
                let mut tag = Tag::default();
                stream.read_exact(&mut tag)?;
                // Whether there is somebody with this name is nobody's business.
                Some((self.others)(&tag).unwrap_or(User {
                    name: "?".into(),
                    password: new_password(),
                    rights: crate::Rights::read(&serde_json::Value::Null),
                }))
            }
            false => None,
        };
        let password = user.as_ref().map_or(&self.password, |u| &u.password);
        let mut heard = [0; EXCHANGE];
        stream.read_exact(&mut heard)?;
        if !self.tries().begin(from.ip()) {
            return stream.write_all(&[TOO_MANY_TRIES]);
        }
        let (exchange, said) = Exchange::new(Side::Station, password);
        stream.write_all(&[&[COME_IN], said.as_slice()].concat())?;
        let (sealer, opener) = exchange.finish(&heard)?;
        let mut answer = stream.try_clone()?;
        // The app reads this byte before it reads messages, so nothing may be said before it.
        let mut hall = Hall { stream, opener };
        let mut guest = match hall.first() {
            Ok(guest) => guest,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                return answer.write_all(&[WRONG_PASSWORD]);
            }
            Err(e) => return Err(e),
        };
        self.tries().was_right(from.ip());
        answer.write_all(&[COME_IN])?;
        let link = Link::new(hall.stream, sealer, hall.opener)?;
        // Whatever the app says about that.
        (guest.user, guest.rights) = user.map_or_else(Default::default, |u| (u.name, u.rights));
        link.say(Message::About(About {
            user: guest.user.clone(),
            rights: guest.rights,
            ..self.about.clone()
        }));
        let _ = self.guests.send((link, guest));
        Ok(())
    }
}

impl Keeper {
    /// A new device wants in without the password. It waits here until the owner has decided on another device.
    fn knocked(&self, mut stream: TcpStream, from: SocketAddr) -> io::Result<()> {
        let mut promised = [0; 32];
        stream.read_exact(&mut promised)?;
        let Some(waiting) = self.waiting.as_ref().filter(|w| w.is_watched()) else {
            return stream.write_all(&[NOBODY_TO_ASK]);
        };
        // They count like wrong passwords, so nobody can ask the owner again and again.
        if !self.tries().begin(from.ip()) {
            return stream.write_all(&[TOO_MANY_TRIES]);
        }
        let (exchange, said) = Exchange::new(Side::Station, NO_PASSWORD);
        stream.write_all(&[&[COME_IN], said.as_slice()].concat())?;
        let mut heard = [0; EXCHANGE];
        stream.read_exact(&mut heard)?;
        if promise(&heard) != promised {
            return Ok(());
        }
        let (mut sealer, mut opener, mark) = exchange.finish_marked(&heard)?;
        let Message::About(about) = crate::link::read(&mut stream, &mut opener)?.0 else {
            return Ok(());
        };
        let mut say =
            |message: Message| crate::link::write(&mut stream, &mut sealer, &message).map(|_| ());
        let answer = |result| Message::Answer(Answer { number: 0, result });
        let Some((id, verdict)) = waiting.enter(&about.name, neighborhood(from.ip()), digits(mark))
        else {
            return say(answer(Err(
                "Another device is waiting for the owner already".into(),
            )));
        };
        let start = Instant::now();
        let verdict = loop {
            match verdict.recv_timeout(Duration::from_secs(1)) {
                Ok(verdict) => break Some(verdict),
                Err(RecvTimeoutError::Disconnected) => break None,
                Err(RecvTimeoutError::Timeout) if start.elapsed() > PATIENCE => break None,
                // This also shows whether the device is still there.
                Err(RecvTimeoutError::Timeout) => {
                    if say(Message::Ping).is_err() || !waiting.is_watched() {
                        break None;
                    }
                }
            }
        };
        waiting.leave(id);
        say(answer(match verdict {
            Some(Some(code)) => Ok(serde_json::json!({"code": code})),
            Some(None) => Err("The owner did not let this device in".into()),
            None => Err("Nobody answered. A device of the owner has to be connected".into()),
        }))
    }
}

/// Where somebody waits who has not shown yet that they know the password.
struct Hall {
    stream: TcpStream,
    opener: crate::secret::Opener,
}

impl Hall {
    fn first(&mut self) -> io::Result<About> {
        match crate::link::read(&mut self.stream, &mut self.opener)?.0 {
            Message::About(about) => Ok(about),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

/// Lets in who knows the password, until it is dropped.
pub struct Door {
    address: SocketAddr,
    guests: Receiver<(Link, About)>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    _answerer: Option<Answerer>,
}

impl Door {
    /// Opens it at this address of the computer. With `findable`, apps in the same network find it by its name. `others` are
    /// those who come with a code of their own.
    pub fn open(
        address: SocketAddr,
        password: &str,
        about: About,
        findable: bool,
        others: Arc<Guests>,
    ) -> io::Result<Self> {
        Self::open_with(address, password, about, findable, others, None)
    }

    /// Like [`Door::open`]. With `waiting`, new devices can ask the owner to let them in, see `knock.rs`.
    pub fn open_with(
        address: SocketAddr,
        password: &str,
        about: About,
        findable: bool,
        others: Arc<Guests>,
        waiting: Option<Arc<Waiting>>,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind(address)?;
        let address = listener.local_addr()?;
        let answerer = match findable {
            true => Answerer::start(address, &about.name).ok(),
            false => None,
        };
        let (guests, inbox) = sync_channel(1);
        let keeper = Arc::new(Keeper {
            password: password.into(),
            others,
            about,
            waiting,
            tries: Mutex::default(),
            crowd: AtomicUsize::new(0),
            guests,
        });
        let stop = Arc::<AtomicBool>::default();
        let stopped = stop.clone();
        listener.set_nonblocking(true)?;
        let thread = std::thread::Builder::new()
            .name("remote-door".into())
            .spawn(move || {
                while !stopped.load(Ordering::Relaxed) {
                    let Ok((stream, from)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(30));
                        continue;
                    };
                    if keeper.crowd.fetch_add(1, Ordering::Relaxed) >= CROWD {
                        keeper.crowd.fetch_sub(1, Ordering::Relaxed);
                        continue;
                    }
                    let keeper = keeper.clone();
                    std::thread::spawn(move || {
                        // Whoever goes away before it is over is not worth a word.
                        let _ = keeper.receive(stream, from);
                        keeper.crowd.fetch_sub(1, Ordering::Relaxed);
                    });
                }
            })?;
        Ok(Self {
            address,
            guests: inbox,
            stop,
            thread: Some(thread),
            _answerer: answerer,
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Waits so long for the next one who knows the password.
    pub fn next(&self, wait: Duration) -> Option<(Link, About)> {
        match self.guests.recv_timeout(wait) {
            Ok(guest) => Some(guest),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                std::thread::sleep(wait);
                None
            }
        }
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The port is free again after this.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, why)
}

/// Goes to the station at `station://host:port`. With [`io::ErrorKind::PermissionDenied`] there is no point in trying
/// again before something is changed.
pub fn dial(address: &str, password: &str, about: About) -> io::Result<(Link, About)> {
    dial_by(address, password, about, None)
}

/// A connection to the station that waits as long as somebody may stand at the door.
fn reach(address: &str, way: Option<&Way>) -> io::Result<TcpStream> {
    let (host, port) = station::parts(address)?;
    let other = way.and_then(|way| way(&host, port));
    let stream = other
        .unwrap_or_else(|| station::dial(address))
        .map_err(|e| match e.kind() {
            io::ErrorKind::ConnectionRefused => {
                let why =
                    "the computer answers, but no remote station runs there or it has another port";
                io::Error::new(e.kind(), why)
            }
            _ => e,
        })?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(AT_THE_DOOR))?;
    stream.set_write_timeout(Some(AT_THE_DOOR))?;
    Ok(stream)
}

/// What a device holds while it waits for the owner of a station, see `knock.rs`.
pub struct Knocking {
    stream: TcpStream,
    opener: crate::secret::Opener,
    code: String,
}

/// Asks the owner of the station at this address to let this device in without the password. `about` says how the device
/// is called. It is over at once if the station has nobody to ask.
pub fn knock(address: &str, about: About, way: Option<&Way>) -> io::Result<Knocking> {
    let mut stream = reach(address, way)?;
    let (exchange, said) = Exchange::new(Side::App, NO_PASSWORD);
    stream.write_all(&[HELLO_KNOCK.as_slice(), &promise(&said)].concat())?;
    let mut first = [0];
    stream.read_exact(&mut first)?;
    match first[0] {
        COME_IN => {}
        NOBODY_TO_ASK => {
            return Err(refused(
                "no device of the owner is connected to the remote station right now. Open Perfect SDR on one, or type the password",
            ));
        }
        OTHER_VERSION => {
            return Err(refused(
                "the remote station is older and cannot ask its owner. Update it, or type the password",
            ));
        }
        TOO_MANY_TRIES => {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "the remote station was asked too often and lets nobody in for a minute",
            ));
        }
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "what answers at this address is no remote station",
            ));
        }
    }
    let mut heard = [0; EXCHANGE];
    stream.read_exact(&mut heard)?;
    stream.write_all(&said)?;
    let (mut sealer, opener, mark) = exchange.finish_marked(&heard)?;
    crate::link::write(&mut stream, &mut sealer, &Message::About(about))?;
    Ok(Knocking {
        stream,
        opener,
        code: digits(mark),
    })
}

impl Knocking {
    /// The digits that the owner sees too, if nobody is in between.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Ends the waiting from another thread: shut it down.
    pub fn line(&self) -> io::Result<TcpStream> {
        self.stream.try_clone()
    }

    /// Waits for the owner. Returns the code this device comes with from now on, where the password would stand.
    pub fn wait(mut self) -> io::Result<String> {
        loop {
            // The station says something every second, so silence means that the line is dead.
            match crate::link::read(&mut self.stream, &mut self.opener)?.0 {
                Message::Answer(Answer { result: Ok(is), .. }) => {
                    let code = is["code"].as_str().filter(|c| !c.is_empty());
                    let damaged = || {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            "the remote station let this device in, but gave it no code",
                        )
                    };
                    return code.map(String::from).ok_or_else(damaged);
                }
                Message::Answer(Answer {
                    result: Err(why), ..
                })
                | Message::Goodbye(why) => {
                    return Err(refused(&why));
                }
                _ => {}
            }
        }
    }
}

/// Another way to a host and port than the usual one, such as a private network inside of the app. `None` if it does not lead there.
pub type Way = dyn Fn(&str, u16) -> Option<io::Result<TcpStream>> + Send + Sync;

/// Like [`dial`], but tries this way first.
pub fn dial_by(
    address: &str,
    password: &str,
    about: About,
    way: Option<&Way>,
) -> io::Result<(Link, About)> {
    if password.trim().is_empty() {
        return Err(refused("the remote station needs its password"));
    }
    let mut stream = reach(address, way)?;
    let (tag, password) = divide_code(password);
    let (exchange, said) = Exchange::new(Side::App, password);
    let hello = match tag {
        Some(tag) => [HELLO_AS, tag].concat(),
        None => HELLO.to_vec(),
    };
    stream.write_all(&[hello, said].concat())?;
    let no_station = |e: io::Error| match e.kind() {
        io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted => io::Error::new(
            e.kind(),
            "what answers at this address is no remote station",
        ),
        _ => e,
    };
    answer(&mut stream).map_err(no_station)?;
    let mut heard = [0; EXCHANGE];
    stream.read_exact(&mut heard).map_err(no_station)?;
    let (mut sealer, opener) = exchange.finish(&heard)?;
    crate::link::write(&mut stream, &mut sealer, &Message::About(about))?;
    answer(&mut stream)?;
    let mut link = Link::new(stream, sealer, opener)?;
    match link.hear()? {
        Message::About(about) => Ok((link, about)),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the remote station does not say who it is",
        )),
    }
}

fn answer(stream: &mut TcpStream) -> io::Result<()> {
    let mut answer = [0];
    stream.read_exact(&mut answer)?;
    Err(match answer[0] {
        COME_IN => return Ok(()),
        WRONG_PASSWORD => refused("the password of the remote station is wrong"),
        TOO_MANY_TRIES => io::Error::new(
            io::ErrorKind::WouldBlock,
            "the remote station had too many wrong passwords and lets nobody in for a minute",
        ),
        OTHER_VERSION => refused(
            "the remote station has another version of Perfect SDR. Install the same one on both",
        ),
        _ => io::Error::new(
            io::ErrorKind::InvalidData,
            "what answers at this address is no remote station",
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_neighborhood_has_few_tries() {
        let mut tries = Tries::default();
        let ip = |text: &str| text.parse::<IpAddr>().unwrap();
        for i in 0..TRIES {
            assert!(tries.begin(ip(&format!("2001:db8::{i}"))));
        }
        assert!(!tries.begin(ip("2001:db8::99")));
        assert!(tries.begin(ip("192.0.2.1")));
        assert!(!tries.begin(ip("2001:db8::1")));
        tries.was_right(ip("2001:db8::7"));
        assert!(tries.begin(ip("2001:db8::1")));
        // The same computer over IPv4 and as IPv6 writes it.
        assert_eq!(neighborhood(ip("::ffff:192.0.2.1")), ip("192.0.2.1"));

        let mut tries = Tries::default();
        let allowed = (0..100).filter(|i| tries.begin(ip(&format!("192.0.2.{i}"))));
        assert_eq!(allowed.count(), TRIES_OF_ALL);
    }
}
