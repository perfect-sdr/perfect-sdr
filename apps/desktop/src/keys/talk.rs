// SPDX-License-Identifier: MPL-2.0

//! Push to talk with a key or a button: the transceiver transmits as long as it is down.
//!
//! It is let go when the key comes up, when one of the keys pressed with it comes up, when the window loses the focus,
//! because then nobody tells about the key any more, and when a knob is unplugged. The longest time for sending ends it
//! like everything else that is sent, see `transceiver/send.rs`, and then it does not begin again by itself.

use gpui::{AnyWindowHandle, Context, KeyDownEvent, KeyUpEvent, Modifiers};

use crate::station::*;

pub const TALK: &str = "Push to talk";
pub const HERE: &str = "Push to talk with this microphone";

pub fn is_talk(name: &str) -> bool {
    [TALK, HERE].iter().any(|t| t.eq_ignore_ascii_case(name))
}

/// What is held down.
#[derive(Clone, PartialEq, Debug)]
pub enum By {
    Key(String, Modifiers),
    /// A device and its control.
    Knob(String, String),
}

struct Held {
    by: By,
    /// The window that had the focus then.
    window: Option<AnyWindowHandle>,
    /// It was sending, and nothing has ended that so far.
    sends: bool,
}

#[derive(Default)]
pub struct Talk(Option<Held>);

fn within(small: &Modifiers, large: &Modifiers) -> bool {
    [
        (small.control, large.control),
        (small.alt, large.alt),
        (small.shift, large.shift),
        (small.platform, large.platform),
    ]
    .iter()
    .all(|(needed, there)| *there || !needed)
}

impl Station {
    pub(super) fn talk_by_key(&mut self, name: &str, event: &KeyDownEvent, cx: &mut Context<Self>) {
        // A key that was already down when it became one for talking.
        if event.is_held {
            return;
        }
        let key = &event.keystroke;
        self.begin_talk(name, By::Key(key.key.clone(), key.modifiers), cx);
    }

    pub fn begin_talk(&mut self, name: &str, by: By, cx: &mut Context<Self>) {
        if self.keys.talk.0.is_some() {
            return;
        }
        let done = match name.eq_ignore_ascii_case(HERE) {
            true => self.speak_over(),
            false => self.key_over(true),
        };
        self.keys.talk.0 = Some(Held {
            by,
            window: cx.active_window(),
            sends: done.is_ok(),
        });
        self.or_say(done);
    }

    /// The same key again, which the system repeats while it is down.
    pub(super) fn is_held_key(&self, event: &KeyDownEvent) -> bool {
        matches!(&self.keys.talk.0, Some(Held { by: By::Key(key, _), .. }) if *key == event.keystroke.key)
    }

    /// Whether a key or a button is held for talking.
    pub fn talks(&self) -> bool {
        self.keys.talk.0.as_ref().is_some_and(|h| h.sends)
    }

    pub fn end_talk(&mut self) {
        // What was begun since then belongs to somebody else.
        if self.keys.talk.0.take().is_some_and(|h| h.sends) {
            self.stop_over();
        }
    }

    pub fn key_up(&mut self, event: &KeyUpEvent) {
        let key = &event.keystroke.key;
        if matches!(&self.keys.talk.0, Some(Held { by: By::Key(held, _), .. }) if held == key) {
            self.end_talk();
        }
    }

    pub fn modifiers_changed(&mut self, now: &Modifiers) {
        if matches!(&self.keys.talk.0, Some(Held { by: By::Key(_, needed), .. }) if !within(needed, now))
        {
            self.end_talk();
        }
    }

    pub fn knob_up(&mut self, device: &str, control: &str) {
        if matches!(&self.keys.talk.0, Some(Held { by: By::Knob(d, c), .. }) if d == device && c == control)
        {
            self.end_talk();
        }
    }

    pub(super) fn follow_talk(&mut self, cx: &mut Context<Self>) {
        let Some(held) = &self.keys.talk.0 else {
            return;
        };
        let gone = match &held.by {
            By::Knob(device, _) => !self.has_knob(device),
            By::Key(..) => false,
        };
        let left = held.window.is_some() && held.window != cx.active_window();
        if gone || left {
            return self.end_talk();
        }
        if held.sends
            && !self.is_over()
            && let Some(held) = &mut self.keys.talk.0
        {
            held.sends = false;
        }
    }
}
