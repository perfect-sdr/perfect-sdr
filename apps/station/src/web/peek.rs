// SPDX-License-Identifier: MPL-2.0

//! A look at a band for those who only show it on another website. It is renewed once a minute, and only while somebody asks for
//! it, so that a busy website costs the station nearly nothing. Whoever wants to listen takes a place like everybody else.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::picture::{Row, levels};
use super::signals::Signal;
use crate::lock;

/// So long a look is fresh enough.
const FRESH: Duration = Duration::from_secs(60);
/// So long after the last question somebody still counts as interested.
const INTEREST: Duration = Duration::from_secs(90);
/// So long the radio may need until there is something to see. After that it rests until the next try.
const TRY: Duration = Duration::from_secs(20);
/// Most values of a picture.
const MOST: usize = 1024;

/// What was seen.
struct Seen {
    at: Instant,
    /// The same in seconds since 1970.
    time: f64,
    row: Row,
    signals: Vec<Value>,
}

#[derive(Default)]
struct Inner {
    asked: Option<Instant>,
    /// Since when the radio is looked at, or was the last time.
    tried: Option<Instant>,
    seen: Option<Seen>,
}

/// Of one band. The server asks, and the thread of the radio answers when it has something.
#[derive(Default)]
pub struct Peek(Mutex<Inner>);

impl Peek {
    /// Whether the radio has to run for a moment.
    pub fn wants(&self) -> bool {
        let mut inner = lock(&self.0);
        let is_asked = inner.asked.is_some_and(|t| t.elapsed() < INTEREST);
        let is_fresh = inner.seen.as_ref().is_some_and(|s| s.at.elapsed() < FRESH);
        if !is_asked || is_fresh {
            return false;
        }
        let since = inner.tried.map(|t| t.elapsed());
        if since.is_none_or(|s| s > FRESH) {
            inner.tried = Some(Instant::now());
            return true;
        }
        since.is_some_and(|s| s < TRY)
    }

    pub fn keep(&self, row: &Row, signals: &[Signal]) {
        let mut inner = lock(&self.0);
        let time = SystemTime::now().duration_since(UNIX_EPOCH);
        // The next try does not have to wait for this one.
        inner.tried = None;
        inner.seen = Some(Seen {
            at: Instant::now(),
            time: time.unwrap_or_default().as_secs_f64(),
            row: row.clone(),
            signals: signals.iter().map(Signal::json).collect(),
        });
    }

    /// What was seen the last time, with so many levels between these frequencies.
    pub fn json(&self, look: Option<(f64, f64, usize)>) -> Value {
        let mut inner = lock(&self.0);
        inner.asked = Some(Instant::now());
        let Some(seen) = &inner.seen else {
            return Value::Null;
        };
        let mut told = json!({"time": seen.time.round(), "signals": seen.signals});
        if let Some((low, high, count)) = look {
            let (low, high, levels) = levels(&seen.row, low, high, count.min(MOST));
            let whole = |db: &f32| db.is_finite().then_some(db.round() as i32);
            told["low"] = json!(low);
            told["high"] = json!(high);
            told["levels"] = levels.iter().map(whole).collect();
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_only_while_somebody_asks() {
        let peek = Peek::default();
        assert!(!peek.wants());
        assert_eq!(peek.json(None), Value::Null);
        assert!(peek.wants() && peek.wants(), "until there is something");
        let row = Row {
            low: 7e6,
            step: 100.0,
            levels: vec![-100.4, f32::NEG_INFINITY, -80.0, -90.0],
        };
        peek.keep(&row, &[]);
        assert!(!peek.wants());
        let told = peek.json(Some((7e6, 7.0004e6, 2)));
        assert_eq!(told["levels"], json!([-100, -80]));
        assert_eq!(told["high"], 7_000_400.0);
        let told = peek.json(Some((7e6, 7.0004e6, 4)));
        assert_eq!(told["levels"], json!([-100, null, -80, -90]));
    }
}
