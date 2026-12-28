// SPDX-License-Identifier: MPL-2.0

//! What stands beside the radio: antenna tuners, amplifiers and antenna switches, on a serial port or in the network.
//!
//! What such a device understands is read from a file in `shack/`, so a new one needs no code; `shack/README.md` explains
//! how to write one.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use toml::{Table, Value};

use crate::wire::{Serial, Setting, Tcp, Wire};
use crate::{Connection, Error, Result, host_and_port, lost};

/// Time between two rounds of questions, and until a lost connection is tried again.
const POLL: Duration = Duration::from_millis(400);
const PAUSE: Duration = Duration::from_secs(3);
/// So long an answer is waited for, and so many questions in a row may stay without one.
const PATIENCE: Duration = Duration::from_millis(700);
const SILENT: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Tuner,
    Amplifier,
    Switch,
}

/// The names that mean the same for every device.
const LABELS: &[(&str, &str)] = &[
    ("operate", "State"),
    ("power", "Power"),
    ("swr", "SWR"),
    ("temperature", "Temperature"),
    ("volts", "Voltage"),
    ("amps", "Current"),
    ("fault", "Fault"),
    ("band", "Band"),
    ("antenna", "Antenna"),
    ("tuning", "Tuning"),
];
const DEEDS: &[(&str, &str)] = &[
    ("operate", "Operate"),
    ("standby", "Standby"),
    ("tune", "Tune"),
    ("antenna", "Antenna"),
    ("band", "Band"),
    ("frequency", "Frequency"),
];

/// One name in an answer.
#[derive(Clone, PartialEq, Debug)]
enum Piece {
    Fixed(String),
    /// Up to the next piece, or so many signs. Without a name it does not matter.
    Part(String, Option<usize>),
}

/// Some bytes in a frame.
#[derive(Clone, PartialEq, Debug)]
struct Bytes {
    name: String,
    at: usize,
    size: usize,
    shift: u32,
    mask: u64,
}

#[derive(Clone, PartialEq, Debug)]
enum Answer {
    Text(Vec<Piece>),
    Bytes(Vec<Bytes>),
}

#[derive(Clone, PartialEq, Debug)]
struct Question {
    ask: String,
    answer: Answer,
}

/// How a value is shown.
#[derive(Clone, PartialEq, Debug, Default)]
struct Shown {
    label: String,
    unit: String,
    scale: Option<f64>,
    options: Vec<(String, String)>,
    none: Option<String>,
    only: Option<String>,
    except: Option<String>,
}

/// Something a device can do.
#[derive(Clone, PartialEq, Debug)]
pub struct Action {
    pub name: String,
    pub label: String,
    /// Codes and words, if something has to be chosen.
    pub choices: Vec<(String, String)>,
    /// It can make a signal go out, or needs one.
    pub transmits: bool,
    send: Vec<String>,
    bands: BTreeMap<String, String>,
    answer: Option<Answer>,
    wait: Duration,
}

impl Action {
    /// Whether it is told where the radio is, and is no button.
    pub fn is_told(&self) -> bool {
        matches!(self.name.as_str(), "band" | "frequency")
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Device {
    /// The name of its file.
    pub id: String,
    pub maker: String,
    pub name: String,
    pub manual: String,
    pub sort: Sort,
    pub baud: Vec<u32>,
    pub port: Option<u16>,
    pub actions: Vec<Action>,
    is_framed: bool,
    wake: String,
    pause: Duration,
    questions: Vec<Question>,
    values: Vec<(String, Shown)>,
}

type Read<T> = std::result::Result<T, String>;

/// The part of a file that is read, with its name for the message.
struct Part<'a>(&'a Table, String);

impl<'a> Part<'a> {
    fn wrong(&self, key: &str) -> String {
        format!("{}: \"{key}\" is not understood", self.1)
    }

