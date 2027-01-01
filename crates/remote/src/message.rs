// SPDX-License-Identifier: MPL-2.0

//! What the app and the station say to each other.
//!
//! What comes often, sound and pictures of the band, is packed tightly. Everything else is JSON, where a newer version can
//! add something without an older one stumbling over it. Whoever is at the other end knows the password, but what they
//! say is checked all the same.

use std::io;

use perfect_sdr_dsp::morse::Style;
use perfect_sdr_dsp::{Agc, Complex32, Mode, Notch, Processing, Window};
use perfect_sdr_rotor::{Aim, Connection, Limits, Status};
use perfect_sdr_source::send::SendInfo;
use perfect_sdr_source::station::radio_name;
use perfect_sdr_source::{Gain, Rate, ReceiverInfo};
use serde_json::{Value, json};

use crate::Quality;
use crate::knock::Knock;
use crate::sound::Wave;
use crate::user::Rights;

/// No message is longer.
pub const LONGEST: usize = 1 << 17;
/// Most bytes of a file in one message.
pub const PIECE: usize = 1 << 16;
/// Most levels of a picture of the band.
const MOST_LEVELS: usize = 65_536;
/// Most samples of the band in one message.
pub const MOST_SAMPLES: usize = 1 << 14;

const PING: u8 = 0;
const ABOUT: u8 = 1;
const WANTED: u8 = 2;
const STATE: u8 = 3;
const SOUND: u8 = 4;
const VIEW: u8 = 5;
const GOODBYE: u8 = 6;
const SEND: u8 = 7;
const SPEAK: u8 = 8;
const STEER: u8 = 9;
const END: u8 = 10;
const TAKE: u8 = 11;
const ASK: u8 = 12;
const ANSWER: u8 = 13;
const A_PIECE: u8 = 14;
const BAND: u8 = 15;
const ROTATOR: u8 = 16;
const MOVE: u8 = 17;
const ECHO: u8 = 20;
const BACK: u8 = 21;
const RIG: u8 = 22;
const HANDLE: u8 = 23;
const ADMIT: u8 = 24;

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// Only says that the line is alive.
    Ping,
    /// The first message of both sides.
    About(About),
    /// The app wants the radio like this.
    Wanted(Wanted),
    /// The radio is like this.
    State(Box<State>),
    Sound(Report),
    View(View),
    /// The raw signal, for an app on the same computer, see [`Wanted::band`].
    Band(Band),
    /// The app wants to transmit.
    Send(Order),
    /// Sound for that.
    Speak(Wave),
    /// Comes all the time while something is sent. Without it the station takes the power off.
    Steer(Steer),
    /// Nothing more is to be sent. With `true` the power goes off at once.
    End(bool),
    /// The app wants to be the one who moves the band.
    Take,
    /// The app asks for something that has nothing to do with listening, see `office.rs`.
    Ask(Ask),
    Answer(Answer),
    /// A part of a file.
    Piece(Piece),
    /// The antenna at the station, or that it has no rotator. A station from before that says nothing.
    Rotator(Option<Rotator>),
    /// The app wants to move the antenna. Counts up, so that the station can say which one it means.
    Move(u64, Move),
    /// Why the station ends it. There is no point in coming again by itself.
    Goodbye(String),
    /// Comes back at once as [`Message::Back`] with the same number, which shows how long the way is.
    Echo(u64),
    Back(u64),
    /// From the station: what the transceiver there is like, as `Teller` of `crates/rig` says it.
    Rig(String),
    /// From the app: what is wanted of it.
    Handle(String),
    /// From a device of the owner: the device that waits with this number gets in, or does not, see `knock.rs`.
    Admit(u64, bool),
    /// From a newer version.
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    /// Name of the station or of the device.
    pub name: String,
    pub version: String,
    /// The radio that the app wants, or the one it got. Empty is the first one of the station.
    pub radio: String,
    /// From the station: all its radios.
    pub radios: Vec<RadioName>,
    /// From the app: tells the devices apart. One that comes again takes its own place.
    pub device: u64,
    /// From the app: whether it can share the radio with others. Older ones expect to have it alone.
    pub shares: bool,
    /// From the app: it wants to ask for recordings and files, not to listen. From the station: it can answer that.
    pub office: bool,
    /// From the station: whom the password belongs to, empty for the owner, and what they may do.
    pub user: String,
    pub rights: Rights,
    /// From the station: what the owner wants to say to everybody.
    pub welcome: String,
}

