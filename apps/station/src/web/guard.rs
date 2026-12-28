// SPDX-License-Identifier: MPL-2.0

//! Who listens, who may not, and how much everybody has had. The owner sees it in the app.
//!
//! Addresses are only kept while somebody listens and until the next day begins, and in the list of those the owner has blocked.

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use perfect_sdr_engine::Mode;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::crowd::Wish;
use crate::{lock, save};

const DAY: f64 = 86_400.0;
/// So many days are remembered with their numbers.
const DAYS: usize = 60;
const MOST_BLOCKED: usize = 1000;
/// Between two times that the numbers are written down.
const REST: Duration = Duration::from_secs(600);

/// What the owner has set.
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    /// Most people at the same time from one address.
    pub each: usize,
    /// Most listening from one address in a day. `None` is no limit.
    pub daily: Option<Duration>,
    /// Who has touched nothing for so long gives the place to others, but only when the station is full.
    pub idle: Duration,
}

/// Why somebody has to go, in the words of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Full,
    Blocked,
    /// Too many from the same address.
    Many,
    /// The time of this day is over.
    Over,
    Idle,
}

impl Why {
    pub fn word(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Blocked => "blocked",
            Self::Many => "many",
            Self::Over => "over",
            Self::Idle => "idle",
        }
    }
}

fn now() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs_f64()
}

/// The address that counts for one home: with IPv6 every device has countless ones, but the first half stays the same.
pub fn home(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => Ipv6Addr::from_bits(v6.to_bits() >> 64 << 64).into(),
        v4 => v4,
    }
}

struct Here {
    address: IpAddr,
    /// The website that shows the page, if it is not the page itself.
    site: Option<String>,
    band: usize,
    began: f64,
    since: Instant,
    touched: Instant,
    /// Since when there is sound.
    hears: Option<Instant>,
    heard: Duration,
    tuned: Option<(f64, Mode)>,
    bytes: u64,
    /// Says why this one has to go.
    end: Option<oneshot::Sender<Why>>,
}

impl Here {
    fn heard(&self) -> Duration {
        self.heard + self.hears.map_or(Duration::ZERO, |h| h.elapsed())
    }

    fn send_away(&mut self, why: Why) {
        if let Some(end) = self.end.take() {
            let _ = end.send(why);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Block {
    address: IpAddr,
    since: f64,
    /// In seconds since 1970. `None` is for good.
    until: Option<f64>,
}

/// The numbers of one day, without anybody's address.
#[derive(Clone, Debug, Default, PartialEq)]
struct Day {
    /// Days since 1970, in UTC.
    day: u64,
    visits: u64,
    /// Listening of all together, in seconds.
    heard: f64,
    /// At the same time.
    most: usize,
    bytes: u64,
}

impl Day {
    fn json(&self) -> Value {
        json!({
            "day": self.day as f64 * DAY,
            "visits": self.visits,
            "heard": self.heard.round(),
            "most": self.most,
            "bytes": self.bytes,
        })
    }

    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            day: (value["day"].as_f64()? / DAY) as u64,
            visits: value["visits"].as_u64()?,
            heard: value["heard"].as_f64()?,
            most: value["most"].as_u64()? as usize,
            bytes: value["bytes"].as_u64()?,
        })
    }
}

#[derive(Default)]
struct Inner {
    here: BTreeMap<u64, Here>,
    next: u64,
    /// How long each address has listened today, without those who still do.
    spent: HashMap<IpAddr, Duration>,
    blocked: Vec<Block>,
    /// The last one is today.
    days: Vec<Day>,
    saved: Option<Instant>,
}

impl Inner {
    fn today(&mut self) -> &mut Day {
        let day = (now() / DAY) as u64;
        if self.days.last().is_none_or(|d| d.day != day) {
            self.spent.clear();
            self.days.push(Day {
                day,
                ..Default::default()
            });
            let old = self.days.len().saturating_sub(DAYS);
            self.days.drain(..old);
        }
        let last = self.days.len() - 1;
        &mut self.days[last]
    }

    /// Those from this address who are here now, and how long all from there have listened today.
    fn from(&self, address: IpAddr) -> (usize, Duration) {
        let here = || self.here.values().filter(|h| h.address == address);
        let spent = self.spent.get(&address).copied().unwrap_or_default();
        (here().count(), spent + here().map(Here::heard).sum())
    }

    fn is_blocked(&self, address: IpAddr) -> bool {
        let now = now();
        let mut blocked = self.blocked.iter();
        blocked.any(|b| b.address == address && b.until.is_none_or(|u| u > now))
    }
}

