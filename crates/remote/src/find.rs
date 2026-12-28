// SPDX-License-Identifier: MPL-2.0

//! Finds stations in the own network: the app asks everybody, and stations answer with their name and port.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use perfect_sdr_source::station::{DEFAULT_PORT, SCHEME};
use perfect_sdr_wait::arrives;

use crate::peers::peers;

const QUESTION: &[u8] = b"PSDR remote station?";
const ANSWER: &[u8] = b"PSDR remote station:";
/// Longest name in an answer, in bytes.
const LONGEST: usize = 100;
/// The mask of the largest network that is asked as a whole, with 1022 addresses.
const LARGEST: u32 = !0 << 10;
/// After so many questions it waits a moment, so that no small router is flooded.
const AT_ONCE: usize = 16;
/// What a station is called that nobody gave a name.
pub const UNNAMED: &str = "Remote station";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    /// `station://host:port`.
    pub address: String,
}

/// Answers for a station until it is dropped.
pub(crate) struct Answerer(Arc<AtomicBool>);

impl Answerer {
    /// Listens at the same port as the station.
    pub fn start(station: SocketAddr, name: &str) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, station.port()))?;
        let mut answer = ANSWER.to_vec();
        answer.extend(station.port().to_be_bytes());
        let name: String = name.chars().filter(|c| !c.is_control()).collect();
        answer.extend(&name.as_bytes()[..name.floor_char_boundary(LONGEST)]);
        let stop = Arc::<AtomicBool>::default();
        let stopped = stop.clone();
        std::thread::Builder::new()
            .name("remote-find".into())
            .spawn(move || {
                let mut heard = [0; 64];
                while !stopped.load(Ordering::Relaxed) {
                    // Outside of the own network nobody has to know, and nobody can have others flooded with answers.
                    let come = arrives(&socket, Duration::from_millis(500));
                    if let Ok((length, from)) = come.and_then(|()| socket.recv_from(&mut heard))
                        && heard[..length] == *QUESTION
                        && is_near(from.ip())
                    {
                        let _ = socket.send_to(&answer, from);
                    }
                }
            })?;
        Ok(Self(stop))
    }
}

impl Drop for Answerer {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn is_near(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            v4.is_private() || v4.is_link_local() || v4.is_loopback() || is_in_tunnel(v4)
        }
        IpAddr::V6(_) => false,
    }
}

/// Whether it is one of the addresses that Tailscale, NetBird and the like give to the devices of an account.
pub(crate) fn is_in_tunnel(address: Ipv4Addr) -> bool {
    address.octets()[0] == 100 && address.octets()[1] & 0xc0 == 64
}

/// Asks for stations at the usual port and waits so long for answers: everybody in the networks of this computer, and the
/// other devices of its Tailscale or NetBird.
pub fn find(wait: Duration) -> io::Result<Vec<Found>> {
    let far = std::thread::spawn(move || {
        let peers = peers();
        let peers: Vec<_> = peers.into_iter().map(at_usual_port).collect();
        match peers.is_empty() {
            true => Ok(Vec::new()),
            false => ask(&peers, wait),
        }
    });
    let near = ask(&neighbours(), wait);
    // Those near come first: the way through a tunnel is longer.
    let far = far.join().ok().and_then(Result::ok).unwrap_or_default();
    match near {
        Ok(near) => Ok(together(near, far)),
        Err(e) if far.is_empty() => Err(e),
        Err(_) => Ok(far),
    }
}

/// Without those in the tunnel that also answered from near. Stations that nobody gave a name cannot be told apart.
fn together(near: Vec<Found>, far: Vec<Found>) -> Vec<Found> {
    let is_other = |f: &Found| {
        near.iter()
            .all(|n| n.address != f.address && (n.name != f.name || f.name == UNNAMED))
    };
    let far: Vec<Found> = far.into_iter().filter(is_other).collect();
    near.into_iter().chain(far).collect()
}

fn at_usual_port(address: Ipv4Addr) -> SocketAddr {
    (address, DEFAULT_PORT).into()
}

/// Whom to ask in the networks of this computer.
///
/// A question to everybody at once is not enough: with several networks it only goes into one of them, a firewall such as
/// ufw lets no answer to it in, and a phone may not ask that way. So each address is asked by itself too.
fn neighbours() -> Vec<SocketAddr> {
    // This computer hears itself only when it is asked by name.
    let mut whom = vec![Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST];
    for interface in if_addrs::get_if_addrs().unwrap_or_default() {
        let if_addrs::IfAddr::V4(v4) = &interface.addr else {
            continue;
        };
        if !v4.ip.is_private() || is_made_up(&interface.name) {
            continue;
        }
        whom.extend(v4.broadcast);
        whom.extend(around(v4.ip, v4.netmask));
    }
    let mut seen = std::collections::HashSet::new();
    whom.retain(|a| seen.insert(*a));
    whom.into_iter().map(at_usual_port).collect()
}

/// Networks of containers and virtual machines on this computer.
fn is_made_up(interface: &str) -> bool {
    ["docker", "br-", "veth", "virbr", "podman", "vmnet", "cni"]
        .iter()
        .any(|kind| interface.starts_with(kind))
}

