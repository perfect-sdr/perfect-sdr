// SPDX-License-Identifier: MPL-2.0

//! What can be set in the menu of a radio, as far as it matters.

pub struct Setting {
    pub name: &'static str,
    address: usize,
    /// The first of its bits, and how many there are.
    bits: (u8, u8),
    pub values: &'static [&'static str],
}

/// A whole byte.
pub(crate) const fn setting(
    name: &'static str,
    address: usize,
    values: &'static [&'static str],
) -> Setting {
    bits(name, address, (0, 8), values)
}

/// Shares its byte with others.
pub(crate) const fn bits(
    name: &'static str,
    address: usize,
    bits: (u8, u8),
    values: &'static [&'static str],
) -> Setting {
    Setting {
        name,
        address,
        bits,
        values,
    }
}

pub(crate) const SWITCH: &[&str] = &["Off", "On"];
/// Where a set bit means no.
pub(crate) const TURNED: &[&str] = &["On", "Off"];
pub(crate) const LEVELS: &[&str] = &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
/// Levels of which the first one means that it is off.
pub(crate) const GRADES: &[&str] = &["Off", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
pub(crate) const SAVER: &[&str] = &["Off", "1:1", "1:2", "1:3", "1:4"];
pub(crate) const VOICE: &[&str] = &["Off", "English", "Chinese"];
pub(crate) const VOICE_LATER: &[&str] = &["Off", "Chinese", "English"];
pub(crate) const SPOKEN: &[&str] = &["English", "Chinese"];

impl Setting {
    fn mask(&self) -> u8 {
        (0xff >> (8 - self.bits.1)) << self.bits.0
    }

    pub(crate) fn value(&self, memory: &[u8]) -> Option<&'static str> {
        let value = (memory[self.address] & self.mask()) >> self.bits.0;
        self.values.get(usize::from(value)).copied()
    }

    pub(crate) fn set(&self, memory: &mut [u8], value: &str) -> Result<(), String> {
        let place = self
            .values
            .iter()
            .position(|v| v.eq_ignore_ascii_case(value.trim()));
        let place = place
            .ok_or_else(|| format!("{}: possible are {}", self.name, self.values.join(", ")))?;
        let byte = &mut memory[self.address];
        *byte = *byte & !self.mask() | (place as u8) << self.bits.0;
        Ok(())
    }
}
