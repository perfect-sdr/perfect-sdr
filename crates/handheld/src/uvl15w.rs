// SPDX-License-Identifier: MPL-2.0

//! TYT UVL-15W: 1000 channels, counted from 0, in frames in which every byte is shifted.
//!
//! A frame begins with four bytes and the kind of message and ends with 0xfd. What it brings has a sum behind
//! it, and every byte of both is raised by 0x80; the few that would look like the frame itself are sent as two.
//! The radio is opened either to be read or to be written and restarts when that ends, so a change takes three
//! talks: reading, writing all of it, and reading again.
//!
//! A channel has 48 bytes. Whether it is in use is a bit elsewhere, and so is whether it is scanned. Groups of
//! channels are lists of numbers and one word of bits for each channel; a channel that goes is taken out of
//! them. Newer radios have those lists at other places, and a mark in the memory says which it is.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::channel::{CODES, Channel, Power, TONES, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;

/// Where the memory is in the radio.
pub(crate) const FIRST: usize = 0x8000;
pub(crate) const SIZE: usize = 0x19000;
pub(crate) const PIECE: usize = 0x800;
pub(crate) const BLOCK: usize = 0x200;
pub(crate) const BEGINS: &[u8; 4] = &[0xfe, 0xfe, 0xee, 0xef];
/// How the radio begins its own.
pub(crate) const ANSWERS: &[u8; 2] = &[0xef, 0xee];
pub(crate) const ENDS: u8 = 0xfd;
pub(crate) const SHIFT: u8 = 0x80;
/// Stands in front of a byte that would be above 0xf9 after the shift, which then keeps only its lower half.
pub(crate) const TWO: u8 = 0xff;
pub(crate) const NAME: &[u8] = b"UVL-15W";
pub(crate) const ASKS: u8 = 0xe0;
pub(crate) const SAYS: u8 = 0xe1;
pub(crate) const READING: u8 = 0xe2;
pub(crate) const WRITING: u8 = 0xe3;
pub(crate) const BRINGS: u8 = 0xe4;
pub(crate) const DONE: u8 = 0xe5;
pub(crate) const WANTS: u8 = 0xe6;
pub(crate) const WRONG: u8 = 0xee;
pub(crate) const READS: &[u8] = b"READ START OK";
pub(crate) const WRITES: &[u8] = b"WRITE START OK";
pub(crate) const TOOK: &[u8] = b"WF OK";
pub(crate) const READ: &[u8] = b"Read Complete";
pub(crate) const WRITTEN: &[u8] = b"Write Complete";
/// In what it says about itself: whether a password keeps it from being read, and from being written.
pub(crate) const READ_LOCK: usize = 10;
pub(crate) const WRITE_LOCK: usize = 11;
const PATIENCE: Duration = Duration::from_secs(5);
const SHORT: Duration = Duration::from_secs(2);
/// It restarts after each talk, and that takes a while.
const RESTART: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 20 });
const KNOCK: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 500 });
const TRIES: usize = 3;

const COUNT: usize = 1000;
const ROW: usize = 48;
const RECEIVE: Range<usize> = 0..4;
const SEND: Range<usize> = 4..8;
const LETTERS: Range<usize> = 8..32;
const FAR: Range<usize> = 32..36;
/// The step in the upper half, and in the lowest two bits where it sends.
const WAY: usize = 36;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const ELSEWHERE: u8 = 3;
const TWELVE_AND_A_HALF: u8 = 0x60;
const MODE: usize = 37;
const ONLY_HEARS: u8 = 0x20;
const POWER: u8 = 0x18;
const KIND: u8 = 0x07;
const NARROW: u8 = 1;
/// With amplitude, as aircraft are heard.
const AM: u8 = 2;
/// What kind of tone is sent in the upper three bits, then when the squelch opens.
const SENT_KIND: usize = 38;
const SQUELCH: u8 = 0x1c;
const BY_TONE: u8 = 0x04;
/// Whether codes are turned, the sent one above the heard one, then the kind of tone that is heard.
const HEARD_KIND: usize = 39;
const SENT_TURNED: u8 = 0x10;
const HEARD_TURNED: u8 = 0x08;
const SENT: usize = 40;
const HEARD: usize = 41;
const A_TONE: u8 = 1;
const A_CODE: u8 = 2;
const DEFAULT_FAR: u32 = 600_000;
/// One bit for each channel, the lowest first: whether it is in use.
const USED: usize = 0xd000;
/// Two bits for each channel: 0 scanned, 1 left out, 3 not in use.
const SCANNED: usize = 0xd080;
const LEFT_OUT: u8 = 1;
const UNUSED: u8 = 3;
const IN_A_GROUP: usize = 128;
const NOBODY: u16 = 0xffff;
const AIR: Range<u32> = 108_000_000..136_000_000;

