// SPDX-License-Identifier: MPL-2.0

//! Retevis HA1UV and HA2: 1024 channels, asked for one part of its memory after the other.
//!
//! Every part has a number of its own and comes in packets of up to 1024 bytes. A packet begins with four
//! letters, says how long it is, which part and which packet of how many it brings, and ends with a sum over
//! all of it. Here the parts stand at the places that the files of other programs have for them.
//!
//! A channel has 40 bytes. Which rows are in use is a list of their numbers in front of them. In the HA1UV the
//! first three rows are what the radio is tuned to without a channel. Lists of channels for scanning and for an alarm
//! are read but never written.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;

/// How every packet begins.
pub(crate) const BEGINS: &[u8; 12] = b"RDTP\x01\0\0\0\0\0\0\0";
pub(crate) const ENDS: u8 = 0xff;
/// In front of what a packet brings: the letters, the length, the part, what is done, which packet, of how many.
pub(crate) const HEAD: usize = 20;
/// The length counts from the part on.
pub(crate) const COUNTED: usize = 6;
pub(crate) const PACKET: usize = 1024;
pub(crate) const WRITES: u8 = 0;
/// In an answer: it is so.
pub(crate) const YES: u8 = 1;
pub(crate) const READS: u8 = 2;
pub(crate) const HELLO: u8 = 0;
pub(crate) const LEAVES: u8 = 111;
/// The name it is greeted with, with a space behind it, filled up to this.
pub(crate) const NAME_SENT: usize = 41;
/// The first byte of the answer to the greeting, if the radio wants a password.
pub(crate) const LOCKED: u8 = 1;
const PATIENCE: Duration = Duration::from_secs(2);
const KNOCK: Duration = Duration::from_millis(50);
const TRIES: usize = 15;

/// A part of the memory: its number for the radio, where it is here, and whether it is ever written.
pub(crate) struct Part {
    pub number: u8,
    pub place: Range<usize>,
    pub is_written: bool,
}

const fn part(number: u8, start: usize, len: usize, is_written: bool) -> Part {
    Part {
        number,
        place: start..start + len,
        is_written,
    }
}

const VERSION_PART: u8 = 4;
const ZONE_PART: u8 = 7;
const SETTINGS: usize = 0x5c;
/// Four numbers, such as 1.1.11.6.
pub(crate) const VERSION: Range<usize> = 84..88;
/// The channels on which the two halves begin: the group in the lower twelve bits of a word, then the row.
const BEGIN: [usize; 2] = [SETTINGS + 36, SETTINGS + 74];
const NO_ZONE: u16 = 0x0fff;
const MOST_ZONES: usize = 16;
const ZONE_SIZE: usize = 144;
const ZONE_COUNT: usize = 14;
const IN_A_ZONE: usize = 64;
const ROW: usize = 40;
const NO_ROW: u16 = 0xffff;

/// What is different from one model to the other.
pub(crate) struct Kind {
    /// The name it is greeted with and answers.
    pub said: &'static [u8],
    pub parts: &'static [Part],
    /// Older ones have another memory.
    oldest: [u8; 4],
    hears_air: [u8; 4],
    /// From here on the groups of channels can be written.
    has_zones: [u8; 4],
    /// How many groups, their order, then for each a name, how many rows and the rows.
    zones: usize,
    /// How many rows are in use, then their numbers in rising order, then the rows.
    used: usize,
    most: usize,
    /// The rows before the first channel.
    before: usize,
    /// What a new channel has besides what is set here, as the radio makes one itself.
    new: [u8; ROW],
}

impl Kind {
    fn rows(&self) -> usize {
        self.used + 2 + self.most * 2
    }

    fn row(&self, number: usize) -> Range<usize> {
        let start = self.rows() + (number + self.before - 1) * ROW;
        start..start + ROW
    }

    fn zone(&self, zone: usize) -> usize {
        self.zones + 2 + 2 * MOST_ZONES + zone * ZONE_SIZE
    }
}

