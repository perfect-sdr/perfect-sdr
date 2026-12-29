// SPDX-License-Identifier: MPL-2.0

//! Radios for the car of BTECH, QYT and others that are built alike, and the handheld QYT KT-8R.
//!
//! They answer a word of eight bytes with what they are, give their memory in pieces and take it in rows of sixteen
//! bytes. What lies behind the channels and settings is theirs alone and is never written.

use std::time::Duration;

use crate::channel::Power;
use crate::family::{Facts, Family, Named, Speech};
use crate::job::{Radio, SILENT};
use crate::port::Port;
use crate::table::{self, Flag, Names, Table, Tones};

const SIX: Table = Table {
    first: 0,
    start: 0,
    step: 16,
    tones: Tones::Counted,
    power: (14, 0, &[Power::High, Power::Low]),
    narrow: Flag::Bit(15, 6, true),
    scan: Flag::Bit(15, 2, true),
    names: Names::Apart(0x1000, 16),
    letters: 6,
    fresh: &[0],
    no_tone: [0; 2],
    ..table::USUAL
};
const SEVEN: Table = Table { letters: 7, ..SIX };
const EIGHT: Table = Table { letters: 8, ..SIX };

/// How one of them begins, and what it may say that it is.
pub(crate) struct Mobile {
    pub hello: [u8; 8],
    pub names: &'static [&'static [u8]],
}

const VHF: (u32, u32) = (130_000_000, 180_000_000);
const UHF: (u32, u32) = (400_000_000, 521_000_000);
const VHF_SHORT: (u32, u32) = (136_000_000, 175_000_000);
const UHF_SHORT: (u32, u32) = (400_000_000, 481_000_000);
const MIDDLE: (u32, u32) = (200_000_000, 271_000_000);
const BELOW_UHF: (u32, u32) = (350_000_000, 391_000_000);

pub(crate) const UV2501: Facts = Facts {
    maker: "BTECH",
    model: "UV-2501",
    numbers: 0..200,
    letters: 6,
    bands: &[VHF, UHF],
    is_coarse: false,
    has_power: true,
    can_only_listen: true,
    counts_tones: false,
    size: 0x4000,
    read: &[0x0000..0x4000],
    own: &[0x3100..0x4000],
    settings: &[],
    baud: 9600,
    piece: 0x40,
    block: 0x10,
    layout: &SIX,
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0x20, 0x15, 0x09, 0x20, 0x45, 0x4d, 0x02],
        names: &[
            b"BTG324", b"BTG214", b"M29204", b"M2C294", b"BTG304", b"V2G204", b"V28204", b"V19204",
        ],
    }),
    has_middle: false,
    has_small_letters: true,
    also: &["UV-5001"],
    name: Named::Nowhere,
    is_fixed: false,
};

pub(crate) const UV2501_220: Facts = Facts {
    model: "UV-2501+220",
    bands: &[VHF, MIDDLE, UHF],
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0x20, 0x15, 0x12, 0x12, 0x01, 0x4d, 0x02],
        names: &[b"BTG311", b"BTG211", b"M3G201", b"M3C281"],
    }),
    also: &[],
    ..UV2501
};

pub(crate) const MINI8900: Facts = Facts {
    maker: "WACCOM",
    model: "MINI-8900",
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0xa5, 0xb5, 0x45, 0x55, 0x45, 0x4d, 0x02],
        names: &[b"M28854"],
    }),
    also: &["JT-6188 Plus"],
    ..UV2501
};

pub(crate) const KTUV980: Facts = Facts {
    maker: "QYT",
    model: "KT-UV980",
    bands: &[VHF_SHORT, UHF_SHORT],
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0xa5, 0xb5, 0x45, 0x55, 0x45, 0x4d, 0x02],
        names: &[b"H28854"],
    }),
    also: &["JT2705M"],
    ..UV2501
};

