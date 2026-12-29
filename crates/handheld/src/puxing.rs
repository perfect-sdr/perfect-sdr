// SPDX-License-Identifier: MPL-2.0

//! The Puxing PX-777 and PX-2R.
//!
//! Both are asked with words like many others. The first keeps its channels in rows that a table describes, with
//! the names elsewhere. The second counts its tones and codes in one list and has the name in the row.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone, read_frequency, write_frequency};
use crate::family::{Facts, Layout, Named, Speech};
use crate::program::{self, Hears, Words, YES};
use crate::table::{self, Flag, Names, Table};

const KIND: usize = 13;

pub(crate) const PX777: Facts = Facts {
    maker: "Puxing",
    model: "PX-777",
    numbers: 1..129,
    letters: 6,
    bands: &[
        (67_000_000, 72_000_000),
        (136_000_000, 174_000_000),
        (240_000_000, 260_000_000),
        (350_000_000, 390_000_000),
        (400_000_000, 520_000_000),
    ],
    is_coarse: false,
    has_power: true,
    can_only_listen: false,
    counts_tones: false,
    size: 0x0c60,
    read: &[0..0x0c60],
    // What says which one it is, and for which band.
    own: &[0x0c40..0x0c60],
    settings: &[],
    baud: 9600,
    piece: 8,
    block: 8,
    layout: &Table {
        start: 0,
        power: (KIND, 5, &[Power::Low, Power::High]),
        narrow: Flag::Bit(KIND, 4, false),
        scan: Flag::Bit(KIND, 3, true),
        names: Names::Apart(0x0850, 8),
        letters: 6,
        alphabet: b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-",
        // It may send while the channel is busy.
        fresh: &[
            0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 2, 0xf9, 0xff, 0xff,
        ],
        ..table::USUAL
    },
    speech: Speech::Words(Words {
        hello: &[b"\x02PROGRA"],
        steps: &[(b"M\x02", Hears::Name(8)), (&[YES], Hears::Word(&[YES]))],
        ..program::USUAL
    }),
    has_middle: false,
    has_small_letters: false,
    also: &["PX-328"],
    name: Named::Nowhere,
    is_fixed: false,
};

/// Which of the two a file of this length is: a byte says so.
pub(crate) fn is_px777(file: &[u8]) -> bool {
    matches!(file.get(0x080a..0x080c), Some([_, 0x3a] | [0xee, 0x38]))
}

const ROWS: usize = 0x10;
const ROW: usize = 16;
const FAR: usize = 4;
const HEARD: usize = 8;
const SENT: usize = 9;
/// Tones are counted from one, and the codes follow from here.
const CODES: u8 = 0x33;
const FLAGS: usize = 10;
const ABOVE: u8 = 1;
const BELOW: u8 = 2;
const SENT_TURNED: u8 = 0x20;
const HEARD_TURNED: u8 = 0x10;
const WIDE: u8 = 2;
const HIGH: u8 = 1;
/// A bit that the channels of the radio have set.
const USUAL: u8 = 8;
const NAME: Range<usize> = 11..16;
const LETTERS: &[u8] = b"0123456789- ABCDEFGHIJKLMNOPQRSTUVWXYZ +";
const SAME: &str = "This radio can only have the same tone or code in both directions, or a tone that is only sent";

pub(crate) const PX2R: Facts = Facts {
    model: "PX-2R",
    letters: 5,
    bands: &[(400_000_000, 500_000_000)],
    counts_tones: true,
    size: 0x0fe0,
    read: &[0..0x0fe0],
    own: &[],
    piece: 16,
    block: 16,
    layout: &Rows,
    speech: Speech::Words(Words {
        hello: &[b"PROGRAM\x02"],
        steps: &[(&[YES], Hears::Name(16))],
        ..program::USUAL
    }),
    also: &[],
    ..PX777
};

struct Rows;

impl Rows {
    fn row(number: usize) -> Range<usize> {
        let start = ROWS + (number - 1) * ROW;
        start..start + ROW
    }

