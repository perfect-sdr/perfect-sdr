// SPDX-License-Identifier: MPL-2.0

//! Text to Morse code (ITU-R M.1677-1) and back.

mod band;
mod decoder;

use std::f32::consts::PI;

use crate::AUDIO_RATE;

pub use band::{Ear, MOST, MorseBand};
pub use decoder::{Decoder, Reading, Wish};

const CODES: [(&str, &str); 49] = [
    ("A", ".-"),
    ("B", "-..."),
    ("C", "-.-."),
    ("D", "-.."),
    ("E", "."),
    ("F", "..-."),
    ("G", "--."),
    ("H", "...."),
    ("I", ".."),
    ("J", ".---"),
    ("K", "-.-"),
    ("L", ".-.."),
    ("M", "--"),
    ("N", "-."),
    ("O", "---"),
    ("P", ".--."),
    ("Q", "--.-"),
    ("R", ".-."),
    ("S", "..."),
    ("T", "-"),
    ("U", "..-"),
    ("V", "...-"),
    ("W", ".--"),
    ("X", "-..-"),
    ("Y", "-.--"),
    ("Z", "--.."),
    ("0", "-----"),
    ("1", ".----"),
    ("2", "..---"),
    ("3", "...--"),
    ("4", "....-"),
    ("5", "....."),
    ("6", "-...."),
    ("7", "--..."),
    ("8", "---.."),
    ("9", "----."),
    (".", ".-.-.-"),
    (",", "--..--"),
    ("?", "..--.."),
    ("/", "-..-."),
    ("=", "-...-"),
    ("+", ".-.-."),
    ("-", "-....-"),
    (":", "---..."),
    ("(", "-.--."),
    (")", "-.--.-"),
    ("'", ".----."),
    ("\"", ".-..-."),
    ("@", ".--.-."),
];

/// How long the key takes to go down or up, in seconds. Faster would click beside the signal.
const EDGE: f32 = 0.005;

/// How Morse code is sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// Words per minute of the letters, 5 to 60.
    pub speed: f32,
    /// Words per minute of the whole text (Farnsworth): slower than `speed`, the pauses between the letters are longer.
    /// Zero, or anything faster than `speed`, leaves them as they are.
    pub spacing: f32,
    /// Percent, 50 is right. Above it dots and dashes are longer and the pauses between them shorter by the same time.
    pub weight: f32,
    /// Milliseconds by which the first sign of every over is longer, because some radios swallow a part of it.
    pub first_ms: f32,
    /// Milliseconds by which every dot and dash is longer and the pause after it shorter, because a radio in full
    /// break-in keys late.
    pub compensation_ms: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self::new(20.0)
    }
}

impl From<f32> for Style {
    fn from(speed: f32) -> Self {
        Self::new(speed)
    }
}

impl Style {
    /// Evenly, at this speed in words per minute.
    pub fn new(speed: f32) -> Self {
        Self {
            speed,
            spacing: 0.0,
            weight: 50.0,
            first_ms: 0.0,
            compensation_ms: 0.0,
        }
    }

    /// With everything in the limits within which it can still be read.
    pub fn possible(self) -> Self {
        let speed = self.speed.clamp(SPEEDS.0, SPEEDS.1);
        Self {
            speed,
            spacing: match self.spacing > 0.0 && self.spacing < speed {
                true => self.spacing.max(1.0),
                false => 0.0,
            },
            weight: self.weight.clamp(25.0, 75.0),
            first_ms: self.first_ms.clamp(0.0, 500.0),
            compensation_ms: self.compensation_ms.clamp(0.0, 50.0),
        }
    }

    /// Length of a dot in seconds.
    fn dot(self) -> f32 {
        1.2 / self.speed
    }

    /// The pauses after a letter and after a word, in seconds. The ARRL describes how the time is shared that a slower
    /// text has left: 3 parts of 19 after each letter, 7 parts after each word.
    fn pauses(self) -> (f32, f32) {
        if self.spacing <= 0.0 {
            return (3.0 * self.dot(), 7.0 * self.dot());
        }
        // A word is 31 dots of signs and pauses within letters, and 19 of pauses between them.
        let rest = 60.0 / self.spacing - 31.0 * self.dot();
        (3.0 * rest / 19.0, 7.0 * rest / 19.0)
    }
}

/// The slowest and the fastest speed that is sent, in words per minute.
pub const SPEEDS: (f32, f32) = (5.0, 60.0);

/// The code of a sign.
fn code(c: char) -> Option<&'static str> {
    let c = c.to_ascii_uppercase();
    let code = CODES.iter().find(|code| code.0.starts_with(c));
    code.map(|code| code.1)
}

/// How far the key is down, from 0 to 1, for every sample at [`AUDIO_RATE`]. `speed` is in words per minute. Signs without
/// a code are left out. Empty if nothing is left.
pub fn key(text: &str, speed: f32) -> Vec<f32> {
    key_with(text, &Style::new(speed))
}

