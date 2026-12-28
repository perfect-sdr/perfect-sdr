// SPDX-License-Identifier: MPL-2.0

//! Speaks as a Kenwood TS-2000 or TS-480 does over its serial port. Loggers, SDR programs and amplifiers that know no
//! network know at least one of these two.
//!
//! The commands are those of the PC command references of Kenwood for the two radios. What programs send that a radio
//! would not take is answered with `?;`, as the radio does.

use std::time::{Duration, Instant};

use crate::desk::{Desk, Done, No, Vfo};
use crate::hub::Radio;
use crate::modes::Plain::{self, *};
use crate::server::Talk;

/// Which one it says it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Model {
    #[default]
    Ts2000,
    Ts480,
}

/// How often it tells what has changed, for a program that switched that on.
const TELL: Duration = Duration::from_millis(100);

/// Where the filter begins and ends in SSB, in Hz, by the numbers of the commands SL and SH.
const LOW: [f64; 12] = [
    0.0, 50.0, 100.0, 200.0, 300.0, 400.0, 500.0, 600.0, 700.0, 800.0, 900.0, 1000.0,
];
const HIGH: [f64; 12] = [
    1400.0, 1600.0, 1800.0, 2000.0, 2200.0, 2400.0, 2600.0, 2800.0, 3000.0, 3400.0, 4000.0, 5000.0,
];

/// Switches of one digit.
const SWITCHES: &[(&str, &str)] = &[
    ("NB", "nb"),
    ("NR", "nr"),
    ("NT", "notch"),
    ("BC", "notch"),
    ("VX", "vox"),
    ("PR", "compressor"),
    ("RT", "rit"),
    ("XT", "xit"),
];

pub struct Kenwood {
    model: Model,
    heard: Vec<u8>,
    /// The frequency this program works with.
    now: Vfo,
    /// It wants to hear what changes.
    tells: bool,
    told: Option<(String, Instant)>,
    /// The number for the lower end of the filter.
    low: usize,
}

impl Kenwood {
    pub fn new(model: Model) -> Self {
        Self {
            model,
            heard: Vec::new(),
            now: Vfo::A,
            tells: false,
            told: None,
            low: 4,
        }
    }
}

impl Talk for Kenwood {
    fn hear(&mut self, bytes: &[u8], answer: &mut Vec<u8>, desk: &Desk) -> bool {
        self.heard.extend(bytes);
        while let Some(end) = self.heard.iter().position(|b| *b == b';') {
            let command: Vec<u8> = self.heard.drain(..=end).collect();
            let command = String::from_utf8_lossy(&command[..end]);
            // Some put the end of a line between the commands.
            let command = command.trim_start_matches(|c: char| c.is_control() || c == ' ');
            if command.is_empty() {
                continue;
            }
            desk.note(&format!("{command};"));
            let said = match self.obey(command, desk) {
                Ok(text) if text.is_empty() => continue,
                Ok(text) => format!("{text};"),
                Err(_) => "?;".into(),
            };
            answer.extend(said.as_bytes());
        }
        if self.heard.len() > 256 {
            // Noise on the line, or something that is no Kenwood program.
            self.heard.clear();
        }
        true
    }

    fn idle(&mut self, answer: &mut Vec<u8>, desk: &Desk) {
        if !self.tells || self.told.as_ref().is_some_and(|t| t.1.elapsed() < TELL) {
            return;
        }
        let Ok(now) = self.all(desk) else { return };
        if self.told.as_ref().is_some_and(|t| t.0 != now) {
            answer.extend(format!("{now};").as_bytes());
        }
        self.told = Some((now, Instant::now()));
    }
}

