// SPDX-License-Identifier: MPL-2.0

//! Kenwood TK-260, TK-270, TK-272, TK-278 and their sisters for 70 cm, TK-360 to TK-378: handhelds of the trades
//! with up to 32 channels and no names.
//!
//! They talk like many small ones. There are several of each for parts of a band, and the memory says which one it
//! is: what may be written follows from that. Its last bytes are never written.

use std::ops::Range;

use crate::bf888s;
use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::program::{self, Words};
use crate::table::{self, Digits, Flag, Table, Tones};

const SIZE: usize = 0x400;
/// One bit for each channel, the lowest one first. A channel that is there has none.
const UNUSED: usize = 0x33c;
/// Which one it is, the last letter first.
const KIND: Range<usize> = 0x3d0..0x3d8;
/// Emptied whenever something is written, five bytes for each channel.
const EMPTIED: usize = 0x280;
/// Whether it listens and whether it sends there: 0 if so.
const LISTENS: usize = 13;
const SENDS: usize = 14;

const TABLE: Table = Table {
    power: (12, 5, &[Power::Low, Power::High]),
    scan: Flag::Map(0x338, true),
    fresh: &[0xff],
    ..table::USUAL
};

/// With how many channels it has.
pub(crate) struct Rows(usize);

/// The lowest and the highest frequency in MHz of each one that is known, by the byte behind its name.
type Kinds = &'static [(u8, u32, u32)];

const fn facts(
    model: &'static str,
    name: &'static [&'static [u8]],
    rows: &'static Rows,
    bands: &'static [(u32, u32)],
) -> Facts {
    Facts {
        maker: "Kenwood",
        model,
        numbers: 1..rows.0 + 1,
        bands,
        is_coarse: false,
        can_only_listen: true,
        size: SIZE,
        read: &[0..SIZE],
        own: &[KIND.end..SIZE],
        settings: &[],
        baud: 9600,
        piece: 8,
        block: 8,
        layout: rows,
        speech: Speech::Words(Words {
            names: name,
            ..program::USUAL
        }),
        also: &[],
        name: Named::Nowhere,
        ..bf888s::FACTS
    }
}

const TWO_METRES: &[(u32, u32)] = &[(130_560_000, 180_960_000)];
const HIGHER: &[(u32, u32)] = &[(389_760_000, 532_480_000)];
const WIDEST: &[(u32, u32)] = &[(336_000_000, 488_800_000)];

pub(crate) const TK260: Facts = facts("TK-260", &[b"P0260"], &Rows(4), TWO_METRES);
pub(crate) const TK270: Facts = facts("TK-270", &[b"P0270"], &Rows(32), TWO_METRES);
pub(crate) const TK272: Facts = facts("TK-272", &[b"P0272"], &Rows(10), TWO_METRES);
pub(crate) const TK278: Facts = facts("TK-278", &[b"P0278"], &Rows(32), TWO_METRES);
pub(crate) const TK360: Facts = facts("TK-360", &[b"P0360"], &Rows(4), HIGHER);
pub(crate) const TK370: Facts = facts("TK-370", &[b"P0370"], &Rows(32), HIGHER);
pub(crate) const TK372: Facts = facts("TK-372", &[b"P0372"], &Rows(10), HIGHER);
pub(crate) const TK378: Facts = facts("TK-378", &[b"P0378"], &Rows(32), WIDEST);

const KINDS: &[(&[u8; 5], Family, Kinds)] = &[
    (
        b"P0260",
        Family::Tk260,
        &[(0x20, 136, 150), (0x21, 150, 174)],
    ),
    (
        b"P0270",
        Family::Tk270,
        &[(0x10, 136, 150), (0x11, 150, 174)],
    ),
    (
        b"P0272",
        Family::Tk272,
        &[(0x10, 136, 150), (0x11, 150, 174)],
    ),
    (b"P0278", Family::Tk278, &[(0, 136, 150), (1, 150, 174)]),
    (
        b"P0360",
        Family::Tk360,
        &[
            (0x24, 450, 470),
            (0x25, 470, 490),
            (0x26, 490, 512),
            (0x23, 406, 430),
        ],
    ),
    (
        b"P0370",
        Family::Tk370,
        &[
            (0x14, 450, 470),
            (0x15, 470, 490),
            (0x16, 490, 512),
            (0x13, 406, 430),
        ],
    ),
    (
        b"P0372",
        Family::Tk372,
        &[(0x14, 450, 470), (0x15, 470, 490)],
    ),
    (b"P0378", Family::Tk378, &[(4, 370, 470), (2, 350, 427)]),
];

