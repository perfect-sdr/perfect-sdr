// SPDX-License-Identifier: MPL-2.0

//! A new device gets in without the password, if the owner says yes on a device that is connected already.
//!
//! The new device knocks: it makes keys with the station without a password, and both make a short number from those keys.
//! The station shows that number, the name of the device and its address to the devices of the owner. The owner compares the
//! number with the one on the new device and allows it, and the new device gets a code of its own over the encrypted line,
//! as somebody gets whom the owner lets in by name. So there is nothing to type, and the access can be taken back.
//!
//! Without a password anybody in between could make keys with both sides. The number is what shows that: it differs then.
//! The new device says a fingerprint of its part before it sees the part of the station, and has to keep to it, so nobody
//! can try parts until the numbers are the same.

use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use ring::digest;
use serde_json::{Value, json};

use crate::message::clean;

/// So long a device waits for the owner.
pub const PATIENCE: Duration = Duration::from_secs(120);
/// So many wait at the same time, each from another address.
const MOST: usize = 3;
/// A station whose owner has not been there for so long has nobody to ask.
const WATCHED: Duration = Duration::from_secs(5);
const LONGEST_NAME: usize = 40;
/// Everybody knows it. It only stands where the password would.
pub(crate) const NO_PASSWORD: &str = "perfect-sdr knock";

/// A device that waits to be let in, as the owner sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Knock {
    pub id: u64,
    /// What the device calls itself. Anybody can say any name.
    pub name: String,
    /// The address it comes from.
    pub from: String,
    /// The same digits stand on the device, if nobody is in between.
    pub code: String,
}

impl Knock {
    pub fn json(&self) -> Value {
        json!({"id": self.id, "name": self.name, "from": self.from, "code": self.code})
    }

    pub fn read(v: &Value) -> Option<Self> {
        let text = |key: &str| v[key].as_str().map(clean);
        Some(Self {
            id: v["id"].as_u64()?,
            name: text("name")?,
            from: text("from")?,
            code: text("code")?,
        })
    }
}

/// What the device says first: a fingerprint of its part of the exchange.
pub(crate) fn promise(said: &[u8]) -> [u8; 32] {
    let sum = digest::digest(&digest::SHA256, &[NO_PASSWORD.as_bytes(), said].concat());
    let mut promise = [0; 32];
    promise.copy_from_slice(sum.as_ref());
    promise
}

/// Six digits that people can compare, in two groups.
pub(crate) fn digits(mark: [u8; 8]) -> String {
    let number = u64::from_le_bytes(mark) % 1_000_000;
    format!("{:03} {:03}", number / 1000, number % 1000)
}

/// A name that can stand in a list and in a code.
pub(crate) fn device_name(name: &str) -> String {
    let is_fine = |c: &char| !c.is_control() && *c != '/';
    let name: String = name.trim().chars().filter(is_fine).collect();
    let name: String = name.trim().chars().take(LONGEST_NAME).collect();
    match name.trim() {
        "" => "A device without a name".into(),
        name => name.into(),
    }
}

struct Entry {
    knock: Knock,
    address: IpAddr,
    answer: SyncSender<Option<String>>,
}

/// Those who wait at a station for the owner.
pub struct Waiting {
    all: Mutex<Vec<Entry>>,
    next: AtomicU64,
    /// When a device of the owner looked the last time.
    looked: Mutex<Option<Instant>>,
}

impl Default for Waiting {
    fn default() -> Self {
        Self {
            all: Mutex::default(),
            next: AtomicU64::new(1),
            looked: Mutex::default(),
        }
    }
}

impl Waiting {
    fn all(&self) -> std::sync::MutexGuard<'_, Vec<Entry>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a device of the owner is connected, so that there is somebody to ask.
    pub fn is_watched(&self) -> bool {
        let looked = self.looked.lock().unwrap_or_else(PoisonError::into_inner);
        looked.is_some_and(|at| at.elapsed() < WATCHED)
    }

