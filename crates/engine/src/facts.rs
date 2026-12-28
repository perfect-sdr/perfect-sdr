// SPDX-License-Identifier: MPL-2.0

//! What was heard, written into the recording itself, so that it stays with the file wherever that goes.
//!
//! Each kind of file has its own place for it, which other players show too: RIFF INFO and bext (EBU Tech 3285) in WAV,
//! Vorbis comments in FLAC (RFC 9639) and Opus (RFC 7845), ID3v2 in MP3. What these have no field for, such as the
//! frequency, is there under a name of its own.
//!
//! There is some empty room behind the texts of our own files, so that a note can be changed without writing hours of
//! sound again.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use perfect_sdr_source::file::{Chunk, KEYS, chunks, info, key_in, texts};

use crate::file::time_stamp;
use crate::ogg;

/// The program that made the file, in the file.
const MAKER: &str = "Perfect SDR";
/// What the texts and the room behind them take together, in bytes.
const ROOM: usize = 4096;
/// Texts are cut off after so many letters, the note later than the others.
const LONGEST: (usize, usize) = (200, 4000);
/// Larger blocks of texts are not read.
const LARGEST: u64 = 1 << 24;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub title: String,
    pub note: String,
    /// The callsign of whoever recorded it.
    pub call: String,
    pub radio: String,
    /// The receiver or the program that recorded.
    pub receiver: String,
    /// In Hz; the middle if it is the recording of a band.
    pub frequency: Option<f64>,
    /// Empty for a band.
    pub mode: String,
    pub start: Option<SystemTime>,
}

/// `2026-12-24T04:05:06Z`
pub fn iso(time: SystemTime) -> String {
    let stamp = time_stamp(time);
    let part = |from: usize, to: usize| stamp.get(from..to).unwrap_or("");
    format!(
        "{}-{}-{}T{}:{}:{}Z",
        part(0, 4),
        part(4, 6),
        part(6, 8),
        part(9, 11),
        part(11, 13),
        part(13, 15)
    )
}

/// Reads it, or a part of it such as `2026-12-24`.
pub fn time_of(text: &str) -> Option<SystemTime> {
    let digits: Vec<i64> = text
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| (b - b'0').into())
        .take(14)
        .collect();
    if digits.len() < 8 {
        return None;
    }
    let number = |from: usize, count: usize| {
        let part = digits.get(from..from + count).unwrap_or(&[]);
        part.iter().fold(0, |n, d| n * 10 + d)
    };
    let (year, month, day) = (number(0, 4), number(4, 2), number(6, 2));
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // The year begins in March, so that the day that is there only sometimes comes last.
    let (y, m) = match month {
        1 | 2 => (year - 1, month + 9),
        _ => (year, month - 3),
    };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    let seconds = days * 86_400 + number(8, 2) * 3600 + number(10, 2) * 60 + number(12, 2);
    UNIX_EPOCH.checked_add(Duration::from_secs(seconds.try_into().ok()?))
}

fn hertz(frequency: f64) -> String {
    format!("{}", frequency.round())
}

impl Facts {
    /// Without what no file can hold: line ends within a line, and texts without an end.
    fn tidy(&self) -> Self {
        let line = |text: &str, longest: usize| -> String {
            let keep = |c: &char| !c.is_control() || (*c == '\n' && longest > LONGEST.0);
            text.chars().filter(keep).take(longest).collect()
        };
        // It stands in a list with a semicolon between the parts.
        let part = |text: &str| line(text, LONGEST.0).replace(';', ",");
        Self {
            title: line(&self.title, LONGEST.0),
            note: line(&self.note, LONGEST.1),
            call: line(&self.call, LONGEST.0),
            radio: line(&self.radio, LONGEST.0),
            receiver: part(&self.receiver),
            mode: part(&self.mode),
            frequency: self.frequency.filter(|f| f.is_finite()),
            start: self.start,
        }
    }

