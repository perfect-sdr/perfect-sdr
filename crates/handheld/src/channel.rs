// SPDX-License-Identifier: MPL-2.0

//! One channel of a radio, and how a UV-5R writes it down.

use std::fmt;
use std::str::FromStr;

use crate::family::Family;

/// The usual CTCSS tones in tenths of a hertz.
pub const TONES: [u16; 50] = [
    670, 693, 719, 744, 770, 797, 825, 854, 885, 915, 948, 974, 1000, 1035, 1072, 1109, 1148, 1188,
    1230, 1273, 1318, 1365, 1413, 1462, 1514, 1567, 1598, 1622, 1655, 1679, 1713, 1738, 1773, 1799,
    1835, 1862, 1899, 1928, 1966, 1995, 2035, 2065, 2107, 2181, 2257, 2291, 2336, 2418, 2503, 2541,
];

/// The DCS codes in the order in which the radio counts them.
pub const CODES: [u16; 105] = [
    23, 25, 26, 31, 32, 36, 43, 47, 51, 53, 54, 65, 71, 72, 73, 74, 114, 115, 116, 122, 125, 131,
    132, 134, 143, 145, 152, 155, 156, 162, 165, 172, 174, 205, 212, 223, 225, 226, 243, 244, 245,
    246, 251, 252, 255, 261, 263, 265, 266, 271, 274, 306, 311, 315, 325, 331, 332, 343, 346, 351,
    356, 364, 365, 371, 411, 412, 413, 423, 431, 432, 445, 446, 452, 454, 455, 462, 464, 465, 466,
    503, 506, 516, 523, 526, 532, 546, 565, 606, 612, 624, 627, 631, 632, 645, 654, 662, 664, 703,
    712, 723, 731, 732, 734, 743, 754,
];

/// Radios that count 104 codes do not have this one.
const MISSING: u16 = 645;

/// What opens the squelch of a repeater or of the radio.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tone {
    #[default]
    None,
    /// In tenths of a hertz.
    Ctcss(u16),
    /// The code as it is written, and whether it is sent upside down.
    Dcs(u16, bool),
}

impl fmt::Display for Tone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => Ok(()),
            Self::Ctcss(tone) => write!(f, "{}.{}", tone / 10, tone % 10),
            Self::Dcs(code, inverted) => {
                write!(f, "D{code:03}{}", if *inverted { 'I' } else { 'N' })
            }
        }
    }
}

impl FromStr for Tone {
    type Err = String;

    /// "67", "67.0", "D023N", "D023I", or nothing.
    fn from_str(text: &str) -> Result<Self, String> {
        let text = text.trim().replace(',', ".").to_uppercase();
        if text.is_empty() {
            return Ok(Self::None);
        }
        let wrong = || {
            format!(
                "\"{text}\" is no tone. Type a CTCSS tone such as 67.0 or a DCS code such as D023N"
            )
        };
        if let Some(code) = text.strip_prefix('D') {
            let (code, inverted) = match code.strip_suffix(['I', 'R']) {
                Some(code) => (code, true),
                None => (code.trim_end_matches('N'), false),
            };
            let code = code.parse().map_err(|_| wrong())?;
            return match CODES.contains(&code) {
                true => Ok(Self::Dcs(code, inverted)),
                false => Err(wrong()),
            };
        }
        let tone = text.parse::<f64>().map_err(|_| wrong())? * 10.0;
        match (600.0..=3000.0).contains(&tone) {
            true => Ok(Self::Ctcss(tone.round() as u16)),
            false => Err(wrong()),
        }
    }
}

impl Tone {
    /// A tone as a number, or a DCS code as its place in the list.
    pub(crate) fn read(word: u16) -> Self {
        let code = |n: u16| CODES.get(n as usize).copied();
        match word {
            600..=3000 => Self::Ctcss(word),
            1..=105 => code(word - 1).map_or(Self::None, |c| Self::Dcs(c, false)),
            106..=210 => code(word - 106).map_or(Self::None, |c| Self::Dcs(c, true)),
            _ => Self::None,
        }
    }

    /// The kind and the place in the list of its kind, for radios that count them: 0 is none, 1 a CTCSS tone, 2 a DCS
    /// code and 3 one that is upside down.
    pub(crate) fn place(self) -> Result<(u8, u8), String> {
        let place = |found: Option<usize>| {
            found
                .map(|p| p as u8)
                .ok_or_else(|| format!("The radio does not have the tone {self}"))
        };
        Ok(match self {
            Self::None => (0, 0),
            Self::Ctcss(tone) => (1, place(TONES.iter().position(|t| *t == tone))?),
            Self::Dcs(code, inverted) => {
                let codes = CODES.iter().filter(|c| **c != MISSING);
                (
                    2 + u8::from(inverted),
                    place(codes.into_iter().position(|c| *c == code))?,
                )
            }
        })
    }

