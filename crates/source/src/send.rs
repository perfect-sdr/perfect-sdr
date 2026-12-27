// SPDX-License-Identifier: MPL-2.0

//! The way to the air. A radio that can transmit hands out a [`Transmitter`] through [`crate::Control::transmitter`].
//!
//! It is silent until [`Transmitter::open`], and again when what that returns is dropped. Whether somebody may send
//! there is not decided here.

use std::io;

use num_complex::Complex32;

/// What is known about a transmitter.
#[derive(Clone, Debug, PartialEq)]
pub struct SendInfo {
    pub name: String,
    /// Lowest and highest frequency in Hz.
    pub range: (f64, f64),
    /// Least and most power in dB. 0 is all the radio has, and nothing is louder.
    pub power: (f32, f32),
    /// Whether it receives while it sends.
    pub duplex: bool,
}

/// How a transmission begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carrier {
    /// In Hz, as the clock of the radio counts them.
    pub frequency: f64,
    /// In dB, see [`SendInfo::power`].
    pub power_db: f32,
}

pub trait Transmitter: Send + Sync {
    fn info(&self) -> SendInfo;
    /// Switches the transmitter on. It sends nothing before the first [`Sending::write`].
    fn open(&self, carrier: Carrier) -> io::Result<Box<dyn Sending>>;
}

/// A transmitter that is on. Dropping it switches it off.
pub trait Sending: Send {
    /// Samples per second that [`Sending::write`] expects, a multiple of 240 000.
    fn rate(&self) -> u32;
    /// The middle of what is sent in Hz, which can be a little beside what was asked for.
    fn frequency(&self) -> f64;
    /// Sends samples between -1 and 1. Waits while the radio still has enough, so that it sets the pace.
    fn write(&mut self, samples: &[Complex32]) -> io::Result<()>;
    fn set_frequency(&mut self, hz: f64) -> io::Result<()>;
    fn set_power(&mut self, db: f32) -> io::Result<()>;
    /// Switches it off at once. What was written but not sent yet is lost.
    fn stop(&mut self) -> io::Result<()>;
}
