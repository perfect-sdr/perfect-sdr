// SPDX-License-Identifier: MPL-2.0

//! The radios of Wouxun with 1000 channels, from the KG-UV8D on. Everything they say stands in a frame with a sum at its
//! end, and most of them mix the bytes in it: each one with the one that went before it.

use std::ops::Range;
use std::time::Duration;

use crate::channel::Power;
use crate::family::{Facts, Family, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::program::sum;
use crate::settings::{GRADES, SWITCH, Setting, setting};
use crate::table::{self, Digits, Flag, Marks, Names, Table, Tones};

/// How the frames of a radio are.
pub(crate) struct Frames {
    pub start: u8,
    /// What the first byte is mixed with, if it mixes them.
    pub seed: Option<u8>,
    /// The bits of the sum that count.
    pub mask: u8,
    /// How the name begins that it says.
    pub name: &'static [u8],
    /// Where that stands in the memory, if it does not say it by itself.
    pub place: Option<usize>,
}

const MARKS: Marks = Marks {
    code: 0x4000,
    turned: 0x2000,
    tone: 0x8000,
    is_octal: true,
    is_turned: true,
};
const OLD_MARKS: Marks = Marks {
    code: 0x2800,
    turned: 0x8000,
    ..MARKS
};
const MARKS_OF_9: Marks = Marks {
    code: 0x8000,
    turned: 0x4000,
    tone: 0,
    ..MARKS
};

const TWO: &[Power] = &[Power::Low, Power::High];

const UV8: Table = Table {
    start: 0x0910,
    digits: Digits::NumberFirst,
    tones: Tones::Marked(MARKS),
    power: (12, 1, TWO),
    narrow: Flag::Bit(13, 0, false),
    scan: Flag::Bit(13, 5, true),
    used: Flag::Byte(0x7671, 158, 0, Some(0)),
    names: Names::Apart(0x478c, 12),
    letters: 8,
    pad: 0,
    no_tone: [0; 2],
    ..table::USUAL
};
const LAYOUT_8D: Table = Table {
    tones: Tones::Marked(OLD_MARKS),
    used: Flag::Byte(0x6701, 158, 0, Some(0)),
    names: Names::Apart(0x4788, 8),
    no_tone: [0xff; 2],
    ..UV8
};
const LAYOUT_8E: Table = Table {
    tones: Tones::Marked(OLD_MARKS),
    ..UV8
};
const LAYOUT_WV50: Table = Table {
    narrow: Flag::Bit(13, 0, true),
    letters: 12,
    ..LAYOUT_8E
};
const LAYOUT_935: Table = Table {
    power: (12, 0, &[Power::Low, Power::Middle, Power::High]),
    erased: 0,
    ..UV8
};
const LAYOUT_XS20: Table = Table {
    power: (12, 0, &[Power::Low, Power::High, Power::High]),
    ..LAYOUT_935
};
const LAYOUT_96: Table = Table {
    start: 0x05f0,
    digits: Digits::Number,
    tones: Tones::Marked(Marks {
        is_turned: false,
        ..MARKS
    }),
    power: (12, 0, TWO),
    used: Flag::Byte(0x3201, 158, 0, Some(0)),
    names: Names::Apart(0x1f0c, 12),
    letters: 12,
    // The first group of calls.
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0],
    silent: 0,
    ..LAYOUT_935
};
const LAYOUT_9: Table = Table {
    start: 0x0a00,
    tones: Tones::Marked(MARKS_OF_9),
    receive_tone: 10,
    send_tone: 8,
    power: (13, 3, &[Power::Low, Power::Middle, Power::High]),
    narrow: Flag::Any(13, 3, 1),
    scan: Flag::Bit(13, 6, true),
    // What stands for an empty place is not the same in all of them, but then it has no frequency either.
    used: Flag::Byte(0x7000, 0x41, 0xfc, None),
    names: Names::Apart(0x4900, 8),
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xfc, 0xff],
    ..UV8
};
const LAYOUT_980: Table = Table {
    digits: Digits::DecimalFirst,
    tones: Tones::Marked(Marks {
        is_octal: false,
        ..MARKS_OF_9
    }),
    power: (
        13,
        3,
        &[Power::Low, Power::Middle, Power::High, Power::High],
    ),
    narrow: Flag::Bit(13, 0, true),
    // One that was deleted on the radio itself is only marked.
    used: Flag::Byte(0x7000, 0, 0xff, Some(0x80)),
    named: Flag::Bit(13, 7, true),
    // The tone alone opens the sound.
    fresh: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x08, 0, 0, 0],
    ..LAYOUT_9
};

/// They are in the same order in most of them.
const SETTINGS: &[Setting] = &[
    setting("Battery saver", 0x819, SWITCH),
    setting("Sends when you speak", 0x81e, GRADES),
    setting("Key beep", 0x81c, SWITCH),
    setting("Voice of the radio", 0x815, SWITCH),
];

/// The limits of its bands, and where it was made.
const OWN: &[Range<usize>] = &[0x0000..0x0480];