const SIZE: usize = 52114;
const HA1_PARTS: [Part; 10] = [
    part(2, 0, 14, false),
    part(3, 14, 68, false),
    part(VERSION_PART, 82, 10, false),
    part(6, SETTINGS, 100, true),
    part(ZONE_PART, 192, 3202, true),
    part(8, 3394, 43136, true),
    part(11, 46530, 3618, false),
    part(12, 50148, 68, true),
    part(13, 50244, 258, false),
    part(15, 51272, 842, true),
];
const HA1_NEW: [u8; ROW] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x09, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x04, 0, 0,
    0x24, 0, 0, 0x7f, 0xff, 0x0f, 0, 0, 0, 0, 0,
];
pub(crate) const HA1: Kind = Kind {
    said: b"HA1UV",
    parts: &HA1_PARTS,
    oldest: [1, 1, 11, 6],
    hears_air: [1, 1, 12, 5],
    has_zones: [1, 1, 13, 1],
    zones: 0xc0,
    used: 0x0d42,
    most: 1027,
    before: 3,
    new: HA1_NEW,
};
/// Files of other programs may have so many bytes behind the memory.
pub(crate) const MORE: usize = 0x1000;

const HA2_SIZE: usize = 72076;
const HA2_PARTS: [Part; 15] = [
    part(2, 0, 14, false),
    part(3, 14, 68, false),
    part(VERSION_PART, 82, 10, false),
    part(6, SETTINGS, 152, true),
    part(ZONE_PART, 244, 2338, true),
    part(8, 2582, 43010, true),
    part(9, 45592, 128, true),
    part(11, 45720, 3618, false),
    part(12, 49338, 68, true),
    part(13, 49406, 258, false),
    part(14, 49664, 1538, true),
    part(15, 51202, 842, true),
    part(38, 52334, 19364, true),
    part(51, 71698, 76, true),
    part(53, 71774, 302, true),
];
const HA2_NEW: [u8; ROW] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x09, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x04, 0, 0,
    0x24, 0, 0, 0, 0x7f, 0, 0x0f, 0, 0, 0, 0,
];
pub(crate) const HA2_KIND: Kind = Kind {
    said: b"Ailunce HA2",
    parts: &HA2_PARTS,
    oldest: [0; 4],
    hears_air: [0; 4],
    has_zones: [0; 4],
    zones: 0xf4,
    used: 0x0a16,
    most: 1024,
    before: 0,
    new: HA2_NEW,
};

const NAME: Range<usize> = 0..14;
const WAY: usize = 15;
const POWER: u8 = 0x0c;
const HIGH: u8 = 0x08;
const WIDTH: u8 = 0x03;
const WIDE: u8 = 3;
const NARROW: u8 = 1;
const RECEIVE: Range<usize> = 16..20;
const SEND: Range<usize> = 20..24;
const NEVER: u32 = 0xffff_ffff;
/// A tone: its kind in the two highest bits, its value in the lower twelve.
const HEARD: Range<usize> = 24..26;
const SENT: Range<usize> = 27..29;
const KIND: u16 = 14;
const VALUE: u16 = 0x0fff;
const IS_TONE: u16 = 1;
const IS_CODE: u16 = 2;
const IS_TURNED: u16 = 3;

const AIR: (u32, u32) = (108_000_000, 136_000_000);
const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 -/;,._!?*#@$%&+=<>~(){}]'";

const fn facts(
    model: &'static str,
    kind: &'static Kind,
    size: usize,
    bands: &'static [(u32, u32)],
    read: &'static [Range<usize>],
    own: &'static [Range<usize>],
    rows: &'static Rows,
) -> Facts {
    Facts {
        maker: "Retevis",
        model,
        numbers: 1..1025,
        letters: 12,
        bands,
        is_coarse: false,
        has_power: true,
        can_only_listen: true,
        counts_tones: false,
        size,
        read,
        own,
        settings: &[],
        baud: 115_200,
        piece: size,
        block: size,
        layout: rows,
        speech: Speech::Parted(kind),
        has_middle: false,
        has_small_letters: false,
        also: &[],
        name: Named::Nowhere,
        is_fixed: false,
    }
}

