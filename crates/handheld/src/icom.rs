// SPDX-License-Identifier: MPL-2.0

//! Handheld radios of Icom.
//!
//! They give their whole memory in one go and take it back the same way, in frames that say who speaks to whom. A radio
//! says at the end whether it took everything, and it cannot be read again before it was switched off and on, so its
//! word is what counts. Where each thing of a channel stands is written down in a [`Sheet`], bit by bit.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::channel::{Channel, Power, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;

/// Some bits of a row: the byte, the lowest bit, and how many there are. They may reach into the byte before. None
/// if there are no such bits.
#[derive(Clone, Copy)]
pub(crate) struct Bits(pub usize, pub u8, pub u8);

const NO_BITS: Bits = Bits(0, 0, 0);

impl Bits {
    fn mask(self) -> u8 {
        (0xffu16 >> (8 - self.2)) as u8
    }

    /// Whether they begin in the byte before.
    fn is_split(self) -> bool {
        self.1 + self.2 > 8
    }

    fn get(self, row: &[u8]) -> u8 {
        let before = if self.is_split() { row[self.0 - 1] } else { 0 };
        let both = u16::from_be_bytes([before, row[self.0]]);
        (both >> self.1) as u8 & self.mask()
    }

    fn set(self, row: &mut [u8], value: u8) {
        let mask = u16::from(self.mask()) << self.1;
        let [before, here] = (u16::from(value) << self.1 & mask).to_be_bytes();
        let [mask_before, mask_here] = mask.to_be_bytes();
        row[self.0] = row[self.0] & !mask_here | here;
        if self.is_split() {
            row[self.0 - 1] = row[self.0 - 1] & !mask_before | before;
        }
    }

    fn is_there(self) -> bool {
        self.2 > 0
    }
}

/// Something that is said of each channel outside of its row.
#[derive(Clone, Copy)]
pub(crate) enum Marks {
    None,
    /// One bit for each channel from this address on, the lowest one first.
    Map(usize),
    /// One byte for each channel from this address on, and the bit in it.
    Flag(usize, u8),
}

impl Marks {
    fn place(self, number: usize) -> Option<(usize, u8)> {
        match self {
            Self::None => None,
            Self::Map(start) => Some((start + number / 8, 1 << (number % 8))),
            Self::Flag(start, bit) => Some((start + number, bit)),
        }
    }

    fn is(self, memory: &[u8], number: usize) -> bool {
        self.place(number)
            .is_some_and(|(at, bit)| memory[at] & bit != 0)
    }

    fn set(self, memory: &mut [u8], number: usize, value: bool) {
        if let Some((at, bit)) = self.place(number) {
            memory[at] = memory[at] & !bit | if value { bit } else { 0 };
        }
    }
}

/// How the frequency is written.
#[derive(Clone, Copy)]
pub(crate) enum Tuned {
    /// Steps of 5 kHz in two bytes, the low one first. Then the bits that say that the steps are 6.25 kHz, what they
    /// are then, and whether the distance to the frequency it sends on is counted in the same steps.
    Steps(Bits, u8, bool),
    /// Three bytes, the high one first, whose first bit says that the steps are 6.25 kHz.
    Three,
    /// Hz in four bytes, also the distance. Whether the high byte is first.
    Hertz(bool),
    /// Steps in two bytes, the low one first, of the size that the knob has. The distance is counted in them too.
    Paced(&'static [u32]),
    /// Steps in the lower 18 of 24 bits, the high byte first. The six bits above say how large they are, and how
    /// large those of the distance, which has its high byte first too.
    Marked,
}

/// What opens the squelch.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Squelch {
    Off,
    /// A tone is sent.
    Sent,
    /// A tone is sent and needed.
    Tone,
    /// A code is sent and needed.
    Code,
    /// A code is sent.
    CodeSent,
    /// A tone is sent and a code is needed, or the other way round.
    ToneCode,
    CodeTone,
    /// One tone is sent and another one is needed.
    Tones,
}

use Squelch::{Code, CodeSent, CodeTone, Off, Sent, ToneCode, Tones};

/// The bits above the steps of some: steps of 6.25 kHz, of the 8.33 kHz of the air band, and the same for the distance.
const FINE: u32 = 0x08;
const FAR_FINE: u32 = 0x01;

pub(crate) struct Sheet {
    pub start: usize,
    /// How far the rows are apart.
    pub step: usize,
    /// What the frequency is counted from, in Hz.
    pub base: u32,
    pub tuned: Tuned,
    /// How large the steps are for each number in the bits above them.
    pub sizes: &'static [u32],
    pub receive: usize,
    /// The distance to the frequency it sends on.
    pub distance: usize,
    /// Where the name is, and its letters.
    pub name: (usize, usize),
    /// The tone that is sent, the one that is needed, the code, and whether the code is upside down in each direction.
    pub tone: Bits,
    pub heard: Bits,
    pub code: Bits,
    pub turned: Bits,
    pub squelch: Bits,
    pub squelches: &'static [Squelch],
    /// Whether it sends below or above, and what says so.
    pub way: Bits,
    pub ways: (u8, u8),
    pub narrow: Bits,
    /// What it is set to, if there is more than FM and narrow FM. Other kinds are left as they are.
    pub mode: Bits,
    /// Whether the last of several places in the list is the one to write.
    pub takes_last: bool,
    pub power: Bits,
    pub powers: &'static [Power],
    /// 1 if it may send.
    pub sends: Bits,
    /// How far the knob goes, for 5 kHz and for 12.5 kHz.
    pub pace: Bits,
    pub paces: (u8, u8),
    pub unused: Marks,
    /// Whether it is passed when the radio scans, in one way or the other.
    pub passed: Marks,
    pub passed_too: Marks,
    pub fresh: &'static [u8],
}

const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789";
const SAME: &str = "This radio can only have the same tone or code in both directions, or a tone that is only sent";

/// What a channel becomes in a row.
struct Plan {
    steps: u32,
    is_fine: bool,
    is_far_fine: bool,
    way: u8,
    distance: Option<u32>,
    squelch: Squelch,
}

impl Sheet {
    fn row(&self, number: usize) -> Range<usize> {
        let start = self.start + number * self.step;
        start..start + self.step
    }

    /// Whether it is set to something else than FM, such as AM or digital voice.
    fn is_other(&self, row: &[u8]) -> bool {
        self.mode.is_there() && self.mode.get(row) > 1
    }