    /// The names of Vorbis comments and what they say. The names of what is empty are there too.
    fn pairs(&self) -> [(&'static str, String); 8] {
        [
            ("TITLE", self.title.clone()),
            ("ARTIST", self.call.clone()),
            ("ALBUM", self.radio.clone()),
            ("DESCRIPTION", self.note.clone()),
            ("DATE", self.start.map(iso).unwrap_or_default()),
            ("FREQUENCY", self.frequency.map(hertz).unwrap_or_default()),
            ("MODE", self.mode.clone()),
            ("RECEIVER", self.receiver.clone()),
        ]
    }

    /// Takes one of the values of [`Self::pairs`]. The first one counts.
    fn take(&mut self, name: &str, value: &str) {
        let text = match name.to_ascii_uppercase().as_str() {
            "TITLE" => &mut self.title,
            "ARTIST" => &mut self.call,
            "ALBUM" => &mut self.radio,
            "DESCRIPTION" | "COMMENT" => &mut self.note,
            "MODE" => &mut self.mode,
            "RECEIVER" => &mut self.receiver,
            "DATE" => {
                self.start = self.start.or_else(|| time_of(value));
                return;
            }
            "FREQUENCY" => {
                let number = value.trim().parse().ok().filter(|f: &f64| f.is_finite());
                self.frequency = self.frequency.or(number);
                return;
            }
            _ => return,
        };
        if text.is_empty() {
            *text = value.trim().into();
        }
    }

    /// The frequency and the mode in words.
    fn words(&self) -> String {
        let hz = self.frequency.map(|f| format!("{:.6} MHz", f / 1e6));
        let all = [hz.unwrap_or_default(), self.mode.clone()];
        all.join(" ").trim().to_string()
    }
}

fn broken(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

fn read_at(file: &mut File, place: u64, length: u64) -> io::Result<Vec<u8>> {
    if length > LARGEST {
        return Err(broken("the texts in the file are too long"));
    }
    file.seek(SeekFrom::Start(place))?;
    let mut bytes = vec![0; length as usize];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

enum Kind {
    Wav,
    Flac,
    Opus,
    Mp3,
}

fn kind(file: &mut File) -> io::Result<Kind> {
    let start = read_at(file, 0, 4)?;
    match start.as_slice() {
        b"RIFF" | b"RF64" => Ok(Kind::Wav),
        b"fLaC" => Ok(Kind::Flac),
        b"OggS" => Ok(Kind::Opus),
        [b'I', b'D', b'3', _] => Ok(Kind::Mp3),
        [0xff, second, ..] if second & 0xe0 == 0xe0 => Ok(Kind::Mp3),
        _ => Err(broken("this kind of file has no room for texts")),
    }
}

/// What this recording says about itself. Older ones say nothing.
pub fn read_facts(path: &Path) -> io::Result<Facts> {
    let mut file = File::open(path)?;
    let mut facts = Facts::default();
    let mut comments = |all: &Comments| {
        for (name, value) in &all.list {
            facts.take(name, value);
        }
    };
    match kind(&mut file)? {
        Kind::Wav => {
            for (name, text) in texts(path)? {
                match &name {
                    b"INAM" => facts.take("TITLE", &text),
                    b"IART" => facts.take("ARTIST", &text),
                    b"IPRD" => facts.take("ALBUM", &text),
                    b"ICMT" => facts.take("DESCRIPTION", &text),
                    KEYS => {
                        for name in ["DATE", "FREQUENCY", "MODE", "RECEIVER"] {
                            facts.take(name, key_in(&text, name).unwrap_or(""));
                        }
                    }
                    _ => {}
                }
            }
        }
        Kind::Flac => {
            for (kind, block) in flac_blocks(&mut file)?.0 {
                if kind == 4 {
                    comments(&Comments::read(&block)?);
                }
            }
        }
        Kind::Opus => comments(&opus_comments(&mut file)?.1),
        Kind::Mp3 => {
            for frame in id3(&mut file)?.frames {
                frame.tell(&mut facts);
            }
        }
    }
    Ok(facts)
}

/// Writes them into a recording that is complete, in place of those it has. Everything else in the file stays, also
/// when it was changed last.
pub fn write_facts(path: &Path, facts: &Facts) -> io::Result<()> {
    let facts = facts.tidy();
    let mut file = File::options().read(true).write(true).open(path)?;
    let changed = file.metadata()?.modified()?;
    let kind = kind(&mut file)?;
    let (old, head) = match kind {
        Kind::Wav => {
            write_wav(&mut file, &facts)?;
            return file.set_modified(changed);
        }
        Kind::Flac => {
            let (blocks, end) = flac_blocks(&mut file)?;
            (0..end, flac_again(blocks, &facts, end)?)
        }
        Kind::Opus => {
            let (page, comments) = opus_comments(&mut file)?;
            let head = opus_page(&page, comments.with(&facts))?;
            (page.place..page.place + page.length(), head)
        }
        Kind::Mp3 => {
            let old = id3(&mut file)?;
            let end = old.end;
            (0..end, old.with(&facts, end)?)
        }
    };
    if head.len() as u64 == old.end - old.start {
        file.seek(SeekFrom::Start(old.start))?;
        file.write_all(&head)?;
        return file.set_modified(changed);
    }
    // There is no room, so the file is written again beside the old one.
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    let beside: PathBuf = path.with_file_name(name);
    let mut copy = || {
        let mut new = File::create_new(&beside)?;
        file.seek(SeekFrom::Start(0))?;
        io::copy(&mut (&mut file).take(old.start), &mut new)?;
        new.write_all(&head)?;
        file.seek(SeekFrom::Start(old.end))?;
        io::copy(&mut file, &mut new)?;
        new.set_modified(changed)?;
        new.sync_all()?;
        std::fs::rename(&beside, path)
    };
    copy().inspect_err(|e| {
        if e.kind() != io::ErrorKind::AlreadyExists {
            let _ = std::fs::remove_file(&beside);
        }
    })
}

/// How much room to leave behind texts of this length, at least so much that the whole is `before` long if it fits.
fn whole_length(length: usize, before: u64, gap: usize) -> usize {
    let before = before as usize;
    match length == before || length + gap <= before {
        true => before,
        false => (length + gap).max(ROOM),
    }
}

// WAV

fn put_chunk(bytes: &mut Vec<u8>, name: &[u8; 4], content: &[u8]) {
    bytes.extend(name);
    bytes.extend((content.len() as u32).to_le_bytes());
    bytes.extend(content);
    if !content.len().is_multiple_of(2) {
        bytes.push(0);
    }
}

/// The texts of a WAV file, with those it already has that are not ours.
fn wav_list(facts: &Facts, others: &[([u8; 4], String)]) -> Vec<u8> {
    let keys = facts
        .pairs()
        .into_iter()
        .skip(4)
        .filter(|(_, value)| !value.is_empty());
    let keys: Vec<String> = keys
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let date = facts.start.map(|s| iso(s)[..10].to_string());
    let ours = [
        (*b"INAM", facts.title.clone()),
        (*b"IART", facts.call.clone()),
        (*b"IPRD", facts.radio.clone()),
        (*b"ICMT", facts.note.clone()),
        (*b"ICRD", date.unwrap_or_default()),
        (*KEYS, keys.join("; ")),
    ];
    let is_ours = |name: &[u8; 4]| ours.iter().any(|o| o.0 == *name);
    let mut list = b"INFO".to_vec();
    let kept = others.iter().filter(|o| !is_ours(&o.0));
    for (name, text) in ours.iter().chain(kept).filter(|t| !t.1.is_empty()) {
        put_chunk(&mut list, name, format!("{text}\0").as_bytes());
    }
    let mut chunk = Vec::new();
    put_chunk(&mut chunk, b"LIST", &list);
    chunk
}

/// The field of a bext chunk with this many bytes, which has only ASCII.
fn field(text: &str, length: usize) -> Vec<u8> {
    let plain = text
        .chars()
        .map(|c| if c.is_ascii() { c as u8 } else { b'?' });
    let mut bytes: Vec<u8> = plain.take(length).collect();
    bytes.resize(length, 0);
    bytes
}

fn description(facts: &Facts) -> Vec<u8> {
    let all = [facts.words(), facts.receiver.clone(), facts.note.clone()];
    let all: Vec<String> = all.into_iter().filter(|t| !t.is_empty()).collect();
    field(&all.join(", ").replace('\n', " "), 256)
}

/// What stands between the format and the sound of a new WAV file. It is always as long.
pub(crate) fn wav_head(facts: &Facts, rate: u32) -> Vec<u8> {
    let mut facts = facts.tidy();
    let start = facts.start.unwrap_or(UNIX_EPOCH);
    let time = iso(start);
    let of_day = start.duration_since(UNIX_EPOCH).unwrap_or_default();
    let of_day = of_day.as_secs() % 86_400;
    let mut bext = description(&facts);
    bext.extend(field(MAKER, 32));
    bext.extend(field(&facts.call, 32));
    bext.extend(field(&time[..10], 10));
    bext.extend(field(&time[11..19], 8));
    bext.extend((of_day * u64::from(rate)).to_le_bytes());
    bext.extend(1u16.to_le_bytes());
    bext.resize(602, 0);
    let mut head = Vec::new();
    put_chunk(&mut head, b"bext", &bext);
    let maker = [(*b"ISFT", MAKER.to_string())];
    let mut list = wav_list(&facts, &maker);
    // Only a very long note does not fit.
    while head.len() + list.len() + 8 > ROOM {
        let half = facts.note.chars().count() / 2;
        facts.note = facts.note.chars().take(half).collect();
        list = wav_list(&facts, &maker);
    }
    head.extend(list);
    let rest = ROOM - head.len() - 8;
    put_chunk(&mut head, b"JUNK", &vec![0; rest]);
    head
}

/// Into the room before the sound if it is there, and else behind it.
fn write_wav(file: &mut File, facts: &Facts) -> io::Result<()> {
    let all = chunks(file)?;
    let is_list = |file: &mut File, c: &Chunk| -> io::Result<bool> {
        Ok(&c.name == b"LIST" && c.length >= 4 && read_at(file, c.start, 4)? == b"INFO")
    };
    let sound = all.iter().position(|c| &c.name == b"data");
    let sound = sound.ok_or_else(|| broken("the WAV file has no sound"))?;
    let mut others = Vec::new();
    let mut lists = Vec::new();
    for chunk in &all {
        if is_list(file, chunk)? {
            lists.push(*chunk);
            let bytes = read_at(file, chunk.start + 4, chunk.length - 4)?;
            others.extend(info(&bytes));
        }
        if &chunk.name == b"bext" && chunk.length >= 256 {
            file.seek(SeekFrom::Start(chunk.start))?;
            file.write_all(&description(facts))?;
        }
    }
    let list = wav_list(facts, &others);
    let room = |c: &Chunk| c.length + c.length % 2 + 8;

    // The texts and the empty room behind them, before the sound.
    let front = all[..sound].iter().zip(all.iter().skip(1));
    let front = front
        .filter(|(a, b)| lists.contains(a) && &b.name == b"JUNK" && b.start < all[sound].start);
    if let Some((old, junk)) = front.last() {
        let (place, before) = (old.start - 8, room(old) + room(junk));
        if list.len() as u64 + 8 <= before {
            let mut bytes = list;
            let rest = before as usize - bytes.len() - 8;
            put_chunk(&mut bytes, b"JUNK", &vec![0; rest]);
            file.seek(SeekFrom::Start(place))?;
            file.write_all(&bytes)?;
            let others: Vec<Chunk> = lists.into_iter().filter(|l| l != old).collect();
            return forget(file, &others);
        }
    }

    let last = all[all.len() - 1];
    // What was behind the last part, if anything, belongs to the sound of a recording that was cut off.
    let size = file.seek(SeekFrom::End(0))?;
    let mut end = last.start + last.length;
    if &last.name == b"data" {
        let frame = all.iter().find(|c| &c.name == b"fmt " && c.length >= 14);
        let frame = match frame {
            Some(f) => read_at(file, f.start + 12, 1)?[0].into(),
            None => 1,
        };
        let length = size - last.start;
        let length = length - length % frame.max(1);
        end = last.start + length;
        let long = all.iter().find(|c| &c.name == b"ds64" && c.length >= 28);
        let is_long = read_at(file, 0, 4)? == b"RF64";
        match (u32::try_from(length), long.filter(|_| is_long)) {
            (_, Some(long)) => {
                file.seek(SeekFrom::Start(long.start + 8))?;
                file.write_all(&length.to_le_bytes())?;
            }
            (Ok(length), None) => {
                file.seek(SeekFrom::Start(last.start - 4))?;
                file.write_all(&length.to_le_bytes())?;
            }
            _ => return Err(broken("the WAV file is too long")),
        }
        file.set_len(end)?;
    } else if lists.contains(&last) {
        end = last.start - 8;
        lists.pop();
        file.set_len(end)?;
    }
    forget(file, &lists)?;
    file.seek(SeekFrom::Start(end))?;
    if !end.is_multiple_of(2) {
        file.write_all(&[0])?;
    }
    file.write_all(&list)?;
    let size = file.stream_position()?;
    file.set_len(size)?;
    if read_at(file, 0, 4)? == b"RF64" {
        let long = all.iter().find(|c| &c.name == b"ds64" && c.length >= 8);
        let long = long.ok_or_else(|| broken("the WAV file does not say its length"))?;
        file.seek(SeekFrom::Start(long.start))?;
        return file.write_all(&(size - 8).to_le_bytes());
    }
    let size = u32::try_from(size - 8).map_err(|_| broken("the WAV file is too long"))?;
    file.seek(SeekFrom::Start(4))?;
    file.write_all(&size.to_le_bytes())
}

/// Older texts that say something else become empty room.
fn forget(file: &mut File, lists: &[Chunk]) -> io::Result<()> {
    for list in lists {
        file.seek(SeekFrom::Start(list.start - 8))?;
        file.write_all(b"JUNK")?;
    }
    Ok(())
}

// Vorbis comments

/// The texts of FLAC and Opus files.
#[derive(Default)]
struct Comments {
    vendor: String,
    list: Vec<(String, String)>,
}

impl Comments {
    fn read(bytes: &[u8]) -> io::Result<Self> {
        let short = || broken("the texts in the file are broken");
        fn number(rest: &mut &[u8]) -> Option<usize> {
            let (four, after) = rest.split_first_chunk()?;
            *rest = after;
            Some(u32::from_le_bytes(*four) as usize)
        }
        fn text(rest: &mut &[u8]) -> Option<String> {
            let length = number(rest)?;
            let bytes = rest.get(..length)?;
            *rest = &rest[length..];
            Some(String::from_utf8_lossy(bytes).into_owned())
        }
        let mut rest = bytes;
        let vendor = text(&mut rest).ok_or_else(short)?;
        let count = number(&mut rest).ok_or_else(short)?;
        let mut list = Vec::new();
        for _ in 0..count {
            let comment = text(&mut rest).ok_or_else(short)?;
            if let Some((name, value)) = comment.split_once('=') {
                list.push((name.into(), value.into()));
            }
        }
        Ok(Self { vendor, list })
    }

    /// The bytes with these facts in place of the old ones.
    fn with(mut self, facts: &Facts) -> Vec<u8> {
        let ours = facts.pairs();
        let is_ours = |name: &str| {
            let known = |o: &(&str, String)| o.0.eq_ignore_ascii_case(name);
            ours.iter().any(known) || name.eq_ignore_ascii_case("COMMENT")
        };
        self.list.retain(|(name, _)| !is_ours(name));
        let ours = ours.into_iter().filter(|o| !o.1.is_empty());
        let all: Vec<String> = ours
            .map(|(name, value)| format!("{name}={value}"))
            .chain(self.list.iter().map(|(n, v)| format!("{n}={v}")))
            .collect();
        let vendor = match self.vendor.is_empty() {
            true => MAKER,
            false => &self.vendor,
        };
        let mut bytes = Vec::new();
        let mut put = |text: &str| {
            bytes.extend((text.len() as u32).to_le_bytes());
            bytes.extend(text.as_bytes());
        };
        put(vendor);
        let count = (all.len() as u32).to_le_bytes();
        let mut rest = Vec::new();
        for text in &all {
            rest.extend((text.len() as u32).to_le_bytes());
            rest.extend(text.as_bytes());
        }
        bytes.extend(count);
        bytes.extend(rest);
        bytes
    }
}

/// The blocks before the sound of a FLAC file, by kind, and where the sound begins.
#[allow(clippy::type_complexity)]
fn flac_blocks(file: &mut File) -> io::Result<(Vec<(u8, Vec<u8>)>, u64)> {
    let (mut blocks, mut at) = (Vec::new(), 4);
    loop {
        let head = read_at(file, at, 4)?;
        let length = u32::from_be_bytes([0, head[1], head[2], head[3]]);
        blocks.push((head[0] & 0x7f, read_at(file, at + 4, length.into())?));
        at += 4 + u64::from(length);
        if head[0] & 0x80 != 0 {
            return Ok((blocks, at));
        }
    }
}

fn flac_again(blocks: Vec<(u8, Vec<u8>)>, facts: &Facts, before: u64) -> io::Result<Vec<u8>> {
    let old = blocks.iter().find(|b| b.0 == 4);
    let old = old.map(|b| Comments::read(&b.1)).transpose()?;
    let comments = old.unwrap_or_default().with(facts);
    let kept = blocks.into_iter().filter(|b| b.0 != 1 && b.0 != 4);
    let mut bytes = b"fLaC".to_vec();
    let mut put = |kind: u8, content: &[u8]| {
        bytes.push(kind);
        bytes.extend(&(content.len() as u32).to_be_bytes()[1..]);
        bytes.extend(content);
    };
    for (kind, content) in kept {
        put(kind, &content);
    }
    put(4, &comments);
    // The last block is always empty room.
    let length = bytes.len() + 4;
    let whole = whole_length(length, before, 0);
    let rest = whole - length;
    bytes.push(0x81);
    bytes.extend(&(rest as u32).to_be_bytes()[1..]);
    bytes.resize(whole, 0);
    Ok(bytes)
}

/// The start of a new FLAC file, given the block about the sound.
pub(crate) fn flac_head(about: Vec<u8>, facts: &Facts) -> io::Result<Vec<u8>> {
    flac_again(vec![(0, about)], &facts.tidy(), 0)
}

// Opus

const TAGS: &[u8] = b"OpusTags";
/// More does not fit on one page.
const PAGE: usize = 255 * 255 - 1;

/// The page with the texts of an Opus file.
fn opus_comments(file: &mut File) -> io::Result<(ogg::Page, Comments)> {
    file.seek(SeekFrom::Start(0))?;
    let first = ogg::Page::read(file, 0)?.ok_or_else(|| broken("the file is empty"))?;
    if !first.body.starts_with(b"OpusHead") {
        return Err(broken("this kind of Ogg file cannot be used"));
    }
    let place = first.length();
    let page = ogg::Page::read(file, place)?.ok_or_else(|| broken("the file is cut off"))?;
    // Our own have all of them on one page, and most others too unless there is a picture.
    let one = page.lengths.iter().filter(|l| **l < 255).count() == 1
        && page.lengths.last().is_some_and(|l| *l < 255);
    let texts = page.body.strip_prefix(TAGS).filter(|_| one);
    let texts = texts.ok_or_else(|| broken("the texts of this Opus file cannot be read"))?;
    let comments = Comments::read(texts)?;
    Ok((page, comments))
}

fn opus_page(old: &ogg::Page, comments: Vec<u8>) -> io::Result<Vec<u8>> {
    let mut packet = [TAGS, &comments].concat();
    let whole = whole_length(packet.len(), old.body.len() as u64, 1);
    packet.resize(whole.min(PAGE).max(packet.len()), 0);
    if packet.len() > PAGE {
        return Err(broken("the texts are too long"));
    }
    Ok(ogg::page(
        old.flags,
        old.granule,
        old.serial,
        old.number,
        &[&packet],
    ))
}

/// The packet with the texts of a new Opus file.
pub(crate) fn opus_tags(facts: &Facts) -> Vec<u8> {
    let mut packet = [TAGS, &Comments::default().with(&facts.tidy())].concat();
    let length = (packet.len() + 1).max(ROOM);
    packet.resize(length, 0);
    packet
}

// ID3v2

struct Frame {
    name: [u8; 4],
    flags: [u8; 2],
    content: Vec<u8>,
}

struct Id3 {
    /// 3 or 4; the oldest kind is written again as 3.
    version: u8,
    frames: Vec<Frame>,
    /// Where the sound begins.
    end: u64,
}

fn synchsafe(bytes: [u8; 4]) -> u32 {
    bytes.iter().fold(0, |n, b| n << 7 | u32::from(b & 0x7f))
}

/// The other way round.
fn safe(n: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| (n >> shift & 0x7f) as u8)
}

/// Takes out the zeros that were put behind 0xff, so that no old player took it for sound.
fn plain(bytes: &[u8]) -> Vec<u8> {
    let mut last = 0;
    let keep = bytes.iter().copied().filter(|b| {
        let extra = last == 0xff && *b == 0;
        last = *b;
        !extra
    });
    keep.collect()
}

fn id3(file: &mut File) -> io::Result<Id3> {
    let none = Id3 {
        version: 3,
        frames: Vec::new(),
        end: 0,
    };
    let head = read_at(file, 0, 10)?;
    if !head.starts_with(b"ID3") {
        return Ok(none);
    }
    let (version, flags) = (head[3], head[5]);
    let length = synchsafe([head[6], head[7], head[8], head[9]]).into();
    let foot = if version == 4 && flags & 0x10 != 0 {
        10
    } else {
        0
    };
    let end = 10 + length + foot;
    let mut id3 = Id3 { end, ..none };
    if !(3..=4).contains(&version) {
        return Ok(id3);
    }
    id3.version = version;
    let mut bytes = read_at(file, 10, length)?;
    if version == 3 && flags & 0x80 != 0 {
        bytes = plain(&bytes);
    }
    let size = |b: [u8; 4]| match version {
        4 => synchsafe(b) as usize,
        _ => u32::from_be_bytes(b) as usize,
    };
    let mut rest = bytes.as_slice();
    if flags & 0x40 != 0
        && let Some(four) = rest.first_chunk()
    {
        // The older kind does not count its own four bytes.
        let long = size(*four) + if version == 3 { 4 } else { 0 };
        rest = rest.get(long..).unwrap_or(&[]);
    }
    while let Some(([a, b, c, d, w, x, y, z, f, g], after)) = rest.split_first_chunk() {
        let name = [*a, *b, *c, *d];
        let length = size([*w, *x, *y, *z]);
        let Some(content) = after.get(..length).filter(|_| name[0] != 0) else {
            break;
        };
        rest = &after[length..];
        let (mut flags, mut content) = ([*f, *g], content.to_vec());
        if version == 4 && flags[1] & 2 != 0 {
            content = plain(&content);
            flags[1] &= !2;
        }
        id3.frames.push(Frame {
            name,
            flags,
            content,
        });
    }
    Ok(id3)
}

/// Splits off a text that ends with a zero, or goes to the end.
fn text_in(encoding: u8, bytes: &[u8]) -> (String, &[u8]) {
    if encoding == 1 || encoding == 2 {
        let (pairs, _) = bytes.as_chunks::<2>();
        let end = pairs.iter().position(|p| *p == [0, 0]);
        let rest = end.map_or(&[][..], |e| &bytes[e * 2 + 2..]);
        let pairs = &pairs[..end.unwrap_or(pairs.len())];
        let (little, pairs) = match pairs {
            [[0xff, 0xfe], rest @ ..] => (true, rest),
            [[0xfe, 0xff], rest @ ..] => (false, rest),
            all => (encoding == 1, all),
        };
        let units: Vec<u16> = pairs
            .iter()
            .map(|p| match little {
                true => u16::from_le_bytes(*p),
                false => u16::from_be_bytes(*p),
            })
            .collect();
        return (String::from_utf16_lossy(&units), rest);
    }
    let end = bytes.iter().position(|b| *b == 0);
    let rest = end.map_or(&[][..], |e| &bytes[e + 1..]);
    let bytes = &bytes[..end.unwrap_or(bytes.len())];
    let text = match encoding {
        3 => String::from_utf8_lossy(bytes).into_owned(),
        _ => bytes.iter().map(|b| *b as char).collect(),
    };
    (text, rest)
}

impl Frame {
    /// UTF-16, because the older kind has no other way for all letters.
    fn new(name: &[u8; 4], before: &[u8], texts: &[&str]) -> Self {
        let mut content = vec![1];
        content.extend(before);
        for (i, text) in texts.iter().enumerate() {
            if i > 0 {
                content.extend([0, 0]);
            }
            content.extend([0xff, 0xfe]);
            content.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        }
        Self {
            name: *name,
            flags: [0; 2],
            content,
        }
    }

    /// Whether it is packed or secret, which nothing here can read.
    fn is_closed(&self, version: u8) -> bool {
        self.flags[1] & if version == 4 { 0x0f } else { 0xe0 } != 0
    }

    /// What it says, with the name it gives itself if it has one.
    fn read(&self) -> Option<(String, String)> {
        let (encoding, rest) = self.content.split_first()?;
        match &self.name {
            b"TXXX" => {
                let (name, rest) = text_in(*encoding, rest);
                Some((name, text_in(*encoding, rest).0))
            }
            b"COMM" => {
                let (name, rest) = text_in(*encoding, rest.get(3..)?);
                Some((name, text_in(*encoding, rest).0))
            }
            _ => Some((String::new(), text_in(*encoding, rest).0)),
        }
    }

    fn tell(&self, facts: &mut Facts) {
        let Some((name, text)) = self.read() else {
            return;
        };
        match &self.name {
            b"TIT2" => facts.take("TITLE", &text),
            b"TPE1" => facts.take("ARTIST", &text),
            b"TALB" => facts.take("ALBUM", &text),
            b"COMM" if name.is_empty() => facts.take("DESCRIPTION", &text),
            b"TDRC" => facts.take("DATE", &text),
            b"TXXX" if OWN.contains(&name.as_str()) => facts.take(&name, &text),
            _ => {}
        }
    }

    /// Whether [`Id3::with`] writes it anew.
    fn is_ours(&self) -> bool {
        match &self.name {
            b"TIT2" | b"TPE1" | b"TALB" | b"TDRC" | b"TYER" | b"TDAT" | b"TIME" => true,
            b"COMM" => self.read().is_some_and(|r| r.0.is_empty()),
            b"TXXX" => self.read().is_some_and(|r| OWN.contains(&r.0.as_str())),
            _ => false,
        }
    }
}

/// What has no frame in ID3, or none that every version has.
const OWN: [&str; 4] = ["DATE", "FREQUENCY", "MODE", "RECEIVER"];

impl Id3 {
    fn with(mut self, facts: &Facts, before: u64) -> io::Result<Vec<u8>> {
        let version = self.version;
        self.frames
            .retain(|f| !f.is_ours() && !f.is_closed(version));
        let pairs = facts.pairs();
        let mut frames = Vec::new();
        for (name, text) in pairs.iter().filter(|p| !p.1.is_empty()) {
            frames.push(match *name {
                "TITLE" => Frame::new(b"TIT2", &[], &[text]),
                "ARTIST" => Frame::new(b"TPE1", &[], &[text]),
                "ALBUM" => Frame::new(b"TALB", &[], &[text]),
                "DESCRIPTION" => Frame::new(b"COMM", b"eng", &["", text]),
                name => Frame::new(b"TXXX", &[], &[name, text]),
            });
        }
        if let Some(time) = facts.start.map(iso) {
            // Day and month, and the time without the seconds, each with four digits.
            if version == 4 {
                frames.push(Frame::new(b"TDRC", &[], &[&time[..19]]));
            } else {
                let day = format!("{}{}", &time[8..10], &time[5..7]);
                let hour = format!("{}{}", &time[11..13], &time[14..16]);
                frames.push(Frame::new(b"TYER", &[], &[&time[..4]]));
                frames.push(Frame::new(b"TDAT", &[], &[&day]));
                frames.push(Frame::new(b"TIME", &[], &[&hour]));
            }
        }
        frames.append(&mut self.frames);
        let mut bytes = vec![b'I', b'D', b'3', version, 0, 0, 0, 0, 0, 0];
        for frame in &frames {
            bytes.extend(frame.name);
            let length = frame.content.len();
            bytes.extend(match version {
                4 => safe(length),
                _ => (length as u32).to_be_bytes(),
            });
            bytes.extend(frame.flags);
            bytes.extend(&frame.content);
        }
        let whole = whole_length(bytes.len(), before, 0);
        bytes.resize(whole, 0);
        if whole - 10 >= 1 << 28 {
            return Err(broken("the texts are too long"));
        }
        bytes[6..10].copy_from_slice(&safe(whole - 10));
        Ok(bytes)
    }
}

/// The start of a new MP3 file.
pub(crate) fn mp3_head(facts: &Facts) -> io::Result<Vec<u8>> {
    let empty = Id3 {
        version: 3,
        frames: Vec::new(),
        end: 0,
    };
    empty.with(&facts.tidy(), 0)
}