/// A question about recordings, files or the station itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub number: u64,
    pub what: String,
    pub with: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// Of the question.
    pub number: u64,
    pub result: Result<Value, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Of the question.
    pub number: u64,
    /// Where in the file it belongs.
    pub from: u64,
    pub bytes: Vec<u8>,
}

/// A radio of a station.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RadioName {
    /// As it stands in addresses.
    pub id: String,
    /// For people.
    pub name: String,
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
    /// Whether the app wants the raw signal instead of sound and pictures. Only where [`State::band`] offers it.
    pub band: bool,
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
    /// If the station has a radio that can transmit.
    pub sender: Option<Sender>,
    /// With whom the radio is shared. Older stations do not say it.
    pub share: Option<Share>,
    /// Whether this device can have the raw signal. That is so much that only the computer of the station gets it.
    pub band: bool,
    /// Only for the owner: new devices that wait to be let in without the password.
    pub knocks: Vec<Knock>,
}

/// Who else uses the radio. Everybody has a frequency of their own inside of the band, and one of them moves the band.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Share {
    /// Whether it is this device that moves the band.
    pub holds: bool,
    /// The name of the device that does.
    pub holder: Option<String>,
    /// How many devices use the radio, with this one.
    pub guests: u32,
    /// Why nobody can move the band now, such as a recording.
    pub fixed: Option<String>,
    /// How often this device wanted a frequency outside of the band and did not get it.
    pub refused: u64,
}

/// What is to be sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    /// Tells it from others. The station says with it which one it means.
    pub number: u64,
    pub what: What,
    pub mode: Mode,
    /// Of the channel in Hz.
    pub width: f64,
    pub steer: Steer,
    /// In seconds.
    pub longest: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Sound of a person, which comes with [`Message::Speak`].
    Voice,
    /// Sound of a program, which comes the same way.
    Tones,
    /// Text, and how it is keyed.
    Morse(String, Style),
}

/// What can change while something is sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steer {
    /// In Hz.
    pub frequency: f64,
    /// 0 is all the radio has.
    pub power_db: f32,
}

/// What the station can send with, and what it sends.
#[derive(Clone, Debug, PartialEq)]
pub struct Sender {
    pub info: SendInfo,
    /// Whether a person at the station lets others transmit.
    pub allowed: bool,
    pub now: Option<Sent>,
}

/// The last thing that was sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sent {
    pub number: u64,
    pub seconds: f64,
    pub on_air: bool,
    pub over: bool,
    /// Why it is over, if that was not planned.
    pub problem: Option<String>,
}

/// The rotator of the antenna at the station.
#[derive(Clone, Debug, PartialEq)]
pub struct Rotator {
    pub name: String,
    pub status: Status,
    pub limits: Limits,
    /// Whether a person at the station lets others turn it.
    pub may_turn: bool,
    /// The number of the last [`Message::Move`] if it was not done, and why.
    pub refused: Option<(u64, String)>,
}

/// Where the antenna has to go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    /// To a compass direction, on the shortest way. Without an elevation that stays as it is.
    Turn {
        azimuth: f64,
        elevation: Option<f64>,
    },
    /// To a place as the rotator counts, such as one on the way of a satellite.
    Go(Aim),
    Stop,
    /// To the parking place that is set at the station.
    Park,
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

/// Samples of all the radio receives.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub center: f64,
    pub sample_rate: u32,
    /// They arrive with 16 bits.
    pub samples: Vec<Complex32>,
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

