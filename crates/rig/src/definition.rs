// SPDX-License-Identifier: MPL-2.0

//! What a radio understands, read from a file in `radios/`. A new model needs a file and no code; `radios/README.md`
//! explains how to write one.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use toml::{Table, Value};

use crate::Mode;
use crate::pattern::{Content, Pattern, same_code};

/// How a radio is spoken to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Protocol {
    /// Icom CI-V: frames with addresses.
    Civ,
    /// Commands that end with a certain character.
    Text,
    /// Yaesu's older commands of five bytes, answered with as many bytes as each needs.
    Five,
    /// Nothing at all, for a radio that only has a cable that keys it.
    Nothing,
}

/// Something about a radio that can be read or changed. Its value is always a number: 0 and 1 for a switch, the place
/// in the list for a choice.
#[derive(Clone, PartialEq, Debug)]
pub struct Control {
    pub name: String,
    pub label: String,
    pub kind: Kind,
    /// Whether it can be changed, and not only read.
    pub settable: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    /// In Hz.
    Frequency,
    Level {
        low: f64,
        high: f64,
        step: f64,
        unit: String,
    },
    Switch,
    Choice(Vec<String>),
    /// Can only be read.
    Meter {
        low: f64,
        high: f64,
        unit: String,
    },
    /// Is done once.
    Action,
}

/// When it makes sense to ask for something.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum When {
    #[default]
    Always,
    Receiving,
    Sending,
}

/// What the radio says and what that means.
type Points = Vec<(f64, f64)>;

#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub control: Control,
    pub ask: Vec<Vec<u8>>,
    pub answer: Vec<Pattern>,
    pub set: Vec<Pattern>,
    /// Instead of `set`, for a switch or the key.
    pub on: Vec<Vec<u8>>,
    pub off: Vec<Vec<u8>>,
    /// Keys the radio so that it takes the sound of the computer instead of the microphone.
    pub on_data: Vec<Vec<u8>>,
    pub when: When,
    /// Switching it on can make the radio transmit.
    pub sends: bool,
    /// Turns a switch round, for a radio that has no command for on and off.
    pub toggle: Vec<Vec<u8>>,
    /// An action that needs the value of this item, such as the number of the memory.
    pub takes: Option<String>,
    /// Goes to the radio together with others in one command, see `Whole`.
    pub in_whole: bool,
    /// Of a switch or a choice, with the value each one has.
    codes: Vec<(String, f64)>,
    /// The codes in an answer, if they are not those of the command.
    heard: Vec<(String, f64)>,
    /// What the radio says and what it means.
    table: Vec<(f64, f64)>,
    scale: f64,
    /// The same for what the radio says, if it does not count as it is told.
    heard_scale: f64,
    /// Instead of `set` for a value above and one below 0, which is filled in without its sign.
    above: Vec<Pattern>,
    below: Vec<Pattern>,
    /// Told after everything else, also when the radio did not take that.
    back: Vec<Vec<u8>>,
    /// An action that changes another item by so much.
    pub of: Option<(String, f64)>,
    /// Another table for the modes that begin like one of these.
    other: Option<(Vec<String>, Points)>,
    /// The code of the mode comes first when it is set.
    with_mode: bool,
}