/// Where the groups are. Two kinds of them: those the radio shows together, and those it scans.
struct Groups {
    mark: (usize, &'static [u8]),
    count: usize,
    members: [usize; 2],
    /// A word of bits for each channel, a bit less for each group it is in.
    of_channel: [usize; 2],
    /// Bytes of such a word, the lowest first.
    word: usize,
    /// Whether the numbers in the lists have their lower byte first.
    is_low_first: bool,
}

const OLDER: Groups = Groups {
    mark: (0x13b00, b"EDG1\x01"),
    count: 16,
    members: [0x10000, 0x11000],
    of_channel: [0x12000, 0x12800],
    word: 2,
    is_low_first: true,
};
const NEWER: Groups = Groups {
    mark: (0x16b00, b"EDG1\x02"),
    count: 32,
    members: [0x10000, 0x12000],
    of_channel: [0x14000, 0x15000],
    word: 4,
    is_low_first: false,
};

/// Which of the two it is. `None` if the memory has an order that is not known here.
fn groups(memory: &[u8]) -> Option<&'static Groups> {
    let has = |groups: &Groups| memory[groups.mark.0..].starts_with(groups.mark.1);
    match (has(&OLDER), has(&NEWER)) {
        (true, _) => Some(&OLDER),
        (_, true) => Some(&NEWER),
        // A radio that was never written has nothing there.
        _ if memory[OLDER.mark.0..].starts_with(&[0xff; 5]) => Some(&OLDER),
        _ => None,
    }
}

pub(crate) const UNKNOWN: &str = "The memory of this radio has an order that is not known here yet";

