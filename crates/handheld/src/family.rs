// SPDX-License-Identifier: MPL-2.0

//! The families of radios. Those of one family have the same memory and talk the same way over the cable.

use std::ops::Range;

use crate::channel::Channel;
use crate::settings::Setting;
use crate::{bf888s, bft1, uv5r, uv17pro, uvb5, uvk5};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Family {
    /// Baofeng UV-5R and its many names.
    #[default]
    Uv5r,
    /// Quansheng UV-K5 and UV-K6.
    UvK5,
    /// Baofeng BF-888S.
    Bf888s,
    /// Baofeng BF-T1.
    BfT1,
    /// Baofeng UV-B5 and UV-B6.
    UvB5,
    /// Baofeng UV-82.
    Uv82,
    /// Baofeng UV-82HP.
    Uv82hp,
    /// Baofeng BF-F8HP.
    BfF8hp,
    /// Baofeng UV-9R and others that stand water.
    Uv9r,
    /// Baofeng UV-17 Pro.
    Uv17Pro,
    /// Baofeng UV-5RM, UV-5RH and others with the airplanes.
    Uv5rm,
    /// Baofeng UV-17 Pro GPS, UV-32 and others with satellite positions.
    Uv17ProGps,
    /// Baofeng UV-5RM Plus.
    Uv5rmPlus,
    /// Baofeng BF-F8HP Pro.
    BfF8hpPro,
    /// Baofeng BF-K6.
    BfK6,
    /// Baofeng UV-5R Mini.
    Uv5rMini,
}

/// What a family has.
pub(crate) struct Facts {
    pub maker: &'static str,
    pub model: &'static str,
    /// The numbers of the channels, as the radio shows them.
    pub numbers: Range<usize>,
    /// Letters in the name of a channel, 0 if they have none.
    pub letters: usize,
    /// What it receives, in Hz.
    pub bands: &'static [(u32, u32)],
    /// Whether it only knows multiples of 2.5 and 6.25 kHz.
    pub is_coarse: bool,
    /// Whether each channel has its own power.
    pub has_power: bool,
    /// Whether a channel can be kept from sending.
    pub can_only_listen: bool,
    /// Whether it counts the tones in a list, so that others are not possible.
    pub counts_tones: bool,
    pub size: usize,
    pub read: &'static [Range<usize>],
    /// Belongs to this one radio, such as its adjustment. Read, but never written.
    pub own: &'static [Range<usize>],
    pub settings: &'static [Setting],
    pub baud: u32,
    /// Bytes that are read at once.
    pub piece: usize,
    /// Bytes that are written at once.
    pub block: usize,
}

/// Where the channels are in the memory. The numbers are those that the radio shows.
pub(crate) trait Layout: Sync {
    /// All bytes of a channel.
    fn places(&self, number: usize) -> Vec<Range<usize>>;
    /// `None` if the place is empty or holds something that is no channel.
    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel>;
    /// Writes a channel, or empties its place.
    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>);
    fn is_free(&self, memory: &[u8], number: usize) -> bool;
}

impl Family {
    pub const ALL: [Self; 16] = [
        Self::Uv5r,
        Self::UvK5,
        Self::Bf888s,
        Self::BfT1,
        Self::UvB5,
        Self::Uv82,
        Self::Uv82hp,
        Self::BfF8hp,
        Self::Uv9r,
        Self::Uv17Pro,
        Self::Uv5rm,
        Self::Uv17ProGps,
        Self::Uv5rmPlus,
        Self::BfF8hpPro,
        Self::BfK6,
        Self::Uv5rMini,
    ];

