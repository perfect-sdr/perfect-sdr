// SPDX-License-Identifier: MPL-2.0

//! What can be chosen for sending text, and the explanations of it.

use perfect_sdr_dsp::digital::video;
use perfect_sdr_dsp::morse::{SPEEDS, Style};

use super::*;
use crate::dialogs::Item;
use crate::transmit::SPEED;

/// The buttons for all that follows are shown.
pub const MORE: &str = "Sending options";
/// Every letter leaves as soon as it is typed.
pub const LETTERS: &str = "Letter by letter";
/// The own signal stays at its tone.
pub const LOCK: &str = "Lock own tone";
/// The last text is sent again and again.
pub const REPEAT: &str = "Repeat sending";
pub const EVERY: &str = "Repeat after";
/// Tones that name the mode come first.
pub const RSID: &str = "Send RSID";
pub const VIDEO: &str = "Send Video ID";
pub const VIDEO_TEXT: &str = "Video ID text";
pub const VIDEO_WAY: &str = "Video ID direction";
pub const CONTACTS: &str = "Last contacts";
/// What happens with signs that cannot be sent.
pub const UNKNOWN: &str = "Signs that cannot be sent";
pub const BEEP: &str = "Beep at such signs";
/// What makes Morse code with a transceiver.
pub const MORSE_BY: &str = "Morse code by";
pub const SPACING: &str = "Morse spacing, wpm";
pub const WEIGHT: &str = "Morse weight, %";
pub const FIRST: &str = "First sign longer, ms";
pub const COMPENSATION: &str = "Every sign longer, ms";
pub const PITCH: &str = "Morse tone, Hz";

const CALLSIGN: &str = "Callsign";
const NAME_OF_MODE: &str = "Mode";
const BOTH: &str = "Callsign and mode";
const ACROSS: &str = "Side by side";
const DOWN: &str = "Below each other";
const LEFT_OUT: &str = "Left out";
const SPACE: &str = "Space";
const QUESTION: &str = "Question mark";
pub const BY_ITSELF: &str = "By itself";
const OWN_KEYER: &str = "Transceiver";
pub const TONES: &str = "Tones in USB";

/// Switches that are off at the start. `keep.rs` has those that are off after every start.
pub const SWITCHES: [&str; 7] = [LETTERS, LOCK, REPEAT, RSID, VIDEO, CONTACTS, BEEP];
pub const OPTIONS: [(&str, &str); 5] = [
    (EVERY, "10 s"),
    (VIDEO_TEXT, CALLSIGN),
    (VIDEO_WAY, ACROSS),
    (UNKNOWN, LEFT_OUT),
    (MORSE_BY, BY_ITSELF),
];

/// The speed was an option with four choices such as "20 wpm" once, which can still be read.
pub const TEXTS: [(&str, &str); 6] = [
    (SPEED, "20"),
    (SPACING, ""),
    (WEIGHT, "50"),
    (FIRST, "0"),
    (COMPENSATION, "0"),
    (PITCH, "700"),
];

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    let all: &[&str] = match name {
        EVERY => &[
            "3 s", "5 s", "10 s", "15 s", "20 s", "30 s", "1 min", "2 min",
        ],
        VIDEO_TEXT => &[CALLSIGN, NAME_OF_MODE, BOTH],
        VIDEO_WAY => &[ACROSS, DOWN],
        UNKNOWN => &[LEFT_OUT, SPACE, QUESTION],
        MORSE_BY => &[BY_ITSELF, OWN_KEYER, TONES],
        _ => return None,
    };
    Some(all.to_vec())
}

