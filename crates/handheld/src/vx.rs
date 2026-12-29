// SPDX-License-Identifier: MPL-2.0

//! The Yaesu VX-6, VX-3 and FT-1802M, which copy their memory like the others in `yaesu.rs`.
//!
//! A channel has 18 bytes with its name in them. Whether it is there, and whether the radio passes it when it scans,
//! is in four bits of a list of its own. Frequencies are whole kHz; the half kHz of the channels 12.5 kHz apart is
//! kept beside them. The FT-1802M for cars has the rows of the VX-6 without that half kHz, which it adds by itself.

use std::ops::Range;

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Layout, Named, Speech};
use crate::yaesu::{Copied, Hand, Parts};

const NUMBERS: Range<usize> = 1..1000;
const SIZE: usize = 0x7f4b;
/// The sum of everything before it.
const SUM: usize = SIZE - 1;
/// Four bits for each channel, the lower ones for the first of two.
const MARKS: usize = 0x1eca;
const SHOWN_ONE: u8 = 1;
const THERE: u8 = 2;
const PASSED: u8 = 4;
const ROWS: usize = 0x21ca;
const ROW: usize = 18;

/// The tenths of a kHz that go on top of the frequency, and whether it is narrow.
const FINE: usize = 0;
const NARROW: u8 = 0x20;
/// The mode in two bits, the way to the frequency it sends on in two, and the step.
const WAY: usize = 1;
const BELOW: u8 = 1;
const ABOVE: u8 = 2;
const WRITTEN: u8 = 3;
const RECEIVE: usize = 2;
/// The power in the highest two bits and which tones count in the lowest three.
const SQUELCH: usize = 5;
const NAME: Range<usize> = 6..12;
const DISTANCE: usize = 12;
const TONE: usize = 15;
const CODE: usize = 16;
/// From the lowest to the highest. Two of them are in the middle.
const POWERS: [Power; 4] = [Power::Low, Power::Middle, Power::Middle, Power::High];
const SPACE: u8 = 36;
/// The step of 12.5 kHz.
const TWELVE: u8 = 2;

const SHOWN: &[u8; 66] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-/?[]u_\0\0\0\0\0\0\0\0\0$%%\0*#.|=\\o@";
const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-/?[]_$%*#.|=@";

pub(crate) struct Vx6 {
    first: usize,
    marks: usize,
    rows: usize,
    sum: usize,
    shown: &'static [u8],
    alphabet: &'static [u8],
    /// The FT-1802M.
    is_car: bool,
}

const SIX: Vx6 = Vx6 {
    first: NUMBERS.start,
    marks: MARKS,
    rows: ROWS,
    sum: SUM,
    shown: SHOWN,
    alphabet: ALPHABET,
    is_car: false,
};

const CAR_SIZE: usize = 8011;

const CAR: Vx6 = Vx6 {
    first: 0,
    marks: 0x06ea,
    rows: 0x076a,
    sum: CAR_SIZE - 1,
    shown: b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-/?()?_",
    alphabet: b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-/?()_",
    is_car: true,
};

/// The car radio says with this bit that the step was chosen, and ends a name with this.
const CHOSEN: u8 = 0x40;
const END: u8 = 0xff;

const HAND: Hand = Hand {
    prepare: "Switch the radio on while you hold F/W, so that it shows CLONE",
    give: "Press BAND on the radio",
    take: "Press V/M on the radio so that it shows WAIT",
};