    fn high_first(row: &[u8], at: usize) -> u32 {
        u32::from_be_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]])
    }

    fn number(row: &[u8], at: usize, bytes: usize) -> u32 {
        let mut four = [0; 4];
        four[..bytes].copy_from_slice(&row[at..at + bytes]);
        u32::from_le_bytes(four)
    }

    /// The frequency, and the step of the distance.
    fn tuning(&self, row: &[u8]) -> Option<(u32, u32)> {
        let at = self.receive;
        let (steps, step, distance) = match self.tuned {
            Tuned::Steps(fine, _, follows) => {
                let step = if fine.get(row) != 0 { 6250 } else { 5000 };
                let distance = if follows { step } else { 5000 };
                (Self::number(row, at, 2), step, distance)
            }
            Tuned::Three => {
                let number = u32::from_be_bytes([0, row[at], row[at + 1], row[at + 2]]);
                let step = if number & 0x80_0000 != 0 { 6250 } else { 5000 };
                (number & 0x7f_ffff, step, 5000)
            }
            Tuned::Hertz(false) => (Self::number(row, at, 4), 1, 1),
            Tuned::Hertz(true) => (Self::high_first(row, at), 1, 1),
            Tuned::Paced(sizes) => {
                let step = *sizes.get(usize::from(self.pace.get(row)))?;
                (Self::number(row, at, 2), step, step)
            }
            Tuned::Marked => {
                let number = u32::from_be_bytes([0, row[at], row[at + 1], row[at + 2]]);
                let marks = (number >> 18) as usize;
                let size = |place: usize| self.sizes.get(place).copied();
                (number & 0x3_ffff, size(marks >> 3)?, size(marks & 7)?)
            }
        };
        let frequency = steps.checked_mul(step)?.checked_add(self.base)?;
        (steps > 0).then_some((frequency, distance))
    }

    fn plan(&self, channel: &Channel) -> Result<Plan, String> {
        if !channel.wide && !self.narrow.is_there() {
            return Err("The radio has no narrow channels".into());
        }
        let low = "The radio does not go that low";
        let from = channel.receive.checked_sub(self.base).ok_or(low)?;
        let step = match self.tuned {
            Tuned::Hertz(_) => 1,
            _ if from.is_multiple_of(5000) => 5000,
            _ if from.is_multiple_of(6250) => 6250,
            _ => return Err("The radio only knows multiples of 5 and 6.25 kHz".into()),
        };
        let most = match self.tuned {
            Tuned::Steps(..) | Tuned::Paced(_) => 0xffff,
            Tuned::Marked => 0x3_ffff,
            Tuned::Three => 0x7f_ffff,
            Tuned::Hertz(_) => u32::MAX,
        };
        if from / step > most {
            return Err("The radio does not go that high".into());
        }
        let unit = match self.tuned {
            Tuned::Steps(_, _, true) | Tuned::Paced(_) => step,
            Tuned::Hertz(_) => 1,
            _ => 5000,
        };
        let mut is_far_fine = false;
        let (way, distance) = match channel.send {
            None if !self.sends.is_there() => {
                return Err("This radio cannot be kept from sending".into());
            }
            None => (0, None),
            Some(send) if send == channel.receive => (0, None),
            Some(send) => {
                let distance = send.abs_diff(channel.receive);
                let is_marked = matches!(self.tuned, Tuned::Marked);
                // The step of the frequency if it fits, so that both are counted alike.
                let unit = match (is_marked, distance.is_multiple_of(step)) {
                    (true, true) => step,
                    (true, false) if !distance.is_multiple_of(5000) => 6250,
                    _ => unit,
                };
                is_far_fine = unit == 6250;
                let fits =
                    distance.is_multiple_of(unit) && (distance / unit <= 0xffff || unit == 1);
                if !fits {
                    return Err(format!(
                        "The radio keeps how far away it sends in steps of {} kHz",
                        f64::from(unit) / 1000.0
                    ));
                }
                (
                    if send < channel.receive {
                        self.ways.0
                    } else {
                        self.ways.1
                    },
                    Some(distance / unit),
                )
            }
        };
        let squelch = match (channel.send_tone, channel.receive_tone) {
            (Tone::None, Tone::None) => Off,
            (Tone::Ctcss(_), Tone::None) => Sent,
            (Tone::Ctcss(send), Tone::Ctcss(receive)) if send == receive => Squelch::Tone,
            (Tone::Dcs(send, _), Tone::Dcs(receive, _)) if send == receive => Code,
            (Tone::Dcs(..), Tone::None) => CodeSent,
            (Tone::Ctcss(_), Tone::Dcs(..)) => ToneCode,
            (Tone::Dcs(..), Tone::Ctcss(_)) => CodeTone,
            (Tone::Ctcss(_), Tone::Ctcss(_)) => Tones,
            _ => return Err(SAME.into()),
        };
        if !self.squelches.contains(&squelch) {
            return Err(SAME.into());
        }
        Ok(Plan {
            steps: from / step,
            is_fine: step == 6250,
            is_far_fine,
            way,
            distance,
            squelch,
        })
    }
}

/// The place of a tone or code in the list of the radio.
fn place(tone: Tone) -> u8 {
    tone.place().map_or(0, |(_, place)| place)
}

