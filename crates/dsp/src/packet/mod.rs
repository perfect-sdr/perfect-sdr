// SPDX-License-Identifier: MPL-2.0

//! Packet radio: reads and makes the frames of AX.25, and understands the reports of APRS that are sent with them. Made
//! from "AX.25 Link Access Protocol for Amateur Packet Radio" 2.2 of TAPR and the "APRS Protocol Reference" of the APRS
//! Working Group.

mod aprs;
mod frame;
mod modem;

pub use aprs::{Kind, Place, Report, Weather, symbol_name};
pub use frame::{Address, Packet};
pub use modem::{Reader, signal, sound};

use crate::AUDIO_RATE;

/// Samples per second of the band that goes in, and of the signals that come out.
pub const RATE: u32 = AUDIO_RATE;

/// How the bits are sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Way {
    /// Two tones in FM with 1200 bits per second: APRS on VHF.
    #[default]
    Afsk1200,
    /// FM without tones, 9600 bits per second: fast links and satellites.
    Fsk9600,
    /// Two frequencies 200 Hz apart, 300 bits per second: shortwave.
    Hf300,
}

impl Way {
    pub const ALL: [Way; 3] = [Way::Afsk1200, Way::Fsk9600, Way::Hf300];

    pub fn label(self) -> &'static str {
        match self {
            Way::Afsk1200 => "1200 baud",
            Way::Fsk9600 => "9600 baud",
            Way::Hf300 => "300 baud",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.label() == label)
    }

    /// How much of the band it takes, in Hz.
    pub fn width(self) -> f64 {
        match self {
            Way::Afsk1200 => 12_500.0,
            Way::Fsk9600 => 18_000.0,
            Way::Hf300 => 500.0,
        }
    }

    fn baud(self) -> f64 {
        match self {
            Way::Afsk1200 => 1_200.0,
            Way::Fsk9600 => 9_600.0,
            Way::Hf300 => 300.0,
        }
    }
}
