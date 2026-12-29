// SPDX-License-Identifier: MPL-2.0

//! Kenwood TK-260G to TK-388G and TK-760G to TK-868G: radios of the trades with up to 128 named channels in groups.
//!
//! They give and take their memory in whole pages by number, and an empty page is said with one letter. Beside the
//! channels the memory holds lists of which channel is in which group, and how many there are. These are made anew
//! whenever a channel changes. A new channel goes into the first group. The memory says which one of its kind a
//! radio is, and how many channels and which frequencies it has follows from that.

use std::ops::Range;

use crate::bf888s;
use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::program::{self, Words};
use crate::table::Digits;

const SIZE: usize = 0x8000;
use crate::program::PAGE;
/// How many groups and how many channels are in use.
const GROUPS: usize = 0x0e;
const COUNT: usize = 0x0f;
/// One bit for each channel, the lowest one first: whether it is scanned.
const SCANNED: usize = 0x70;
/// Which one it is: five letters and a byte.
const KIND: Range<usize> = 0xa7..0xad;
/// Four bytes for each channel in use: its group, its place in the group, the group counted from 0, and its row.
const LIST: Range<usize> = 0x300..0x500;
/// Sixteen bytes for each group in use: its number and how many channels it has.
const GROUP_LIST: Range<usize> = 0x1000..0x2000;
const ROWS: usize = 0x2000;
const ROW: usize = 48;
const MOST: usize = 128;
/// Five bytes for each channel in use, one after the other, about calling with tones.
const CALLS: usize = 0x7000;
const NO_CALL: [u8; 5] = [0, 0xf0, 0xff, 0xff, 0xff];
/// In a row: its place in its group and the group.
const PLACE: usize = 0;
const GROUP: usize = 1;
const NAME: Range<usize> = 2..10;
const RECEIVE: Range<usize> = 12..16;
const SEND: Range<usize> = 16..20;
/// Two bytes that a channel needs, and what they are in a new one.
const NEEDED: Range<usize> = 20..22;
const USUAL: [u8; 2] = [0x35, 0x32];
const RECEIVE_TONE: Range<usize> = 22..24;
const SEND_TONE: Range<usize> = 24..26;
const WAY: usize = 32;
const HIGH: u8 = 4;
const WIDE: u8 = 1;
/// From here on a tone is a code, and with this bit it is upside down. Files that the program of the maker wrote
/// have it so. Another program adds something else for one that is upside down, which the radio may not know.
const CODE: u16 = 0x2800;
const TURNED: u16 = 0x8000;

pub(crate) struct Rows;

const fn facts(
    model: &'static str,
    name: &'static [&'static [u8]],
    bands: &'static [(u32, u32)],
    fixed: usize,
) -> Facts {
    Facts {
        maker: "Kenwood",
        model,
        numbers: 1..MOST + 1,
        letters: 8,
        bands,
        is_coarse: false,
        can_only_listen: true,
        size: SIZE,
        read: &[0..SIZE],
        own: if fixed == 0x5200 {
            &[0x5200..0x5f00]
        } else {
            &[0x5900..0x5f00]
        },
        settings: &[],
        baud: 9600,
        piece: PAGE,
        block: PAGE,
        layout: &Rows,
        speech: Speech::Words(Words {
            names: name,
            end: b"E",
            is_even: true,
            pages: true,
            ..program::USUAL
        }),
        has_small_letters: false,
        also: &[],
        name: Named::Nowhere,
        ..bf888s::FACTS
    }
}

pub(crate) const TK260G: Facts = facts("TK-260G", &[b"P2600"], &[(130560000, 180960000)], 0x5200);
pub(crate) const TK270G: Facts = facts("TK-270G", &[b"P2700"], &[(130560000, 180960000)], 0x5900);
pub(crate) const TK272G: Facts = facts("TK-272G", &[b"P2720"], &[(130560000, 180960000)], 0x5900);
pub(crate) const TK278G: Facts = facts("TK-278G", &[b"P2780"], &[(130560000, 180960000)], 0x5900);
pub(crate) const TK360G: Facts = facts("TK-360G", &[b"P3600"], &[(386880000, 532480000)], 0x5900);
pub(crate) const TK370G: Facts = facts("TK-370G", &[b"P3700"], &[(386880000, 540800000)], 0x5900);
pub(crate) const TK372G: Facts = facts("TK-372G", &[b"P3720"], &[(386880000, 532480000)], 0x5900);
pub(crate) const TK378G: Facts = facts("TK-378G", &[b"P3780"], &[(384000000, 532480000)], 0x5900);
pub(crate) const TK388G: Facts = facts("TK-388G", &[b"P3880"], &[(336000000, 384800000)], 0x5900);
pub(crate) const TK760G: Facts = facts("TK-760G", &[b"M7600"], &[(130560000, 180960000)], 0x5900);
pub(crate) const TK762G: Facts = facts("TK-762G", &[b"M7620"], &[(130560000, 178880000)], 0x5900);
pub(crate) const TK768G: Facts = facts("TK-768G", &[b"M7680"], &[(130560000, 180960000)], 0x5900);
pub(crate) const TK860G: Facts = facts("TK-860G", &[b"M8600"], &[(384000000, 540800000)], 0x5900);
pub(crate) const TK862G: Facts = facts("TK-862G", &[b"M8620"], &[(422400000, 532480000)], 0x5900);
pub(crate) const TK868G: Facts = facts("TK-868G", &[b"M8680"], &[(336000000, 509600000)], 0x5900);

