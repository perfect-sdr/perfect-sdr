// SPDX-License-Identifier: MPL-2.0

//! Who may control the app through MCP.
//!
//! Programs on this computer may, with the password if there is one. Other computers may only if their address is in the
//! list and there is a long password. As it travels without encryption, only addresses of private networks are taken.

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use http_body_util::{BodyExt, Full, combinators::BoxBody};
use hyper::body::Bytes;
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, WWW_AUTHENTICATE};
use hyper::{HeaderMap, Response, StatusCode};
use ring::digest::{SHA256, digest};

/// The names of the fields. The first one is a secret, see [`crate::sync::SECRETS`].
pub const PASSWORD: &str = "MCP password";
pub const ALLOWED: &str = "Computers that may connect";

/// Letters a password for other computers must have at least.
const LONG: usize = 12;
/// So many wrong passwords from another computer, and it has to wait.
const GUESSES: u32 = 5;
const WAIT: Duration = Duration::from_secs(60);

/// Networks that the internet does not reach, and those of Tailscale and the like.
const PRIVATE: [(Ipv4Addr, u8); 5] = [
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    (Ipv4Addr::new(100, 64, 0, 0), 10),
];

/// An address, or all that begin with the same bits.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Net {
    address: Ipv4Addr,
    bits: u8,
}

impl Net {
    fn parse(text: &str) -> Result<Self, String> {
        let wrong = || format!("{text} is no address such as 192.168.1.20 or 192.168.1.0/24");
        let (address, bits) = text.split_once('/').unwrap_or((text, "32"));
        let net = Self {
            address: address.parse().map_err(|_| wrong())?,
            bits: bits.parse().ok().filter(|b| *b <= 32).ok_or_else(wrong)?,
        };
        let private = PRIVATE.iter().any(|(address, bits)| {
            let all = Self {
                address: *address,
                bits: *bits,
            };
            all.bits <= net.bits && all.has(net.address)
        });
        match private {
            true => Ok(net),
            false => Err(format!("{text} is not in a private network")),
        }
    }

