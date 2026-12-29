// SPDX-License-Identifier: MPL-2.0

//! The newer radios of Baofeng, from the UV-17 Pro to the UV-5R Mini: 115200 baud and about a thousand channels.
//!
//! A word of 16 letters begins, and the radio agrees with [`YES`]. It tells about itself after an `F` and an `M`. A last
//! message says with which four letters everything is mixed from now on. Then `R`, an address and a length read a piece,
//! and `W`, an address, a length and the bytes write one. An `E` ends it.
//!
//! The places of channels, settings and codes are far apart in the memory, and there is nothing between them.

use std::ops::Range;
use std::time::Duration;

use crate::channel::Channel;
use crate::family::{Facts, Family, Layout, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::settings::{LEVELS, SWITCH, Setting, setting};

/// Bytes of a channel, with its name.
const SIZE: usize = 32;
const NAME: usize = 20;
const LETTERS: usize = 12;
/// Has the bit for a narrow channel. A UV-5R has the same bit for a wide one.
const KIND: usize = 15;
const NARROW: u8 = 0x40;
pub(crate) const BLOCK: usize = 0x40;

/// Channels and what is tuned in, settings, the codes for the keys, and names of groups.
const PLACES: &[Range<usize>] = &[0..0x8040, 0x9000..0x9040, 0xa000..0xa2c0, 0xd000..0xd040];

const FEW: &[&str] = &["0", "1", "2", "3", "4", "5"];
const EIGHT: &[&str] = &["0", "1", "2", "3", "4", "5", "6", "7", "8"];
const SAVER: &[&str] = &["Off", "1:1", "1:2", "1:4"];
const BEEP: &[&str] = &["Off", "Beep", "Voice", "Both"];
const SPOKEN: &[&str] = &["English", "Chinese"];
const SHOWN: &[&str] = &["Name", "Frequency", "Number"];
const VOX: &[&str] = &["Off", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
const VOX_LEVEL: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8", "9"];

const SAVES: Setting = setting("Battery saver", 0x9001, SWITCH);
const SAVES_MORE: Setting = setting("Battery saver", 0x9001, SAVER);
const VOX_ALONE: Setting = setting("Sends when you speak", 0x9002, VOX);
const VOX_LEVELS: Setting = setting("Voice level for sending", 0x9002, VOX_LEVEL);
const WATCH: Setting = setting("Dual watch", 0x9004, SWITCH);
const BEEPS: Setting = setting("Key beep", 0x9006, BEEP);
const BEEPS_OR_NOT: Setting = setting("Key beep", 0x9006, SWITCH);
const SPEAKS: Setting = setting("Voice of the radio", 0x9007, SWITCH);
const LANGUAGE: Setting = setting("Language of the voice", 0x9008, SPOKEN);
const UPPER: Setting = setting("Upper line shows", 0x900d, SHOWN);
const LOWER: Setting = setting("Lower line shows", 0x900e, SHOWN);
const LOCKS: Setting = setting("Keys lock by themselves", 0x9010, SWITCH);
const VOX_SWITCH: Setting = setting("Sends when you speak", 0x903a, SWITCH);

const fn squelch(values: &'static [&'static str]) -> Setting {
    setting("Radio squelch", 0x9000, values)
}

const AIR: (u32, u32) = (108_000_000, 174_000_000);
const MIDDLE: (u32, u32) = (200_000_000, 260_000_000);
const LOWER_UHF: (u32, u32) = (350_000_000, 390_000_000);
const UHF: (u32, u32) = (400_000_000, 520_000_000);

pub(crate) const UV17PRO: Facts = Facts {
    maker: "Baofeng",
    model: "UV-17 Pro",
    numbers: 1..1001,
    letters: LETTERS,
    bands: &[(136_000_000, 174_000_000), MIDDLE, UHF],
    is_coarse: true,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0xd040,
    read: PLACES,
    own: &[],
    settings: &[
        squelch(FEW),
        SAVES,
        VOX_ALONE,
        WATCH,
        BEEPS,
        SPEAKS,
        LANGUAGE,
        UPPER,
        LOWER,
        LOCKS,
    ],
    baud: 115_200,
    piece: BLOCK,
    block: BLOCK,
    layout: &Memory,
    speech: Speech::Uv17Pro(Start {
        hello: &[b"PROGRAMBFNORMALU"],
        mix: FIRST,
    }),
    has_middle: false,
    has_small_letters: true,
    also: &["UV-25"],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const UV5RM: Facts = Facts {
    model: "UV-5RM",
    has_middle: true,
    bands: &[AIR, MIDDLE, LOWER_UHF, UHF],
    settings: &[
        squelch(LEVELS),
        SAVES_MORE,
        VOX_ALONE,
        WATCH,
        BEEPS,
        SPEAKS,
        LANGUAGE,
        UPPER,
        LOWER,
        LOCKS,
    ],
    also: &["5RM", "P15", "MT-5RM", "K5-Plus", "UV-5RH"],
    ..UV17PRO
};

pub(crate) const UV5RM_PLUS: Facts = Facts {
    model: "UV-5RM Plus",
    speech: Speech::Uv17Pro(Start {
        hello: &[b"PROGRAMBFNORMALU"],
        mix: Some((
            b"C SL",
            *b"SEND\x13\x0f\x0d\x13\x0e\x0e\x0e\x0d\x0a\x0e\x0e\x02\x0f\x08\x04\x11\x0c\x00\x0d\x0e\x00",
        )),
    }),
    also: &[],
    ..UV5RM
};

pub(crate) const UV17PRO_GPS: Facts = Facts {
    model: "UV-17 Pro GPS",
    speech: Speech::Uv17Pro(Start {
        hello: &[b"PROGRAMCOLORPROU"],
        mix: FIRST,
    }),
    bands: &[AIR, MIDDLE, LOWER_UHF, UHF],
    settings: &[
        squelch(FEW),
        SAVES,
        VOX_SWITCH,
        VOX_LEVELS,
        WATCH,
        BEEPS,
        SPEAKS,
        LANGUAGE,
        UPPER,
        LOWER,
        LOCKS,
    ],
    also: &["UV-21ProGPS", "GM-21", "GM-30 Plus", "GM-30 Pro"],
    ..UV17PRO
};

pub(crate) const BFF8HP_PRO: Facts = Facts {
    model: "BF-F8HP Pro",
    speech: Speech::Uv17Pro(Start {
        hello: &[b"PROGRAMBF5RTECHU"],
        mix: Some((
            b" EIY",
            *b"SEND\x12\x0d\x0a\x0a\x10\x03\x0d\x02\x11\x0c\x12\x0a\x11\x06\x04\x0e\x02\x09\x0d\x00\x00",
        )),
    }),
    has_middle: true,
    bands: &[(108_000_000, 520_000_000)],
    size: 0xd0c0,
    read: &[0..0x8040, 0x9000..0x9080, 0xa000..0xa2c0, 0xd000..0xd0c0],
    settings: &[
        squelch(EIGHT),
        SAVES,
        VOX_SWITCH,
        VOX_LEVELS,
        WATCH,
        BEEPS_OR_NOT,
        SPEAKS,
        UPPER,
        LOWER,
        LOCKS,
    ],
    also: &[],
    ..UV17PRO
};

pub(crate) const BFK6: Facts = Facts {
    model: "BF-K6",
    speech: Speech::Uv17Pro(Start {
        hello: &[b"PROGRAMBF-K6PROU"],
        mix: None,
    }),
    numbers: 1..1000,
    bands: &[AIR, MIDDLE, LOWER_UHF, (400_000_000, 600_000_000)],
    read: &[
        0..0x8040,
        0x9000..0x9080,
        0xa000..0xa2c0,
        0xc000..0xc040,
        0xd000..0xd040,
    ],
    // Where it may send.
    own: &[0xd000..0xd040],
    settings: &[
        squelch(FEW),
        SAVES_MORE,
        VOX_SWITCH,
        VOX_LEVELS,
        BEEPS_OR_NOT,
        SPEAKS,
        LANGUAGE,
        UPPER,
        LOWER,
        LOCKS,
    ],
    also: &["K6"],
    ..UV17PRO
};

pub(crate) const UV5R_MINI: Facts = Facts {
    model: "UV-5R Mini",
    speech: Speech::Uv17Pro(Start {
        hello: &[b"PROGRAMCOLORPROU"],
        mix: FIRST,
    }),
    numbers: 1..1000,
    bands: &[AIR, LOWER_UHF, UHF],
    size: 0xa1c0,
    read: &[0..0x8040, 0x9000..0x9040, 0xa000..0xa1c0],
    // Which bands and kinds of sending it has.
    own: &[0xa180..0xa1c0],
    settings: &[
        squelch(FEW),
        SAVES,
        VOX_SWITCH,
        VOX_LEVELS,
        WATCH,
        BEEPS_OR_NOT,
        SPEAKS,
        LANGUAGE,
        UPPER,
        LOWER,
        LOCKS,
    ],
    also: &[],
    ..UV17PRO
};

/// Those that may send as the law of the USA has it for GMRS.
pub(crate) const GM5RH: Facts = Facts {
    model: "GM-5RH",
    speech: Speech::Uv17Pro(Start {
        hello: &[b"PROGRAMBFGMRS05U"],
        mix: FIRST,
    }),
    has_middle: true,
    also: &["UV-5G Plus"],
    ..UV17PRO
};

pub(crate) const UV5G_MINI: Facts = Facts {
    model: "UV-5G Mini",
    speech: Speech::Uv17Pro(Start {
        hello: &[b"PROGRAMGMRS5RMIU", b"PROGRAMCOLORPROU"],
        mix: FIRST,
    }),
    ..UV5R_MINI
};

pub(crate) const UV17R_PLUS: Facts = Facts {
    model: "UV-17R Plus",
    bands: &[AIR, MIDDLE, LOWER_UHF, UHF],
    also: &["UV-21ProV2"],
    ..UV17PRO
};

pub(crate) const UV32: Facts = Facts {
    model: "UV-32",
    has_middle: true,
    also: &["UV-28Plus"],
    ..UV17PRO_GPS
};

pub(crate) struct Memory;

impl Layout for Memory {
    fn places(&self, number: usize) -> Vec<Range<usize>> {
        vec![(number - 1) * SIZE..number * SIZE]
    }

    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel> {
        let channel = &memory[(number - 1) * SIZE..][..SIZE];
        let mut found = Channel::read(channel, &channel[NAME..])?;
        found.wide = channel[KIND] & NARROW == 0;
        Some(found)
    }

    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>) {
        let place = &mut memory[(number - 1) * SIZE..][..SIZE];
        let Some(channel) = channel else {
            place.fill(0xff);
            return;
        };
        let turned = Channel {
            wide: !channel.wide,
            ..channel.clone()
        };
        let (row, name) = place.split_at_mut(NAME);
        turned.write(&mut row[..16], name, Family::Uv17Pro);
    }

    fn is_free(&self, memory: &[u8], number: usize) -> bool {
        memory[(number - 1) * SIZE] == 0xff
    }
}

// The cable

const YES: u8 = 6;
/// How programs of the second kind answer the first word.
const NEWER: u8 = b'A';
const TRIES: usize = 5;
const PATIENCE: Duration = Duration::from_millis(1500);
/// After so long the radio has said everything.
const PAUSE: Duration = Duration::from_millis(100);
/// Bytes with which the radio tells what it is.
pub(crate) const IDENT: usize = 16;

/// How one of them begins.
pub(crate) struct Start {
    /// If there are more, they are tried in turns.
    pub hello: &'static [&'static [u8; 16]],
    /// The letters that everything is mixed with, and the message that chooses them.
    pub mix: Option<(&'static [u8; 4], [u8; 25])>,
}

/// The letters "CO 7".
const FIRST: Option<(&[u8; 4], [u8; 25])> = Some((
    b"CO 7",
    *b"SEND!\x05\x0d\x01\x01\x01\x04\x11\x08\x05\x0d\x0d\x01\x11\x0f\x09\x12\x09\x10\x04\x00",
));

/// Mixes the bytes of a piece, or makes them clear again. Some stay as they are, so that no byte becomes 0 or 255.
pub(crate) fn mix(bytes: &mut [u8], letters: &[u8; 4]) {
    for (byte, letter) in bytes.iter_mut().zip(letters.iter().cycle()) {
        let stays = [0, 0xff, *letter, !*letter].contains(byte);
        if *letter != b' ' && !stays {
            *byte ^= letter;
        }
    }
}

pub(crate) struct Talk {
    start: &'static Start,
    is_open: bool,
}

impl Talk {
    pub(crate) fn new(start: &'static Start) -> Self {
        Self {
            start,
            is_open: false,
        }
    }

    fn clear(&self, bytes: &mut [u8]) {
        if let Some((letters, _)) = &self.start.mix {
            mix(bytes, letters);
        }
    }

    /// Everything the radio says until it is quiet. How much that is depends on its program.
    fn told(port: &mut Port) -> Result<Vec<u8>, String> {
        let mut told = Vec::new();
        let mut patience = PATIENCE;
        while told.len() < 0x40 {
            let Some(byte) = port.byte(patience)? else {
                break;
            };
            told.push(byte);
            patience = PAUSE;
        }
        Ok(told)
    }

    /// `None` if it did not answer as it should, so that it is worth another try.
    fn begin(&self, port: &mut Port, hello: &[u8; 16]) -> Result<Option<Vec<u8>>, String> {
        port.clear()?;
        port.send(hello)?;
        let told = Self::told(port)?;
        if told.first() == Some(&NEWER) {
            return Err(
                "This radio has a newer program that talks in another way. Choose Baofeng BF-5RH Pro as its kind. Nothing was written"
                    .into(),
            );
        }
        // Some cables give back a part of what was sent before the radio answers.
        if told.last() != Some(&YES) {
            return Ok(None);
        }
        port.send(b"F")?;
        let mut ident = Self::told(port)?;
        if ident.len() < IDENT {
            return Ok(None);
        }
        ident.truncate(IDENT);
        if let Some((_, choice)) = &self.start.mix {
            port.send(b"M")?;
            if Self::told(port)?.is_empty() {
                return Ok(None);
            }
            port.send(choice)?;
            if port.byte(PATIENCE)? != Some(YES) {
                return Ok(None);
            }
        }
        Ok(Some(ident))
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        if std::mem::take(&mut self.is_open) {
            port.send(b"E")?;
        }
        for number in 0..TRIES {
            if number > 0 {
                // It takes the word for something else until the time before is over.
                port.rest(Duration::from_secs(1));
            }
            let hello = self.start.hello[number % self.start.hello.len()];
            if let Some(ident) = self.begin(port, hello)? {
                self.is_open = true;
                return Ok(ident);
            }
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let [high, low] = (address as u16).to_be_bytes();
        let ask = [b'R', high, low, count as u8];
        for _ in 0..TRIES {
            port.send(&ask)?;
            // A piece that is not answered may be asked for again.
            let Some(answer) = port.bytes(4 + count, PATIENCE)? else {
                port.clear()?;
                continue;
            };
            if answer[..4] != ask {
                return Err(format!(
                    "The radio answered something else at {address:04X}"
                ));
            }
            let mut piece = answer[4..].to_vec();
            self.clear(&mut piece);
            return Ok(piece);
        }
        Err(format!("The radio went silent at {address:04X}"))
    }

    fn write(&mut self, port: &mut Port, address: usize, block: &[u8]) -> Result<(), String> {
        let [high, low] = (address as u16).to_be_bytes();
        let mut mixed = block.to_vec();
        self.clear(&mut mixed);
        port.send(&[&[b'W', high, low, block.len() as u8], &mixed[..]].concat())?;
        match port.byte(PATIENCE)? {
            Some(YES) => Ok(()),
            Some(_) => Err(format!(
                "The radio refused what was written at {address:04X}"
            )),
            None => Err(format!("The radio went silent at {address:04X}")),
        }
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        self.is_open = false;
        port.send(b"E")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::{Power, Tone};

    #[test]
    fn mixing() {
        let clear = [0x50, 0x12, 0x34, 0x56, 0, 0xff, b'C', !b'7', b'C', 1];
        let mut mixed = clear;
        mix(&mut mixed, b"CO 7");
        assert_eq!(
            mixed,
            [0x13, 0x5d, 0x34, 0x61, 0, 0xff, b'C', !b'7', b'C', 0x4e]
        );
        mix(&mut mixed, b"CO 7");
        assert_eq!(mixed, clear);
        for family in Family::ALL {
            if let Speech::Uv17Pro(start) = &family.facts().speech {
                let mix = start.mix.as_ref();
                assert!(mix.is_none_or(|(_, choice)| choice.starts_with(b"SEND")));
            }
        }
    }

    #[test]
    fn a_channel_as_the_radio_has_it() {
        let mut memory = vec![0xff; UV17PRO.size];
        let mut channel = Channel {
            name: "Berg 2 m".into(),
            receive: 145_737_500,
            send: Some(145_137_500),
            send_tone: Tone::Ctcss(885),
            power: Power::Low,
            wide: false,
            scan: true,
            ..Default::default()
        };
        Memory.write(&mut memory, 2, Some(&channel));
        let expected = [
            0x50, 0x37, 0x57, 0x14, 0x50, 0x37, 0x51, 0x14, 0, 0, 0x75, 0x03, 0, 0, 1, 0x44, 0xff,
            0xff, 0xff, 0xff,
        ];
        assert_eq!(memory[0x20..0x34], expected);
        assert_eq!(&memory[0x34..0x40], b"Berg 2 m\xff\xff\xff\xff");
        assert_eq!(Memory.channel(&memory, 2), Some(channel.clone()));
        assert!(
            memory[..0x20]
                .iter()
                .chain(&memory[0x40..])
                .all(|b| *b == 0xff)
        );

        // What other programs keep between them stays.
        memory[0x30..0x34].copy_from_slice(&[1, 2, 3, 4]);
        memory[0x2f] |= 0x20;
        channel.wide = true;
        channel.send = None;
        Memory.write(&mut memory, 2, Some(&channel));
        assert_eq!(memory[0x2f..0x34], [0x24, 1, 2, 3, 4]);
        assert_eq!(memory[0x24..0x28], [0xff; 4]);
        assert_eq!(Memory.channel(&memory, 2), Some(channel));
    }
}