/// How many channels, and the lowest and the highest frequency in MHz, of each one that is known, by the byte behind
/// its name.
type Kinds = &'static [(u8, usize, u32, u32)];

const KINDS: &[(&[u8; 5], Family, Kinds)] = &[
    (
        b"P2600",
        Family::Tk260g,
        &[
            (0x05, 8, 136, 150),
            (0x55, 8, 136, 150),
            (0x54, 8, 146, 174),
            (0x04, 8, 150, 174),
            (0x14, 8, 150, 174),
            (0x24, 8, 150, 174),
        ],
    ),
    (
        b"P2700",
        Family::Tk270g,
        &[
            (0x05, 128, 136, 150),
            (0x24, 128, 146, 174),
            (0x54, 128, 146, 174),
            (0x04, 128, 150, 174),
            (0x14, 128, 150, 174),
        ],
    ),
    (
        b"P2720",
        Family::Tk272g,
        &[(0x05, 32, 136, 174), (0x04, 32, 150, 174)],
    ),
    (
        b"P2780",
        Family::Tk278g,
        &[
            (0x15, 16, 136, 150),
            (0x35, 128, 136, 150),
            (0x14, 16, 150, 174),
            (0x34, 128, 150, 174),
        ],
    ),
    (
        b"P3600",
        Family::Tk360g,
        &[
            (0x09, 8, 403, 430),
            (0x19, 8, 403, 430),
            (0x59, 8, 403, 430),
            (0x29, 8, 406, 430),
            (0x26, 8, 440, 470),
            (0x56, 8, 440, 470),
            (0x06, 8, 450, 470),
            (0x16, 8, 450, 470),
            (0x07, 8, 470, 490),
            (0x17, 8, 470, 490),
            (0x08, 8, 490, 512),
        ],
    ),
    (
        b"P3700",
        Family::Tk370g,
        &[
            (0x09, 128, 403, 430),
            (0x19, 128, 403, 430),
            (0x26, 128, 440, 470),
            (0x56, 128, 440, 470),
            (0x06, 128, 450, 470),
            (0x16, 128, 450, 470),
            (0x07, 128, 470, 490),
            (0x17, 128, 470, 490),
            (0x08, 128, 490, 512),
            (0x18, 128, 490, 520),
        ],
    ),
    (
        b"P3720",
        Family::Tk372g,
        &[
            (0x09, 32, 403, 430),
            (0x06, 32, 450, 470),
            (0x07, 32, 470, 490),
            (0x08, 32, 490, 512),
        ],
    ),
    (
        b"P3780",
        Family::Tk378g,
        &[
            (0x17, 16, 400, 420),
            (0x39, 128, 403, 430),
            (0x16, 16, 450, 470),
            (0x36, 128, 490, 512),
        ],
    ),
    (b"P3880", Family::Tk388g, &[(0x1b, 128, 350, 370)]),
    (
        b"M7600",
        Family::Tk760g,
        &[
            (0x05, 128, 136, 162),
            (0x04, 128, 148, 174),
            (0x14, 128, 148, 174),
            (0x54, 128, 148, 174),
        ],
    ),
    (
        b"M7620",
        Family::Tk762g,
        &[
            (0x05, 8, 136, 162),
            (0x04, 8, 148, 172),
            (0x24, 8, 148, 172),
            (0x54, 8, 148, 172),
        ],
    ),
    (
        b"M7680",
        Family::Tk768g,
        &[
            (0x15, 8, 136, 162),
            (0x35, 128, 136, 162),
            (0x14, 8, 148, 174),
            (0x34, 128, 148, 174),
        ],
    ),
    (
        b"M8600",
        Family::Tk860g,
        &[
            (0x08, 128, 400, 430),
            (0x18, 128, 400, 430),
            (0x06, 128, 450, 490),
            (0x16, 128, 450, 490),
            (0x07, 128, 485, 512),
            (0x17, 128, 485, 520),
        ],
    ),
    (
        b"M8620",
        Family::Tk862g,
        &[
            (0x26, 8, 440, 470),
            (0x56, 8, 440, 470),
            (0x06, 8, 450, 490),
            (0x07, 8, 485, 512),
        ],
    ),
    (
        b"M8680",
        Family::Tk868g,
        &[
            (0x3b, 128, 350, 390),
            (0x38, 128, 400, 430),
            (0x18, 8, 400, 490),
            (0x36, 128, 450, 490),
        ],
    ),
];