// The first part is always the same, and a memory is written from where it begins. So what belongs to the radio
// alone starts behind it.
pub(crate) const HA1UV: Facts = facts(
    "HA1UV",
    &HA1,
    SIZE,
    &[AIR, (136_000_000, 174_000_000), (400_000_000, 480_000_000)],
    &[0..SIZE],
    &[14..92, 46530..50148, 50244..50502],
    &Rows(&HA1),
);
pub(crate) const HA2: Facts = facts(
    "HA2",
    &HA2_KIND,
    HA2_SIZE,
    &[AIR, (136_000_000, 600_000_000)],
    &[0..HA2_SIZE],
    &[14..92, 45720..49338, 49406..49664],
    &Rows(&HA2_KIND),
);

/// An empty memory as a radio has it that can do everything.
pub(crate) fn emptied(kind: &Kind, memory: &mut [u8]) {
    memory.fill(0);
    memory[..4].copy_from_slice(b"RCDB");
    memory[14..14 + kind.said.len()].copy_from_slice(kind.said);
    memory[VERSION].copy_from_slice(&[1, 1, 13, 1]);
    for half in BEGIN {
        memory[half..half + 2].copy_from_slice(&NO_ZONE.to_le_bytes());
    }
    let used: Vec<u16> = (0..kind.before as u16).collect();
    kind.keep_used(memory, &used);
    for row in 0..kind.before {
        let row = &mut memory[kind.rows() + row * ROW..][..ROW];
        row.copy_from_slice(&kind.new);
        row[RECEIVE].copy_from_slice(&145_500_000u32.to_le_bytes());
        row[SEND].copy_from_slice(&145_500_000u32.to_le_bytes());
    }
}

fn word(memory: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([memory[at], memory[at + 1]])
}

fn put(memory: &mut [u8], at: usize, word: u16) {
    memory[at..at + 2].copy_from_slice(&word.to_le_bytes());
}

fn is_from(memory: &[u8], version: [u8; 4]) -> bool {
    memory[VERSION] >= version[..]
}

impl Kind {
    /// The rows in use.
    fn used(&self, memory: &[u8]) -> Vec<u16> {
        let count = usize::from(word(memory, self.used)).min(self.most);
        let mut used: Vec<u16> = (0..count)
            .map(|at| word(memory, self.used + 2 + at * 2))
            .filter(|row| usize::from(*row) < self.most)
            .collect();
        used.sort_unstable();
        used.dedup();
        used
    }

    fn keep_used(&self, memory: &mut [u8], used: &[u16]) {
        put(memory, self.used, used.len() as u16);
        for at in 0..self.most {
            let row = used.get(at).copied().unwrap_or(NO_ROW);
            put(memory, self.used + 2 + at * 2, row);
        }
    }

    /// Takes a row that is no longer in use out of what names it.
    fn forget(&self, memory: &mut [u8], gone: u16, used: &[u16]) {
        for half in BEGIN {
            if word(memory, half + 2) == gone {
                let zone = word(memory, half) | NO_ZONE;
                put(memory, half, zone);
                put(
                    memory,
                    half + 2,
                    used.get(self.before).copied().unwrap_or(0),
                );
            }
        }
        if !is_from(memory, self.has_zones) {
            return;
        }
        let zones = usize::from(word(memory, self.zones)).min(MOST_ZONES);
        for at in 0..zones {
            let zone = usize::from(word(memory, self.zones + 2 + at * 2));
            if zone >= MOST_ZONES {
                break;
            }
            let zone = self.zone(zone);
            let count = usize::from(word(memory, zone + ZONE_COUNT)).min(IN_A_ZONE);
            let rows = zone + ZONE_COUNT + 2;
            let Some(found) = (0..count).find(|at| word(memory, rows + at * 2) == gone) else {
                continue;
            };
            memory.copy_within(rows + found * 2 + 2..rows + count * 2, rows + found * 2);
            put(memory, rows + (count - 1) * 2, NO_ROW);
            put(memory, zone + ZONE_COUNT, count as u16 - 1);
        }
    }
}

