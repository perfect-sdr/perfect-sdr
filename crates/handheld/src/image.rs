// SPDX-License-Identifier: MPL-2.0

//! The memory of a radio, and the files it is kept in.
//!
//! The file of a UV-5R and its relatives has the eight bytes with which the radio says what it is, and then both parts of its memory. Other
//! programs for these radios keep them the same way. Of all others it is the memory as it is in the radio, without its gaps. Behind it stands
//! which radio it is, in the way in which CHIRP writes it down.

use std::ops::Range;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::channel::Channel;
use crate::family::Family;
use crate::settings::Setting;
use crate::uv5r::{self, EXTRA, MAIN};
use crate::uvk5;

/// Bytes that belong together in most radios.
pub(crate) const ROW: usize = 0x10;

const HEAD: usize = 8;
const CHIRP: &[u8] = b"chirp\xeeimg\x00";

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    pub(crate) family: Family,
    /// What the radio says it is.
    ident: Vec<u8>,
    memory: Vec<u8>,
}

impl Image {
    pub(crate) fn empty(family: Family, ident: Vec<u8>) -> Self {
        Self {
            family,
            ident,
            memory: vec![0xff; family.facts().size],
        }
    }

    pub(crate) fn put(&mut self, address: usize, bytes: &[u8]) {
        self.memory[address..address + bytes.len()].copy_from_slice(bytes);
    }

    pub(crate) fn bytes(&self, place: Range<usize>) -> &[u8] {
        &self.memory[place]
    }

    /// What is written at once.
    pub(crate) fn row(&self, address: usize) -> &[u8] {
        self.bytes(address..address + self.family.facts().block)
    }

    pub(crate) fn ident(&self) -> &[u8] {
        &self.ident
    }

    pub fn family(&self) -> Family {
        self.family
    }

    pub fn channel(&self, number: usize) -> Option<Channel> {
        let is_there = self.family.numbers().contains(&number);
        is_there.then(|| self.family.layout().channel(&self.memory, number))?
    }

    fn is_free(&self, number: usize) -> bool {
        self.family.layout().is_free(&self.memory, number)
    }