pub(crate) const UVL15W: Facts = Facts {
    maker: "TYT",
    model: "UVL-15W",
    numbers: 0..COUNT,
    letters: 16,
    bands: &[(108_000_000, 174_000_000), (400_000_000, 520_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 115_200,
    piece: PIECE,
    block: BLOCK,
    layout: &Rows,
    speech: Speech::Shifted,
    has_middle: true,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

/// An empty memory as a newer radio has it.
pub(crate) fn emptied(memory: &mut [u8]) {
    memory.fill(0xff);
    memory[..COUNT * ROW].fill(0);
    memory[USED..USED + 0x80].fill(0);
    memory[NEWER.mark.0..][..5].copy_from_slice(NEWER.mark.1);
}

/// The codes it has, in its order.
fn codes() -> impl Iterator<Item = u16> {
    CODES.iter().copied().filter(|code| *code != 645)
}

fn tone(kind: u8, place: u8, is_turned: bool) -> Tone {
    let place = usize::from(place);
    match kind {
        1 | 3 => TONES.get(place).map_or(Tone::None, |t| Tone::Ctcss(*t)),
        2 | 4 => codes()
            .nth(place)
            .map_or(Tone::None, |c| Tone::Dcs(c, is_turned)),
        _ => Tone::None,
    }
}

/// The kind of a tone and its place in the list.
fn kind_and_place(tone: Tone) -> (u8, u8) {
    match tone {
        Tone::None => (0, 0),
        Tone::Ctcss(tone) => (
            A_TONE,
            TONES.iter().position(|t| *t == tone).unwrap_or(0) as u8,
        ),
        Tone::Dcs(code, _) => (A_CODE, codes().position(|c| c == code).unwrap_or(0) as u8),
    }
}

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        number * ROW..(number + 1) * ROW
    }

    fn is_used(memory: &[u8], number: usize) -> bool {
        memory[USED + number / 8] >> (number % 8) & 1 == 1
    }

    fn mark(memory: &mut [u8], number: usize, scanned: u8) {
        let shift = 2 * (number % 4);
        let flags = &mut memory[SCANNED + number / 4];
        *flags = *flags & !(3 << shift) | scanned << shift;
    }

    /// Takes a channel out of every group.
    fn leave(memory: &mut [u8], number: usize) {
        let Some(groups) = groups(memory) else { return };
        for kind in 0..2 {
            let word = groups.of_channel[kind] + number * groups.word;
            memory[word..word + groups.word].fill(0xff);
            for group in 0..groups.count {
                let list = groups.members[kind] + group * IN_A_GROUP * 2;
                let read = |pair: &[u8]| match groups.is_low_first {
                    true => u16::from_le_bytes([pair[0], pair[1]]),
                    false => u16::from_be_bytes([pair[0], pair[1]]),
                };
                let members = memory[list..list + IN_A_GROUP * 2].chunks(2).map(read);
                let members: Vec<u16> = members.filter(|m| usize::from(*m) < COUNT).collect();
                if !members.contains(&(number as u16)) {
                    continue;
                }
                let stay = members.iter().filter(|m| usize::from(**m) != number);
                let stay = stay.copied().chain(std::iter::repeat(NOBODY));
                for (place, member) in stay.take(IN_A_GROUP).enumerate() {
                    let bytes = match groups.is_low_first {
                        true => member.to_le_bytes(),
                        false => member.to_be_bytes(),
                    };
                    memory[list + place * 2..][..2].copy_from_slice(&bytes);
                }
            }
        }
    }
}

impl Layout for Rows {
    /// Lists of groups change with a channel, so no place belongs to one channel alone.
    fn places(&self, _: usize) -> Vec<Range<usize>> {
        Vec::new()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[Self::row(number)];
        let name = &row[LETTERS];
        let name = &name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())];
        let name = match name.first() {
            Some(0xff) => String::new(),
            _ => String::from_utf8_lossy(name).trim_end().to_string(),
        };
        let number_at = |place: Range<usize>| row[place].try_into().map(u32::from_be_bytes).ok();
        let (receive, sends, far) = (number_at(RECEIVE)?, number_at(SEND)?, number_at(FAR)?);
        let send = match row[WAY] & 3 {
            _ if row[MODE] & ONLY_HEARS != 0 => None,
            BELOW => Some(receive.checked_sub(far)?),
            ABOVE => Some(receive.checked_add(far)?),
            _ => Some(sends),
        };
        let heard_by_tone = matches!((row[SENT_KIND] & SQUELCH) >> 2, 1 | 3 | 4);
        let scanned = memory[SCANNED + number / 4] >> (2 * (number % 4)) & 3;
        Some(Channel {
            name,
            receive,
            send,
            receive_tone: match heard_by_tone {
                true => tone(
                    row[HEARD_KIND] & 7,
                    row[HEARD],
                    row[HEARD_KIND] & HEARD_TURNED != 0,
                ),
                false => Tone::None,
            },
            send_tone: tone(
                row[SENT_KIND] >> 5,
                row[SENT],
                row[HEARD_KIND] & SENT_TURNED != 0,
            ),
            power: match (row[MODE] & POWER) >> 3 {
                0 => Power::Low,
                1 => Power::Middle,
                _ => Power::High,
            },
            wide: row[MODE] & NARROW == 0,
            scan: scanned == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let was_used = Self::is_used(memory, number);
        let Some(channel) = channel else {
            memory[USED + number / 8] &= !(1 << (number % 8));
            memory[Self::row(number)].fill(0);
            Self::mark(memory, number, UNUSED);
            Self::leave(memory, number);
            return;
        };
        if !was_used {
            Self::leave(memory, number);
        }
        memory[USED + number / 8] |= 1 << (number % 8);
        Self::mark(memory, number, if channel.scan { 0 } else { LEFT_OUT });
        let row = &mut memory[Self::row(number)];
        if !was_used {
            row.fill(0);
            row[WAY] = TWELVE_AND_A_HALF;
            row[FAR].copy_from_slice(&DEFAULT_FAR.to_be_bytes());
        }
        row[LETTERS].fill(0);
        let name = channel.name.as_bytes();
        let letters = name.len().min(LETTERS.len());
        row[LETTERS.start..LETTERS.start + letters].copy_from_slice(&name[..letters]);
        row[RECEIVE].copy_from_slice(&channel.receive.to_be_bytes());
        let send = channel.send.unwrap_or(channel.receive);
        row[SEND].copy_from_slice(&send.to_be_bytes());
        let way = match send {
            send if send < channel.receive => BELOW,
            send if send > channel.receive => ABOVE,
            _ => 0,
        };
        if way != 0 {
            row[FAR].copy_from_slice(&send.abs_diff(channel.receive).to_be_bytes());
        }
        row[WAY] = row[WAY] & !ELSEWHERE | way;
        let only_hears = if channel.send.is_none() {
            ONLY_HEARS
        } else {
            0
        };
        let power = match channel.power {
            Power::Low => 0,
            Power::Middle => 1,
            Power::High => 2,
        };
        let air = if AIR.contains(&channel.receive) {
            AM
        } else {
            0
        };
        let narrow = if channel.wide { 0 } else { NARROW };
        row[MODE] =
            row[MODE] & !(ONLY_HEARS | POWER | KIND) | only_hears | power << 3 | air | narrow;
        let (sent_kind, sent) = kind_and_place(channel.send_tone);
        let (heard_kind, heard) = kind_and_place(channel.receive_tone);
        let has_tone = sent_kind != 0 || heard_kind != 0;
        let by_tone = matches!((row[SENT_KIND] & SQUELCH) >> 2, 1 | 3 | 4);
        // It only sends its tone when its squelch goes by tone as well.
        let squelch = match (has_tone, by_tone) {
            (true, false) => BY_TONE,
            (false, true) => 0,
            _ => row[SENT_KIND] & SQUELCH,
        };
        row[SENT_KIND] = row[SENT_KIND] & 3 | sent_kind << 5 | squelch;
        let sent_turned = matches!(channel.send_tone, Tone::Dcs(_, true));
        let heard_turned = matches!(channel.receive_tone, Tone::Dcs(_, true));
        let sent_turned = if sent_turned { SENT_TURNED } else { 0 };
        let heard_turned = if heard_turned { HEARD_TURNED } else { 0 };
        let turned = sent_turned | heard_turned;
        row[HEARD_KIND] = row[HEARD_KIND] & !(SENT_TURNED | HEARD_TURNED | 7) | turned | heard_kind;
        row[SENT] = sent;
        row[HEARD] = heard;
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        !Self::is_used(memory, number)
    }

    fn knows(&self, tone: Tone) -> bool {
        match tone {
            Tone::Dcs(code, _) => codes().any(|c| c == code),
            _ => true,
        }
    }

    fn allows(&self, memory: &[u8], _: usize, _: &Channel) -> Result<(), String> {
        groups(memory).map(|_| ()).ok_or(UNKNOWN.into())
    }
}

/// A frame from here.
pub(crate) fn frame(kind: u8, brings: &[u8]) -> Vec<u8> {
    let mut frame = [&BEGINS[..], &[kind]].concat();
    let sum = brings.iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
    frame.extend(shifted(&[brings, &[sum.wrapping_neg()]].concat()));
    frame.push(ENDS);
    frame
}

/// A frame from the radio.
pub(crate) fn answer(kind: u8, brings: &[u8]) -> Vec<u8> {
    let mut frame = frame(kind, brings);
    frame.splice(..BEGINS.len(), [0xfe, 0xfe, ANSWERS[0], ANSWERS[1]]);
    frame
}

pub(crate) fn shifted(bytes: &[u8]) -> Vec<u8> {
    let mut shifted = Vec::with_capacity(bytes.len());
    for byte in bytes {
        match byte.wrapping_add(SHIFT) {
            high if high > 0xf9 => shifted.extend([TWO, high & 0x0f]),
            other => shifted.push(other),
        }
    }
    shifted
}

/// What a frame brought, without its sum. `None` if it is broken.
pub(crate) fn brought(shifted: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(shifted.len());
    let mut rest = shifted.iter();
    while let Some(byte) = rest.next() {
        bytes.push(match *byte {
            TWO => (0xf0 | *rest.next()?).wrapping_add(SHIFT),
            other => other.wrapping_add(SHIFT),
        });
    }
    let sum = bytes.iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
    bytes.pop()?;
    (sum == 0).then_some(bytes)
}

/// Where a piece is in the radio and how long it is.
pub(crate) fn place(address: usize, count: usize) -> [u8; 6] {
    let at = ((FIRST + address) as u32).to_be_bytes();
    let count = (count as u16).to_be_bytes();
    [at[0], at[1], at[2], at[3], count[0], count[1]]
}

/// From where to where everything is, the last byte counted in. A byte more and the radio may empty what
/// lies behind its memory.
pub(crate) fn all() -> [u8; 8] {
    let from = (FIRST as u32).to_be_bytes();
    let to = ((FIRST + SIZE - 1) as u32).to_be_bytes();
    [from, to].concat().try_into().unwrap()
}

#[derive(PartialEq, Clone, Copy)]
enum Open {
    Not,
    Reads,
    Writes,
}

pub(crate) struct Talk {
    open: Open,
    /// What it says about itself.
    said: Vec<u8>,
    /// Where the marks of the two orders of the memory are, as they were read.
    marks: [Option<Vec<u8>>; 2],
}

enum Heard {
    Frame(u8, Vec<u8>),
    Broken,
    Nothing,
}

impl Talk {
    pub(crate) fn new() -> Self {
        Self {
            open: Open::Not,
            said: Vec::new(),
            marks: [None, None],
        }
    }

    fn hears(port: &mut Port, patience: Duration) -> Result<Heard, String> {
        let end = Instant::now() + patience;
        // Whatever comes before a frame is noise.
        loop {
            match port.byte(patience)? {
                Some(0xfe) => break,
                Some(_) if Instant::now() < end => {}
                Some(_) => return Ok(Heard::Broken),
                None => return Ok(Heard::Nothing),
            }
        }
        let mut frame = Vec::new();
        // The longest one has every byte twice.
        for _ in 0..2 * (PIECE + 8) + 64 {
            match port.byte(patience)? {
                Some(ENDS) => {
                    let begins = frame.iter().position(|b| *b != 0xfe).unwrap_or(0);
                    let frame = &frame[begins..];
                    let Some((kind, rest)) =
                        frame.strip_prefix(ANSWERS).and_then(|f| f.split_first())
                    else {
                        return Ok(Heard::Broken);
                    };
                    return Ok(brought(rest).map_or(Heard::Broken, |b| Heard::Frame(*kind, b)));
                }
                Some(byte) => frame.push(byte),
                None => return Ok(Heard::Broken),
            }
        }
        Ok(Heard::Broken)
    }

    /// Says something and returns the answer. `None` if the radio is silent.
    fn asks(
        port: &mut Port,
        kind: u8,
        brings: &[u8],
        patience: Duration,
    ) -> Result<Option<(u8, Vec<u8>)>, String> {
        let mut problem = String::from("The radio answers with something that makes no sense");
        for _ in 0..TRIES {
            port.send(&frame(kind, brings))?;
            match Self::hears(port, patience)? {
                Heard::Nothing => return Ok(None),
                Heard::Broken => {}
                Heard::Frame(WRONG, why) => {
                    let why = String::from_utf8_lossy(&why).into_owned();
                    // It did not understand, so once more.
                    if !why.contains("Lrc") && !why.contains("Frame") {
                        return Err(format!("The radio refuses: {why}"));
                    }
                    problem = format!("The radio refuses: {why}");
                }
                Heard::Frame(kind, brought) => return Ok(Some((kind, brought))),
            }
        }
        Err(problem)
    }

    fn knocks(&mut self, port: &mut Port) -> Result<bool, String> {
        port.clear()?;
        let Some((kind, said)) = Self::asks(port, ASKS, NAME, SHORT)? else {
            return Ok(false);
        };
        if kind != SAYS || !said.starts_with(NAME) {
            return Err("This is another radio than the one that was chosen".into());
        }
        self.said = said;
        Ok(true)
    }

    /// Ends what is open and waits until the radio is there again.
    fn closes(&mut self, port: &mut Port) -> Result<(), String> {
        let word = match std::mem::replace(&mut self.open, Open::Not) {
            Open::Not => return Ok(()),
            Open::Reads => READ,
            Open::Writes => WRITTEN,
        };
        // It restarts now, and whether it still answers does not matter.
        port.send(&frame(DONE, word))?;
        let _ = Self::hears(port, SHORT)?;
        let end = Instant::now() + RESTART;
        while Instant::now() < end {
            port.rest(KNOCK);
            if self.knocks(port)? {
                return Ok(());
            }
        }
        Err("The radio did not come back after it restarted".into())
    }

    fn opens(&mut self, port: &mut Port, how: Open) -> Result<(), String> {
        if self.open == how {
            return Ok(());
        }
        self.closes(port)?;
        let (lock, kind, yes) = match how {
            Open::Writes => (WRITE_LOCK, WRITING, WRITES),
            _ => (READ_LOCK, READING, READS),
        };
        if self.said.get(lock).is_some_and(|lock| *lock != 0) {
            return Err(
                "The radio is locked with a password. Take it off on the radio itself".into(),
            );
        }
        let (_, said) = Self::asks(port, kind, &all(), SHORT)?.ok_or(SILENT)?;
        if !said.windows(yes.len()).any(|w| w == yes) {
            return Err("The radio does not let itself be programmed".into());
        }
        self.open = how;
        Ok(())
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.open = Open::Not;
        for _ in 0..TRIES {
            if self.knocks(port)? {
                return Ok(NAME.to_vec());
            }
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        self.opens(port, Open::Reads)?;
        let asked = place(address, count);
        let silent = || format!("The radio went silent at {address:05X}");
        let (kind, piece) = Self::asks(port, WANTS, &asked, PATIENCE)?.ok_or_else(silent)?;
        if kind != BRINGS || !piece.starts_with(&asked) || piece.len() != asked.len() + count {
            return Err(format!(
                "The radio does not give what it has at {address:05X}"
            ));
        }
        let piece = piece[asked.len()..].to_vec();
        for (mark, groups) in self.marks.iter_mut().zip([&OLDER, &NEWER]) {
            let at = groups.mark.0;
            if (address..address + count).contains(&at) {
                *mark = Some(piece[at - address..][..groups.mark.1.len()].to_vec());
            }
        }
        if address + count == SIZE
            && let [Some(older), Some(newer)] = &self.marks
        {
            let is_known = older == OLDER.mark.1 || newer == NEWER.mark.1 || older == &[0xff; 5];
            if !is_known {
                return Err(UNKNOWN.into());
            }
        }
        Ok(piece)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        self.opens(port, Open::Writes)?;
        let head = place(address, row.len());
        let silent = || format!("The radio went silent at {address:05X}");
        let (_, said) =
            Self::asks(port, BRINGS, &[&head[..], row].concat(), PATIENCE)?.ok_or_else(silent)?;
        match said
            .strip_prefix(TOOK)
            .is_some_and(|rest| rest.starts_with(&head))
        {
            true => Ok(()),
            false => Err(format!(
                "The radio refused what was written at {address:05X}"
            )),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        let word = match std::mem::replace(&mut self.open, Open::Not) {
            Open::Not => return Ok(()),
            Open::Reads => READ,
            Open::Writes => WRITTEN,
        };
        port.send(&frame(DONE, word))?;
        let _ = Self::hears(port, SHORT)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel() -> Channel {
        Channel {
            name: "Db0xy".into(),
            receive: 145_750_000,
            send: Some(145_150_000),
            receive_tone: Tone::Dcs(754, true),
            send_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: false,
            scan: false,
        }
    }

    #[test]
    fn a_channel_and_its_bits() {
        let mut memory = vec![0; SIZE];
        emptied(&mut memory);
        let channel = channel();
        Rows.write(&mut memory, 9, Some(&channel));
        let row = &memory[9 * ROW..10 * ROW];
        assert_eq!(row[..8], [0x08, 0xaf, 0xf7, 0xf0, 0x08, 0xa6, 0xd0, 0x30]);
        assert_eq!(row[8..14], *b"Db0xy\0");
        assert_eq!(
            row[32..42],
            [0, 0x09, 0x27, 0xc0, 0x61, 0x09, 0x24, 0x0a, 8, 103]
        );
        assert_eq!(memory[USED + 1], 2);
        assert_eq!(memory[SCANNED + 2], 0xf7);
        assert_eq!(Rows.channel(&memory, 9), Some(channel));
        assert_eq!(Rows.channel(&memory, 8), None);
    }

    #[test]
    fn a_channel_that_goes_leaves_its_groups() {
        let mut memory = vec![0; SIZE];
        emptied(&mut memory);
        Rows.write(&mut memory, 2, Some(&channel()));
        // It is the second one of the first group, and the first one of the third group that is scanned.
        memory[0x10000..0x10006].copy_from_slice(&[0, 0, 0, 2, 0, 5]);
        memory[0x14008..0x1400c].copy_from_slice(&[0xfe, 0xff, 0xff, 0xff]);
        memory[0x12200..0x12202].copy_from_slice(&[0, 2]);
        memory[0x15008] = 0xfb;
        Rows.write(&mut memory, 2, None);
        assert_eq!(memory[0x10000..0x10006], [0, 0, 0, 5, 0xff, 0xff]);
        assert_eq!(memory[0x14008..0x1400c], [0xff; 4]);
        assert_eq!(memory[0x12200..0x12202], [0xff; 2]);
        assert_eq!(memory[0x15008], 0xff);
        assert_eq!(memory[SCANNED], 0xff);
        assert!(Rows.is_free(&memory, 2));

        // An older radio has shorter words and the numbers the other way round.
        memory[NEWER.mark.0..][..5].fill(0xff);
        memory[OLDER.mark.0..][..5].copy_from_slice(OLDER.mark.1);
        Rows.write(&mut memory, 3, Some(&channel()));
        memory[0x11000..0x11004].copy_from_slice(&[3, 0, 1, 0]);
        memory[0x12806] = 0xfe;
        Rows.write(&mut memory, 3, None);
        assert_eq!(memory[0x11000..0x11004], [1, 0, 0xff, 0xff]);
        assert_eq!(memory[0x12806], 0xff);
        memory[OLDER.mark.0] = 0;
        assert_eq!(Rows.allows(&memory, 1, &channel()), Err(UNKNOWN.into()));
    }

    #[test]
    fn a_frame_and_its_shifted_bytes() {
        let asked = frame(WANTS, &place(0, PIECE));
        assert_eq!(asked[..5], [0xfe, 0xfe, 0xee, 0xef, 0xe6]);
        // 00 00 80 00 08 00 and their sum 78.
        assert_eq!(asked[5..], [0x80, 0x80, 0x00, 0x80, 0x88, 0x80, 0xf8, 0xfd]);
        assert_eq!(shifted(&[0x7a, 0x7f, 0x79]), [0xff, 0x0a, 0xff, 0x0f, 0xf9]);
        assert_eq!(
            brought(&asked[5..asked.len() - 1]),
            Some(place(0, PIECE).to_vec())
        );
        assert_eq!(
            brought(&[0xff, 0x0a, 0xff, 0x0f, 0xf9, 0x0e]),
            Some(vec![0x7a, 0x7f, 0x79])
        );
        assert_eq!(brought(&[0x81, 0x80]), None);
        assert_eq!(all(), [0, 0, 0x80, 0, 0, 0x02, 0x0f, 0xff]);
    }
}
