// SPDX-License-Identifier: MPL-2.0

//! Text sent as tones or as turns of the phase: RTTY, PSK, MFSK, DominoEX, THOR, FSQ, Throb, Olivia, Contestia, RTTYM, MT63
//! and Hellschreiber.
//!
//! Everything is made from published descriptions, or measured in recordings where there is none. Nothing is taken from
//! other programs.

mod band;
mod block;
mod fec;
pub(crate) mod front;
mod fsq;
mod grip;
mod hell;
mod ifk;
mod image;
mod make;
mod mfsk;
mod mt63;
mod places;
mod psk;
mod receiver;
pub mod rsid;
mod rtty;
mod strength;
mod throb;
mod varicode;
pub mod video;

use std::sync::Arc;

use num_complex::Complex32;

use crate::AUDIO_RATE;

pub use band::{Band, REACH, Station};
pub use hell::{Column, ROWS};
pub use image::{Picture, can_send_picture};
pub use make::{Sender, can_send, picture, signal, sound};
pub use places::Places;
pub use receiver::{Reading, Receiver, Tuning};

/// Rate of the band in which signals are looked for.
pub const RATE: u32 = AUDIO_RATE;

/// Reads one signal.
trait Decode: Send {
    /// Appends what was read.
    fn process(&mut self, input: &[Complex32], text: &mut String);
    /// 0 to 1. From a half on the text makes sense.
    fn quality(&self) -> f32;
    /// Where the middle of the signal lies, in Hz.
    fn found(&self) -> f64;
    /// How much of the signal arrives, to compare a place with those beside it.
    fn power(&self) -> f32 {
        1.0
    }
    /// How clean the sender is, in dB. Only signals with two directions of the phase tell it, and only while they idle.
    fn imd(&self) -> Option<f32> {
        None
    }
    /// What shows somebody how well the signal is tuned.
    fn tuning(&self) -> Tuning {
        Tuning::None
    }
    /// Stays at the place it was made for, or follows a signal that drifts.
    fn follow(&mut self, _on: bool) {}
    /// The last picture that came between the text.
    fn picture(&self) -> Option<Arc<Picture>> {
        None
    }
}

/// How a mode works. All rates are symbols per second.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Rtty {
        baud: f64,
        shift: f64,
    },
    Psk {
        baud: f64,
        has_four: bool,
    },
    Mfsk {
        baud: f64,
        tones: usize,
    },
    /// DominoEX, and THOR if it has a code.
    Ifk {
        baud: f64,
        is_double: bool,
        has_code: bool,
    },
    Olivia {
        tones: usize,
        width: f64,
    },
    Contestia {
        tones: usize,
        width: f64,
    },
    Throb(throb::Rules),
    Fsq {
        baud: f64,
    },
    Rttym {
        tones: usize,
        width: f64,
    },
    Mt63 {
        width: f64,
        is_long: bool,
    },
    Hell {
        /// Columns per second.
        speed: f64,
        way: hell::Way,
    },
}

const fn rtty(baud: f64, shift: f64) -> Kind {
    Kind::Rtty { baud, shift }
}

const fn psk(baud: f64, has_four: bool) -> Kind {
    Kind::Psk { baud, has_four }
}

const fn mfsk(baud: f64, tones: usize) -> Kind {
    Kind::Mfsk { baud, tones }
}

const fn ifk(baud: f64, is_double: bool, has_code: bool) -> Kind {
    Kind::Ifk {
        baud,
        is_double,
        has_code,
    }
}

const fn olivia(tones: usize, width: f64) -> Kind {
    Kind::Olivia { tones, width }
}

const fn contestia(tones: usize, width: f64) -> Kind {
    Kind::Contestia { tones, width }
}

const fn rttym(tones: usize, width: f64) -> Kind {
    Kind::Rttym { tones, width }
}

const fn throb(speed: f64, is_x: bool) -> Kind {
    Kind::Throb(throb::Rules::new(speed, is_x))
}

const fn fsq(baud: f64) -> Kind {
    Kind::Fsq { baud }
}

const fn mt63(width: f64, is_long: bool) -> Kind {
    Kind::Mt63 { width, is_long }
}

const fn hell(speed: f64, way: hell::Way) -> Kind {
    Kind::Hell { speed, way }
}

/// Rates that come from the clock of old sound cards.
const SLOW_11: f64 = 11_025.0 / 1_024.0;
const SLOW_22: f64 = 2.0 * SLOW_11;
const SLOW_5: f64 = SLOW_11 / 2.0;

