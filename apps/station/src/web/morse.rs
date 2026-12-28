// SPDX-License-Identifier: MPL-2.0

//! The stations that send Morse code in a band, read once for all visitors.

use std::time::{Duration, Instant};

use perfect_sdr_dsp::Mode;
use perfect_sdr_dsp::digital::Station;
use perfect_sdr_engine::MORSE_WIDTH;
use serde_json::{Value, json};

use super::decodes::COUNTRIES;
use super::ranges::Ranges;
use crate::room::Radio;

/// Where most of them are, the middle of the part that is read, in Hz.
const MIDDLES: [f64; 13] = [
    1.824e6, 3.520e6, 5.361e6, 7.020e6, 10.116e6, 14.020e6, 18.084e6, 21.020e6, 24.902e6, 28.020e6,
    50.070e6, 144.050e6, 432.050e6,
];
/// So often it is looked whether there is something new.
const PAUSE: Duration = Duration::from_secs(1);
/// Letters of each station that visitors see, the newest.
const LETTERS: usize = 200;

/// What is said in nearly every contact.
const WORDS: [&str; 18] = [
    "CQ", "TEST", "RST", "599", "5NN", "QTH", "NAME", "QRZ", "QSL", "QSO", "TNX", "PSE", "AGN",
    "ANT", "RIG", "73", "BCNU", "BEACON",
];

/// The part of a band that is read, if one is open to visitors.
pub fn middle(open: &Ranges, (low, high): (f64, f64)) -> Option<f64> {
    let half = MORSE_WIDTH / 2.0;
    let fits = |hz: &f64| low <= hz - half && hz + half <= high;
    let mut middles = MIDDLES.into_iter().filter(fits);
    middles.find(|hz| !open.within(hz - half, hz + half).is_empty())
}

/// Belongs to the visitors of a band.
pub struct Telegraph {
    middle: Option<f64>,
    looked: Instant,
    told: Vec<Value>,
}

impl Telegraph {
    pub fn new(middle: Option<f64>) -> Self {
        Self {
            middle,
            looked: Instant::now(),
            told: Vec::new(),
        }
    }

    /// Reads as long as `reads` is true. Gives all stations if something is new.
    pub fn read(&mut self, radio: &mut dyn Radio, reads: bool, open: &Ranges) -> Option<&[Value]> {
        let middle = self.middle?;
        if !reads {
            radio.morse(None);
            let was_there = !self.told.is_empty();
            self.told.clear();
            return was_there.then_some(&self.told);
        }
        if self.looked.elapsed() < PAUSE {
            return None;
        }
        self.looked = Instant::now();
        let stations = radio.morse(Some(middle));
        let told: Vec<Value> = (stations.iter())
            .filter(|s| has_sense(&s.text) && open.allow(middle + s.hz, Mode::Cw, None))
            .map(|s| tell(middle, s))
            .collect();
        if told == self.told {
            return None;
        }
        self.told = told;
        Some(&self.told)
    }
}

fn tell(middle: f64, station: &Station) -> Value {
    let text = station.text.trim();
    let first = text.char_indices().rev().nth(LETTERS - 1);
    let call = call(text);
    let country = call.and_then(|call| COUNTRIES.find(call));
    json!({
        "number": station.number,
        "frequency": ((middle + station.hz) / 10.0).round() * 10.0,
        "speed": station.speed.map(f32::round),
        "snr": station.snr.map(f32::round),
        "text": &text[first.map_or(0, |f| f.0)..],
        "call": call,
        "country": country.map(|c| c.entity.name.clone()),
    })
}

/// Voices and noise give letters too, but hardly ever one of these words or a callsign.
fn has_sense(text: &str) -> bool {
    let mut words = text.split_whitespace();
    call(text).is_some() || words.any(|word| WORDS.contains(&word))
}

/// Whose signal it probably is: the callsign behind the last DE, or one that was sent more than once.
fn call(text: &str) -> Option<&str> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let twice = |word: &str| words.iter().filter(|w| **w == word).count() > 1;
    // The last word may still go on.
    let is_whole = |i: usize| i + 1 < words.len() || twice(words[i]);
    let calls = (0..words.len())
        .rev()
        .filter(|&i| is_whole(i) && is_call(words[i]));
    let behind = calls.clone().find(|&i| i > 0 && words[i - 1] == "DE");
    let found = behind.or_else(|| calls.clone().find(|&i| twice(words[i])));
    found.map(|i| words[i])
}

fn is_call(word: &str) -> bool {
    let letters = word.chars().filter(char::is_ascii_alphabetic).count();
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '/';
    (3..=12).contains(&word.len())
        && word.chars().all(is_plain)
        && word.chars().skip(1).any(|c| c.is_ascii_digit())
        && letters >= 2
        // Noise reads as short letters.
        && !word.chars().all(|c| "EIST5".contains(c))
        && word.ends_with(|c: char| c.is_ascii_alphabetic())
        // Callsigns with Q are never given out, so they stand in examples.
        && (word.starts_with('Q') || COUNTRIES.find(word).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_who_sends() {
        for (text, who) in [
            ("CQ CQ DE Q1ABC Q1ABC K", Some("Q1ABC")),
            ("Q2XYZ DE Q1ABC UR 599 5NN", Some("Q1ABC")),
            ("TEST Q3AAA Q3AAA TEST", Some("Q3AAA")),
            ("Q3AAA TU", None),
            ("UR RST 599 599 73 73", None),
            ("DE E5E 5NN", None),
            ("CQ DE Q1ABC Q1ABC K CQ DE Q1A", Some("Q1ABC")),
            ("", None),
        ] {
            assert_eq!(call(text), who, "{text}");
        }
    }

    #[test]
    fn voices_have_no_sense() {
        assert!(has_sense("R R UR 599 5NN BK"));
        for text in [
            "",
            "TTTTTTT",
            "M M TTN TT RATEKMETT -TE M TE E9 A0 0M",
            "KTT WTD O D N0",
        ] {
            assert!(!has_sense(text), "{text}");
        }
    }

    #[test]
    fn reads_only_where_visitors_may_listen() {
        let open = Ranges::default();
        assert_eq!(middle(&open, (6.6e6, 7.58e6)), Some(7.020e6));
        assert_eq!(middle(&open, (7.01e6, 7.2e6)), None);
        let closed = Ranges::read(["broadcast"]).unwrap();
        assert_eq!(middle(&closed, (6.6e6, 7.58e6)), None);
    }

    #[test]
    fn tells_the_newest_letters() {
        let station = Station {
            hz: -5_004.0,
            text: format!("{} DE Q1ABC K", "E".repeat(500)),
            speed: Some(22.4),
            ..Default::default()
        };
        let told = tell(7.02e6, &station);
        assert_eq!(
            (&told["frequency"], &told["speed"]),
            (&json!(7.015e6), &json!(22.0))
        );
        assert_eq!(told["text"].as_str().unwrap().len(), LETTERS);
        assert_eq!(told["call"], "Q1ABC");
    }
}
