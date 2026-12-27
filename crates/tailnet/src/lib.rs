// SPDX-License-Identifier: MPL-2.0

//! The private network of the user, which Tailscale or a Headscale server of their own puts together from their devices.
//!
//! The app and the station each become a device of it by themselves. Nothing has to be installed, no port has to be opened, and the
//! rest of the computer notices nothing: only what goes through [`Tailnet::dial`] and [`Tailnet::share`] uses it. What is said
//! on the way is encrypted by WireGuard, and once more by `crates/remote`, so neither the network nor its servers can listen.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tailscale::config::BadFormatBehavior;
use tailscale::{AuthState, Config, Device, Error};
use tokio::runtime::Handle;
use tokio::sync::{Notify, watch};

/// How stations call themselves in the network. A second one gets a number behind it from the server.
pub const STATION: &str = "perfect-sdr-station";
/// How the app calls itself.
pub const APP: &str = "perfect-sdr";

/// So many stations are found by their name.
const MOST: usize = 9;
/// The network needs a moment after the start, and so long a call waits for it.
const PATIENCE: Duration = Duration::from_secs(12);
/// The first call after a start can take a few rounds until both sides know each other.
const TO_CONNECT: Duration = Duration::from_secs(20);
/// The connection to the relay comes just after the device is let in. A call before that would be lost, and only tried again after
/// five seconds.
const SETTLING: Duration = Duration::from_millis(1500);
const PAUSE: Duration = Duration::from_secs(5);
/// Small, so that sound that comes too late is left out by the sender and does not pile up here.
const BUFFER: usize = 32 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The server has not answered yet, and maybe why.
    Starting(Option<String>),
    /// This device is new, or was signed out. This page lets it in.
    SignIn(String),
    /// The address of this device in the network.
    Ready(Ipv4Addr),
    /// It cannot go on without a change.
    Failed(String),
}

/// Which network, and as whom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Holds who this device is. Whoever has it is this device, so it is only for this user.
    pub file: PathBuf,
    /// `https://…` of a Headscale server, or empty for Tailscale.
    pub server: String,
    pub name: String,
    /// Lets the device in without a page, empty if there is none.
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub address: Ipv4Addr,
}

struct Inside {
    state: Mutex<State>,
    device: Mutex<Option<Device>>,
    /// The way out may have changed without a word, as when a phone leaves the Wi-Fi. Then it has to begin again.
    again: Notify,
}