impl Layout for Sheet {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![self.row(number)]
    }

    fn bits(&self, number: usize) -> Vec<(usize, u8)> {
        let marks = [self.unused, self.passed, self.passed_too];
        marks.iter().filter_map(|m| m.place(number)).collect()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        if self.unused.is(memory, number) {
            return None;
        }
        let row = &memory[self.row(number)];
        let (receive, unit) = self.tuning(row)?;
        let wide = match self.tuned {
            Tuned::Hertz(_) => 4,
            _ => 2,
        };
        let distance = match self.tuned {
            Tuned::Marked => u32::from(u16::from_be_bytes([
                row[self.distance],
                row[self.distance + 1],
            ])),
            Tuned::Hertz(true) => Self::high_first(row, self.distance),
            _ => Self::number(row, self.distance, wide),
        };
        let distance = distance.checked_mul(unit);
        let send = match self.way.get(row) {
            way if way == self.ways.0 => distance.and_then(|d| receive.checked_sub(d)),
            way if way > self.ways.0 => distance.and_then(|d| receive.checked_add(d)),
            _ => Some(receive),
        };
        let may_send = !self.sends.is_there() || self.sends.get(row) != 0;
        let turned = self.turned.get(row);
        let squelch = self.squelches.get(usize::from(self.squelch.get(row)));
        let (send_tone, receive_tone) = match squelch.copied().unwrap_or(Off) {
            Off => (Tone::None, Tone::None),
            Sent => (Tone::at(1, self.tone.get(row)), Tone::None),
            Squelch::Tone => {
                let tone = Tone::at(1, self.heard.get(row));
                (tone, tone)
            }
            Code => {
                let code = |is_turned: bool| Tone::at(2 + u8::from(is_turned), self.code.get(row));
                (code(turned & 2 != 0), code(turned & 1 != 0))
            }
            CodeSent => (
                Tone::at(2 + (turned >> 1 & 1), self.code.get(row)),
                Tone::None,
            ),
            ToneCode => (
                Tone::at(1, self.tone.get(row)),
                Tone::at(2 + (turned & 1), self.code.get(row)),
            ),
            CodeTone => (
                Tone::at(2 + (turned >> 1 & 1), self.code.get(row)),
                Tone::at(1, self.heard.get(row)),
            ),
            Tones => (
                Tone::at(1, self.tone.get(row)),
                Tone::at(1, self.heard.get(row)),
            ),
        };
        let (at, letters) = self.name;
        let name = row[at..at + letters].iter();
        let name: String = name
            .filter(|b| (32..127).contains(*b))
            .map(|b| char::from(*b))
            .collect();
        let power = self.powers.get(usize::from(self.power.get(row)));
        Some(Channel {
            name: name.trim_end().into(),
            receive,
            send: send.filter(|_| may_send),
            receive_tone,
            send_tone,
            power: power.copied().unwrap_or_default(),
            wide: self.is_other(row) || self.narrow.get(row) == 0,
            scan: !self.passed.is(memory, number) && !self.passed_too.is(memory, number),
        })
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let old = self.channel(memory, number);
        let fresh = self.fresh.iter().cycle().take(self.step);
        let Some(channel) = channel else {
            self.unused.set(memory, number, true);
            for (to, from) in memory[self.row(number)].iter_mut().zip(fresh) {
                *to = *from;
            }
            return;
        };
        let Ok(plan) = self.plan(channel) else {
            return;
        };
        self.unused.set(memory, number, false);
        self.passed.set(memory, number, !channel.scan);
        if channel.scan {
            self.passed_too.set(memory, number, false);
        }
        let is_new = old.is_none();
        let old = old.unwrap_or_default();
        let row = &mut memory[self.row(number)];
        if is_new {
            for (to, from) in row.iter_mut().zip(fresh) {
                *to = *from;
            }
        }
        let at = self.receive;
        match self.tuned {
            Tuned::Steps(fine, value, _) => {
                row[at..at + 2].copy_from_slice(&(plan.steps as u16).to_le_bytes());
                fine.set(row, if plan.is_fine { value } else { 0 });
            }
            Tuned::Three => {
                let fine = if plan.is_fine { 0x80_0000 } else { 0 };
                row[at..at + 3].copy_from_slice(&(plan.steps | fine).to_be_bytes()[1..]);
            }
            Tuned::Hertz(false) => row[at..at + 4].copy_from_slice(&plan.steps.to_le_bytes()),
            Tuned::Hertz(true) => row[at..at + 4].copy_from_slice(&plan.steps.to_be_bytes()),
            Tuned::Paced(_) => row[at..at + 2].copy_from_slice(&(plan.steps as u16).to_le_bytes()),
            Tuned::Marked => {
                let fine = if plan.is_fine { FINE } else { 0 };
                let far = if plan.is_far_fine { FAR_FINE } else { 0 };
                let number = plan.steps | (fine | far) << 18;
                row[at..at + 3].copy_from_slice(&number.to_be_bytes()[1..]);
            }
        }
        // Where the knob's step is the unit, both follow the frequency every time.
        let is_paced = matches!(self.tuned, Tuned::Paced(_) | Tuned::Marked);
        if is_new || is_paced || channel.receive != old.receive {
            let pace = if plan.is_fine {
                self.paces.1
            } else {
                self.paces.0
            };
            self.pace.set(row, pace);
        }
        if is_new || is_paced || (channel.send, channel.receive) != (old.send, old.receive) {
            self.way.set(row, plan.way);
            self.sends.set(row, u8::from(channel.send.is_some()));
            let at = self.distance;
            match (plan.distance, self.tuned) {
                (None, _) => {}
                (Some(distance), Tuned::Hertz(false)) => {
                    row[at..at + 4].copy_from_slice(&distance.to_le_bytes());
                }
                (Some(distance), Tuned::Hertz(true)) => {
                    row[at..at + 4].copy_from_slice(&distance.to_be_bytes());
                }
                (Some(distance), Tuned::Marked) => {
                    row[at..at + 2].copy_from_slice(&(distance as u16).to_be_bytes());
                }
                (Some(distance), _) => {
                    row[at..at + 2].copy_from_slice(&(distance as u16).to_le_bytes());
                }
            }
        }
        let tones = (channel.send_tone, channel.receive_tone);
        if is_new || tones != (old.send_tone, old.receive_tone) {
            match plan.squelch {
                Off => {}
                Sent => self.tone.set(row, place(tones.0)),
                Squelch::Tone => self.heard.set(row, place(tones.1)),
                Code | CodeSent | ToneCode | CodeTone | Tones => {
                    let is_turned = |tone: Tone| u8::from(matches!(tone, Tone::Dcs(_, true)));
                    for tone in [tones.0, tones.1] {
                        match tone {
                            Tone::Dcs(..) => self.code.set(row, place(tone)),
                            Tone::Ctcss(_) if tone == tones.0 => self.tone.set(row, place(tone)),
                            Tone::Ctcss(_) => self.heard.set(row, place(tone)),
                            Tone::None => {}
                        }
                    }
                    self.turned
                        .set(row, is_turned(tones.0) << 1 | is_turned(tones.1));
                }
            }
            let squelch = if self.takes_last && plan.squelch != Off {
                self.squelches.iter().rposition(|s| *s == plan.squelch)
            } else {
                self.squelches.iter().position(|s| *s == plan.squelch)
            };
            self.squelch.set(row, squelch.unwrap_or(0) as u8);
        }
        if is_new || channel.power != old.power {
            let power = self.powers.iter().position(|p| *p == channel.power);
            self.power.set(row, power.unwrap_or(0) as u8);
        }
        if !self.is_other(row) {
            self.narrow.set(row, u8::from(!channel.wide));
        }
        if is_new || channel.name != old.name {
            let (at, letters) = self.name;
            let name = &mut row[at..at + letters];
            name.fill(b' ');
            for (to, letter) in name.iter_mut().zip(channel.name.bytes()) {
                *to = letter;
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        self.unused.is(memory, number)
    }

    fn fits(&self, channel: &Channel) -> Result<(), String> {
        self.plan(channel).map(|_| ())
    }

    fn alphabet(&self) -> &'static [u8] {
        LETTERS
    }
}

const USUAL: &[Squelch] = &[Off, Sent, Squelch::Tone, Code];
const THREE_POWERS: &[Power] = &[Power::High, Power::Low, Power::Middle];

const V80: Sheet = Sheet {
    start: 0,
    step: 16,
    base: 0,
    tuned: Tuned::Steps(Bits(13, 0, 2), 3, true),
    sizes: &[5000, 6250, 8333, 8333],
    receive: 0,
    distance: 2,
    name: (4, 5),
    tone: Bits(9, 0, 6),
    heard: Bits(10, 0, 6),
    code: Bits(11, 0, 7),
    turned: Bits(14, 4, 2),
    squelch: Bits(14, 0, 2),
    squelches: USUAL,
    way: Bits(13, 2, 2),
    ways: (1, 2),
    narrow: Bits(13, 5, 1),
    mode: NO_BITS,
    takes_last: false,
    power: Bits(15, 0, 2),
    powers: THREE_POWERS,
    sends: Bits(15, 2, 1),
    pace: Bits(12, 0, 3),
    paces: (0, 2),
    passed: Marks::Map(0x0cf0),
    unused: Marks::Map(0x0d10),
    passed_too: Marks::None,
    // 146.010 MHz and 600 kHz, as the radio has it in an empty place.
    fresh: &[0x12, 0x72, 0x78, 0, 32, 32, 32, 32, 32, 8, 8, 0, 0, 0, 0, 4],
};

const T70: Sheet = Sheet {
    tuned: Tuned::Three,
    distance: 3,
    name: (5, 6),
    tone: Bits(11, 0, 6),
    heard: Bits(12, 0, 6),
    code: Bits(13, 0, 7),
    turned: Bits(15, 3, 2),
    squelch: Bits(15, 0, 3),
    squelches: &[Off, Sent, Squelch::Tone, Squelch::Tone, Code, Code],
    way: Bits(14, 0, 2),
    narrow: Bits(14, 3, 1),
    power: Bits(15, 5, 2),
    sends: NO_BITS,
    pace: Bits(14, 4, 4),
    paces: (0, 5),
    unused: Marks::Map(0x12e0),
    passed: Marks::Map(0x1306),
    passed_too: Marks::Map(0x132c),
    fresh: &[0, 0, 0, 0, 0, 32, 32, 32, 32, 32, 32, 8, 8, 0, 0, 0],
    ..V80
};