    fn get<T>(&self, key: &str, read: impl Fn(&'a Value) -> Option<T>) -> Read<Option<T>> {
        let value = self.0.get(key);
        value
            .map(|v| read(v).ok_or_else(|| self.wrong(key)))
            .transpose()
    }

    fn text(&self, key: &str) -> Read<String> {
        let text = self.get(key, |v| v.as_str().map(str::to_string))?;
        Ok(text.unwrap_or_default())
    }

    fn pairs(&self, key: &str) -> Read<Vec<(String, String)>> {
        let pair = |v: &Value| match v.as_array()?.as_slice() {
            [a, b] => Some((a.as_str()?.to_string(), b.as_str()?.to_string())),
            _ => None,
        };
        let all = self.get(key, |v| v.as_array()?.iter().map(pair).collect())?;
        Ok(all.unwrap_or_default())
    }

    fn only_known(&self, known: &[&str]) -> Read<()> {
        match self.0.keys().find(|k| !known.contains(&k.as_str())) {
            Some(key) => Err(self.wrong(key)),
            None => Ok(()),
        }
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_float().or(value.as_integer().map(|i| i as f64))
}

fn pieces(text: &str) -> Option<Vec<Piece>> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some((plain, after)) = rest.split_once('{') {
        if !plain.is_empty() {
            pieces.push(Piece::Fixed(plain.into()));
        }
        let (inner, after) = after.split_once('}')?;
        let (name, length) = match inner.split_once(':') {
            Some((name, length)) => (name, Some(length.parse().ok()?)),
            None => (inner, None),
        };
        pieces.push(Piece::Part(name.into(), length));
        rest = after;
    }
    if !rest.is_empty() {
        pieces.push(Piece::Fixed(rest.into()));
    }
    // Nobody could tell where the first of two parts ends, or one at the end.
    let open = |p: &Piece| matches!(p, Piece::Part(_, None));
    let is_open = pieces
        .windows(2)
        .any(|w| open(&w[0]) && matches!(w[1], Piece::Part(..)))
        || pieces.last().is_some_and(open);
    (!pieces.is_empty() && !is_open).then_some(pieces)
}

/// Finds the pieces somewhere in what was heard.
fn find(pieces: &[Piece], heard: &str) -> Option<Vec<(String, String)>> {
    let starts = match pieces.first()? {
        Piece::Fixed(first) => heard.match_indices(first.as_str()).map(|m| m.0).collect(),
        Piece::Part(..) => vec![0],
    };
    // The last answer is the newest one.
    starts.into_iter().rev().find_map(|start: usize| {
        let mut rest = heard.get(start..)?;
        let mut found = Vec::new();
        let mut pieces = pieces.iter().peekable();
        while let Some(piece) = pieces.next() {
            match piece {
                Piece::Fixed(text) => rest = rest.strip_prefix(text.as_str())?,
                Piece::Part(name, length) => {
                    let end = match (length, pieces.peek()) {
                        (Some(length), _) => rest
                            .char_indices()
                            .map(|c| c.0)
                            .chain([rest.len()])
                            .nth(*length)?,
                        (None, Some(Piece::Fixed(next))) => rest.find(next.as_str())?,
                        _ => return None,
                    };
                    let (part, after) = rest.split_at(end);
                    if name != "_" {
                        found.push((name.clone(), part.trim().to_string()));
                    }
                    rest = after;
                }
            }
        }
        Some(found)
    })
}

impl Device {
    fn read(id: &str, text: &str) -> Read<Self> {
        let table: Table = text
            .parse()
            .map_err(|e: toml::de::Error| format!("{id}: {}", e.message()))?;
        let all = Part(&table, id.into());
        all.only_known(&[
            "maker", "name", "manual", "kind", "baud", "port", "frame", "wake", "pause", "read",
            "value", "action",
        ])?;
        let sort = match all.text("kind")?.as_str() {
            "tuner" => Sort::Tuner,
            "amplifier" => Sort::Amplifier,
            "switch" => Sort::Switch,
            _ => return Err(all.wrong("kind")),
        };
        let is_framed = match all.text("frame")?.as_str() {
            "" => false,
            "spe" => true,
            _ => return Err(all.wrong("frame")),
        };
        // Everything that is sent in a frame has to be bytes.
        let sendable = |part: &Part, key: &str, text: &str| match is_framed && bytes(text).is_none()
        {
            true => Err(part.wrong(key)),
            false => Ok(()),
        };
        let mut questions = Vec::new();
        let list = all.get("read", |v| v.as_array().cloned())?;
        for (i, question) in list.unwrap_or_default().iter().enumerate() {
            let table = question.as_table().ok_or_else(|| all.wrong("read"))?;
            let part = Part(table, format!("{id}, read {}", i + 1));
            part.only_known(&["ask", "answer", "bytes"])?;
            let ask = part.text("ask")?;
            if ask.is_empty() {
                return Err(part.wrong("ask"));
            }
            sendable(&part, "ask", &ask)?;
            let answer = match is_framed {
                false => {
                    let answer = pieces(&part.text("answer")?);
                    Answer::Text(answer.ok_or_else(|| part.wrong("answer"))?)
                }
                true => {
                    let one = |v: &Value| {
                        let table = v.as_table()?;
                        let whole = |key: &str, usual: i64| match table.get(key) {
                            Some(v) => v.as_integer().filter(|n| (0..=0xffff_ffff).contains(n)),
                            None => Some(usual),
                        };
                        Some(Bytes {
                            name: table.get("name")?.as_str()?.into(),
                            at: table.get("at").and_then(|_| whole("at", 0))? as usize,
                            size: whole("size", 1).filter(|s| (1..=4).contains(s))? as usize,
                            shift: whole("shift", 0).filter(|s| *s < 32)? as u32,
                            mask: whole("mask", 0xffff_ffff)? as u64,
                        })
                    };
                    let all = part.get("bytes", |v| v.as_array()?.iter().map(one).collect())?;
                    Answer::Bytes(all.ok_or_else(|| part.wrong("bytes"))?)
                }
            };
            questions.push(Question { ask, answer });
        }
        let mut values = Vec::new();
        let list = all.get("value", Value::as_table)?;
        for (name, table) in list.into_iter().flatten() {
            let table = table.as_table().ok_or_else(|| all.wrong(name))?;
            let part = Part(table, format!("{id}, {name}"));
            part.only_known(&[
                "label", "unit", "scale", "options", "none", "only", "except",
            ])?;
            let usual = LABELS.iter().find(|l| l.0 == name).map_or("", |l| l.1);
            let label = part.text("label")?;
            let label = if label.is_empty() {
                usual.into()
            } else {
                label
            };
            if label.is_empty() {
                return Err(part.wrong("label"));
            }
            let some = |text: String| Some(text).filter(|t| !t.is_empty());
            let shown = Shown {
                label,
                unit: part.text("unit")?,
                scale: part.get("scale", number)?,
                options: part.pairs("options")?,
                none: some(part.text("none")?),
                only: some(part.text("only")?),
                except: some(part.text("except")?),
            };
            values.push((name.clone(), shown));
        }
        let mut actions = Vec::new();
        let list = all.get("action", Value::as_table)?;
        for (name, table) in list.into_iter().flatten() {
            let table = table.as_table().ok_or_else(|| all.wrong(name))?;
            let part = Part(table, format!("{id}, {name}"));
            part.only_known(&[
                "label",
                "send",
                "choices",
                "bands",
                "answer",
                "wait",
                "transmits",
            ])?;
            let usual = DEEDS.iter().find(|l| l.0 == name).map_or("", |l| l.1);
            let label = part.text("label")?;
            let send = part.get("send", |v| match v {
                Value::String(text) => Some(vec![text.clone()]),
                Value::Array(all) => all.iter().map(|v| v.as_str().map(str::to_string)).collect(),
                _ => None,
            })?;
            let send = send.filter(|s| !s.is_empty());
            let send = send.ok_or_else(|| part.wrong("send"))?;
            for text in &send {
                sendable(&part, "send", text)?;
            }
            let bands = part.get("bands", |v| {
                let all = v.as_table()?.iter();
                all.map(|(band, code)| Some((band.clone(), code.as_str()?.to_string())))
                    .collect()
            })?;
            let answer = match part.text("answer")? {
                text if text.is_empty() => None,
                text => Some(Answer::Text(
                    pieces(&text).ok_or_else(|| part.wrong("answer"))?,
                )),
            };
            let action = Action {
                name: name.clone(),
                label: if label.is_empty() {
                    usual.into()
                } else {
                    label
                },
                choices: part.pairs("choices")?,
                transmits: part.get("transmits", Value::as_bool)?.unwrap_or(false),
                send,
                bands: bands.unwrap_or_default(),
                answer,
                wait: Duration::from_secs_f64(
                    part.get("wait", |v| number(v).filter(|s| (0.0..=120.0).contains(s)))?
                        .unwrap_or(1.0),
                ),
            };
            if action.label.is_empty() {
                return Err(part.wrong("label"));
            }
            actions.push(action);
        }
        // In the order of the file, so that what is used most comes first.
        let place = |name: &str, kind: &str| text.find(&format!("[{kind}.{name}]"));
        actions.sort_by_key(|a| place(&a.name, "action"));
        values.sort_by_key(|v| place(&v.0, "value"));
        let name = all.text("name")?;
        if name.is_empty() {
            return Err(all.wrong("name"));
        }
        Ok(Self {
            id: id.into(),
            maker: all.text("maker")?,
            name,
            manual: all.text("manual")?,
            sort,
            baud: all
                .get("baud", |v| {
                    let all = v.as_array()?.iter();
                    all.map(|b| u32::try_from(b.as_integer()?).ok()).collect()
                })?
                .unwrap_or_default(),
            port: all.get("port", |v| u16::try_from(v.as_integer()?).ok())?,
            actions,
            is_framed,
            wake: all.text("wake")?,
            pause: Duration::from_millis(
                all.get("pause", |v| {
                    v.as_integer().filter(|p| (0..=5000).contains(p))
                })?
                .unwrap_or(0) as u64,
            ),
            questions,
            values,
        })
    }