pub const HELP: &[(&str, &str)] = &[
    (
        TEXT,
        "Sends what you type, in Morse code or in the chosen digital mode, at the marked place in the waterfall. Enter sends it and goes back to receiving when it is out. \"Send\" stays on the air until you stop. What was sent is crossed out. While it is sent you can go on typing, and backspace takes back what was not sent yet. Shift and Enter begin a new line. It goes out with an SDR while \"Send on the air\" is on, or with the transceiver while \"Allow transmitting\" is on. Without both it goes into a recording.",
    ),
    (
        TO,
        "The callsign that shall get the message, such as Q1ABC-9. Without one the text goes to everybody as your status.",
    ),
    (
        PLACE,
        "Sends the place from your grid locator as an APRS station, with the typed text as a comment. Everybody can see it on the maps in the internet.",
    ),
    (
        PAUSE,
        "Stops in the middle of the text. The signal stays, and what was not sent yet is in the field again, so that you can change it. \"Go on\" sends the rest.",
    ),
    (
        AGAIN,
        "Sends the text that is crossed out once more, from its start.",
    ),
    (
        FILE,
        "Puts the content of a text file into the field, to be sent or changed.",
    ),
    (
        MORE,
        "Shows what else there is for sending: letter by letter, an own tone, repeating, RSID and Video ID.",
    ),
    (
        LETTERS,
        "Every letter leaves as soon as you type it. When you stop typing, the transmitter goes back to receiving after three seconds, and the next letter switches it on again.",
    ),
    (
        LOCK,
        "Your signal stays at its tone when you click another station, so that you send at one place and receive at another. A mark in the waterfall shows it. It is off after every start.",
    ),
    (
        REPEAT,
        "Sends the last text or macro again and again, such as a CQ call, until you switch it off, stop it or begin to type an answer. It needs a transmitter.",
    ),
    (
        EVERY,
        "The time to listen between two calls, from the end of one to the start of the next.",
    ),
    (
        RSID,
        "Sends short tones before the text that tell other programs the mode, so that they can switch to it. Not with every mode, and not in Morse code or letter by letter.",
    ),
    (
        VIDEO,
        "Writes a few words into the waterfalls of others before your text, for those who cannot read the mode.",
    ),
    (VIDEO_TEXT, "What is written into the waterfall."),
    (
        VIDEO_WAY,
        "Side by side is easy to read, below each other takes less room in the band and more time.",
    ),
    (
        CONTACTS,
        "Shows the last contacts of the logbook below the text you write.",
    ),
    (
        UNKNOWN,
        "Not every mode has a sign for every letter. Here you choose what is sent instead.",
    ),
    (
        BEEP,
        "A short beep tells you that a sign was left out or replaced.",
    ),
    (
        MORSE_BY,
        "How a transceiver sends Morse code. By itself takes a keyer beside the radio if you have set one up, then the keyer of the radio, then tones. With tones the radio stands in USB and the sound card sends them, which sounds the same on the air. Then pausing and all choices for the rhythm work.",
    ),
    (
        SPACING,
        "Slower than the speed, the letters stay fast and only the pauses between them grow (Farnsworth). Good for learning. Empty: as fast as the letters.",
    ),
    (
        WEIGHT,
        "How long dots and dashes are compared to the pauses in a letter. 50 is right, more sounds heavier.",
    ),
    (
        FIRST,
        "Makes the first sign of a transmission longer, for radios that swallow a part of it.",
    ),
    (
        COMPENSATION,
        "Makes every sign longer and the pause after it shorter, for radios that key late.",
    ),
    (
        PITCH,
        "The tone that is sent when Morse code leaves as sound in USB. The radio is tuned so much lower that it lies at the right place.",
    ),
    (
        DATA_KEY,
        "Many radios can be keyed in two ways: with the sound of the data socket or USB, or with that of the microphone. By itself takes data for everything the app sends. Choose the microphone if the radio transmits but nothing is heard.",
    ),
];

/// For the page of the settings.
pub fn settings() -> Vec<(&'static str, Item)> {
    vec![
        ("Sending text", Item::Heading),
        (LETTERS, Item::Check),
        (UNKNOWN, Item::Options),
        (BEEP, Item::Check),
        (EVERY, Item::Options),
        (RSID, Item::Check),
        (VIDEO, Item::Check),
        (VIDEO_TEXT, Item::Options),
        (VIDEO_WAY, Item::Options),
        (CONTACTS, Item::Check),
        ("Morse code", Item::Heading),
        (SPEED, Item::Text("20")),
        (SPACING, Item::Text("As the speed")),
        (WEIGHT, Item::Text("50")),
        (FIRST, Item::Text("0")),
        (COMPENSATION, Item::Text("0")),
        (MORSE_BY, Item::Options),
        (PITCH, Item::Text("700")),
    ]
}

/// The first number in a text, also with a comma.
fn number(text: &str) -> Option<f32> {
    let text = text.trim().replace(',', ".");
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.');
    text[..end.unwrap_or(text.len())].parse().ok()
}

impl Station {
    fn number_of(&self, name: &str, usual: f32) -> f32 {
        number(self.text(name)).unwrap_or(usual)
    }

    /// Words per minute.
    pub fn morse_speed(&self) -> f32 {
        self.number_of(SPEED, 20.0).clamp(SPEEDS.0, SPEEDS.1)
    }