/// The same for those in cars, which say it in another place.
const CAR_KIND: Range<usize> = 0x378..0x380;
const TWO: Kinds = &[(1, 136, 156), (0, 148, 174)];
const TWO_ON: Kinds = &[(0x21, 136, 156), (0x20, 148, 174)];
const SEVENTY: Kinds = &[(5, 406, 430), (4, 488, 512), (3, 470, 496), (2, 450, 476)];
const SEVENTY_ON: Kinds = &[
    (0x25, 406, 430),
    (0x24, 488, 512),
    (0x23, 470, 496),
    (0x22, 450, 476),
];
const CAR_KINDS: &[(&[u8; 5], Family, Kinds)] = &[
    (b"M0760", Family::Tk760, TWO),
    (b"M0762", Family::Tk762, TWO),
    (b"M0768", Family::Tk768, TWO_ON),
    (b"M0860", Family::Tk860, SEVENTY),
    (b"M0862", Family::Tk862, SEVENTY),
    (b"M0868", Family::Tk868, SEVENTY_ON),
];

/// What the memory says it is, the first letter first, and what is known of it.
fn kind(memory: &[u8]) -> Option<(u8, Family, Kinds)> {
    [(KIND, KINDS), (CAR_KIND, CAR_KINDS)]
        .into_iter()
        .find_map(|(place, kinds)| {
            let mut kind: [u8; 8] = memory.get(place)?.try_into().ok()?;
            kind.reverse();
            let known = kinds.iter().find(|k| kind.starts_with(k.0))?;
            Some((kind[5], known.1, known.2))
        })
}

/// Which one a file without a note is of.
pub(crate) fn told(file: &[u8]) -> Option<Family> {
    let (_, family, _) = kind(file).filter(|_| file.len() == SIZE)?;
    Some(family)
}

/// Whether this one may have the channel: each is built for some frequencies and can do a bit more.
fn allows(memory: &[u8], channel: &Channel) -> Result<(), String> {
    let band = kind(memory).and_then(|(byte, _, kinds)| kinds.iter().find(|k| k.0 == byte));
    let Some((_, low, high)) = band else {
        return Ok(());
    };
    let is_in = |f: u32| (low * 960_000..=high * 1_040_000).contains(&f);
    if is_in(channel.receive) && channel.send.is_none_or(is_in) {
        return Ok(());
    }
    Err(format!("This radio is built for {low} to {high} MHz"))
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        TABLE.places(number)
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let mut bits = TABLE.bits(number);
        bits.push((UNUSED + (number - 1) / 8, 1 << ((number - 1) % 8)));
        bits
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mut channel = TABLE.channel(memory, number)?;
        if memory[TABLE.places(number)[0].start + SENDS] == 0xff {
            channel.send = None;
        }
        Some(channel)
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        TABLE.write(memory, number, channel);
        let bit = 1 << ((number - 1) % 8);
        let unused = &mut memory[UNUSED + (number - 1) / 8];
        *unused = *unused & !bit | if channel.is_some() { 0 } else { bit };
        if let Some(channel) = channel {
            let row = TABLE.places(number)[0].start;
            memory[row + LISTENS] = 0;
            memory[row + SENDS] = if channel.send.is_some() { 0 } else { 0xff };
        }
        memory[EMPTIED..EMPTIED + 5 * self.0].fill(0xff);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        TABLE.is_free(memory, number)
    }

    fn knows(&self, tone: Tone) -> bool {
        TABLE.knows(tone)
    }

    fn can_skip(&self) -> bool {
        true
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        TABLE.fits(channel)
    }

    fn allows(&self, memory: &[u8], _: usize, channel: &Channel) -> Result<(), String> {
        allows(memory, channel)
    }
}

/// Those for cars keep the parts of a channel in three places. With how many channels it has.
pub(crate) struct Apart(usize);

const TONES: usize = 0x100;
/// One byte for each channel: whether it is wide, and its power.
const WAYS: usize = 0x180;
const WIDE: u8 = 0x20;
const HIGH: u8 = 0x10;
/// One bit for each channel, the lowest one first: whether it is there, and whether it is scanned.
const USED: usize = 0x2d0;
const SCANNED: usize = 0x2d4;
/// Five bytes for each channel that is there, one after the other, about calling with tones.
const CALLS: usize = 0x200;
const NO_CALL: [u8; 5] = [0, 0xf0, 0xff, 0xff, 0xff];

impl Apart {
    fn is_used(memory: &[u8], number: usize) -> bool {
        memory[USED + (number - 1) / 8] & 1 << ((number - 1) % 8) != 0
    }
}

