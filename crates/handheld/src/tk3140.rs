// SPDX-License-Identifier: MPL-2.0

//! Kenwood TK-2140 and TK-3140: handhelds of the trades with 250 named channels in groups.
//!
//! Their memory is like that of the TK-280, and they give and take it in pages too. Which channels are scanned
//! stands in a small part behind the pages that is asked for by its address. The list of the channels is made
//! anew from the rows whenever one changes. Here the channels of the first group are shown, and a new channel goes
//! into it.

use std::ops::Range;

use crate::bf888s;
use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::program::{self, Hears, PAGE, Tail, Words, YES};
use crate::table::Digits;
use crate::tk280::{
    COUNT, GROUP, GROUP_LIST, GROUPS, HIGH, LIST, MOST, NAME, NO_GROUP, NUMBER, RECEIVE,
    RECEIVE_TONE, SEND, SEND_TONE, STEP, STEPS, WAY, WIDE, entry, row,
};
use crate::tk760g::{read_tone, tone_bytes};

const PAGES: usize = 0x8000;
/// One bit for each row, the lowest one first: whether its channel is scanned.
const SCANNED: usize = PAGES;
const TAIL: usize = 0x20;

pub(crate) struct Rows;

const fn facts(
    model: &'static str,
    name: &'static [&'static [u8]],
    bands: &'static [(u32, u32)],
) -> Facts {
    Facts {
        maker: "Kenwood",
        model,
        numbers: 1..MOST + 1,
        letters: 10,
        bands,
        is_coarse: false,
        can_only_listen: true,
        // Only the beginning of the last page is in the radio.
        size: PAGES + PAGE,
        read: &[0..PAGES, PAGES..PAGES + TAIL],
        own: &[0x5400..0x6000],
        settings: &[],
        baud: 9600,
        piece: PAGE,
        block: PAGE,
        layout: &Rows,
        speech: Speech::Words(Words {
            steps: &[
                (&[2], Hears::Name(8)),
                (&[YES], Hears::Word(&[YES])),
                (b"P", Hears::Some(10)),
                (&[YES], Hears::Word(&[YES])),
            ],
            names: name,
            end: b"E",
            has_two_stops: true,
            pages: true,
            fills: true,
            tail: Some(Tail {
                from: PAGES,
                at: 0x320,
                len: TAIL,
                piece: 0x10,
                has_sum: true,
            }),
            ..program::USUAL
        }),
        has_small_letters: true,
        also: &[],
        name: Named::Nowhere,
        ..bf888s::FACTS
    }
}

const TWO_METRES: &[(u32, u32)] = &[(136_000_000, 174_000_000)];
const SEVENTY: &[(u32, u32)] = &[(400_000_000, 520_000_000)];

pub(crate) const TK2140K: Facts = facts("TK-2140K", &[b"P2140\x04\xff\xf1"], TWO_METRES);
pub(crate) const TK3140K: Facts = facts("TK-3140K", &[b"P3140\x06\xff\xf1"], SEVENTY);
pub(crate) const TK3140K2: Facts = facts("TK-3140K2", &[b"P3140\x07\xff\xf1"], SEVENTY);
pub(crate) const TK3140K3: Facts = facts("TK-3140K3", &[b"P3140\x08\xff\xf1"], SEVENTY);

/// A memory with one group and nothing in it, as a new radio comes from its seller.
pub(crate) fn with_a_group(memory: &mut [u8]) {
    memory[GROUP_LIST..GROUP_LIST + 12].copy_from_slice(b"\x01\x00Group 1   ");
}

/// The groups in the order of their records.
fn groups(memory: &[u8]) -> Vec<u8> {
    let records = memory[GROUP_LIST..GROUP_LIST + 16 * MOST].chunks(16);
    records.map(|r| r[0]).take_while(|g| *g != 0xff).collect()
}

/// The row of a channel of the first group.
fn row_of(memory: &[u8], number: usize) -> Option<usize> {
    let group = *groups(memory).first()?;
    let entries = (0..MOST).map_while(|at| entry(memory, at));
    let mut entries = entries.filter(|e| e[0] == group && usize::from(e[1]) == number);
    entries
        .next()
        .map(|e| usize::from(e[3]))
        .filter(|row| *row < MOST)
}

/// Makes the list from the rows, and counts what follows from it.
fn settle(memory: &mut [u8]) {
    let groups = groups(memory);
    let mut entries = Vec::new();
    for at in 0..MOST {
        let (number, group) = (memory[row(at)][NUMBER], memory[row(at)][GROUP]);
        if let Some(record) = groups.iter().position(|g| *g == group) {
            entries.push([group, number, record as u8, at as u8]);
        }
    }
    entries.sort();
    memory[LIST..LIST + 4 * MOST].fill(0xff);
    for (to, entry) in memory[LIST..].chunks_mut(4).zip(&entries) {
        to.copy_from_slice(entry);
    }
    for (record, group) in groups.iter().enumerate() {
        let count = entries.iter().filter(|e| e[0] == *group).count();
        memory[GROUP_LIST + record * 16 + 1] = count as u8;
    }
    memory[COUNT] = entries.len() as u8;
    memory[GROUPS] = groups.len() as u8;
}