    /// For a device of the owner: who waits. The station calls it all the time while one is connected.
    pub fn list(&self) -> Vec<Knock> {
        let mut looked = self.looked.lock().unwrap_or_else(PoisonError::into_inner);
        *looked = Some(Instant::now());
        self.all().iter().map(|e| e.knock.clone()).collect()
    }

    /// The name of the one with this number, if it still waits.
    pub fn name_of(&self, id: u64) -> Option<String> {
        let all = self.all();
        let found = all.iter().find(|e| e.knock.id == id);
        found.map(|e| e.knock.name.clone())
    }

    /// The owner has decided. `Some` is the code the device comes with from now on. `false` if it waits no more.
    pub fn decide(&self, id: u64, code: Option<String>) -> bool {
        let mut all = self.all();
        let Some(place) = all.iter().position(|e| e.knock.id == id) else {
            return false;
        };
        all.remove(place).answer.send(code).is_ok()
    }

    /// A device begins to wait. `None` if too many do, or one from the same address already.
    pub(crate) fn enter(
        &self,
        name: &str,
        address: IpAddr,
        code: String,
    ) -> Option<(u64, Receiver<Option<String>>)> {
        let mut all = self.all();
        if all.len() >= MOST || all.iter().any(|e| e.address == address) {
            return None;
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (answer, verdict) = sync_channel(1);
        all.push(Entry {
            knock: Knock {
                id,
                name: device_name(name),
                from: address.to_canonical().to_string(),
                code,
            },
            address,
            answer,
        });
        Some((id, verdict))
    }

    /// It has gone away, or waited too long.
    pub(crate) fn leave(&self, id: u64) {
        self.all().retain(|e| e.knock.id != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(last: u8) -> IpAddr {
        IpAddr::from([192, 0, 2, last])
    }

    #[test]
    fn few_wait_and_each_is_answered_once() {
        let waiting = Waiting::default();
        assert!(!waiting.is_watched());
        assert!(waiting.list().is_empty());
        assert!(waiting.is_watched());
        let (first, verdict) = waiting
            .enter(" Phone/\u{7} ", ip(1), "123 456".into())
            .unwrap();
        // Not twice from one address, and not more than a few.
        assert!(waiting.enter("Phone", ip(1), String::new()).is_none());
        let (second, _gone) = waiting.enter("", ip(2), String::new()).unwrap();
        let (third, refused) = waiting
            .enter(&"x".repeat(99), ip(3), String::new())
            .unwrap();
        assert!(waiting.enter("Fourth", ip(4), String::new()).is_none());
        let list = waiting.list();
        assert_eq!(
            list[0],
            Knock {
                id: first,
                name: "Phone".into(),
                from: "192.0.2.1".into(),
                code: "123 456".into(),
            }
        );
        assert_eq!(list[1].name, "A device without a name");
        assert_eq!(list[2].name.len(), LONGEST_NAME);
        assert_eq!(Knock::read(&list[0].json()), Some(list[0].clone()));
        assert_eq!(waiting.name_of(first).as_deref(), Some("Phone"));

        assert!(waiting.decide(first, Some("Phone/abcd".into())));
        assert_eq!(verdict.recv().unwrap().as_deref(), Some("Phone/abcd"));
        assert!(!waiting.decide(first, None));
        assert!(waiting.decide(third, None));
        assert_eq!(refused.recv().unwrap(), None);
        waiting.leave(second);
        assert!(waiting.list().is_empty() && waiting.name_of(second).is_none());
    }

    #[test]
    fn digits_are_read_out_in_two_groups() {
        assert_eq!(digits(1_002_003_u64.to_le_bytes()), "002 003");
        assert_eq!(digits(u64::MAX.to_le_bytes()).len(), 7);
        assert_ne!(promise(b"a"), promise(b"b"));
    }
}
