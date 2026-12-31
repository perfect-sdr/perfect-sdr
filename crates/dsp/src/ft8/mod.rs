// SPDX-License-Identifier: MPL-2.0

//! FT8 and FT4: short messages in slots of 15 and 7.5 seconds, readable far below the noise.
//!
//! A message has 77 bits. A checksum and an error-correcting code make 174 of them, which are sent as steps between 8 or 4
//! tones, with fixed patterns in between by which a receiver finds the start and the frequency.
//!
//! The protocol is described by K. Franke, B. Somerville and J. Taylor in "The FT4 and FT8 Communication Protocols", QEX,
//! July 2020. The programs of its authors are under the GPL, and nothing here comes from them. The library
//! [ft8_lib](https://github.com/kgoba/ft8_lib) of Kārlis Goba, under the MIT license, helped to understand the details.

mod code;
mod contact;
mod decoder;
mod message;
mod signal;
mod tables;

pub use contact::{Contact, Contest, Step};
pub use decoder::{Decode, Decoder};
pub use message::{Call, Callbook, LONGEST_TEXT, Message, Say, To, is_common};
pub use signal::{sound, tones};

/// Sample rate of the sound for the [`Decoder`].
pub const RATE: u32 = 12_000;

/// The nominal start of a signal in its slot, in seconds.
pub const START: f64 = 0.5;

/// Lowest and highest tone in Hz that is looked for.
pub const TONES: (f64, f64) = (100.0, 4_000.0);

const FT8_SYNC: [u8; 7] = [3, 1, 4, 0, 6, 5, 2];
const FT4_SYNC: [[u8; 4]; 4] = [[0, 1, 3, 2], [1, 0, 2, 3], [2, 3, 1, 0], [3, 2, 0, 1]];
/// The tone for each value of the bits. Neighboring tones differ by one bit.
const FT8_GRAY: [u8; 8] = [0, 1, 3, 2, 5, 6, 4, 7];
const FT4_GRAY: [u8; 4] = [0, 1, 3, 2];
/// FT4 changes the bits of a message by these, so that common messages have no long rows of zeros.
const FT4_CHANGE: u128 = 0x4a5e_89b4_b08a_7955_be28 >> 3;
/// Symbols with bits between two patterns.
const RUN: usize = 29;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Protocol {
    #[default]
    Ft8,
    Ft4,
}

impl Protocol {
    pub const ALL: [Self; 2] = [Self::Ft8, Self::Ft4];

    pub fn name(self) -> &'static str {
        match self {
            Self::Ft8 => "FT8",
            Self::Ft4 => "FT4",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(name))
    }

    /// Seconds from one message to the next. Slots begin with the minute.
    pub fn slot(self) -> f64 {
        match self {
            Self::Ft8 => 15.0,
            Self::Ft4 => 7.5,
        }
    }

    /// Seconds that a message takes.
    pub fn length(self) -> f64 {
        (self.symbols() * self.symbol()) as f64 / f64::from(RATE)
    }

    /// Distance between two tones in Hz, and symbols per second.
    pub fn spacing(self) -> f64 {
        f64::from(RATE) / self.symbol() as f64
    }

    /// The part of the band in Hz that a signal takes.
    pub fn width(self) -> f64 {
        self.spacing() * self.tones() as f64
    }

    /// Samples of a symbol at [`RATE`].
    fn symbol(self) -> usize {
        match self {
            Self::Ft8 => 1_920,
            Self::Ft4 => 576,
        }
    }

    fn tones(self) -> usize {
        1 << self.bits()
    }

    /// Bits of a symbol.
    fn bits(self) -> usize {
        match self {
            Self::Ft8 => 3,
            Self::Ft4 => 2,
        }
    }

    /// Symbols of a message, without those of FT4 in which only the power rises and falls.
    fn symbols(self) -> usize {
        match self {
            Self::Ft8 => 79,
            Self::Ft4 => 103,
        }
    }

    fn gray(self) -> &'static [u8] {
        match self {
            Self::Ft8 => &FT8_GRAY,
            Self::Ft4 => &FT4_GRAY,
        }
    }

    /// The patterns with the place of their first symbol.
    fn patterns(self) -> impl Iterator<Item = (usize, &'static [u8])> {
        let count = match self {
            Self::Ft8 => 3,
            Self::Ft4 => 4,
        };
        (0..count).map(move |i| match self {
            Self::Ft8 => (i * (RUN + 7), &FT8_SYNC[..]),
            Self::Ft4 => (i * (RUN + 4), &FT4_SYNC[i][..]),
        })
    }

    /// The first symbols of the runs of [`RUN`] symbols with bits.
    fn runs(self) -> impl Iterator<Item = usize> {
        let count = self.patterns().count() - 1;
        self.patterns()
            .take(count)
            .map(|(start, pattern)| start + pattern.len())
    }

    fn change(self) -> u128 {
        match self {
            Self::Ft8 => 0,
            Self::Ft4 => FT4_CHANGE,
        }
    }
}

/// Usual frequencies in Hz for the receiver in USB, in the bands of radio amateurs.
#[rustfmt::skip]
pub const FREQUENCIES: [(Protocol, &[f64]); 2] = [
    (Protocol::Ft8, &[
        1.840e6, 3.573e6, 5.357e6, 7.074e6, 10.136e6, 14.074e6, 18.100e6, 21.074e6, 24.915e6, 28.074e6, 40.680e6, 50.313e6,
        70.154e6, 144.174e6, 222.065e6, 432.174e6, 1_296.174e6, 10_489.540e6,
    ]),
    (Protocol::Ft4, &[
        3.575e6, 7.0475e6, 10.140e6, 14.080e6, 18.104e6, 21.140e6, 24.919e6, 28.180e6, 50.318e6, 144.170e6, 432.170e6,
    ]),
];

#[cfg(test)]
mod tests;