pub(crate) const UV8D: Facts = Facts {
    maker: "Wouxun",
    model: "KG-UV8D",
    numbers: 1..1000,
    letters: 8,
    bands: &[(134_000_000, 175_000_000), (400_000_000, 520_000_000)],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x8000,
    read: &[0x0000..0x8000],
    own: OWN,
    settings: SETTINGS,
    baud: 19200,
    piece: 0x40,
    block: 0x40,
    layout: &LAYOUT_8D,
    speech: Speech::Wouxun(Frames {
        start: 0x7d,
        seed: None,
        ..FRAMES
    }),
    has_middle: false,
    has_small_letters: true,
    also: &[],
    name: Named::Nowhere,
    is_fixed: false,
};
const FRAMES: Frames = Frames {
    start: 0x7a,
    seed: Some(0x57),
    mask: 0xff,
    name: b"KG-UV8D",
    place: None,
};

pub(crate) const UV8D_PLUS: Facts = Facts {
    model: "KG-UV8D Plus",
    bands: &[(134_000_000, 175_000_000), (300_000_000, 520_000_000)],
    layout: &UV8,
    speech: Speech::Wouxun(FRAMES),
    ..UV8D
};

pub(crate) const UV8E: Facts = Facts {
    model: "KG-UV8E",
    bands: &[
        (134_000_000, 175_000_000),
        (220_000_000, 260_000_000),
        (350_000_000, 520_000_000),
    ],
    layout: &LAYOUT_8E,
    speech: Speech::Wouxun(Frames {
        start: 0x7b,
        name: b"KG-UV8D-A",
        ..FRAMES
    }),
    ..UV8D
};

pub(crate) const KG935G: Facts = Facts {
    model: "KG-935G",
    bands: &[(30_000_000, 999_999_990)],
    // The maker writes its parts in pieces of different lengths, and this fits all of them.
    block: 0x10,
    layout: &LAYOUT_935,
    speech: Speech::Wouxun(Frames {
        start: 0x7c,
        name: b"KG-UV8D-B",
        ..FRAMES
    }),
    has_middle: true,
    also: &["KG-935G Plus", "KG-935H", "KG-UV8H"],
    ..UV8D
};

pub(crate) const XS20G: Facts = Facts {
    model: "KG-XS20G",
    layout: &LAYOUT_XS20,
    speech: Speech::Wouxun(Frames {
        start: 0x79,
        name: b"KG-UV8D-A",
        ..FRAMES
    }),
    has_middle: false,
    also: &["KG-XS20G Plus", "KG-XS20H"],
    // Its settings are not known well enough to write them.
    own: &[0x0000..0x0900],
    settings: &[],
    ..KG935G
};

pub(crate) const WV50: Facts = Facts {
    model: "KG-WV50",
    letters: 12,
    bands: &[(136_000_000, 175_000_000), (350_000_000, 480_000_000)],
    own: &[0x0000..0x0900, 0x7a60..0x8000],
    settings: &[],
    piece: 0x20,
    block: 0x20,
    layout: &LAYOUT_WV50,
    speech: Speech::Wouxun(Frames {
        start: 0x78,
        name: b"KG-UV8D-A",
        ..FRAMES
    }),
    ..UV8D
};

pub(crate) const UV96G: Facts = Facts {
    model: "KG-UV96G",
    numbers: 1..401,
    letters: 12,
    bands: &[(108_000_000, 175_000_000), (400_000_000, 480_000_000)],
    size: 0x3800,
    read: &[0x0000..0x3800],
    own: &[0x0000..0x0420],
    settings: &[
        setting("Battery saver", 0x421, SWITCH),
        setting("Sends when you speak", 0x425, GRADES),
        setting("Key beep", 0x429, SWITCH),
        setting("Voice of the radio", 0x428, SWITCH),
    ],
    baud: 9600,
    // The parts that are written begin in the middle of larger pieces.
    block: 0x10,
    layout: &LAYOUT_96,
    speech: Speech::Wouxun(Frames {
        start: 0x7c,
        name: b"T3\0",
        place: Some(0x0376),
        ..FRAMES
    }),
    ..UV8D
};

pub(crate) const UV9D: Facts = Facts {
    model: "KG-UV9D Plus",
    bands: &[
        (108_000_000, 180_997_500),
        (219_000_000, 250_997_500),
        (350_000_000, 520_000_000),
        (700_000_000, 986_997_500),
    ],
    own: &[0x0000..0x0740],
    settings: &[
        setting("Sends when you speak", 0x8ad, GRADES),
        setting("Key beep", 0x886, SWITCH),
    ],
    block: 0x10,
    layout: &LAYOUT_9,
    speech: Speech::Wouxun(Frames {
        start: 0x7d,
        seed: Some(0x52),
        mask: 0x0f,
        name: b"KG-UV9D",
        ..FRAMES
    }),
    has_middle: true,
    also: &["KG-UV9K", "KG-UV9PX", "KG-UV9GX", "KG-UV9G Pro"],
    ..UV8D
};