/// One command that says the frequency, the mode and more at once.
#[derive(Clone, PartialEq, Debug)]
pub struct Whole {
    pub set: Pattern,
    /// The items whose codes follow each other in it, and what counts until one is set.
    pub parts: Vec<(String, String)>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Morse {
    pub send: Pattern,
    /// Characters in one command.
    pub size: usize,
    /// Whether there is room for more, answered with the code 0.
    pub room: Option<(Vec<u8>, Pattern)>,
    pub stop: Vec<Vec<u8>>,
}

/// How to get at the spectrum the radio itself shows.
#[derive(Clone, PartialEq, Debug)]
pub struct Scope {
    /// The value for the highest signal, and how many dB it is above the value 0.
    pub highest: f64,
    pub range: f64,
    pub on: Vec<Vec<u8>>,
    pub off: Vec<Vec<u8>>,
    /// Instead of those over a serial port, if they differ.
    pub on_serial: Vec<Vec<u8>>,
    pub off_serial: Vec<Vec<u8>>,
    /// The second receiver has a spectrum of its own.
    pub sub: bool,
}

/// How a radio sends and takes its sound over the same cable as its commands, see `cable.rs`.
#[derive(Clone, PartialEq, Debug)]
pub struct RadioSound {
    pub on: Vec<Vec<u8>>,
    pub off: Vec<Vec<u8>>,
    /// After this every byte is a sample, until a semicolon.
    pub begins: Vec<u8>,
    /// Samples per second it may have, the usual ones first.
    pub rates: Vec<f64>,
    /// Keys the radio. What follows is sound until `release`.
    pub key: Vec<u8>,
    pub release: Vec<u8>,
    pub send_rate: u32,
}

/// How the settings in the radio's own menu are read and changed.
#[derive(Clone, PartialEq, Debug)]
pub struct Menu {
    /// With the number of the setting.
    pub ask: Pattern,
    pub answer: Pattern,
    pub set: Pattern,
    /// The name of the list of its settings, see `menu.rs`.
    pub list: Option<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Definition {
    /// The name of its file.
    pub id: String,
    pub maker: String,
    pub name: String,
    pub protocol: Protocol,
    /// Stands for the others of its family. It asks the radio which one it is.
    pub family: bool,
    /// With what a radio of this kind answers `check`.
    pub answers: Option<Vec<u8>>,
    /// Ends every command and answer.
    pub end: u8,
    /// What an answer begins with that means no.
    pub refuse: Vec<Vec<u8>>,
    /// On the CI-V bus.
    pub address: u8,
    /// Speeds of the serial port, the usual one first.
    pub baud: Vec<u32>,
    pub two_stop_bits: bool,
    /// The radio stops us with a wire of its own.
    pub flow: bool,
    /// It only answers while this wire says that the computer is ready.
    pub ready: bool,
    /// The same for the other wire.
    pub dtr: bool,
    /// How long it needs after a command, in milliseconds.
    pub pause: u64,
    /// How long it needs to wake up before it can be told to switch on, in milliseconds.
    pub wake: u64,
    /// The smallest step of its frequency, in Hz.
    pub step: f64,
    /// Port of its own network connection, if it has one.
    pub port: Option<u16>,
    /// That connection asks for a user and a password as Kenwood does.
    pub login: bool,
    /// A harmless question every radio of this kind answers.
    pub check: Vec<u8>,
    /// It stops transmitting by itself unless it is keyed again and again.
    pub hold: bool,
    /// Only listens.
    pub receiver: bool,
    /// Told once after connecting.
    pub begin: Vec<Vec<u8>>,
    /// With what a command begins that makes the radio transmit.
    pub transmits: Vec<Vec<u8>>,
    /// Names and codes.
    pub modes: Vec<(String, String)>,
    pub items: Vec<Item>,
    pub morse: Option<Morse>,
    pub scope: Option<Scope>,
    pub menu: Option<Menu>,
    pub sound: Option<RadioSound>,
    /// The codes of the modes in an answer, if they are not those of the command.
    pub heard_modes: Vec<(String, String)>,
    /// How long it wants to wait between two bytes, in milliseconds.
    pub gap: u64,
    /// It repeats a command and does it after it was told this.
    pub confirm: Vec<u8>,
    /// It repeats every command before it answers.
    pub echo: bool,
    /// With what its answer to a command begins that it has taken.
    pub accept: Vec<u8>,
    /// Told at the end, for example to give the knobs back.
    pub leave: Vec<Vec<u8>>,
    pub whole: Option<Whole>,
    /// No command keys it. That takes a cable or its own microphone.
    pub keyed_by_wire: bool,
}

/// The names that mean the same for every radio, with how they are shown.
const KNOWN: &[(&str, &str, &str, &str)] = &[
    ("a", "Frequency", "frequency", ""),
    ("b", "Second frequency", "frequency", ""),
    ("b_mode", "Mode of the second frequency", "choice", ""),
    ("sub", "Frequency of the sub band", "frequency", ""),
    ("mode", "Mode", "", ""),
    ("ptt", "Transmit", "switch", ""),
    ("split", "Split", "switch", ""),
    ("vfo", "VFO", "choice", ""),
    ("satellite", "Satellite mode", "switch", ""),
    ("dual_watch", "Dual watch", "switch", ""),
    ("sub_receiver", "Second receiver", "switch", ""),
    ("main_sub", "Band in use", "choice", ""),
    ("band", "Band", "choice", ""),
    ("s", "Signal", "meter", "dB"),
    ("busy", "Squelch open", "switch", ""),
    ("power_out", "Power out", "meter", "%"),
    ("swr", "SWR", "meter", ""),
    ("alc", "ALC", "meter", "%"),
    ("comp", "Compression", "meter", "dB"),
    ("volts", "Voltage", "meter", "V"),
    ("amps", "Current", "meter", "A"),
    ("af", "Volume", "level", "%"),
    ("rf", "RF gain", "level", "%"),
    ("squelch", "Squelch", "level", "%"),
    ("agc_time", "AGC time", "level", "s"),
    ("mic", "Microphone gain", "level", "%"),
    ("power", "Power", "level", "%"),
    ("speed", "Morse speed", "level", "wpm"),
    ("pitch", "Morse pitch", "level", "Hz"),
    ("compression", "Compressor level", "level", "%"),
    ("vox_gain", "VOX gain", "level", "%"),
    ("anti_vox", "Anti-VOX", "level", "%"),
    ("vox_delay", "VOX delay", "level", "ms"),
    ("break_in_delay", "Break-in delay", "level", "ms"),
    ("monitor_level", "Monitor level", "level", "%"),
    ("nr_level", "Noise reduction level", "level", ""),
    ("nb_level", "Noise blanker level", "level", ""),
    ("notch_hz", "Notch frequency", "level", "Hz"),
    ("contour_hz", "Contour frequency", "level", "Hz"),
    ("shift", "IF shift", "level", "Hz"),
    ("width", "Filter width", "level", "Hz"),
    ("low_cut", "Low cut", "level", "Hz"),
    ("high_cut", "High cut", "level", "Hz"),
    ("rit_offset", "RIT offset", "level", "Hz"),
    ("xit_offset", "XIT offset", "level", "Hz"),
    ("filter", "Filter", "choice", ""),
    ("roofing", "Roofing filter", "choice", ""),
    ("agc", "AGC", "choice", ""),
    ("preamp", "Preamplifier", "choice", ""),
    ("att", "Attenuator", "choice", ""),
    ("antenna", "Antenna", "choice", ""),
    ("nb", "Noise blanker", "switch", ""),
    ("nr", "Noise reduction", "switch", ""),
    ("digital_nr_type", "Noise reduction type", "choice", ""),
    ("notch", "Automatic notch", "switch", ""),
    ("manual_notch", "Manual notch", "switch", ""),
    ("beat_cancel", "Beat cancel", "switch", ""),
    ("contour", "Contour", "switch", ""),
    ("apf", "Audio peak filter", "switch", ""),
    ("twin_peak", "Twin peak filter", "switch", ""),
    ("compressor", "Compressor", "switch", ""),
    ("mic_equalizer", "Microphone equalizer", "switch", ""),
    ("monitor", "Monitor", "switch", ""),
    ("vox", "VOX", "switch", ""),
    ("break_in", "Break-in", "choice", ""),
    ("tuner", "Antenna tuner", "switch", ""),
    ("rit", "RIT", "switch", ""),
    ("xit", "XIT", "switch", ""),
    ("lock", "Lock", "switch", ""),
    ("data_mode", "Data mode", "switch", ""),
    ("fine_step", "Fine tuning", "switch", ""),
    ("tuning_step", "Tuning step", "choice", ""),
    ("tone", "Tone", "switch", ""),
    ("tone_hz", "Tone frequency", "choice", ""),
    ("tone_squelch", "Tone squelch", "switch", ""),
    ("tone_squelch_hz", "Tone squelch frequency", "choice", ""),
    ("dcs", "Digital code squelch", "switch", ""),
    ("dcs_code", "Digital code", "choice", ""),
    ("repeater_shift", "Repeater shift", "choice", ""),
    ("repeater_offset", "Repeater offset", "level", "Hz"),
    ("memory_mode", "Memory mode", "switch", ""),
    ("memory", "Memory channel", "level", ""),
    ("scan", "Scan", "choice", ""),
    ("scope_mode", "Spectrum mode", "choice", ""),
    ("scope_span", "Spectrum width", "choice", ""),
    ("scope_edge", "Spectrum edges", "choice", ""),
    ("scope_reference", "Spectrum reference level", "level", "dB"),
    ("scope_speed", "Spectrum speed", "choice", ""),
    ("scope_hold", "Hold the spectrum", "switch", ""),
    ("voice_memory", "Voice memory", "choice", ""),
    ("swap", "Swap the frequencies", "action", ""),
    ("equal", "Copy to the second frequency", "action", ""),
    ("band_up", "Next band", "action", ""),
    ("band_down", "Previous band", "action", ""),
    ("rit_clear", "Clear RIT", "action", ""),
    ("memory_up", "Next memory", "action", ""),
    ("memory_down", "Previous memory", "action", ""),
    ("to_memory", "Store in the memory", "action", ""),
    ("from_memory", "Copy the memory to the VFO", "action", ""),
    ("tune", "Tune the antenna", "action", ""),
    ("power_on", "Switch the radio on", "action", ""),
    ("power_off", "Switch the radio off", "action", ""),
];

/// The label and the kind of a name that means the same for every radio.
pub fn known(name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    KNOWN.iter().find(|k| k.0 == name).map(|k| (k.1, k.2, k.3))
}

/// With which mode a receiver hears the same as a radio in a mode of this name.
pub fn like(name: &str) -> Option<Mode> {
    let name = name.to_uppercase();
    let begins = |start: &str| name.starts_with(start);
    let ends = |end: &str| name.ends_with(end);
    Some(match name.as_str() {
        "PKTLSB" | "ECSSLSB" | "ECSS-L" | "DATA-L" | "DIGL" | "DIG-L" | "DATA-LSB" | "PSK-L" => {
            Mode::Lsb
        }
        "PKTUSB" | "ECSSUSB" | "ECSS-U" | "DATA-U" | "DIGU" | "DIG-U" | "DATA-USB" | "FT8"
        | "PSK-U" => Mode::Usb,
        "WFM" => Mode::Wfm,
        _ if begins("LSB") => Mode::Lsb,
        _ if begins("USB") => Mode::Usb,
        _ if begins("CW") => Mode::Cw,
        _ if begins("AM") || ends("-AM") || name == "PKTAM" || begins("SAM") => Mode::Am,
        _ if begins("FM") || begins("NFM") || begins("DATA-FM") || begins("PKTFM") => Mode::Fm,
        _ => return None,
    })
}

type Read<T> = Result<T, String>;

struct Reader<'a> {
    table: &'a Table,
    place: String,
    hex: bool,
}

impl<'a> Reader<'a> {
    fn wrong(&self, key: &str) -> String {
        format!("{}: \"{key}\" is not understood", self.place)
    }

