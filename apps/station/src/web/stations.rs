// SPDX-License-Identifier: MPL-2.0

//! Other stations that the page shows too, such as those of a club. This station asks them, not the browser of the visitor, so that
//! nobody has to tell them an address, and a page with encryption can show one without.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use perfect_sdr_propagation::{Point, distance};
use serde_json::{Value, json};
use toml::Table;
use ureq::Agent;

use super::decodes::point;
use crate::config::{only, string};
use crate::lock;

const MOST: usize = 30;
/// How often they are asked while somebody looks, and how long that counts.
const EVERY: Duration = Duration::from_secs(30);
/// After the first time. A radio that nobody has used needs a moment before it knows what is on the air.
const SOON: Duration = Duration::from_secs(8);
const LOOKING: Duration = Duration::from_secs(90);
/// So long one may think.
const PATIENCE: Duration = Duration::from_secs(8);
/// Largest answer in bytes.
const LARGEST: u64 = 512 * 1024;
/// Of one station.
const BANDS: usize = 24;
const SIGNALS: usize = 40;
const CALLS: usize = 150;

#[derive(Clone, Debug, PartialEq)]
pub struct Friend {
    /// Empty takes the one that it has itself.
    pub name: String,
    /// Ends with a slash.
    pub link: String,
}

impl Friend {
    /// All of `[[public.station]]`.
    pub fn read_all(table: &Table) -> Result<Vec<Self>, String> {
        let all = match table.get("station") {
            None => return Ok(Vec::new()),
            Some(all) => all.as_array(),
        };
        let all = all.ok_or("stations have to be written as [[public.station]]")?;
        if all.len() > MOST {
            return Err(format!("[public] can have {MOST} other stations at most"));
        }
        let all = all.iter().map(|one| {
            let one = one.as_table();
            Self::read(one.ok_or("[[public.station]] has to be a section")?)
                .map_err(|e| format!("in [[public.station]]: {e}"))
        });
        all.collect()
    }

    /// The name of its computer, without the port.
    pub fn host(&self) -> &str {
        let host = self.link.split('/').nth(2).unwrap_or_default();
        match host.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or_default(),
            None => host.split(':').next().unwrap_or_default(),
        }
    }

    fn read(table: &Table) -> Result<Self, String> {
        only(table, &["name", "link"])?;
        let word = |name| string(table, name, "").map(|t| t.trim().to_string());
        let link = word("link")?;
        // People copy it with the frequency behind.
        let link = link.split(['#', '?']).next().unwrap_or_default();
        let rest = link
            .strip_prefix("https://")
            .or(link.strip_prefix("http://"));
        if rest
            .is_none_or(|r| r.starts_with('/') || r.is_empty() || r.contains(char::is_whitespace))
        {
            return Err("link has to begin with https:// or http://".into());
        }
        Ok(Self {
            name: word("name")?,
            link: format!("{}/", link.trim_end_matches('/')),
        })
    }
}

/// What the others say, asked again and again in a thread of its own while somebody looks.
pub struct Stations {
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
}

struct Inner {
    all: Vec<Friend>,
    here: Option<Point>,
    agent: Agent,
    told: Mutex<Vec<Value>>,
    /// When somebody looked the last time.
    looked: Mutex<Option<Instant>>,
    /// The same for the callsigns, for which the others have to read all the time.
    reads: Mutex<Option<Instant>>,
    stops: AtomicBool,
}

impl Stations {
    /// `None` without any. `here` is where this station is.
    pub fn start(all: Vec<Friend>, here: Option<Point>, agent: Agent) -> Option<Self> {
        if all.is_empty() {
            return None;
        }
        let told = all.iter().map(|f| f.json(&Default::default(), here));
        let inner = Arc::new(Inner {
            told: Mutex::new(told.collect()),
            all,
            here,
            agent,
            looked: Mutex::default(),
            reads: Mutex::default(),
            stops: AtomicBool::new(false),
        });
        let inside = inner.clone();
        let thread = std::thread::Builder::new()
            .name("other-stations".into())
            .spawn(move || inside.run())
            .ok()?;
        Some(Self {
            inner,
            thread: Some(thread),
        })
    }

