// SPDX-License-Identifier: MPL-2.0

//! What can be set in the menu of the radio, as far as it matters.

pub struct Setting {
    pub name: &'static str,
    pub(crate) address: usize,
    pub values: &'static [&'static str],
}

const fn setting(name: &'static str, address: usize, values: &'static [&'static str]) -> Setting {
    Setting {
        name,
        address,
        values,
    }
}

const SWITCH: &[&str] = &["Off", "On"];
const LEVELS: &[&str] = &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
const VOX: &[&str] = &["Off", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
const SHOWN: &[&str] = &["Number", "Name", "Frequency"];

/// In the order of the menu of the radio.
pub const SETTINGS: &[Setting] = &[
    setting("Radio squelch", 0x0e20, LEVELS),
    setting(
        "Battery saver",
        0x0e23,
        &["Off", "1:1", "1:2", "1:3", "1:4"],
    ),
    setting("Sends when you speak", 0x0e24, VOX),
    setting("Dual watch", 0x0e27, SWITCH),
    setting("Key beep", 0x0e28, SWITCH),
    setting("Voice of the radio", 0x0e2e, &["Off", "English", "Chinese"]),
    setting("Upper line shows", 0x0e35, SHOWN),
    setting("Lower line shows", 0x0e36, SHOWN),
    setting("Not on a busy channel", 0x0e37, SWITCH),
    setting("Keys lock by themselves", 0x0e38, SWITCH),
];

impl Setting {
    pub(crate) fn value(&self, byte: u8) -> Option<&'static str> {
        self.values.get(usize::from(byte)).copied()
    }

    pub(crate) fn byte(&self, value: &str) -> Result<u8, String> {
        let place = self
            .values
            .iter()
            .position(|v| v.eq_ignore_ascii_case(value.trim()));
        place
            .map(|p| p as u8)
            .ok_or_else(|| format!("{}: possible are {}", self.name, self.values.join(", ")))
    }
}