const LATER_SQUELCHES: &[Squelch] = &[
    Off,
    Sent,
    Off,
    Squelch::Tone,
    Off,
    Code,
    Off,
    Off,
    CodeSent,
    ToneCode,
    CodeTone,
    Tones,
];

/// Those for digital voice have the same rows.
const D31: Sheet = Sheet {
    step: 49,
    tone: Bits(5, 2, 6),
    heard: Bits(6, 4, 6),
    mode: Bits(6, 0, 3),
    narrow: Bits(6, 0, 1),
    code: Bits(7, 0, 8),
    pace: Bits(8, 4, 4),
    // The third and the fifth beep too.
    squelches: &[Off, Sent, Squelch::Tone, Squelch::Tone, Code, Code],
    takes_last: true,
    name: (11, 16),
    unused: Marks::Map(0x69c0),
    passed: Marks::Map(0x6a06),
    passed_too: Marks::Map(0x6a4b),
    ..C2730
};

const D880: Sheet = Sheet {
    step: 41,
    sizes: &[5000, 6250, 6250, 8333, 9000],
    squelch: Bits(10, 4, 3),
    // The fourth and the fifth ring a bell too.
    squelches: &[Off, Sent, Squelch::Tone, Squelch::Tone, Off, Code],
    takes_last: false,
    name: (11, 8),
    unused: Marks::Map(0xaa80),
    passed: Marks::Map(0xab04),
    passed_too: Marks::Map(0xab88),
    ..D31
};

const D51: Sheet = Sheet {
    unused: Marks::Map(0x6a40),
    passed: Marks::Map(0x6a86),
    passed_too: Marks::Map(0x6acb),
    ..D31
};

const D5100: Sheet = Sheet {
    squelches: LATER_SQUELCHES,
    takes_last: false,
    unused: Marks::Map(0xc040),
    passed: Marks::Map(0xc0be),
    passed_too: Marks::Map(0xc13b),
    ..D31
};

const C2730: Sheet = Sheet {
    start: 0,
    step: 17,
    tuned: Tuned::Marked,
    receive: 0,
    distance: 3,
    pace: Bits(5, 4, 4),
    paces: (0, 1),
    narrow: Bits(5, 0, 1),
    tone: Bits(6, 0, 6),
    heard: Bits(7, 0, 6),
    code: Bits(9, 0, 8),
    squelch: Bits(10, 4, 4),
    // The third and the fifth only beep, the seventh and the eighth open when the tone or the code is not there.
    squelches: LATER_SQUELCHES,
    way: Bits(10, 2, 2),
    turned: Bits(10, 0, 2),
    name: (11, 6),
    power: NO_BITS,
    powers: &[],
    sends: NO_BITS,
    unused: Marks::Map(0x42c0),
    passed: Marks::Map(0x433e),
    passed_too: Marks::Map(0x43bb),
    fresh: &[0],
    ..V80
};

const C2720: Sheet = Sheet {
    tuned: Tuned::Hertz(true),
    distance: 4,
    name: (0, 0),
    tone: Bits(8, 0, 6),
    heard: Bits(9, 0, 6),
    code: Bits(10, 0, 7),
    pace: Bits(11, 0, 4),
    paces: (0, 2),
    squelch: Bits(12, 4, 2),
    way: Bits(12, 2, 2),
    ways: (2, 3),
    power: Bits(13, 6, 2),
    turned: Bits(13, 2, 2),
    narrow: NO_BITS,
    sends: NO_BITS,
    unused: Marks::Map(0x0eb0),
    passed: Marks::Map(0x0e20),
    // It is set to FM.
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x20, 0, 0],
    ..V80
};

const C2820: Sheet = Sheet {
    step: 48,
    tuned: Tuned::Hertz(true),
    distance: 4,
    name: (40, 8),
    squelch: Bits(33, 2, 3),
    squelches: &[Off, Sent, Off, Squelch::Tone, Off, Off, Code],
    way: Bits(33, 5, 2),
    heard: Bits(34, 2, 6),
    tone: Bits(35, 4, 6),
    pace: Bits(35, 0, 4),
    paces: (0, 1),
    code: Bits(36, 1, 7),
    narrow: Bits(37, 6, 1),
    turned: Bits(39, 4, 2),
    power: NO_BITS,
    powers: &[],
    sends: NO_BITS,
    unused: Marks::Map(0x61e0),
    passed: Marks::Map(0x6222),
    passed_too: Marks::Map(0x6263),
    fresh: &[0],
    ..V80
};

const MOBILE_POWERS: &[Power] = &[Power::High, Power::Low, Power::Middle, Power::Middle];

const C2300: Sheet = Sheet {
    tuned: Tuned::Paced(&[5000, 6250, 10000, 12500, 15000, 20000, 25000, 30000, 50000]),
    name: (4, 6),
    tone: Bits(10, 0, 6),
    heard: Bits(11, 0, 6),
    code: Bits(12, 0, 7),
    squelch: Bits(13, 0, 4),
    pace: Bits(13, 4, 4),
    paces: (0, 1),
    narrow: Bits(14, 4, 1),
    power: Bits(14, 2, 2),
    powers: MOBILE_POWERS,
    turned: Bits(15, 6, 2),
    way: Bits(15, 4, 2),
    sends: NO_BITS,
    unused: Marks::Flag(0x1340, 0x20),
    passed: Marks::Flag(0x1340, 0x10),
    fresh: &[0],
    ..V80
};

const C2200: Sheet = Sheet {
    step: 24,
    tuned: Tuned::Steps(Bits(20, 7, 1), 1, true),
    pace: Bits(13, 0, 4),
    squelch: Bits(20, 0, 2),
    power: Bits(20, 2, 2),
    narrow: Bits(20, 4, 1),
    turned: Bits(21, 6, 2),
    way: Bits(21, 4, 2),
    unused: Marks::Flag(0x1370, 0x20),
    passed: Marks::Flag(0x1370, 0x10),
    ..C2300
};

const V86: Sheet = Sheet {
    start: 0x200,
    step: 24,
    tuned: Tuned::Hertz(false),
    distance: 4,
    name: (8, 5),
    tone: Bits(13, 0, 6),
    heard: Bits(14, 0, 6),
    code: Bits(15, 0, 7),
    turned: Bits(18, 4, 2),
    squelch: Bits(18, 0, 4),
    squelches: &[Off, Sent, Squelch::Tone, Code, Code],
    way: Bits(17, 2, 2),
    narrow: Bits(17, 5, 1),
    power: Bits(19, 0, 2),
    // The fourth one is still more than high.
    powers: &[Power::High, Power::Low, Power::Middle, Power::High],
    sends: Bits(19, 2, 1),
    pace: Bits(16, 0, 3),
    passed: Marks::Map(0x40),
    unused: Marks::Map(0x60),
    fresh: &[
        0x90, 0xf0, 0xb3, 0x08, 0x90, 0xf0, 0xb3, 0x08, 32, 32, 32, 32, 32, 8, 8, 0, 0, 0, 0, 4, 0,
        0, 0, 0,
    ],
    ..V80
};

