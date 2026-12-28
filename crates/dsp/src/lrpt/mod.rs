// SPDX-License-Identifier: MPL-2.0

//! LRPT: the pictures that the weather satellites Meteor-M send on 137 MHz.
//!
//! The satellite sends offset QPSK with 72,000 or 80,000 symbols per second. Below that lie, from the outside to the
//! inside: an interleaver (only at the higher rate), a differential and a convolutional code, frames with a
//! Reed-Solomon code, packets, and strips of pictures that are packed like a JPEG. Made from the recommendations of
//! CCSDS (131.0-B, 132.0-B, 133.0-B), the LRPT/AHRPT specification of the CGMS and the description of JPEG (ITU T.81).

mod code;
mod frame;
mod jpeg;
pub mod make;
mod modem;
mod picture;
mod solomon;

#[cfg(test)]
mod tests;

use num_complex::Complex32;

use code::{Deinterleaver, Viterbi};
use frame::Framer;
use modem::Modem;
pub use picture::{Channel, Drawn, HIGH, Picture, View, WIDE};

/// Samples per second that the receiver wants.
pub const RATE: u32 = crate::CHANNEL_RATE;
/// How much of the band the signal takes, in Hz.
pub const WIDTH: f64 = 120_000.0;
/// The signal is found this far from where it should be, in Hz.
pub const REACH: f64 = 15_000.0;

/// How the reception goes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    /// The rhythm of the signal is found and followed.
    pub locked: bool,
    /// Symbols per second, 0 until a signal was found.
    pub symbols: u32,
    /// How far the signal is beside the middle, in Hz.
    pub offset: f32,
    /// How clear the symbols are, in dB.
    pub quality: f32,
    /// The part of the bits that arrive wrong, before they are corrected.
    pub errors: f32,
    /// Frames that arrived without a fault, or could be repaired.
    pub good: u64,
    /// Frames that could not be repaired.
    pub bad: u64,
    /// When the last good frame came, in seconds of signal.
    pub last_good: Option<f64>,
    /// Seconds of signal so far.
    pub seconds: f64,
}

/// Makes pictures from samples at [`RATE`], with the signal near the middle.
pub struct Receiver {
    modem: Modem,
    deinterleaver: Deinterleaver,
    viterbi: Viterbi,
    framer: Framer,
    picture: Picture,
    state: State,
    samples: u64,
    /// The picture is complete.
    is_over: bool,
    soft: Vec<f32>,
    pairs: Vec<f32>,
    bits: Vec<u8>,
}

impl Default for Receiver {
    fn default() -> Self {
        Self::new()
    }
}

impl Receiver {
    pub fn new() -> Self {
        Self {
            modem: Modem::new(),
            deinterleaver: Deinterleaver::new(),
            viterbi: Viterbi::new(),
            framer: Framer::new(),
            picture: Picture::default(),
            state: State::default(),
            samples: 0,
            is_over: false,
            soft: Vec::new(),
            pairs: Vec::new(),
            bits: Vec::new(),
        }
    }

    pub fn process(&mut self, samples: &[Complex32]) {
        self.samples += samples.len() as u64;
        self.state.seconds = self.samples as f64 / f64::from(RATE);
        self.soft.clear();
        self.modem.process(samples, &mut self.soft);
        let symbols = self.modem.symbols();
        if symbols != self.state.symbols {
            self.state.symbols = symbols;
            self.deinterleaver = Deinterleaver::new();
            self.viterbi = Viterbi::new();
        }
        self.bits.clear();
        if symbols == modem::RATES[1] {
            self.pairs.clear();
            self.deinterleaver.process(&self.soft, &mut self.pairs);
            self.viterbi.decode(&self.pairs, &mut self.bits);
        } else {
            self.viterbi.search_and_decode(&self.soft, &mut self.bits);
        }
        for frame in self.framer.process(&self.bits) {
            if std::mem::take(&mut self.is_over) {
                self.picture = Picture::default();
            }
            self.picture.frame(&frame);
            self.state.last_good = Some(self.state.seconds);
        }
        (self.state.good, self.state.bad) = (self.framer.good, self.framer.bad);
        self.state.locked = self.modem.is_locked();
        self.state.offset = self.modem.offset();
        self.state.quality = self.modem.quality();
        self.state.errors = self.viterbi.errors();
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// What was received so far. It grows at the end, and gaps in it can close.
    pub fn picture(&self) -> &Picture {
        &self.picture
    }

    /// The next frame begins a new picture.
    pub fn end_picture(&mut self) {
        self.is_over = true;
    }
}