    pub(crate) fn facts(self) -> &'static Facts {
        match self {
            Self::Uv5r => &uv5r::UV5R,
            Self::Uv82 => &uv5r::UV82,
            Self::Uv82hp => &uv5r::UV82HP,
            Self::BfF8hp => &uv5r::BFF8HP,
            Self::Uv9r => &uv5r::UV9R,
            Self::UvK5 => &uvk5::FACTS,
            Self::Bf888s => &bf888s::FACTS,
            Self::BfT1 => &bft1::FACTS,
            Self::UvB5 => &uvb5::FACTS,
            Self::Uv17Pro => &uv17pro::UV17PRO,
            Self::Uv5rm => &uv17pro::UV5RM,
            Self::Uv17ProGps => &uv17pro::UV17PRO_GPS,
            Self::Uv5rmPlus => &uv17pro::UV5RM_PLUS,
            Self::BfF8hpPro => &uv17pro::BFF8HP_PRO,
            Self::BfK6 => &uv17pro::BFK6,
            Self::Uv5rMini => &uv17pro::UV5R_MINI,
        }
    }

    pub(crate) fn layout(self) -> &'static dyn Layout {
        match self {
            Self::Uv5r | Self::Uv82 => &uv5r::Memory { is_turned: false },
            Self::Uv82hp | Self::BfF8hp | Self::Uv9r => &uv5r::Memory { is_turned: true },
            Self::UvK5 => &uvk5::Memory,
            Self::Bf888s => &bf888s::Memory,
            Self::BfT1 => &bft1::Memory,
            Self::UvB5 => &uvb5::Memory,
            _ => &uv17pro::Memory,
        }
    }

    /// Such as "UV-5R".
    pub fn model(self) -> &'static str {
        self.facts().model
    }

    /// The numbers of the channels, as the radio shows them.
    pub fn numbers(self) -> Range<usize> {
        self.facts().numbers.clone()
    }

    /// Letters in the name of a channel, 0 if they have none.
    pub fn letters(self) -> usize {
        self.facts().letters
    }

    /// Whether each channel has its own power.
    pub fn has_power(self) -> bool {
        self.facts().has_power
    }

    /// Whether there is a power between high and low.
    pub(crate) fn has_middle(self) -> bool {
        matches!(
            self,
            Self::UvK5
                | Self::Uv82hp
                | Self::BfF8hp
                | Self::Uv9r
                | Self::Uv5rm
                | Self::Uv5rmPlus
                | Self::BfF8hpPro
        )
    }

    /// Whether its memory is that of a UV-5R, but perhaps with another meaning of the power.
    pub(crate) fn is_like_uv5r(self) -> bool {
        uv5r::hello(self).is_some()
    }

    /// Whether there are gaps in its memory, which are left out of its files.
    pub(crate) fn has_gaps(self) -> bool {
        uv17pro::start(self).is_some()
    }

    /// Whether a channel can be kept from sending.
    pub fn can_only_listen(self) -> bool {
        self.facts().can_only_listen
    }

    /// What stands in the empty field for the frequency to send on.
    pub fn empty_send(self) -> &'static str {
        match self.can_only_listen() {
            true => "Receives only",
            false => "433.500",
        }
    }

    pub fn settings(self) -> &'static [Setting] {
        self.facts().settings
    }

    /// Its bands, such as "136\u{2013}174, 400\u{2013}520 MHz".
    pub fn bands(self) -> String {
        let bands = self.facts().bands.iter();
        let bands =
            bands.map(|(a, b)| format!("{}\u{2013}{}", a / 1_000_000, b.div_ceil(1_000_000)));
        format!("{} MHz", bands.collect::<Vec<_>>().join(", "))
    }

    /// Whether the radio can be set to this frequency in Hz.
    pub fn possible(self, frequency: u32) -> Result<(), String> {
        let mhz = f64::from(frequency) / 1e6;
        let facts = self.facts();
        if !facts.bands.iter().any(|b| (b.0..=b.1).contains(&frequency)) {
            return Err(format!(
                "{mhz} MHz is outside of the radio, which has {}",
                self.bands()
            ));
        }
        if !facts.is_coarse && !frequency.is_multiple_of(10) {
            return Err(format!("{mhz} MHz is finer than the 10 Hz of the radio"));
        }
        if facts.is_coarse && !frequency.is_multiple_of(2500) && !frequency.is_multiple_of(6250) {
            return Err(format!(
                "{mhz} MHz does not fit the steps of the radio, 2.5 and 6.25 kHz"
            ));
        }
        Ok(())
    }

    /// The letters of a name that the radio can show.
    pub fn usual(self, name: &str) -> String {
        let fits = |c: &char| match self {
            Self::UvB5 => uvb5::LETTERS.contains(&(*c as u32 as u8)) && c.is_ascii(),
            _ => c.is_ascii_graphic() || *c == ' ',
        };
        let name = match self {
            Self::UvK5 => name.trim().to_string(),
            _ if self.has_gaps() => name.trim().to_string(),
            _ => name.trim().to_uppercase(),
        };
        let name: String = name.chars().filter(fits).take(self.letters()).collect();
        name.trim_end().into()
    }
}