const T10: Sheet = Sheet {
    start: 0x240,
    name: (8, 6),
    tone: Bits(14, 0, 6),
    heard: Bits(15, 0, 6),
    code: Bits(16, 0, 7),
    turned: Bits(19, 4, 2),
    squelch: Bits(19, 0, 4),
    squelches: USUAL,
    way: Bits(18, 2, 2),
    narrow: Bits(18, 5, 1),
    power: Bits(20, 0, 2),
    powers: THREE_POWERS,
    sends: NO_BITS,
    pace: Bits(17, 0, 4),
    unused: Marks::Map(0x60),
    passed: Marks::Map(0x40),
    passed_too: Marks::Map(0x20),
    fresh: &[
        0x90, 0xf0, 0xb3, 0x08, 0x90, 0xf0, 0xb3, 0x08, 32, 32, 32, 32, 32, 32, 8, 8, 0, 0, 0, 0,
        0, 0, 0, 0,
    ],
    ..V86
};

const V82: Sheet = Sheet {
    step: 24,
    tuned: Tuned::Steps(Bits(21, 7, 1), 1, false),
    code: Bits(11, 0, 8),
    turned: Bits(22, 6, 2),
    squelch: Bits(21, 0, 2),
    way: Bits(22, 4, 2),
    narrow: Bits(21, 5, 1),
    power: NO_BITS,
    powers: &[],
    sends: NO_BITS,
    pace: Bits(17, 4, 4),
    unused: Marks::Flag(0x1370, 0x20),
    passed: Marks::Flag(0x1370, 0x10),
    fresh: &[
        0, 0, 0, 0, 32, 32, 32, 32, 32, 8, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    ..V80
};

const U82: Sheet = Sheet {
    base: 400_000_000,
    ..V82
};

pub(crate) const IC_V80: Facts = Facts {
    maker: "Icom",
    model: "IC-V80",
    numbers: 0..200,
    letters: 5,
    bands: &[(136_000_000, 174_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: true,
    size: 0x0e80,
    read: &[0x0000..0x0e80],
    own: &[],
    settings: &[],
    baud: 9600,
    piece: 16,
    block: 16,
    layout: &V80,
    speech: Speech::Icom(&Cloned {
        model: [0x32, 0x54, 0, 1],
        last: b"Icom Inc.7C",
        parts: &[
            (0x0000, 0x0ce0, 32),
            (0x0ce0, 0x0d40, 16),
            (0x0d40, 0x0e00, 32),
            (0x0e00, 0x0e20, 16),
            (0x0e20, 0x0e60, 32),
            (0x0e60, 0x0e70, 16),
            (0x0e70, 0x0e72, 2),
            (0x0e72, 0x0e77, 5),
            (0x0e77, 0x0e78, 1),
            (0x0e78, 0x0e80, 8),
        ],
        asks_twice: false,
        is_fast: true,
        is_raw: false,
        names_itself: false,
        is_exact: false,
    }),
    has_middle: true,
    has_small_letters: false,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const IC_T70: Facts = Facts {
    model: "IC-T70",
    numbers: 0..300,
    letters: 6,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 479_000_000)],
    can_only_listen: false,
    size: 0x19e0,
    read: &[0x0000..0x19e0],
    layout: &T70,
    speech: Speech::Icom(&Cloned {
        model: [0x32, 0x53, 0, 1],
        last: b"Icom Inc.CF",
        parts: &[(0x0000, 0x19e0, 32)],
        asks_twice: false,
        is_fast: false,
        is_raw: false,
        names_itself: false,
        is_exact: false,
    }),
    ..IC_V80
};

pub(crate) const IC_V86: Facts = Facts {
    model: "IC-V86",
    size: 5504,
    read: &[0..5504],
    layout: &V86,
    speech: Speech::Icom(&Cloned {
        model: [0x40, 0x66, 0, 1],
        last: b"Icom Inc.AC",
        parts: &[(0, 5504, 32)],
        asks_twice: false,
        is_fast: false,
        is_raw: false,
        names_itself: false,
        is_exact: false,
    }),
    ..IC_V80
};

pub(crate) const IC_T10: Facts = Facts {
    model: "IC-T10",
    letters: 6,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 479_000_000)],
    can_only_listen: false,
    size: 5888,
    read: &[0..5888],
    layout: &T10,
    speech: Speech::Icom(&Cloned {
        model: [0x43, 0x28, 0, 1],
        last: b"Icom Inc.B8",
        parts: &[(0, 5888, 32)],
        asks_twice: false,
        is_fast: false,
        is_raw: false,
        names_itself: false,
        is_exact: false,
    }),
    ..IC_V80
};

pub(crate) const IC_2300: Facts = Facts {
    model: "IC-2300H",
    letters: 6,
    can_only_listen: false,
    size: 6304,
    read: &[0..6304],
    layout: &C2300,
    speech: Speech::Icom(&Cloned {
        model: [0x32, 0x51, 0, 1],
        last: b"Icom Inc.C5\xfd",
        parts: &[(0x0000, 0x18a0, 32)],
        asks_twice: false,
        is_fast: true,
        is_raw: false,
        names_itself: false,
        is_exact: false,
    }),
    ..IC_V80
};

pub(crate) const IC_2200: Facts = Facts {
    model: "IC-2200H",
    bands: &[(118_000_000, 174_000_000)],
    size: 6848,
    read: &[0..6848],
    layout: &C2200,
    speech: Speech::Icom(&Cloned {
        model: [0x26, 0x98, 0, 1],
        last: b"Icom Inc.D8",
        parts: &[
            (0x0000, 0x1340, 32),
            (0x1340, 0x1360, 16),
            (0x1360, 0x136b, 8),
            (0x1370, 0x1380, 16),
            (0x1380, 0x15e0, 32),
            (0x15e0, 0x1600, 16),
            (0x1600, 0x1640, 32),
            (0x1640, 0x1660, 16),
            (0x1660, 0x1680, 32),
            (0x16e0, 0x1860, 32),
            (0x1880, 0x1ab0, 32),
            (0x1ab8, 0x1ac0, 8),
        ],
        asks_twice: false,
        is_fast: true,
        is_raw: false,
        names_itself: false,
        is_exact: false,
    }),
    ..IC_2300
};

pub(crate) const IC_2730: Facts = Facts {
    model: "IC-2730A",
    numbers: 0..1000,
    letters: 6,
    bands: &[(118_000_000, 174_000_000), (375_000_000, 550_000_000)],
    has_power: false,
    has_middle: false,
    can_only_listen: false,
    size: 21312,
    read: &[0..21312],
    layout: &C2730,
    speech: Speech::Icom(&C2730_TALK),
    ..IC_V80
};

const C2730_TALK: Cloned = Cloned {
    model: [0x35, 0x98, 0, 1],
    last: b"Icom Inc.4E",
    parts: &[
        (0x0000, 0x5300, 64),
        (0x5300, 0x5310, 16),
        (0x5310, 0x5340, 48),
    ],
    asks_twice: false,
    is_fast: true,
    is_raw: true,
    names_itself: false,
    is_exact: false,
};

/// The one for Europe begins faster and wants to be asked by its name.
pub(crate) const IC_2730E: Facts = Facts {
    model: "IC-2730E",
    baud: 19200,
    speech: Speech::Icom(&Cloned {
        last: b"Icom Inc.4D",
        names_itself: true,
        ..C2730_TALK
    }),
    ..IC_2730
};