    fn get<T>(&self, key: &str, read: impl Fn(&'a Value) -> Option<T>) -> Read<Option<T>> {
        self.table
            .get(key)
            .map(|v| read(v).ok_or_else(|| self.wrong(key)))
            .transpose()
    }

    fn text(&self, key: &str) -> Read<Option<&'a str>> {
        self.get(key, Value::as_str)
    }

    fn flag(&self, key: &str) -> Read<bool> {
        Ok(self.get(key, Value::as_bool)?.unwrap_or(false))
    }

    /// One text or a list of them.
    fn texts(&self, key: &str) -> Read<Vec<&'a str>> {
        let read = |v: &'a Value| match v {
            Value::String(text) => Some(vec![text.as_str()]),
            Value::Array(all) => all.iter().map(Value::as_str).collect(),
            _ => None,
        };
        Ok(self.get(key, read)?.unwrap_or_default())
    }

    fn patterns(&self, key: &str) -> Read<Vec<Pattern>> {
        self.texts(key)?
            .into_iter()
            .map(|t| Pattern::read(t, self.hex).map_err(|e| format!("{}: {e}", self.place)))
            .collect()
    }

    /// Commands without anything to fill in.
    fn bytes(&self, key: &str) -> Read<Vec<Vec<u8>>> {
        self.patterns(key)?
            .iter()
            .map(|p| p.write(&Content::default()).ok_or_else(|| self.wrong(key)))
            .collect()
    }

    fn only_known(&self, known: &[&str]) -> Read<()> {
        match self.table.keys().find(|k| !known.contains(&k.as_str())) {
            Some(key) => Err(self.wrong(key)),
            None => Ok(()),
        }
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_float().or(value.as_integer().map(|i| i as f64))
}

fn pairs<T>(value: &Value, read: impl Fn(&Value, &Value) -> Option<T>) -> Option<Vec<T>> {
    value
        .as_array()?
        .iter()
        .map(|p| match p.as_array()?.as_slice() {
            [a, b] => read(a, b),
            _ => None,
        })
        .collect()
}

fn points(value: &Value) -> Option<Vec<(f64, f64)>> {
    pairs(value, |a, b| Some((number(a)?, number(b)?)))
}

