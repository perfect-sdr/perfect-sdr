// SPDX-License-Identifier: MPL-2.0

//! What the app and the station say to each other.
//!
//! What comes often, sound and pictures of the band, is packed tightly. Everything else is JSON, where a newer version can
//! add something without an older one stumbling over it. Whoever is at the other end knows the password, but what they
//! say is checked all the same.

use std::io;

use perfect_sdr_dsp::{Agc, Mode, Notch, Processing, Window};
use perfect_sdr_source::{Gain, Rate, ReceiverInfo};
use serde_json::{Value, json};

use crate::Quality;
use crate::sound::Wave;

/// No message is longer.
pub const LONGEST: usize = 1 << 17;
/// Most levels of a picture of the band.
const MOST_LEVELS: usize = 65_536;

const PING: u8 = 0;
const ABOUT: u8 = 1;
const WANTED: u8 = 2;
const STATE: u8 = 3;
const SOUND: u8 = 4;
const VIEW: u8 = 5;
const GOODBYE: u8 = 6;

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// Only says that the line is alive.
    Ping,
    /// The first message of both sides.
    About(About),
    /// The app wants the radio like this.
    Wanted(Wanted),
    /// The radio is like this.
    State(State),
    Sound(Report),
    View(View),
    /// Why the station ends it. There is no point in coming again by itself.
    Goodbye(String),
    /// From a newer version.
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    /// Name of the station or of the device.
    pub name: String,
    pub version: String,
}

/// How the radio is to be. The app always sends all of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    /// Counts up. The station says which one it has done.
    pub number: u64,
    pub frequency: f64,
    pub center: f64,
    pub mode: Mode,
    pub gain: Gain,
    pub squelch_db: Option<f32>,
    pub processing: Processing,
    pub correction_ppm: f64,
    pub sample_rate: u32,
    /// Whether the station may take a lower sample rate if its own network does not carry it.
    pub adapt: bool,
    pub bins: usize,
    pub window: Window,
    pub quality: Quality,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// Of the last [`Wanted`] that is done.
    pub number: u64,
    /// Once the station has its radio.
    pub receiver: Option<ReceiverInfo>,
    /// Why it does not.
    pub problem: Option<String>,
    pub frequency: f64,
    pub center: f64,
    pub mode: Mode,
    pub sample_rate: u32,
    pub width: Option<u32>,
    /// What the radio delivers to the station, 1 is all.
    pub delivery: f32,
}

/// Sound, and how strong the signal is.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub level_db: f32,
    pub open: bool,
    pub wave: Wave,
}

/// A line of the waterfall.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub center: f64,
    pub sample_rate: u32,
    /// In dB. They arrive in steps of half a dB.
    pub levels: Vec<f32>,
}

const AGCS: [(&str, Agc); 4] = [
    ("off", Agc::Off),
    ("fast", Agc::Fast),
    ("medium", Agc::Medium),
    ("slow", Agc::Slow),
];
const WINDOWS: [(&str, Window); 3] = [
    ("hann", Window::Hann),
    ("blackman-harris", Window::BlackmanHarris),
    ("flat top", Window::FlatTop),
];