pub(crate) const IC_2720: Facts = Facts {
    model: "IC-2720H",
    letters: 0,
    bands: &[(118_000_000, 999_990_000)],
    can_only_listen: false,
    size: 5152,
    read: &[0..5152],
    layout: &C2720,
    speech: Speech::Icom(&Cloned {
        model: [0x24, 0x92, 0, 1],
        last: b"Icom Inc.A0",
        parts: &[(0x0000, 0x1400, 32)],
        asks_twice: false,
        is_fast: false,
        is_raw: false,
        names_itself: false,
        is_exact: false,
    }),
    ..IC_V80
};

pub(crate) const IC_2820: Facts = Facts {
    model: "IC-2820H",
    numbers: 0..500,
    letters: 8,
    has_power: false,
    has_middle: false,
    size: 44224,
    read: &[0..44224],
    layout: &C2820,
    speech: Speech::Icom(&Cloned {
        model: [0x29, 0x70, 0, 1],
        last: b"Icom Inc.68",
        parts: &[
            (0x0000, 0x6960, 32),
            (0x6960, 0x6980, 16),
            (0x6980, 0x7160, 32),
            (0x7160, 0x7180, 16),
            (0x7180, 0xacc0, 32),
        ],
        asks_twice: false,
        is_fast: true,
        is_raw: false,
        names_itself: false,
        is_exact: false,
    }),
    ..IC_2720
};

pub(crate) const ID_31: Facts = Facts {
    model: "ID-31A",
    numbers: 0..500,
    letters: 16,
    bands: &[(400_000_000, 479_000_000)],
    size: 0x15500,
    read: &[0..0x15500],
    layout: &D31,
    speech: Speech::Icom(&D31_TALK),
    ..IC_2730
};

const D31_TALK: Cloned = Cloned {
    model: [0x33, 0x22, 0, 1],
    last: b"Icom Inc.A8",
    parts: &[(0, 0x15500, 32)],
    asks_twice: false,
    is_fast: true,
    is_raw: false,
    names_itself: false,
    is_exact: false,
};

const D51_TALK: Cloned = Cloned {
    model: [0x33, 0x90, 0, 1],
    last: b"Icom Inc.DA",
    parts: &[(0, 0x1fb40, 32)],
    ..D31_TALK
};

pub(crate) const ID_51: Facts = Facts {
    model: "ID-51",
    bands: &[(108_000_000, 174_000_000), (400_000_000, 479_000_000)],
    size: 0x1fb40,
    read: &[0..0x1fb40],
    layout: &D51,
    speech: Speech::Icom(&D51_TALK),
    ..ID_31
};

pub(crate) const ID_51_PLUS: Facts = Facts {
    model: "ID-51 Plus",
    bands: &[(108_000_000, 174_000_000), (380_000_000, 479_000_000)],
    speech: Speech::Icom(&Cloned {
        model: [0x33, 0x90, 0, 2],
        ..D51_TALK
    }),
    ..ID_51
};

pub(crate) const ID_51_PLUS2: Facts = Facts {
    model: "ID-51 Plus2",
    speech: Speech::Icom(&Cloned {
        model: [0x33, 0x90, 0, 3],
        is_raw: true,
        ..D51_TALK
    }),
    ..ID_51_PLUS
};

const D880_TALK: Cloned = Cloned {
    model: [0x31, 0x67, 0, 1],
    last: b"Icom Inc.B1",
    parts: &[
        (0x0000, 0xf5c0, 32),
        (0xf5c0, 0xf5e0, 16),
        (0xf5e0, 0xf600, 32),
    ],
    ..D31_TALK
};

pub(crate) const ID_880: Facts = Facts {
    model: "ID-880H",
    numbers: 0..1000,
    letters: 8,
    bands: &[
        (118_000_000, 173_995_000),
        (230_000_000, 549_995_000),
        (810_000_000, 823_990_000),
        (849_000_000, 868_990_000),
        (894_000_000, 999_990_000),
    ],
    size: 62976,
    read: &[0..62976],
    layout: &D880,
    speech: Speech::Icom(&D880_TALK),
    ..ID_31
};

pub(crate) const ID_80: Facts = Facts {
    model: "ID-80H",
    bands: &[(495_000, 999_990_000)],
    speech: Speech::Icom(&Cloned {
        model: [0x31, 0x55, 0, 1],
        ..D880_TALK
    }),
    ..ID_880
};

pub(crate) const ID_4100: Facts = Facts {
    model: "ID-4100",
    numbers: 0..1000,
    bands: &[(118_000_000, 174_000_000), (375_000_000, 550_000_000)],
    size: 0x2a3c0,
    read: &[0..0x2a3c0],
    layout: &D5100,
    speech: Speech::Icom(&Cloned {
        model: [0x38, 0x66, 0, 1],
        last: b"Icom Inc.8F",
        parts: &[(0, 0x2a3c0, 64)],
        is_raw: true,
        is_exact: true,
        ..D31_TALK
    }),
    ..ID_31
};

/// With the newest program inside. Older ones have a memory of another size.
pub(crate) const ID_5100: Facts = Facts {
    model: "ID-5100",
    size: 0x2a380,
    read: &[0..0x2a380],
    speech: Speech::Icom(&Cloned {
        model: [0x34, 0x84, 0, 1],
        last: b"Icom Inc.8E",
        parts: &[(0, 0x2a380, 64)],
        is_raw: true,
        is_exact: true,
        ..D31_TALK
    }),
    ..ID_4100
};

/// The IC-V82 and the IC-U82 say the same about themselves.
const X8X: Cloned = Cloned {
    model: [0x28, 0x26, 0, 1],
    last: b"Icom Inc.CD",
    parts: &[
        (0x0000, 0x1340, 32),
        (0x1340, 0x1360, 16),
        (0x1360, 0x136b, 8),
        (0x1370, 0x1440, 32),
        (0x1460, 0x15d0, 32),
        (0x15e0, 0x1930, 32),
        (0x1938, 0x1940, 8),
    ],
    asks_twice: true,
    is_fast: false,
    is_raw: false,
    names_itself: false,
    is_exact: false,
};

pub(crate) const IC_V82: Facts = Facts {
    model: "IC-V82",
    bands: &[(118_000_000, 176_000_000)],
    has_power: false,
    can_only_listen: false,
    size: 6464,
    read: &[0..6464],
    layout: &V82,
    speech: Speech::Icom(&X8X),
    has_middle: false,
    ..IC_V80
};

pub(crate) const IC_U82: Facts = Facts {
    model: "IC-U82",
    bands: &[(420_000_000, 470_000_000)],
    layout: &U82,
    ..IC_V82
};

/// How a radio gives and takes its memory.
pub(crate) struct Cloned {
    /// What it says that it is.
    pub model: [u8; 4],
    /// What the last frame says.
    pub last: &'static [u8],
    /// From where to where it takes its memory, and how many bytes at once.
    pub parts: &'static [(usize, usize, usize)],
    /// Whether it wants to be asked twice what it is before it takes anything.
    pub asks_twice: bool,
    /// Whether it goes on at a higher speed.
    pub is_fast: bool,
    /// Whether its memory goes over the cable as it is and not as letters. The first bit of every byte is then
    /// the other way round in the radio.
    pub is_raw: bool,
    /// Whether it only answers who it is if it is asked by its name.
    pub names_itself: bool,
    /// Whether a radio that gives less or more than this is another kind of it.
    pub is_exact: bool,
}