impl Layout for Apart {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let at = number - 1;
        vec![
            at * 8..at * 8 + 8,
            TONES + at * 4..TONES + at * 4 + 4,
            WAYS + at..WAYS + at + 1,
        ]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let (byte, bit) = ((number - 1) / 8, 1 << ((number - 1) % 8));
        vec![(USED + byte, bit), (SCANNED + byte, bit)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if !Self::is_used(memory, number) {
            return None;
        }
        let at = number - 1;
        let row = &memory[at * 8..][..8];
        let tones = &memory[TONES + at * 4..][..4];
        let way = memory[WAYS + at];
        Some(Channel {
            name: String::new(),
            receive: Digits::Decimal.read(&row[..4])?,
            send: Digits::Decimal.read(&row[4..]),
            receive_tone: Tones::Decimal.read(&tones[..2]),
            send_tone: Tones::Decimal.read(&tones[2..]),
            power: if way & HIGH != 0 {
                Power::High
            } else {
                Power::Low
            },
            wide: way & WIDE != 0,
            scan: memory[SCANNED + at / 8] & 1 << (at % 8) != 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let at = number - 1;
        let bit = 1 << (at % 8);
        let used = &mut memory[USED + at / 8];
        *used = *used & !bit | if channel.is_some() { bit } else { 0 };
        match channel {
            None => memory[at * 8..][..8].fill(0xff),
            Some(channel) => {
                let send = channel.send.map(|s| Digits::Decimal.write(s));
                memory[at * 8..][..4].copy_from_slice(&Digits::Decimal.write(channel.receive));
                memory[at * 8 + 4..][..4].copy_from_slice(&send.unwrap_or([0xff; 4]));
                let tones = [channel.receive_tone, channel.send_tone];
                for (place, tone) in tones.into_iter().enumerate() {
                    let two = Tones::Decimal.write(tone).unwrap_or([0xff; 2]);
                    memory[TONES + at * 4 + place * 2..][..2].copy_from_slice(&two);
                }
                let way = &mut memory[WAYS + at];
                *way &= !(WIDE | HIGH);
                *way |= if channel.wide { WIDE } else { 0 };
                *way |= if channel.power == Power::High {
                    HIGH
                } else {
                    0
                };
                let scanned = &mut memory[SCANNED + at / 8];
                *scanned = *scanned & !bit | if channel.scan { bit } else { 0 };
            }
        }
        // The radio counts through these, so there is one for each channel and nothing behind them.
        let count = (1..=self.0).filter(|n| Self::is_used(memory, *n)).count();
        for (place, call) in memory[CALLS..CALLS + 5 * self.0].chunks_mut(5).enumerate() {
            call.copy_from_slice(if place < count { &NO_CALL } else { &[0xff; 5] });
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[(number - 1) * 8] == 0xff || !Self::is_used(memory, number)
    }

    fn knows(&self, tone: Tone) -> bool {
        tone == Tone::None || Tones::Decimal.write(tone).is_some()
    }

    fn can_skip(&self) -> bool {
        true
    }

    fn allows(&self, memory: &[u8], _: usize, channel: &Channel) -> Result<(), String> {
        allows(memory, channel)
    }
}

const fn car(
    model: &'static str,
    name: &'static [&'static [u8]],
    rows: &'static Apart,
    bands: &'static [(u32, u32)],
) -> Facts {
    Facts {
        model,
        numbers: 1..rows.0 + 1,
        bands,
        own: &[CAR_KIND.end..SIZE],
        layout: rows,
        speech: Speech::Words(Words {
            names: name,
            spells: true,
            ..program::USUAL
        }),
        ..TK270
    }
}

const TWO_METRES_CAR: &[(u32, u32)] = &[(130_560_000, 180_960_000)];
const SEVENTY_CAR: &[(u32, u32)] = &[(389_760_000, 532_480_000)];

pub(crate) const TK760: Facts = car("TK-760", &[b"M0760"], &Apart(32), TWO_METRES_CAR);
pub(crate) const TK762: Facts = car("TK-762", &[b"M0762"], &Apart(2), TWO_METRES_CAR);
pub(crate) const TK768: Facts = car("TK-768", &[b"M0768"], &Apart(32), TWO_METRES_CAR);
pub(crate) const TK860: Facts = car("TK-860", &[b"M0860"], &Apart(32), SEVENTY_CAR);
pub(crate) const TK862: Facts = car("TK-862", &[b"M0862"], &Apart(2), SEVENTY_CAR);
pub(crate) const TK868: Facts = car("TK-868", &[b"M0868"], &Apart(32), SEVENTY_CAR);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_its_memory_allows() {
        let mut memory = vec![0xff; SIZE];
        memory[KIND].copy_from_slice(b"\0\0\x110720P");
        assert_eq!(told(&memory), Some(Family::Tk270));
        let mut channel = Channel {
            receive: 140_500_000,
            wide: true,
            ..Channel::default()
        };
        let rows = Rows(32);
        assert!(rows.allows(&memory, 1, &channel).is_err());
        channel.receive = 155_500_000;
        assert_eq!(rows.allows(&memory, 1, &channel), Ok(()));
        rows.write(&mut memory, 9, Some(&channel));
        assert_eq!(memory[UNUSED + 1], 0xfe);
        assert_eq!(memory[0x10 + 8 * 16 + SENDS], 0xff);
        assert_eq!(rows.channel(&memory, 9), Some(channel));
        rows.write(&mut memory, 9, None);
        assert_eq!(memory[UNUSED + 1], 0xff);
    }
}