pub(crate) const KT8900: Facts = Facts {
    maker: "QYT",
    model: "KT8900",
    bands: &[VHF_SHORT, UHF_SHORT],
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0x20, 0x15, 0x09, 0x16, 0x45, 0x4d, 0x02],
        names: &[
            b"M29154", b"M2C234", b"M2G1F4", b"M2G2F4", b"M2G304", b"M2G314", b"M2G424", b"M27184",
            b"M2C194", b"V2G1F4", b"V2G214",
        ],
    }),
    also: &["JT-6188 Mini", "GT-890", "MP-300", "LT-588UV"],
    ..UV2501
};

pub(crate) const KT8900R: Facts = Facts {
    maker: "QYT",
    model: "KT8900R",
    bands: &[VHF_SHORT, (240_000_000, 271_000_000), UHF_SHORT],
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0x20, 0x15, 0x09, 0x25, 0x01, 0x4d, 0x02],
        names: &[
            b"M3G1F4", b"M3G214", b"M3C234", b"M39164", b"M3G314", b"M3B064",
        ],
    }),
    also: &[],
    ..UV2501
};

pub(crate) const UV25X2: Facts = Facts {
    model: "UV-25X2",
    letters: 8,
    layout: &EIGHT,
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0x20, 0x16, 0x12, 0x28, 0xff, 0xdc, 0x02],
        names: &[b"UC2012", b"UCB282", b"UC2M12"],
    }),
    also: &["UV-25X2_G2", "UV-50X2", "UV-50X2_G2"],
    ..UV2501
};

pub(crate) const UV25X4: Facts = Facts {
    model: "UV-25X4",
    bands: &[VHF, MIDDLE, BELOW_UHF, UHF],
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0x20, 0x16, 0x11, 0x18, 0xff, 0xdc, 0x02],
        names: &[b"UC4014", b"UCB284"],
    }),
    also: &["UV-25X4_G2"],
    ..UV25X2
};

const HELLO_KT8900D: [u8; 8] = [0x55, 0x20, 0x16, 0x08, 0x01, 0xff, 0xdc, 0x02];

pub(crate) const KT7900D: Facts = Facts {
    maker: "QYT",
    model: "KT7900D",
    bands: &[VHF_SHORT, MIDDLE, (350_000_000, 371_000_000), UHF_SHORT],
    speech: Speech::Mobile(&Mobile {
        hello: HELLO_KT8900D,
        names: &[
            b"VC4004", b"VC4284", b"VC4264", b"VC4114", b"VC4104", b"VC4254", b"VC5264", b"VC9204",
            b"VC9214", b"VC5302", b"QB-25", b"VC5254",
        ],
    }),
    also: &["S-KT8900D", "QB25"],
    ..UV25X2
};

/// It only gives small pieces.
pub(crate) const KT8900D: Facts = Facts {
    maker: "QYT",
    model: "KT8900D",
    bands: &[VHF_SHORT, UHF_SHORT],
    piece: 0x10,
    speech: Speech::Mobile(&Mobile {
        hello: HELLO_KT8900D,
        names: &[
            b"VC8192", b"VC3062", b"VC7062", b"VC3402", b"VC8632", b"VC2002",
        ],
    }),
    also: &["OTG Radio v1"],
    ..UV25X2
};

pub(crate) const KT5800: Facts = Facts {
    maker: "QYT",
    model: "KT5800",
    bands: &[VHF_SHORT, UHF_SHORT],
    speech: Speech::Mobile(&Mobile {
        hello: HELLO_KT8900D,
        names: &[b"VCB222", b"VC6042"],
    }),
    also: &["KT980PLUS"],
    ..UV25X2
};

pub(crate) const KT8R: Facts = Facts {
    maker: "QYT",
    model: "KT-8R",
    bands: &[VHF_SHORT, (200_000_000, 261_000_000), BELOW_UHF, UHF_SHORT],
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0x20, 0x17, 0x07, 0x03, 0xff, 0xdc, 0x02],
        names: &[b"MC5264", b"MCB284", b"MCB264", b"MCB254"],
    }),
    also: &[],
    ..UV25X2
};