pub(crate) fn mode_named(name: &str) -> Option<Mode> {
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
            "band": self.band,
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
            band: v["band"] == true,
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
            "sender": self.sender.as_ref().map(Sender::json),
            "share": self.share.as_ref().map(Share::json),
            "band": self.band,
            "knocks": self.knocks.iter().map(Knock::json).collect::<Vec<_>>(),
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
            sender: Sender::read(&v["sender"]),
            share: Share::read(&v["share"]),
            band: v["band"] == true,
            knocks: (v["knocks"].as_array().into_iter().flatten())
                .filter_map(Knock::read)
                .take(8)
                .collect(),
        })
    }
}

impl Share {
    fn json(&self) -> Value {
        json!({
            "holds": self.holds,
            "holder": self.holder,
            "guests": self.guests,
            "fixed": self.fixed,
            "refused": self.refused,
        })
    }

    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            holds: v["holds"].as_bool()?,
            holder: v["holder"].as_str().map(clean),
            guests: v["guests"].as_u64()?.try_into().ok()?,
            fixed: v["fixed"].as_str().map(clean),
            refused: v["refused"].as_u64().unwrap_or_default(),
        })
    }
}

/// So many radios of a station are listed at most.
const MOST_RADIOS: usize = 64;

impl About {
    fn json(&self) -> Value {
        let radios = self.radios.iter().map(|r| json!([r.id, r.name]));
        json!({
            "name": self.name,
            "version": self.version,
            "radio": self.radio,
            "radios": radios.collect::<Vec<_>>(),
            "device": self.device,
            "shares": self.shares,
            "office": self.office,
            "user": self.user,
            "rights": self.rights.json(),
            "welcome": self.welcome,
        })
    }

    fn read(v: &Value) -> Self {
        let text = |v: &Value| clean(v.as_str().unwrap_or_default());
        let radios = v["radios"].as_array().into_iter().flatten();
        Self {
            name: text(&v["name"]),
            version: text(&v["version"]),
            radio: radio_name(&text(&v["radio"])),
            radios: radios
                .take(MOST_RADIOS)
                .map(|r| RadioName {
                    id: radio_name(&text(&r[0])),
                    name: text(&r[1]),
                })
                .collect(),
            device: v["device"].as_u64().unwrap_or_default(),
            shares: v["shares"].as_bool().unwrap_or_default(),
            office: v["office"].as_bool().unwrap_or_default(),
            user: text(&v["user"]),
            // Older ones let everybody do everything.
            rights: match &v["rights"] {
                Value::Null => Rights::default(),
                rights => Rights::read(rights),
            },
            welcome: text(&v["welcome"]),
        }
    }
}

impl Steer {
    fn json(self) -> Value {
        json!({"frequency": self.frequency, "power": self.power_db})
    }

    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            frequency: v["frequency"].as_f64().filter(|hz| *hz > 0.0)?,
            power_db: v["power"].as_f64()? as f32,
        })
    }
}

impl Order {
    fn json(&self) -> Value {
        json!({
            "number": self.number,
            "what": match &self.what {
                What::Voice => "voice".into(),
                What::Tones => "tones".into(),
                What::Morse(text, style) => json!({
                    "morse": text,
                    "speed": style.speed,
                    "spacing": style.spacing,
                    "weight": style.weight,
                    "first": style.first_ms,
                    "compensation": style.compensation_ms,
                }),
            },
            "mode": self.mode.label(),
            "width": self.width,
            "steer": self.steer.json(),
            "longest": self.longest,
        })
    }

    fn read(v: &Value) -> Option<Self> {
        let what = &v["what"];
        Some(Self {
            number: v["number"].as_u64()?,
            what: match what.as_str() {
                Some("voice") => What::Voice,
                Some("tones") => What::Tones,
                Some(_) => return None,
                None => {
                    let text: String = what["morse"].as_str()?.chars().take(1_000).collect();
                    let even = Style::new(what["speed"].as_f64()? as f32);
                    // Older versions only say the speed.
                    let or =
                        |name: &str, usual: f32| what[name].as_f64().map_or(usual, |x| x as f32);
                    let style = Style {
                        speed: even.speed,
                        spacing: or("spacing", even.spacing),
                        weight: or("weight", even.weight),
                        first_ms: or("first", even.first_ms),
                        compensation_ms: or("compensation", even.compensation_ms),
                    };
                    What::Morse(text, style.possible())
                }
            },
            mode: mode_named(v["mode"].as_str()?)?,
            width: v["width"].as_f64().filter(|w| *w > 0.0)?,
            steer: Steer::read(&v["steer"])?,
            longest: v["longest"].as_f64().filter(|l| *l > 0.0)?,
        })
    }
}