/// What a frequency says about the steps in which it was found.
fn step(frequency: Option<u32>) -> u8 {
    match frequency {
        Some(f) if f % 6_250 == 0 => 2,
        Some(f) if f % 5_000 == 0 => 1,
        Some(f) if f % 2_500 == 0 => 0,
        _ => 1,
    }
}

impl Layout for Rows {
    // In which row a channel lies follows from the list, so its bytes cannot be named beforehand.
    fn places(&self, _: usize) -> Vec<Range<usize>> {
        Vec::new()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let at = row_of(memory, number)?;
        let row = &memory[row(at)];
        let name: String = row[NAME].iter().map(|b| char::from(*b)).collect();
        Some(Channel {
            name: name.trim_end_matches([' ', '\u{ff}']).into(),
            receive: Digits::Decimal.read(&row[RECEIVE])?,
            send: Digits::Decimal.read(&row[SEND]),
            receive_tone: read_tone(&row[RECEIVE_TONE]),
            send_tone: read_tone(&row[SEND_TONE]),
            power: if row[WAY] & HIGH != 0 {
                Power::High
            } else {
                Power::Low
            },
            wide: row[WAY] & WIDE != 0,
            scan: memory[SCANNED + at / 8] & 1 << (at % 8) != 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let Some(group) = groups(memory).first().copied() else {
            return;
        };
        let found = row_of(memory, number);
        let Some(channel) = channel else {
            if let Some(at) = found {
                memory[row(at)].fill(0xff);
                settle(memory);
            }
            return;
        };
        let free = (0..MOST).find(|at| memory[row(*at)][NUMBER] == 0xff);
        let Some(at) = found.or(free) else {
            return;
        };
        let bit = 1 << (at % 8);
        let scanned = &mut memory[SCANNED + at / 8];
        *scanned = *scanned & !bit | if channel.scan { bit } else { 0 };
        let row = &mut memory[row(at)];
        // Whatever is not known of a channel is as in an empty row.
        row.fill(0xff);
        row[NUMBER] = number as u8;
        row[GROUP] = group;
        row[NAME].fill(b' ');
        for (to, letter) in row[NAME].iter_mut().zip(channel.name.bytes()) {
            *to = letter;
        }
        row[RECEIVE].copy_from_slice(&Digits::Decimal.write(channel.receive));
        let send = channel.send.map(|s| Digits::Decimal.write(s));
        row[SEND].copy_from_slice(&send.unwrap_or([0xff; 4]));
        row[STEPS] = STEP | step(Some(channel.receive));
        row[STEPS + 1] = STEP | step(channel.send);
        row[RECEIVE_TONE].copy_from_slice(&tone_bytes(channel.receive_tone));
        row[SEND_TONE].copy_from_slice(&tone_bytes(channel.send_tone));
        row[WAY] &= !(HIGH | WIDE);
        row[WAY] |= if channel.power == Power::High {
            HIGH
        } else {
            0
        };
        row[WAY] |= if channel.wide { WIDE } else { 0 };
        settle(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        row_of(memory, number).is_none()
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(code, _) if code > 777)
    }

    fn can_skip(&self) -> bool {
        true
    }

    fn allows(&self, memory: &[u8], _: usize, _: &Channel) -> Result<(), String> {
        match groups(memory).is_empty() {
            true => Err(NO_GROUP.into()),
            false => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_follows_the_rows() {
        let mut memory = vec![0xff; PAGES + PAGE];
        let channel = Channel {
            name: "Depot 2".into(),
            receive: 445_512_500,
            send: Some(440_500_000),
            receive_tone: Tone::Dcs(23, true),
            send_tone: Tone::None,
            power: Power::High,
            wide: true,
            scan: false,
        };
        assert!(Rows.allows(&memory, 1, &channel).is_err());
        memory[GROUP_LIST..][..2].copy_from_slice(&[4, 0]);
        memory[GROUP_LIST + 16..][..2].copy_from_slice(&[2, 0]);
        // A channel of the other group lies in the first row.
        memory[row(0)][..2].copy_from_slice(&[5, 2]);
        Rows.write(&mut memory, 9, Some(&channel));
        Rows.write(&mut memory, 3, Some(&channel));
        let list = [2, 5, 1, 0, 4, 3, 0, 2, 4, 9, 0, 1, 0xff, 0xff, 0xff, 0xff];
        assert_eq!(memory[LIST..LIST + 16], list);
        assert_eq!((memory[GROUPS], memory[COUNT]), (2, 3));
        assert_eq!((memory[GROUP_LIST + 1], memory[GROUP_LIST + 17]), (2, 1));
        assert_eq!(memory[row(1)][STEPS..STEPS + 2], [0x32, 0x32]);
        assert_eq!(memory[row(1)][RECEIVE_TONE], [0x13, 0xa8]);
        assert_eq!(memory[SCANNED], 0xf9);
        assert_eq!(Rows.channel(&memory, 9), Some(channel));
        Rows.write(&mut memory, 9, None);
        assert_eq!(memory[LIST..LIST + 8], [2, 5, 1, 0, 4, 3, 0, 2]);
        assert_eq!(
            (memory[GROUPS], memory[COUNT], memory[GROUP_LIST + 1]),
            (2, 2, 1)
        );
    }
}
