// SPDX-License-Identifier: MPL-2.0

//! The memory of a radio, and the files it is kept in.
//!
//! A file has the eight bytes with which the radio says what it is, and then both parts of its memory. Other programs
//! for these radios keep them the same way. CHIRP writes the name of the radio behind them.

use std::ops::Range;

use base64::Engine;

use crate::channel::Channel;
use crate::settings::Setting;
use crate::uv5r::ROW;

/// Channels of a radio, counted from 0.
pub const COUNT: usize = 128;

/// Channels, settings and names.
pub const MAIN: Range<usize> = 0..0x1800;
/// The greeting, the version, and what belongs to this one radio: limits of the bands and adjustment of the squelch.
pub const EXTRA: Range<usize> = 0x1ec0..0x2000;
const CHANNELS: Range<usize> = 0..0x800;
const NAMES: Range<usize> = 0x1000..0x1800;
/// Newer radios keep something here that must not change.
const OWN: [usize; 2] = [0x0cf0, 0x0df0];
const VERSION: usize = 0x1ef0;

const HEAD: usize = 8;
const CHIRP: &[u8] = b"chirp\xeeimg\x00";

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    ident: [u8; 8],
    memory: Vec<u8>,
}

impl Image {
    pub(crate) fn empty(ident: [u8; 8]) -> Self {
        Self {
            ident,
            memory: vec![0xff; EXTRA.end],
        }
    }

    pub(crate) fn put(&mut self, address: usize, bytes: &[u8]) {
        self.memory[address..address + bytes.len()].copy_from_slice(bytes);
    }

    pub(crate) fn row(&self, address: usize) -> &[u8] {
        &self.memory[address..address + ROW]
    }

    pub fn channel(&self, number: usize) -> Option<Channel> {
        if number >= COUNT {
            return None;
        }
        let name = self.row(NAMES.start + number * ROW);
        Channel::read(self.row(number * ROW), name)
    }

    /// Whether there is something that is no channel. It is left alone.
    pub fn is_odd(&self, number: usize) -> bool {
        let row = self.row(number * ROW);
        self.channel(number).is_none() && row[..4].iter().any(|b| *b != 0xff)
    }

    /// The channels with their numbers.
    pub fn channels(&self) -> impl Iterator<Item = (usize, Channel)> + '_ {
        (0..COUNT).filter_map(|n| Some((n, self.channel(n)?)))
    }

    /// Puts a channel in its place, or empties it.
    pub fn set_channel(&mut self, number: usize, channel: Option<&Channel>) -> Result<(), String> {
        if number >= COUNT {
            return Err(format!("There are only the channels 0 to {}", COUNT - 1));
        }
        if self.channel(number).as_ref() == channel {
            return Ok(());
        }
        let (channels, names) = self.memory.split_at_mut(NAMES.start);
        let row = &mut channels[number * ROW..][..ROW];
        let name = &mut names[number * ROW..][..ROW];
        match channel {
            Some(channel) => {
                channel.check()?;
                channel.write(row, name);
            }
            None => {
                row.fill(0xff);
                name.fill(0xff);
            }
        }
        Ok(())
    }

    /// The first of so many empty places in a row, from this number on.
    pub fn free(&self, from: usize, count: usize) -> Option<usize> {
        let empty = |n: usize| self.row(n * ROW)[..4].iter().all(|b| *b == 0xff);
        (from..(COUNT + 1).saturating_sub(count)).find(|n| (*n..n + count).all(empty))
    }

    pub fn setting(&self, setting: &Setting) -> Option<&'static str> {
        setting.value(self.memory[setting.address])
    }

    pub fn set_setting(&mut self, setting: &Setting, value: &str) -> Result<(), String> {
        self.memory[setting.address] = setting.byte(value)?;
        Ok(())
    }

    /// The version of the program in the radio, as far as it tells.
    pub fn version(&self) -> String {
        let letters = &self.memory[VERSION..VERSION + 14];
        let fits = |b: &&u8| (32..127).contains(*b);
        let letters: String = letters
            .iter()
            .filter(fits)
            .map(|b| char::from(*b))
            .collect();
        letters.trim().into()
    }

    /// Whether the memory of one makes sense in the other.
    pub fn same_kind(&self, other: &Self) -> bool {
        self.ident == other.ident && self.version() == other.version()
    }

    /// The numbers of the channels that are different.
    pub fn changes(&self, other: &Self) -> Vec<usize> {
        let differs = |n: &usize| {
            [CHANNELS.start, NAMES.start]
                .iter()
                .any(|start| self.row(start + n * ROW) != other.row(start + n * ROW))
        };
        (0..COUNT).filter(differs).collect()
    }

    /// Where the memory has to be written to become the other one.
    pub(crate) fn rows_to(&self, other: &Self) -> Vec<usize> {
        MAIN.step_by(ROW)
            .filter(|a| !OWN.contains(a) && self.row(*a) != other.row(*a))
            .collect()
    }

    /// This one with what somebody changed from `before` to `after`. The rest, such as the channel that is chosen on the
    /// radio, stays. `None` if the channels are neither those of `before` nor, after an attempt that was cut off, those of
    /// `after`.
    pub(crate) fn with_changes(&self, before: &Self, after: &Self) -> Option<Self> {
        let mut rows = CHANNELS.chain(NAMES).step_by(ROW);
        let known = |a: usize| [before, after].iter().any(|i| i.row(a) == self.row(a));
        if self.ident != before.ident || !rows.all(known) {
            return None;
        }
        let mut result = self.clone();
        for address in MAIN {
            if before.memory[address] != after.memory[address] {
                result.memory[address] = after.memory[address];
            }
        }
        Some(result)
    }

    /// The other one's channels and settings with what belongs to this radio alone.
    pub(crate) fn restored(&self, kept: &Self) -> Self {
        let mut result = kept.clone();
        result.put(EXTRA.start, &self.memory[EXTRA]);
        for address in OWN {
            result.put(address, self.row(address));
        }
        result
    }

    pub fn to_file(&self) -> Vec<u8> {
        [&self.ident, &self.memory[MAIN], &self.memory[EXTRA]].concat()
    }

    /// The same as a file in one line of text.
    pub fn to_text(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(self.to_file())
    }

    pub fn from_text(text: &str) -> Result<Self, String> {
        let file = base64::engine::general_purpose::STANDARD.decode(text.trim());
        Self::from_file(&file.map_err(|e| e.to_string())?)
    }

    pub fn from_file(file: &[u8]) -> Result<Self, String> {
        let wrong = "This is no backup of a UV-5R";
        let whole = HEAD + MAIN.len() + EXTRA.len();
        let ident: [u8; HEAD] = file
            .get(..HEAD)
            .and_then(|i| i.try_into().ok())
            .ok_or(wrong)?;
        // Every radio of this family begins and ends that way.
        if file.len() < whole || ident[0] != 0xaa || ident[7] != 0xdd {
            return Err(wrong.into());
        }
        if let Some(model) = model(file)
            && !model.to_uppercase().contains("UV-5R")
        {
            return Err(format!("This is the memory of a {model}, not of a UV-5R"));
        }
        let mut image = Self::empty(ident);
        image.put(MAIN.start, &file[HEAD..HEAD + MAIN.len()]);
        image.put(EXTRA.start, &file[HEAD + MAIN.len()..whole]);
        Ok(image)
    }
}