impl Sender {
    fn json(&self) -> Value {
        json!({
            "name": self.info.name,
            "range": [self.info.range.0, self.info.range.1],
            "power": [self.info.power.0, self.info.power.1],
            "duplex": self.info.duplex,
            "allowed": self.allowed,
            "now": self.now.as_ref().map(|now| json!({
                "number": now.number,
                "seconds": now.seconds,
                "on_air": now.on_air,
                "over": now.over,
                "problem": now.problem,
            })),
        })
    }

    fn read(v: &Value) -> Option<Self> {
        let is = |v: &Value| v.as_bool().unwrap_or_default();
        let now = &v["now"];
        Some(Self {
            info: SendInfo {
                name: clean(v["name"].as_str()?),
                range: (v["range"][0].as_f64()?, v["range"][1].as_f64()?),
                power: (
                    v["power"][0].as_f64()? as f32,
                    v["power"][1].as_f64()? as f32,
                ),
                duplex: is(&v["duplex"]),
            },
            allowed: is(&v["allowed"]),
            now: now["number"].as_u64().map(|number| Sent {
                number,
                seconds: now["seconds"].as_f64().unwrap_or_default(),
                on_air: is(&now["on_air"]),
                over: is(&now["over"]),
                problem: now["problem"].as_str().map(clean),
            }),
        })
    }
}

fn aim_json(aim: &Aim) -> Value {
    json!([aim.azimuth, aim.elevation])
}

fn read_aim(v: &Value) -> Option<Aim> {
    Some(Aim {
        azimuth: v[0].as_f64()?,
        elevation: v[1].as_f64(),
    })
}

impl Rotator {
    fn json(&self) -> Value {
        let status = &self.status;
        let (connection, why) = match &status.connection {
            Connection::Connecting => ("connecting", None),
            Connection::Connected => ("connected", None),
            Connection::Retrying(why) => ("retrying", Some(why)),
            Connection::Refused(why) => ("refused", Some(why)),
        };
        json!({
            "name": self.name,
            "connection": connection,
            "why": why,
            "position": status.position.as_ref().map(aim_json),
            "target": status.target.as_ref().map(aim_json),
            "moving": status.moving,
            "fault": status.fault,
            "ends": [self.limits.left, self.limits.right],
            "elevation": self.limits.elevation.map(|(low, high)| [low, high]),
            "may_turn": self.may_turn,
            "refused": self.refused.as_ref().map(|(number, why)| json!([number, why])),
        })
    }

    fn read(v: &Value) -> Option<Self> {
        let is = |v: &Value| v.as_bool().unwrap_or_default();
        let why = || clean(v["why"].as_str().unwrap_or_default());
        let limits = Limits {
            left: v["ends"][0].as_f64()?,
            right: v["ends"][1].as_f64()?,
            elevation: match &v["elevation"] {
                Value::Null => None,
                ends => Some((ends[0].as_f64()?, ends[1].as_f64()?)),
            },
        };
        limits.check().ok()?;
        let refused = &v["refused"];
        Some(Self {
            name: clean(v["name"].as_str()?),
            status: Status {
                connection: match v["connection"].as_str()? {
                    "connected" => Connection::Connected,
                    "retrying" => Connection::Retrying(why()),
                    "refused" => Connection::Refused(why()),
                    _ => Connection::Connecting,
                },
                position: read_aim(&v["position"]),
                target: read_aim(&v["target"]),
                moving: is(&v["moving"]),
                fault: v["fault"].as_str().map(clean),
            },
            limits,
            may_turn: is(&v["may_turn"]),
            refused: refused[0]
                .as_u64()
                .zip(refused[1].as_str())
                .map(|(number, why)| (number, clean(why))),
        })
    }
}