impl Item {
    /// `modes` are those of the radio, for an item that has the same choices.
    fn read(
        name: &str,
        table: &Table,
        place: &str,
        hex: bool,
        modes: &[(String, String)],
    ) -> Read<Self> {
        let r = Reader {
            table,
            place: format!("{place}, {name}"),
            hex,
        };
        r.only_known(&[
            "label",
            "kind",
            "unit",
            "step",
            "ask",
            "answer",
            "set",
            "on",
            "off",
            "on_data",
            "when",
            "sends",
            "codes",
            "options",
            "table",
            "range",
            "scale",
            "heard_scale",
            "above",
            "below",
            "back",
            "of",
            "by",
            "other_modes",
            "other_table",
            "with_mode",
            "toggle",
            "takes",
            "heard",
        ])?;
        let (label, kind, unit) = known(name).unwrap_or((name, "", ""));
        let label = r.text("label")?.unwrap_or(label);
        let kind = r.text("kind")?.unwrap_or(kind);
        let unit = r.text("unit")?.unwrap_or(unit);
        let table = r.get("table", points)?;
        let range = r.get("range", |v| match v.as_array()?.as_slice() {
            [low, high] => Some((number(low)?, number(high)?)),
            _ => None,
        })?;
        let table = table
            .or(range.map(|(low, high)| vec![(low, low), (high, high)]))
            .unwrap_or_default();
        let others = r.texts("other_modes")?;
        let other = r
            .get("other_table", points)?
            .map(|t| (others.iter().map(|m| m.to_string()).collect::<Vec<_>>(), t));
        let own = other.as_ref().map(|o| o.1.as_slice()).unwrap_or_default();
        if [&table, own]
            .iter()
            .any(|t| t.windows(2).any(|w| w[0].0 >= w[1].0))
        {
            return Err(r.wrong("table"));
        }
        let (low, high) = table
            .iter()
            .chain(own)
            .fold((f64::MAX, f64::MIN), |(l, h), t| (l.min(t.1), h.max(t.1)));
        let needs_table = || {
            if table.is_empty() {
                Err(r.wrong("table"))
            } else {
                Ok(())
            }
        };
        let mut codes = Vec::new();
        let mut heard = Vec::new();
        let kind = match kind {
            "frequency" => Kind::Frequency,
            "level" => {
                needs_table()?;
                Kind::Level {
                    low,
                    high,
                    step: r.get("step", number)?.unwrap_or(1.0),
                    unit: unit.into(),
                }
            }
            "meter" => {
                needs_table()?;
                Kind::Meter {
                    low,
                    high,
                    unit: unit.into(),
                }
            }
            "switch" => {
                let two = r.texts("codes")?;
                let (off, on) = match two.as_slice() {
                    [] if hex => ("00", "01"),
                    [] => ("0", "1"),
                    [off, on] => (*off, *on),
                    _ => return Err(r.wrong("codes")),
                };
                codes = vec![(off.into(), 0.0), (on.into(), 1.0)];
                Kind::Switch
            }
            "choice" => {
                let text = |v: &Value| v.as_str().map(str::to_string);
                let options = r
                    .get("options", |v| pairs(v, |a, b| Some((text(a)?, text(b)?))))?
                    .or_else(|| (name == "b_mode").then(|| modes.to_vec()))
                    .ok_or_else(|| r.wrong("options"))?;
                let mut labels: Vec<String> = Vec::new();
                for (label, code) in options {
                    let at = labels.iter().position(|l| *l == label).unwrap_or_else(|| {
                        labels.push(label);
                        labels.len() - 1
                    });
                    codes.push((code, at as f64));
                }
                for (label, code) in r
                    .get("heard", |v| pairs(v, |a, b| Some((text(a)?, text(b)?))))?
                    .unwrap_or_default()
                {
                    let at = labels.iter().position(|l| *l == label);
                    heard.push((code, at.ok_or_else(|| r.wrong("heard"))? as f64));
                }
                Kind::Choice(labels)
            }
            "action" => Kind::Action,
            // Has a place of its own.
            "" if name == "mode" => Kind::Action,
            _ => return Err(r.wrong("kind")),
        };
        let mut item = Self {
            control: Control {
                name: name.into(),
                label: label.into(),
                kind,
                settable: false,
            },
            ask: r.bytes("ask")?,
            answer: r.patterns("answer")?,
            set: r.patterns("set")?,
            on: r.bytes("on")?,
            off: r.bytes("off")?,
            on_data: r.bytes("on_data")?,
            when: match r.text("when")? {
                None => When::Always,
                Some("receiving") => When::Receiving,
                Some("sending") => When::Sending,
                Some(_) => return Err(r.wrong("when")),
            },
            sends: r.flag("sends")?,
            toggle: r.bytes("toggle")?,
            takes: r.text("takes")?.map(str::to_string),
            heard,
            in_whole: false,
            codes,
            table,
            scale: r.get("scale", number)?.unwrap_or(1.0),
            heard_scale: match r.get("heard_scale", number)? {
                Some(scale) => scale,
                None => r.get("scale", number)?.unwrap_or(1.0),
            },
            above: r.patterns("above")?,
            below: r.patterns("below")?,
            back: r.bytes("back")?,
            of: r.text("of")?.map(str::to_string).zip(r.get("by", number)?),
            other,
            with_mode: r.flag("with_mode")?,
        };
        if item.ask.len() != item.answer.len() {
            return Err(r.wrong("answer"));
        }
        item.control.settable = item.is_settable();
        Ok(item)
    }

    pub fn is_readable(&self) -> bool {
        !self.ask.is_empty()
    }

    pub fn is_settable(&self) -> bool {
        !self.set.is_empty()
            || (!self.on.is_empty() && !self.off.is_empty())
            || (!self.above.is_empty() && !self.below.is_empty())
            || self.of.is_some()
            || !self.toggle.is_empty()
            || self.in_whole
    }

    /// The same item as it is in this mode.
    pub fn in_mode(mut self, mode: &str) -> Self {
        if let Some((modes, table)) = &self.other
            && modes.iter().any(|m| mode.starts_with(m.as_str()))
        {
            self.table = table.clone();
        }
        self
    }

    /// The same item for setting it, with the code of the mode where the command wants it.
    pub fn with_mode(mut self, mode: &str) -> Self {
        if self.with_mode {
            for code in &mut self.codes {
                code.0 = format!("{mode} {}", code.0);
            }
        }
        self
    }

    /// What has to be told after setting it, whatever became of that.
    pub fn back(&self) -> &[Vec<u8>] {
        &self.back
    }

    /// The code of a choice or a switch with this value.
    pub fn code(&self, value: f64) -> Option<&str> {
        let code = self.codes.iter().find(|c| c.1 == value)?;
        Some(&code.0)
    }

    /// What the radio itself calls this number.
    pub fn raw(&self, value: f64) -> f64 {
        let there = match self.is_rising() {
            _ if self.table.is_empty() => value,
            true => between(&self.table, value, |t| (t.1, t.0)),
            false => {
                let turned: Vec<_> = self.table.iter().rev().copied().collect();
                between(&turned, value, |t| (t.1, t.0))
            }
        };
        there / self.scale
    }

