// SPDX-License-Identifier: MPL-2.0

//! Sends a call again and again until somebody answers.

use super::options::REPEAT;
use super::*;
use crate::tablet::quick_log::LINE;

#[derive(Default)]
pub(super) struct Timer {
    /// The switch as it was at the last look.
    was_on: bool,
    /// The tick of the next call.
    next: Option<u64>,
    /// What stood in the fields when the last call ended. A change is an answer.
    typed: (String, String),
}

impl Station {
    fn typed_now(&self) -> (String, String) {
        (self.text(TEXT).into(), self.text(LINE).into())
    }

    /// Seconds until the next call.
    pub(super) fn repeats_in(&self) -> Option<u64> {
        let next = self.outgoing.timer.next?;
        Some(next.saturating_sub(self.ticks).div_ceil(40))
    }

    pub fn end_repeating(&mut self) {
        self.on.remove(REPEAT);
        self.outgoing.timer = Timer::default();
    }

    /// The button: sends what is typed or was sent last, and repeats it from then on.
    pub fn press_repeat(&mut self) {
        if self.is_on(REPEAT) {
            return self.end_repeating();
        }
        self.on.insert(REPEAT);
        if !self.is_outgoing() && !self.text(TEXT).trim().is_empty() {
            self.send_typed();
        }
    }

    /// Runs with every tick, after what is being sent was looked at.
    pub(super) fn follow_repeating(&mut self) {
        let is_on = self.is_on(REPEAT);
        let was_on = std::mem::replace(&mut self.outgoing.timer.was_on, is_on);
        if !is_on {
            self.outgoing.timer.next = None;
            return;
        }
        if self.is_outgoing() || self.outgoing.asked.is_empty() {
            self.outgoing.timer.next = None;
            return;
        }
        let Some(next) = self.outgoing.timer.next else {
            // At once when it is switched on, and else after the pause.
            let wait = if was_on { self.repeat_ticks() } else { 0 };
            self.outgoing.timer.next = Some(self.ticks + wait);
            self.outgoing.timer.typed = self.typed_now();
            return;
        };
        if self.outgoing.timer.typed != self.typed_now() {
            self.end_repeating();
            return self.say("Repeating has ended, because you type");
        }
        if self.ticks < next {
            return;
        }
        self.outgoing.timer.next = None;
        if self.outgoing_way() == Way::Test {
            self.end_repeating();
            return self.say("Repeating needs a transmitter that is allowed to send");
        }
        let text = self.outgoing.asked.clone();
        if let Err(why) = self.send_words(text) {
            self.end_repeating();
            self.say(why);
        }
    }
}