pub struct Guard {
    path: Option<PathBuf>,
    places: usize,
    limits: Limits,
    inner: Mutex<Inner>,
}

impl Guard {
    /// `path` is where it remembers whom the owner has blocked.
    pub fn new(places: usize, limits: Limits, path: Option<PathBuf>) -> Self {
        let mut inner = Inner::default();
        let text = path.as_ref().and_then(|p| std::fs::read(p).ok());
        if let Some(text) = text {
            match serde_json::from_slice::<Value>(&text) {
                Ok(value) => {
                    let list = |name: &str| value[name].as_array().cloned().unwrap_or_default();
                    let block = |b: &Value| {
                        Some(Block {
                            address: b["address"].as_str()?.parse().ok()?,
                            since: b["since"].as_f64()?,
                            until: b["until"].as_f64(),
                        })
                    };
                    inner.blocked = list("blocked").iter().filter_map(block).collect();
                    inner.days = list("days").iter().filter_map(Day::read).collect();
                }
                Err(e) => log::warn!("Whom the owner has blocked could not be read: {e}"),
            }
        }
        Self {
            path,
            places,
            limits,
            inner: Mutex::new(inner),
        }
    }

    pub fn count(&self) -> usize {
        lock(&self.inner).here.len()
    }

    /// Lets somebody in who wants to listen to this band. `site` is the other website they come through, with the most listeners it
    /// may bring at the same time.
    pub fn enter(
        self: &Arc<Self>,
        address: IpAddr,
        band: usize,
        site: Option<(&str, usize)>,
    ) -> Result<Ticket, Why> {
        let address = home(address);
        let mut inner = lock(&self.inner);
        inner.today();
        if inner.is_blocked(address) {
            return Err(Why::Blocked);
        }
        let (count, heard) = inner.from(address);
        // All who come through another program on this computer may look like that.
        let is_known = !address.is_loopback();
        if is_known && count >= self.limits.each {
            return Err(Why::Many);
        }
        if is_known && self.limits.daily.is_some_and(|most| heard >= most) {
            return Err(Why::Over);
        }
        if let Some((name, most)) = site {
            let there = inner
                .here
                .values()
                .filter(|h| h.site.as_deref() == Some(name));
            if there.count() >= most {
                return Err(Why::Full);
            }
        }
        if inner.here.len() >= self.places {
            // Whoever has forgotten the page goes, and the one who waits gets the place with the next try.
            let idle = inner.here.values_mut().filter(|h| h.end.is_some());
            let longest = idle.min_by_key(|h| h.touched);
            if let Some(idle) = longest.filter(|h| h.touched.elapsed() > self.limits.idle) {
                idle.send_away(Why::Idle);
            }
            return Err(Why::Full);
        }
        let (end, ended) = oneshot::channel();
        let id = inner.next;
        inner.next += 1;
        inner.here.insert(
            id,
            Here {
                address,
                site: site.map(|s| s.0.into()),
                band,
                began: now(),
                since: Instant::now(),
                touched: Instant::now(),
                hears: None,
                heard: Duration::ZERO,
                tuned: None,
                bytes: 0,
                end: Some(end),
            },
        );
        let count = inner.here.len();
        let today = inner.today();
        today.visits += 1;
        today.most = today.most.max(count);
        Ok(Ticket {
            id,
            guard: self.clone(),
            ended,
        })
    }

    /// Runs now and then. Sends away whose time is over.
    pub fn look(&self) {
        let mut inner = lock(&self.inner);
        inner.today();
        if let Some(most) = self.limits.daily {
            let all: Vec<IpAddr> = inner.here.values().map(|h| h.address).collect();
            for address in all {
                if !address.is_loopback() && inner.from(address).1 >= most {
                    let here = inner.here.values_mut();
                    here.filter(|h| h.address == address)
                        .for_each(|h| h.send_away(Why::Over));
                }
            }
        }
        if inner.saved.is_none_or(|s| s.elapsed() > REST) {
            // Not at the start, because there is nothing new then.
            let is_first = inner.saved.replace(Instant::now()).is_none();
            if !is_first {
                self.save(&inner);
            }
        }
    }

    fn save(&self, inner: &Inner) {
        let Some(path) = &self.path else { return };
        let blocked = inner
            .blocked
            .iter()
            .map(|b| json!({"address": b.address.to_string(), "since": b.since, "until": b.until}));
        let text = json!({
            "blocked": blocked.collect::<Vec<_>>(),
            "days": inner.days.iter().map(Day::json).collect::<Vec<_>>(),
        });
        if let Err(e) = save(path, &text.to_string()) {
            log::warn!("{}: {e}", path.display());
        }
    }