    pub(crate) fn at(kind: u8, place: u8) -> Self {
        let place = usize::from(place);
        let mut codes = CODES.iter().filter(|c| **c != MISSING);
        let found = match kind {
            1 => TONES.get(place).map(|t| Self::Ctcss(*t)),
            2 | 3 => codes.nth(place).map(|c| Self::Dcs(*c, kind == 3)),
            _ => None,
        };
        found.unwrap_or_default()
    }

    pub(crate) fn write(self) -> u16 {
        match self {
            Self::None => 0,
            Self::Ctcss(tone) => tone,
            Self::Dcs(code, inverted) => {
                let place = CODES.iter().position(|c| *c == code);
                let turned = if inverted { 105 } else { 0 };
                place.map_or(0, |p| p as u16 + 1 + turned)
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Power {
    #[default]
    High,
    Low,
    /// Only a few have it.
    Middle,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Channel {
    pub name: String,
    /// In Hz.
    pub receive: u32,
    /// In Hz. `None` if the radio must not send here.
    pub send: Option<u32>,
    /// Without it the radio stays silent.
    pub receive_tone: Tone,
    pub send_tone: Tone,
    pub power: Power,
    /// 25 kHz instead of 12.5 kHz.
    pub wide: bool,
    /// Whether the radio stops here when it scans.
    pub scan: bool,
}

/// Two digits in each byte, the last ones first, in steps of 10 Hz.
pub(crate) fn read_frequency(bytes: &[u8]) -> Option<u32> {
    let digits = bytes.iter().rev().flat_map(|b| [b >> 4, b & 15]);
    let number = digits
        .into_iter()
        .try_fold(0u32, |n, d| (d < 10).then(|| n * 10 + u32::from(d)));
    number.and_then(|n| n.checked_mul(10)).filter(|n| *n > 0)
}

pub(crate) fn write_frequency(frequency: u32) -> [u8; 4] {
    let mut rest = frequency / 10;
    [(); 4].map(|()| {
        let two = (rest % 100) as u8;
        rest /= 100;
        two / 10 * 16 + two % 10
    })
}

impl Channel {
    pub(crate) fn check(&self, family: Family) -> Result<(), String> {
        family.possible(self.receive)?;
        self.send.map_or(Ok(()), |send| family.possible(send))?;
        for tone in [self.receive_tone, self.send_tone] {
            if family.facts().counts_tones {
                tone.place()?;
            }
            if !family.layout().knows(tone) {
                return Err(format!("The radio does not have the tone {tone}"));
            }
        }
        family.layout().fits(self)
    }

    /// `None` if the place is empty or holds something that is no channel. The name is as long as it can be.
    pub(crate) fn read(row: &[u8], name: &[u8]) -> Option<Self> {
        let receive = read_frequency(&row[..4])?;
        let word = |at: usize| u16::from_le_bytes([row[at], row[at + 1]]);
        let letters = name.iter().take_while(|b| (32..127).contains(*b));
        let letters: String = letters.map(|b| char::from(*b)).collect();
        Some(Self {
            name: letters.trim_end().into(),
            receive,
            send: read_frequency(&row[4..8]),
            receive_tone: Tone::read(word(8)),
            send_tone: Tone::read(word(10)),
            power: match row[14] & 3 {
                0 => Power::High,
                1 => Power::Low,
                _ => Power::Middle,
            },
            wide: row[15] & 0x40 != 0,
            scan: row[15] & 4 != 0,
        })
    }

    /// Leaves alone what this says nothing about, such as the codes that are sent when the key is pressed.
    pub(crate) fn write(&self, row: &mut [u8], name: &mut [u8], family: Family) {
        let letters = family.letters();
        let new = Self::read(row, &name[..letters]).is_none();
        if new {
            row.fill(0);
        }
        // What a tone means that is not understood must survive a change of the name.
        let old = Self::read(row, &name[..letters]).unwrap_or_default();
        row[..4].copy_from_slice(&write_frequency(self.receive));
        row[4..8].copy_from_slice(&self.send.map_or([0xff; 4], write_frequency));
        if old.receive_tone != self.receive_tone {
            row[8..10].copy_from_slice(&self.receive_tone.write().to_le_bytes());
        }
        if old.send_tone != self.send_tone {
            row[10..12].copy_from_slice(&self.send_tone.write().to_le_bytes());
        }
        if old.power != self.power {
            let power = match self.power {
                Power::High => 0,
                Power::Low => 1,
                Power::Middle => 2,
            };
            row[14] = row[14] & !3 | power;
        }
        row[15] = row[15] & !0x44 | u8::from(self.wide) << 6 | u8::from(self.scan) << 2;
        if new || old.name != self.name {
            name.fill(0xff);
            for (to, letter) in name.iter_mut().zip(family.usual(&self.name).bytes()) {
                *to = letter;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_as_the_description_has_it() {
        // 00 25 27 46 is 462.725 MHz.
        let mut row = [0; 16];
        row[..4].copy_from_slice(&[0x00, 0x25, 0x27, 0x46]);
        row[4..8].copy_from_slice(&[0xff; 4]);
        row[10..12].copy_from_slice(&[0x0b, 0x04]);
        row[14] = 1;
        row[15] = 0x44;
        let mut name = [0xff; 16];
        name[..5].copy_from_slice(b"RPT 1");
        let channel = Channel::read(&row, &name[..7]).unwrap();
        let expected = Channel {
            name: "RPT 1".into(),
            receive: 462_725_000,
            send: None,
            receive_tone: Tone::None,
            send_tone: Tone::Ctcss(1035),
            power: Power::Low,
            wide: true,
            scan: true,
        };
        assert_eq!(channel, expected);
        let (mut again, mut letters) = ([0xff; 16], [0xff; 16]);
        channel.write(&mut again, &mut letters, Family::Uv5r);
        assert_eq!((again, letters), (row, name));
        assert_eq!(Channel::read(&[0xff; 16], &name), None);
        assert_eq!(Channel::read(&[0xaa; 16], &name), None);
    }

    #[test]
    fn what_is_not_known_stays() {
        let mut row = [0; 16];
        row[..4].copy_from_slice(&write_frequency(145_500_000));
        row[4..8].copy_from_slice(&write_frequency(145_500_000));
        // No tone that is known, a PTT code, an unknown bit and the busy lock.
        row[8..10].copy_from_slice(&500u16.to_le_bytes());
        (row[12], row[13], row[14], row[15]) = (7, 0x20, 0x80, 0x1b);
        let mut name = [0xff; 16];
        let mut channel = Channel::read(&row, &name[..7]).unwrap();
        channel.name = "s20 fm calling".into();
        channel.power = Power::Low;
        let mut changed = row;
        channel.write(&mut changed, &mut name, Family::Uv5r);
        assert_eq!(&name[..8], b"S20 FM\xff\xff");
        row[14] = 0x81;
        assert_eq!(changed, row);
    }

    #[test]
    fn tones() {
        for (text, tone, word) in [
            ("", Tone::None, 0),
            ("67.0", Tone::Ctcss(670), 670),
            ("D023N", Tone::Dcs(23, false), 1),
            ("D754N", Tone::Dcs(754, false), 105),
            ("D023I", Tone::Dcs(23, true), 106),
            ("D311N", Tone::Dcs(311, false), 53),
        ] {
            assert_eq!(text.parse(), Ok(tone));
            assert_eq!(tone.to_string(), text);
            assert_eq!((tone.write(), Tone::read(word)), (word, tone));
        }
        assert_eq!("74,4".parse(), Ok(Tone::Ctcss(744)));
        for wrong in ["D024N", "20", "hello", "D", "nan"] {
            assert!(wrong.parse::<Tone>().is_err(), "{wrong}");
        }
        assert_eq!(Tone::read(0xffff), Tone::None);
    }

    #[test]
    fn tones_of_radios_that_count_them() {
        for (tone, place) in [
            (Tone::None, (0, 0)),
            (Tone::Ctcss(670), (1, 0)),
            (Tone::Ctcss(2541), (1, 49)),
            (Tone::Dcs(23, false), (2, 0)),
            (Tone::Dcs(754, true), (3, 103)),
        ] {
            assert_eq!(tone.place(), Ok(place));
            assert_eq!(Tone::at(place.0, place.1), tone);
        }
        assert!(Tone::Dcs(645, false).place().is_err());
        assert!(Tone::Ctcss(671).place().is_err());
        assert_eq!(Tone::at(1, 50), Tone::None);
        assert_eq!(Tone::at(2, 104), Tone::None);
    }

    #[test]
    fn frequencies_that_fit() {
        for (family, good, bad) in [
            (
                Family::Uv5r,
                &[145_990_000, 437_802_500, 446_006_250, 400_000_000][..],
                &[100_000_000, 145_991_000, 222_000_000, 520_002_500][..],
            ),
            (
                Family::UvK5,
                &[118_275_000, 145_991_000],
                &[90_000_000, 145_500_001],
            ),
            (Family::Bf888s, &[446_006_250], &[145_500_000, 480_000_000]),
        ] {
            for frequency in good {
                assert_eq!(family.possible(*frequency), Ok(()));
            }
            for frequency in bad {
                assert!(family.possible(*frequency).is_err(), "{frequency}");
            }
        }
    }
}