impl Cloned {
    /// Where each frame begins that it takes, and how long it is.
    pub(crate) fn frames(&self) -> Vec<Range<usize>> {
        let parts = self.parts.iter();
        let frames = parts.flat_map(|(start, end, step)| {
            (*start..*end)
                .step_by(*step)
                .map(move |at| at..(at + step).min(*end))
        });
        frames.collect()
    }
}

pub(crate) const PROGRAM: u8 = 0xee;
pub(crate) const SET: u8 = 0xef;
pub(crate) const WHO: u8 = 0xe0;
pub(crate) const IS: u8 = 0xe1;
pub(crate) const GIVE: u8 = 0xe2;
pub(crate) const TAKE: u8 = 0xe3;
pub(crate) const DATA: u8 = 0xe4;
pub(crate) const LAST: u8 = 0xe5;
pub(crate) const TAKEN: u8 = 0xe6;
pub(crate) const FASTER: u8 = 0xe8;
const BEGIN: u8 = 0xfe;
const CLOSE: u8 = 0xfd;
const FAST: u32 = 38_400;
const ESCAPE: u8 = 0xff;
const HIGHEST: u8 = 0xfa;

const OTHER: &str =
    "The radio has another program inside than the kind that is known here. Nothing was written";

const TRIES: usize = 3;
const PATIENCE: Duration = Duration::from_secs(1);
/// So long it may think between two frames, and about the last one.
const LONG_PATIENCE: Duration = Duration::from_secs(8);
const LONGEST: usize = 4096;

pub(crate) fn frame(from: u8, to: u8, kind: u8, body: &[u8]) -> Vec<u8> {
    [&[BEGIN, BEGIN, from, to, kind], body, &[CLOSE]].concat()
}

/// Whether a memory is so large that its addresses need four bytes.
fn is_large(size: usize) -> bool {
    size >= 0x10000
}

/// A piece of memory as it stands in a frame: every byte as two letters, with where it belongs and a sum.
pub(crate) fn written(address: usize, bytes: &[u8], size: usize, is_raw: bool) -> Vec<u8> {
    let turned: Vec<u8> = bytes.iter().map(|b| b ^ 0x80).collect();
    let bytes = if is_raw { &turned[..] } else { bytes };
    let address = (address as u32).to_be_bytes();
    let address = if is_large(size) {
        &address[..]
    } else {
        &address[2..]
    };
    let mut body = [address, &[bytes.len() as u8], bytes].concat();
    let sum = body.iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
    body.push(0u8.wrapping_sub(sum));
    if is_raw {
        // The highest ones would end the frame.
        let escaped = body.iter().flat_map(|b| match *b {
            HIGHEST.. => vec![ESCAPE, b & 0x0f],
            b => vec![b],
        });
        return escaped.collect();
    }
    let letters = body.iter().flat_map(|b| format!("{b:02X}").into_bytes());
    letters.collect()
}

/// `None` if the letters or the sum are wrong.
pub(crate) fn read(letters: &[u8], size: usize, is_raw: bool) -> Option<(usize, Vec<u8>)> {
    let digit = |letter: &u8| char::from(*letter).to_digit(16).map(|d| d as u8);
    let (pairs, _) = letters.as_chunks::<2>();
    let bytes: Option<Vec<u8>> = if is_raw {
        let mut bytes = Vec::new();
        let mut letters = letters.iter();
        while let Some(byte) = letters.next() {
            bytes.push(match *byte {
                ESCAPE => 0xf0 | letters.next()?,
                byte => byte,
            });
        }
        Some(bytes)
    } else {
        pairs
            .iter()
            .map(|pair| Some(digit(&pair[0])? << 4 | digit(&pair[1])?))
            .collect()
    };
    let bytes = bytes?;
    let head = if is_large(size) { 4 } else { 2 };
    let (address, rest) = bytes.split_at_checked(head)?;
    let (count, rest) = rest.split_first()?;
    let (data, sum) = rest.split_at_checked(usize::from(*count))?;
    let all = bytes[..bytes.len() - sum.len()].iter();
    let is_right = sum.len() == 1 && all.fold(sum[0], |sum, b| sum.wrapping_add(*b)) == 0;
    let address = address.iter().fold(0, |a, b| a << 8 | usize::from(*b));
    let turn = if is_raw { 0x80 } else { 0 };
    is_right.then(|| (address, data.iter().map(|b| b ^ turn).collect()))
}

pub(crate) struct Talk {
    family: Family,
    how: &'static Cloned,
    /// Whether the cable gives back what is said.
    echoes: bool,
    /// What the radio has, as far as it is known.
    memory: Vec<u8>,
    is_giving: bool,
    has_all: bool,
    /// What it takes, the frames of it, and how many of them went.
    wanted: Vec<u8>,
    frames: Vec<Range<usize>>,
    gone: usize,
    is_taking: bool,
}

impl Talk {
    pub(crate) fn new(family: Family, how: &'static Cloned) -> Self {
        Self {
            family,
            how,
            echoes: false,
            memory: Vec::new(),
            is_giving: false,
            has_all: false,
            wanted: Vec::new(),
            frames: Vec::new(),
            gone: 0,
            is_taking: false,
        }
    }

    fn size(&self) -> usize {
        self.family.facts().size
    }

    /// The next frame of the radio: its kind and what is in it. Those that the cable gives back are passed over.
    fn hear(
        &mut self,
        port: &mut Port,
        patience: Duration,
    ) -> Result<Option<(u8, Vec<u8>)>, String> {
        let end = Instant::now() + patience;
        loop {
            let mut bytes = Vec::new();
            loop {
                let left = end.saturating_duration_since(Instant::now());
                match port.byte(left)? {
                    None => return Ok(None),
                    Some(CLOSE) => break,
                    Some(byte) if bytes.len() < LONGEST => bytes.push(byte),
                    Some(_) => bytes.clear(),
                }
            }
            let rest = bytes.iter().skip_while(|b| **b != BEGIN);
            let rest: Vec<u8> = rest.skip_while(|b| **b == BEGIN).copied().collect();
            match rest[..] {
                [PROGRAM, SET, ..] => self.echoes = true,
                [SET, PROGRAM, kind, ref body @ ..] => return Ok(Some((kind, body.to_vec()))),
                _ => {}
            }
        }
    }

    fn say(&mut self, port: &mut Port, kind: u8, body: &[u8]) -> Result<(), String> {
        port.send(&frame(PROGRAM, SET, kind, body))
    }

    /// What it says that it is.
    fn ask(&mut self, port: &mut Port) -> Result<Option<Vec<u8>>, String> {
        let model = self.how.model;
        let name = if self.how.names_itself {
            [model[0], model[1], model[2], 0]
        } else {
            [0; 4]
        };
        self.say(port, WHO, &name)?;
        Ok(match self.hear(port, PATIENCE)? {
            Some((IS, name)) => Some(name),
            _ => None,
        })
    }

    /// Tells it to give or to take.
    fn begin(&mut self, port: &mut Port, kind: u8) -> Result<(), String> {
        let model = self.how.model;
        if !self.how.is_fast {
            return self.say(port, kind, &model);
        }
        let faster = frame(
            PROGRAM,
            SET,
            FASTER,
            &[&model[..], &[0, 0, 2, 1, CLOSE]].concat(),
        );
        port.send(&[&[BEGIN; 20][..], &faster].concat())?;
        port.rest(Duration::from_millis(300));
        port.clear()?;
        port.speed(FAST)?;
        let go = frame(PROGRAM, SET, kind, &[model[0], model[1], model[2], 0]);
        port.send(&[&[BEGIN; 14][..], &go].concat())
    }