pub(crate) const UV980P: Facts = Facts {
    model: "KG-UV980P",
    bands: &[(26_000_000, 999_999_990)],
    settings: &[],
    layout: &LAYOUT_980,
    speech: Speech::Wouxun(Frames {
        start: 0xda,
        mask: 0x0f,
        name: b"KG-UV950",
        ..FRAMES
    }),
    also: &["KG-1000G", "KG-1000G Plus"],
    ..UV9D
};

/// What a frame is about.
pub(crate) const WHO: u8 = 0x80;
pub(crate) const STOPS: u8 = 0x81;
pub(crate) const GIVE: u8 = 0x82;
pub(crate) const TAKE: u8 = 0x83;
/// The third byte says who talks.
pub(crate) const PROGRAM: u8 = 0xff;

const TRIES: usize = 10;
const PATIENCE: Duration = Duration::from_millis(1500);
const REST: Duration = Duration::from_millis(100);

impl Frames {
    /// The frame around some bytes.
    pub(crate) fn wrap(&self, about: u8, who: u8, bytes: &[u8]) -> Vec<u8> {
        let mut frame = [&[self.start, about, who, bytes.len() as u8], bytes].concat();
        frame.push(sum(&frame[1..]) & self.mask);
        if let Some(mut last) = self.seed {
            for byte in &mut frame[4..] {
                *byte ^= last;
                last = *byte;
            }
        }
        frame
    }

    /// The bytes of a frame, given its first four and all others. `None` if the sum is wrong.
    pub(crate) fn unwrap(&self, head: &[u8], mut rest: Vec<u8>) -> Option<Vec<u8>> {
        if let Some(mut last) = self.seed {
            for byte in &mut rest {
                let next = *byte;
                *byte ^= last;
                last = next;
            }
        }
        let check = rest.pop()?;
        let right = sum(&head[1..]).wrapping_add(sum(&rest)) & self.mask;
        (check == right).then_some(rest)
    }
}

pub(crate) struct Talk {
    family: Family,
    frames: &'static Frames,
}

/// What came back.
enum Heard {
    Bytes(Vec<u8>),
    Broken,
    Nothing,
}

impl Talk {
    pub(crate) fn new(family: Family, frames: &'static Frames) -> Self {
        Self { family, frames }
    }

    fn ask(&self, port: &mut Port, about: u8, bytes: &[u8]) -> Result<Heard, String> {
        port.send(&self.frames.wrap(about, PROGRAM, bytes))?;
        let Some(head) = port.bytes(4, PATIENCE)? else {
            return Ok(Heard::Nothing);
        };
        if head[..2] != [self.frames.start, about] {
            return Ok(Heard::Broken);
        }
        let Some(rest) = port.bytes(usize::from(head[3]) + 1, PATIENCE)? else {
            return Ok(Heard::Nothing);
        };
        Ok(match self.frames.unwrap(&head, rest) {
            Some(bytes) => Heard::Bytes(bytes),
            None => Heard::Broken,
        })
    }

    /// Asks until the answer is whole. The first one of a radio often is not, and right after writing it hears nothing for a
    /// moment.
    fn insist(&self, port: &mut Port, about: u8, bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let mut silent = 0;
        for _ in 0..TRIES {
            port.clear()?;
            match self.ask(port, about, bytes)? {
                Heard::Bytes(bytes) => return Ok(Some(bytes)),
                Heard::Broken => port.rest(REST),
                Heard::Nothing if silent < 3 => silent += 1,
                Heard::Nothing => break,
            }
        }
        Ok(None)
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        let name = match self.frames.place {
            None => self.insist(port, WHO, &[])?,
            Some(place) => {
                let [high, low] = (place as u16).to_be_bytes();
                let answer = self.insist(port, GIVE, &[high, low, 16])?;
                answer.and_then(|a| Some(a.get(2..)?.to_vec()))
            }
        };
        let name = name.ok_or(SILENT)?;
        match name.starts_with(self.frames.name) {
            true => Ok(name),
            false => Err(format!(
                "The radio on the cable is not a {}. Choose what it is in its details",
                self.family.model()
            )),
        }
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let [high, low] = (address as u16).to_be_bytes();
        match self.ask(port, GIVE, &[high, low, count as u8])? {
            Heard::Bytes(bytes) if bytes.len() == count + 2 && bytes[..2] == [high, low] => {
                Ok(bytes[2..].to_vec())
            }
            Heard::Bytes(_) => Err(format!(
                "The radio answered something else at {address:04X}"
            )),
            Heard::Broken => Err(format!(
                "Something was lost on the way from the radio at {address:04X}"
            )),
            Heard::Nothing => Err(format!("The radio went silent at {address:04X}")),
        }
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let place = (address as u16).to_be_bytes();
        match self.ask(port, TAKE, &[&place, row].concat())? {
            Heard::Bytes(bytes) if bytes == place => Ok(()),
            Heard::Nothing => Err(format!("The radio went silent at {address:04X}")),
            _ => Err(format!(
                "The radio refused what was written at {address:04X}"
            )),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        port.send(&self.frames.wrap(STOPS, PROGRAM, &[]))
    }
}