    /// Maker and model.
    pub fn title(&self) -> String {
        format!("{} {}", self.maker, self.name).trim().to_string()
    }

    pub fn action(&self, name: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.name == name)
    }

    /// A command as it goes through the wire.
    fn packed(&self, text: &str) -> Option<Vec<u8>> {
        if !self.is_framed {
            return Some(text.as_bytes().to_vec());
        }
        let content = bytes(text)?;
        let sum = content.iter().fold(0u8, |s, b| s.wrapping_add(*b));
        let mut frame = vec![0x55, 0x55, 0x55, content.len() as u8];
        frame.extend(&content);
        frame.push(sum);
        Some(frame)
    }

    fn understood(&self, answer: &Answer, heard: &[u8]) -> Option<Vec<(String, String)>> {
        match answer {
            Answer::Text(pieces) => find(pieces, &String::from_utf8_lossy(heard)),
            Answer::Bytes(all) => {
                let content = unpacked(heard, all.iter().map(|b| b.at + b.size).max()?)?;
                let value = |b: &Bytes| {
                    let raw = content[b.at..b.at + b.size].iter().rev();
                    let raw = raw.fold(0u64, |n, byte| n << 8 | u64::from(*byte));
                    (b.name.clone(), (raw >> b.shift & b.mask).to_string())
                };
                Some(all.iter().map(value).collect())
            }
        }
    }