    /// Lets it finish what it is giving.
    fn listen_out(&mut self, port: &mut Port) -> Result<(), String> {
        while self.is_giving && !self.has_all {
            match self.hear(port, PATIENCE)? {
                Some((LAST, _)) | None => self.has_all = true,
                Some(_) => {}
            }
        }
        Ok(())
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        *self = Self::new(self.family, self.how);
        port.speed(self.family.facts().baud)?;
        for attempt in 0..TRIES {
            if attempt > 0 {
                port.rest(PATIENCE / 2);
            }
            port.clear()?;
            let Some(name) = self.ask(port)? else {
                continue;
            };
            if !name.starts_with(&self.how.model) {
                return Err(format!(
                    "This is another radio than a {}. Choose its kind and read it again. Nothing was written",
                    self.family.model()
                ));
            }
            return Ok(name);
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        if !self.is_giving && !self.has_all {
            self.begin(port, GIVE)?;
            self.is_giving = true;
        }
        let size = self.size();
        let end = (address + count).min(size);
        while self.memory.len() < end && !self.has_all {
            match self.hear(port, LONG_PATIENCE)? {
                Some((DATA, letters)) => {
                    let wrong = || {
                        format!("The radio sent something else than its memory at {address:04X}")
                    };
                    let (at, bytes) = read(&letters, size, self.how.is_raw).ok_or_else(wrong)?;
                    // Some leave out parts that nothing is in.
                    if self.how.is_exact && at + bytes.len() > size {
                        return Err(OTHER.into());
                    }
                    if at < self.memory.len() || at + bytes.len() > size {
                        return Err(wrong());
                    }
                    self.memory.resize(at, 0);
                    self.memory.extend(bytes);
                }
                Some((LAST, _)) => self.has_all = true,
                Some(_) => {}
                None => return Err(format!("The radio went silent at {address:04X}")),
            }
        }
        if self.has_all && self.how.is_exact && self.memory.len() != size {
            return Err(OTHER.into());
        }
        // Some keep less than there is room for.
        if self.has_all {
            self.memory.resize(size, 0);
        }
        Ok(self.memory[address..end].to_vec())
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let size = self.size();
        if !self.is_taking {
            self.listen_out(port)?;
            if self.how.asks_twice {
                self.ask(port)?;
            }
            self.begin(port, TAKE)?;
            self.is_taking = true;
            self.wanted = self.memory.clone();
            self.wanted.resize(size, 0);
            self.frames = self.how.frames();
            self.gone = 0;
        }
        self.wanted[address..address + row.len()].copy_from_slice(row);
        let filled = address + row.len();
        let is_last = filled >= size;
        while let Some(next) = self.frames.get(self.gone).cloned() {
            if next.end > filled && !is_last {
                break;
            }
            let body = written(next.start, &self.wanted[next], size, self.how.is_raw);
            self.say(port, DATA, &body)?;
            if self.echoes {
                // What comes back sets the pace.
                let end = Instant::now() + PATIENCE;
                while port
                    .byte(end.saturating_duration_since(Instant::now()))?
                    .is_some_and(|b| b != CLOSE)
                {}
            }
            self.gone += 1;
        }
        if !is_last {
            return Ok(());
        }
        self.say(port, LAST, self.how.last)?;
        match self.hear(port, LONG_PATIENCE)? {
            Some((TAKEN, answer)) if answer.first() == Some(&0) => {
                // It cannot be read again now. What it took is what it has.
                for part in self.how.frames() {
                    self.memory[part.clone()].copy_from_slice(&self.wanted[part]);
                }
                self.has_all = true;
                Ok(())
            }
            Some(_) => Err("The radio says that it did not take its memory".into()),
            None => Err("The radio did not say that it took its memory".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_with_sums() {
        let body = written(0x0120, &[1, 2, 0xff], 0x0e80, false);
        assert_eq!(body, b"0120030102FFDA");
        assert_eq!(read(&body, 0x0e80, false), Some((0x0120, vec![1, 2, 0xff])));
        assert_eq!(read(b"0120030102FFDB", 0x0e80, false), None);
        let body = written(0x0120, &[1, 0x7d, 0xff], 0x0e80, true);
        assert_eq!(body, [0x01, 0x20, 3, 0x81, 0xff, 0x0d, 0x7f, 0xdf]);
        assert_eq!(
            read(&body, 0x0e80, true),
            Some((0x0120, vec![1, 0x7d, 0xff]))
        );
        let all: Vec<u8> = (0..=255).collect();
        let body = written(0x52c0, &all[..64], 0x5340, true);
        assert_eq!(
            read(&body, 0x5340, true),
            Some((0x52c0, all[..64].to_vec()))
        );
        let body = written(0x00fa, &all[100..148], 0x5340, true);
        assert_eq!(
            read(&body, 0x5340, true),
            Some((0x00fa, all[100..148].to_vec()))
        );
        assert_eq!(
            read(&written(0x12345, &[7], 0x20000, false), 0x20000, false),
            Some((0x12345, vec![7]))
        );
        let frames = X8X.frames();
        assert_eq!(frames[0], 0..32);
        assert_eq!(frames.last(), Some(&(0x1938..0x1940)));
        assert!(frames.contains(&(0x1368..0x136b)));
        assert!(!frames.contains(&(0x1440..0x1460)));
    }

    #[test]
    fn rows_of_bits() {
        let mut memory = vec![0; 0x0e80];
        let mut channel = Channel {
            name: "RPT 1".into(),
            receive: 145_612_500,
            send: Some(145_012_500),
            send_tone: Tone::Ctcss(885),
            power: Power::Middle,
            wide: false,
            scan: false,
            ..Default::default()
        };
        V80.write(&mut memory, 9, Some(&channel));
        let row = [
            0x02, 0x5b, 0x60, 0, b'R', b'P', b'T', b' ', b'1', 8, 8, 0, 2, 0x27, 1, 6,
        ];
        assert_eq!(memory[0x90..0xa0], row);
        assert_eq!((memory[0x0cf1], memory[0x0d11]), (2, 0));
        assert_eq!(V80.channel(&memory, 9).as_ref(), Some(&channel));
        channel.send = None;
        channel.send_tone = Tone::Dcs(754, true);
        channel.receive_tone = Tone::Dcs(754, false);
        V80.write(&mut memory, 9, Some(&channel));
        assert_eq!(memory[0x9b..0xa0], [103, 2, 0x23, 0x23, 2]);
        assert_eq!(V80.channel(&memory, 9).as_ref(), Some(&channel));
        // It cannot have one tone to send and another one to hear.
        channel.receive_tone = Tone::Ctcss(1000);
        assert!(V80.fits(&channel).is_err());
        channel.receive_tone = Tone::None;
        channel.send_tone = Tone::None;
        channel.receive = 145_001_000;
        assert!(V80.fits(&channel).is_err());
        V80.write(&mut memory, 9, None);
        assert_eq!(V80.channel(&memory, 9), None);
        assert_eq!(memory[0x0d11], 2);
    }
}
