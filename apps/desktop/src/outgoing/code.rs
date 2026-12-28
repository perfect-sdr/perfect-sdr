// SPDX-License-Identifier: MPL-2.0

//! Morse code that is made letter by letter while it is sent, so that one can still type, wait and change what follows.

use std::collections::VecDeque;
use std::f64::consts::TAU;

use perfect_sdr_dsp::AUDIO_RATE;
use perfect_sdr_dsp::morse::{self, Style};

/// Signs without a pause between them have so many letters at most, such as <SK>.
const LONGEST: usize = 4;

/// How long the pauses are, in samples.
struct Pauses {
    /// How much longer the one between two words is than the one between two letters.
    more: usize,
    /// So much is left away after a letter that is only a part of a sign.
    joined: usize,
}

impl Pauses {
    fn of(style: &Style) -> Self {
        let length = |text| morse::key_with(text, style).len();
        // The longer one is 7 parts and the other one 3.
        let more = length("E E").saturating_sub(length("EE"));
        let word = more as f64 * 7.0 / 4.0;
        let dot = 1.2 / f64::from(style.possible().speed) * f64::from(AUDIO_RATE);
        Self {
            more,
            joined: (word - dot).max(0.0) as usize,
        }
    }
}

/// Whether there is a code for this sign.
pub fn has_code(c: char) -> bool {
    !morse::marks(c.encode_utf8(&mut [0; 4]), &Style::default()).is_empty()
}

/// The first letter of a text, or several if they are one sign: `<SK>` is sent without pauses.
pub fn first_sign(text: &VecDeque<char>) -> usize {
    if text.front() != Some(&'<') {
        return 1;
    }
    let inside = text.iter().skip(1).take(LONGEST + 1);
    let end = inside.clone().position(|c| *c == '>');
    match end {
        Some(end) if end > 0 && inside.take(end).all(|c| c.is_ascii_alphabetic()) => end + 2,
        _ => 1,
    }
}

/// Makes how far the key is down, or a tone that is keyed.
pub struct Keying {
    style: Style,
    pauses: Pauses,
    /// The tone, for a transmitter in a sideband.
    hz: Option<f64>,
    signs: VecDeque<String>,
    ready: VecDeque<f32>,
    taken: u64,
    /// Nothing was sent for a while.
    rests: bool,
    /// A space came last. More of them make no longer pause.
    is_apart: bool,
    is_over: bool,
}

impl Keying {
    pub fn new(style: Style, hz: Option<f64>) -> Self {
        Self {
            pauses: Pauses::of(&style),
            style,
            hz,
            signs: VecDeque::new(),
            ready: VecDeque::new(),
            taken: 0,
            rests: true,
            is_apart: false,
            is_over: false,
        }
    }

    pub fn push(&mut self, sign: &str) {
        self.signs.push_back(sign.into());
    }

    pub fn waiting(&self) -> usize {
        self.signs.iter().map(|s| s.chars().count()).sum()
    }

    pub fn finish(&mut self) {
        self.is_over = true;
    }

    fn sign(&mut self, sign: &str) {
        if sign.trim().is_empty() {
            // The letter before has a pause already.
            let more = if self.rests || self.is_apart {
                0
            } else {
                self.pauses.more
            };
            self.is_apart = true;
            self.ready.extend(std::iter::repeat_n(0.0, more));
            return;
        }
        let letters: Vec<char> = sign.chars().filter(|c| has_code(*c)).collect();
        for (i, letter) in letters.iter().enumerate() {
            let style = Style {
                first_ms: if self.rests { self.style.first_ms } else { 0.0 },
                ..self.style
            };
            let mut key = morse::key_with(letter.encode_utf8(&mut [0; 4]), &style);
            let less = match i + 1 < letters.len() {
                true => self.pauses.joined,
                false => self.pauses.more,
            };
            key.truncate(key.len().saturating_sub(less));
            self.ready.extend(key);
            (self.rests, self.is_apart) = (false, false);
        }
    }

    /// The next part, less than `count` only at the end.
    pub fn take(&mut self, count: usize) -> Vec<f32> {
        while self.ready.len() < count {
            match self.signs.pop_front() {
                Some(sign) => self.sign(&sign),
                None if self.is_over => break,
                None => {
                    self.rests = true;
                    self.ready.resize(count, 0.0);
                }
            }
        }
        let count = count.min(self.ready.len());
        let first = self.taken;
        self.taken += count as u64;
        let part = self.ready.drain(..count);
        let Some(hz) = self.hz else {
            return part.collect();
        };
        let tone = |i: u64| (TAU * (hz * i as f64 / f64::from(AUDIO_RATE)).fract()).sin() as f32;
        part.zip(first..).map(|(key, i)| key * tone(i)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(text: &str, style: Style) -> Vec<f32> {
        let mut keying = Keying::new(style, None);
        let mut rest: VecDeque<char> = text.chars().collect();
        while !rest.is_empty() {
            let sign: String = rest.drain(..first_sign(&rest).min(rest.len())).collect();
            keying.push(&sign);
        }
        keying.finish();
        keying.take(usize::MAX)
    }

    #[test]
    fn letters_have_the_same_time_as_a_whole_text() {
        let farnsworth = Style {
            spacing: 10.0,
            weight: 60.0,
            first_ms: 20.0,
            compensation_ms: 5.0,
            ..Style::new(20.0)
        };
        for style in [Style::new(5.0), Style::new(33.0), farnsworth] {
            let whole = morse::key_with("CQ DE Q1ABC", &style);
            let single = made("CQ DE  Q1ABC ", style);
            // Every letter may be rounded to a sample.
            let beside = whole.len().abs_diff(single.len());
            assert!(beside < 20, "{beside}");
            let down = |key: &[f32]| key.iter().filter(|k| **k > 0.5).count();
            assert!(down(&whole).abs_diff(down(&single)) < 40);
        }
    }

    #[test]
    fn a_sign_of_two_letters_has_no_pause() {
        // <SK> is ...-.- : 3 + 2 + 2 + 3 + 1 + 3 dots with 5 pauses, and the pause of a letter.
        let dot = AUDIO_RATE as usize * 6 / 100;
        let sound = made("<SK>", Style::new(20.0));
        assert!(sound.len().abs_diff((3 + 3 + 1 + 3 + 5 + 3) * dot) < 10);
        let text = |t: &str| t.chars().collect::<VecDeque<_>>();
        assert_eq!(first_sign(&text("<SK> K")), 4);
        assert_eq!(first_sign(&text("<3 K")), 1);
        assert_eq!(first_sign(&text("<>")), 1);
        assert_eq!(first_sign(&text("K <SK>")), 1);
    }

    #[test]
    fn it_waits_for_more() {
        let mut keying = Keying::new(Style::new(20.0), Some(700.0));
        assert_eq!(keying.take(960), vec![0.0; 960]);
        keying.push("E");
        assert_eq!(keying.waiting(), 1);
        let sound = keying.take(48_000);
        assert_eq!(sound.len(), 48_000);
        let loud = sound.iter().filter(|x| x.abs() > 0.01).count();
        assert!((2_400..3_200).contains(&loud), "{loud}");
        keying.finish();
        assert!(keying.take(10).is_empty());
        assert!(has_code('q') && has_code('?') && !has_code('\u{e9}') && !has_code(' '));
    }
}
