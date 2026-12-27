// SPDX-License-Identifier: MPL-2.0

//! Sends what the app wants, if a person at the station has allowed it.
//!
//! The power goes off when the app says so, when it has nothing to say for a moment, when it is gone or another one comes, when it
//! takes too long, and when the permission is taken back.

use std::time::{Duration, Instant};

use perfect_sdr_remote::{Decoder, Message, Order, Sender, Sent, What};

use crate::room::Radio;

/// The app says several times a second that all is well. After so long without that it is taken for gone.
const SILENCE: Duration = Duration::from_millis(1200);
/// Nothing is sent longer than that, whatever the app wants.
const LONGEST: f64 = 600.0;

/// How far something is that is sent, from [`Radio::sent`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub seconds: f64,
    pub on_air: bool,
    pub over: Option<Result<(), String>>,
}

#[derive(Default)]
pub struct Desk {
    now: Option<Sent>,
    decoder: Decoder,
    /// When the app said something about it last.
    heard: Option<Instant>,
}

impl Desk {
    pub fn is_sending(&self) -> bool {
        self.now.as_ref().is_some_and(|n| !n.over)
    }

    fn cut(&mut self, radio: &mut dyn Radio, why: Option<&str>) {
        if self.is_sending()
            && let Some(now) = &mut self.now
        {
            radio.end(true);
            (now.over, now.on_air) = (true, false);
            now.problem = why.map(Into::into);
        }
    }

    fn begin(&mut self, mut order: Order, radio: &mut dyn Radio, allowed: bool, busy: bool) {
        self.cut(radio, None);
        order.longest = order.longest.min(LONGEST);
        self.decoder = Decoder::default();
        self.heard = Some(Instant::now());
        let begun = match (allowed, busy) {
            (false, _) => Err("Nobody at the remote station has allowed to transmit".into()),
            (_, true) => Err("Another device transmits with the remote station now".into()),
            _ => radio.send(&order),
        };
        if begun.is_err() {
            // What another one sends goes on.
            if !busy {
                radio.end(true);
            }
        } else {
            let what = match &order.what {
                What::Morse(..) => "Morse code",
                What::Voice => "a voice",
                What::Tones => "tones",
            };
            log::info!("Sends {what} at {:.4} MHz", order.steer.frequency / 1e6);
        }
        self.now = Some(Sent {
            number: order.number,
            over: begun.is_err(),
            problem: begun.err(),
            ..Default::default()
        });
    }

    /// Takes what is about sending. `busy` is whether another guest sends now.
    pub fn take(&mut self, message: Message, radio: &mut dyn Radio, allowed: bool, busy: bool) {
        match message {
            Message::Send(order) => return self.begin(order, radio, allowed, busy),
            _ if !self.is_sending() => return,
            Message::Speak(wave) => {
                let mut sound = Vec::new();
                self.decoder.decode(&wave, &mut sound);
                radio.speak(&sound);
            }
            Message::Steer(steer) => radio.steer(&steer),
            Message::End(true) => self.cut(radio, None),
            Message::End(false) => radio.end(false),
            _ => return,
        }
        self.heard = Some(Instant::now());
    }

    /// Ends it if it has to end, and says how it is.
    pub fn follow(&mut self, radio: &mut dyn Radio, allowed: bool) -> Option<Sender> {
        let info = radio.sender();
        if !allowed {
            self.cut(
                radio,
                Some("Transmitting was switched off at the remote station"),
            );
        }
        if self.heard.is_none_or(|h| h.elapsed() > SILENCE) {
            self.cut(radio, Some("The line to the app broke"));
        }
        if self.is_sending()
            && let Some(now) = &mut self.now
        {
            let progress = radio.sent().unwrap_or(Progress {
                over: Some(Err("The radio is gone".into())),
                ..Default::default()
            });
            // In steps, because each change goes to the app.
            now.seconds = (progress.seconds * 2.0).floor() / 2.0;
            now.on_air = progress.on_air && progress.over.is_none();
            if let Some(over) = progress.over {
                (now.over, now.problem) = (true, over.err());
            }
        }
        Some(Sender {
            info: info?,
            allowed,
            now: self.now.clone(),
        })
    }

    /// The app is gone, or another one takes its place.
    pub fn leave(&mut self, radio: &mut dyn Radio) {
        self.cut(radio, None);
        self.now = None;
    }
}