/// The same with everything that can be chosen.
pub fn key_with(text: &str, style: &Style) -> Vec<f32> {
    let step = 1.0 / (EDGE * AUDIO_RATE as f32);
    let mut place = 0.0f32;
    let mut key = Vec::new();
    // Where the key goes up or down next, exactly, so that nothing is lost over a long text.
    let mut end = 0.0f64;
    for (seconds, is_down) in marks(text, style) {
        end += f64::from(seconds) * f64::from(AUDIO_RATE);
        while key.len() < end.round() as usize {
            let change = if is_down { step } else { -step };
            place = (place + change).clamp(0.0, 1.0);
            key.push(0.5 - 0.5 * (PI * place).cos());
        }
    }
    key
}

/// When the key is down and up, one after the other, in seconds.
pub fn marks(text: &str, style: &Style) -> Vec<(f32, bool)> {
    let style = style.possible();
    let dot = style.dot();
    // A fast dot must not eat up the whole pause after it, nor a light one vanish.
    let longer = (style.weight - 50.0) / 50.0 * dot + style.compensation_ms / 1_000.0;
    let longer = longer.clamp(-0.6 * dot, 0.6 * dot);
    let (letter, word) = style.pauses();
    let mut marks: Vec<(f32, bool)> = Vec::new();
    for part in text.split_whitespace() {
        let codes: Vec<&str> = part.chars().filter_map(code).collect();
        for code in &codes {
            for sign in code.bytes() {
                let length = if sign == b'-' { 3.0 * dot } else { dot };
                marks.push((length + longer, true));
                marks.push((dot - longer, false));
            }
            if let Some(pause) = marks.last_mut() {
                pause.0 = letter - longer;
            }
        }
        if let Some(pause) = marks.last_mut().filter(|_| !codes.is_empty()) {
            pause.0 = word - longer;
        }
    }
    if let Some(first) = marks.first_mut() {
        first.0 += style.first_ms / 1_000.0;
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_time() {
        // PARIS with the pause after it is 50 dots, the measure of the speed.
        for speed in [12.0, 20.0, 25.0] {
            let seconds = key("paris", speed).len() as f32 / AUDIO_RATE as f32;
            assert!((seconds - 60.0 / speed).abs() < 0.01, "{seconds}");
        }
        let key = key("E", 12.0);
        let down = key.iter().filter(|k| **k > 0.5).count() as f32 / AUDIO_RATE as f32;
        assert!((down - 0.1).abs() < 0.001, "{down}");
        let jump = key.windows(2).map(|w| (w[1] - w[0]).abs());
        assert!(jump.fold(0.0, f32::max) < 0.01, "it clicks");
    }

    /// How long the key was down and up, in milliseconds, one after the other.
    fn lengths(text: &str, style: Style) -> Vec<f32> {
        let key = key_with(text, &style);
        let parts = key.chunk_by(|a, b| (*a > 0.5) == (*b > 0.5));
        let lengths: Vec<f32> = parts
            .map(|p| p.len() as f32 * 1_000.0 / AUDIO_RATE as f32)
            .collect();
        // Before the first half of the edge the key is not down yet.
        lengths[1..].to_vec()
    }

    fn close(a: &[f32], b: &[f32]) {
        assert_eq!(a.len(), b.len(), "{a:?} {b:?}");
        let is_close = a.iter().zip(b).all(|(a, b)| (a - b).abs() < 3.0);
        assert!(is_close, "{a:?} {b:?}");
    }

    #[test]
    fn follows_every_wish() {
        // A dot of 60 ms.
        let style = Style::new(20.0);
        close(
            &lengths("a e", style),
            &[60.0, 60.0, 180.0, 420.0, 60.0, 417.5],
        );
        let heavy = Style {
            weight: 60.0,
            ..style
        };
        close(&lengths("a", heavy), &[72.0, 48.0, 192.0, 405.5]);
        let light = Style {
            weight: 40.0,
            ..style
        };
        close(&lengths("a", light), &[48.0, 72.0, 168.0, 429.5]);
        let late = Style {
            compensation_ms: 10.0,
            ..style
        };
        close(&lengths("a", late), &[70.0, 50.0, 190.0, 407.5]);
        let first = Style {
            first_ms: 25.0,
            ..style
        };
        close(&lengths("ee", first), &[85.0, 180.0, 60.0, 417.5]);
    }

    #[test]
    fn farnsworth_keeps_the_time_of_the_whole_text() {
        for spacing in [5.0, 10.0, 15.0] {
            let style = Style {
                spacing,
                ..Style::new(20.0)
            };
            let seconds = key_with("paris paris", &style).len() as f32 / AUDIO_RATE as f32;
            assert!((seconds - 120.0 / spacing).abs() < 0.01, "{seconds}");
            assert!((lengths("e", style)[0] - 60.0).abs() < 1.0);
        }
        let faster = Style {
            spacing: 30.0,
            ..Style::new(20.0)
        };
        assert_eq!(key_with("paris", &faster), key("paris", 20.0));
        for speed in [5.0, 60.0] {
            let seconds = key("paris", speed).len() as f32 / AUDIO_RATE as f32;
            assert!((seconds - 60.0 / speed).abs() < 0.01, "{seconds}");
        }
    }

    #[test]
    fn leaves_out_what_has_no_code() {
        assert!(key("  \u{e7} % ", 20.0).is_empty());
        assert_eq!(key("a%b", 20.0), key("AB", 20.0));
        let mut signs: Vec<_> = CODES.iter().map(|c| c.1).collect();
        signs.sort_unstable();
        signs.dedup();
        assert_eq!(signs.len(), CODES.len());
    }
}