/// How many channels one has, and its lowest and highest frequency in MHz.
type One = (usize, u32, u32);

/// What the memory says it is, and what is known of it.
fn kind(memory: &[u8]) -> Option<(Family, Option<One>)> {
    let kind = memory.get(KIND)?;
    let known = KINDS.iter().find(|k| kind[..5].eq_ignore_ascii_case(k.0))?;
    let one = known.2.iter().find(|k| k.0 == kind[5]);
    Some((known.1, one.map(|k| (k.1, k.2, k.3))))
}

/// Which one a file without a note is of.
pub(crate) fn told(file: &[u8]) -> Option<Family> {
    kind(file).filter(|_| file.len() == SIZE).map(|k| k.0)
}

fn row(number: usize) -> Range<usize> {
    let start = ROWS + (number - 1) * ROW;
    start..start + ROW
}

pub(crate) fn read_tone(bytes: &[u8]) -> Tone {
    let number = u16::from_le_bytes([bytes[0], bytes[1]]);
    match number {
        0xffff => Tone::None,
        CODE.. => {
            let code = number & 0x7ff;
            let digits = (code >> 6) * 100 + (code >> 3 & 7) * 10 + (code & 7);
            Tone::Dcs(digits, number & TURNED != 0)
        }
        _ => Tone::Ctcss(number),
    }
}

pub(crate) fn tone_bytes(tone: Tone) -> [u8; 2] {
    let number = match tone {
        Tone::None => 0xffff,
        Tone::Ctcss(tenths) => tenths,
        Tone::Dcs(code, is_turned) => {
            let number = ((code / 100) << 6) | ((code / 10 % 10) << 3) | (code % 10);
            CODE | number | if is_turned { TURNED } else { 0 }
        }
    };
    number.to_le_bytes()
}

