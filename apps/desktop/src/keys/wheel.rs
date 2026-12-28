// SPDX-License-Identifier: MPL-2.0

//! The mouse wheel, how far a step tunes, and the digits of the receiver: holding one goes on, and the arrow keys go
//! from one to the next.
//!
//! Without a choice of the person the wheel does what it always did. Shift turns twice as far, Ctrl or Cmd five times.

use gpui::{Context, Keystroke, Modifiers, ScrollEvent, ScrollSource};

use super::deeds::Aims;
use crate::station::*;

pub const ROUND: &str = "Turn the wheel round";
pub const BY_MODE: &str = "Steps by mode";
pub const COARSE: &str = "Coarse steps";

/// Fine and coarse for each kind of mode, with what they are at first.
pub const STEPS: [(&str, &str); 6] = [
    ("Step, CW and data", "10 Hz"),
    ("Coarse step, CW and data", "100 Hz"),
    ("Step, SSB", "100 Hz"),
    ("Coarse step, SSB", "1 kHz"),
    ("Step, AM and FM", "5 kHz"),
    ("Coarse step, AM and FM", "25 kHz"),
];

const CHOICES: [(&str, f64); 18] = [
    ("1 Hz", 1.0),
    ("5 Hz", 5.0),
    ("10 Hz", 10.0),
    ("20 Hz", 20.0),
    ("50 Hz", 50.0),
    ("100 Hz", 100.0),
    ("500 Hz", 500.0),
    ("1 kHz", 1e3),
    ("2.5 kHz", 2.5e3),
    ("5 kHz", 5e3),
    ("6.25 kHz", 6.25e3),
    ("9 kHz", 9e3),
    ("10 kHz", 1e4),
    ("12.5 kHz", 12.5e3),
    ("25 kHz", 25e3),
    ("50 kHz", 5e4),
    ("100 kHz", 1e5),
    ("1 MHz", 1e6),
];

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    let known = STEPS.iter().any(|s| s.0 == name);
    known.then(|| CHOICES.map(|c| c.0).to_vec())
}

/// Until a held digit goes on, and between two steps then, in frames of 25 ms.
const FIRST: u64 = 18;
const NEXT: u64 = 4;
/// So long the arrow keys belong to a digit that was chosen.
const CHOSEN: u64 = 400;
/// The highest digit that is shown.
const LAST: usize = 9;

/// A digit under the mouse button.
struct Hold {
    receiver: usize,
    hz: f64,
    next: u64,
}

#[derive(Default)]
pub struct Wheel {
    pub(super) aims: Aims,
    hold: Option<Hold>,
    /// The digit the arrow keys belong to, by its place from the right, and since when.
    digit: Option<(usize, u64)>,
}

/// How much farther something turns while these keys are down.
fn factor(keys: &Modifiers, mac: bool) -> f64 {
    let strong = if mac { keys.platform } else { keys.control };
    let double = if keys.shift { 2.0 } else { 1.0 };
    double * if strong { 5.0 } else { 1.0 }
}

impl Station {
    /// The steps of the wheel for tuning: with the keys that are down, and in the direction the person wants.
    pub fn tuning_steps(&mut self, event: &ScrollEvent) -> f64 {
        let steps = self.scroll_steps(&event.delta);
        let round = self.is_on(ROUND) && event.source != ScrollSource::Touch;
        let steps = if round { -steps } else { steps };
        steps * factor(&event.modifiers, cfg!(target_os = "macos"))
    }

    fn step_for(&self, group: usize) -> f64 {
        let place = group * 2 + usize::from(self.is_on(COARSE));
        let chosen = self.option(STEPS[place].0);
        let chosen = CHOICES.iter().find(|c| c.0 == chosen);
        chosen.map_or(self.step, |c| c.1)
    }

    /// How far one notch of the wheel or an arrow key tunes the selected receiver, in Hz.
    pub fn tuning_step(&self) -> f64 {
        if !self.is_on(BY_MODE) {
            return self.step;
        }
        let data = matches!(self.place(), Screen::Ft8);
        self.step_for(match self.receiver().map(|r| r.mode) {
            _ if data => 0,
            Some(Mode::Cw) => 0,
            Some(Mode::Usb | Mode::Lsb) => 1,
            _ => 2,
        })
    }

