// SPDX-License-Identifier: MPL-2.0

//! Who is at the door, and the encryption of what is said after that.
//!
//! Both sides show with SPAKE2 that they know the password, without saying it. Whoever listens, or pretends to be one of
//! them, can try one password for each connection and nothing afterwards, so even a password that people can remember
//! holds. From the same exchange comes a new key for each direction, used with ChaCha20-Poly1305 and a counter. A
//! recorded connection cannot be read later either, not even by somebody who learns the password then.

use std::io;

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{digest, hkdf};
use spake2::{Ed25519Group, Identity, Password, Spake2};

/// What each side sends for the exchange.
pub const EXCHANGE: usize = 33;
/// A password of one's own has at least so many characters.
pub const SHORTEST_PASSWORD: usize = 10;

const APP: &[u8] = b"perfect-sdr app";
const STATION: &[u8] = b"perfect-sdr station";
const MARK: &[u8] = b"perfect-sdr mark";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    App,
    Station,
}

/// One side of the exchange, until the other one has answered.
pub struct Exchange {
    side: Side,
    state: Spake2<Ed25519Group>,
    said: Vec<u8>,
}

/// Seals what this side says.
pub struct Sealer(Cipher);
/// Opens what the other side says.
pub struct Opener(Cipher);

impl Exchange {
    /// Also returns what the other side has to get.
    pub fn new(side: Side, password: &str) -> (Self, Vec<u8>) {
        let password = Password::new(password.trim().as_bytes());
        let (app, station) = (Identity::new(APP), Identity::new(STATION));
        let (state, said) = match side {
            Side::App => Spake2::<Ed25519Group>::start_a(&password, &app, &station),
            Side::Station => Spake2::<Ed25519Group>::start_b(&password, &app, &station),
        };
        let exchange = Self {
            side,
            state,
            said: said.clone(),
        };
        (exchange, said)
    }

    /// The keys. With a wrong password they do not fit those of the other side, which shows at the first message.
    pub fn finish(self, heard: &[u8]) -> io::Result<(Sealer, Opener)> {
        let (sealer, opener, _) = self.finish_marked(heard)?;
        Ok((sealer, opener))
    }

    /// The keys, and a mark that is the same on both sides only if nobody stands between them.
    pub fn finish_marked(self, heard: &[u8]) -> io::Result<(Sealer, Opener, [u8; 8])> {
        let secret = self
            .state
            .finish(heard)
            .map_err(|_| wrong("the other side does not follow the protocol"))?;
        let (app, station) = match self.side {
            Side::App => (self.said.as_slice(), heard),
            Side::Station => (heard, self.said.as_slice()),
        };
        // Everything that was said is part of the keys, so nobody can have changed it on the way.
        let said = digest::digest(&digest::SHA256, &[app, station].concat());
        let root = hkdf::Salt::new(hkdf::HKDF_SHA256, said.as_ref()).extract(&secret);
        let (to_station, to_app) = (Cipher::new(&root, STATION)?, Cipher::new(&root, APP)?);
        let mut long = [0; 32];
        root.expand(&[MARK], hkdf::HKDF_SHA256)
            .and_then(|m| m.fill(&mut long))
            .map_err(|_| wrong("no mark could be made"))?;
        let mut mark = [0; 8];
        mark.copy_from_slice(&long[..8]);
        Ok(match self.side {
            Side::App => (Sealer(to_station), Opener(to_app), mark),
            Side::Station => (Sealer(to_app), Opener(to_station), mark),
        })
    }
}

struct Cipher {
    key: LessSafeKey,
    /// Messages so far. Never used twice with a key, which belongs to one direction of one connection.
    count: u64,
}

impl Cipher {
    fn new(root: &hkdf::Prk, to: &[u8]) -> io::Result<Self> {
        let failed = |_| wrong("no key could be made");
        let mut key = [0; 32];
        root.expand(&[to], hkdf::HKDF_SHA256)
            .and_then(|k| k.fill(&mut key))
            .map_err(failed)?;
        let key = UnboundKey::new(&CHACHA20_POLY1305, &key).map_err(failed)?;
        Ok(Self {
            key: LessSafeKey::new(key),
            count: 0,
        })
    }

    fn nonce(&mut self) -> Nonce {
        let mut nonce = [0; NONCE_LEN];
        nonce[..8].copy_from_slice(&self.count.to_le_bytes());
        self.count += 1;
        Nonce::assume_unique_for_key(nonce)
    }
}