/// What CHIRP says about the radio at the end of its files.
fn model(file: &[u8]) -> Option<String> {
    let place = file.windows(CHIRP.len()).rposition(|w| w == CHIRP)?;
    // One byte with a version is between them.
    let text = file.get(place + CHIRP.len() + 1..)?.trim_ascii();
    let text = base64::engine::general_purpose::STANDARD
        .decode(text)
        .ok()?;
    let about: serde_json::Value = serde_json::from_slice(&text).ok()?;
    about["model"].as_str().map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up;

    #[test]
    fn files() {
        let image = made_up::image();
        let mut file = image.to_file();
        assert_eq!(file.len(), 0x1948);
        assert_eq!(Image::from_file(&file).as_ref(), Ok(&image));
        assert_eq!(image.version(), "BFB297");
        assert_eq!(Image::from_text(&image.to_text()).as_ref(), Ok(&image));
        assert!(Image::from_text("nonsense").is_err());

        let chirp = |model: &str| {
            let about = format!(r#"{{"model": "{model}", "vendor": "Baofeng"}}"#);
            let about = base64::engine::general_purpose::STANDARD.encode(about);
            [&file[..], b"\0\0", CHIRP, b"\x01", about.as_bytes()].concat()
        };
        assert_eq!(Image::from_file(&chirp("UV-5R")).as_ref(), Ok(&image));
        assert!(
            Image::from_file(&chirp("UV-82"))
                .unwrap_err()
                .contains("UV-82")
        );
        assert!(Image::from_file(&file[..100]).is_err());
        file[0] = 0;
        assert!(Image::from_file(&file).is_err());
    }

    #[test]
    fn channels_come_and_go() {
        let mut image = made_up::image();
        let before = image.clone();
        let count = image.channels().count();
        let channel = image.channel(1).unwrap();
        assert_eq!(image.free(0, 5), Some(count));
        assert_eq!(image.free(126, 2), Some(126));
        assert_eq!(image.free(126, 3), None);
        assert_eq!(image.free(500, 1), None);
        image.set_channel(100, Some(&channel)).unwrap();
        assert_eq!(image.channel(100), Some(channel));
        assert_eq!(image.changes(&before), [100]);
        image.set_channel(100, None).unwrap();
        assert_eq!(image, before);
        assert!(image.set_channel(COUNT, None).is_err());
        assert_eq!(image.channel(COUNT), None);
    }

    #[test]
    fn a_backup_leaves_what_belongs_to_the_radio() {
        let radio = made_up::image();
        let mut kept = radio.clone();
        kept.put(OWN[0], &[7; ROW]);
        kept.put(EXTRA.start, &[7; ROW]);
        kept.set_channel(0, None).unwrap();
        let restored = radio.restored(&kept);
        assert_eq!(radio.rows_to(&restored), [0, NAMES.start]);
    }

    #[test]
    fn changes_only_go_to_the_radio_they_were_made_for() {
        let before = made_up::image();
        let mut after = before.clone();
        after.set_channel(0, None).unwrap();
        // Somebody turned the radio to another channel.
        let mut radio = before.clone();
        radio.put(0x0e76, &[9]);
        let result = radio.with_changes(&before, &after).unwrap();
        assert_eq!(result.channel(0), None);
        assert_eq!(result.memory[0x0e76], 9);
        // Cut off in the middle.
        radio.put(0, &[0xff; ROW]);
        assert_eq!(radio.with_changes(&before, &after), Some(result));
        // The second radio on the desk.
        radio.set_channel(50, before.channel(1).as_ref()).unwrap();
        assert_eq!(radio.with_changes(&before, &after), None);
    }
}