/// Makes the lists and the numbers that follow from the channels.
fn settle(memory: &mut [u8]) {
    // The groups in the order in which the channels name them, each with the rows of its channels.
    let mut groups: Vec<(u8, Vec<u8>)> = Vec::new();
    let most = match kind(memory) {
        Some((_, Some((most, ..)))) => most,
        _ => MOST,
    };
    for at in 0..most {
        let row = &memory[row(at + 1)];
        let group = row[GROUP];
        if row[PLACE] == 0xff || group == 0xff || group == 0 {
            continue;
        }
        match groups.iter_mut().find(|g| g.0 == group) {
            Some(found) => found.1.push(at as u8),
            None => groups.push((group, vec![at as u8])),
        }
    }
    let count: usize = groups.iter().map(|g| g.1.len()).sum();
    memory[COUNT] = count as u8;
    memory[GROUPS] = groups.len() as u8;
    memory[LIST].fill(0xff);
    let entries = groups.iter().flat_map(|(group, rows)| {
        let entry = |(place, row): (usize, &u8)| [*group, place as u8 + 1, *group - 1, *row];
        rows.iter().enumerate().map(entry)
    });
    for (to, entry) in memory[LIST].chunks_mut(4).zip(entries) {
        to.copy_from_slice(&entry);
    }
    memory[GROUP_LIST].fill(0xff);
    groups.sort_by_key(|g| g.0);
    for (to, (group, rows)) in memory[GROUP_LIST].chunks_mut(16).zip(&groups) {
        to[0] = *group;
        to[1] = rows.len() as u8;
    }
    for (place, call) in memory[CALLS..CALLS + 5 * most].chunks_mut(5).enumerate() {
        call.copy_from_slice(if place < count { &NO_CALL } else { &[0xff; 5] });
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        vec![(SCANNED + (number - 1) / 8, 1 << ((number - 1) % 8))]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        // What lies behind the last channel of a smaller one is not shown by the radio either.
        if let Some((_, Some((count, ..)))) = kind(memory)
            && number > count
        {
            return None;
        }
        let row = &memory[row(number)];
        let name = row[NAME].iter().take_while(|b| **b != 0xff);
        let name: String = name.map(|b| char::from(*b)).collect();
        Some(Channel {
            name: name.trim_end().into(),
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
            scan: memory[SCANNED + (number - 1) / 8] & 1 << ((number - 1) % 8) != 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let bit = 1 << ((number - 1) % 8);
        match channel {
            None => memory[row(number)].fill(0xff),
            Some(channel) => {
                let scanned = &mut memory[SCANNED + (number - 1) / 8];
                *scanned = *scanned & !bit | if channel.scan { bit } else { 0 };
                let row = &mut memory[row(number)];
                row[RECEIVE].copy_from_slice(&Digits::Decimal.write(channel.receive));
                if row[NEEDED.start] == 0xff {
                    row[NEEDED].copy_from_slice(&USUAL);
                }
                let send = channel.send.map(|s| Digits::Decimal.write(s));
                row[SEND].copy_from_slice(&send.unwrap_or([0xff; 4]));
                row[RECEIVE_TONE].copy_from_slice(&tone_bytes(channel.receive_tone));
                row[SEND_TONE].copy_from_slice(&tone_bytes(channel.send_tone));
                row[NAME].fill(b' ');
                for (to, letter) in row[NAME].iter_mut().zip(channel.name.bytes()) {
                    *to = letter;
                }
                row[WAY] &= !(HIGH | WIDE);
                row[WAY] |= if channel.power == Power::High {
                    HIGH
                } else {
                    0
                };
                row[WAY] |= if channel.wide { WIDE } else { 0 };
                if row[PLACE] == 0xff {
                    row[PLACE] = number as u8 - 1;
                    row[GROUP] = 1;
                }
            }
        }
        settle(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[row(number)][RECEIVE.start] == 0xff
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(code, _) if code > 777)
    }

    fn can_skip(&self) -> bool {
        true
    }

    fn allows(&self, memory: &[u8], number: usize, channel: &Channel) -> Result<(), String> {
        let Some((_, Some((count, low, high)))) = kind(memory) else {
            return Ok(());
        };
        if number > count {
            return Err(format!("This radio only has the channels 1 to {count}"));
        }
        let is_in = |f: u32| (low * 960_000..=high * 1_040_000).contains(&f);
        if is_in(channel.receive) && channel.send.is_none_or(is_in) {
            return Ok(());
        }
        Err(format!("This radio is built for {low} to {high} MHz"))
    }

    fn alphabet(&self) -> &'static [u8] {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 _-*()/\\+="
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_follow_the_channels() {
        let mut memory = vec![0xff; SIZE];
        memory[KIND].copy_from_slice(b"M7680\x15");
        assert_eq!(told(&memory), Some(Family::Tk768g));
        let channel = Channel {
            name: "DEPOT 2".into(),
            receive: 155_500_000,
            send: Some(150_900_000),
            receive_tone: Tone::Dcs(754, true),
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: true,
            scan: true,
        };
        assert!(Rows.allows(&memory, 9, &channel).is_err());
        assert_eq!(Rows.allows(&memory, 8, &channel), Ok(()));
        Rows.write(&mut memory, 3, Some(&channel));
        Rows.write(&mut memory, 2, Some(&channel));
        assert_eq!(Rows.channel(&memory, 3), Some(channel));
        assert_eq!(memory[row(3)][RECEIVE_TONE], [0xec, 0xa9]);
        assert_eq!((memory[GROUPS], memory[COUNT]), (1, 2));
        assert_eq!(
            memory[LIST][..12],
            [1, 1, 0, 1, 1, 2, 0, 2, 0xff, 0xff, 0xff, 0xff]
        );
        assert_eq!(memory[GROUP_LIST][..3], [1, 2, 0xff]);
        assert_eq!(
            memory[CALLS..][..11],
            [0, 0xf0, 0xff, 0xff, 0xff, 0, 0xf0, 0xff, 0xff, 0xff, 0xff]
        );
        Rows.write(&mut memory, 3, None);
        assert_eq!((memory[GROUPS], memory[COUNT]), (1, 1));
        assert_eq!(memory[LIST][..8], [1, 1, 0, 1, 0xff, 0xff, 0xff, 0xff]);
    }
}