    /// Nobody from this address gets in for so many hours, or for good. It is an address, or the number of somebody who
    /// is here.
    pub fn block(&self, whom: &Value, hours: Option<f64>) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        let address = match whom {
            Value::Number(id) => {
                let here = id.as_u64().and_then(|id| inner.here.get(&id));
                here.ok_or("This listener has gone already")?.address
            }
            _ => {
                let text = whom.as_str().unwrap_or_default().trim();
                let address = text.parse().map_err(|_| "This is no internet address")?;
                home(address)
            }
        };
        if address.is_loopback() {
            return Err("This would block everybody who comes the same way".into());
        }
        let now = now();
        inner
            .blocked
            .retain(|b| b.address != address && b.until.is_none_or(|u| u > now));
        if inner.blocked.len() >= MOST_BLOCKED {
            return Err("Too many are blocked already".into());
        }
        let hours = hours.filter(|h| h.is_finite() && *h > 0.0);
        inner.blocked.push(Block {
            address,
            since: now,
            until: hours.map(|h| now + h * 3600.0),
        });
        let here = inner.here.values_mut();
        here.filter(|h| h.address == address)
            .for_each(|h| h.send_away(Why::Blocked));
        self.save(&inner);
        Ok(())
    }

    /// Lets this address in again.
    pub fn allow(&self, address: &str) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        let place = inner
            .blocked
            .iter()
            .position(|b| b.address.to_string() == address.trim());
        inner
            .blocked
            .remove(place.ok_or("This address is not blocked")?);
        self.save(&inner);
        Ok(())
    }

    /// Everything, for the owner. `bands` are their names.
    pub fn json(&self, bands: &[&str]) -> Value {
        let mut inner = lock(&self.inner);
        inner.today();
        let live = inner.here.values();
        let more: (f64, u64) = live.fold((0.0, 0), |sum, h| {
            (sum.0 + h.heard().as_secs_f64(), sum.1 + h.bytes)
        });
        let listeners = inner.here.iter().map(|(id, h)| {
            let rate = h.bytes as f64 / h.since.elapsed().as_secs_f64().max(1.0);
            json!({
                "id": id,
                "address": h.address.to_string(),
                "band": bands.get(h.band),
                "site": h.site,
                "since": h.began,
                "frequency": h.tuned.map(|t| t.0),
                "mode": h.tuned.map(|t| t.1.label()),
                "sound": h.hears.is_some(),
                "idle": h.touched.elapsed().as_secs(),
                "bytes_per_second": rate.round(),
            })
        });
        let now = now();
        let blocked = inner.blocked.iter();
        let blocked = blocked
            .filter(|b| b.until.is_none_or(|u| u > now))
            .map(|b| json!({"address": b.address.to_string(), "since": b.since, "until": b.until}));
        let mut days: Vec<Value> = inner.days.iter().rev().map(Day::json).collect();
        if let Some(today) = inner.days.last() {
            // Those who are still here count too.
            days[0]["heard"] = json!((today.heard + more.0).round());
            days[0]["bytes"] = json!(today.bytes + more.1);
        }
        json!({
            "listeners": listeners.collect::<Vec<_>>(),
            "places": self.places,
            "blocked": blocked.collect::<Vec<_>>(),
            "days": days,
        })
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.save(&lock(&self.inner));
    }
}

/// The place of somebody who listens, until it is dropped.
pub struct Ticket {
    id: u64,
    guard: Arc<Guard>,
    ended: oneshot::Receiver<Why>,
}

impl Ticket {
    fn with(&self, run: impl FnOnce(&mut Here)) {
        if let Some(here) = lock(&self.guard.inner).here.get_mut(&self.id) {
            run(here);
        }
    }

    /// The person has done something.
    pub fn touch(&self) {
        self.with(|h| h.touched = Instant::now());
    }

    pub fn follow(&self, wish: &Wish) {
        self.with(|h| {
            h.tuned = Some((wish.frequency, wish.mode));
            match (wish.sound, h.hears) {
                (true, None) => h.hears = Some(Instant::now()),
                (false, Some(since)) => {
                    h.heard += since.elapsed();
                    h.hears = None;
                }
                _ => {}
            }
        });
    }

    pub fn sent(&self, bytes: usize) {
        self.with(|h| h.bytes += bytes as u64);
    }

