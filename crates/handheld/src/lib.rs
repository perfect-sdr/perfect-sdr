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
//! Each [`Family`] of radios has its facts in one place: where its channels and settings are, and how it talks over the
//! cable. Most of the small ones talk in the same way, which is in `program.rs`, and have their channels in rows, which are
//! described in a table for `table.rs`. A new model is then mostly a new table. The others have code of their own: `uv5r.rs`
//! and `uv17pro.rs` for Baofeng, `uvk5.rs`, `uv88.rs`, `uvb5.rs`, `bft1.rs`, `wouxun.rs`, `rh5pro.rs`, `ft4.rs`,
//! `icom.rs`, `btech.rs`, `at778.rs`, `yaesu.rs` and `vx.rs`.
//!
//! What is known about the protocols and memories comes from descriptions and from other programs. Only facts were taken,
//! such as addresses, speeds and commands:
//!
//! - UV-5R: radiofoundry.org/docs/spec/hardware-uv5r-chirp-image, github.com/springfield-ham-radio/radio-module-baofeng
//!   and github.com/bogde/uv5rtool (MIT)
//! - The relatives of the UV-5R: their first words, bands and the order of their powers, from CHIRP
//! - UV-K5: github.com/DualTachyon/uv-k5-firmware and github.com/egzumer/uv-k5-firmware-custom (Apache 2.0)
//! - BF-888S, BF-T1, UV-B5: github.com/sergev/baoclone by Serge Vakulenko, KK6ABQ (BSD)
//! - UV-17 Pro, UV-5RM, UV-5R Mini, BF-F8HP Pro, BF-K6 and their relatives: the descriptions in
//!   github.com/ricktek954/newchirp and what CHIRP knows of them (both GPL), and github.com/MegaTheLEGEND/Open-UV5R-Mini
//! - TIDRADIO TD-H3, TD-H8 and TD-H9, Radtel, TYT TH-UV88, Wouxun, and the small radios of Retevis and others:
//!   addresses, first words and speeds from CHIRP, and the descriptions in github.com/ricktek954/newchirp
//! - 5RH Pro and UV-5RM Pro: the description in github.com/ricktek954/newchirp
//! - Yaesu FT-4X, FT-4V, FT-65 and FT-25: addresses and commands from CHIRP
//! - Icom IC-V80, IC-T70, IC-T10, IC-V86, IC-V82 and IC-U82: frames, addresses and bits from CHIRP
//! - BTECH UV-2501, UV-25X2, QYT KT8900 and those built alike: first words, answers and addresses from CHIRP
//! - AnyTone AT-778UV and those sold under other names: commands, what they say they are and addresses from CHIRP
//! - Yaesu FT-60, FT-7800, FT-8800, FT-8900, VX-6, VX-3, VX-7, VX-5, VX-8, VX-170, VX-177 and FT-1802M: the order in which they copy, addresses and bits from CHIRP
//! - Yaesu FT-70D, FT-1D, FT2D, FT3D, FT5D, FTM-3200D and FTM-7250D: addresses, bits and sums from CHIRP
//! - Baofeng UV-17, UV-13 Pro, Radtel RT-620 and the later Radioddity GA-510: the words of the greeting, the blocks and their order from CHIRP
//! - Kenwood TM-D710, TM-V71, TH-D72, TH-F6, TH-F7, TH-K2, TM-271, TM-281 and TM-471: commands and the order of the numbers in their lines from CHIRP
//! - Leixen VV-898 and those built alike: frames, addresses and bits from CHIRP
//! - TYT TH-9800 and TH-7800: commands, addresses and bits from CHIRP
//! - UV-K1 and the programs F4HWN and Dondji: the descriptions in github.com/ricktek954/newchirp and what CHIRP knows
//!
//! No code of CHIRP or NewChirp is in here, and none was translated.

// Many radios have only one piece of memory where others have several.
#![allow(clippy::single_range_in_vec_init)]

mod alinco;
mod at5888;
mod at5888iii;
mod at778;
mod bcm220;
mod bf888s;
mod bft1;
mod bft8;
mod bj9900;
mod btech;
mod channel;
mod csv;
mod d9000;
mod djg7;
pub mod doppler;
mod dr735;
mod family;
mod fd268;
mod ft1500;
mod ft2800;
mod ft2900;
mod ft4;
mod ft50;
mod ft7100;
mod ft8000;
mod ft8100;
mod ft8800;
mod ft90;
mod h777v4;
mod ha1;
mod hguv98;
mod icold;
mod icom;
mod image;
mod jc8810;
mod job;
mod kenwood;
mod kenwood_old;
mod kguv920;
mod kguvd1p;
mod kyd;
mod leixen;
mod lt725;
mod m6;
mod ma1;
pub mod made_up;
mod port;
mod program;
mod puxing;
mod px888k;
mod r2;
mod rb15;
mod rh5pro;
mod rt1;
mod rt21;
mod rt87;
mod rt880g;
mod rt98;
mod settings;
mod t18;
mod table;
mod tdh;
mod tdm11;
mod tdq8a;
mod termn;
mod tguv2p;
mod th9800;
mod thd74;
mod thk20;
mod thuv3r;
mod tk11;
mod tk270;
mod tk280;
mod tk3140;
mod tk760g;
mod tk8102;
mod uv17;
mod uv17pro;
mod uv3r;
mod uv50x3;
mod uv5118;
mod uv58plus;
mod uv5r;
mod uv8000;
mod uv88;
mod uvb5;
mod uvf8d;
mod uvk5;
mod uvl15w;
mod v6;
mod v8plus;
mod vx;
mod vx1;
mod vx150;
mod vx7;
mod vx8;
mod wouxun;
mod x3plus;
mod yaesu;

pub use channel::{CODES, Channel, Power, TONES, Tone};
pub use csv::{from_csv, to_csv};
pub use family::Family;
pub use image::Image;
pub use job::{Done, Job, Progress, Task};
pub use port::{is_serial, serial_ports, usb_ports};
pub use settings::Setting;
pub use yaesu::Hand;
