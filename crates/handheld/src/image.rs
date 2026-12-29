// SPDX-License-Identifier: MPL-2.0

//! The memory of a radio, and the files it is kept in.
//!
//! The file of a UV-5R and its relatives has the eight bytes with which the radio says what it is, and then both parts of its memory. Other
//! programs for these radios keep them the same way. Of all others it is the memory as it is in the radio, without its gaps. Behind it stands
//! which radio it is, in the way in which CHIRP writes it down.

use std::fmt;
use std::ops::Range;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::at5888;
use crate::channel::{Channel, Power};
use crate::family::{Family, Named, Speech};
use crate::fd268;
use crate::ft7100;
use crate::ha1;
use crate::kyd;
use crate::leixen;
use crate::ma1;
use crate::puxing;
use crate::px888k;
use crate::r2;
use crate::settings::Setting;
use crate::tdq8a;
use crate::th9800;
use crate::tk270;
use crate::tk760g;
use crate::tk8102;
use crate::uv5r;
use crate::uv50x3;
use crate::uvk5;
use crate::vx1;
use crate::yaesu;

/// Bytes that belong together in most radios.
pub(crate) const ROW: usize = 0x10;

const HEAD: usize = 8;

/// The line of text with which files of some radios begin, though it is not in the radio.
fn title(family: Family) -> &'static [u8] {
    match family {
        Family::UvB5 => b"KT511 Radio Program data v1.08",
        Family::Th350 | Family::Th350Us => b"TRI350 Radio Program data v1.08",
        Family::TgUv2p => b"TG-UV2+ Radio Program Data v1.0",
        Family::Tk7102 | Family::Tk8102 | Family::Tk7108 | Family::Tk8108 => tk8102::TITLE,
        _ => b"",
    }
}

/// So long it is with what is empty behind it.
const TITLE: usize = 0x30;

/// How long the beginning of a file is that is not in the radio.
fn before(family: Family) -> usize {
    match title(family).len() {
        0 => 0,
        16 => 16,
        _ => TITLE,
    }
}

/// How long the name is with which a file of such a radio begins.
fn head(family: Family) -> usize {
    match &family.facts().speech {
        Speech::Words(words) => words.head().unwrap_or(HEAD),
        _ => HEAD,
    }
}
const FIXED: &str =
    "The law has set the frequencies of this radio. Only its tones, names and power can be changed";
/// Between the channels of the repeaters the law allows only half a watt.
const WEAK: Range<u32> = 467_550_000..467_725_000;
const CHIRP: &[u8] = b"\x00\xffchirp\xeeimg\x00";

#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub(crate) family: Family,
    /// What the radio says it is.
    pub(crate) ident: Vec<u8>,
    pub(crate) memory: Vec<u8>,
}