    pub fn morse_speed_words(&self) -> String {
        format!("{} wpm", self.morse_speed())
    }

    /// The speed as a slider has it, from 0 to 100.
    pub fn morse_speed_part(&self) -> f32 {
        (self.morse_speed() - SPEEDS.0) / (SPEEDS.1 - SPEEDS.0) * 100.0
    }

    pub fn set_morse_speed_part(&mut self, percent: f32) {
        let speed = SPEEDS.0 + percent.clamp(0.0, 100.0) / 100.0 * (SPEEDS.1 - SPEEDS.0);
        self.texts.insert(SPEED, speed.round().to_string());
        self.unsaved = true;
    }

    /// How Morse code is keyed.
    pub fn morse_style(&self) -> Style {
        let style = Style {
            speed: self.morse_speed(),
            spacing: self.number_of(SPACING, 0.0),
            weight: self.number_of(WEIGHT, 50.0),
            first_ms: self.number_of(FIRST, 0.0),
            compensation_ms: self.number_of(COMPENSATION, 0.0),
        };
        style.possible()
    }

    pub(super) fn morse_pitch(&self) -> f64 {
        f64::from(self.number_of(PITCH, 700.0)).clamp(SENT.0 + 100.0, 1_500.0)
    }

    /// Ticks between two calls.
    pub(super) fn repeat_ticks(&self) -> u64 {
        let every = self.option(EVERY);
        let count = number(every).unwrap_or(10.0) as u64;
        count * 40 * if every.ends_with("min") { 60 } else { 1 }
    }

    pub(super) fn video_text(&self, mode: &str) -> String {
        let call = self.text("Callsign").trim().to_uppercase();
        match self.option(VIDEO_TEXT) {
            NAME_OF_MODE => mode.to_uppercase(),
            BOTH => format!("{call} {}", mode.to_uppercase()),
            _ => call,
        }
    }

    pub(super) fn video_way(&self) -> video::Way {
        match self.option(VIDEO_WAY) {
            DOWN => video::Way::Down,
            _ => video::Way::Across,
        }
    }

    /// The slider for what is sent next.
    pub fn level_to_send(&self) -> Slider {
        match self.outgoing_way() {
            Way::Radio => Slider::Radio,
            _ => Slider::Power,
        }
    }

    /// Whether the keyer of the transceiver was chosen, and no other.
    pub(super) fn wants_own_keyer(&self) -> bool {
        self.option(MORSE_BY) == OWN_KEYER
    }

    /// Puts something else for the signs that cannot be sent. Gives back the text and whether there were some.
    pub(super) fn possible_text(&self, text: &str, can: impl Fn(char) -> bool) -> (String, bool) {
        let instead = match self.option(UNKNOWN) {
            SPACE => Some(' '),
            QUESTION if can('?') => Some('?'),
            _ => None,
        };
        replaced(text, can, instead)
    }
}

fn replaced(text: &str, can: impl Fn(char) -> bool, instead: Option<char>) -> (String, bool) {
    let mut is_changed = false;
    let letters = text
        .chars()
        .filter_map(|c| match c.is_whitespace() || can(c) {
            true => Some(c),
            false => {
                is_changed = true;
                instead
            }
        });
    let text = letters.collect();
    (text, is_changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_old_and_the_new_speed() {
        assert_eq!(number("16 wpm"), Some(16.0));
        assert_eq!(number(" 22,5"), Some(22.5));
        assert_eq!((number(""), number("fast")), (None, None));
    }

    #[test]
    fn signs_without_a_code_are_replaced() {
        let can = |c: char| c.is_ascii_alphabetic() || c == '?';
        let text = "a\u{e9}b c";
        assert_eq!(replaced(text, can, None), ("ab c".into(), true));
        assert_eq!(replaced(text, can, Some('?')), ("a?b c".into(), true));
        assert_eq!(replaced("ab\nc", can, None), ("ab\nc".into(), false));
    }

    #[test]
    fn every_choice_is_explained() {
        for (name, usual) in OPTIONS {
            assert!(entries(name).unwrap().contains(&usual), "{name}");
        }
        let names = SWITCHES.into_iter().chain(OPTIONS.map(|o| o.0));
        let names = names.chain(TEXTS.map(|t| t.0)).filter(|n| *n != SPEED);
        for name in names {
            assert!(HELP.iter().any(|h| h.0 == name), "{name}");
        }
    }
}