/// Name and family of every mode. The usual one of a family comes first.
const MODES: [(&str, &str, Kind); 109] = [
    ("RTTY 45", "RTTY", rtty(45.45, 170.0)),
    ("RTTY 50", "RTTY", rtty(50.0, 170.0)),
    ("RTTY 75", "RTTY", rtty(75.0, 170.0)),
    ("RTTY 100", "RTTY", rtty(100.0, 170.0)),
    ("RTTY 45/85", "RTTY", rtty(45.45, 85.0)),
    ("RTTY 45/850", "RTTY", rtty(45.45, 850.0)),
    ("RTTY 50/450", "RTTY", rtty(50.0, 450.0)),
    ("RTTY 50/850", "RTTY", rtty(50.0, 850.0)),
    ("RTTY 75/850", "RTTY", rtty(75.0, 850.0)),
    ("RTTY 45 reversed", "RTTY", rtty(45.45, 170.0)),
    ("RTTY 50 reversed", "RTTY", rtty(50.0, 170.0)),
    ("RTTY 75 reversed", "RTTY", rtty(75.0, 170.0)),
    ("PSK31", "PSK", psk(31.25, false)),
    ("PSK63", "PSK", psk(62.5, false)),
    ("PSK125", "PSK", psk(125.0, false)),
    ("PSK250", "PSK", psk(250.0, false)),
    ("PSK500", "PSK", psk(500.0, false)),
    ("QPSK31", "PSK", psk(31.25, true)),
    ("QPSK63", "PSK", psk(62.5, true)),
    ("QPSK125", "PSK", psk(125.0, true)),
    ("QPSK250", "PSK", psk(250.0, true)),
    ("QPSK500", "PSK", psk(500.0, true)),
    ("QPSK31 LSB", "PSK", psk(31.25, true)),
    ("QPSK63 LSB", "PSK", psk(62.5, true)),
    ("QPSK125 LSB", "PSK", psk(125.0, true)),
    ("Olivia 32/1000", "Olivia", olivia(32, 1_000.0)),
    ("Olivia 16/500", "Olivia", olivia(16, 500.0)),
    ("Olivia 8/250", "Olivia", olivia(8, 250.0)),
    ("Olivia 8/500", "Olivia", olivia(8, 500.0)),
    ("Olivia 4/125", "Olivia", olivia(4, 125.0)),
    ("Olivia 4/250", "Olivia", olivia(4, 250.0)),
    ("Olivia 4/500", "Olivia", olivia(4, 500.0)),
    ("Olivia 8/1000", "Olivia", olivia(8, 1_000.0)),
    ("Olivia 16/1000", "Olivia", olivia(16, 1_000.0)),
    ("Olivia 8/2000", "Olivia", olivia(8, 2_000.0)),
    ("Olivia 16/2000", "Olivia", olivia(16, 2_000.0)),
    ("Olivia 32/2000", "Olivia", olivia(32, 2_000.0)),
    ("Olivia 64/2000", "Olivia", olivia(64, 2_000.0)),
    ("Contestia 8/500", "Contestia", contestia(8, 500.0)),
    ("Contestia 4/125", "Contestia", contestia(4, 125.0)),
    ("Contestia 4/250", "Contestia", contestia(4, 250.0)),
    ("Contestia 4/500", "Contestia", contestia(4, 500.0)),
    ("Contestia 8/250", "Contestia", contestia(8, 250.0)),
    ("Contestia 8/1000", "Contestia", contestia(8, 1_000.0)),
    ("Contestia 16/500", "Contestia", contestia(16, 500.0)),
    ("Contestia 16/1000", "Contestia", contestia(16, 1_000.0)),
    ("Contestia 32/1000", "Contestia", contestia(32, 1_000.0)),
    ("Contestia 64/1000", "Contestia", contestia(64, 1_000.0)),
    ("Contestia 8/2000", "Contestia", contestia(8, 2_000.0)),
    ("Contestia 16/2000", "Contestia", contestia(16, 2_000.0)),
    ("Contestia 32/2000", "Contestia", contestia(32, 2_000.0)),
    ("Contestia 64/2000", "Contestia", contestia(64, 2_000.0)),
    ("RTTYM 32/1000", "RTTYM", rttym(32, 1_000.0)),
    ("RTTYM 4/125", "RTTYM", rttym(4, 125.0)),
    ("RTTYM 4/250", "RTTYM", rttym(4, 250.0)),
    ("RTTYM 4/500", "RTTYM", rttym(4, 500.0)),
    ("RTTYM 8/250", "RTTYM", rttym(8, 250.0)),
    ("RTTYM 8/500", "RTTYM", rttym(8, 500.0)),
    ("RTTYM 8/1000", "RTTYM", rttym(8, 1_000.0)),
    ("RTTYM 8/2000", "RTTYM", rttym(8, 2_000.0)),
    ("RTTYM 16/500", "RTTYM", rttym(16, 500.0)),
    ("RTTYM 16/1000", "RTTYM", rttym(16, 1_000.0)),
    ("RTTYM 16/2000", "RTTYM", rttym(16, 2_000.0)),
    ("RTTYM 32/2000", "RTTYM", rttym(32, 2_000.0)),
    ("RTTYM 64/2000", "RTTYM", rttym(64, 2_000.0)),
    ("MFSK16", "MFSK", mfsk(15.625, 16)),
    ("MFSK4", "MFSK", mfsk(3.906_25, 32)),
    ("MFSK8", "MFSK", mfsk(7.812_5, 32)),
    ("MFSK11", "MFSK", mfsk(SLOW_11, 16)),
    ("MFSK22", "MFSK", mfsk(SLOW_22, 16)),
    ("MFSK31", "MFSK", mfsk(31.25, 8)),
    ("MFSK32", "MFSK", mfsk(31.25, 16)),
    ("MFSK64", "MFSK", mfsk(62.5, 16)),
    ("MFSK128", "MFSK", mfsk(125.0, 16)),
    ("DominoEX 11", "DominoEX", ifk(SLOW_11, false, false)),
    ("DominoEX 4", "DominoEX", ifk(3.906_25, true, false)),
    ("DominoEX 5", "DominoEX", ifk(SLOW_5, true, false)),
    ("DominoEX 8", "DominoEX", ifk(7.812_5, true, false)),
    ("DominoEX 16", "DominoEX", ifk(15.625, false, false)),
    ("DominoEX 22", "DominoEX", ifk(SLOW_22, false, false)),
    ("THOR 11", "THOR", ifk(SLOW_11, false, true)),
    ("THOR 4", "THOR", ifk(3.906_25, true, true)),
    ("THOR 5", "THOR", ifk(SLOW_5, true, true)),
    ("THOR 8", "THOR", ifk(7.812_5, true, true)),
    ("THOR 16", "THOR", ifk(15.625, false, true)),
    ("THOR 22", "THOR", ifk(SLOW_22, false, true)),
    ("FSQ-4.5", "FSQ", fsq(3.906_25)),
    ("FSQ-2", "FSQ", fsq(1.953_125)),
    ("FSQ-3", "FSQ", fsq(2.929_687_5)),
    ("FSQ-6", "FSQ", fsq(5.859_375)),
    ("Throb 2", "Throb", throb(2.0, false)),
    ("Throb 1", "Throb", throb(1.0, false)),
    ("Throb 4", "Throb", throb(4.0, false)),
    ("ThrobX 1", "Throb", throb(1.0, true)),
    ("ThrobX 2", "Throb", throb(2.0, true)),
    ("ThrobX 4", "Throb", throb(4.0, true)),
    ("MT63-1000 long", "MT63", mt63(1_000.0, true)),
    ("MT63-1000 short", "MT63", mt63(1_000.0, false)),
    ("MT63-500 long", "MT63", mt63(500.0, true)),
    ("MT63-500 short", "MT63", mt63(500.0, false)),
    ("MT63-2000 long", "MT63", mt63(2_000.0, true)),
    ("MT63-2000 short", "MT63", mt63(2_000.0, false)),
    ("Feld Hell", "Hell", hell(17.5, hell::Way::Carrier)),
    ("Slow Hell", "Hell", hell(2.187_5, hell::Way::Carrier)),
    ("Hell X5", "Hell", hell(87.5, hell::Way::Carrier)),
    ("Hell X9", "Hell", hell(157.5, hell::Way::Carrier)),
    ("FSK Hell 245", "Hell", hell(17.5, hell::Way::Shift(122.5))),
    ("FSK Hell 105", "Hell", hell(17.5, hell::Way::Shift(55.0))),
    ("Hell 80", "Hell", hell(35.0, hell::Way::Machine)),
];

