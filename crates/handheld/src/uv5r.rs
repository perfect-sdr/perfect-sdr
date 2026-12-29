// SPDX-License-Identifier: MPL-2.0

//! How a UV-5R talks over its cable: 9600 baud. The program asks, the radio only answers.
//!
//! Seven magic bytes begin, the radio agrees with [`YES`]. It says what it is after a 2, and agrees once more. Then
//! `S`, an address and a length read a piece, and `X`, an address, a length and the bytes write one.

use std::ops::Range;
use std::time::Duration;

use crate::channel::{Channel, Tone};
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::image::ROW;
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::settings::{LEVELS, SAVER, SWITCH, VOICE, setting};

/// Channels, settings and names.
pub(crate) const MAIN: Range<usize> = 0..0x1800;
/// The greeting, the version, and what belongs to this one radio: limits of the bands and adjustment of the squelch.
pub(crate) const EXTRA: Range<usize> = 0x1ec0..0x2000;
const NAMES: usize = 0x1000;
const LETTERS: usize = 7;
const VERSION: Range<usize> = 0x1ef0..0x1efe;

const VOX: &[&str] = &["Off", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
const SHOWN: &[&str] = &["Number", "Name", "Frequency"];

pub(crate) const UV5R: Facts = Facts {
    maker: "Baofeng",
    model: "UV-5R",
    numbers: 0..128,
    letters: LETTERS,
    bands: &[(136_000_000, 174_000_000), (400_000_000, 520_000_000)],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x2000,
    read: &[MAIN, EXTRA],
    // Newer radios keep something in the first two that must not change.
    own: &[0x0cf0..0x0d00, 0x0df0..0x0e00, EXTRA],
    // In the order of the menu of the radio.
    settings: &[
        setting("Radio squelch", 0x0e20, LEVELS),
        setting("Battery saver", 0x0e23, SAVER),
        setting("Sends when you speak", 0x0e24, VOX),
        setting("Dual watch", 0x0e27, SWITCH),
        setting("Key beep", 0x0e28, SWITCH),
        setting("Voice of the radio", 0x0e2e, VOICE),
        setting("Upper line shows", 0x0e35, SHOWN),
        setting("Lower line shows", 0x0e36, SHOWN),
        setting("Not on a busy channel", 0x0e37, SWITCH),
        setting("Keys lock by themselves", 0x0e38, SWITCH),
    ],
    baud: 9600,
    piece: 0x40,
    block: ROW,
    layout: &USUAL_MEMORY,
    // The second one is of the first radios.
    speech: Speech::Uv5r(&[USUAL, b"\x50\xbb\xff\x01\x25\x98\x4d"]),
    has_middle: false,
    has_small_letters: false,
    also: &[
        "UV-5X", "GT-5R", "RT5R", "RT5RV", "RT5", "RH5R", "UV-5R EX", "A-5R",
    ],
    name: Named::First,
    is_fixed: false,
};

/// These only have another first word or another power.
pub(crate) const UV82: Facts = Facts {
    model: "UV-82",
    speech: Speech::Uv5r(&[b"\x50\xbb\xff\x20\x13\x01\x05"]),
    ..UV5R
};

pub(crate) const UV82HP: Facts = Facts {
    model: "UV-82HP",
    also: &["UV-82 Pro"],
    layout: &TURNED_MEMORY,
    has_middle: true,
    ..UV82
};

pub(crate) const BFF8HP: Facts = Facts {
    model: "BF-F8HP",
    also: &[
        "UV-5XP",
        "GA-5S",
        "RT5(tri-power)",
        "TD-UV5R TriPower",
        "TI-F8+",
        "TS-T9+",
        "UV-5R Pro",
        "KT-980HP",
    ],
    layout: &TURNED_MEMORY,
    speech: Speech::Uv5r(&[USUAL, THREE]),
    has_middle: true,
    ..UV5R
};

/// These keep their files in another way.
pub(crate) const UV9R: Facts = Facts {
    model: "UV-9R",
    layout: &TURNED_MEMORY,
    speech: Speech::Uv5r(&[THREE, b"\x50\xbb\xff\x20\x12\x05\x25"]),
    has_middle: true,
    also: &[
        "WP970I",
        "BF-A58",
        "RH5X",
        "UV-9R Pro",
        "UV-82WP",
        "GT-3WP",
        "RT6",
        "UV-9G",
    ],
    name: Named::Last,
    ..UV5R
};

pub(crate) const BFA58S: Facts = Facts {
    model: "BF-A58S",
    bands: THREE_BANDS,
    speech: Speech::Uv5r(&[THREE, USUAL]),
    also: &["UV-82III", "UV-S9X3"],
    name: Named::Last,
    ..UV5R
};

pub(crate) const BF5RX: Facts = Facts {
    model: "5RX",
    bands: FIVE_BANDS,
    speech: Speech::Uv5r(&[USUAL]),
    name: Named::Last,
    ..UV5R
};

const THREE_BANDS: &[(u32, u32)] = &[
    (136_000_000, 174_000_000),
    (200_000_000, 260_000_000),
    (400_000_000, 520_000_000),
];
const FIVE_BANDS: &[(u32, u32)] = &[
    (108_000_000, 174_000_000),
    (200_000_000, 260_000_000),
    (350_000_000, 390_000_000),
    (400_000_000, 520_000_000),
];

pub(crate) const UV5RX3: Facts = Facts {
    model: "UV-5RX3",
    bands: THREE_BANDS,
    ..UV5R
};

pub(crate) const UV82X3: Facts = Facts {
    model: "UV-82X3",
    bands: THREE_BANDS,
    ..UV82
};

pub(crate) const UV5G_PRO: Facts = Facts {
    model: "UV-5G Pro",
    bands: FIVE_BANDS,
    ..UV5R
};

pub(crate) const F11: Facts = Facts {
    model: "F-11",
    speech: Speech::Uv5r(&[b"\x50\xbb\xff\x13\xa1\x11\xdd"]),
    ..UV5R
};

/// For the service that is called GMRS in America.
pub(crate) const UV5G: Facts = Facts {
    maker: "Radioddity",
    model: "UV-5G",
    speech: Speech::Uv5r(&[b"\x50\xbb\xff\x20\x12\x06\x25"]),
    ..UV5R
};

/// It shows on its screen what two more bits of a channel say.
pub(crate) const BJ_UV55: Facts = Facts {
    maker: "Baojie",
    model: "BJ-UV55",
    letters: 6,
    layout: &Memory {
        has_marks: true,
        ..USUAL_MEMORY
    },
    speech: Speech::Uv5r(&[b"\x50\xbb\xdd\x55\x63\x98\x4d"]),
    ..UV5R
};

pub(crate) const UV6: Facts = Facts {
    model: "UV-6",
    numbers: 1..129,
    layout: &Memory {
        first: 1,
        ..USUAL_MEMORY
    },
    speech: Speech::Uv5r(&[
        b"\x50\xbb\xff\x20\x12\x08\x23",
        b"\x50\xbb\xff\x12\x03\x98\x4d",
    ]),
    ..UV5R
};

pub(crate) const UV6R: Facts = Facts {
    model: "UV-6R",
    speech: Speech::Uv5r(&[b"\x50\xbb\xff\x20\x14\x11\x22"]),
    name: Named::Last,
    ..UV5R
};

pub(crate) const UV5X3: Facts = Facts {
    maker: "BTECH",
    model: "UV-5X3",
    bands: &[
        (130_000_000, 180_000_000),
        (220_000_000, 226_000_000),
        (400_000_000, 521_000_000),
    ],
    speech: Speech::Uv5r(&[b"\x50\x0d\x0c\x20\x16\x03\x28"]),
    name: Named::Last,
    ..UV5R
};

pub(crate) const UV5R3: Facts = Facts {
    maker: "MTC",
    model: "UV-5R-3",
    bands: THREE_BANDS,
    speech: Speech::Uv5r(&[b"\x50\x0d\x0c\x20\x17\x09\x19"]),
    name: Named::Last,
    ..UV5R
};

pub(crate) const GMRS_V1: Facts = Facts {
    maker: "BTECH",
    model: "GMRS-V1",
    speech: Speech::Uv5r(&[b"\x50\x5f\x20\x15\x12\x15\x4d"]),
    name: Named::Last,
    ..UV5R
};

/// With 200 channels, so that their names go on into places that are free in the others.
pub(crate) const GMRS_V2: Facts = Facts {
    model: "GMRS-V2",
    also: &["MURS-V2"],
    numbers: 0..200,
    read: &[0..0x2000],
    own: &[0x1c80..0x2000],
    speech: Speech::Uv5r(&[b"\x50\x5f\x20\x21\x12\x15\x4d"]),
    ..GMRS_V1
};

/// For the service that is called MURS in America: five frequencies in 15 channels.
pub(crate) const MURS_V1: Facts = Facts {
    model: "MURS-V1",
    numbers: 1..16,
    bands: &[(151_000_000, 155_000_000)],
    layout: &Memory {
        first: 1,
        place: 1,
        ..USUAL_MEMORY
    },
    is_fixed: true,
    ..GMRS_V1
};

/// `is_turned` is for radios with three powers: low is the last one, not the second.
pub(crate) struct Memory {
    pub is_turned: bool,
    /// The number of the first channel.
    pub first: usize,
    /// The place of the first channel, in rows.
    pub place: usize,
    /// A channel says once more that it lies above 400 MHz and that it sends a tone.
    pub has_marks: bool,
}

const USUAL_MEMORY: Memory = Memory {
    is_turned: false,
    first: 0,
    place: 0,
    has_marks: false,
};
const TURNED_MEMORY: Memory = Memory {
    is_turned: true,
    ..USUAL_MEMORY
};

const POWER: usize = 14;

impl Memory {
    fn at(&self, number: usize) -> usize {
        (number - self.first + self.place) * ROW
    }

    /// The numbers 1 and 2 change their places.
    fn turn(&self, row: &mut [u8]) {
        if self.is_turned && matches!(row[POWER] & 3, 1 | 2) {
            row[POWER] ^= 3;
        }
    }
}

impl Layout for Memory {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        let places = [self.at(number), NAMES + self.at(number)];
        places.map(|start| start..start + ROW).into()
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let name = &memory[NAMES + self.at(number)..][..LETTERS];
        let mut row = memory[self.at(number)..][..ROW].to_vec();
        self.turn(&mut row);
        Channel::read(&row, name)
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let (channels, names) = memory.split_at_mut(NAMES);
        let row = &mut channels[self.at(number)..][..ROW];
        let name = &mut names[self.at(number)..][..ROW];
        match channel {
            Some(channel) => {
                self.turn(row);
                channel.write(row, name, Family::Uv5r);
                self.turn(row);
                if self.has_marks {
                    let is_high = channel.receive > 400_000_000;
                    row[12] = row[12] & !0x10 | u8::from(is_high) << 4;
                    let has_tone = matches!(channel.send_tone, Tone::Ctcss(_));
                    row[13] = row[13] & !1 | u8::from(has_tone);
                }
            }
            None => {
                row.fill(0xff);
                name.fill(0xff);
            }
        }
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[self.at(number)..][..4].iter().all(|b| *b == 0xff)
    }
}