    /// What there is to show of the raw values.
    fn readings(&self, raw: &BTreeMap<String, String>) -> Vec<Reading> {
        let is_one = |name: &String| raw.get(name).is_some_and(|v| v == "1");
        let one = |(name, shown): &(String, Shown)| {
            let code = raw.get(name)?;
            let hidden = shown.only.as_ref().is_some_and(|n| !is_one(n))
                || shown.except.as_ref().is_some_and(is_one)
                || shown.none.as_ref() == Some(code);
            if hidden || code.is_empty() {
                return None;
            }
            let word = shown.options.iter().find(|o| o.0 == *code);
            let number = code
                .parse::<f64>()
                .ok()
                .filter(|_| shown.options.is_empty());
            let number = number.map(|n| n * shown.scale.unwrap_or(1.0));
            let text = match (word, number) {
                (Some((_, word)), _) => word.clone(),
                (None, Some(number)) => {
                    let number = (number * 100.0).round() / 100.0;
                    format!("{number} {}", shown.unit).trim().to_string()
                }
                _ => code.clone(),
            };
            Some(Reading {
                name: name.clone(),
                label: shown.label.clone(),
                text,
                number,
                code: code.clone(),
            })
        };
        self.values.iter().filter_map(one).collect()
    }
}

/// Bytes in hexadecimal digits.
fn bytes(text: &str) -> Option<Vec<u8>> {
    let all = text.split_whitespace();
    let all: Option<Vec<u8>> = all.map(|b| u8::from_str_radix(b, 16).ok()).collect();
    all.filter(|b| !b.is_empty() && b.len() < 256)
}

/// The content of the last whole frame with at least so many bytes.
fn unpacked(heard: &[u8], least: usize) -> Option<&[u8]> {
    let starts = heard.windows(3).enumerate().rev();
    starts.filter(|(_, w)| *w == [0xaa; 3]).find_map(|(at, _)| {
        let (length, rest) = heard[at + 3..].split_first()?;
        let (content, rest) = rest.split_at_checked(*length as usize)?;
        let sum = content.iter().fold(0u8, |s, b| s.wrapping_add(*b));
        (content.len() >= least && rest.first() == Some(&sum)).then_some(content)
    })
}

macro_rules! files {
    ($($id:literal)*) => {
        &[$(($id, include_str!(concat!($id, ".toml")))),*]
    };
}

include!("shack/list.rs");

fn sorted(mut all: Vec<Arc<Device>>) -> Vec<Arc<Device>> {
    all.sort_by_key(|d| d.title().to_lowercase());
    all
}

/// The devices that come with the program.
pub fn devices() -> &'static [Arc<Device>] {
    static ALL: OnceLock<Vec<Arc<Device>>> = OnceLock::new();
    ALL.get_or_init(|| {
        let all = FILES
            .iter()
            .filter_map(|(id, text)| Device::read(id, text).ok());
        sorted(all.map(Arc::new).collect())
    })
}

/// Those in the files of a folder, and what is wrong with the others.
pub fn devices_in(folder: &Path) -> (Vec<Arc<Device>>, Vec<String>) {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let id = path.file_stem().and_then(|s| s.to_str());
        if let (Some(id), Some("toml")) = (id, path.extension().and_then(|e| e.to_str())) {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            match Device::read(id, &text) {
                Ok(device) => good.push(Arc::new(device)),
                Err(e) => bad.push(e),
            }
        }
    }
    (sorted(good), bad)
}