    /// The channels with their numbers.
    pub fn channels(&self) -> impl Iterator<Item = (usize, Channel)> + '_ {
        let numbers = self.family.numbers();
        numbers.filter_map(|n| Some((n, self.channel(n)?)))
    }

    /// Puts a channel in its place, or empties it.
    pub fn set_channel(&mut self, number: usize, channel: Option<&Channel>) -> Result<(), String> {
        let numbers = self.family.numbers();
        if !numbers.contains(&number) {
            return Err(format!(
                "There are only the channels {} to {}",
                numbers.start,
                numbers.end - 1
            ));
        }
        let old = self.channel(number);
        if old.as_ref() == channel {
            return Ok(());
        }
        if let Some(channel) = channel {
            channel.check(self.family)?;
            // One that was found so in the radio may stay so.
            let only_listens = channel.send.is_none() && old.is_none_or(|o| o.send.is_some());
            if only_listens && !self.family.can_only_listen() {
                return Err(format!(
                    "A {} sends in every channel. Type a frequency for that too",
                    self.family.model()
                ));
            }
        }
        let layout = self.family.layout();
        layout.write(&mut self.memory, number, channel);
        Ok(())
    }

    /// The first of so many empty places in a row, from this number on.
    pub fn free(&self, from: usize, count: usize) -> Option<usize> {
        let numbers = self.family.numbers();
        let last = (numbers.end + 1).saturating_sub(count);
        (from.max(numbers.start)..last).find(|n| (*n..n + count).all(|n| self.is_free(n)))
    }

    pub fn setting(&self, setting: &Setting) -> Option<&'static str> {
        setting.value(&self.memory)
    }

    pub fn set_setting(&mut self, setting: &Setting, value: &str) -> Result<(), String> {
        setting.set(&mut self.memory, value)
    }

    /// The version of the program in the radio, as far as it tells.
    pub fn version(&self) -> String {
        match self.family {
            family if family.is_like_uv5r() => uv5r::version(&self.memory),
            Family::UvK5 => String::from_utf8_lossy(&self.ident).into(),
            _ => String::new(),
        }
    }

    /// Whether the memory of one makes sense in the other.
    pub fn same_kind(&self, other: &Self) -> bool {
        self.family == other.family
            && self.ident == other.ident
            && self.version() == other.version()
    }

    /// Whether it is certain what the memory means in the program that this radio has.
    pub(crate) fn may_be_written(&self) -> Result<(), String> {
        match self.family {
            Family::UvK5 if !uvk5::is_known(&self.version()) => Err(format!(
                "The program {} in this radio is not known here, so it is only read. Nothing was written",
                self.version()
            )),
            _ => Ok(()),
        }
    }

    /// The numbers of the channels that are different.
    pub fn changes(&self, other: &Self) -> Vec<usize> {
        if self.family != other.family {
            return Vec::new();
        }
        let same = |place: Range<usize>| self.memory[place.clone()] == other.memory[place];
        let layout = self.family.layout();
        let differs = |n: &usize| !layout.places(*n).into_iter().all(same);
        self.family.numbers().filter(differs).collect()
    }

    /// Where the memory has to be written to become the other one.
    pub(crate) fn rows_to(&self, other: &Self) -> Vec<usize> {
        let facts = self.family.facts();
        let rows = facts
            .read
            .iter()
            .cloned()
            .flat_map(|r| r.step_by(facts.block));
        rows.filter(|a| !facts.own.iter().any(|own| own.contains(a)))
            .filter(|a| self.row(*a) != other.row(*a))
            .collect()
    }

    /// This one with what somebody changed from `before` to `after`. The rest, such as the channel that is chosen on the
    /// radio, stays. `None` if the channels are neither those of `before` nor, after an attempt that was cut off, those of
    /// `after`.
    pub(crate) fn with_changes(&self, before: &Self, after: &Self) -> Option<Self> {
        let layout = self.family.layout();
        let mut places = self.family.numbers().flat_map(|n| layout.places(n));
        let known = |place: Range<usize>| {
            let has_it = |i: &&Self| i.memory[place.clone()] == self.memory[place.clone()];
            [before, after].iter().any(has_it)
        };
        if self.family != before.family || self.ident != before.ident || !places.all(known) {
            return None;
        }
        let mut result = self.clone();
        let (old, new) = (&before.memory, &after.memory);
        for (byte, (old, new)) in result.memory.iter_mut().zip(old.iter().zip(new)) {
            if old != new {
                *byte = *new;
            }
        }
        Some(result)
    }

    /// The other one's channels and settings with what belongs to this radio alone.
    pub(crate) fn restored(&self, kept: &Self) -> Self {
        let mut result = kept.clone();
        for place in self.family.facts().own {
            result.put(place.start, self.bytes(place.clone()));
        }
        result
    }

    pub fn to_file(&self) -> Vec<u8> {
        let facts = self.family.facts();
        let about = serde_json::json!({
            "vendor": facts.maker, "model": facts.model, "ident": STANDARD.encode(&self.ident),
        });
        let about = STANDARD.encode(about.to_string());
        let memory = kept(self.family).into_iter();
        let memory = memory.flat_map(|p| self.bytes(p)).copied();
        let mut file: Vec<u8> = memory.collect();
        if self.family.is_like_uv5r() {
            file = [&self.ident, &self.memory[MAIN], &self.memory[EXTRA]].concat();
        }
        if self.family == Family::Uv5r {
            return file;
        }
        file.extend([CHIRP, b"\x01", about.as_bytes()].concat());
        file
    }

    /// The same as a file in one line of text.
    pub fn to_text(&self) -> String {
        STANDARD.encode(self.to_file())
    }

    pub fn from_text(text: &str) -> Result<Self, String> {
        let file = STANDARD.decode(text.trim());
        Self::from_file(&file.map_err(|e| e.to_string())?)
    }

    pub fn from_file(file: &[u8]) -> Result<Self, String> {
        let Some((place, about)) = about(file) else {
            return Self::from_uv5r(file, Family::Uv5r);
        };
        let model = about["model"].as_str().unwrap_or("radio").to_string();
        // "UV-5R" is also in the names of others. They are written with and without spaces.
        let plain = |name: &str| name.replace([' ', '-'], "").to_uppercase();
        let named = Family::ALL.into_iter();
        let named = named.filter(|f| plain(&model).contains(&plain(f.model())));
        let family = match named.max_by_key(|f| f.model().len()) {
            Some(family) if family.is_like_uv5r() => {
                return Self::from_uv5r(&file[..place], family);
            }
            Some(family) => family,
            None => {
                return Err(format!(
                    "This is the memory of a {model}, which is not known here yet"
                ));
            }
        };
        let ident = about["ident"]
            .as_str()
            .and_then(|i| STANDARD.decode(i).ok());
        // CHIRP keeps the memory of these as it is too, only without what the radio says it is.
        let is_same = family == Family::UvK5 || family.has_gaps();
        let places = kept(family);
        let size: usize = places.iter().map(|p| p.len()).sum();
        if place != size || (ident.is_none() && !is_same) {
            return Err(format!(
                "This memory of a {model} was saved in another way than here"
            ));
        }
        let mut image = Self::empty(family, ident.unwrap_or_default());
        let mut rest = file;
        for place in places {
            let (part, next) = rest.split_at(place.len());
            image.put(place.start, part);
            rest = next;
        }
        Ok(image)
    }

    fn from_uv5r(file: &[u8], family: Family) -> Result<Self, String> {
        let whole = HEAD + MAIN.len() + EXTRA.len();
        // Every radio of this family begins and ends that way.
        if file.len() < whole || file[0] != 0xaa || file[HEAD - 1] != 0xdd {
            return Err("This is no backup of a handheld radio that is known here".into());
        }
        let mut image = Self::empty(family, file[..HEAD].into());
        image.put(MAIN.start, &file[HEAD..HEAD + MAIN.len()]);
        image.put(EXTRA.start, &file[HEAD + MAIN.len()..whole]);
        Ok(image)
    }
}