impl Kenwood {
    /// Does a command without its end. The answer is empty for a change.
    fn obey(&mut self, command: &str, desk: &Desk) -> Done<String> {
        let command = command.to_ascii_uppercase_but_text();
        let (name, rest) = match command.char_indices().nth(2) {
            Some((at, _)) => command.split_at(at),
            None => (command.as_str(), ""),
        };
        let asks = rest.is_empty();
        let number = || {
            let digits = rest.trim();
            digits
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or(No::Wrong)
        };
        let done = |done: Done| done.map(|()| String::new());
        // The first number stands for the main receiver, which is the only one here.
        let main = |rest: &str| match rest.as_bytes().first() {
            Some(b'0') => Ok(rest[1..].to_string()),
            _ => Err(No::Missing),
        };
        if let Some((_, control)) = SWITCHES.iter().find(|s| s.0 == name) {
            if asks {
                let radio = desk.connected()?;
                let on = radio.value(control).ok_or(No::Missing)? > 0.0;
                return Ok(format!("{name}{}", u8::from(on)));
            }
            return done(desk.set(control, f64::from(!rest.starts_with('0'))));
        }
        match name {
            "ID" => Ok(match self.model {
                Model::Ts2000 => "ID019",
                Model::Ts480 => "ID020",
            }
            .into()),
            "PS" if asks => Ok(format!("PS{}", u8::from(desk.radio().is_connected()))),
            // The radio stays on.
            "PS" => Ok(String::new()),
            "AI" if asks => Ok(format!("AI{}", if self.tells { 2 } else { 0 })),
            "AI" => {
                self.tells = !rest.starts_with('0');
                self.told = None;
                Ok(String::new())
            }
            "FA" | "FB" => {
                let vfo = if name == "FA" { Vfo::A } else { Vfo::B };
                if !asks {
                    return done(desk.tune(vfo, number()?));
                }
                let hz = desk.frequency(vfo);
                // A radio with one frequency has the same in both.
                let hz = hz.or_else(|_| desk.frequency(Vfo::A))?;
                Ok(format!("{name}{hz:011.0}"))
            }
            "FR" | "FT" => {
                let split = desk.connected()?.is_split();
                if asks {
                    let sends = split || self.now == Vfo::B;
                    let on = if name == "FR" {
                        self.now == Vfo::B
                    } else {
                        sends
                    };
                    return Ok(format!("{name}{}", u8::from(on)));
                }
                let wanted = match rest.trim() {
                    "0" => Vfo::A,
                    "1" => Vfo::B,
                    _ => return Err(No::Missing),
                };
                if name == "FR" {
                    if wanted == Vfo::B {
                        desk.frequency(Vfo::B)?;
                    }
                    // Choosing where it listens ends split.
                    desk.split(false)?;
                    self.now = wanted;
                    return Ok(String::new());
                }
                match (self.now, wanted) {
                    (Vfo::A, wanted) => done(desk.split(wanted == Vfo::B)),
                    (Vfo::B, Vfo::B) => Ok(String::new()),
                    // The radio cannot send below what it hears on the second.
                    (Vfo::B, Vfo::A) => Err(No::Missing),
                }
            }
            "MD" if asks => Ok(format!("MD{}", digit(&desk.connected()?))),
            "MD" => {
                let mode = match rest.trim() {
                    "1" => Lsb,
                    "2" => Usb,
                    "3" => Cw,
                    "4" => Fm,
                    "5" => Am,
                    "6" => Rtty,
                    "7" => CwReversed,
                    "9" => RttyReversed,
                    _ => return Err(No::Wrong),
                };
                // These two have no data modes. A program that says USB may well mean the sound of the computer, so a radio that
                // is in the data mode of it stays there. DA0 leaves it.
                let radio = desk.connected()?;
                match radio.is_data() && data_of(mode) == radio.plain() {
                    true => Ok(String::new()),
                    false => done(desk.choose(mode)),
                }
            }
            "DA" => {
                let radio = desk.connected()?;
                if asks {
                    return Ok(format!("DA{}", u8::from(radio.is_data())));
                }
                let now = radio.plain().ok_or(No::Missing)?;
                let mode = match rest.starts_with('0') {
                    true => plain_of(now),
                    false => data_of(now).ok_or(No::Missing)?,
                };
                done(desk.choose(mode))
            }
            "IF" => self.all(desk),
            "TX" => done(desk.key(true, rest.starts_with('1'))),
            "RX" => done(desk.key(false, false)),
            "SM" => {
                let radio = desk.connected()?;
                // The scale of each radio, with S9 in the middle.
                let most = match self.model {
                    Model::Ts2000 => 30.0,
                    Model::Ts480 => 20.0,
                };
                let value = match (radio.value("s"), radio.part("power_out")) {
                    (_, Some(power)) if radio.status.sending => power * most,
                    (Some(s), _) if s < 0.0 => (s + 54.0) / 54.0 * most / 2.0,
                    (Some(s), _) => most / 2.0 * (1.0 + s / 60.0),
                    _ => 0.0,
                };
                Ok(format!("SM0{:04.0}", value.clamp(0.0, most)))
            }
            "PC" if asks => {
                let watts = desk.connected()?.value("power").ok_or(No::Missing)?;
                Ok(format!("PC{watts:03.0}"))
            }
            "PC" => done(desk.set("power", number()?)),
            "AG" | "SQ" => {
                let control = if name == "AG" { "af" } else { "squelch" };
                // Some leave out which receiver they mean.
                let value = if asks { String::new() } else { main(rest)? };
                if value.is_empty() {
                    return Ok(format!("{name}0{}", scaled(desk, control, 255.0)?));
                }
                done(set_scaled(desk, control, &value, 255.0))
            }
            "RG" | "MG" => {
                let (control, most) = match (name, self.model) {
                    ("RG", Model::Ts2000) => ("rf", 255.0),
                    ("RG", Model::Ts480) => ("rf", 100.0),
                    _ => ("mic", 100.0),
                };
                if asks {
                    return Ok(format!("{name}{}", scaled(desk, control, most)?));
                }
                done(set_scaled(desk, control, rest, most))
            }
            "KS" if asks => {
                let speed = desk.connected()?.value("speed").ok_or(No::Missing)?;
                Ok(format!("KS{speed:03.0}"))
            }
            "KS" => done(desk.set("speed", number()?)),
            "PA" | "RA" => {
                let control = if name == "PA" { "preamp" } else { "att" };
                let radio = desk.connected()?;
                let all = radio.names(control).ok_or(No::Missing)?;
                let wide = name == "RA";
                if asks {
                    let (_, place) = radio.choices(control).ok_or(No::Missing)?;
                    let place = place.min(1);
                    // The second number is that of the sub receiver.
                    return Ok(match (wide, self.model) {
                        (true, _) => format!("RA{place:02}00"),
                        (false, _) => format!("PA{place}0"),
                    });
                }
                let on = rest.trim().trim_start_matches('0').chars().next().is_some();
                done(desk.set(control, f64::from(on && all.len() > 1)))
            }
            "GT" => {
                let radio = desk.connected()?;
                let all = radio.names("agc").ok_or(No::Missing)?;
                let find = |words: &[&str]| {
                    let is = |n: &String| words.contains(&n.to_lowercase().as_str());
                    all.iter().position(is)
                };
                if asks {
                    let (_, place) = radio.choices("agc").ok_or(No::Missing)?;
                    let value = match all.get(place).map(|n| n.to_lowercase()).as_deref() {
                        Some("off") => 0,
                        Some("fast") => 1,
                        Some("mid" | "medium") => 10,
                        _ => 20,
                    };
                    return Ok(format!("GT{value:03}"));
                }
                let wanted = match number()? {
                    0.0 => find(&["off"]),
                    n if n <= 5.0 => find(&["fast"]),
                    n if n <= 14.0 => find(&["mid", "medium"]),
                    _ => find(&["slow"]),
                };
                done(desk.set("agc", wanted.ok_or(No::Missing)? as f64))
            }
            "SH" | "SL" => {
                let radio = desk.connected()?;
                let width = radio.value("width").ok_or(No::Missing)?;
                let high = nearest(&HIGH, LOW[self.low] + width);
                if asks {
                    let place = if name == "SH" { high } else { self.low };
                    return Ok(format!("{name}{place:02}"));
                }
                let place = number()? as usize;
                let high = match name {
                    "SH" => *HIGH.get(place).ok_or(No::Wrong)?,
                    _ => {
                        LOW.get(place).ok_or(No::Wrong)?;
                        self.low = place;
                        HIGH[high]
                    }
                };
                done(desk.set("width", high - LOW[self.low]))
            }
            "FW" if asks => {
                let width = desk.connected()?.value("width").ok_or(No::Missing)?;
                Ok(format!("FW{width:04.0}"))
            }
            "FW" => done(desk.set("width", number()?)),
            "RC" => done(desk.set("rit_offset", 0.0)),
            "RU" | "RD" => {
                let now = desk.connected()?.value("rit_offset").ok_or(No::Missing)?;
                let step = if asks { 10.0 } else { number()? };
                let sign = if name == "RU" { 1.0 } else { -1.0 };
                done(desk.set("rit_offset", now + sign * step))
            }
            "LK" => {
                if asks {
                    let on = desk.connected()?.value("lock").ok_or(No::Missing)? > 0.0;
                    return Ok(format!("LK{}0", u8::from(on)));
                }
                let on = rest.chars().any(|c| c != '0');
                done(desk.set("lock", on.into()))
            }
            "AC" => {
                if asks {
                    let on = desk.connected()?.value("tuner").ok_or(No::Missing)? > 0.0;
                    let on = u8::from(on);
                    return Ok(format!("AC{on}{on}0"));
                }
                match rest.as_bytes() {
                    [_, _, b'1', ..] => done(desk.set("tune", 1.0)),
                    [b'0', b'0', ..] => done(desk.set("tuner", 0.0)),
                    _ => done(desk.set("tuner", 1.0)),
                }
            }
            "AN" => {
                if asks {
                    let radio = desk.connected()?;
                    let (_, place) = radio.choices("antenna").ok_or(No::Missing)?;
                    return Ok(format!("AN{}", place + 1));
                }
                done(desk.set("antenna", number()? - 1.0))
            }
            "BU" => done(desk.set("band_up", 1.0)),
            "BD" => done(desk.set("band_down", 1.0)),
            "VV" => done(desk.set("equal", 1.0)),
            "KY" => {
                let radio = desk.connected()?;
                if !radio.status.portrait.morse {
                    return Err(No::Missing);
                }
                if asks {
                    return Ok(format!("KY{}", u8::from(radio.status.morse_left > 24)));
                }
                // The first character is always a blank.
                match rest.get(1..).unwrap_or_default().trim_end() {
                    "" => done(desk.stop_morse()),
                    text => done(desk.morse(&format!("{text} "))),
                }
            }
            _ => Err(No::Missing),
        }
    }