/// A way to send text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mode(u8);

impl Default for Mode {
    /// PSK31, the most common one.
    fn default() -> Self {
        Self::from_label("PSK31").unwrap_or(Self(0))
    }
}

impl Mode {
    pub fn all() -> impl Iterator<Item = Mode> {
        (0..MODES.len() as u8).map(Mode)
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Self::all().find(|m| m.label().eq_ignore_ascii_case(label.trim()))
    }

    pub fn label(self) -> &'static str {
        MODES[usize::from(self.0)].0
    }

    /// The modes that belong together.
    pub fn family(self) -> &'static str {
        MODES[usize::from(self.0)].1
    }

    fn kind(self) -> Kind {
        MODES[usize::from(self.0)].2
    }

    /// Whether the signal is upside down compared with the usual way. Without a switch for that, people look for a mode of
    /// its own.
    fn is_mirrored(self) -> bool {
        let label = self.label();
        label.ends_with(" LSB") || label.ends_with(" reversed")
    }

    /// Whether what is received is a picture of the text.
    pub fn is_picture(self) -> bool {
        matches!(self.kind(), Kind::Hell { .. })
    }

    /// How much of the band a signal takes, in Hz.
    pub fn width(self) -> f64 {
        match self.kind() {
            Kind::Rtty { baud, shift } => shift + 2.0 * baud,
            Kind::Psk { baud, .. } => 2.0 * baud,
            Kind::Mfsk { baud, tones } => (tones + 1) as f64 * baud,
            Kind::Ifk {
                baud, is_double, ..
            } => (ifk::TONES + 1) as f64 * baud * if is_double { 2.0 } else { 1.0 },
            Kind::Throb(rules) => rules.tones() as f64 * rules.apart,
            Kind::Fsq { baud } => (fsq::TONES - 1) as f64 * fsq::APART + 2.0 * baud,
            Kind::Olivia { width, .. }
            | Kind::Contestia { width, .. }
            | Kind::Rttym { width, .. }
            | Kind::Mt63 { width, .. } => width,
            Kind::Hell { speed, way } => match way.shift() {
                None => 14.0 * speed,
                Some(shift) => shift.abs() + way.rows() as f64 * speed,
            },
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