/// Part of the network until it is dropped.
pub struct Tailnet {
    settings: Settings,
    inside: Arc<Inside>,
    handle: Handle,
    stop: watch::Sender<bool>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether an address can only be in such a network. NetBird and others use the same ones.
pub fn is_inside(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64,
        IpAddr::V6(v6) => v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

/// Whether this device was let in before, as far as can be known without asking.
pub fn is_known(file: &Path) -> bool {
    file.exists()
}

/// This device forgets who it is. It stays in the list of the account until it is removed there.
pub fn forget(file: &Path) -> io::Result<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The address of a server as it was typed, or what is wrong with it.
pub fn server(typed: &str) -> Result<Option<url::Url>, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    let whole = match typed.contains("://") {
        true => typed.to_string(),
        false => format!("https://{typed}"),
    };
    match url::Url::parse(&whole) {
        // Its keys come from there, so nobody on the way may change them.
        Ok(url) if url.scheme() == "https" && url.has_host() => Ok(Some(url)),
        _ => Err("The server needs an address that begins with https://".into()),
    }
}

impl Tailnet {
    pub fn start(settings: Settings) -> Result<Self, String> {
        let server = server(&settings.server)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("tailnet")
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let inside = Arc::new(Inside {
            state: Mutex::new(State::Starting(None)),
            device: Mutex::default(),
            again: Notify::new(),
        });
        let handle = runtime.handle().clone();
        let (stop, mut stopped) = watch::channel(false);
        let (own, wanted) = (inside.clone(), settings.clone());
        std::thread::Builder::new()
            .name("tailnet".into())
            .spawn(move || {
                runtime.block_on(async {
                    tokio::select! {
                        () = stay(&own, &wanted, server) => {}
                        _ = stopped.wait_for(|stop| *stop) => {}
                    }
                    let device = lock(&own.device).take();
                    if let Some(device) = device {
                        device.force_shutdown(Some(Duration::from_secs(1))).await;
                    }
                    // Its tasks take it badly if the ground is pulled away under them.
                    tokio::time::sleep(Duration::from_secs(1)).await;
                });
                runtime.shutdown_timeout(Duration::from_millis(200));
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            settings,
            inside,
            handle,
            stop,
        })
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn state(&self) -> State {
        lock(&self.inside.state).clone()
    }

    fn device(&self) -> Option<Device> {
        match *lock(&self.inside.state) {
            State::Ready(_) => lock(&self.inside.device).clone(),
            _ => None,
        }
    }

    /// The device as soon as it is let in. `None` if somebody has to do something first, or it takes too long.
    fn wait(&self) -> Option<Device> {
        let end = Instant::now() + PATIENCE;
        while Instant::now() < end {
            if let Some(device) = self.device() {
                return Some(device);
            }
            if !matches!(self.state(), State::Starting(_)) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// The stations of this account that are switched on. Takes a moment.
    pub fn stations(&self) -> Vec<Found> {
        let Some(device) = self.wait() else {
            return Vec::new();
        };
        let names = (0..MOST).map(|i| match i {
            0 => STATION.to_string(),
            i => format!("{STATION}-{i}"),
        });
        let own = match self.state() {
            State::Ready(own) => Some(own),
            _ => None,
        };
        self.handle.block_on(async {
            let mut found = Vec::new();
            for name in names {
                if let Ok(Some(node)) = device.peer_by_name(&name).await
                    && !node.status.to_string().starts_with("offline")
                {
                    let address = node.tailnet_address.ipv4.addr();
                    if Some(address) != own {
                        found.push(Found { name, address });
                    }
                }
            }
            found
        })
    }

    /// Goes to another device of the network. `None` if that is no address in there, so it has to be reached in the usual way.
    pub fn dial(&self, host: &str, port: u16) -> Option<io::Result<TcpStream>> {
        let ip = host.trim_matches(['[', ']']).parse::<IpAddr>().ok();
        let sure = ip.is_some_and(is_inside) || host.to_ascii_lowercase().ends_with(".ts.net");
        if ip.is_some() && !sure {
            return None;
        }
        // Only for an address that is surely in there it is worth to wait.
        let device = if sure { self.wait() } else { self.device() }?;
        self.handle.block_on(async {
            let node = match ip {
                Some(ip) => device.peer_by_tailnet_ip(ip).await,
                None => device.peer_by_name(host).await,
            };
            let there = SocketAddr::from((node.ok()??.tailnet_address.ipv4.addr(), port));
            let line = tokio::time::timeout(TO_CONNECT, device.tcp_connect(there)).await;
            Some(match line {
                Ok(Ok(line)) => bridge(line).await,
                Ok(Err(e)) => Err(io::Error::new(
                    io::ErrorKind::ConnectionRefused,
                    e.to_string(),
                )),
                Err(_) => {
                    self.inside.again.notify_one();
                    let why = "the remote station does not answer through Tailscale";
                    Err(io::Error::new(io::ErrorKind::TimedOut, why))
                }
            })
        })
    }

    /// Lets the other devices of the network in to a port of this computer, for as long as this exists.
    pub fn share(&self, door: SocketAddr, port: u16) {
        let inside = self.inside.clone();
        self.handle.spawn(async move {
            loop {
                let State::Ready(own) = lock(&inside.state).clone() else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let device = lock(&inside.device).clone();
                let listener = match device {
                    Some(device) => device.tcp_listen((own, port).into()).await.ok(),
                    None => None,
                };
                if let Some(listener) = listener {
                    while let Ok(guest) = listener.accept().await {
                        tokio::spawn(async move {
                            if let Ok(line) = tokio::net::TcpStream::connect(door).await {
                                join(guest, line).await;
                            }
                        });
                    }
                }
                tokio::time::sleep(PAUSE).await;
            }
        });
    }
}

impl Drop for Tailnet {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

/// Keeps this device in the network.
async fn stay(inside: &Inside, settings: &Settings, server: Option<url::Url>) {
    let say = |state: State| {
        let mut before = lock(&inside.state);
        if *before != state {
            *before = state;
        }
    };
    loop {
        let keys = tailscale::config::load_key_file(&settings.file, BadFormatBehavior::Overwrite);
        let keys = match keys.await {
            Ok(keys) => keys,
            Err(e) => return say(State::Failed(e.to_string())),
        };
        let mut config = Config::from(keys);
        config.client_name = Some(APP.into());
        config.requested_hostname = Some(settings.name.clone());
        if let Some(server) = &server {
            config.control_server_url = server.clone();
        }
        let key = Some(settings.key.trim().to_string()).filter(|k| !k.is_empty());
        let why = match Device::new(&config, key).await {
            Ok(device) => {
                *lock(&inside.device) = Some(device.clone());
                let why = tokio::select! {
                    why = watch_over(&device, &say) => Some(why),
                    () = inside.again.notified() => None,
                };
                *lock(&inside.device) = None;
                device.force_shutdown(Some(Duration::from_secs(1))).await;
                why
            }
            Err(e) => Some(e),
        };
        let Some(why) = why else {
            say(State::Starting(None));
            continue;
        };
        if why == Error::AuthKeyRejected {
            return say(State::Failed(
                "The key for signing in is wrong or used up".into(),
            ));
        }
        log::warn!(target: "radio", "Tailscale: {why}");
        say(State::Starting(Some(format!(
            "The server does not answer: {why}"
        ))));
        tokio::time::sleep(PAUSE).await;
    }
}

/// Follows whether the device is let in, until something breaks.
async fn watch_over(device: &Device, say: &impl Fn(State)) -> Error {
    let mut settled = false;
    loop {
        let (state, pause) = match device.is_authorized().await {
            Ok(AuthState::Authorized) => match device.ipv4_addr().await {
                Ok(own) => (State::Ready(own), PAUSE),
                Err(e) => return e,
            },
            Ok(AuthState::NotAuthorized(page)) => {
                (State::SignIn(page.into()), Duration::from_secs(1))
            }
            Err(e) => return e,
        };
        if matches!(state, State::Ready(_)) && !std::mem::replace(&mut settled, true) {
            tokio::time::sleep(SETTLING).await;
        }
        say(state);
        tokio::time::sleep(pause).await;
    }
}

/// The rest of the program knows only connections of the system, so this makes one to itself.
async fn bridge(line: tailscale::netstack::TcpStream) -> io::Result<TcpStream> {
    let door = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let near = tokio::net::TcpStream::connect(door.local_addr()?).await?;
    let own = near.local_addr()?;
    // Somebody else on this computer could have come first.
    let far = loop {
        let (far, from) = door.accept().await?;
        if from == own {
            break far;
        }
    };
    tokio::spawn(join(line, far));
    let near = near.into_std()?;
    near.set_nonblocking(false)?;
    Ok(near)
}

async fn join(mut line: tailscale::netstack::TcpStream, mut near: tokio::net::TcpStream) {
    let socket = socket2::SockRef::from(&near);
    let _ = socket.set_recv_buffer_size(BUFFER);
    let _ = socket.set_send_buffer_size(BUFFER);
    let _ = near.set_nodelay(true);
    let _ = tokio::io::copy_bidirectional(&mut line, &mut near).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_addresses_of_such_networks() {
        for (address, inside) in [
            ("100.64.0.1", true),
            ("100.127.255.254", true),
            ("100.63.0.1", false),
            ("100.128.0.1", false),
            ("192.168.1.2", false),
            ("fd7a:115c:a1e0::1", true),
            ("fd00::1", false),
        ] {
            assert_eq!(is_inside(address.parse().unwrap()), inside, "{address}");
        }
    }

    #[test]
    fn a_server_needs_encryption() {
        assert_eq!(server(" "), Ok(None));
        let own = server("Hs.Example").unwrap().unwrap();
        assert_eq!(own.as_str(), "https://hs.example/");
        for wrong in ["http://hs.example", "https://", "ftp://a", "a b"] {
            assert!(server(wrong).is_err(), "{wrong}");
        }
    }
}