    /// The newest that is known. From now on it is kept up for a while, with `reads` also the callsigns.
    pub fn json(&self, reads: bool) -> String {
        if reads {
            *lock(&self.inner.reads) = Some(Instant::now());
        }
        let was = lock(&self.inner.looked).replace(Instant::now());
        if was.is_none_or(|w| w.elapsed() > LOOKING)
            && let Some(thread) = &self.thread
        {
            thread.thread().unpark();
        }
        json!({"stations": *lock(&self.inner.told)}).to_string()
    }
}

impl Drop for Stations {
    fn drop(&mut self) {
        self.inner.stops.store(true, Ordering::Relaxed);
        // It may wait for an answer for a while, which nobody needs any more.
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
        }
    }
}

impl Inner {
    fn run(&self) {
        let mut pause = SOON;
        while !self.stops.load(Ordering::Relaxed) {
            let is_wanted = lock(&self.looked).is_some_and(|l| l.elapsed() < LOOKING);
            if !is_wanted {
                pause = SOON;
                std::thread::park_timeout(LOOKING);
                continue;
            }
            let reads = lock(&self.reads).is_some_and(|l| l.elapsed() < LOOKING);
            std::thread::scope(|scope| {
                for (i, friend) in self.all.iter().enumerate() {
                    scope.spawn(move || {
                        let told = friend.ask(&self.agent, reads);
                        lock(&self.told)[i] = friend.json(&told, self.here);
                    });
                }
            });
            let since = Instant::now();
            while since.elapsed() < pause && !self.stops.load(Ordering::Relaxed) {
                std::thread::park_timeout(pause.saturating_sub(since.elapsed()));
            }
            pause = EVERY;
        }
    }
}

impl Friend {
    fn ask(&self, agent: &Agent, reads: bool) -> [Value; 3] {
        let read = if reads { "decodes.json?ask=1" } else { "" };
        ["station.json", "now.json", read].map(|file| {
            if file.is_empty() {
                return Value::Null;
            }
            let asked = agent.get(format!("{}{file}", self.link)).config();
            let answer = asked.timeout_global(Some(PATIENCE)).build().call();
            let body = answer.ok().map(ureq::http::Response::into_body);
            let read = body.and_then(|mut b| b.with_config().limit(LARGEST).read_to_string().ok());
            let read = read.and_then(|text| serde_json::from_str(&text).ok());
            read.unwrap_or_default()
        })
    }