// All its bytes would fill many pages.
impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the memory of a {}", self.family.model())
    }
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
        if channel.is_none() && self.family.layout().keeps(number) {
            return Err("The radio always keeps this channel. Change it instead".into());
        }
        if let Some(channel) = channel {
            channel.check(self.family)?;
            self.family.layout().takes(number, channel)?;
            let layout = self.family.layout();
            layout.allows(&self.memory, number, channel)?;
            let is_same = old.as_ref().is_some_and(|o| {
                (o.receive, o.send, o.wide) == (channel.receive, channel.send, channel.wide)
            });
            if self.family.facts().is_fixed && !is_same {
                return Err(FIXED.into());
            }
            let is_weak = self.family.facts().is_fixed && WEAK.contains(&channel.receive);
            let is_louder = old.as_ref().is_some_and(|o| o.power != channel.power);
            if is_weak && is_louder && channel.power != Power::Low {
                return Err("The law only allows low power in this channel".into());
            }
            let has_no_middle = channel.power == Power::Middle && !self.family.has_middle();
            if has_no_middle && old.as_ref().is_none_or(|o| o.power != channel.power) {
                return Err("This radio only has high and low power".into());
            }
            // One that was found so in the radio may stay so.
            let only_listens =
                channel.send.is_none() && old.as_ref().is_none_or(|o| o.send.is_some());
            if only_listens && !self.family.can_only_listen() {
                return Err(format!(
                    "A {} sends in every channel. Type a frequency for that too",
                    self.family.model()
                ));
            }
        }
        if self.family.facts().is_fixed && channel.is_none() {
            return Err(FIXED.into());
        }
        let mut channel = channel.cloned();
        if let Some(channel) = &mut channel
            && old.as_ref().is_none_or(|o| o.name != channel.name)
        {
            channel.name = self.family.usual(&channel.name);
        }
        let layout = self.family.layout();
        layout.write(&mut self.memory, number, channel.as_ref());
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
            family if matches!(family.facts().speech, Speech::UvK5(_)) => {
                String::from_utf8_lossy(&self.ident).into()
            }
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
        match self.family.facts().speech {
            Speech::UvK5(known) if !uvk5::is_known(&self.version(), known) => Err(format!(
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
        let bits = |(at, mask): (usize, u8)| (self.memory[at] ^ other.memory[at]) & mask == 0;
        let differs = |n: &usize| {
            let (places, shared) = (layout.places(*n), layout.bits(*n));
            // Where the bytes of a channel cannot be named, the channels themselves are compared.
            if places.is_empty() && shared.is_empty() {
                return self.channel(*n) != other.channel(*n);
            }
            !places.into_iter().all(same) || !shared.into_iter().all(bits)
        };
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
        let rows = rows.filter(|a| !facts.own.iter().any(|own| own.contains(a)));
        let differs = |a: &usize| self.row(*a) != other.row(*a);
        match facts.speech {
            // These want everything, as their maker writes it.
            Speech::Seeded(_)
            | Speech::Shifted
            | Speech::Echoed(_)
            | Speech::Plain(_)
            | Speech::Tyt(_)
            | Speech::Icom(_)
            | Speech::Copied(_)
                if rows.clone().any(|a| differs(&a)) =>
            {
                rows.collect()
            }
            _ => rows.filter(differs).collect(),
        }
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
        let mut bits = self.family.numbers().flat_map(|n| layout.bits(n));
        let known_bit = |(at, mask): (usize, u8)| {
            let has_it = |i: &&Self| (i.memory[at] ^ self.memory[at]) & mask == 0;
            [before, after].iter().any(has_it)
        };
        let is_known = places.all(known) && bits.all(known_bit);
        if self.family != before.family || self.ident != before.ident || !is_known {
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
        let mut about = serde_json::json!({
            "vendor": facts.maker, "model": facts.model, "ident": STANDARD.encode(&self.ident),
        });
        // A later generation with the name of the first one: which one it is stands beside the name.
        if self.family == Family::Rt24V2 {
            about["model"] = "RT24".into();
            about["variant"] = "V2".into();
        }
        // Two radios with one name: how many channels it has stands beside it.
        if let Some(variant) = facts.model.strip_prefix("TD-M11 ") {
            about["model"] = "TD-M11".into();
            about["variant"] = variant.into();
        }
        // Other programs write this maker in capital letters.
        if self.family == Family::Lt725uv {
            about["vendor"] = "LUITON".into();
        }
        // Other programs write the names of these without the line in them.
        let is_plain = self.family == Family::Dr735;
        if is_plain || matches!(&facts.speech, Speech::Asked(how) if !how.is_long) {
            about["model"] = facts.model.replace('-', "").into();
        }
        // Other programs say beside the name of this one how they speak with it.
        if self.family == Family::ThD74 {
            about["model"] = "TH-D74 (clone mode)".into();
        }
        let about = STANDARD.encode(about.to_string());
        let mut file = Vec::new();
        if !title(self.family).is_empty() {
            file.extend(title(self.family));
            file.resize(before(self.family), 0);
        }
        if facts.name == Named::First {
            file.extend(&self.ident);
        }
        for place in kept(self.family) {
            file.extend(self.bytes(place));
        }
        if facts.name == Named::Last {
            file.extend(&self.ident);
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
            return Self::without_name(file);
        };
        let model = about["model"].as_str().unwrap_or("radio").to_string();
        // They are written with and without spaces.
        let plain = |name: &str| name.replace([' ', '-', '_'], "").to_uppercase();
        let is_named = |family: &&Family, model: &str| {
            let facts = family.facts();
            let mut names = [facts.model].into_iter().chain(facts.also.iter().copied());
            names.any(|n| plain(n) == plain(model))
        };
        // Later generations have the same name, and which one it is stands beside it.
        let variant = about["variant"].as_str().unwrap_or_default();
        let model = format!("{model} {variant}").trim_end().to_owned();
        let named: Vec<_> = Family::ALL.iter().filter(|f| is_named(f, &model)).collect();
        if named.is_empty() {
            return Err(format!(
                "This is the memory of a {model}, which is not known here yet"
            ));
        }
        let ident = about["ident"]
            .as_str()
            .and_then(|i| STANDARD.decode(i).ok());
        // Some radios have the same name but another memory.
        // Older programs kept more of the memory.
        let more = if variant.is_empty() { 0x800 } else { 0x40 };
        // Files of one are longer than its memory, with nothing in what is too much.
        let more = match named[..] {
            [Family::Ha1uv] => ha1::MORE,
            _ => more,
        };
        [0x40, more]
            .iter()
            .flat_map(|rest| named.iter().map(move |f| (*f, *rest)))
            .find_map(|(f, rest)| Self::with_memory(*f, &file[..place], ident.clone(), rest))
            .ok_or_else(|| format!("This memory of a {model} was saved in another way than here"))
    }

    /// `None` if this cannot be its memory. Up to `most` other bytes may stand behind it.
    fn with_memory(
        family: Family,
        file: &[u8],
        ident: Option<Vec<u8>>,
        most: usize,
    ) -> Option<Self> {
        let name = family.facts().name;
        let file = match title(family).is_empty() {
            true => file,
            false => file.get(before(family)..)?,
        };
        let (first, mut rest) = match name {
            Named::First => file.split_at_checked(head(family))?,
            _ => (&[][..], file),
        };
        let mut image = Self::empty(family, ident.unwrap_or_default());
        for place in kept(family) {
            let (part, next) = rest.split_at_checked(place.len())?;
            image.put(place.start, part);
            rest = next;
        }
        match name {
            Named::Nowhere if matches!(family.facts().speech, Speech::Tyt(_)) => {
                image.ident = image.memory[..th9800::IDENT].into();
            }
            Named::Nowhere => {}
            Named::Inside => image.ident = image.memory[..yaesu::HEAD].into(),
            Named::First => image.ident = first.into(),
            Named::Last => image.ident = std::mem::take(&mut rest).into(),
        }
        // What every radio of this family says begins and ends that way.
        let is_like_uv5r = image.ident.first() == Some(&0xaa) && image.ident.last() == Some(&0xdd);
        if family.is_like_uv5r() && !is_like_uv5r {
            return None;
        }
        if let Speech::Words(words) = &family.facts().speech
            && name == Named::First
            && !words.knows(&image.ident)
        {
            return None;
        }
        (rest.len() < most).then_some(image)
    }

    /// From older programs that did not write down which radio it is.
    fn without_name(file: &[u8]) -> Result<Self, String> {
        // One file is a byte longer than that of its sister, and nothing else tells them apart.
        let sister = Family::IcW32e.facts().size;
        if let Some((0, memory)) = file.split_last().filter(|(_, m)| m.len() == sister) {
            return Self::with_memory(Family::IcW32e, memory, None, 0x40)
                .ok_or("This is no backup of a handheld radio that is known here".into());
        }
        // Older files of one end before its memory does.
        if file.len() == kyd::SHORT && file[kyd::NAME..].starts_with(kyd::SAYS) {
            let mut whole = file.to_vec();
            whole.resize(Family::Nc630a.facts().size, 0xff);
            return Self::with_memory(Family::Nc630a, &whole, None, 0x40)
                .ok_or("This is no backup of a handheld radio that is known here".into());
        }
        let size = |f: &Family| kept(*f).iter().map(|p| p.len()).sum::<usize>();
        // Those for the car keep what they are in their memory.
        let named = Family::ALL.iter().find(|f| match &f.facts().speech {
            Speech::Mobile(how) => {
                let name = file.get(0x3f70..0x3f76).unwrap_or_default();
                size(f) == file.len() && how.names.iter().any(|n| name.starts_with(n))
            }
            // And these begin with it.
            Speech::Copied(how) if how.is_apart() => size(f) == file.len(),
            Speech::Copied(how) => size(f) == file.len() && file.starts_with(how.model),
            Speech::Leixen(how) => {
                size(f) == file.len() && file.get(leixen::MODEL) == Some(&how.model[..])
            }
            // Older files of these have the name behind the memory.
            Speech::Luiton(name) => file
                .get(size(f)..)
                .is_some_and(|rest| rest.len() == 8 && rest.starts_with(name)),
            // Two of them say the same about themselves. One has a band less.
            Speech::Tyt(_) if **f == Family::Ma1 => size(f) == file.len() && ma1::is_one(file),
            Speech::Tyt(_) => {
                size(f) == file.len() && th9800::is_narrower(file) == Some(**f == Family::Th7800)
            }
            // These have a line of text first. Older files spell it another way.
            Speech::Words(_) if title(**f) == tk8102::TITLE => tk8102::told(file) == Some(**f),
            Speech::Words(_) if tk270::told(file).is_some() => tk270::told(file) == Some(**f),
            Speech::Words(_) if tk760g::told(file).is_some() => tk760g::told(file) == Some(**f),
            Speech::Words(_) if !title(**f).is_empty() => {
                let said = &title(**f)[..5];
                let is_it =
                    file.starts_with(said) || (**f == Family::Th350 && file.starts_with(b"TH350"));
                size(f) + TITLE == file.len() && is_it
            }
            Speech::Words(_) if **f == Family::ThUvf1 => r2::is_uvf1(file),
            // This one has its name behind the memory.
            Speech::Words(_) if **f == Family::TdQ8a => file.get(size(f)..) == Some(tdq8a::KEPT),
            // These keep it a little after the beginning.
            Speech::Plain(_) => size(f) == file.len() && at5888::told(file) == Some(**f),
            _ => false,
        });
        if let Some(image) = named.and_then(|f| Self::with_memory(*f, file, None, 0x40)) {
            return Ok(image);
        }
        let sizes = [
            Family::Bf888s,
            Family::BfT1,
            Family::Uv3r,
            Family::ThUv3r,
            Family::ThUv3r25,
            Family::Ic2300,
            Family::Ic2200,
            Family::Ic2730,
            Family::Ic2720,
            Family::Ic2820,
            Family::Id31,
            Family::IcT7h,
            Family::IcT8a,
            Family::IcQ7,
            Family::IcW32a,
            Family::Ic2100,
            Family::Ic208,
            Family::IcP7,
            Family::Id800,
            Family::IcE90,
            Family::Px777,
            Family::Px2r,
            Family::Px888k,
            Family::Uv50x3,
            Family::Dr135,
            Family::Dr235,
            Family::Dr435,
            Family::Dr03,
            Family::Dr06,
            Family::Dj596,
            Family::Dj175,
            Family::Jt220m,
            Family::Ip620,
            Family::Fd268a,
            Family::Fd268b,
            Family::Fd460uh,
            Family::Bj9900,
            Family::Vx1,
            Family::Ft7100,
            Family::Rt1,
            Family::Rt23,
            Family::Rt26,
        ]
        .into_iter();
        // Two have files of the same length. Only the later one keeps something at this place.
        let later = file
            .get(0x1af40..0x1af60)
            .map(|at| at.iter().any(|b| *b != 0xff));
        let pair = match later {
            Some(true) => Family::Id51Plus,
            _ => Family::Id51,
        };
        let sizes = sizes.chain([pair]);
        // And two more say in their memory which one they are.
        let has = |name: &[u8]| file.windows(name.len()).any(|w| w == name);
        let pair = if has(b"API80,") {
            Family::Id80
        } else {
            Family::Id880
        };
        let sizes = sizes.chain([pair]);
        let families = [Family::Uv5r]
            .into_iter()
            .chain(sizes.filter(|f| size(f) == file.len()));
        // Three have files of lengths that others have too. What is in them tells them apart.
        let is_icom = file.ends_with(b"IcomCloneFormat3");
        let families = families.filter(|f| match f {
            Family::IcW32a => is_icom,
            Family::Px2r => !is_icom,
            Family::Px777 => puxing::is_px777(file),
            Family::Px888k => px888k::is_px888k(file),
            Family::Uv50x3 => uv50x3::is_uv50x3(file),
            Family::Ip620 => kyd::is_ip620(file),
            Family::Vx1 => vx1::is_vx1(file),
            Family::Ft7100 => ft7100::is_ft7100(file),
            Family::Rt1 => file.get(0x170..0x175) == Some(b"PXT8K"),
            Family::Rt23 => file.starts_with(b"P31183"),
            Family::Rt26 => file.get(0x170..0x175) == Some(b"PDK80"),
            Family::Fd268a => fd268::is_fd268a(file),
            Family::Fd268b => fd268::is_fd268b(file),
            Family::Fd460uh => fd268::is_fd460uh(file),
            family => match &family.facts().speech {
                Speech::Asked(how) => how.is_of(file),
                _ => true,
            },
        });
        families
            .filter_map(|f| Self::with_memory(f, file, None, 0x40))
            // Others have files of the same length. What these set makes no sense in them.
            .find(|i| i.family.settings().iter().all(|s| i.setting(s).is_some()))
            .ok_or("This is no backup of a handheld radio that is known here".into())
    }
}

/// The parts of the memory that are in a file, one behind the other.
fn kept(family: Family) -> Vec<Range<usize>> {
    let facts = family.facts();
    let has_tail = matches!(&facts.speech, Speech::Words(words) if words.tail.is_some());
    match family.has_gaps() || has_tail || (family.is_like_uv5r() && facts.name == Named::First) {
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
    use crate::channel::Tone;
    use crate::made_up;
    use crate::uv5r::EXTRA;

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
            Image::from_file(&chirp("XY-1"))
                .unwrap_err()
                .contains("XY-1")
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
        for family in Family::ALL.iter().copied() {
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
        for family in Family::ALL.iter().copied() {
            let before = made_up::image_of(family);
            let mut image = before.clone();
            if family.is_fixed() {
                let number = family.numbers().start;
                let old = image.channel(number).unwrap();
                assert!(image.set_channel(number, None).is_err());
                let other = Channel {
                    receive: old.receive + 12_500,
                    ..old.clone()
                };
                assert!(image.set_channel(number, Some(&other)).is_err());
                let quiet = Channel {
                    send_tone: Tone::Ctcss(885),
                    ..old.clone()
                };
                image.set_channel(number, Some(&quiet)).unwrap();
                assert_eq!(image.channel(number), Some(quiet));
                assert_eq!(image.changes(&before), [number]);
                continue;
            }
            let name = family.usual("AB 12-Z7");
            let (receive, send, other) = match family.possible(438_800_000) {
                Ok(()) => (438_800_000, 431_200_000, 445_000_000),
                Err(_) => {
                    let start = family.facts().bands[0].0;
                    // Some only send at a distance of whole steps of 100 kHz.
                    let far = start + 250_000;
                    let other = match family.possible(far) {
                        Ok(()) => far,
                        Err(_) => start + 100_000,
                    };
                    (start + 150_000, start + 50_000, other)
                }
            };
            let behind = family.layout().behind(receive);
            let number = image.free(family.numbers().start + behind, 1).unwrap();
            let is_turned = family.layout().knows(Tone::Dcs(23, true));
            // Some cannot have a tone in one direction and a code in the other.
            let mixed = Channel {
                receive_tone: Tone::Dcs(23, false),
                send_tone: Tone::Ctcss(1230),
                receive,
                send: Some(receive),
                ..Default::default()
            };
            let mixes = family.layout().fits(&mixed).is_ok();
            // Others only have the same in both directions.
            let two = Channel {
                send_tone: Tone::Dcs(754, false),
                ..mixed.clone()
            };
            let same = !mixes && family.layout().fits(&two).is_err();
            // And some cannot wait for what they do not send.
            let hears = Channel {
                send_tone: Tone::None,
                ..mixed.clone()
            };
            let same = same || family.layout().fits(&hears).is_err();
            let first = Channel {
                name,
                receive,
                send: Some(send),
                receive_tone: Tone::Dcs(23, is_turned),
                send_tone: match (mixes, same) {
                    (true, _) => Tone::Ctcss(1230),
                    (_, false) => Tone::Dcs(754, false),
                    (_, true) => Tone::Dcs(23, false),
                },
                wide: true,
                scan: true,
                power: Power::High,
            };
            let narrow = Channel {
                wide: false,
                ..first.clone()
            };
            let second = Channel {
                receive_tone: Tone::Dcs(754, false),
                send_tone: if same {
                    Tone::Dcs(754, false)
                } else {
                    Tone::None
                },
                // Some have no narrow channels.
                wide: family.layout().fits(&narrow).is_err(),
                scan: !family.can_skip(),
                power: match family.has_power() {
                    true => Power::Low,
                    false => Power::High,
                },
                send: Some(receive),
                ..first.clone()
            };
            let third = Channel {
                send: Some(other),
                receive_tone: if mixes || same {
                    Tone::Ctcss(670)
                } else {
                    Tone::None
                },
                send_tone: if same {
                    Tone::Ctcss(670)
                } else {
                    Tone::Dcs(754, is_turned)
                },
                ..first.clone()
            };
            // And a few have no codes at all.
            let has_codes = family.layout().knows(Tone::Dcs(23, false));
            // And one only has a tone that it sends.
            let waits = Channel {
                send_tone: Tone::Ctcss(885),
                receive_tone: Tone::Ctcss(885),
                ..first.clone()
            };
            let waits = has_codes || family.layout().fits(&waits).is_ok();
            let plain = |channel: &Channel| {
                let tone = |tone: Tone| match tone {
                    Tone::Dcs(..) if !has_codes => Tone::Ctcss(885),
                    tone => tone,
                };
                Channel {
                    send_tone: tone(channel.send_tone),
                    receive_tone: match waits {
                        true => tone(channel.receive_tone),
                        false => Tone::None,
                    },
                    ..channel.clone()
                }
            };
            let (first, second, third) = (plain(&first), plain(&second), plain(&third));
            for channel in [&first, &second, &third, &first] {
                image.set_channel(number, Some(channel)).unwrap();
                assert_eq!(image.channel(number).as_ref(), Some(channel), "{family:?}");
                assert_eq!(image.changes(&before), [number]);
            }
            let listens = Channel {
                send: None,
                send_tone: Tone::None,
                receive_tone: if same { Tone::None } else { first.receive_tone },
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
            let ends = [family.numbers().start, family.numbers().end - 1];
            let ends = ends
                .into_iter()
                .filter(|n| family.layout().takes(*n, &first).is_ok());
            for number in ends {
                let mut image = before.clone();
                image.set_channel(number, Some(&first)).unwrap();
                assert_eq!(image.channel(number).as_ref(), Some(&first));
                assert_eq!(image.changes(&before), [number]);
            }
        }
    }

    #[test]
    fn settings_of_every_family() {
        for family in Family::ALL.iter().copied() {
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
                // Some get all of their memory written at once.
                let facts = family.facts();
                let whole = matches!(
                    facts.speech,
                    Speech::Seeded(_)
                        | Speech::Shifted
                        | Speech::Echoed(_)
                        | Speech::Plain(_)
                        | Speech::Tyt(_)
                        | Speech::Icom(_)
                        | Speech::Copied(_)
                );
                let own: usize = facts.own.iter().map(|o| o.len()).sum();
                let rows = if whole {
                    (facts.size - own) / facts.block
                } else {
                    1
                };
                assert_eq!(before.rows_to(&other).len(), rows, "it must be written");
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