impl Move {
    fn json(&self, number: u64) -> Value {
        match self {
            Self::Turn { azimuth, elevation } => {
                json!({"number": number, "what": "turn", "to": [azimuth, elevation]})
            }
            Self::Go(aim) => json!({"number": number, "what": "go", "to": aim_json(aim)}),
            Self::Stop => json!({"number": number, "what": "stop"}),
            Self::Park => json!({"number": number, "what": "park"}),
        }
    }

    fn read(v: &Value) -> Option<(u64, Self)> {
        let to = || read_aim(&v["to"]);
        let what = match v["what"].as_str()? {
            "turn" => to().map(|to| Self::Turn {
                azimuth: to.azimuth,
                elevation: to.elevation,
            })?,
            "go" => Self::Go(to()?),
            "stop" => Self::Stop,
            "park" => Self::Park,
            _ => return None,
        };
        Some((v["number"].as_u64()?, what))
    }
}

/// Text from outside, for one line.
pub(crate) fn clean(text: &str) -> String {
    let allowed = text.chars().filter(|c| !c.is_control());
    allowed.take(200).collect()
}

fn with_json(kind: u8, value: &Value) -> Vec<u8> {
    let mut bytes = vec![kind];
    bytes.extend(value.to_string().into_bytes());
    bytes
}

fn with_number(kind: u8, number: u64) -> Vec<u8> {
    let mut bytes = vec![kind];
    bytes.extend(number.to_le_bytes());
    bytes
}