pub(crate) const KTWP12: Facts = Facts {
    maker: "QYT",
    model: "KT-WP12",
    letters: 7,
    layout: &SEVEN,
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0x20, 0x18, 0x11, 0x02, 0xff, 0xdc, 0x02],
        names: &[b"WP3094"],
    }),
    also: &["WP-9900"],
    ..UV2501
};

pub(crate) const KT5000: Facts = Facts {
    model: "KT-5000",
    speech: Speech::Mobile(&Mobile {
        hello: [0x55, 0x20, 0x21, 0x01, 0x23, 0xff, 0xdc, 0x02],
        names: &[b"WP9114"],
    }),
    also: &[],
    ..KTWP12
};

pub(crate) const YES: u8 = 6;
pub(crate) const GIVE: u8 = b'S';
pub(crate) const TAKE: u8 = b'X';
/// It says at most so much about itself.
pub(crate) const IDENT: usize = 50;

const TRIES: usize = 3;
const PATIENCE: Duration = Duration::from_millis(1500);
const SHORT: Duration = Duration::from_millis(300);

pub(crate) struct Talk {
    family: Family,
    how: &'static Mobile,
}

impl Talk {
    pub(crate) fn new(family: Family, how: &'static Mobile) -> Self {
        Self { family, how }
    }

    /// What it says about itself. `None` if nothing comes.
    fn begin(&self, port: &mut Port) -> Result<Option<Vec<u8>>, String> {
        port.clear()?;
        port.send(&self.how.hello)?;
        let Some(first) = port.byte(PATIENCE)? else {
            return Ok(None);
        };
        let mut name = vec![first];
        while name.len() < IDENT {
            match port.byte(SHORT)? {
                Some(byte) => name.push(byte),
                None => break,
            }
        }
        Ok(Some(name))
    }

    fn check(&self, name: &[u8]) -> Result<(), String> {
        let is_in = |names: &[&[u8]]| names.iter().any(|n| name.windows(n.len()).any(|w| w == *n));
        if is_in(self.how.names) {
            return Ok(());
        }
        let other = Family::ALL.iter().find(|f| match &f.facts().speech {
            Speech::Mobile(how) => is_in(how.names),
            _ => false,
        });
        Err(match other {
            Some(other) => format!(
                "The radio on the cable is a {}, not a {}. Choose what it is in its details",
                other.model(),
                self.family.model()
            ),
            None => "This radio is of a kind that is not known here. Nothing was written".into(),
        })
    }
}

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        for attempt in 0..TRIES {
            if attempt > 0 {
                port.rest(SHORT);
            }
            let Some(name) = self.begin(port)? else {
                continue;
            };
            if name[0] != YES {
                continue;
            }
            self.check(&name)?;
            port.rest(Duration::from_millis(100));
            return Ok(name);
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let [high, low] = (address as u16).to_be_bytes();
        port.send(&[YES, GIVE, high, low, count as u8])?;
        let silent = || format!("The radio went silent at {address:04X}");
        let head = port.bytes(5, PATIENCE)?.ok_or_else(silent)?;
        if !matches!(head[0], 5 | YES) || head[1..] != [TAKE, high, low, count as u8] {
            return Err(format!(
                "The radio answered something else at {address:04X}"
            ));
        }
        port.bytes(count, PATIENCE)?.ok_or_else(silent)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let [high, low] = (address as u16).to_be_bytes();
        port.send(&[&[YES, TAKE, high, low, row.len() as u8], row].concat())?;
        let silent = || format!("The radio went silent at {address:04X}");
        // Some say something else first.
        let first = port.byte(PATIENCE)?.ok_or_else(silent)?;
        if first == YES || port.byte(SHORT)? == Some(YES) {
            return Ok(());
        }
        Err(format!(
            "The radio refused what was written at {address:04X}"
        ))
    }

    fn end(&mut self, port: &mut Port, _: bool) -> Result<(), String> {
        port.send(&[YES])
    }
}