    /// What an answer means.
    pub fn value(&self, found: &Content) -> Option<f64> {
        if let Some(raw) = found.number
            && self.codes.is_empty()
        {
            let raw = raw * self.heard_scale;
            return Some(if self.table.is_empty() {
                raw
            } else {
                between(&self.table, raw, |t| *t)
            });
        }
        let codes = match self.heard.is_empty() {
            true => &self.codes,
            false => &self.heard,
        };
        let code = codes.iter().find(|c| same_code(&c.0, &found.code));
        match (code, &self.control.kind) {
            (Some(code), _) => Some(code.1),
            // Everything that is not off is on, for example a noise blanker with two strengths.
            (None, Kind::Switch) if !found.code.is_empty() => Some(1.0),
            _ => None,
        }
    }

    /// The commands that give it this value.
    pub fn commands(&self, value: f64) -> Option<Vec<Vec<u8>>> {
        if !self.toggle.is_empty() {
            return Some(self.toggle.clone());
        }
        if self.set.is_empty() && self.control.kind == Kind::Switch {
            let commands = if value != 0.0 { &self.on } else { &self.off };
            return (!commands.is_empty()).then(|| commands.clone());
        }
        let content = match &self.control.kind {
            Kind::Switch | Kind::Choice(_) => {
                Content::code(&self.codes.iter().find(|c| c.1 == value)?.0)
            }
            _ => Content::number(self.raw(value)),
        };
        if !self.above.is_empty() {
            let raw = content.number?;
            let commands = if raw < 0.0 { &self.below } else { &self.above };
            let size = Content::number(raw.abs());
            return commands.iter().map(|p| p.write(&size)).collect();
        }
        self.fill(&content)
    }

    fn is_rising(&self) -> bool {
        self.table.first().map(|t| t.1) <= self.table.last().map(|t| t.1)
    }

    /// The commands with this content. A part that is left out in the code leaves out its command.
    pub fn fill(&self, content: &Content) -> Option<Vec<Vec<u8>>> {
        if self.set.len() <= 1 {
            return self.set.iter().map(|p| p.write(content)).collect();
        }
        let mut parts = content.code.iter();
        let mut commands = Vec::new();
        for pattern in &self.set {
            let own = Content {
                code: match pattern.has_code() {
                    true => parts.next().cloned().into_iter().collect(),
                    false => Vec::new(),
                },
                ..content.clone()
            };
            if own.code.first().is_some_and(|c| c == "-") {
                continue;
            }
            commands.push(pattern.write(&own)?);
        }
        Some(commands)
    }
}

/// Goes along the straight lines between the points of a table, which rises.
fn between(table: &[(f64, f64)], at: f64, turn: impl Fn(&(f64, f64)) -> (f64, f64)) -> f64 {
    let points: Vec<(f64, f64)> = table.iter().map(turn).collect();
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return at;
    };
    if at <= first.0 {
        return first.1;
    }
    points
        .windows(2)
        .find(|w| at <= w[1].0)
        .map_or(last.1, |w| {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            if x1 == x0 {
                y0
            } else {
                y0 + (at - x0) / (x1 - x0) * (y1 - y0)
            }
        })
}

