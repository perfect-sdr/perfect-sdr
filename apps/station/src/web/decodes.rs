// SPDX-License-Identifier: MPL-2.0

//! The station reads FT8 and FT4 once for all visitors of a band, so that a hundred of them cost no more than one. It reads only
//! while somebody is there, or while a widget on another website shows what it reads.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use perfect_sdr_dsp::ft8::{FREQUENCIES, Protocol, TONES};
use perfect_sdr_dsp::{Mode, Processing};
use perfect_sdr_engine::{Gain, Slot, SlotChannel, SlotReader};
use perfect_sdr_entity::Countries;
use perfect_sdr_orbit::Location;
use perfect_sdr_propagation::{Point, distance};
use perfect_sdr_remote::Wanted;
use serde_json::{Value, json};

use super::ranges::Ranges;
use crate::lock;
use crate::room::{Radio, Who};

/// Messages that are kept, and for how long.
const MOST: usize = 1000;
const KEPT: f64 = 3600.0;
/// Callsigns whose place is remembered. It is sent only at the beginning of a contact.
const PLACES: usize = 5000;
/// So long after the last question a widget still counts as there.
const INTEREST: Duration = Duration::from_secs(90);

pub static COUNTRIES: LazyLock<Countries> = LazyLock::new(Countries::default);

/// What was read in a band. The server asks, and the thread of the radio writes.
#[derive(Default)]
pub struct Decodes(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    asked: Option<Instant>,
    /// The oldest is the first.
    all: VecDeque<Value>,
    /// The stations with Morse code of the last minute.
    morse: Vec<Value>,
}

impl Decodes {
    /// Whether a widget shows them.
    fn wants(&self) -> bool {
        let asked = lock(&self.0).asked;
        asked.is_some_and(|t| t.elapsed() < INTEREST)
    }

    /// The newest ones, the oldest of them first. `asks` keeps the station reading for a while.
    pub fn json(&self, count: usize, asks: bool) -> Vec<Value> {
        let mut inner = lock(&self.0);
        if asks {
            inner.asked = Some(Instant::now());
        }
        let first = inner.all.len().saturating_sub(count);
        inner.all.iter().skip(first).cloned().collect()
    }

    pub fn morse(&self) -> Vec<Value> {
        lock(&self.0).morse.clone()
    }

    pub fn keep_morse(&self, stations: &[Value]) {
        lock(&self.0).morse = stations.to_vec();
    }

    fn keep(&self, new: &[Value], now: f64) {
        let all = &mut lock(&self.0).all;
        all.extend(new.iter().cloned());
        while all.len() > MOST
            || (all.front()).is_some_and(|d| d["time"].as_f64().unwrap_or(0.0) < now - KEPT)
        {
            all.pop_front();
        }
    }
}

/// One frequency where the station reads.
struct Post {
    who: Who,
    channel: SlotChannel,
    /// Only while somebody wants it.
    reader: Option<SlotReader>,
    is_tuned: bool,
}

/// The frequencies of a band where the station reads, for the thread of its radio.
pub struct Posts {
    posts: Vec<Post>,
    pub decodes: Arc<Decodes>,
    home: Option<Point>,
    /// Where callsigns are, as they have said.
    places: HashMap<String, String>,
}

/// The frequencies with FT8 and FT4 of these that are open to visitors.
pub fn frequencies(
    protocols: &[Protocol],
    open: &Ranges,
    (low, high): (f64, f64),
) -> Vec<(Protocol, f64)> {
    let all = FREQUENCIES.iter().filter(|f| protocols.contains(&f.0));
    all.flat_map(|(protocol, all)| all.iter().map(|hz| (*protocol, *hz)))
        .filter(|(_, hz)| low <= *hz && *hz + 3000.0 <= high)
        .filter(|(_, hz)| open.allow(*hz, Mode::Usb, Some(3000.0)))
        .collect()
}

pub fn point(grid: &str) -> Option<Point> {
    Location::from_grid(grid).map(|l| (l.latitude, l.longitude))
}

impl Posts {
    /// `first` is the first of the guests that belong to it, and the following ones too. `grid` is where the station is.
    pub fn new(
        frequencies: Vec<(Protocol, f64)>,
        first: Who,
        grid: &str,
        decodes: Arc<Decodes>,
    ) -> Self {
        let posts = (first..).zip(frequencies);
        let posts = posts.map(|(who, (protocol, frequency))| Post {
            who,
            channel: SlotChannel {
                frequency,
                protocol,
                own: String::new(),
                wspr: false,
            },
            reader: None,
            is_tuned: false,
        });
        Self {
            posts: posts.collect(),
            decodes,
            home: point(grid),
            places: HashMap::new(),
        }
    }

    /// Whether a widget needs the radio.
    pub fn is_asked(&self) -> bool {
        self.decodes.wants()
    }

    /// Begins or ends to read. `usual` has the settings of the band.
    pub fn follow(&mut self, radio: &mut dyn Radio, reads: bool, usual: &Wanted) {
        for post in &mut self.posts {
            if !reads {
                if post.reader.take().is_some() {
                    radio.forget(post.who);
                }
                post.is_tuned = false;
                continue;
            }
            if post.reader.is_none() {
                post.reader = Some(SlotReader::new(post.channel.clone()));
            }
            if !post.is_tuned {
                let wanted = Wanted {
                    gain: Gain::Auto,
                    frequency: post.channel.frequency,
                    mode: Mode::Usb,
                    squelch_db: None,
                    processing: Processing {
                        width: Some(TONES.1),
                        ..Default::default()
                    },
                    ..usual.clone()
                };
                post.is_tuned = radio.want(post.who, &wanted, false);
            }
        }
    }