/// The parts of the memory that are in a file, one behind the other.
fn kept(family: Family) -> Vec<Range<usize>> {
    let facts = family.facts();
    match family.has_gaps() {
        true => facts.read.to_vec(),
        false => vec![0..facts.size],
    }
}

/// Where the memory ends, and what is said about the radio behind it.
fn about(file: &[u8]) -> Option<(usize, serde_json::Value)> {
    let place = file.windows(CHIRP.len()).rposition(|w| w == CHIRP)?;
    // One byte with a version is between them.
    let text = file.get(place + CHIRP.len() + 1..)?.trim_ascii();
    let about = serde_json::from_slice(&STANDARD.decode(text).ok()?).ok()?;
    Some((place, about))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::{Power, Tone};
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
            let about = STANDARD.encode(about);
            [&file[..], b"\0\0", CHIRP, b"\x01", about.as_bytes()].concat()
        };
        assert_eq!(Image::from_file(&chirp("UV-5R")).as_ref(), Ok(&image));
        assert!(
            Image::from_file(&chirp("UV-6"))
                .unwrap_err()
                .contains("UV-6")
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
        assert!(image.set_channel(128, None).is_err());
        assert_eq!(image.channel(128), None);
    }

    #[test]
    fn a_backup_leaves_what_belongs_to_the_radio() {
        let radio = made_up::image();
        let mut kept = radio.clone();
        kept.put(0x0cf0, &[7; ROW]);
        kept.put(EXTRA.start, &[7; ROW]);
        kept.set_channel(0, None).unwrap();
        let restored = radio.restored(&kept);
        assert_eq!(radio.rows_to(&restored), [0, 0x1000]);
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

    #[test]
    fn files_of_every_family() {
        for family in Family::ALL {
            let image = made_up::image_of(family);
            let file = image.to_file();
            assert_eq!(Image::from_file(&file).as_ref(), Ok(&image), "{family:?}");
            assert_eq!(Image::from_text(&image.to_text()).as_ref(), Ok(&image));
            assert!(Image::from_file(&file[..file.len() / 2]).is_err());
        }
        // As CHIRP has it, without the version of the radio.
        let image = made_up::image_of(Family::UvK5);
        let about = STANDARD.encode(r#"{"model": "UV-K5", "vendor": "Quansheng"}"#);
        let file = [&image.memory, CHIRP, b"\x01", about.as_bytes()].concat();
        let opened = Image::from_file(&file).unwrap();
        assert_eq!(opened.channel(1), image.channel(1));
        assert!(!opened.same_kind(&image));
    }

    /// Whatever can be typed comes out of the memory again, and nothing else in it changes.
    #[test]
    fn channels_of_every_family() {
        for family in Family::ALL {
            let before = made_up::image_of(family);
            let mut image = before.clone();
            let number = image.free(family.numbers().start, 1).unwrap();
            let name = match family {
                Family::UvK5 => "Repeater 7",
                _ => &"AB 12-Z"[..family.letters().min(7)],
            };
            let first = Channel {
                name: name.into(),
                receive: 438_800_000,
                send: Some(431_200_000),
                receive_tone: Tone::Dcs(23, true),
                send_tone: Tone::Ctcss(1230),
                wide: true,
                scan: true,
                power: Power::High,
            };
            let second = Channel {
                receive_tone: Tone::Dcs(754, false),
                send_tone: Tone::None,
                wide: false,
                scan: false,
                power: match family.has_power() {
                    true => Power::Low,
                    false => Power::High,
                },
                send: Some(438_800_000),
                ..first.clone()
            };
            let third = Channel {
                send: Some(445_000_000),
                receive_tone: Tone::Ctcss(670),
                send_tone: Tone::Dcs(754, true),
                ..first.clone()
            };
            for channel in [&first, &second, &third, &first] {
                image.set_channel(number, Some(channel)).unwrap();
                assert_eq!(image.channel(number).as_ref(), Some(channel), "{family:?}");
                assert_eq!(image.changes(&before), [number]);
            }
            let listens = Channel {
                send: None,
                send_tone: Tone::None,
                ..first.clone()
            };
            let done = image.set_channel(number, Some(&listens));
            assert_eq!(done.is_ok(), family.can_only_listen());
            if done.is_ok() {
                assert_eq!(image.channel(number), Some(listens));
            }
            image.set_channel(number, None).unwrap();
            assert_eq!(image.channel(number), None);
            assert_eq!(image.free(number, 1), Some(number));
            assert!(image.set_channel(family.numbers().end, None).is_err());

            // The first and the last one, too.
            for number in [family.numbers().start, family.numbers().end - 1] {
                let mut image = before.clone();
                image.set_channel(number, Some(&first)).unwrap();
                assert_eq!(image.channel(number).as_ref(), Some(&first));
                assert_eq!(image.changes(&before), [number]);
            }
        }
    }

    #[test]
    fn settings_of_every_family() {
        for family in Family::ALL {
            let before = made_up::image_of(family);
            for setting in family.settings() {
                let mut image = before.clone();
                let value = image.setting(setting);
                assert!(value.is_some(), "{family:?} {}", setting.name);
                for value in setting.values {
                    image.set_setting(setting, value).unwrap();
                    assert_eq!(image.setting(setting), Some(*value));
                    let others = family.settings().iter().filter(|s| s.name != setting.name);
                    for other in others {
                        assert_eq!(image.setting(other), before.setting(other));
                    }
                }
                image.set_setting(setting, value.unwrap()).unwrap();
                assert_eq!(image, before);
                let mut other = before.clone();
                let new = setting.values.iter().find(|v| Some(**v) != value).unwrap();
                other.set_setting(setting, new).unwrap();
                assert_eq!(before.rows_to(&other).len(), 1, "it must be written");
            }
        }
    }

    #[test]
    fn names_that_are_in_other_names() {
        let image = made_up::image_of(Family::Uv5rMini);
        let file = image.to_file();
        let place = 0x8240;
        assert_eq!(&file[place..place + CHIRP.len()], CHIRP, "without the gaps");
        for (model, family) in [
            ("UV-5R Mini", Family::Uv5rMini),
            ("UV-17ProGPS", Family::Uv17ProGps),
            ("BF-F8HP-PRO", Family::BfF8hpPro),
        ] {
            let about = STANDARD.encode(format!(r#"{{"model": "{model}", "vendor": "Baofeng"}}"#));
            let kept = kept(family).iter().map(|p| p.len()).sum();
            let file = [&vec![0xff; kept], CHIRP, b"\x01", about.as_bytes()].concat();
            assert_eq!(Image::from_file(&file).unwrap().family(), family);
        }
    }
}
