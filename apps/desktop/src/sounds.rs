// SPDX-License-Identifier: MPL-2.0

//! The sounds of the program itself, such as the one for an alarm. They are off until somebody chooses one, because the
//! speakers may belong to a radio that is on the air.
//!
//! Whoever has something to tell calls [`Station::ring`] and does not need to know whether anything is heard.

use std::time::{Duration, Instant};

use perfect_sdr_engine::Note;

use crate::station::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Something that somebody waits for was heard.
    Alarm,
    /// A message with the own callsign.
    Message,
    /// The last sign of what was sent is out.
    Over,
    Error,
}

pub const ALARM: &str = "Sound of an alarm";
pub const MESSAGE: &str = "Sound of a message for me";
pub const OVER: &str = "Sound when sending is over";
pub const ERROR: &str = "Sound of an error";
pub const VOLUME: &str = "Volume of these sounds";
const OFF: &str = "Off";

pub const OPTIONS: [(&str, &str); 4] = [(ALARM, OFF), (MESSAGE, OFF), (OVER, OFF), (ERROR, OFF)];

pub const HELP: &[(&str, &str)] = &[
    (
        ALARM,
        "Rings when a station you wait for is reported or read, or when a word you look for comes. Choosing a sound plays it.",
    ),
    (
        MESSAGE,
        "Rings when a message with your callsign was read, such as an answer in FT8. Choosing a sound plays it.",
    ),
    (
        OVER,
        "Rings when a text, a picture or an FT8 message was sent to its end. Not after you have spoken. Choosing a sound plays it.",
    ),
    (
        ERROR,
        "Rings when something goes wrong and the app says so. Choosing a sound plays it.",
    ),
    (
        VOLUME,
        "How loud the sounds of the app itself are. The main volume does not change them, and recordings never have them.",
    ),
];

/// The same sound does not ring again before this time.
const PAUSE: Duration = Duration::from_millis(1500);

const SOUNDS: [(&str, &[Note]); 6] = [
    ("Beep", &[(1000.0, 0.12)]),
    ("Two notes", &[(660.0, 0.14), (880.0, 0.22)]),
    (
        "Three notes",
        &[(523.0, 0.12), (659.0, 0.12), (784.0, 0.26)],
    ),
    ("Downwards", &[(784.0, 0.14), (523.0, 0.26)]),
    ("Deep", &[(220.0, 0.35)]),
    (
        "Ringing",
        &[
            (1200.0, 0.08),
            (0.0, 0.04),
            (1200.0, 0.08),
            (0.0, 0.04),
            (1200.0, 0.08),
            (0.0, 0.3),
            (1200.0, 0.08),
            (0.0, 0.04),
            (1200.0, 0.08),
            (0.0, 0.04),
            (1200.0, 0.08),
        ],
    ),
];

#[derive(Default)]
pub struct Sounds {
    last: Vec<(Kind, Instant)>,
    was_sending: bool,
    /// What rang, for the tests.
    #[cfg(test)]
    pub rung: Vec<(Kind, &'static str)>,
}

impl Kind {
    fn option(self) -> &'static str {
        match self {
            Self::Alarm => ALARM,
            Self::Message => MESSAGE,
            Self::Over => OVER,
            Self::Error => ERROR,
        }
    }
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    let own = OPTIONS.iter().any(|o| o.0 == name);
    own.then(|| std::iter::once(OFF).chain(SOUNDS.map(|s| s.0)).collect())
}

impl Station {
    /// Plays what was chosen for this kind of news, if anything was.
    pub fn ring_for(&mut self, kind: Kind) {
        let name = self.option(kind.option());
        if !SOUNDS.iter().any(|s| s.0 == name) {
            return;
        }
        let last = &mut self.sounds.last;
        last.retain(|l| l.1.elapsed() < PAUSE);
        if last.iter().any(|l| l.0 == kind) {
            return;
        }
        last.push((kind, Instant::now()));
        #[cfg(test)]
        self.sounds.rung.push((kind, name));
        self.play_tones(name);
    }

    /// Lets somebody hear what they chose.
    pub fn play_tones(&self, name: &str) {
        let sound = SOUNDS.iter().find(|s| s.0 == name);
        if let (Some((_, notes)), Some(audio), false) = (sound, &self.audio, self.silent) {
            audio.chime(notes, self.value(Slider::Sounds) / 100.0);
        }
    }

    /// Notices the end of what is sent.
    pub fn follow_sounds(&mut self) {
        // Who speaks knows when they stop.
        let is_sending = (self.is_testing() || self.is_over()) && !self.is_speaking();
        if self.sounds.was_sending && !is_sending && !self.is_speaking() {
            self.ring_for(Kind::Over);
        }
        self.sounds.was_sending = is_sending;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_a_choice_and_help() {
        for (name, first) in OPTIONS {
            assert_eq!(entries(name).unwrap()[0], first);
            assert!(HELP.iter().any(|h| h.0 == name), "{name}");
        }
        assert_eq!(entries("Speed"), None);
        for (name, notes) in SOUNDS {
            let long: f32 = notes.iter().map(|n| n.1).sum();
            assert!((0.05..PAUSE.as_secs_f32()).contains(&long), "{name}");
        }
    }
}