    /// Takes the sound since the last time, and gives what was read meanwhile.
    pub fn read(&mut self, radio: &mut dyn Radio) -> Vec<Value> {
        let now = SystemTime::now();
        let mut slots = Vec::new();
        for post in &self.posts {
            if let Some(reader) = &post.reader {
                let sound = radio.hear(post.who).sound;
                if !sound.is_empty() {
                    reader.push(sound, now);
                }
                slots.extend(reader.take());
            }
        }
        let new: Vec<Value> = slots.iter().flat_map(|slot| self.told(slot)).collect();
        if !new.is_empty() {
            self.decodes.keep(&new, seconds(now));
        }
        new
    }

    fn told(&mut self, slot: &Slot) -> Vec<Value> {
        let told = slot.decodes.iter().map(|decode| {
            let message = &decode.message;
            let from = message.from();
            if let (Some(from), Some(grid)) = (from, message.grid()) {
                if self.places.len() >= PLACES {
                    self.places.clear();
                }
                self.places.insert(from.into(), grid.into());
            }
            let grid = from.and_then(|from| self.places.get(from));
            let country = from.and_then(|from| COUNTRIES.find(from));
            let far = |to: Point| Some(distance(self.home?, to).round());
            // Without its grid locator only the middle of its country is known.
            let is_rough = grid.is_none();
            let place = match grid {
                Some(grid) => point(grid),
                None => country.as_ref().map(|c| (c.latitude, c.longitude)),
            };
            json!({
                "time": seconds(slot.start),
                "protocol": slot.protocol.name(),
                "dial": slot.frequency,
                "tone": decode.hz.round(),
                "snr": decode.snr.round(),
                "text": message.to_string(),
                "cq": message.is_cq(),
                "from": from,
                "grid": grid,
                "country": country.as_ref().map(|c| c.entity.name.as_str()),
                "continent": country.as_ref().map(|c| c.continent),
                "km": place.and_then(far),
                "rough": is_rough,
            })
        });
        told.collect()
    }
}

fn seconds(time: SystemTime) -> f64 {
    let since = time.duration_since(UNIX_EPOCH);
    since.unwrap_or_default().as_secs_f64().round()
}

#[cfg(test)]
mod tests {
    use perfect_sdr_dsp::ft8::{Decode, Message};

    use super::*;

    fn slot(start: f64, texts: &[&str]) -> Slot {
        let decodes = texts.iter().map(|text| {
            let message = Message::parse(text).unwrap();
            Decode {
                bits: message.write().unwrap(),
                message,
                snr: -12.4,
                late: 0.1,
                hz: 1500.2,
            }
        });
        Slot {
            number: 1,
            start: UNIX_EPOCH + Duration::from_secs_f64(start),
            protocol: Protocol::Ft8,
            frequency: 14.074e6,
            decodes: decodes.collect(),
            reports: Vec::new(),
        }
    }

    #[test]
    fn reads_only_where_visitors_may_listen() {
        let both = [Protocol::Ft8, Protocol::Ft4];
        let open = Ranges::default();
        let found = frequencies(&both, &open, (13.7e6, 14.6e6));
        assert_eq!(
            found,
            [(Protocol::Ft8, 14.074e6), (Protocol::Ft4, 14.080e6)]
        );
        assert_eq!(frequencies(&both[..1], &open, (13.7e6, 14.6e6)).len(), 1);
        assert_eq!(frequencies(&both, &open, (13.7e6, 14.075e6)), []);
        let closed = Ranges::read(["broadcast"]).unwrap();
        assert_eq!(frequencies(&both, &closed, (13.7e6, 14.6e6)), []);
    }

    #[test]
    fn says_where_somebody_is_and_remembers_it() {
        let decodes = Arc::new(Decodes::default());
        let mut posts = Posts::new(Vec::new(), 1, "JO62", decodes.clone());
        let first = posts.told(&slot(900.0, &["CQ K1ABC FN42", "K1ABC DL1ABC -05"]));
        assert_eq!(
            (&first[0]["cq"], &first[0]["from"]),
            (&json!(true), &json!("K1ABC"))
        );
        assert_eq!(first[0]["country"], "United States");
        let km = first[0]["km"].as_f64().unwrap();
        assert!((5900.0..6300.0).contains(&km), "{km}");
        assert_eq!(
            (&first[0]["rough"], &first[1]["rough"]),
            (&json!(false), &json!(true))
        );
        // Later it says no more where it is.
        let second = posts.told(&slot(930.0, &["DL1ABC K1ABC R-09"]));
        assert_eq!(second[0]["grid"], "FN42");
        assert_eq!(second[0]["km"].as_f64(), Some(km));

        decodes.keep(&first, 940.0);
        decodes.keep(&second, 940.0);
        assert_eq!(decodes.json(2, false).last(), second.last());
        assert!(!decodes.wants());
        assert_eq!(decodes.json(99, true).len(), 3);
        assert!(decodes.wants());
        decodes.keep(&[], 900.0 + KEPT + 10.0);
        assert_eq!(decodes.json(99, false), second);
    }
}