fn with_text(kind: u8, text: &str) -> Vec<u8> {
    let mut bytes = vec![kind];
    bytes.extend(text.as_bytes());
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

impl Wave {
    fn write(&self, bytes: &mut Vec<u8>) {
        match self {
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
    }

    fn read(mut reader: Reader) -> Option<Self> {
        let [kind] = reader.take()?;
        Some(match kind {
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
        })
    }
}

impl Report {
    fn bytes(&self) -> Vec<u8> {
        let mut bytes = vec![SOUND];
        bytes.extend(self.level_db.to_le_bytes());
        bytes.push(self.open.into());
        self.wave.write(&mut bytes);
        bytes
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let mut reader = Reader(bytes);
        Some(Self {
            level_db: reader.number()?,
            open: reader.take::<1>()?[0] != 0,
            wave: Wave::read(reader)?,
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

impl Band {
    fn bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(13 + self.samples.len() * 4);
        bytes.push(BAND);
        bytes.extend(self.center.to_le_bytes());
        bytes.extend(self.sample_rate.to_le_bytes());
        let value = |x: f32| ((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes();
        bytes.extend(self.samples.iter().flat_map(|x| {
            let (i, q) = (value(x.re), value(x.im));
            [i[0], i[1], q[0], q[1]]
        }));
        bytes
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let mut reader = Reader(bytes);
        let center = Some(f64::from_le_bytes(reader.take()?)).filter(|c| c.is_finite())?;
        let sample_rate = Some(u32::from_le_bytes(reader.take()?)).filter(|r| *r > 0)?;
        let value = |low: u8, high: u8| f32::from(i16::from_le_bytes([low, high])) / 32767.0;
        let samples = reader.0.chunks_exact(4);
        Some(Self {
            center,
            sample_rate,
            samples: samples
                .map(|x| Complex32::new(value(x[0], x[1]), value(x[2], x[3])))
                .collect(),
        })
    }
}

impl Message {
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            Self::Ping | Self::Unknown => vec![PING],
            Self::About(about) => with_json(ABOUT, &about.json()),
            Self::Wanted(wanted) => with_json(WANTED, &wanted.json()),
            Self::State(state) => with_json(STATE, &state.json()),
            Self::Sound(report) => report.bytes(),
            Self::View(view) => view.bytes(),
            Self::Band(band) => band.bytes(),
            Self::Send(order) => with_json(SEND, &order.json()),
            Self::Speak(wave) => {
                let mut bytes = vec![SPEAK];
                wave.write(&mut bytes);
                bytes
            }
            Self::Steer(steer) => with_json(STEER, &steer.json()),
            Self::End(at_once) => with_json(END, &json!({"at_once": at_once})),
            Self::Take => vec![TAKE],
            Self::Ask(ask) => with_json(
                ASK,
                &json!({"number": ask.number, "what": ask.what, "with": ask.with}),
            ),
            Self::Answer(Answer { number, result }) => with_json(
                ANSWER,
                &match result {
                    Ok(is) => json!({"number": number, "is": is}),
                    Err(why) => json!({"number": number, "why_not": why}),
                },
            ),
            Self::Piece(piece) => {
                let mut bytes = vec![A_PIECE];
                bytes.extend(piece.number.to_le_bytes());
                bytes.extend(piece.from.to_le_bytes());
                bytes.extend(&piece.bytes);
                bytes
            }
            Self::Rotator(rotator) => with_json(
                ROTATOR,
                &rotator.as_ref().map_or(Value::Null, Rotator::json),
            ),
            Self::Move(number, what) => with_json(MOVE, &what.json(*number)),
            Self::Echo(number) => with_number(ECHO, *number),
            Self::Back(number) => with_number(BACK, *number),
            Self::Rig(text) => with_text(RIG, text),
            Self::Handle(text) => with_text(HANDLE, text),
            Self::Admit(id, allowed) => with_json(ADMIT, &json!({"id": id, "allowed": allowed})),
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
            ABOUT => value().map(|v| Self::About(About::read(&v))),
            WANTED => value().and_then(|v| Wanted::read(&v)).map(Self::Wanted),
            STATE => value()
                .and_then(|v| State::read(&v))
                .map(|s| Self::State(Box::new(s))),
            SOUND => Report::read(rest).map(Self::Sound),
            VIEW => View::read(rest).map(Self::View),
            BAND => Band::read(rest).map(Self::Band),
            SEND => value().and_then(|v| Order::read(&v)).map(Self::Send),
            SPEAK => Wave::read(Reader(rest)).map(Self::Speak),
            STEER => value().and_then(|v| Steer::read(&v)).map(Self::Steer),
            // What cannot be understood ends it too.
            END => {
                let at_once = value().and_then(|v| v["at_once"].as_bool());
                Some(Self::End(at_once.unwrap_or(true)))
            }
            TAKE => Some(Self::Take),
            // Only a clear yes lets somebody in.
            ADMIT => {
                value().and_then(|v| Some(Self::Admit(v["id"].as_u64()?, v["allowed"] == true)))
            }
            ASK => value().and_then(|mut v| {
                Some(Self::Ask(Ask {
                    number: v["number"].as_u64()?,
                    what: v["what"].as_str()?.into(),
                    with: v["with"].take(),
                }))
            }),
            ANSWER => value().and_then(|mut v| {
                Some(Self::Answer(Answer {
                    number: v["number"].as_u64()?,
                    result: match v["why_not"].is_string() {
                        true => Err(text(&v, "why_not")),
                        false => Ok(v["is"].take()),
                    },
                }))
            }),
            A_PIECE => {
                let mut reader = Reader(rest);
                let number = reader.take().map(u64::from_le_bytes);
                let from = reader.take().map(u64::from_le_bytes);
                number.zip(from).map(|(number, from)| {
                    Self::Piece(Piece {
                        number,
                        from,
                        bytes: reader.0.to_vec(),
                    })
                })
            }
            // The radio goes on when a newer version says more about the antenna than this one knows.
            ROTATOR => Some(match value() {
                Some(Value::Null) => Self::Rotator(None),
                other => other
                    .and_then(|v| Rotator::read(&v))
                    .map_or(Self::Unknown, |r| Self::Rotator(Some(r))),
            }),
            MOVE => Some(
                value()
                    .and_then(|v| Move::read(&v))
                    .map_or(Self::Unknown, |(number, what)| Self::Move(number, what)),
            ),
            ECHO => Reader(rest)
                .take()
                .map(|n| Self::Echo(u64::from_le_bytes(n))),
            BACK => Reader(rest)
                .take()
                .map(|n| Self::Back(u64::from_le_bytes(n))),
            RIG => String::from_utf8(rest.to_vec()).ok().map(Self::Rig),
            HANDLE => String::from_utf8(rest.to_vec()).ok().map(Self::Handle),
            GOODBYE => value().map(|v| Self::Goodbye(text(&v, "why"))),
            _ => Some(Self::Unknown),
        }
        .ok_or_else(damaged)
    }

    /// Whether it is worthless when it comes late.
    pub fn is_fleeting(&self) -> bool {
        matches!(
            self,
            Self::Sound(_) | Self::View(_) | Self::Band(_) | Self::Speak(_)
        )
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
            band: true,
        }
    }

    #[test]
    fn everything_arrives_as_it_was() {
        there_and_back(&Message::Ping);
        there_and_back(&Message::About(About {
            name: "Shack \"1\"".into(),
            version: "0.30.0".into(),
            radio: "usb-0001".into(),
            radios: vec![RadioName {
                id: "usb-0001".into(),
                name: "RTL-SDR".into(),
            }],
            device: 1_766_800_000_123_456,
            shares: true,
            office: true,
            user: "Anna".into(),
            rights: Rights {
                transmits: false,
                ..Rights::default()
            },
            welcome: "Be kind to the antenna".into(),
        }));
        // From an older version.
        let old = with_json(ABOUT, &json!({"name": "a", "version": "0.50.0"}));
        let Message::About(old) = Message::read(&old).unwrap() else {
            panic!()
        };
        assert_eq!(old.rights, Rights::default());
        assert!(!old.shares && old.radio.is_empty() && old.radios.is_empty());
        there_and_back(&Message::Take);
        there_and_back(&Message::Admit(7, true));
        there_and_back(&Message::Admit(8, false));
        there_and_back(&Message::Ask(Ask {
            number: 3,
            what: "files".into(),
            with: json!({"from": 5}),
        }));
        for result in [Ok(json!([1, "two"])), Err("no".into())] {
            there_and_back(&Message::Answer(Answer { number: 3, result }));
        }
        there_and_back(&Message::Piece(Piece {
            number: 4,
            from: 1 << 40,
            bytes: vec![0, 255, 7],
        }));
        assert!(Message::read(&[A_PIECE, 1, 2]).is_err());
        there_and_back(&Message::Band(Band {
            center: 145e6,
            sample_rate: 2_400_000,
            samples: vec![Complex32::new(1.0, -1.0), Complex32::new(0.0, 1.0)],
        }));
        assert!(Message::read(&[BAND, 1, 2]).is_err());
        there_and_back(&Message::Echo(7));
        there_and_back(&Message::Back(u64::MAX));
        there_and_back(&Message::Rig("{\"a\":\"µ\"}".into()));
        there_and_back(&Message::Handle("{}".into()));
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
            band: true,
            knocks: Vec::new(),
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
            sender: None,
            share: None,
        };
        there_and_back(&Message::State(Box::new(State {
            share: Some(Share {
                holds: false,
                holder: Some("Phone".into()),
                guests: 2,
                fixed: Some("A recording runs".into()),
                refused: 3,
            }),
            ..state.clone()
        })));
        there_and_back(&Message::State(Box::new(state.clone())));
        let sent = Sent {
            number: 1_766_800_000_123_456,
            seconds: 2.5,
            on_air: true,
            over: false,
            problem: None,
        };
        let over = Sent {
            over: true,
            problem: Some("too long".into()),
            ..sent.clone()
        };
        for now in [None, Some(sent), Some(over)] {
            let mut state = state.clone();
            state.sender = Some(Sender {
                info: SendInfo {
                    name: "Pluto".into(),
                    range: (70e6, 6e9),
                    power: (-89.0, 0.0),
                    duplex: true,
                },
                allowed: true,
                now,
            });
            there_and_back(&Message::State(Box::new(state)));
        }
        let steer = Steer {
            frequency: 14_030_000.5,
            power_db: -12.5,
        };
        for what in [
            What::Voice,
            What::Tones,
            What::Morse(
                "CQ DE Q0AAA".into(),
                Style {
                    spacing: 12.0,
                    ..Style::new(25.0)
                },
            ),
        ] {
            there_and_back(&Message::Send(Order {
                number: 1_766_800_000_123_456,
                what,
                mode: Mode::Usb,
                width: 2700.0,
                steer,
                longest: 180.0,
            }));
        }
        there_and_back(&Message::Steer(steer));
        there_and_back(&Message::End(false));
        there_and_back(&Message::End(true));
        there_and_back(&Message::Speak(Wave::Small {
            every: 2,
            start: 5,
            step: 3,
            codes: vec![9, 8],
        }));
        there_and_back(&Message::State(Box::new(State {
            receiver: None,
            problem: Some("no stick".into()),
            width: None,
            ..state
        })));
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

    fn rotator() -> Rotator {
        Rotator {
            name: "Yaesu GS-232".into(),
            status: Status {
                connection: Connection::Connected,
                position: Some(Aim {
                    azimuth: 395.5,
                    elevation: Some(12.0),
                }),
                target: Some(Aim {
                    azimuth: 30.0,
                    elevation: None,
                }),
                moving: true,
                fault: Some("a motor is hot".into()),
            },
            limits: Limits {
                left: 0.0,
                right: 450.0,
                elevation: Some((-5.0, 180.0)),
            },
            may_turn: true,
            refused: Some((3, "too far".into())),
        }
    }

    #[test]
    fn the_antenna_arrives_as_it_is() {
        there_and_back(&Message::Rotator(None));
        there_and_back(&Message::Rotator(Some(rotator())));
        for connection in [
            Connection::Connecting,
            Connection::Retrying("switched off".into()),
            Connection::Refused("no address".into()),
        ] {
            there_and_back(&Message::Rotator(Some(Rotator {
                status: Status {
                    connection,
                    ..Default::default()
                },
                limits: Limits {
                    left: -180.0,
                    right: 180.0,
                    elevation: None,
                },
                may_turn: false,
                refused: None,
                ..rotator()
            })));
        }
        let aim = |elevation| Aim {
            azimuth: -90.5,
            elevation,
        };
        for what in [
            Move::Turn {
                azimuth: 245.0,
                elevation: None,
            },
            Move::Turn {
                azimuth: 245.0,
                elevation: Some(30.0),
            },
            Move::Go(aim(None)),
            Move::Go(aim(Some(100.0))),
            Move::Stop,
            Move::Park,
        ] {
            there_and_back(&Message::Move(9, what));
        }
    }

    /// Neither a newer nor a damaged word about the antenna may take the radio away.
    #[test]
    fn what_is_not_known_about_the_antenna_is_left_out() {
        for bad in [
            &[ROTATOR][..],
            b"\x10{}",
            b"\x10{\"name\":\"A\",\"connection\":\"connected\",\"ends\":[90,0]}",
            &[MOVE],
            b"\x11{\"number\":1,\"what\":\"dance\"}",
            b"\x11{\"number\":1,\"what\":\"turn\"}",
            b"\x11{\"number\":1,\"what\":\"go\",\"to\":[\"a\"]}",
            b"\x11{\"what\":\"stop\"}",
        ] {
            assert_eq!(Message::read(bad).unwrap(), Message::Unknown, "{bad:?}");
        }
        // With things in it that do not exist yet.
        let mut value = rotator().json();
        value["polarization"] = "round".into();
        value["connection"] = "asleep".into();
        let Message::Rotator(Some(read)) = Message::read(&with_json(ROTATOR, &value)).unwrap()
        else {
            panic!()
        };
        assert_eq!(read.status.connection, Connection::Connecting);
        assert_eq!(read.limits, rotator().limits);
    }

    #[test]
    fn what_makes_no_sense_ends_the_sending() {
        assert_eq!(Message::read(&[END]).unwrap(), Message::End(true));
        assert_eq!(Message::read(&[END, b'?']).unwrap(), Message::End(true));
        for bad in [
            r#"{"number":1,"what":"song"}"#,
            r#"{"number":1,"what":"voice","mode":"USB","width":2700,"longest":9}"#,
            r#"{"number":1,"what":"voice","mode":"USB","width":-1,"longest":9,"steer":{"frequency":1,"power":0}}"#,
        ] {
            let bytes = [&[SEND], bad.as_bytes()].concat();
            assert!(Message::read(&bytes).is_err(), "{bad}");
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
