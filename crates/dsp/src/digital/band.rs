// SPDX-License-Identifier: MPL-2.0

//! Reads all signals of one mode that are in the band at the same time.

use num_complex::Complex32;

use super::places::Places;
use super::receiver::Receiver;
use super::{Kind, Mode, RATE};

/// Only this part of the band is looked at, in Hz to each side. The rest has the edge of a filter.
pub const REACH: f64 = 20_000.0;

/// A signal in the band.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Station {
    /// Stays the same as long as the signal is there.
    pub number: u64,
    pub hz: f64,
    pub text: String,
    pub quality: f32,
    /// As in [`super::Reading`].
    pub snr: Option<f32>,
    pub imd: Option<f32>,
    pub speed: Option<f32>,
}

struct Heard {
    number: u64,
    receiver: Receiver,
    hz: f64,
    /// Samples since it was read.
    silent: usize,
    was_read: bool,
}

pub struct Band {
    mode: Mode,
    is_reversed: bool,
    squelch: f32,
    places: Places,
    heard: Vec<Heard>,
    next: u64,
}

impl Band {
    pub fn new(mode: Mode, is_reversed: bool) -> Self {
        Self {
            mode,
            is_reversed,
            squelch: 0.5,
            places: Places::new(mode),
            heard: Vec::new(),
            next: 0,
        }
    }

    /// Whether there is something to read for this mode. Pictures of text have to be looked at one by one.
    pub fn is_possible(mode: Mode) -> bool {
        !mode.is_picture()
    }

    /// How many are read at the same time. Wide ones take more work, and there is less room for them.
    fn most(&self) -> usize {
        ((4_000.0 / self.mode.width()) as usize).clamp(4, 24)
    }

    /// The whole band has moved by so much: a signal that was at 0 Hz is now at `hz`.
    pub fn move_by(&mut self, hz: f64) {
        for heard in &mut self.heard {
            heard.hz += hz;
            heard.receiver.move_to(heard.hz);
        }
        self.heard.retain(|h| h.hz.abs() < REACH);
        self.places.move_by(hz);
    }

    /// All that were read, the lowest first.
    pub fn stations(&self) -> Vec<Station> {
        let read = self.heard.iter().filter(|h| h.was_read);
        let mut all: Vec<Station> = read
            .map(|h| {
                let reading = h.receiver.reading();
                Station {
                    number: h.number,
                    hz: reading.found.unwrap_or(h.hz),
                    text: reading.text.clone(),
                    quality: reading.quality,
                    snr: reading.snr,
                    imd: reading.imd,
                    speed: reading.speed,
                }
            })
            .collect();
        all.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        all
    }

    /// Takes the next part of the band, at [`RATE`].
    pub fn process(&mut self, input: &[Complex32]) {
        for heard in &mut self.heard {
            heard.receiver.process(input);
            let is_locked = heard.receiver.reading().is_locked;
            heard.silent = if is_locked {
                0
            } else {
                heard.silent + input.len()
            };
            heard.was_read |= is_locked && !heard.receiver.reading().text.trim().is_empty();
        }
        // The slow modes need longer until they are read for the first time.
        let patience = match self.mode.kind() {
            Kind::Rtty { .. } | Kind::Psk { .. } => 10,
            _ => 45,
        };
        self.heard.retain(|h| {
            let patience = if h.was_read { 60 } else { patience };
            h.silent < patience * RATE as usize
        });
        if let Some(places) = self.places.process(input) {
            self.read(places);
        }
    }

    /// Where something is sent in the band, also if it is not read, the lowest first.
    pub fn places(&self) -> Vec<f64> {
        self.places.seen()
    }

    /// From this quality on the text of a signal is written, 0 to 1.
    pub fn set_squelch(&mut self, squelch: f32) {
        self.squelch = squelch;
        for heard in &mut self.heard {
            heard.receiver.set(true, squelch);
        }
    }

    /// Begins to read signals that are not read yet, the strongest first.
    fn read(&mut self, places: Vec<f64>) {
        for hz in places {
            let is_known = self.heard.iter().any(|h| {
                let there = h.receiver.reading().found.unwrap_or(h.hz);
                (there - hz).abs() < 0.6 * self.mode.width()
            });
            if is_known || self.heard.len() >= self.most() {
                continue;
            }
            let mut receiver = Receiver::new(self.mode, hz, self.is_reversed);
            receiver.set(true, self.squelch);
            self.heard.push(Heard {
                number: self.next,
                receiver,
                hz,
                silent: 0,
                was_read: false,
            });
            self.next += 1;
        }
    }
}