/// Something a device says about itself.
#[derive(Clone, PartialEq, Debug)]
pub struct Reading {
    pub name: String,
    pub label: String,
    /// With its unit, or in words.
    pub text: String,
    pub number: Option<f64>,
    /// As the device says it.
    pub code: String,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct State {
    pub connection: Connection,
    pub readings: Vec<Reading>,
    /// Nothing that was asked for is still to be done.
    pub settled: bool,
}

/// Where the radio is, for a device that is told.
#[derive(Clone, PartialEq, Debug)]
pub struct Spot {
    pub hz: f64,
    /// Such as `20 m`.
    pub band: String,
}

struct Order {
    label: String,
    /// Later ones of the same name take its place.
    name: String,
    send: Vec<String>,
    answer: Option<Answer>,
    wait: Duration,
}

#[derive(Default)]
struct Shared {
    state: State,
    orders: VecDeque<Order>,
    rejected: Option<String>,
}

type Both = Arc<(Mutex<Shared>, Condvar)>;

fn lock(both: &Both) -> MutexGuard<'_, Shared> {
    both.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// A device, connected in a thread of its own until this is dropped.
pub struct Beside {
    pub device: Arc<Device>,
    both: Both,
    stop: Arc<AtomicBool>,
}

impl Beside {
    /// `place` is a serial port, or a host in the network with or without a port.
    pub fn connect(device: Arc<Device>, place: String, baud: Option<u32>) -> Self {
        let (both, stop) = (Both::default(), Arc::<AtomicBool>::default());
        let (shared, stopped, known) = (both.clone(), stop.clone(), device.clone());
        std::thread::spawn(move || run(&known, &place, baud, &shared, &stopped));
        Self { device, both, stop }
    }

    pub fn state(&self) -> State {
        let shared = lock(&self.both);
        State {
            settled: shared.orders.is_empty() && shared.state.settled,
            ..shared.state.clone()
        }
    }

    /// What it did not do since the last call.
    pub fn take_rejected(&self) -> Option<String> {
        lock(&self.both).rejected.take()
    }

    /// Lets it do something. `choice` is the code or the word of one of the choices.
    pub fn act(&self, name: &str, choice: Option<&str>) -> Read<()> {
        let action = self.device.action(name).filter(|a| !a.is_told());
        let action = action.ok_or("The device cannot do this")?;
        let code = match (action.choices.is_empty(), choice) {
            (true, _) => "",
            (false, Some(choice)) => {
                let mut all = action.choices.iter();
                let found = all.find(|c| c.0 == choice || c.1.eq_ignore_ascii_case(choice));
                &found.ok_or("The device does not have this choice")?.0
            }
            (false, None) => return Err("Something has to be chosen for this".into()),
        };
        let send = action.send.iter().map(|s| s.replace("{v}", code)).collect();
        self.order(action, send)
    }

    /// Tells it where the radio is, as far as it wants to know.
    pub fn tell(&self, spot: &Spot) {
        for action in self.device.actions.iter().filter(|a| a.is_told()) {
            let code = action.bands.get(&spot.band);
            let khz = (spot.hz / 1e3).round() as u64;
            let mut send = action.send.clone();
            if send.iter().any(|s| s.contains("{band}")) && code.is_none() {
                continue;
            }
            for text in &mut send {
                *text = text
                    .replace("{band}", code.map_or("", String::as_str))
                    .replace("{khz:5}", &format!("{khz:05}"))
                    .replace("{khz}", &khz.to_string());
            }
            let _ = self.order(action, send);
        }
    }

    fn order(&self, action: &Action, send: Vec<String>) -> Read<()> {
        let mut shared = lock(&self.both);
        // It would otherwise be done much later, when nobody expects it.
        if shared.state.connection != Connection::Connected {
            return Err("The device is not connected".into());
        }
        shared.orders.retain(|o| o.name != action.name);
        shared.orders.push_back(Order {
            label: action.label.clone(),
            name: action.name.clone(),
            send,
            answer: action.answer.clone(),
            wait: action.wait,
        });
        self.both.1.notify_all();
        Ok(())
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.both.1.notify_all();
    }
}

fn is_serial(place: &str) -> bool {
    let com = place
        .get(..3)
        .is_some_and(|c| c.eq_ignore_ascii_case("com"));
    let number = place.get(3..).unwrap_or_default();
    place.starts_with(['/', '\\'])
        || com && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
}

/// The connection of one device.
struct Line<'a> {
    device: &'a Device,
    wire: Box<dyn Wire>,
    stop: &'a AtomicBool,
}