    fn has(&self, address: Ipv4Addr) -> bool {
        let other = u32::from(self.address) ^ u32::from(address);
        other
            .checked_shr(32 - u32::from(self.bits))
            .is_none_or(|rest| rest == 0)
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Access {
    password: String,
    others: Vec<Net>,
}

impl Access {
    /// From what is in the fields. If other computers are named but must not connect, also why.
    pub fn new(password: &str, allowed: &str) -> (Self, Option<String>) {
        let password = password.trim().to_string();
        let names = allowed.split(|c: char| c == ',' || c == ';' || c.is_whitespace());
        let others: Result<Vec<Net>, String> =
            names.filter(|n| !n.is_empty()).map(Net::parse).collect();
        let others =
            others.and_then(
                |others| match others.is_empty() || password.chars().count() >= LONG {
                    true => Ok(others),
                    false => Err(format!(
                        "Other computers need a password with at least {LONG} letters"
                    )),
                },
            );
        // With one mistake in the list nobody else gets in, so that it is noticed.
        let (others, problem) = match others {
            Ok(others) => (others, None),
            Err(problem) => (Vec::new(), Some(problem)),
        };
        (Self { password, others }, problem)
    }

    /// Whether other computers may connect.
    pub fn is_open(&self) -> bool {
        !self.others.is_empty()
    }

    pub fn password(&self) -> &str {
        &self.password
    }

    /// The address of this computer in the network of those that may connect. Nothing is sent to find it.
    pub fn own_address(&self) -> Option<Ipv4Addr> {
        let to = SocketAddrV4::new(self.others.first()?.address, 9);
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket.connect(to).ok()?;
        match socket.local_addr().ok()?.ip() {
            IpAddr::V4(own) if !own.is_loopback() && !own.is_unspecified() => Some(own),
            _ => None,
        }
    }
}

/// A password that nobody guesses, of letters and digits that look different from each other.
pub fn new_password() -> Result<String, String> {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let random: [u8; 24] = ring::rand::generate(&ring::rand::SystemRandom::new())
        .map_err(|_| "This computer gives no random numbers")?
        .expose();
    let letters = random.map(|b| char::from(LETTERS[usize::from(b) % LETTERS.len()]));
    Ok(letters.into_iter().collect())
}

type Answer = Response<BoxBody<Bytes, Infallible>>;

/// Stands before the server while it runs.
pub struct Guard {
    access: Access,
    /// Computers that had a wrong password: how often in a row, and when last.
    wrong: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

impl Guard {
    pub fn new(access: Access) -> Self {
        Self {
            access,
            wrong: Mutex::default(),
        }
    }

    pub fn may_connect(&self, from: IpAddr) -> bool {
        match from {
            _ if from.is_loopback() => true,
            IpAddr::V4(from) => self.access.others.iter().any(|net| net.has(from)),
            IpAddr::V6(_) => false,
        }
    }

    /// The answer to a request that must not reach the app.
    pub fn refuses(&self, from: IpAddr, headers: &HeaderMap) -> Option<Answer> {
        if self.access.password.is_empty() {
            return None;
        }
        let mut wrong = self.wrong.lock().unwrap_or_else(|e| e.into_inner());
        wrong.retain(|_, (_, last)| last.elapsed() < WAIT);
        if wrong.get(&from).is_some_and(|w| w.0 >= GUESSES) {
            let words = "Too many wrong passwords. Try again in a minute";
            return Some(answer(StatusCode::TOO_MANY_REQUESTS, words));
        }
        if self.knows_password(headers) {
            wrong.remove(&from);
            return None;
        }
        // A program here with an old password must not lock out the others here.
        if !from.is_loopback() {
            let count = wrong.get(&from).map_or(0, |w| w.0) + 1;
            wrong.insert(from, (count, Instant::now()));
            if count == GUESSES {
                log::warn!(target: "mcp", "A computer in the network sent {GUESSES} wrong passwords");
            }
        }
        let words = "The password is missing or wrong. It is in Perfect SDR, Settings, Control by other programs, and \
                     is sent as Authorization: Bearer PASSWORD";
        let mut answer = answer(StatusCode::UNAUTHORIZED, words);
        let kind = hyper::header::HeaderValue::from_static("Bearer");
        answer.headers_mut().insert(WWW_AUTHENTICATE, kind);
        Some(answer)
    }

    fn knows_password(&self, headers: &HeaderMap) -> bool {
        let given = headers.get(AUTHORIZATION).map(|v| v.as_bytes());
        let Some((kind, given)) = given.and_then(|g| g.split_at_checked(7)) else {
            return false;
        };
        // The sums take equally long to compare however much of the password is right, as far as anybody can use it.
        let sum = |text: &[u8]| digest(&SHA256, text);
        kind.eq_ignore_ascii_case(b"Bearer ")
            && sum(given.trim_ascii()).as_ref() == sum(self.access.password.as_bytes()).as_ref()
    }
}

fn answer(status: StatusCode, words: &'static str) -> Answer {
    let mut answer = Response::new(Full::new(Bytes::from_static(words.as_bytes())).boxed());
    *answer.status_mut() = status;
    let kind = hyper::header::HeaderValue::from_static("text/plain; charset=utf-8");
    answer.headers_mut().insert(CONTENT_TYPE, kind);
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "correct horse battery";

    fn bearer(password: &str) -> HeaderMap {
        let value = format!("Bearer {password}").parse().unwrap();
        HeaderMap::from_iter([(AUTHORIZATION, value)])
    }

    #[test]
    fn only_named_computers_connect() {
        let (access, problem) = Access::new(GOOD, "192.168.1.20, 10.1.0.0/16");
        assert_eq!(problem, None);
        assert!(access.is_open());
        let guard = Guard::new(access);
        let may = |from: &str| guard.may_connect(from.parse().unwrap());
        for from in ["127.0.0.1", "::1", "192.168.1.20", "10.1.255.3"] {
            assert!(may(from), "{from}");
        }
        for from in ["192.168.1.21", "10.2.0.1", "8.8.8.8", "fe80::1"] {
            assert!(!may(from), "{from}");
        }
    }

    #[test]
    fn stays_closed_when_something_is_wrong() {
        let closed = |password: &str, allowed: &str| {
            let (access, problem) = Access::new(password, allowed);
            assert!(!access.is_open(), "{allowed}");
            assert!(!Guard::new(access).may_connect("192.168.1.20".parse().unwrap()));
            problem
        };
        assert_eq!(closed("", ""), None);
        assert!(closed("", "192.168.1.20").unwrap().contains("password"));
        assert!(closed("short", "192.168.1.20").is_some());
        for wrong in [
            "192.168.1.20 nas",
            "192.168.1.0/33",
            "8.8.8.8",
            "0.0.0.0/0",
            "192.168.0.0/8",
            "172.32.0.1",
        ] {
            assert!(closed(GOOD, wrong).is_some(), "{wrong}");
        }
    }

    #[test]
    fn the_password_has_to_be_right() {
        let here = "127.0.0.1".parse().unwrap();
        let none = Guard::new(Access::default());
        assert!(none.refuses(here, &HeaderMap::new()).is_none());

        let guard = Guard::new(Access::new(GOOD, "").0);
        assert!(guard.refuses(here, &bearer(GOOD)).is_none());
        let basic = HeaderMap::from_iter([(AUTHORIZATION, "Basic abc".parse().unwrap())]);
        for headers in [
            HeaderMap::new(),
            basic,
            bearer(""),
            bearer("correct"),
            bearer(&format!("{GOOD}y")),
        ] {
            let answer = guard.refuses(here, &headers).unwrap();
            assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
        }
        // Programs on this computer are not locked out.
        for _ in 0..2 * GUESSES {
            guard.refuses(here, &bearer("x"));
        }
        assert!(guard.refuses(here, &bearer(GOOD)).is_none());
    }

    #[test]
    fn whoever_guesses_has_to_wait() {
        let guard = Guard::new(Access::new(GOOD, "192.168.1.0/24").0);
        let [guesser, other] = ["192.168.1.5", "192.168.1.6"].map(|a| a.parse().unwrap());
        for _ in 0..GUESSES {
            let answer = guard.refuses(guesser, &bearer("x")).unwrap();
            assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
        }
        let answer = guard.refuses(guesser, &bearer(GOOD)).unwrap();
        assert_eq!(answer.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(guard.refuses(other, &bearer(GOOD)).is_none());
        let before = Instant::now().checked_sub(WAIT);
        if let Some(before) = before {
            guard.wrong.lock().unwrap().get_mut(&guesser).unwrap().1 = before;
            assert!(guard.refuses(guesser, &bearer(GOOD)).is_none());
        }
    }

    #[test]
    fn makes_passwords_that_are_long_enough() {
        let [one, other] = [new_password().unwrap(), new_password().unwrap()];
        assert_ne!(one, other);
        assert!(Access::new(&one, "192.168.1.20").1.is_none());
    }
}