    /// Only what is known and of the right kind goes on to the visitors. It comes from another computer.
    fn json(&self, [station, now, read]: &[Value; 3], here: Option<Point>) -> Value {
        let word = |value: &Value, most: usize| -> String {
            let text = value.as_str().unwrap_or_default().trim();
            let text = text.chars().filter(|c| !c.is_control());
            text.take(most).collect()
        };
        let title = word(&station["title"], 80);
        let named = [&self.name, &title].into_iter().find(|n| !n.is_empty());
        let host = self.link.split('/').nth(2).unwrap_or_default();
        let locator = word(&station["locator"], 10);
        let there = point(&locator);
        let bands = station["bands"].as_array().into_iter().flatten();
        let bands = bands.take(BANDS).enumerate().filter_map(|(i, band)| {
            let (low, high) = (band["low"].as_f64()?, band["high"].as_f64()?);
            let signals = now["bands"][i]["signals"].as_array().into_iter().flatten();
            let signals = signals.take(SIGNALS).filter_map(|s| {
                Some(json!({
                    "frequency": s["frequency"].as_f64()?,
                    "above": s["above"].as_f64()?,
                    "mode": word(&s["mode"], 4),
                    "kind": word(&s["kind"], 10),
                }))
            });
            Some(json!({
                "name": word(&band["name"], 40),
                "low": low,
                "high": high,
                "is_measured": band["is_measured"] == true,
                // Older ones have only one band for each radio.
                "active": band["active"].as_bool().unwrap_or(true),
                "signals": signals.collect::<Vec<_>>(),
            }))
        });
        let bands: Vec<Value> = bands.collect();
        let heard = read["bands"].as_array().into_iter().flatten();
        let decodes = |b: &'_ Value| b["decodes"].as_array().cloned().unwrap_or_default();
        let heard = heard.take(BANDS).flat_map(decodes);
        let heard = heard.filter_map(|d| {
            Some(json!({
                "time": d["time"].as_f64()?,
                "dial": d["dial"].as_f64()?,
                "snr": d["snr"].as_f64()?,
                "from": d["from"].as_str().map(|_| word(&d["from"], 13))?,
                "grid": d["grid"].as_str().map(|_| word(&d["grid"], 6)),
                "country": d["country"].as_str().map(|_| word(&d["country"], 40)),
            }))
        });
        let heard: Vec<Value> = heard.collect();
        let newest = &heard[heard.len().saturating_sub(CALLS)..];
        json!({
            "heard": newest,
            "name": named.map_or(host, String::as_str),
            "link": self.link,
            // Another kind of page has no such answers, and is only a link.
            "is_there": !bands.is_empty(),
            "callsign": word(&station["callsign"], 20),
            "antenna": word(&station["antenna"], 120),
            "km": here.zip(there).map(|(a, b)| distance(a, b).round()),
            "locator": locator,
            "listeners": now["listeners"].as_u64(),
            "places": now["places"].as_u64(),
            "bands": bands,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Vec<Friend>, String> {
        Friend::read_all(&text.parse().unwrap())
    }

    #[test]
    fn reads_the_stations_of_a_club() {
        let all = read(
            "[[station]]\nname = \"Hill\"\nlink = \"https://hill.example/#f=7090&m=LSB\"\n\
             [[station]]\nlink = \"http://192.0.2.4:7389\"",
        );
        let all = all.unwrap();
        assert_eq!(all[0].link, "https://hill.example/");
        assert_eq!(all[1].link, "http://192.0.2.4:7389/");
        assert_eq!(
            (all[0].host(), all[1].host()),
            ("hill.example", "192.0.2.4")
        );
        assert_eq!(read("").unwrap(), []);
        for wrong in [
            "link = \"hill.example\"",
            "link = \"https:///x\"",
            "name = \"x\"",
            "code = 1",
        ] {
            assert!(read(&format!("[[station]]\n{wrong}")).is_err(), "{wrong}");
        }
    }

    #[test]
    fn what_others_say_is_not_believed() {
        let friend = &read("[[station]]\nlink = \"https://hill.example\"").unwrap()[0];
        let station = json!({
            "title": "Hill\u{7}\n", "locator": "JO31", "script": "<script>", "antenna": 7,
            "bands": [{"name": "40 m", "low": 7e6, "high": 7.2e6}, {"low": "x"}, 4],
        });
        let now = json!({
            "places": 10, "listeners": -2,
            "bands": [{"signals": [{"frequency": 7.09e6, "above": 30.0, "mode": "LSBLSB", "kind": "voice"}, {}]}],
        });
        let call =
            json!({"time": 1.0, "dial": 14.074e6, "snr": -7.0, "from": "Q1ABC", "text": "x"});
        let read = json!({"bands": [{"decodes": [call, {"from": "Q2ABC"}]}]});
        let here = point("JO62");
        let told = friend.json(&[station, now, read], here);
        assert_eq!(
            (&told["name"], &told["is_there"]),
            (&json!("Hill"), &json!(true))
        );
        assert_eq!(told["bands"].as_array().unwrap().len(), 1);
        assert_eq!(told["bands"][0]["signals"][0]["mode"], "LSBL");
        assert_eq!(told["bands"][0]["signals"].as_array().unwrap().len(), 1);
        assert_eq!(
            (&told["listeners"], &told["antenna"]),
            (&Value::Null, &json!(""))
        );
        assert!((300.0..600.0).contains(&told["km"].as_f64().unwrap()));
        assert!(told.get("script").is_none());
        assert_eq!(told["heard"].as_array().unwrap().len(), 1);
        assert_eq!(told["heard"][0]["from"], "Q1ABC");
        assert!(told["heard"][0].get("text").is_none());
        // A page of another kind.
        let told = friend.json(&Default::default(), here);
        assert_eq!(
            (&told["name"], &told["is_there"]),
            (&json!("hill.example"), &json!(false))
        );
    }
}