    /// The answer to IF, which has the most important things in one: 38 characters with the end.
    fn all(&self, desk: &Desk) -> Done<String> {
        let radio = desk.connected()?;
        let hz = desk.frequency(self.now)?;
        let offset = radio.value("rit_offset").unwrap_or(0.0);
        let sign = if offset < 0.0 { '-' } else { '+' };
        // The step of the TS-2000 has four digits and its offset five, the TS-480 has five blanks and four digits.
        let middle = match self.model {
            Model::Ts2000 => format!("0000{sign}{:05.0}", offset.abs()),
            Model::Ts480 => format!("     {sign}{:04.0}", offset.abs()),
        };
        Ok(format!(
            "IF{hz:011.0}{middle}{}{}000{}{}{}0{}0000",
            u8::from(radio.is_on("rit")),
            u8::from(radio.is_on("xit")),
            u8::from(radio.status.sending),
            digit(&radio),
            u8::from(self.now == Vfo::B),
            u8::from(radio.is_split()),
        ))
    }
}

/// Only the letters of the command itself. A Morse text stays as it is.
trait Command {
    fn to_ascii_uppercase_but_text(&self) -> String;
}

impl Command for str {
    fn to_ascii_uppercase_but_text(&self) -> String {
        self.char_indices()
            .map(|(i, c)| if i < 2 { c.to_ascii_uppercase() } else { c })
            .collect()
    }
}