/// The other addresses of a network. Of a large one only the part around the own address.
fn around(own: Ipv4Addr, mask: Ipv4Addr) -> impl Iterator<Item = Ipv4Addr> {
    let mask = u32::from(mask) | LARGEST;
    let first = u32::from(own) & mask;
    let last = first | !mask;
    (first.saturating_add(1)..last)
        .map(Ipv4Addr::from)
        .filter(move |a| *a != own)
}

fn ask(whom: &[SocketAddr], wait: Duration) -> io::Result<Vec<Found>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    let mut sent = Vec::with_capacity(whom.len());
    for some in whom.chunks(AT_ONCE) {
        sent.extend(some.iter().map(|a| socket.send_to(QUESTION, a)));
        if whom.len() > AT_ONCE {
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    // Without a network the first way fails, but this computer still answers.
    if sent.iter().all(Result::is_err) {
        sent.into_iter().collect::<io::Result<Vec<_>>>()?;
    }
    let end = Instant::now() + wait;
    let mut found: Vec<Found> = Vec::new();
    let mut heard = [0; 256];
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        // Windows reports here that nobody listens at one of the addresses.
        let come = arrives(&socket, left);
        let Ok((length, from)) = come.and_then(|()| socket.recv_from(&mut heard)) else {
            continue;
        };
        if let Some(one) = read(&heard[..length], from.ip())
            && !found.contains(&one)
        {
            found.push(one);
        }
    }
    // A station on this computer answers at both of its addresses.
    let elsewhere: Vec<String> = found
        .iter()
        .filter(|f| !f.address.contains("//127."))
        .map(|f| f.name.clone())
        .collect();
    found.retain(|f| !f.address.contains("//127.") || !elsewhere.contains(&f.name));
    found.sort_by(|a, b| (&a.name, &a.address).cmp(&(&b.name, &b.address)));
    Ok(found)
}

fn read(answer: &[u8], from: IpAddr) -> Option<Found> {
    let rest = answer.strip_prefix(ANSWER)?;
    let (port, name) = rest.split_first_chunk()?;
    let name: String = std::str::from_utf8(name).ok()?.into();
    if name.chars().any(char::is_control) || name.len() > LONGEST {
        return None;
    }
    Some(Found {
        name,
        address: format!("{SCHEME}{from}:{}", u16::from_be_bytes(*port)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_station_answers_with_its_name() {
        let free = UdpSocket::bind("127.0.0.1:0").unwrap();
        let station = free.local_addr().unwrap();
        drop(free);
        let answerer = Answerer::start(station, "Shack\nof Q0ABC").unwrap();
        let found = ask(&[station], Duration::from_millis(400)).unwrap();
        let expected = Found {
            name: "Shackof Q0ABC".into(),
            address: format!("station://{station}"),
        };
        assert_eq!(found, [expected]);
        drop(answerer);
    }

    #[test]
    fn strangers_get_no_answer_and_give_none() {
        for (address, near) in [
            ("192.168.1.4", true),
            ("127.0.0.1", true),
            ("100.64.0.9", true),
            ("100.128.0.9", false),
            ("8.8.8.8", false),
            ("::1", false),
        ] {
            assert_eq!(is_near(address.parse().unwrap()), near, "{address}");
        }
        let ip = "192.0.2.1".parse().unwrap();
        for answer in [
            &b"hello"[..],
            ANSWER,
            &[ANSWER, b"\x01"].concat(),
            &[ANSWER, b"\x01\x02a\nb"].concat(),
            &[ANSWER, b"\x01\x02\xff"].concat(),
        ] {
            assert_eq!(read(answer, ip), None);
        }
    }

    #[test]
    fn everybody_in_the_network_is_asked() {
        let all = |own: &str, mask: &str| -> Vec<Ipv4Addr> {
            around(own.parse().unwrap(), mask.parse().unwrap()).collect()
        };
        let home = all("192.168.1.20", "255.255.255.0");
        assert_eq!(home.len(), 253);
        assert_eq!(home[0], Ipv4Addr::new(192, 168, 1, 1));
        assert!(!home.contains(&Ipv4Addr::new(192, 168, 1, 20)));
        let large = all("10.1.6.7", "255.0.0.0");
        assert_eq!(large.len(), 1021);
        assert_eq!(large[0], Ipv4Addr::new(10, 1, 4, 1));
        assert_eq!(all("10.0.0.1", "255.255.255.252").len(), 1);
        assert!(all("10.0.0.1", "255.255.255.255").is_empty());
        assert!(is_made_up("docker0") && !is_made_up("enp5s0"));
    }

    #[test]
    fn a_station_stands_there_once() {
        let one = |name: &str, address: &str| Found {
            name: name.into(),
            address: format!("station://{address}:7388"),
        };
        let near = vec![one("Shack", "192.168.1.4"), one(UNNAMED, "192.168.1.5")];
        let far = vec![
            one("Shack", "100.64.0.4"),
            one(UNNAMED, "100.64.0.5"),
            one("Hill", "100.64.0.6"),
        ];
        let names: Vec<_> = together(near, far).into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["Shack", UNNAMED, UNNAMED, "Hill"]);
    }
}
