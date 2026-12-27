// SPDX-License-Identifier: MPL-2.0

//! Finds stations in the own network: the app asks everybody, and stations answer with their name and port.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use perfect_sdr_source::station::{DEFAULT_PORT, SCHEME};
use perfect_sdr_wait::arrives;

const QUESTION: &[u8] = b"PSDR remote station?";
const ANSWER: &[u8] = b"PSDR remote station:";
/// Longest name in an answer, in bytes.
const LONGEST: usize = 100;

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
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        IpAddr::V6(_) => false,
    }
}

/// Asks the own network for stations at the usual port and waits so long for answers.
pub fn find(wait: Duration) -> io::Result<Vec<Found>> {
    // This computer hears itself only when it is asked by name.
    let near = [Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST];
    ask(&near.map(|a| SocketAddr::from((a, DEFAULT_PORT))), wait)
}

fn ask(whom: &[SocketAddr], wait: Duration) -> io::Result<Vec<Found>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    let sent: Vec<io::Result<usize>> = whom.iter().map(|a| socket.send_to(QUESTION, a)).collect();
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
}