fn name_of<T: PartialEq + Copy>(all: &[(&'static str, T)], one: T) -> &'static str {
    all.iter().find(|a| a.1 == one).map_or("", |a| a.0)
}

fn named<T: Copy>(all: &[(&str, T)], name: &str) -> Option<T> {
    all.iter().find(|a| a.0 == name).map(|a| a.1)
}

fn mode_named(name: &str) -> Option<Mode> {
    Mode::ALL.into_iter().find(|m| m.label() == name)
}

impl Wanted {
    fn json(&self) -> Value {
        let p = &self.processing;
        json!({
            "number": self.number,
            "frequency": self.frequency,
            "center": self.center,
            "mode": self.mode.label(),
            "gain": match self.gain { Gain::Auto => None, Gain::Step(step) => Some(step) },
            "squelch": self.squelch_db,
            "width": p.width,
            "agc": name_of(&AGCS, p.agc),
            "reduction": p.reduction_db,
            "blanker": p.blanker,
            "notch": match p.notch {
                None => Value::Null,
                Some(Notch::Auto) => "auto".into(),
                Some(Notch::At(hz)) => hz.into(),
            },
            "correction": self.correction_ppm,
            "rate": self.sample_rate,
            "adapt": self.adapt,
            "bins": self.bins,
            "window": name_of(&WINDOWS, self.window),
            "quality": self.quality.name(),
        })
    }

    fn read(v: &Value) -> Option<Self> {
        let number = |name: &str| v[name].as_f64();
        let small = |name: &str| v[name].as_f64().map(|n| n as f32);
        Some(Self {
            number: v["number"].as_u64()?,
            frequency: number("frequency")?,
            center: number("center")?,
            mode: mode_named(v["mode"].as_str()?)?,
            gain: match v["gain"].as_u64() {
                Some(step) => Gain::Step(step as usize),
                None => Gain::Auto,
            },
            squelch_db: small("squelch"),
            processing: Processing {
                width: number("width").filter(|w| *w > 0.0),
                agc: named(&AGCS, v["agc"].as_str().unwrap_or_default()).unwrap_or_default(),
                reduction_db: small("reduction"),
                blanker: small("blanker"),
                notch: match &v["notch"] {
                    Value::String(_) => Some(Notch::Auto),
                    other => other.as_f64().map(|hz| Notch::At(hz as f32)),
                },
            },
            correction_ppm: number("correction").unwrap_or_default(),
            sample_rate: v["rate"].as_u64()?.try_into().ok()?,
            adapt: v["adapt"].as_bool().unwrap_or(true),
            bins: v["bins"].as_u64()? as usize,
            window: named(&WINDOWS, v["window"].as_str().unwrap_or_default()).unwrap_or_default(),
            quality: Quality::named(v["quality"].as_str().unwrap_or_default()).unwrap_or_default(),
        })
    }
}

fn receiver_json(r: &ReceiverInfo) -> Value {
    let rates: Vec<Value> = r.rates.iter().map(|r| json!([r.rate, r.width])).collect();
    json!({
        "name": r.name,
        "gains": r.gains,
        "gain_count": r.gain_count,
        "range": [r.range.0, r.range.1],
        "bypass": r.bypass,
        "gain_is_fixed": r.gain_is_fixed,
        "rates": rates,
        "is_shared": r.is_shared,
    })
}

fn read_receiver(v: &Value) -> Option<ReceiverInfo> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let whole = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    Some(ReceiverInfo {
        name: clean(v["name"].as_str()?),
        gains: list(&v["gains"])
            .iter()
            .filter_map(|g| i32::try_from(g.as_i64()?).ok())
            .collect(),
        gain_count: whole(&v["gain_count"])? as usize,
        range: (v["range"][0].as_f64()?, v["range"][1].as_f64()?),
        // The station would have to send the recording too.
        fixed: None,
        bypass: v["bypass"].as_bool().unwrap_or_default(),
        gain_is_fixed: v["gain_is_fixed"].as_bool().unwrap_or_default(),
        rates: list(&v["rates"])
            .iter()
            .filter_map(|r| {
                Some(Rate {
                    rate: whole(&r[0])?,
                    width: whole(&r[1])?,
                })
            })
            .collect(),
        is_shared: v["is_shared"].as_bool().unwrap_or_default(),
    })
}

impl State {
    fn json(&self) -> Value {
        json!({
            "number": self.number,
            "receiver": self.receiver.as_ref().map(receiver_json),
            "problem": self.problem,
            "frequency": self.frequency,
            "center": self.center,
            "mode": self.mode.label(),
            "rate": self.sample_rate,
            "width": self.width,
            "delivery": self.delivery,
        })
    }

    fn read(v: &Value) -> Option<Self> {
        let whole = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
        Some(Self {
            number: v["number"].as_u64()?,
            receiver: read_receiver(&v["receiver"]),
            problem: v["problem"].as_str().map(clean),
            frequency: v["frequency"].as_f64()?,
            center: v["center"].as_f64()?,
            mode: mode_named(v["mode"].as_str()?)?,
            sample_rate: whole(&v["rate"]).filter(|r| *r > 0)?,
            width: whole(&v["width"]),
            delivery: v["delivery"].as_f64().unwrap_or(1.0) as f32,
        })
    }
}

/// Text from outside, for one line.
fn clean(text: &str) -> String {
    let allowed = text.chars().filter(|c| !c.is_control());
    allowed.take(200).collect()
}

fn with_json(kind: u8, value: &Value) -> Vec<u8> {
    let mut bytes = vec![kind];
    bytes.extend(value.to_string().into_bytes());
    bytes
}

/// Reads one number after the other.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*first)
    }

    fn number(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take()?)).filter(|n| n.is_finite())
    }
}

