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
//! - The parts with the limits of the bands and the adjustment of the radio are read, but never written.
//! - Channels are only written to a radio that still has those that were read before, so that several radios of the same
//!   kind are not mixed up.
//!
//! Each [`Family`] of radios has its own file with its memory and with how it talks over the cable: `uv5r.rs`, `uvk5.rs`,
//! `bf888s.rs`, `bft1.rs` and `uvb5.rs`. The last three talk in the same way, which is in `program.rs`.
//!
//! What is known about the protocols and memories comes from descriptions and programs with licenses that allow it. Only
//! facts were taken:
//!
//! - UV-5R: radiofoundry.org/docs/spec/hardware-uv5r-chirp-image, github.com/springfield-ham-radio/radio-module-baofeng
//!   and github.com/bogde/uv5rtool (MIT)
//! - UV-K5: github.com/DualTachyon/uv-k5-firmware and github.com/egzumer/uv-k5-firmware-custom (Apache 2.0)
//! - BF-888S, BF-T1, UV-B5: github.com/sergev/baoclone by Serge Vakulenko, KK6ABQ (BSD)
//!
//! Nothing here was taken from CHIRP.

// Many radios have only one piece of memory where others have several.
#![allow(clippy::single_range_in_vec_init)]

mod bf888s;
mod bft1;
mod channel;
mod csv;
pub mod doppler;
mod family;
mod image;
mod job;
pub mod made_up;
mod port;
mod program;
mod settings;
mod uv5r;
mod uvb5;
mod uvk5;

pub use channel::{CODES, Channel, Power, TONES, Tone};
pub use csv::{from_csv, to_csv};
pub use family::Family;
pub use image::Image;
pub use job::{Done, Job, Progress, Task};
pub use port::{is_serial, serial_ports, usb_ports};
pub use settings::Setting;