impl Line<'_> {
    fn send(&mut self, text: &str) -> Result<()> {
        let bytes = self.device.packed(text).ok_or(Error::Rejected)?;
        self.wire.write(&bytes)
    }

    fn rest(&self) {
        std::thread::sleep(self.device.pause);
    }

    /// Everything from before does not count.
    fn clear(&mut self) -> Result<()> {
        let mut old = Vec::new();
        self.wire.read(&mut old, Duration::from_millis(1))
    }

    fn hear(&mut self, answer: &Answer, wait: Duration) -> Result<Vec<(String, String)>> {
        let end = Instant::now() + wait;
        let mut heard = Vec::new();
        while Instant::now() < end && !self.stop.load(Ordering::Relaxed) {
            self.wire.read(&mut heard, Duration::from_millis(40))?;
            if let Some(found) = self.device.understood(answer, &heard) {
                return Ok(found);
            }
            // Something that never stops talking must not fill the memory.
            if heard.len() > 8192 {
                heard.drain(..4096);
            }
        }
        Err(Error::Rejected)
    }

    fn ask(&mut self, question: &Question) -> Result<Vec<(String, String)>> {
        self.clear()?;
        self.send(&question.ask)?;
        let answer = self.hear(&question.answer, PATIENCE);
        self.rest();
        answer
    }
}

/// Finds the speed at which it answers.
fn open<'a>(
    device: &'a Device,
    place: &str,
    baud: Option<u32>,
    stop: &'a AtomicBool,
) -> Result<Line<'a>> {
    let place = place.trim();
    let begin = |wire: Box<dyn Wire>| -> Result<Line<'a>> {
        let mut line = Line { device, wire, stop };
        if !device.wake.is_empty() {
            line.send(&device.wake)?;
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(line)
    };
    if !is_serial(place) {
        let (host, port) = host_and_port(place, device.port.unwrap_or(0))?;
        return begin(Box::new(Tcp::connect(&host, port)?));
    }
    let bauds = match baud {
        Some(baud) => vec![baud],
        None if device.baud.is_empty() => vec![9600],
        None => device.baud.clone(),
    };
    for baud in &bauds {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let setting = Setting {
            baud: *baud,
            two_stop_bits: false,
            flow: false,
            ready: false,
            dtr: false,
        };
        let mut line = begin(Box::new(Serial::open(place, setting)?))?;
        // One that is never asked anything cannot be tried.
        let Some(question) = device.questions.first().filter(|_| bauds.len() > 1) else {
            return Ok(line);
        };
        if line.ask(question).is_ok() {
            return Ok(line);
        }
    }
    Err(lost("the device does not answer"))
}

/// Connects again and again until it is stopped or there is no point in it.
fn run(device: &Device, place: &str, baud: Option<u32>, both: &Both, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let error = match open(device, place, baud, stop) {
            Ok(mut line) => serve(&mut line, both),
            Err(e) => e,
        };
        let mut shared = lock(both);
        shared.orders.clear();
        let (connection, again) = match error {
            Error::Refused(reason) => (Connection::Refused(reason), false),
            Error::Lost(reason) => (Connection::Retrying(reason), true),
            Error::Rejected => (
                Connection::Retrying("the device does not answer".into()),
                true,
            ),
        };
        shared.state = State {
            connection,
            ..Default::default()
        };
        if !again {
            return;
        }
        let end = Instant::now() + PAUSE;
        while !stop.load(Ordering::Relaxed) && Instant::now() < end {
            shared = match both.1.wait_timeout(shared, Duration::from_millis(100)) {
                Ok(woken) => woken.0,
                Err(e) => e.into_inner().0,
            };
        }
    }
}

/// Does what is asked for and keeps the state up to date, until something fails.
fn serve(line: &mut Line, both: &Both) -> Error {
    let mut raw = BTreeMap::new();
    // The questions it does not answer, because the device is an older one.
    let mut silent = vec![0; line.device.questions.len()];
    let mut next = Instant::now();
    loop {
        if line.stop.load(Ordering::Relaxed) {
            return lost("stopped");
        }
        let order = lock(both).orders.pop_front();
        if let Some(order) = order {
            lock(both).state.settled = false;
            match obey(line, &order) {
                Ok(found) => raw.extend(found),
                Err(Error::Rejected) => {
                    let text = format!("The device does not answer to \"{}\"", order.label);
                    lock(both).rejected = Some(text);
                }
                Err(e) => return e,
            }
            next = Instant::now();
        }
        if Instant::now() >= next {
            for (i, question) in line.device.questions.iter().enumerate() {
                if silent[i] >= SILENT {
                    continue;
                }
                match line.ask(question) {
                    Ok(found) => {
                        silent[i] = 0;
                        raw.extend(found);
                    }
                    Err(Error::Rejected) => silent[i] += 1,
                    Err(e) => return e,
                }
                if line.stop.load(Ordering::Relaxed) || !lock(both).orders.is_empty() {
                    break;
                }
            }
            // All of them: it was switched off, or it is something else.
            if !silent.is_empty() && silent.iter().all(|s| *s >= SILENT) {
                return Error::Rejected;
            }
            next = Instant::now() + POLL;
            if !raw.is_empty() || line.device.questions.is_empty() {
                let mut shared = lock(both);
                shared.state = State {
                    connection: Connection::Connected,
                    readings: line.device.readings(&raw),
                    settled: true,
                };
            }
        }
        let shared = lock(both);
        if shared.orders.is_empty() && !line.stop.load(Ordering::Relaxed) {
            drop(both.1.wait_timeout(shared, Duration::from_millis(50)));
        }
    }
}

