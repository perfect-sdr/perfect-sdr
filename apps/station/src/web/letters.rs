// SPDX-License-Identifier: MPL-2.0

//! What visitors write to the owner, and the line that the owner shows to all visitors.

use serde_json::{Value, json};

/// Letters of each part.
const LONGEST: [(&str, usize); 3] = [("name", 60), ("contact", 120), ("text", 1_000)];
/// So many are kept. A full box takes no more, so that nobody can push out what others wrote.
const MOST: usize = 200;
/// From one home in so many seconds.
const EACH: usize = 3;
const REST: f64 = 3_600.0;
const NOTICE: usize = 300;

#[derive(Clone, Debug, PartialEq)]
struct Letter {
    id: u64,
    /// In seconds since 1970.
    time: f64,
    /// The name or callsign, how to answer, and the message.
    parts: [String; 3],
}

impl Letter {
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            id: value["id"].as_u64()?,
            time: value["time"].as_f64()?,
            parts: LONGEST.map(|(name, _)| value[name].as_str().unwrap_or_default().into()),
        })
    }

    fn json(&self) -> Value {
        let mut told = json!({"id": self.id, "time": self.time});
        for ((name, _), part) in LONGEST.iter().zip(&self.parts) {
            told[name] = json!(part);
        }
        told
    }
}

/// Without what could change how the rest of a line looks.
fn clean(text: &str, most: usize) -> String {
    let is_odd = |c: char| {
        c.is_control() && c != '\n'
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let text = text.replace("\r\n", "\n");
    let text = text.trim().chars().filter(|c| !is_odd(*c)).take(most);
    text.collect()
}

#[derive(Default)]
pub struct Letters {
    all: Vec<Letter>,
    next: u64,
    pub notice: String,
}

impl Letters {
    pub fn read(value: &Value) -> Self {
        let all: Vec<_> = (value["letters"].as_array().into_iter().flatten())
            .filter_map(Letter::read)
            .collect();
        Self {
            next: all.iter().map(|l| l.id + 1).max().unwrap_or(0),
            all,
            notice: value["notice"].as_str().unwrap_or_default().into(),
        }
    }

    /// The newest first.
    pub fn json(&self) -> Value {
        self.all.iter().rev().map(Letter::json).collect()
    }

    /// As it is written down.
    pub fn list(&self) -> Value {
        self.all.iter().map(Letter::json).collect()
    }

    /// `sent` is when somebody from the same home has written, and gets this one too.
    pub fn add(&mut self, letter: &Value, now: f64, sent: &mut Vec<f64>) -> Result<(), String> {
        let parts =
            LONGEST.map(|(name, most)| clean(letter[name].as_str().unwrap_or_default(), most));
        if parts[2].is_empty() {
            return Err("There is no message".into());
        }
        sent.retain(|time| now - time < REST);
        if sent.len() >= EACH {
            return Err("These were enough messages for now. Try again in an hour".into());
        }
        if self.all.len() >= MOST {
            return Err("The owner has too many messages already".into());
        }
        sent.push(now);
        self.all.push(Letter {
            id: self.next,
            time: now.round(),
            parts,
        });
        self.next += 1;
        Ok(())
    }

    pub fn remove(&mut self, id: u64) -> Result<(), String> {
        let place = self.all.iter().position(|l| l.id == id);
        self.all.remove(place.ok_or("This message is not there")?);
        Ok(())
    }

    pub fn tell_all(&mut self, notice: &str) {
        self.notice = clean(notice, NOTICE).replace('\n', " ");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_for_messages() {
        let mut letters = Letters::default();
        let mut sent = Vec::new();
        let letter =
            json!({"name": " Q1ABC\u{202e} ", "text": "Fine signal\r\nhere\u{7}", "more": 5});
        for _ in 0..EACH {
            letters.add(&letter, 1000.0, &mut sent).unwrap();
        }
        assert!(letters.add(&letter, 1500.0, &mut sent).is_err());
        assert!(
            letters
                .add(&json!({"text": " "}), 9999.0, &mut sent)
                .is_err()
        );
        letters.add(&letter, 5000.0, &mut sent).unwrap();
        letters.tell_all("Storm,\nantenna disconnected");

        let kept = json!({"letters": letters.list(), "notice": letters.notice});
        let mut letters = Letters::read(&kept);
        assert_eq!(letters.notice, "Storm, antenna disconnected");
        let first = &letters.json()[0];
        assert_eq!(
            (&first["name"], &first["time"]),
            (&json!("Q1ABC"), &json!(5000.0))
        );
        assert_eq!(first["text"], "Fine signal\nhere");
        letters.remove(3).unwrap();
        assert!(letters.remove(3).is_err());
        for i in 0..2 * MOST {
            _ = letters.add(&letter, 1e4 * i as f64, &mut Vec::new());
        }
        assert_eq!(letters.all.len(), MOST);
        let long = json!({"text": "ü".repeat(5_000)});
        letters.remove(4).unwrap();
        letters.add(&long, 0.0, &mut Vec::new()).unwrap();
        assert_eq!(
            letters.json()[0]["text"].as_str().unwrap().chars().count(),
            1_000
        );
    }
}
