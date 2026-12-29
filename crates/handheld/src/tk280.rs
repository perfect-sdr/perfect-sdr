// SPDX-License-Identifier: MPL-2.0

//! Kenwood TK-280, TK-380, TK-780 and TK-880: radios of the trades with 250 named channels in groups.
//!
//! They give and take their memory in whole pages like the TK-760G. A channel has a number inside its group, and a
//! list says in which row of the memory each one lies. Here the channels of the first group are shown, and a new
//! channel goes into it. The channels of other groups stay as they are. Groups are made with the program of the
//! maker.

use std::ops::Range;

use crate::bf888s;
use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::program::{self, Hears, PAGE, Words, YES};
use crate::table::Digits;
use crate::tk760g::{read_tone, tone_bytes};

const SIZE: usize = 0x8000;
pub(crate) const MOST: usize = 250;
/// How many groups and how many channels are in use.
pub(crate) const GROUPS: usize = 0x0e;
pub(crate) const COUNT: usize = 0x0f;
/// One bit for each row, the lowest one first: whether its channel is scanned.
const SCANNED: usize = 0x60;
/// Four bytes for each channel in use: its group, its number in the group, the record of the group, and its row.
pub(crate) const LIST: usize = 0x300;
/// Sixteen bytes for each group: its number, how many channels it has, and its name.
pub(crate) const GROUP_LIST: usize = 0x1000;
const ROWS: usize = 0x2000;
pub(crate) const ROW: usize = 48;
/// In a row: its number in its group and the group.
pub(crate) const NUMBER: usize = 0;
pub(crate) const GROUP: usize = 1;
pub(crate) const NAME: Range<usize> = 2..12;
pub(crate) const RECEIVE: Range<usize> = 12..16;
pub(crate) const SEND: Range<usize> = 16..20;
/// The step of each frequency, with this in the upper half.
pub(crate) const STEPS: usize = 20;
pub(crate) const STEP: u8 = 0x30;
pub(crate) const RECEIVE_TONE: Range<usize> = 22..24;
pub(crate) const SEND_TONE: Range<usize> = 24..26;
pub(crate) const WAY: usize = 32;
pub(crate) const HIGH: u8 = 4;
pub(crate) const WIDE: u8 = 1;
pub(crate) const NO_GROUP: &str =
    "This radio has no group of channels yet. Make one with the program of its maker";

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
        size: SIZE,
        read: &[0..SIZE],
        own: &[0x5100..0x6000],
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
                (b"O", Hears::Word(b"")),
            ],
            names: name,
            end: b"E",
            is_even: true,
            pages: true,
            urges: true,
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

pub(crate) const TK280: Facts = facts("TK-280", &[b"P0280"], TWO_METRES);
pub(crate) const TK380: Facts = facts("TK-380", &[b"P0380"], SEVENTY);
pub(crate) const TK780: Facts = facts("TK-780", &[b"M0780"], TWO_METRES);
pub(crate) const TK880: Facts = facts("TK-880", &[b"M0880"], SEVENTY);

/// A memory with one group and nothing in it, as a new radio comes from its seller.
pub(crate) fn with_a_group(memory: &mut [u8]) {
    memory[GROUP_LIST..GROUP_LIST + 12].copy_from_slice(b"\x01\x00GROUP 1   ");
}

/// The first group, and where its record is.
fn group(memory: &[u8]) -> Option<(u8, u8)> {
    let records = memory[GROUP_LIST..GROUP_LIST + 16 * MOST].chunks(16);
    let numbers = records
        .enumerate()
        .map(|(at, record)| (record[0], at as u8));
    numbers.filter(|(number, _)| *number <= MOST as u8).min()
}

/// An entry of the list, if it is in use.
pub(crate) fn entry(memory: &[u8], at: usize) -> Option<[u8; 4]> {
    let entry: [u8; 4] = memory[LIST + at * 4..][..4].try_into().ok()?;
    (entry[0] != 0xff && entry[1] != 0xff).then_some(entry)
}

/// The row of a channel of the first group.
fn row_of(memory: &[u8], number: usize) -> Option<usize> {
    let (group, _) = group(memory)?;
    let entries = (0..MOST).filter_map(|at| entry(memory, at));
    let mut entries = entries.filter(|e| e[0] == group && usize::from(e[1]) == number);
    entries
        .next()
        .map(|e| usize::from(e[3]))
        .filter(|row| *row < MOST)
}

pub(crate) fn row(at: usize) -> Range<usize> {
    ROWS + at * ROW..ROWS + (at + 1) * ROW
}