    /// What it sends and what it waits for as the radio counts them, and how the code is turned: `None` if it
    /// cannot have that.
    fn squelch(channel: &Channel) -> Option<(u8, u8, u8)> {
        let place = |tone: Tone| tone.place().ok().map(|p| p.1);
        match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) => Some((0, 0, 0)),
            (tone @ Tone::Ctcss(_), Tone::None) => Some((place(tone)? + 1, 0, 0)),
            (send @ Tone::Ctcss(_), receive) if send == receive => {
                Some((place(send)? + 1, place(send)? + 1, 0))
            }
            (send @ Tone::Dcs(code, sent), Tone::Dcs(heard, turned)) if code == heard => {
                let code = place(send)? + CODES;
                let sent = if sent { SENT_TURNED } else { 0 };
                Some((code, code, sent | if turned { HEARD_TURNED } else { 0 }))
            }
            _ => None,
        }
    }
}

impl Layout for Rows {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![Self::row(number)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let row = &memory[Self::row(number)];
        let receive = read_frequency(&row[..4])?;
        let far = read_frequency(&row[FAR..FAR + 4]).unwrap_or(0);
        let flags = row[FLAGS];
        let (send_tone, receive_tone) = match row[SENT] {
            0 => (Tone::None, Tone::None),
            code @ CODES.. => (
                Tone::at(2 + u8::from(flags & SENT_TURNED != 0), code - CODES),
                Tone::at(2 + u8::from(flags & HEARD_TURNED != 0), code - CODES),
            ),
            tone => match row[HEARD] {
                0 => (Tone::at(1, tone - 1), Tone::None),
                _ => (Tone::at(1, tone - 1), Tone::at(1, tone - 1)),
            },
        };
        let letters = row[NAME].iter().take_while(|l| **l != 0xff);
        let letters = letters.map(|l| LETTERS.get(usize::from(*l)).copied().unwrap_or(b' '));
        let name: String = letters.map(char::from).collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: match flags >> 6 {
                ABOVE => receive.checked_add(far),
                BELOW => receive.checked_sub(far),
                _ => Some(receive),
            },
            receive_tone,
            send_tone,
            power: if flags & HIGH != 0 {
                Power::High
            } else {
                Power::Low
            },
            wide: flags & WIDE != 0,
            scan: true,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let is_new = self.is_free(memory, number);
        let row = &mut memory[Self::row(number)];
        let Some(channel) = channel else {
            row.fill(0xff);
            return;
        };
        if is_new {
            row.fill(0);
            row[FLAGS] = USUAL;
        }
        row[..4].copy_from_slice(&write_frequency(channel.receive));
        let send = channel.send.unwrap_or(channel.receive);
        row[FAR..FAR + 4].copy_from_slice(&write_frequency(send.abs_diff(channel.receive)));
        let way = match send {
            send if send > channel.receive => ABOVE,
            send if send < channel.receive => BELOW,
            _ => 0,
        };
        let (sent, heard, turned) = Self::squelch(channel).unwrap_or((0, 0, 0));
        row[SENT] = sent;
        row[HEARD] = heard;
        let wide = if channel.wide { WIDE } else { 0 };
        let high = if channel.power == Power::High {
            HIGH
        } else {
            0
        };
        row[FLAGS] = row[FLAGS] & 0x0c | way << 6 | turned | wide | high;
        let name = channel.name.trim_end();
        row[NAME].fill(0xff);
        for (to, letter) in row[NAME].iter_mut().zip(name.bytes()) {
            let letter = letter.to_ascii_uppercase();
            let at = LETTERS.iter().position(|s| *s == letter);
            *to = at.map_or(11, |a| a as u8);
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[Self::row(number)][..4] == [0xff; 4]
    }

    fn can_skip(&self) -> bool {
        false
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        Self::squelch(channel).map(|_| ()).ok_or(SAME.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_of_the_small_one() {
        let mut memory = vec![0xff; PX2R.size];
        let channel = Channel {
            name: "DB0-X".into(),
            receive: 462_550_000,
            send: Some(467_550_000),
            send_tone: Tone::Dcs(23, true),
            receive_tone: Tone::Dcs(23, false),
            power: Power::High,
            wide: true,
            scan: true,
        };
        assert!(Rows.fits(&channel).is_ok());
        Rows.write(&mut memory, 1, Some(&channel));
        assert_eq!(
            memory[0x10..0x20],
            [
                0, 0x50, 0x25, 0x46, 0, 0, 0x50, 0, 0x33, 0x33, 0x6b, 15, 13, 0, 10, 0x23
            ]
        );
        assert_eq!(Rows.channel(&memory, 1), Some(channel));
        Rows.write(&mut memory, 1, None);
        assert!(Rows.is_free(&memory, 1));
    }
}