/// The version of the program in the radio, as far as it tells.
pub(crate) fn version(memory: &[u8]) -> String {
    let letters = memory[VERSION].iter().filter(|b| (32..127).contains(*b));
    let letters: String = letters.map(|b| char::from(*b)).collect();
    letters.trim().into()
}

const YES: u8 = 6;
/// Of radios since 2012.
const USUAL: &[u8; 7] = b"\x50\xbb\xff\x20\x12\x07\x25";
/// Of those with three powers.
const THREE: &[u8; 7] = b"\x50\xbb\xff\x20\x14\x04\x13";
const TRIES: usize = 6;
/// Bytes with which a radio may say what it is.
const LONGEST: usize = 14;

const PATIENCE: Duration = Duration::from_millis(1500);
/// The radio needs a moment to keep what it was given.
const REST: Duration = Duration::from_millis(50);

pub(crate) struct Talk(pub &'static [&'static [u8; 7]]);

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        greet(port, self.0)
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let [high, low] = (address as u16).to_be_bytes();
        port.send(&[b'S', high, low, count as u8])?;
        let silent = || format!("The radio went silent at {address:04X}");
        let mut first = port.byte(PATIENCE)?;
        // Some agree with the piece before only now.
        if first == Some(YES) {
            first = port.byte(PATIENCE)?;
        }
        let head = port.bytes(3, PATIENCE)?.ok_or_else(silent)?;
        if first != Some(b'X') || head != [high, low, count as u8] {
            return Err(format!(
                "The radio answered something else at {address:04X}"
            ));
        }
        let piece = port.bytes(count, PATIENCE)?.ok_or_else(silent)?;
        port.send(&[YES])?;
        port.byte(Duration::from_millis(200))?;
        Ok(piece)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let [high, low] = (address as u16).to_be_bytes();
        let mut message = vec![b'X', high, low, row.len() as u8];
        message.extend(row);
        port.send(&message)?;
        let answer = port.byte(PATIENCE)?;
        port.rest(REST);
        match answer {
            Some(YES) => Ok(()),
            Some(_) => Err(format!(
                "The radio refused what was written at {address:04X}"
            )),
            None => Err(format!("The radio went silent at {address:04X}")),
        }
    }
}