/// Puts the content of one file over that of another.
fn merge(base: &mut Table, over: Table) {
    for (key, value) in over {
        match (base.get_mut(&key), value) {
            // Modes and items are added one by one, everything else is replaced.
            (Some(Value::Table(old)), Value::Table(new)) => merge(old, new),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

pub(crate) type Files = BTreeMap<String, String>;

/// The content of a file together with the family it belongs to.
fn whole(id: &str, files: &Files, depth: usize) -> Read<Table> {
    let text = files.get(id).ok_or(format!("There is no radio \"{id}\""))?;
    let mut table: Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("{id}: {}", e.message()))?;
    let Some(base) = table.remove("base") else {
        return Ok(table);
    };
    let base = base
        .as_str()
        .ok_or(format!("{id}: \"base\" is not understood"))?;
    if depth > 4 {
        return Err(format!("{id}: \"base\" goes round in a circle"));
    }
    let without = match table.remove("without") {
        None => Vec::new(),
        Some(Value::Array(all)) => all,
        Some(_) => return Err(format!("{id}: \"without\" is not understood")),
    };
    let mut whole = whole(base, files, depth + 1)?;
    // Belongs to the family alone.
    whole.remove("family");
    whole.remove("answers");
    if let Some(Value::Table(items)) = whole.get_mut("item") {
        for name in &without {
            items.remove(name.as_str().unwrap_or_default());
        }
    }
    if let Some(Value::Boolean(true)) = table.remove("only_these_modes") {
        whole.remove("modes");
        whole.remove("heard_modes");
    }
    for name in without {
        if matches!(name.as_str(), Some("morse" | "scope" | "menu" | "sound")) {
            whole.remove(name.as_str().unwrap_or_default());
        }
    }
    merge(&mut whole, table);
    Ok(whole)
}

impl Definition {
    pub(crate) fn read(id: &str, files: &Files) -> Read<Self> {
        let table = whole(id, files, 0)?;
        let mut r = Reader {
            table: &table,
            place: id.into(),
            hex: false,
        };
        r.only_known(&[
            "name",
            "maker",
            "protocol",
            "family",
            "answers",
            "end",
            "refuse",
            "address",
            "baud",
            "two_stop_bits",
            "flow",
            "ready",
            "dtr",
            "pause",
            "wake",
            "step",
            "port",
            "login",
            "check",
            "hold",
            "receiver",
            "begin",
            "transmits",
            "modes",
            "item",
            "morse",
            "scope",
            "menu",
            "sound",
            "heard_modes",
            "gap",
            "confirm",
            "echo",
            "accept",
            "leave",
            "whole",
            "keyed_by_wire",
        ])?;
        let protocol = match r.text("protocol")? {
            Some("civ") => Protocol::Civ,
            Some("text") => Protocol::Text,
            Some("five") => Protocol::Five,
            Some("nothing") => Protocol::Nothing,
            _ => return Err(r.wrong("protocol")),
        };
        r.hex = matches!(protocol, Protocol::Civ | Protocol::Five);
        let mut modes = Vec::new();
        if let Some(all) = r.get("modes", Value::as_table)? {
            for (name, code) in all {
                let code = code.as_str().ok_or_else(|| r.wrong("modes"))?;
                modes.push((name.clone(), code.to_string()));
            }
        }
        let mut heard_modes = Vec::new();
        for (name, code) in r.get("heard_modes", Value::as_table)?.into_iter().flatten() {
            let code = code.as_str().ok_or_else(|| r.wrong("heard_modes"))?;
            heard_modes.push((name.clone(), code.to_string()));
        }
        let mut items = Vec::new();
        if let Some(all) = r.get("item", Value::as_table)? {
            for (name, table) in all {
                let table = table.as_table().ok_or_else(|| r.wrong(name))?;
                items.push(Item::read(name, table, id, r.hex, &modes)?);
            }
        }
        // The known ones in their usual order, then those of the radio itself.
        items.sort_by_key(|i| {
            let place = KNOWN.iter().position(|k| k.0 == i.control.name);
            place.unwrap_or(KNOWN.len())
        });
        let part = |key: &str, known: &[&str]| -> Read<Option<Reader<'_>>> {
            let Some(table) = r.get(key, Value::as_table)? else {
                return Ok(None);
            };
            let part = Reader {
                table,
                place: format!("{id}, {key}"),
                hex: r.hex,
            };
            part.only_known(known)?;
            Ok(Some(part))
        };
        let morse = match part("morse", &["send", "size", "ask", "answer", "stop"])? {
            None => None,
            Some(m) => Some(Morse {
                send: m.patterns("send")?.pop().ok_or_else(|| m.wrong("send"))?,
                size: m
                    .get("size", Value::as_integer)?
                    .filter(|s| (1..=200).contains(s))
                    .ok_or_else(|| m.wrong("size"))? as usize,
                room: m.bytes("ask")?.pop().zip(m.patterns("answer")?.pop()),
                stop: m.bytes("stop")?,
            }),
        };
        let scope = match part(
            "scope",
            &[
                "highest",
                "range",
                "on",
                "off",
                "on_serial",
                "off_serial",
                "sub",
            ],
        )? {
            None => None,
            Some(s) => Some(Scope {
                highest: s.get("highest", number)?.unwrap_or(160.0),
                range: s.get("range", number)?.unwrap_or(80.0),
                on: s.bytes("on")?,
                off: s.bytes("off")?,
                on_serial: s.bytes("on_serial")?,
                off_serial: s.bytes("off_serial")?,
                sub: s.flag("sub")?,
            }),
        };
        let menu = match part("menu", &["ask", "answer", "set", "list"])? {
            None => None,
            Some(m) => {
                let one = |key: &str| m.patterns(key)?.pop().ok_or_else(|| m.wrong(key));
                Some(Menu {
                    ask: one("ask")?,
                    answer: one("answer")?,
                    set: one("set")?,
                    list: m.text("list")?.map(str::to_string),
                })
            }
        };
        let sound = match part(
            "sound",
            &[
                "on",
                "off",
                "begins",
                "rates",
                "key",
                "release",
                "send_rate",
            ],
        )? {
            None => None,
            Some(s) => {
                let one = |key: &str| {
                    let bytes = s.bytes(key)?.pop().filter(|b| !b.is_empty());
                    bytes.ok_or_else(|| s.wrong(key))
                };
                let rates = s.get("rates", |v| v.as_array()?.iter().map(number).collect())?;
                let is_possible = |all: &Vec<f64>| {
                    !all.is_empty() && all.iter().all(|r| (1e3..=48e3).contains(r))
                };
                Some(RadioSound {
                    on: s.bytes("on")?,
                    off: s.bytes("off")?,
                    begins: one("begins")?,
                    rates: rates.filter(is_possible).ok_or_else(|| s.wrong("rates"))?,
                    key: one("key")?,
                    release: one("release")?,
                    send_rate: s
                        .get("send_rate", |v| u32::try_from(v.as_integer()?).ok())?
                        .filter(|r| (1_000..=48_000).contains(r))
                        .ok_or_else(|| s.wrong("send_rate"))?,
                })
            }
        };
        let time = |key: &str, usual: u64| {
            r.get(key, |v| {
                u64::try_from(v.as_integer()?).ok().filter(|t| *t <= 5000)
            })
            .map(|t| t.unwrap_or(usual))
        };
        let whole = match part("whole", &["set", "parts"])? {
            None => None,
            Some(w) => {
                let text = |v: &Value| v.as_str().map(str::to_string);
                Some(Whole {
                    set: w.patterns("set")?.pop().ok_or_else(|| w.wrong("set"))?,
                    parts: w
                        .get("parts", |v| pairs(v, |a, b| Some((text(a)?, text(b)?))))?
                        .ok_or_else(|| w.wrong("parts"))?,
                })
            }
        };
        for item in &mut items {
            let name = &item.control.name;
            if let Some(whole) = &whole
                && (name == "a" || whole.parts.iter().any(|p| p.0 == *name))
            {
                item.in_whole = true;
                item.control.settable = true;
            }
        }
        let one_byte = |key: &str| {
            r.get(key, |v| u8::try_from(v.as_integer()?).ok())
                .map(|b| b.unwrap_or(0))
        };
        Ok(Self {
            id: id.into(),
            name: r.text("name")?.ok_or_else(|| r.wrong("name"))?.into(),
            maker: r.text("maker")?.unwrap_or_default().into(),
            protocol,
            family: r.flag("family")?,
            answers: r.bytes("answers")?.pop(),
            end: r
                .text("end")?
                .and_then(|e| e.bytes().next())
                .unwrap_or(b';'),
            refuse: r.bytes("refuse")?,
            address: one_byte("address")?,
            baud: r
                .get("baud", |v| {
                    v.as_array()?
                        .iter()
                        .map(|b| u32::try_from(b.as_integer()?).ok())
                        .collect()
                })?
                .unwrap_or_default(),
            two_stop_bits: r.flag("two_stop_bits")?,
            flow: r.flag("flow")?,
            ready: r.flag("ready")?,
            dtr: r.flag("dtr")?,
            pause: time("pause", 0)?,
            wake: time("wake", 1200)?,
            step: r.get("step", number)?.filter(|s| *s > 0.0).unwrap_or(1.0),
            port: r.get("port", |v| u16::try_from(v.as_integer()?).ok())?,
            login: r.flag("login")?,
            check: r.bytes("check")?.pop().unwrap_or_default(),
            hold: r.flag("hold")?,
            receiver: r.flag("receiver")?,
            begin: r.bytes("begin")?,
            transmits: r.bytes("transmits")?,
            modes,
            items,
            morse,
            scope,
            menu,
            sound,
            heard_modes,
            gap: r
                .get("gap", |v| u64::try_from(v.as_integer()?).ok())?
                .unwrap_or(0)
                .min(200),
            confirm: r.bytes("confirm")?.pop().unwrap_or_default(),
            echo: r.flag("echo")?,
            accept: r.bytes("accept")?.pop().unwrap_or_default(),
            leave: r.bytes("leave")?,
            whole,
            keyed_by_wire: r.flag("keyed_by_wire")?,
        })
    }

    pub fn item(&self, name: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.control.name == name)
    }

    /// Maker and model.
    pub fn title(&self) -> String {
        format!("{} {}", self.maker, self.name).trim().to_string()
    }

    /// What can be changed or read beside frequency, mode and the key, in a fixed order.
    pub fn controls(&self) -> Vec<Control> {
        self.items
            .iter()
            .filter(|i| !matches!(i.control.name.as_str(), "a" | "mode" | "ptt"))
            .map(|i| i.control.clone())
            .collect()
    }

    /// The code of a mode by its name, or of the first one that sounds the same.
    pub fn mode(&self, name: &str) -> Option<&(String, String)> {
        let same = |m: &&(String, String)| m.0.eq_ignore_ascii_case(name);
        self.modes.iter().find(same).or_else(|| {
            let wanted = like(name)?;
            // The plain one, such as USB and not USB-D, and CW on its usual side.
            let mut all: Vec<_> = self
                .modes
                .iter()
                .filter(|m| like(&m.0) == Some(wanted))
                .collect();
            all.sort_by_key(|m| (m.0.len(), m.0.ends_with("-L")));
            all.first().copied()
        })
    }
}