fn obey(line: &mut Line, order: &Order) -> Result<Vec<(String, String)>> {
    line.clear()?;
    for (i, text) in order.send.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
        line.send(text)?;
    }
    let found = match &order.answer {
        Some(answer) => line.hear(answer, order.wait),
        None => Ok(Vec::new()),
    };
    line.rest();
    found
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    use super::*;

    fn device(id: &str) -> Arc<Device> {
        devices().iter().find(|d| d.id == id).unwrap().clone()
    }

    fn read(device: &Device, heard: &[&[u8]]) -> Vec<(String, String)> {
        let mut raw = BTreeMap::new();
        for heard in heard {
            for q in &device.questions {
                raw.extend(device.understood(&q.answer, heard).unwrap_or_default());
            }
        }
        let all = device.readings(&raw).into_iter();
        all.map(|r| (r.label, r.text)).collect()
    }

    fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn every_file_can_be_read() {
        for (id, text) in FILES {
            let device = Device::read(id, text).unwrap();
            assert!(device.manual.starts_with("https://"), "{id}");
            // Every name in an answer is shown.
            for q in &device.questions {
                let names: Vec<&String> = match &q.answer {
                    Answer::Text(all) => all
                        .iter()
                        .filter_map(|p| match p {
                            Piece::Part(name, _) if name != "_" => Some(name),
                            _ => None,
                        })
                        .collect(),
                    Answer::Bytes(all) => all.iter().map(|b| &b.name).collect(),
                };
                for name in names {
                    assert!(device.values.iter().any(|v| v.0 == *name), "{id}: {name}");
                }
            }
            let tune = device.action("tune").map(|a| a.transmits);
            assert_ne!(tune, Some(false), "{id}");
        }
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shack");
        let (there, bad) = devices_in(&folder);
        assert_eq!((there.len(), bad), (FILES.len(), Vec::new()));
        assert_eq!(devices().len(), FILES.len());
    }

    #[test]
    fn mistakes_in_a_file_are_named() {
        let good = "name = \"X\"\nkind = \"tuner\"\n";
        assert!(Device::read("x", good).is_ok());
        for (more, word) in [
            ("colour = 1", "colour"),
            ("[[read]]\nask = \"A\"\nanswer = \"{a}{b}\"", "answer"),
            ("[[read]]\nask = \"A\"\nanswer = \"{a}\"", "answer"),
            ("[action.x]\nlabel = \"X\"", "send"),
            ("[action.x]\nsend = \"X\"", "label"),
            ("frame = \"spe\"\n[action.tune]\nsend = \"zz\"", "send"),
        ] {
            let error = Device::read("x", &format!("{good}{more}")).unwrap_err();
            assert!(error.contains(&format!("\"{word}\"")), "{error}");
        }
    }

    #[test]
    fn understands_an_amplifier() {
        let kpa = device("elecraft-kpa500");
        let heard: [&[u8]; 4] = [b"^OS1;", b"^WS432 014;", b"^VI612 104;", b"^FL00;"];
        let all = read(&kpa, &heard);
        let expected = [
            ("State", "Operate"),
            ("Power", "432 W"),
            ("SWR", "1.4"),
            ("Voltage", "61.2 V"),
            ("Current", "10.4 A"),
        ];
        assert_eq!(all, pairs(&expected));
        // Without a signal there is no SWR.
        assert_eq!(read(&kpa, &[b"^WS000 000;"]), pairs(&[("Power", "0 W")]));
    }

    #[test]
    fn understands_frames() {
        let spe = device("spe-expert-1k");
        // As in the example of the maker: operate.
        let packed = spe.packed("10 1C").unwrap();
        assert_eq!(packed, [0x55, 0x55, 0x55, 2, 0x10, 0x1c, 0x2c]);
        let mut content = vec![0u8; 30];
        content[0] = 0x80;
        content[1] = 0b0001_0010;
        content[14] = 0x40;
        content[18] = 1;
        content[21] = 45;
        content[22..24].copy_from_slice(&5000u16.to_le_bytes());
        content[26..28].copy_from_slice(&432u16.to_le_bytes());
        content[28..30].copy_from_slice(&184u16.to_le_bytes());
        let sum = content.iter().fold(0u8, |s, b| s.wrapping_add(*b));
        let frame = [&[0xaa, 0xaa, 0xaa, 30], &content[..], &[sum]].concat();
        // An answer to a key comes first.
        let heard = [&[0xaa, 0xaa, 0xaa, 1, 6, 6], &frame[..]].concat();
        let expected = [
            ("State", "Operate"),
            ("Power level", "Full"),
            ("Transmits", "No"),
            ("Tuning", "No"),
            ("Band", "20 m"),
            ("Antenna", "2"),
            ("Temperature", "45 °C"),
            ("Power", "500 W"),
            ("Voltage", "43.2 V"),
            ("Current", "18.4 A"),
        ];
        assert_eq!(read(&spe, &[&heard]), pairs(&expected));
        // One with a wrong sum does not count.
        let mut bad = frame.clone();
        bad[10] ^= 1;
        assert!(read(&spe, &[&bad]).is_empty());
    }

    #[test]
    fn understands_a_switch() {
        let genius = device("antenna-genius");
        let heard = b"V4.0.22 AG\r\nR1|0|port 1 auto=1 source=AUTO band=5 rxant=3 txant=3 tx=0 inhibit=0\r\n";
        let expected = [
            ("Antenna", "3"),
            ("Transmits on antenna", "3"),
            ("Chosen by", "AUTO"),
            ("Transmitting locked", "No"),
        ];
        assert_eq!(read(&genius, &[heard]), pairs(&expected));
    }

    /// Answers like an amplifier, and tells what it has heard.
    fn amplifier() -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let told = Arc::<Mutex<Vec<String>>>::default();
        let heard = told.clone();
        std::thread::spawn(move || {
            let mut state = "0".to_string();
            while let Ok((mut socket, _)) = listener.accept() {
                let (mut rest, mut buffer) = (String::new(), [0; 256]);
                while let Ok(count @ 1..) = socket.read(&mut buffer) {
                    rest += &String::from_utf8_lossy(&buffer[..count]);
                    while let Some(end) = rest.find(';') {
                        let command: String = rest.drain(..=end).collect();
                        heard.lock().unwrap().push(command.clone());
                        let answer = match command.as_str() {
                            "^OS;" => format!("^OS{state};"),
                            "^OS1;" | "^OS0;" => {
                                state = command[3..4].into();
                                continue;
                            }
                            "^WS;" => "^WS000 000;".into(),
                            // The connection breaks.
                            "^ON0;" => break,
                            _ => continue,
                        };
                        let _ = socket.write_all(answer.as_bytes());
                    }
                    if heard.lock().unwrap().last().is_some_and(|l| l == "^ON0;") {
                        break;
                    }
                }
            }
        });
        (address, told)
    }

    fn until(what: &str, done: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn an_amplifier_is_switched() {
        let (address, told) = amplifier();
        let beside = Beside::connect(device("elecraft-kpa500"), address, None);
        let operates = |code: &str| {
            let state = beside.state();
            state.connection == Connection::Connected
                && state
                    .readings
                    .iter()
                    .any(|r| r.name == "operate" && r.code == code)
        };
        until("connected", || operates("0"));
        assert!(beside.act("fly", None).is_err());
        beside.act("operate", None).unwrap();
        until("operates", || operates("1"));
        let spot = Spot {
            hz: 14.2e6,
            band: "20 m".into(),
        };
        beside.tell(&spot);
        let has = |text: &str| told.lock().unwrap().iter().any(|t| t == text);
        until("the band is told", || has("^BN05;"));
        // A band it does not have is not told.
        beside.tell(&Spot {
            hz: 144.3e6,
            band: "2 m".into(),
        });
        beside.act("off", None).unwrap();
        until("gone", || {
            matches!(beside.state().connection, Connection::Retrying(_))
        });
        assert!(beside.act("operate", None).is_err());
        until("there again", || operates("1"));
        assert!(
            !has("^BN;;")
                && !told
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|t| t.starts_with("^BN;") && t.len() > 4)
        );
    }

    #[test]
    fn a_place_is_a_port_or_a_host() {
        for (place, serial) in [
            ("COM3", true),
            ("/dev/ttyUSB0", true),
            ("comet", false),
            ("192.168.1.5", false),
        ] {
            assert_eq!(is_serial(place), serial, "{place}");
        }
        // Without a usual port it has to be said.
        let beside = Beside::connect(device("ldg-at"), "shack".into(), None);
        until("refused", || {
            matches!(beside.state().connection, Connection::Refused(_))
        });
    }
}