pub(crate) const VX6: Facts = Facts {
    maker: "Yaesu",
    model: "VX-6",
    numbers: NUMBERS,
    letters: 6,
    bands: &[(500_000, 998_990_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: false,
    counts_tones: true,
    size: SIZE,
    read: &[0..SIZE],
    own: &[],
    settings: &[],
    baud: 19200,
    piece: 64,
    // The memory has no whole number of rows of any length.
    block: 1,
    layout: &SIX,
    speech: Speech::Copied(&Copied {
        model: b"AH021",
        parts: Parts::Rest(&[10], 16),
        is_slow: false,
        hand: HAND,
    }),
    has_middle: true,
    has_small_letters: false,
    also: &[],
    name: Named::Inside,
    is_fixed: false,
};

/// Six digits of kHz.
pub(crate) fn khz(bytes: &[u8]) -> Option<u32> {
    let mut digits = bytes[..3].iter().flat_map(|b| [b >> 4, b & 0x0f]);
    digits.try_fold(0, |sum, d| (d < 10).then_some(sum * 10 + u32::from(d)))
}

pub(crate) fn khz_bytes(khz: u32) -> [u8; 3] {
    let two = |place: u32| (((khz / place / 10 % 10) << 4) | (khz / place % 10)) as u8;
    [two(10_000), two(100), two(1)]
}

/// Whether a frequency is between the steps of 5 kHz on those of 12.5 kHz.
pub(crate) fn is_between(frequency: u32) -> bool {
    frequency.is_multiple_of(12_500) && !frequency.is_multiple_of(5000)
}

/// A frequency with the tenths of a kHz that are kept beside it. They only count where they lead between the steps.
fn with_tenths(khz: u32, tenths: u8) -> u32 {
    let frequency = khz * 1000;
    let finer = frequency + u32::from(tenths) * 100;
    if is_between(finer) { finer } else { frequency }
}

/// What a frequency needs beside its kHz. `None` if the radio cannot have it.
fn tenths(frequency: u32) -> Option<u8> {
    match frequency % 1000 {
        0 => Some(0),
        rest if is_between(frequency) => Some((rest / 100) as u8),
        _ => None,
    }
}

/// A distance in kHz. The radio leaves out what is behind them where the steps of 12.5 and 6.25 kHz need more.
pub(crate) fn distance(khz: u32) -> u32 {
    let near = khz * 1000;
    let finer = [500, 250, 750].into_iter().map(|more| near + more);
    finer
        .into_iter()
        .find(|f| f.is_multiple_of(6250))
        .unwrap_or(near)
}

/// Whether the radio can keep this as a distance, which it does up to 100 MHz.
fn is_near(far: u32) -> bool {
    far < 100_000_000 && distance(far / 1000) == far
}

pub(crate) const FT1802: Facts = Facts {
    model: "FT-1802M",
    numbers: 0..200,
    bands: &[(137_000_000, 174_000_000)],
    size: CAR_SIZE,
    read: &[0..CAR_SIZE],
    layout: &CAR,
    speech: Speech::Copied(&Copied {
        model: b"AH023",
        parts: Parts::Rest(&[10], 8),
        is_slow: false,
        hand: Hand {
            prepare: "Switch the radio on while you hold LOW",
            give: "Press MHz on the radio",
            take: "Press D/MR on the radio so that it shows WAIT",
        },
    }),
    ..VX6
};

impl Vx6 {
    fn row(&self, number: usize) -> usize {
        self.rows + (number - self.first) * ROW
    }

    /// The byte with the four bits of this channel, and how far they are shifted.
    fn marks(&self, number: usize) -> (usize, u8) {
        let place = number - self.first;
        (self.marks + place / 2, (place % 2 * 4) as u8)
    }

    fn mark(&self, memory: &[u8], number: usize) -> u8 {
        let (at, shift) = self.marks(number);
        memory[at] >> shift & 0x0f
    }

    fn sums(&self, memory: &mut [u8]) {
        let sum = memory[..self.sum]
            .iter()
            .fold(0u8, |sum, b| sum.wrapping_add(*b));
        memory[self.sum] = sum;
    }
}

impl Layout for Vx6 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = self.row(number);
        vec![row..row + ROW]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let (at, shift) = self.marks(number);
        vec![(at, 0x0f << shift)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = self.mark(memory, number);
        if mark & SHOWN_ONE == 0 || mark & THERE == 0 {
            return None;
        }
        let row = &memory[self.row(number)..][..ROW];
        let fine = row[FINE] & 0x0f;
        // The car radio has whole kHz alone and knows what is missing.
        let with_tenths = |khz: u32, fine: u8| match self.is_car {
            true => distance(khz),
            false => with_tenths(khz, fine),
        };
        let receive = Some(with_tenths(khz(&row[RECEIVE..])?, fine)).filter(|f| *f > 0)?;
        let far = khz(&row[DISTANCE..]).unwrap_or(0);
        let send = match row[WAY] >> 4 & 3 {
            BELOW => receive.checked_sub(distance(far)),
            ABOVE => receive.checked_add(distance(far)),
            WRITTEN => Some(with_tenths(far, fine)),
            _ => Some(receive),
        };
        let tone = Tone::at(1, row[TONE] & 0x3f);
        let code = Tone::at(2, row[CODE] & 0x7f);
        let (send_tone, receive_tone) = match row[SQUELCH] & 7 {
            1 => (tone, Tone::None),
            // One of them opens when the tone is missing, which is kept as it is.
            2 | 4 => (tone, tone),
            3 => (code, code),
            5 => (code, Tone::None),
            6 => (tone, code),
            7 => (code, tone),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter().take_while(|l| **l != 0xff);
        let letters = letters.filter_map(|l| self.shown.get(usize::from(*l & 0x7f)));
        let name: String = letters
            .filter(|l| **l != 0)
            .map(|l| char::from(*l))
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send,
            receive_tone,
            send_tone,
            power: POWERS[usize::from(row[SQUELCH] >> 6)],
            wide: row[FINE] & NARROW == 0,
            scan: mark & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let (at, shift) = self.marks(number);
        let Some(channel) = channel else {
            // It stays where it is and is only not shown any more.
            let shown = if self.is_car { THERE } else { SHOWN_ONE };
            memory[at] &= !(shown << shift);
            self.sums(memory);
            return;
        };
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let place = self.row(number);
        let row = &mut memory[place..place + ROW];
        if is_new {
            row[FINE] = 0;
            row[WAY] = 0;
            row[SQUELCH] &= 0xc7;
            row[17] = 0;
        }
        // A row that was never used has no tone that the radio knows.
        if is_new && self.is_car {
            row[TONE] = 8;
            row[CODE] = 0;
        }
        row[FINE] = row[FINE] & !NARROW | if channel.wide { 0 } else { NARROW };
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let (way, kept) = match send {
            _ if far == 0 => (0, 0),
            _ if is_near(far) && send > channel.receive => (ABOVE, far),
            _ if is_near(far) => (BELOW, far),
            _ => (WRITTEN, send),
        };
        // One number serves both frequencies. It only counts where it leads between the steps.
        let fine = match way {
            WRITTEN => [channel.receive, send].into_iter().filter_map(tenths).max(),
            _ => tenths(channel.receive),
        };
        let fine = fine.unwrap_or(0);
        if self.is_car {
            row[FINE] = row[FINE] & !CHOSEN | if fine != 0 { CHOSEN } else { 0 };
        } else {
            row[FINE] = row[FINE] & 0xf0 | fine;
        }
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(channel.receive / 1000));
        if is_new || (channel.send, channel.receive) != (old.send, old.receive) {
            row[WAY] = row[WAY] & !0x30 | way << 4;
            row[DISTANCE..DISTANCE + 3].copy_from_slice(&khz_bytes(kept / 1000));
        }
        if fine != 0 {
            row[WAY] = row[WAY] & 0xf0 | TWELVE;
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_new || tones != (old.send_tone, old.receive_tone) {
            let is_code = |tone: Tone| matches!(tone, Tone::Dcs(..));
            let (send, receive) = tones;
            let squelch = match (send, receive) {
                (Tone::None, _) => 0,
                (_, Tone::None) if is_code(send) => 5,
                (_, Tone::None) => 1,
                _ => match (is_code(send), is_code(receive)) {
                    (false, false) => 2,
                    (true, true) => 3,
                    (false, true) => 6,
                    (true, false) => 7,
                },
            };
            row[SQUELCH] = row[SQUELCH] & !7 | squelch;
            for tone in [receive, send] {
                match tone.place() {
                    Ok((1, at)) => row[TONE] = row[TONE] & 0xc0 | at,
                    Ok((2, at)) => row[CODE] = row[CODE] & 0x80 | at,
                    _ => {}
                }
            }
        }
        if is_new || channel.power != old.power {
            let power = POWERS.iter().rposition(|p| *p == channel.power);
            row[SQUELCH] = row[SQUELCH] & 0x3f | (power.unwrap_or(3) as u8) << 6;
        }
        if is_new || channel.name != old.name {
            row[NAME].fill(if self.is_car { END } else { SPACE });
            for (to, letter) in row[NAME].iter_mut().zip(channel.name.trim_end().bytes()) {
                let at = self
                    .shown
                    .iter()
                    .position(|s| *s == letter.to_ascii_uppercase());
                *to = at.map_or(SPACE, |a| a as u8);
            }
            if !channel.name.trim().is_empty() {
                row[NAME.start] |= 0x80;
            }
        }
        let mut mark = self.mark(memory, number) | SHOWN_ONE | THERE;
        mark = mark & !PASSED | if channel.scan { 0 } else { PASSED };
        memory[at] = memory[at] & !(0x0f << shift) | mark << shift;
        self.sums(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let mark = self.mark(memory, number);
        mark & SHOWN_ONE == 0 || mark & THERE == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        if tenths(channel.receive).is_none() || (!is_near(far) && tenths(send).is_none()) {
            return Err("The radio only has frequencies in steps of 5 and 12.5 kHz".into());
        }
        let is_code = |tone: Tone| matches!(tone, Tone::Dcs(..));
        let (send, receive) = (channel.send_tone, channel.receive_tone);
        let problem = match (send, receive) {
            (Tone::None, Tone::None) | (_, Tone::None) => return Ok(()),
            (Tone::None, _) => "The radio cannot wait for a tone or a code that it does not send",
            _ if is_code(send) == is_code(receive) && send != receive => {
                "The radio has one tone and one code for a channel, not two different ones"
            }
            _ => return Ok(()),
        };
        Err(problem.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        self.alphabet
    }
}

/// The Yaesu VX-3. Its rows are two bytes longer and keep whole kHz only: what is behind them follows from the step.
pub(crate) struct Vx3 {
    marks: usize,
    rows: usize,
    /// How long a row is. The later radio keeps more in it.
    row: usize,
    /// Where the sum of everything before it is.
    sum: usize,
    /// What says that it is tuned in steps of 12.5 kHz.
    twelve: u8,
}

const THREE: Vx3 = Vx3 {
    marks: MARKS_3,
    rows: ROWS_3,
    row: ROW_3,
    sum: SUM,
    twelve: TWELVE_3,
};

/// The VX-2 before it: shorter rows at another place, and a longer memory.
const TWO_SIZE: usize = 0x7f53;
const TWO: Vx3 = Vx3 {
    marks: 0x1562,
    rows: 0x17c2,
    row: ROW,
    sum: TWO_SIZE - 1,
    twelve: TWELVE,
};

pub(crate) const VX2: Facts = Facts {
    model: "VX-2",
    numbers: 1..1001,
    bands: &[(500_000, 999_000_000)],
    size: TWO_SIZE,
    read: &[0..TWO_SIZE],
    layout: &TWO,
    speech: Speech::Copied(&Copied {
        model: b"AH015",
        parts: Parts::Rest(&[10, 8], 8),
        is_slow: false,
        hand: HAND,
    }),
    has_middle: false,
    ..VX6
};

const MARKS_3: usize = 0x20ca;
const ROWS_3: usize = 0x244a;
const ROW_3: usize = 20;
/// What a row that was never used has in its last bytes.
const FRESH_3: [u8; 3] = [0x0d, 0, 0x18];
/// The place of the step of 12.5 kHz in its list.
const TWELVE_3: u8 = 3;

const SHOWN_3: &[u8; 69] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-/\0[](){}\0\0_\0\0\0\0\0\0\0\0\0\0\0\0\0*\0\0,'|";
const ALPHABET_3: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-/[](){}_*,'|";

pub(crate) const VX3: Facts = Facts {
    model: "VX-3",
    layout: &THREE,
    speech: Speech::Copied(&Copied {
        model: b"AH028",
        parts: Parts::Rest(&[10], 32),
        is_slow: false,
        hand: HAND,
    }),
    has_middle: false,
    ..VX6
};

impl Vx3 {
    fn row(&self, number: usize) -> usize {
        self.rows + (number - NUMBERS.start) * self.row
    }

    fn marks(&self, number: usize) -> (usize, u8) {
        let place = number - NUMBERS.start;
        (self.marks + place / 2, (place % 2 * 4) as u8)
    }

    fn mark(&self, memory: &[u8], number: usize) -> u8 {
        let (at, shift) = self.marks(number);
        memory[at] >> shift & 0x0f
    }

    fn sum_up(&self, memory: &mut [u8]) {
        let sum = memory[..self.sum].iter();
        memory[self.sum] = sum.fold(0, |sum, b| sum.wrapping_add(*b));
    }

    /// Whether the radio can keep this frequency in whole kHz.
    fn keeps(frequency: u32) -> bool {
        distance(frequency / 1000) == frequency
    }
}

impl Layout for Vx3 {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let row = self.row(number);
        vec![row..row + self.row]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let (at, shift) = self.marks(number);
        vec![(at, 0x0f << shift)]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let mark = self.mark(memory, number);
        if mark & SHOWN_ONE == 0 || mark & THERE == 0 {
            return None;
        }
        let row = &memory[self.row(number)..][..self.row];
        let receive = Some(distance(khz(&row[RECEIVE..])?)).filter(|f| *f > 0)?;
        let far = khz(&row[DISTANCE..]).unwrap_or(0);
        let send = match row[WAY] >> 4 & 3 {
            BELOW => receive.checked_sub(far * 1000),
            ABOVE => receive.checked_add(far * 1000),
            WRITTEN => Some(distance(far)),
            _ => Some(receive),
        };
        let tone = Tone::at(1, row[TONE] & 0x3f);
        let code = Tone::at(2, row[CODE] & 0x7f);
        let (send_tone, receive_tone) = match row[SQUELCH] & 3 {
            1 => (tone, Tone::None),
            2 => (tone, tone),
            3 => (code, code),
            _ => (Tone::None, Tone::None),
        };
        let letters = row[NAME].iter().take_while(|l| **l != 0xff);
        let letters = letters.filter_map(|l| SHOWN_3.get(usize::from(*l & 0x7f)));
        let name: String = letters
            .filter(|l| **l != 0)
            .map(|l| char::from(*l))
            .collect();
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send,
            receive_tone,
            send_tone,
            power: if row[SQUELCH] >> 6 & 1 == 1 {
                Power::High
            } else {
                Power::Low
            },
            wide: row[FINE] & NARROW == 0,
            scan: mark & PASSED == 0,
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let (at, shift) = self.marks(number);
        let Some(channel) = channel else {
            memory[at] &= !(SHOWN_ONE << shift);
            self.sum_up(memory);
            return;
        };
        let is_new = self.mark(memory, number) & THERE == 0;
        let is_first = old.is_none();
        let old = old.unwrap_or_default();
        let place = self.row(number);
        let row = &mut memory[place..place + self.row];
        if is_new {
            row.fill(0);
            if let Some(rest) = row.get_mut(17..20) {
                rest.copy_from_slice(&FRESH_3);
            }
        }
        row[FINE] = row[FINE] & !NARROW | if channel.wide { 0 } else { NARROW };
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        let (way, kept) = match send {
            _ if far == 0 => (0, 0),
            _ if far.is_multiple_of(1000) && send > channel.receive => (ABOVE, far),
            _ if far.is_multiple_of(1000) => (BELOW, far),
            _ => (WRITTEN, send),
        };
        row[RECEIVE..RECEIVE + 3].copy_from_slice(&khz_bytes(channel.receive / 1000));
        if is_first || (channel.send, channel.receive) != (old.send, old.receive) {
            row[WAY] = row[WAY] & !0x30 | way << 4;
            row[DISTANCE..DISTANCE + 3].copy_from_slice(&khz_bytes(kept / 1000));
        }
        if is_between(channel.receive) {
            row[WAY] = row[WAY] & 0xf0 | self.twelve;
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_first || tones != (old.send_tone, old.receive_tone) {
            let squelch = match tones {
                (Tone::None, _) => 0,
                (Tone::Dcs(..), _) => 3,
                (_, Tone::None) => 1,
                _ => 2,
            };
            row[SQUELCH] = row[SQUELCH] & !3 | squelch;
            match channel.send_tone.place() {
                Ok((1, at)) => row[TONE] = row[TONE] & 0xc0 | at,
                Ok((2, at)) => row[CODE] = row[CODE] & 0x80 | at,
                _ => {}
            }
        }
        if is_first || channel.power != old.power {
            let power = if channel.power == Power::Low { 0 } else { 3 };
            row[SQUELCH] = row[SQUELCH] & 0x3f | power << 6;
        }
        if is_first || channel.name != old.name {
            row[NAME].fill(SPACE);
            for (to, letter) in row[NAME].iter_mut().zip(channel.name.bytes()) {
                let letter = letter.to_ascii_uppercase();
                let at = SHOWN_3.iter().position(|s| *s == letter);
                *to = at.map_or(SPACE, |a| a as u8);
            }
            if !channel.name.trim().is_empty() {
                row[NAME.start] |= 0x80;
            }
        }
        let mut mark = self.mark(memory, number) | SHOWN_ONE | THERE;
        mark = mark & !PASSED | if channel.scan { 0 } else { PASSED };
        memory[at] = memory[at] & !(0x0f << shift) | mark << shift;
        self.sum_up(memory);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        let mark = self.mark(memory, number);
        mark & SHOWN_ONE == 0 || mark & THERE == 0
    }

    fn knows(&self, tone: Tone) -> bool {
        !matches!(tone, Tone::Dcs(_, true))
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        let send = channel.send.unwrap_or(channel.receive);
        let far = send.abs_diff(channel.receive);
        if !Self::keeps(channel.receive) || !(far.is_multiple_of(1000) || Self::keeps(send)) {
            return Err(
                "The radio only has frequencies in whole kHz or in steps of 6.25 kHz".into(),
            );
        }
        let problem = match (channel.send_tone, channel.receive_tone) {
            (Tone::Dcs(..), Tone::None) => "The radio cannot send a code without waiting for it",
            (_, Tone::None) => return Ok(()),
            (Tone::None, _) => "The radio cannot wait for a tone or a code that it does not send",
            (send, receive) if send != receive => {
                "The radio has one tone or one code for a channel, the same in both directions"
            }
            _ => return Ok(()),
        };
        Err(problem.into())
    }

    fn alphabet(&self) -> &'static [u8] {
        ALPHABET_3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_marks() {
        let mut memory = vec![0; SIZE];
        let mut channel = Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: false,
            scan: false,
            ..Default::default()
        };
        SIX.write(&mut memory, 2, Some(&channel));
        let row = &memory[SIX.row(2)..][..ROW];
        assert_eq!(
            row[..6],
            [
                NARROW | 5,
                BELOW << 4 | TWELVE,
                0x14,
                0x56,
                0x12,
                3 << 6 | 1
            ]
        );
        assert_eq!(row[NAME], [0x80 | 13, 11, 0, 33, 34, SPACE]);
        assert_eq!(row[DISTANCE..CODE], [0, 6, 0, 8]);
        // The second of two has the higher bits.
        assert_eq!(memory[MARKS], (SHOWN_ONE | THERE | PASSED) << 4);
        assert_eq!(SIX.channel(&memory, 2).as_ref(), Some(&channel));
        let sum = memory[..SUM].iter().fold(0u8, |s, b| s.wrapping_add(*b));
        assert_eq!(memory[SUM], sum);
        // A distance of 12.5 kHz steps loses what is behind the kHz, and gets it back.
        channel.send = Some(153_212_500 - 12_500);
        channel.receive = 153_212_500;
        channel.scan = true;
        SIX.write(&mut memory, 2, Some(&channel));
        assert_eq!(memory[SIX.row(2)..][DISTANCE..TONE], [0, 0, 0x12]);
        assert_eq!(memory[MARKS], (SHOWN_ONE | THERE) << 4);
        assert_eq!(SIX.channel(&memory, 2).as_ref(), Some(&channel));
        // Somewhere else it sends, written as it is.
        channel.receive = 435_000_000;
        channel.send = Some(145_987_500);
        channel.send_tone = Tone::Dcs(23, false);
        channel.receive_tone = Tone::Ctcss(885);
        SIX.write(&mut memory, 2, Some(&channel));
        let row = &memory[SIX.row(2)..][..ROW];
        assert_eq!(row[..2], [NARROW | 5, WRITTEN << 4 | TWELVE]);
        assert_eq!(row[DISTANCE..TONE], [0x14, 0x59, 0x87]);
        assert_eq!(row[SQUELCH] & 7, 7);
        assert_eq!(SIX.channel(&memory, 2).as_ref(), Some(&channel));
        assert!(SIX.fits(&channel).is_ok());
        channel.receive = 437_802_500;
        assert!(SIX.fits(&channel).is_err());
        // What is deleted is only hidden.
        SIX.write(&mut memory, 2, None);
        assert!(SIX.is_free(&memory, 2));
        assert_eq!(memory[MARKS], THERE << 4);
    }

    #[test]
    fn longer_rows_in_whole_khz() {
        let mut memory = vec![0; SIZE];
        let mut channel = Channel {
            name: "DB0XY".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::High,
            wide: false,
            scan: false,
            ..Default::default()
        };
        THREE.write(&mut memory, 2, Some(&channel));
        let row = &memory[THREE.row(2)..][..ROW_3];
        assert_eq!(
            row[..6],
            [NARROW, BELOW << 4 | TWELVE_3, 0x14, 0x56, 0x12, 3 << 6 | 1]
        );
        assert_eq!(row[NAME], [0x80 | 13, 11, 0, 33, 34, SPACE]);
        assert_eq!(row[DISTANCE..CODE], [0, 6, 0, 8]);
        assert_eq!(row[17..], FRESH_3);
        assert_eq!(memory[MARKS_3], (SHOWN_ONE | THERE | PASSED) << 4);
        assert_eq!(THREE.channel(&memory, 2).as_ref(), Some(&channel));
        let sum = memory[..SUM].iter().fold(0u8, |s, b| s.wrapping_add(*b));
        assert_eq!(memory[SUM], sum);
        // A distance that is no whole kHz is written as the frequency itself.
        channel.send = Some(145_600_000);
        channel.send_tone = Tone::Dcs(23, false);
        channel.receive_tone = Tone::Dcs(23, false);
        channel.power = Power::Low;
        THREE.write(&mut memory, 2, Some(&channel));
        let row = &memory[THREE.row(2)..][..ROW_3];
        assert_eq!(row[WAY] >> 4, WRITTEN);
        assert_eq!(row[DISTANCE..TONE], [0x14, 0x56, 0]);
        assert_eq!(row[SQUELCH], 3);
        assert_eq!(THREE.channel(&memory, 2).as_ref(), Some(&channel));
        assert!(THREE.fits(&channel).is_ok());
        channel.receive_tone = Tone::None;
        assert!(THREE.fits(&channel).is_err());
        channel.send_tone = Tone::None;
        channel.receive = 437_802_500;
        assert!(THREE.fits(&channel).is_err());
        THREE.write(&mut memory, 2, None);
        assert!(THREE.is_free(&memory, 2));
    }
}