/// A code as it is written, from the number that the radio keeps.
fn spelled(code: u16) -> u16 {
    (code >> 6 & 7) * 100 + (code >> 3 & 7) * 10 + (code & 7)
}

fn counted(code: u16) -> u16 {
    code / 100 % 10 * 64 + code / 10 % 10 * 8 + code % 10
}

fn tone(bytes: &[u8]) -> Tone {
    let both = u16::from_be_bytes([bytes[0], bytes[1]]);
    match (both >> KIND, both & VALUE) {
        (IS_TONE, tone) if tone > 0 => Tone::Ctcss(tone),
        (IS_CODE, code) => Tone::Dcs(spelled(code), false),
        (IS_TURNED, code) => Tone::Dcs(spelled(code), true),
        _ => Tone::None,
    }
}

fn tone_bytes(tone: Tone) -> [u8; 2] {
    let both = match tone {
        Tone::None => 0,
        Tone::Ctcss(tone) => IS_TONE << KIND | tone & VALUE,
        Tone::Dcs(code, false) => IS_CODE << KIND | counted(code),
        Tone::Dcs(code, true) => IS_TURNED << KIND | counted(code),
    };
    both.to_be_bytes()
}

pub(crate) struct Rows(&'static Kind);

impl Rows {
    fn row(&self, number: usize) -> Range<usize> {
        self.0.row(number)
    }

    fn at(&self, number: usize) -> u16 {
        (number + self.0.before - 1) as u16
    }
}

impl Layout for Rows {
    /// The list of rows and what else names a row is made anew, so no place belongs to one channel alone.
    fn places(&self, _: usize) -> Vec<Range<usize>> {
        Vec::new()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.is_free(memory, number) {
            return None;
        }
        let row = &memory[self.row(number)];
        let name = &row[NAME];
        let name = &name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())];
        let receive = u32::from_le_bytes(row[RECEIVE].try_into().ok()?);
        let send = u32::from_le_bytes(row[SEND].try_into().ok()?);
        Some(Channel {
            name: String::from_utf8_lossy(name).trim_end().to_string(),
            receive,
            send: (send != NEVER && send != 0).then_some(send),
            receive_tone: tone(&row[HEARD]),
            send_tone: tone(&row[SENT]),
            power: match row[WAY] & POWER {
                HIGH => Power::High,
                _ => Power::Low,
            },
            wide: row[WAY] & WIDTH == WIDE,
            scan: true,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let at = self.at(number);
        let was_free = self.is_free(memory, number);
        let mut used = self.0.used(memory);
        let place = used.binary_search(&at);
        let Some(channel) = channel else {
            if let Ok(place) = place {
                used.remove(place);
                self.0.keep_used(memory, &used);
                self.0.forget(memory, at, &used);
            }
            memory[self.row(number)].fill(0);
            return;
        };
        if let Err(place) = place {
            used.insert(place, at);
        }
        self.0.keep_used(memory, &used);
        let row = &mut memory[self.row(number)];
        if was_free {
            row.copy_from_slice(&self.0.new);
        }
        row[NAME].fill(0);
        let name = channel.name.as_bytes();
        let letters = name.len().min(12);
        row[..letters].copy_from_slice(&name[..letters]);
        let high = if channel.power == Power::Low { 0 } else { HIGH };
        let width = if channel.wide { WIDE } else { NARROW };
        row[WAY] = row[WAY] & !(POWER | WIDTH) | high | width;
        row[RECEIVE].copy_from_slice(&channel.receive.to_le_bytes());
        row[SEND].copy_from_slice(&channel.send.unwrap_or(NEVER).to_le_bytes());
        row[HEARD].copy_from_slice(&tone_bytes(channel.receive_tone));
        row[SENT].copy_from_slice(&tone_bytes(channel.send_tone));
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let at = self.at(number);
        let row = &memory[self.row(number)];
        let receive = &row[RECEIVE];
        receive == [0; 4] || receive == [0xff; 4] || !self.0.used(memory).contains(&at)
    }

    fn can_skip(&self) -> bool {
        false
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let sends = channel.send.unwrap_or(channel.receive);
        match channel.receive.is_multiple_of(10) && sends.is_multiple_of(10) {
            true => Ok(()),
            false => Err("The radio only has frequencies in steps of 10 Hz".into()),
        }
    }

    fn allows(&self, memory: &[u8], _: usize, channel: &Channel) -> Result<(), String> {
        let is_air = (AIR.0..AIR.1).contains(&channel.receive);
        match is_air && !is_from(memory, self.0.hears_air) {
            true => Err(OLD_FOR_AIR.into()),
            false => Ok(()),
        }
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

pub(crate) const OLD_FOR_AIR: &str =
    "The program inside this radio is too old for the air band. It needs 1.1.12.5 or newer";

/// The sum at the end of a packet.
pub(crate) fn sum(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0u16, |sum, byte| {
        (0..8).fold(sum ^ u16::from(*byte), |sum, _| match sum & 1 {
            0 => sum >> 1,
            _ => sum >> 1 ^ 0xa001,
        })
    })
}

/// A whole packet.
pub(crate) fn packet(part: u8, does: u8, which: usize, of: usize, brings: &[u8]) -> Vec<u8> {
    let mut packet = BEGINS.to_vec();
    packet.extend(((brings.len() + COUNTED) as u16).to_le_bytes());
    packet.extend([part, does]);
    packet.extend((which as u16).to_le_bytes());
    packet.extend((of as u16).to_le_bytes());
    packet.extend(brings);
    packet.extend(sum(&packet).to_le_bytes());
    packet.push(ENDS);
    packet
}

/// How many bytes follow the length of a packet.
pub(crate) fn follows(length: [u8; 2]) -> usize {
    usize::from(u16::from_le_bytes(length)) + 3
}

/// Whether the sum of a packet is right.
pub(crate) fn is_whole(packet: &[u8]) -> bool {
    let Some(end) = packet.len().checked_sub(3).filter(|end| *end >= HEAD) else {
        return false;
    };
    packet[end..end + 2] == sum(&packet[..end]).to_le_bytes()
}

pub(crate) struct Talk {
    kind: &'static Kind,
    is_open: bool,
}

impl Talk {
    pub(crate) fn new(kind: &'static Kind) -> Self {
        Self {
            kind,
            is_open: false,
        }
    }

    /// The next packet from the radio. `None` if nothing or something broken came.
    fn hears(port: &mut Port) -> Result<Option<Vec<u8>>, String> {
        let Some(mut packet) = port.bytes(BEGINS.len() + 2, PATIENCE)? else {
            return Ok(None);
        };
        let rest = follows([packet[BEGINS.len()], packet[BEGINS.len() + 1]]);
        if rest > COUNTED + PACKET + 3 {
            return Ok(None);
        }
        let Some(rest) = port.bytes(rest, PATIENCE)? else {
            return Ok(None);
        };
        packet.extend(rest);
        Ok(Some(packet).filter(|p| is_whole(p)))
    }

    /// All of a part.
    fn part(port: &mut Port, part: &Part) -> Result<Vec<u8>, String> {
        let at = part.place.start;
        let (mut all, mut packets, mut which) = (Vec::new(), 1, 0usize);
        while which < packets {
            port.send(&packet(
                part.number,
                READS,
                0,
                1,
                &(which as u16).to_le_bytes(),
            ))?;
            let silent = || format!("The radio went silent at {at:04X}");
            let answer = Self::hears(port)?.ok_or_else(silent)?;
            if answer[BEGINS.len() + 2] != part.number {
                return Err(format!("The radio does not give what it has at {at:04X}"));
            }
            if which == 0 {
                packets = usize::from(u16::from_le_bytes([answer[HEAD - 2], answer[HEAD - 1]]));
            }
            all.extend(&answer[HEAD..answer.len() - 3]);
            which += 1;
            if all.len() > PACKET + part.place.len() {
                break;
            }
        }
        Ok(all)
    }

    fn version(&self, port: &mut Port) -> Result<[u8; 4], String> {
        let part = self
            .kind
            .parts
            .iter()
            .find(|p| p.number == VERSION_PART)
            .unwrap();
        let said = Self::part(port, part)?;
        let version = said.get(VERSION.start - part.place.start..VERSION.end - part.place.start);
        let version: [u8; 4] = version
            .and_then(|v| v.try_into().ok())
            .ok_or("The radio does not say which version it is")?;
        let oldest = self.kind.oldest;
        match version < oldest {
            true => Err(format!(
                "The program inside this radio is version {}.{}.{}.{}. It must be {}.{}.{}.{} or newer, so bring it up to date with the program of its maker",
                version[0],
                version[1],
                version[2],
                version[3],
                oldest[0],
                oldest[1],
                oldest[2],
                oldest[3]
            )),
            false => Ok(version),
        }
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        self.is_open = false;
        let mut name = [self.kind.said, b" "].concat();
        name.resize(NAME_SENT, 0);
        for _ in 0..TRIES {
            port.clear()?;
            port.send(&packet(HELLO, WRITES, 0, 1, &name))?;
            let answer = Self::hears(port)?;
            port.rest(KNOCK);
            let Some(answer) = answer else { continue };
            let said = &answer[HEAD..answer.len() - 3];
            return match answer[BEGINS.len() + 2..BEGINS.len() + 4] == [HELLO, YES] {
                false => Err("The radio does not let itself be programmed".into()),
                true if said.first() == Some(&LOCKED) => Err(
                    "The radio is locked with a password. Take it off with the program of its maker".into(),
                ),
                true if said.starts_with(self.kind.said) => {
                    self.is_open = true;
                    Ok(self.kind.said.to_vec())
                }
                true => Err("This is another radio than the one that was chosen".into()),
            };
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, _: usize, _: usize) -> Result<Vec<u8>, String> {
        let size = self.kind.parts.iter().map(|p| p.place.end).max();
        let mut memory = vec![0; size.unwrap_or(0)];
        for part in self.kind.parts {
            if part.number == VERSION_PART {
                self.version(port)?;
            }
            let has = Self::part(port, part)?;
            let count = has.len().min(part.place.len());
            memory[part.place.start..part.place.start + count].copy_from_slice(&has[..count]);
        }
        Ok(memory)
    }

    fn write(&mut self, port: &mut Port, _: usize, memory: &[u8]) -> Result<(), String> {
        let version = self.version(port)?;
        for part in self.kind.parts.iter().filter(|p| p.is_written) {
            if part.number == ZONE_PART && version < self.kind.has_zones {
                continue;
            }
            let packets = memory[part.place.clone()].chunks(PACKET);
            let count = packets.len();
            for (which, brings) in packets.enumerate() {
                let at = part.place.start + which * PACKET;
                port.send(&packet(part.number, WRITES, which, count, brings))?;
                let silent = || format!("The radio went silent at {at:04X}");
                let answer = Self::hears(port)?.ok_or_else(silent)?;
                if answer[BEGINS.len() + 2] != part.number {
                    return Err(format!("The radio refused what was written at {at:04X}"));
                }
            }
        }
        Ok(())
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        if std::mem::take(&mut self.is_open) {
            port.send(&packet(LEAVES, WRITES, 0, 1, &[0]))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: Rows = Rows(&HA1);
    const USED: usize = HA1.used;

    fn channel(name: &str, receive: u32) -> Channel {
        Channel {
            name: name.into(),
            receive,
            send: Some(receive - 600_000),
            receive_tone: Tone::Ctcss(885),
            send_tone: Tone::Dcs(23, true),
            power: Power::High,
            wide: true,
            scan: true,
        }
    }

    #[test]
    fn a_channel_and_the_list_of_rows() {
        let mut memory = vec![0xff; SIZE];
        emptied(&HA1, &mut memory);
        let first = channel("DB0XY", 145_750_000);
        ROWS.write(&mut memory, 2, Some(&first));
        ROWS.write(&mut memory, 1, Some(&channel("ONE", 439_000_000)));
        assert_eq!(
            memory[USED..USED + 12],
            [5, 0, 0, 0, 1, 0, 2, 0, 3, 0, 4, 0]
        );
        assert_eq!(memory[USED + 12..USED + 14], [0xff; 2]);
        let row = &memory[HA1.rows() + 4 * ROW..][..ROW];
        assert_eq!(row[..8], *b"DB0XY\0\0\0");
        assert_eq!(row[14..16], [0, 0x0b]);
        assert_eq!(row[RECEIVE], 145_750_000u32.to_le_bytes());
        assert_eq!(row[HEARD], [0x43, 0x75]);
        assert_eq!(row[SENT], [0xc0, 0x13]);
        assert_eq!(ROWS.channel(&memory, 2), Some(first));
        assert_eq!(ROWS.channel(&memory, 3), None);

        // The radio begins on the first one, and a group has both.
        put(&mut memory, BEGIN[0], 0);
        put(&mut memory, BEGIN[0] + 2, 3);
        put(&mut memory, HA1.zones, 1);
        put(&mut memory, HA1.zone(0) + ZONE_COUNT, 2);
        put(&mut memory, HA1.zone(0) + ZONE_COUNT + 2, 3);
        put(&mut memory, HA1.zone(0) + ZONE_COUNT + 4, 4);
        ROWS.write(&mut memory, 1, None);
        assert!(ROWS.is_free(&memory, 1));
        assert_eq!(memory[USED..USED + 10], [4, 0, 0, 0, 1, 0, 2, 0, 4, 0]);
        assert_eq!(word(&memory, BEGIN[0]), NO_ZONE);
        assert_eq!(word(&memory, BEGIN[0] + 2), 4);
        assert_eq!(word(&memory, HA1.zone(0) + ZONE_COUNT), 1);
        assert_eq!(word(&memory, HA1.zone(0) + ZONE_COUNT + 2), 4);
        assert_eq!(word(&memory, HA1.zone(0) + ZONE_COUNT + 4), NO_ROW);
    }

    #[test]
    fn a_packet_and_its_sum() {
        assert_eq!(sum(b"123456789"), 0xbb3d);
        let packet = packet(8, READS, 0, 1, &[2, 0]);
        assert_eq!(packet[..12], *BEGINS);
        assert_eq!(packet[12..22], [8, 0, 8, 2, 0, 0, 1, 0, 2, 0]);
        assert_eq!(packet.len(), 25);
        assert!(is_whole(&packet));
        assert_eq!(follows([packet[12], packet[13]]), packet.len() - 14);
        let mut broken = packet.clone();
        broken[20] = 3;
        assert!(!is_whole(&broken));
    }

    #[test]
    fn an_old_radio_hears_no_air_band() {
        let mut memory = vec![0; SIZE];
        emptied(&HA1, &mut memory);
        let air = channel("TOWER", 118_500_000);
        assert_eq!(ROWS.allows(&memory, 1, &air), Ok(()));
        memory[VERSION].copy_from_slice(&HA1.oldest);
        assert_eq!(ROWS.allows(&memory, 1, &air), Err(OLD_FOR_AIR.into()));
        assert_eq!(ROWS.allows(&memory, 1, &channel("A", 145_500_000)), Ok(()));
    }

    #[test]
    fn the_other_one_has_no_rows_before_its_channels() {
        let rows = Rows(&HA2_KIND);
        let mut memory = vec![0xff; HA2_SIZE];
        emptied(&HA2_KIND, &mut memory);
        let first = channel("CH-1", 145_750_000);
        rows.write(&mut memory, 1, Some(&first));
        rows.write(&mut memory, 3, Some(&first));
        assert_eq!(memory[0x0a16..0x0a1c], [2, 0, 0, 0, 2, 0]);
        assert_eq!(memory[0x1218..0x121c], *b"CH-1");
        assert_eq!(
            memory[0x1218 + 26..0x1218 + 36],
            [4, 0xc0, 0x13, 0x24, 0, 0, 0, 0x7f, 0, 0x0f]
        );
        assert_eq!(rows.channel(&memory, 3), Some(first));
        rows.write(&mut memory, 1, None);
        assert_eq!(memory[0x0a16..0x0a1c], [1, 0, 2, 0, 0xff, 0xff]);
    }
}