impl Report {
    fn bytes(&self) -> Vec<u8> {
        let mut bytes = vec![SOUND];
        bytes.extend(self.level_db.to_le_bytes());
        bytes.push(self.open.into());
        match &self.wave {
            Wave::Silence(count) => {
                bytes.push(0);
                bytes.extend(count.to_le_bytes());
            }
            Wave::Plain(samples) => {
                bytes.push(16);
                bytes.extend(samples.iter().flat_map(|x| x.to_le_bytes()));
            }
            Wave::Small {
                every,
                start,
                step,
                codes,
            } => {
                bytes.push(*every);
                bytes.extend(start.to_le_bytes());
                bytes.push(*step);
                bytes.extend(codes);
            }
        }
        bytes
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let mut reader = Reader(bytes);
        let level_db = reader.number()?;
        let [open, kind] = reader.take()?;
        let wave = match kind {
            0 => Wave::Silence(u16::from_le_bytes(reader.take()?)),
            16 => {
                let samples = reader.0.chunks_exact(2);
                Wave::Plain(samples.map(|x| i16::from_le_bytes([x[0], x[1]])).collect())
            }
            every => Wave::Small {
                every,
                start: i16::from_le_bytes(reader.take()?),
                step: reader.take::<1>()?[0],
                codes: reader.0.to_vec(),
            },
        };
        Some(Self {
            level_db,
            open: open != 0,
            wave,
        })
    }
}

impl View {
    fn bytes(&self) -> Vec<u8> {
        let lowest = self.levels.iter().copied().fold(f32::INFINITY, f32::min);
        let lowest = if lowest.is_finite() { lowest } else { -150.0 };
        let mut bytes = vec![VIEW];
        bytes.extend(self.center.to_le_bytes());
        bytes.extend(self.sample_rate.to_le_bytes());
        bytes.extend(lowest.to_le_bytes());
        let steps = |level: &f32| ((level - lowest) * 2.0).round().clamp(0.0, 255.0) as u8;
        bytes.extend(self.levels.iter().map(steps));
        bytes
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let mut reader = Reader(bytes);
        let center = Some(f64::from_le_bytes(reader.take()?)).filter(|c| c.is_finite())?;
        let sample_rate = Some(u32::from_le_bytes(reader.take()?)).filter(|r| *r > 0)?;
        let lowest = reader.number()?;
        if !(16..=MOST_LEVELS).contains(&reader.0.len()) {
            return None;
        }
        let levels = reader.0.iter().map(|b| lowest + f32::from(*b) / 2.0);
        Some(Self {
            center,
            sample_rate,
            levels: levels.collect(),
        })
    }
}