impl Sealer {
    pub fn seal(&mut self, message: &mut Vec<u8>) -> io::Result<()> {
        let nonce = self.0.nonce();
        self.0
            .key
            .seal_in_place_append_tag(nonce, Aad::empty(), message)
            .map_err(|_| wrong("the message is too long"))
    }
}

impl Opener {
    /// Fails if it was changed, left out, repeated or sealed with another password.
    pub fn open(&mut self, message: &mut Vec<u8>) -> io::Result<()> {
        let nonce = self.0.nonce();
        let length = self
            .0
            .key
            .open_in_place(nonce, Aad::empty(), message)
            .map_err(|_| wrong("a message cannot be decrypted"))?
            .len();
        message.truncate(length);
        Ok(())
    }
}

fn wrong(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// Whether it looks like one that [`new_password`] has made.
pub fn is_new_password(text: &str) -> bool {
    text.split('-').count() == 4
        && text
            .split('-')
            .all(|g| g.len() == 4 && g.bytes().all(|b| LETTERS.contains(&b)))
}

/// A password that nobody guesses, in groups that can be read out and typed. Without letters that look alike.
pub fn new_password() -> String {
    let mut random = [0; 16];
    SystemRandom::new()
        .fill(&mut random)
        .expect("the system has random numbers");
    let letters: Vec<char> = random
        .iter()
        .map(|b| LETTERS[usize::from(b % 32)].into())
        .collect();
    let groups: Vec<String> = letters.chunks(4).map(|g| g.iter().collect()).collect();
    groups.join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meet(app: &str, station: &str) -> ((Sealer, Opener), (Sealer, Opener)) {
        let (a, from_app) = Exchange::new(Side::App, app);
        let (b, from_station) = Exchange::new(Side::Station, station);
        assert_eq!((from_app.len(), from_station.len()), (EXCHANGE, EXCHANGE));
        (
            a.finish(&from_station).unwrap(),
            b.finish(&from_app).unwrap(),
        )
    }

    #[test]
    fn the_same_password_opens() {
        let ((mut say, mut hear), (mut answer, mut listen)) = meet("abcd-efgh", " abcd-efgh ");
        for text in ["CQ", "", "CQ"] {
            let mut message = text.as_bytes().to_vec();
            say.seal(&mut message).unwrap();
            assert!(text.is_empty() || !message.starts_with(text.as_bytes()));
            listen.open(&mut message).unwrap();
            assert_eq!(message, text.as_bytes());
            answer.seal(&mut message).unwrap();
            hear.open(&mut message).unwrap();
            assert_eq!(message, text.as_bytes());
        }
    }

    #[test]
    fn everything_else_does_not() {
        let ((mut say, _), (_, mut listen)) = meet("abcd-efgh", "abcd-efgi");
        let mut message = b"CQ".to_vec();
        say.seal(&mut message).unwrap();
        assert!(listen.open(&mut message).is_err());

        // Changed on the way, repeated, and back to the sender.
        let ((mut say, mut hear), (_, mut listen)) = meet("abcd-efgh", "abcd-efgh");
        let mut message = b"CQ".to_vec();
        say.seal(&mut message).unwrap();
        assert!(hear.open(&mut message.clone()).is_err());
        assert!(listen.open(&mut message.clone()).is_ok());
        assert!(listen.open(&mut message).is_err());
        let ((mut say, _), (_, mut listen)) = meet("abcd-efgh", "abcd-efgh");
        let mut message = b"CQ".to_vec();
        say.seal(&mut message).unwrap();
        message[0] ^= 1;
        assert!(listen.open(&mut message).is_err());
    }

    #[test]
    fn both_have_the_same_mark_unless_somebody_is_between_them() {
        let marks = || {
            let (a, from_app) = Exchange::new(Side::App, "x");
            let (b, from_station) = Exchange::new(Side::Station, "x");
            let app = a.finish_marked(&from_station).unwrap().2;
            (app, b.finish_marked(&from_app).unwrap().2)
        };
        let (app, station) = marks();
        assert_eq!(app, station);
        assert_ne!(marks().0, app);
    }

    #[test]
    fn the_keys_are_never_the_same() {
        let sealed = || {
            let ((mut say, _), _) = meet("abcd-efgh", "abcd-efgh");
            let mut message = b"CQ".to_vec();
            say.seal(&mut message).unwrap();
            message
        };
        assert_ne!(sealed(), sealed());
    }

    #[test]
    fn makes_passwords() {
        let one = new_password();
        assert_eq!(one.len(), 19);
        assert!(one.len() >= SHORTEST_PASSWORD && one != new_password());
        assert!(is_new_password(&one), "{one}");
        assert!(!is_new_password("abcd-efgh-ijkl-mnop"));
    }
}