// The paths count from the folder of the list.
macro_rules! files {
    ($($id:literal)*) => {
        &[$(($id, include_str!(concat!($id, ".toml")))),*]
    };
}

include!("radios/list.rs");

pub(crate) fn built_in() -> Files {
    FILES
        .iter()
        .map(|(id, text)| (id.to_string(), text.to_string()))
        .collect()
}

fn read_all(files: &Files, mine: impl Fn(&str) -> bool) -> (Vec<Arc<Definition>>, Vec<String>) {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for id in files.keys().filter(|id| mine(id)) {
        match Definition::read(id, files) {
            Ok(definition) => good.push(Arc::new(definition)),
            Err(e) => bad.push(e),
        }
    }
    good.sort_by_key(|d| (d.maker.to_lowercase(), !d.family, d.name.clone()));
    (good, bad)
}

/// All radios that come with the program, by maker.
pub fn definitions() -> &'static [Arc<Definition>] {
    static ALL: OnceLock<Vec<Arc<Definition>>> = OnceLock::new();
    ALL.get_or_init(|| read_all(&built_in(), |_| true).0)
}

/// The radios in the files of a folder, and what is wrong with the files that cannot be used. They may be based on the
/// ones that come with the program, and one with the same file name takes its place.
pub fn definitions_in(folder: &Path) -> (Vec<Arc<Definition>>, Vec<String>) {
    let mut files = built_in();
    let mut own = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let id = path.file_stem().and_then(|s| s.to_str());
        if let (Some(id), Some("toml")) = (id, path.extension().and_then(|e| e.to_str())) {
            files.insert(
                id.into(),
                std::fs::read_to_string(&path).unwrap_or_default(),
            );
            own.push(id.to_string());
        }
    }
    read_all(&files, |id| own.iter().any(|o| o == id))
}