impl Message {
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            Self::Ping | Self::Unknown => vec![PING],
            Self::About(about) => with_json(
                ABOUT,
                &json!({"name": about.name, "version": about.version}),
            ),
            Self::Wanted(wanted) => with_json(WANTED, &wanted.json()),
            Self::State(state) => with_json(STATE, &state.json()),
            Self::Sound(report) => report.bytes(),
            Self::View(view) => view.bytes(),
            Self::Goodbye(why) => with_json(GOODBYE, &json!({"why": why})),
        }
    }

    pub fn read(bytes: &[u8]) -> io::Result<Self> {
        let damaged = || {
            let why = "the other side sends something that makes no sense";
            io::Error::new(io::ErrorKind::InvalidData, why)
        };
        let (kind, rest) = bytes.split_first().ok_or_else(damaged)?;
        let value = || serde_json::from_slice::<Value>(rest).ok();
        let text = |v: &Value, name: &str| clean(v[name].as_str().unwrap_or_default());
        match *kind {
            PING => Some(Self::Ping),
            ABOUT => value().map(|v| {
                Self::About(About {
                    name: text(&v, "name"),
                    version: text(&v, "version"),
                })
            }),
            WANTED => value().and_then(|v| Wanted::read(&v)).map(Self::Wanted),
            STATE => value().and_then(|v| State::read(&v)).map(Self::State),
            SOUND => Report::read(rest).map(Self::Sound),
            VIEW => View::read(rest).map(Self::View),
            GOODBYE => value().map(|v| Self::Goodbye(text(&v, "why"))),
            _ => Some(Self::Unknown),
        }
        .ok_or_else(damaged)
    }

    /// Whether it is worthless when it comes late.
    pub fn is_fleeting(&self) -> bool {
        matches!(self, Self::Sound(_) | Self::View(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there_and_back(message: &Message) {
        assert_eq!(&Message::read(&message.bytes()).unwrap(), message);
    }

    fn wanted() -> Wanted {
        Wanted {
            number: 7,
            frequency: 14_074_000.0,
            center: 14_100_000.5,
            mode: Mode::Usb,
            gain: Gain::Step(12),
            squelch_db: Some(-60.5),
            processing: Processing {
                width: Some(2_400.0),
                agc: Agc::Slow,
                reduction_db: Some(12.0),
                blanker: Some(4.0),
                notch: Some(Notch::At(1000.5)),
            },
            correction_ppm: -1.5,
            sample_rate: 2_400_000,
            adapt: false,
            bins: 8192,
            window: Window::FlatTop,
            quality: Quality::Low,
        }
    }

    #[test]
    fn everything_arrives_as_it_was() {
        there_and_back(&Message::Ping);
        there_and_back(&Message::About(About {
            name: "Shack \"1\"".into(),
            version: "0.30.0".into(),
        }));
        there_and_back(&Message::Goodbye("Because".into()));
        there_and_back(&Message::Wanted(wanted()));
        there_and_back(&Message::Wanted(Wanted {
            gain: Gain::Auto,
            squelch_db: None,
            processing: Processing::default(),
            ..wanted()
        }));
        for notch in [None, Some(Notch::Auto)] {
            let mut wanted = wanted();
            wanted.processing.notch = notch;
            there_and_back(&Message::Wanted(wanted));
        }
        let state = State {
            number: 7,
            receiver: Some(ReceiverInfo {
                name: "RTL-SDR (R820T)".into(),
                gains: vec![0, 9, 14],
                gain_count: 3,
                range: (0.5e6, 1766e6),
                fixed: None,
                bypass: true,
                gain_is_fixed: false,
                rates: vec![Rate {
                    rate: 960_000,
                    width: 768_000,
                }],
                is_shared: false,
            }),
            problem: None,
            frequency: 14_074_000.0,
            center: 14_100_000.0,
            mode: Mode::Cw,
            sample_rate: 960_000,
            width: Some(768_000),
            delivery: 0.5,
        };
        there_and_back(&Message::State(state.clone()));
        there_and_back(&Message::State(State {
            receiver: None,
            problem: Some("no stick".into()),
            width: None,
            ..state
        }));
        for wave in [
            Wave::Silence(960),
            Wave::Plain(vec![1, -2, i16::MAX]),
            Wave::Small {
                every: 2,
                start: -300,
                step: 40,
                codes: vec![1, 2, 255],
            },
        ] {
            there_and_back(&Message::Sound(Report {
                level_db: -55.25,
                open: true,
                wave,
            }));
        }
    }

    #[test]
    fn a_picture_is_half_a_db_exact() {
        let levels: Vec<f32> = (0..64).map(|i| -121.3 + i as f32 * 1.37).collect();
        let view = View {
            center: 145e6,
            sample_rate: 960_000,
            levels: levels.clone(),
        };
        let bytes = Message::View(view).bytes();
        assert_eq!(bytes.len(), 1 + 16 + 64);
        let Message::View(back) = Message::read(&bytes).unwrap() else {
            panic!()
        };
        assert_eq!((back.center, back.sample_rate), (145e6, 960_000));
        for (a, b) in levels.iter().zip(back.levels) {
            assert!((a - b).abs() <= 0.26, "{a} {b}");
        }
    }

    #[test]
    fn nonsense_is_refused_and_news_are_ignored() {
        assert_eq!(Message::read(&[200, 1, 2]).unwrap(), Message::Unknown);
        for bytes in [
            &[][..],
            &[WANTED],
            b"\x02{}",
            b"\x02[1]",
            b"\x03{\"number\":1}",
            &[SOUND, 0, 0],
            &[SOUND, 0, 0, 192, 127, 1, 0, 1, 0],
            &[VIEW; 12],
            &[VIEW; 20],
        ] {
            assert!(Message::read(bytes).is_err(), "{bytes:?}");
        }
        let long = json!({"why": "a\n".repeat(500)});
        let Message::Goodbye(why) = Message::read(&with_json(GOODBYE, &long)).unwrap() else {
            panic!()
        };
        assert_eq!(why, "a".repeat(200));
    }
}