/// The number Kenwood has for the mode. One it does not have counts as USB.
fn digit(radio: &Radio) -> u8 {
    match radio.plain() {
        Some(Lsb | DataLsb) => 1,
        Some(Usb | DataUsb) | None => 2,
        Some(Cw) => 3,
        Some(Fm | Wfm | DataFm) => 4,
        Some(Am | DataAm) => 5,
        Some(Rtty) => 6,
        Some(CwReversed) => 7,
        Some(RttyReversed) => 9,
    }
}

fn data_of(mode: Plain) -> Option<Plain> {
    Some(match mode {
        Lsb | DataLsb => DataLsb,
        Usb | DataUsb => DataUsb,
        Fm | DataFm => DataFm,
        Am | DataAm => DataAm,
        _ => return None,
    })
}

fn plain_of(mode: Plain) -> Plain {
    match mode {
        DataLsb => Lsb,
        DataUsb => Usb,
        DataFm => Fm,
        DataAm => Am,
        other => other,
    }
}

fn nearest(all: &[f64], value: f64) -> usize {
    let far = |i: &usize| ((all[*i] - value).abs() * 10.0) as u64;
    (0..all.len()).min_by_key(far).unwrap_or(0)
}

/// A level in the numbers of the radio, always of three digits.
fn scaled(desk: &Desk, control: &str, most: f64) -> Done<String> {
    let part = desk.connected()?.part(control).ok_or(No::Missing)?;
    Ok(format!("{:03.0}", part * most))
}

fn set_scaled(desk: &Desk, control: &str, value: &str, most: f64) -> Done {
    let value: f64 = value.trim().parse().map_err(|_| No::Wrong)?;
    let radio = desk.connected()?;
    desk.set(control, radio.of(control, value / most)?)
}