/// Puts the list in order, and counts what follows from it.
fn settle(memory: &mut [u8]) {
    let mut entries: Vec<[u8; 4]> = (0..MOST).filter_map(|at| entry(memory, at)).collect();
    entries.sort_by_key(|e| (e[0], e[1]));
    memory[LIST..LIST + 4 * MOST].fill(0xff);
    for (to, entry) in memory[LIST..].chunks_mut(4).zip(&entries) {
        to.copy_from_slice(entry);
    }
    let mut groups: Vec<u8> = entries.iter().map(|e| e[0]).collect();
    groups.dedup();
    memory[GROUPS] = groups.len() as u8;
    memory[COUNT] = entries.len() as u8;
    for record in memory[GROUP_LIST..GROUP_LIST + 16 * MOST].chunks_mut(16) {
        if record[0] <= MOST as u8 {
            record[1] = entries.iter().filter(|e| e[0] == record[0]).count() as u8;
        }
    }
}

/// What a frequency says about the steps in which it was found.
fn step(frequency: Option<u32>) -> u8 {
    match frequency {
        Some(f) if f % 12_500 == 0 => 5,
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
        let Some((group, record)) = group(memory) else {
            return;
        };
        let found = row_of(memory, number);
        let Some(channel) = channel else {
            if let Some(at) = found {
                memory[row(at)].fill(0xff);
                let is_it = |e: [u8; 4]| e[0] == group && usize::from(e[1]) == number;
                if let Some(place) = (0..MOST).find(|at| entry(memory, *at).is_some_and(is_it)) {
                    memory[LIST + place * 4..][..4].fill(0xff);
                }
                settle(memory);
            }
            return;
        };
        let at = match found {
            Some(at) => at,
            None => {
                let used: Vec<u8> = (0..MOST)
                    .filter_map(|at| entry(memory, at))
                    .map(|e| e[3])
                    .collect();
                let free = (0..MOST).find(|at| !used.contains(&(*at as u8)));
                let place = (0..MOST).find(|at| entry(memory, *at).is_none());
                let (Some(free), Some(place)) = (free, place) else {
                    return;
                };
                let entry = [group, number as u8, record, free as u8];
                memory[LIST + place * 4..][..4].copy_from_slice(&entry);
                free
            }
        };
        let bit = 1 << (at % 8);
        let scanned = &mut memory[SCANNED + at / 8];
        *scanned = *scanned & !bit | if channel.scan { bit } else { 0 };
        let row = &mut memory[row(at)];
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
        match group(memory) {
            Some(_) => Ok(()),
            None => Err(NO_GROUP.into()),
        }
    }

    fn alphabet(&self) -> &'static [u8] {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789 _-*()/\\+=."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_finds_its_row() {
        let mut memory = vec![0xff; SIZE];
        let channel = Channel {
            name: "Depot 2".into(),
            receive: 155_506_250,
            send: None,
            receive_tone: Tone::None,
            send_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: false,
            scan: true,
        };
        assert!(Rows.allows(&memory, 1, &channel).is_err());
        memory[GROUP_LIST + 16..][..2].copy_from_slice(&[7, 0]);
        memory[GROUP_LIST + 32..][..2].copy_from_slice(&[3, 1]);
        // A channel of another group lies in the first row.
        memory[LIST..LIST + 4].copy_from_slice(&[7, 5, 1, 0]);
        memory[row(0)].fill(0);
        assert_eq!(Rows.allows(&memory, 1, &channel), Ok(()));
        Rows.write(&mut memory, 9, Some(&channel));
        Rows.write(&mut memory, 2, Some(&channel));
        assert_eq!(
            memory[LIST..LIST + 16],
            [3, 2, 2, 2, 3, 9, 2, 1, 7, 5, 1, 0, 0xff, 0xff, 0xff, 0xff]
        );
        assert_eq!((memory[GROUPS], memory[COUNT]), (2, 3));
        assert_eq!(memory[GROUP_LIST + 32 + 1], 2);
        assert_eq!(memory[row(1)][STEPS..STEPS + 2], [0x32, 0x31]);
        assert_eq!(Rows.channel(&memory, 9), Some(channel));
        assert_eq!(Rows.channel(&memory, 5), None);
        Rows.write(&mut memory, 9, None);
        assert_eq!(
            memory[LIST..LIST + 12],
            [3, 2, 2, 2, 7, 5, 1, 0, 0xff, 0xff, 0xff, 0xff]
        );
        assert_eq!(
            (memory[GROUPS], memory[COUNT], memory[GROUP_LIST + 32 + 1]),
            (2, 2, 1)
        );
        assert!(memory[row(1)].iter().all(|b| *b == 0xff));
    }
}