/// One of the radios that come with the program, by the name of its file.
pub fn definition(id: &str) -> Option<Arc<Definition>> {
    definitions().iter().find(|d| d.id == id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_can_be_read() {
        let (good, bad) = read_all(&built_in(), |_| true);
        assert_eq!(bad, Vec::<String>::new());
        assert_eq!(good.len(), FILES.len());
        // The list and the folder say the same.
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/radios");
        let mut there: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .filter_map(|e| Some(e.ok()?.file_name().to_str()?.strip_suffix(".toml")?.into()))
            .collect();
        there.sort();
        let mut listed: Vec<&str> = FILES.iter().map(|f| f.0).collect();
        listed.sort();
        assert_eq!(there, listed);
    }

    #[test]
    fn every_radio_has_what_it_needs() {
        for d in definitions() {
            let id = &d.id;
            if d.protocol == Protocol::Nothing {
                continue;
            }
            assert!(
                !d.maker.is_empty() && !d.check.is_empty() && !d.baud.is_empty(),
                "{id}"
            );
            for name in ["a", "mode"] {
                assert!(d.item(name).is_some(), "{id} has no {name}");
            }
            let cannot_be_keyed = d.receiver || d.keyed_by_wire;
            assert_eq!(d.item("ptt").is_none(), cannot_be_keyed, "{id}");
            for mode in ["LSB", "USB", "CW", "AM", "FM"] {
                // Handhelds and radios for the car have FM, some also AM and a digital mode.
                let vhf_only = d.modes.iter().all(|m| like(&m.0) == Some(Mode::Fm))
                    || id.starts_with("icom-id-") && !matches!(mode, "AM" | "FM");
                // Not every radio for the high bands hears AM, and not every one for shortwave knows FM.
                let is_left_out = vhf_only
                    || matches!(
                        (id.as_str(), mode),
                        (
                            "yaesu-ft-736r" | "ten-tec-omni-vi" | "ten-tec-omni-vi-plus",
                            "AM"
                        ) | ("icom-ic-f8101" | "ten-tec-argonaut-vi", "FM")
                    );
                assert!(is_left_out || d.mode(mode).is_some(), "{id} has no {mode}");
            }
            assert!(
                !d.transmits.is_empty() || cannot_be_keyed,
                "{id} does not say what transmits"
            );
            // Whatever keys it is known to do so, or raw commands could.
            let Some(ptt) = d.item("ptt") else {
                continue;
            };
            let keys = [&ptt.on, &ptt.on_data].into_iter().flatten().cloned();
            for command in keys.chain(ptt.commands(1.0).into_iter().flatten()) {
                let known = match d.protocol {
                    Protocol::Five => d.transmits.iter().any(|t| command.ends_with(t)),
                    _ => d.transmits.iter().any(|t| command.starts_with(t)),
                };
                assert!(known, "{id}: {command:x?}");
            }
            assert!(ptt.commands(0.0).is_some(), "{id} cannot be unkeyed");
        }
    }

    /// Everything that can be set and read again has to mean the same both ways.
    #[test]
    fn values_come_back_as_they_went() {
        for d in definitions() {
            for item in &d.items {
                let name = format!("{} of {}", item.control.name, d.id);
                let values: Vec<f64> = match &item.control.kind {
                    Kind::Frequency => vec![7_100_000.0, 14_074_000.0, 28_500_000.0],
                    Kind::Level { low, high, .. } => vec![*low, *high, (low + high) / 2.0],
                    Kind::Switch => vec![0.0, 1.0],
                    Kind::Choice(all) => (0..all.len()).map(|i| i as f64).collect(),
                    Kind::Meter { .. } => continue,
                    Kind::Action => {
                        if let Some((other, _)) = &item.of {
                            assert!(d.item(other).is_some_and(Item::is_settable), "{name}");
                        } else if let Some(other) = &item.takes {
                            let number = d.item(other).unwrap().raw(2.0);
                            let filled = item.fill(&Content::number(number));
                            assert!(filled.is_some_and(|c| !c.is_empty()), "{name}");
                        } else if item.control.name != "mode" {
                            assert!(
                                item.fill(&Content::default())
                                    .is_some_and(|c| !c.is_empty()),
                                "{name}"
                            );
                        }
                        continue;
                    }
                };
                if !item.is_settable() {
                    assert!(item.is_readable(), "{name}");
                    continue;
                }
                let mode = d.modes.first().map(|m| m.1.as_str());
                let item = &item.clone().with_mode(mode.unwrap_or_default());
                // Alone it is not a whole command.
                if item.in_whole {
                    continue;
                }
                for value in values {
                    let commands = item.commands(value);
                    assert!(
                        commands.is_some_and(|c| !c.is_empty()),
                        "{name} cannot be {value}"
                    );
                    if item.answer.len() != 1 || !matches!(item.control.kind, Kind::Level { .. }) {
                        continue;
                    }
                    // Only in some modes it goes that far.
                    let most = item.table.iter().map(|t| t.1).fold(f64::MIN, f64::max);
                    let value = if item.other.is_some() {
                        value.min(most)
                    } else {
                        value
                    };
                    // The number the radio would keep.
                    let raw = item.raw(value).round() * item.scale / item.heard_scale;
                    let there = item.value(&Content::number(raw)).unwrap();
                    let Kind::Level { low, high, .. } = item.control.kind else {
                        unreachable!()
                    };
                    assert!(
                        (there - value).abs() <= (high - low) / 9.0,
                        "{name}: {value} became {there}"
                    );
                }
            }
            for (mode, code) in &d.modes {
                let content = Content::code(code);
                assert!(
                    d.item("mode").unwrap().fill(&content).is_some(),
                    "{mode} of {}",
                    d.id
                );
            }
        }
    }

    #[test]
    fn a_file_of_ones_own_changes_only_what_it_says() {
        let folder =
            std::env::temp_dir().join(format!("perfect-sdr-radios-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write(
            "mine.toml",
            "base = \"icom-ic-7300\"\nname = \"Mine\"\naddress = 0x42\nwithout = [\"vox\"]\n\
             [item.beep]\nkind = \"level\"\nlabel = \"Beep\"\nrange = [0, 255]\nset = \"1A 05 00 23 {b:2}\"\n",
        );
        write(
            "broken.toml",
            "base = \"icom\"\nname = \"Broken\"\n[item.nb]\nask = \"0X\"\n",
        );
        write(
            "unknown.toml",
            "base = \"nothing-like-it\"\nname = \"Unknown\"\n",
        );
        write("notes.txt", "not a radio");
        let (good, bad) = definitions_in(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(good.len(), 1);
        let (mine, model) = (&good[0], definition("icom-ic-7300").unwrap());
        assert_eq!((mine.address, mine.title()), (0x42, "Icom Mine".into()));
        assert_eq!(mine.items.len(), model.items.len());
        assert!(mine.item("vox").is_none() && model.item("vox").is_some());
        let beep = mine.item("beep").unwrap().commands(255.0).unwrap();
        assert_eq!(beep, [[0x1a, 5, 0, 0x23, 2, 0x55]]);
        assert_eq!(bad.len(), 2, "{bad:?}");
    }

    #[test]
    fn tables_go_both_ways() {
        let table = [(0.0, 1.0), (48.0, 1.5), (80.0, 2.0)];
        assert_eq!(between(&table, 48.0, |t| *t), 1.5);
        assert_eq!(between(&table, 64.0, |t| *t), 1.75);
        assert_eq!(between(&table, 500.0, |t| *t), 2.0);
        assert_eq!(between(&table, 1.75, |t| (t.1, t.0)), 64.0);
    }

    #[test]
    fn modes_are_found_by_what_they_sound_like() {
        for (name, mode) in [
            ("USB-D", Some(Mode::Usb)),
            ("CW-R", Some(Mode::Cw)),
            ("DATA-FM-N", Some(Mode::Fm)),
            ("AM-N", Some(Mode::Am)),
            ("WFM", Some(Mode::Wfm)),
            ("RTTY", None),
        ] {
            assert_eq!(like(name), mode, "{name}");
        }
        let radio = definition("yaesu-ftdx10").unwrap();
        assert_eq!(radio.mode("CW").unwrap().0, "CW-U");
        assert_eq!(radio.mode("usb").unwrap().0, "USB");
        assert_eq!(radio.mode("DATA-U").unwrap().0, "DATA-U");
        assert!(radio.mode("WFM").is_none());
    }
}
