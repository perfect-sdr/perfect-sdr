// SPDX-License-Identifier: MPL-2.0

//! Handheld radios that are programmed with a cable.
//!
//! An [`Image`] is everything a radio has in its memory: its [`Channel`]s, its settings and what only the radio itself
//! understands. A [`Job`] reads it, or writes a changed one back. [`doppler`] makes a row of channels for the pass of a
//! satellite, because such a radio cannot be tuned while it is in use.
//!
//! Rules that keep a radio safe:
//!
//! - Nothing is written before the whole memory was read and handed over to be kept.
//! - Only rows that differ are written, and they are read again afterwards.
//! - The part with the limits of the bands and the adjustment of the squelch is read, but never written.
//! - Channels are only written to a radio that still has those that were read before, so that several radios of the same
//!   kind are not mixed up.
//!
//! So far this is the UV-5R of Baofeng with its many names. Others with another protocol get a file beside `uv5r.rs`.
//!
//! What is known about the protocol and the memory comes from descriptions and programs under the MIT license:
//! radiofoundry.org/docs/spec/hardware-uv5r-chirp-image, github.com/springfield-ham-radio/radio-module-baofeng and
//! github.com/bogde/uv5rtool. Nothing here was taken from CHIRP.

mod channel;
mod csv;
pub mod doppler;
mod image;
mod job;
pub mod made_up;
mod port;
mod settings;
mod uv5r;

pub use channel::{CODES, Channel, NAME, Power, TONES, Tone, possible, usual};
pub use csv::{from_csv, to_csv};
pub use image::{COUNT, Image};
pub use job::{Done, Job, Progress, Task};
pub use port::{is_serial, serial_ports, usb_ports};
pub use settings::{SETTINGS, Setting};