    /// The same for the transceiver, whose mode can be another one.
    pub(super) fn transceiver_step(&self) -> f64 {
        use perfect_sdr_rig::Mode as Radio;
        if !self.is_on(BY_MODE) {
            return self.step;
        }
        let mode = self.transceiver.status.mode.as_ref();
        self.step_for(match mode.and_then(|m| m.like) {
            Some(Radio::Lsb | Radio::Usb) => 1,
            Some(Radio::Am | Radio::Fm | Radio::Wfm) => 2,
            // The others are Morse code and data.
            _ => 0,
        })
    }

    /// One step for everything, as it is chosen where one listens.
    pub fn choose_tuning_step(&mut self, hz: f64) {
        self.step = hz;
        self.on.remove(BY_MODE);
        self.unsaved = true;
    }

    // The digits

    /// The mouse button went down on the upper or lower half of a digit.
    pub fn press_receiver_digit(&mut self, receiver: usize, hz: f64) {
        self.shift(receiver, hz);
        self.keys.wheel.digit = Some((hz.abs().log10().round() as usize, self.ticks));
        self.keys.wheel.hold = Some(Hold {
            receiver,
            hz,
            next: self.ticks + FIRST,
        });
    }

    pub fn let_digit_go(&mut self) {
        self.keys.wheel.hold = None;
    }

    /// The digit the arrow keys belong to, if any.
    pub fn chosen_digit(&self) -> Option<usize> {
        self.keys.wheel.digit.map(|d| d.0)
    }

    pub fn leave_digit(&mut self) {
        self.keys.wheel.digit = None;
    }

    /// An arrow key while the keyboard is at the frequency. Returns whether it was for the digits.
    pub fn enter_digits(&mut self, key: &Keystroke) -> bool {
        let side = ["left", "right"].contains(&key.key.as_str());
        if self.chosen_digit().is_some() || !side || key.modifiers.modified() {
            return false;
        }
        // The kHz are the ones one turns most.
        self.keys.wheel.digit = Some((3, self.ticks));
        true
    }

    pub(super) fn digit_key(&mut self, key: &Keystroke) -> bool {
        let Some(place) = self.chosen_digit() else {
            return false;
        };
        if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
            return false;
        }
        let turned = match (key.key.as_str(), key.key_char.as_deref()) {
            ("left", _) => {
                self.keys.wheel.digit = Some(((place + 1).min(LAST), self.ticks));
                return true;
            }
            ("right", _) => {
                self.keys.wheel.digit = Some((place.saturating_sub(1), self.ticks));
                return true;
            }
            ("up" | "+", _) | (_, Some("+")) => 1.0,
            ("down" | "-", _) | (_, Some("-")) => -1.0,
            _ => return false,
        };
        self.keys.wheel.digit = Some((place, self.ticks));
        self.shift(self.selected(), turned * 10f64.powi(place as i32));
        true
    }

    pub(super) fn follow_digit(&mut self, cx: &mut Context<Self>) {
        let ticks = self.ticks;
        if self.keys.wheel.digit.is_some_and(|d| ticks > d.1 + CHOSEN) {
            self.leave_digit();
            cx.notify();
        }
        let Some(hold) = self.keys.wheel.hold.as_mut() else {
            return;
        };
        if ticks < hold.next {
            return;
        }
        hold.next = ticks + NEXT;
        let (receiver, hz) = (hold.receiver, hold.hz);
        self.shift(receiver, hz);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_turn_farther() {
        let keys = |shift, control, platform| Modifiers {
            shift,
            control,
            platform,
            ..Default::default()
        };
        assert_eq!(factor(&keys(false, false, false), false), 1.0);
        assert_eq!(factor(&keys(true, false, false), false), 2.0);
        assert_eq!(factor(&keys(false, true, false), false), 5.0);
        assert_eq!(factor(&keys(true, true, false), false), 10.0);
        assert_eq!(factor(&keys(false, true, false), true), 1.0);
        assert_eq!(factor(&keys(false, false, true), true), 5.0);
    }

    #[test]
    fn the_first_steps_can_be_chosen() {
        for (name, first) in STEPS {
            assert!(entries(name).unwrap().contains(&first), "{name}");
        }
        assert_eq!(entries("Step"), None);
    }
}