/// Some radios say what they are with twelve bytes instead of eight.
fn short(ident: &[u8]) -> Option<Vec<u8>> {
    if ident.first() != Some(&0xaa) || ident.last() != Some(&0xdd) {
        return None;
    }
    match ident {
        [a, _, _, b, _, c, _, rest @ ..] if ident.len() == 12 => {
            Some([&[*a, *b, *c], rest].concat())
        }
        _ => (ident.len() == 8 || ident.len() == LONGEST).then(|| ident.into()),
    }
}

/// Returns what the radio says it is.
fn greet(port: &mut Port, hello: &[&[u8; 7]]) -> Result<Vec<u8>, String> {
    for number in 0..TRIES {
        port.clear()?;
        // It misses some if they come at full speed.
        for byte in hello[number % hello.len()] {
            port.send(&[*byte])?;
            port.rest(Duration::from_millis(10));
        }
        if port.byte(PATIENCE)? != Some(YES) {
            port.rest(Duration::from_millis(300));
            continue;
        }
        port.send(&[2])?;
        let mut ident = Vec::new();
        while ident.len() < LONGEST && ident.last() != Some(&0xdd) {
            match port.byte(PATIENCE)? {
                Some(byte) => ident.push(byte),
                None => break,
            }
        }
        let ident = short(&ident).ok_or(
            "This radio is of a kind that is not known here. Nothing was written".to_string(),
        )?;
        port.send(&[YES])?;
        if port.byte(PATIENCE)? != Some(YES) {
            return Err("The radio does not let its memory be read".into());
        }
        return Ok(ident);
    }
    Err(SILENT.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Power;

    #[test]
    fn three_powers() {
        let mut memory = vec![0xff; UV5R.size];
        for (family, power, number) in [
            (Family::Uv5r, Power::Low, 1),
            (Family::BfF8hp, Power::High, 0),
            (Family::BfF8hp, Power::Middle, 1),
            (Family::Uv82hp, Power::Low, 2),
        ] {
            let channel = Channel {
                receive: 145_500_000,
                send: Some(145_500_000),
                power,
                ..Default::default()
            };
            let layout = family.layout();
            layout.write(&mut memory, 3, Some(&channel));
            assert_eq!(memory[3 * ROW + POWER], number, "{family:?}");
            assert_eq!(layout.channel(&memory, 3), Some(channel));
        }
    }
}