    /// Waits until this one has to go.
    pub async fn ended(&mut self) -> Why {
        match (&mut self.ended).await {
            Ok(why) => why,
            // Only once, so nobody asks again after it.
            Err(_) => std::future::pending().await,
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut inner = lock(&self.guard.inner);
        let Some(here) = inner.here.remove(&self.id) else {
            return;
        };
        // First, because a new day forgets who has listened how long.
        let today = inner.today();
        today.heard += here.heard().as_secs_f64();
        today.bytes += here.bytes;
        *inner.spent.entry(here.address).or_default() += here.heard();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        each: 2,
        daily: None,
        idle: Duration::from_secs(3600),
    };

    fn guard(places: usize, limits: Limits) -> Arc<Guard> {
        Arc::new(Guard::new(places, limits, None))
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn one_home_takes_only_its_share() {
        let guard = guard(10, LIMITS);
        // Devices of one home, each with an address of its own.
        let first = guard.enter(ip("2001:db8:1:2::5"), 0, None).unwrap();
        let _second = guard.enter(ip("2001:db8:1:2:aaaa::6"), 0, None).unwrap();
        let third = || guard.enter(ip("2001:db8:1:2::7"), 0, None).err();
        assert_eq!(third(), Some(Why::Many));
        assert!(guard.enter(ip("2001:db8:1:3::7"), 0, None).is_ok());
        drop(first);
        assert_eq!(third(), None);
        // They come through a program on this computer.
        let all: Vec<_> = (0..5)
            .map(|_| guard.enter(ip("127.0.0.1"), 0, None))
            .collect();
        assert!(all.iter().all(Result::is_ok));
    }

    #[test]
    fn who_is_idle_gives_the_place_only_when_it_is_needed() {
        let limits = Limits {
            idle: Duration::ZERO,
            ..LIMITS
        };
        let guard = guard(2, limits);
        let mut first = guard.enter(ip("192.0.2.1"), 0, None).unwrap();
        let mut second = guard.enter(ip("192.0.2.2"), 0, None).unwrap();
        first.touch();
        assert!(second.ended.try_recv().is_err());
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(guard.enter(ip("192.0.2.3"), 0, None).err(), Some(Why::Full));
        assert_eq!(second.ended.try_recv(), Ok(Why::Idle));
        assert!(first.ended.try_recv().is_err());
    }

    #[test]
    fn a_day_has_only_so_much_time() {
        let limits = Limits {
            daily: Some(Duration::from_millis(30)),
            ..LIMITS
        };
        let guard = guard(5, limits);
        let mut ticket = guard.enter(ip("192.0.2.1"), 0, None).unwrap();
        let wish = r#"{"frequency": 7090000, "mode": "LSB", "sound": true}"#;
        ticket.follow(&Wish::read(wish).unwrap());
        guard.look();
        assert!(ticket.ended.try_recv().is_err());
        std::thread::sleep(Duration::from_millis(40));
        guard.look();
        assert_eq!(ticket.ended.try_recv(), Ok(Why::Over));
        drop(ticket);
        assert_eq!(guard.enter(ip("192.0.2.1"), 0, None).err(), Some(Why::Over));
        assert!(guard.enter(ip("192.0.2.2"), 0, None).is_ok());
    }

    #[test]
    fn remembers_who_is_blocked() {
        let path = std::env::temp_dir().join(format!("psdr-guard-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let new = || Arc::new(Guard::new(5, LIMITS, Some(path.clone())));
        let guard = new();
        let mut ticket = guard.enter(ip("::ffff:192.0.2.1"), 0, None).unwrap();
        ticket.sent(1000);
        let id = guard.json(&["40 m"])["listeners"][0]["id"].clone();
        guard.block(&id, None).unwrap();
        guard.block(&json!("192.0.2.9"), Some(1.0)).unwrap();
        assert!(guard.block(&json!("127.0.0.1"), None).is_err());
        assert!(guard.block(&json!("me"), None).is_err());
        assert_eq!(ticket.ended.try_recv(), Ok(Why::Blocked));
        drop((ticket, guard));

        let guard = new();
        assert_eq!(
            guard.enter(ip("192.0.2.1"), 0, None).err(),
            Some(Why::Blocked)
        );
        assert_eq!(
            guard.enter(ip("192.0.2.9"), 0, None).err(),
            Some(Why::Blocked)
        );
        let told = guard.json(&[]);
        assert_eq!(told["blocked"][0]["until"], Value::Null);
        assert_eq!(told["days"][0]["visits"], 1);
        assert_eq!(told["days"][0]["bytes"], 1000);
        guard.allow("192.0.2.1").unwrap();
        assert!(guard.enter(ip("192.0.2.1"), 0, None).is_ok());
        drop(guard);
        std::fs::remove_file(&path).unwrap();
    }
}
