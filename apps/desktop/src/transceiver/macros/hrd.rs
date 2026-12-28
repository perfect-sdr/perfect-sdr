// SPDX-License-Identifier: MPL-2.0

//! Reads the macros of Ham Radio Deluxe: `HRD Macros - <radio>.txt` and `HRD Custom Defs - <radio>.txt`.
//!
//! How these files are built is not written down anywhere. The user guide names them, and shows what is in them: a group,
//! a title and a description, and then CAT commands or fields of the radio's window, each with a type (Frequency, Band
//! Layout, Standard Button, Dropdown Button, Advanced / Slider, Delay), a title and a value. The same fields have two
//! more forms that are written down, for the macros of Digital Master (`Set dropdown Mode USB 1`) and for other programs
//! (`DROP Mode=USB`). So this looks for those parts in whatever stands around them: sections in brackets, columns, names
//! with values, or XML. What it does not understand is kept as a remark and told, and nothing is guessed.

use std::path::{Path, PathBuf};

use perfect_sdr_rig::{self as rig, Control, Kind};

use super::steps;

/// A macro as it stands in the file.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Found {
    pub name: String,
    pub group: String,
    pub about: String,
    pub lines: Vec<String>,
}

/// What became of one line.
#[derive(Clone, PartialEq, Debug)]
pub enum Became {
    /// A step, or a remark.
    Step(String),
    /// A step with a number that may be counted in another way there.
    Unsure(String),
    /// Nothing, and why.
    Nothing(String),
}

/// What the parts of a macro are called.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Name,
    Group,
    About,
    Command,
    /// Counts or numbers something, which nobody needs.
    Nothing,
}

fn part(key: &str) -> Option<Part> {
    let key = key.trim().to_lowercase();
    let key = key.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '_');
    Some(match key {
        "title" | "name" | "macro" | "macro title" | "macro name" => Part::Name,
        "group" | "folder" | "category" => Part::Group,
        "description" | "desc" | "comment" => Part::About,
        "command" | "commands" | "cat" | "cat command" | "cat commands" | "cmd" | "definition"
        | "entry" | "entries" | "line" | "step" | "text" | "data" | "code" | "item" => {
            Part::Command
        }
        "count" | "version" | "id" | "index" | "enable" | "enabled" | "radio" | "type" => {
            Part::Nothing
        }
        _ => return None,
    })
}

/// The number at the end of a key such as `Title12`.
fn counted(key: &str) -> Option<u32> {
    let start = key.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    key[start..].parse().ok()
}

/// Several lines in one value.
fn split(value: &str) -> impl Iterator<Item = String> + '_ {
    let ends = value.replace("\\r", "").replace("\\n", "\n");
    let all: Vec<String> = ends
        .split(['\n', '\r', '|'])
        .map(|l| l.trim().trim_matches('"').to_string())
        .filter(|l| !l.is_empty())
        .collect();
    all.into_iter()
}

impl Found {
    fn take(&mut self, part: Part, value: &str) {
        let value = value.trim().trim_matches('"');
        match part {
            Part::Name => self.name = value.into(),
            Part::Group => self.group = value.into(),
            Part::About => self.about = value.replace("\\n", " "),
            Part::Command => self.lines.extend(split(value)),
            Part::Nothing => {}
        }
    }
}

/// The text of a file, however it was written.
pub fn decoded(bytes: &[u8]) -> String {
    let wide = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| read(*b)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        // Without a mark every second byte of plain letters is zero.
        [_, 0, _, 0, ..] => wide(bytes, u16::from_le_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.into(),
            // The usual letters of Windows in Europe are nearly those of Latin-1.
            Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
        },
    }
}

/// The macros in the text of a file.
pub fn read(text: &str) -> Vec<Found> {
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let is_section = |l: &&str| l.trim().starts_with('[') && l.trim().ends_with(']');
    let mut all = if text.trim_start().starts_with('<') {
        xml(text)
    } else if lines.iter().any(|l| is_section(&l)) {
        sections(&lines)
    } else if lines.iter().filter(|l| l.contains('\t')).count() * 2 > lines.len()
        && !lines.iter().any(|l| kind_of(cells(l).0).is_some())
    {
        columns(&lines)
    } else {
        named(&lines)
    };
    all.retain(|f| !f.lines.is_empty());
    all
}

/// `[50.150 MHz USB]` and what belongs to it, or one section with `Title1=`, `Title2=`.
fn sections(lines: &[&str]) -> Vec<Found> {
    let mut all: Vec<Found> = Vec::new();
    // The number of the macro in a section with several.
    let mut number = None;
    let mut heading = String::new();
    for line in lines {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            heading = name.trim().into();
            number = None;
            all.push(Found {
                name: heading.clone(),
                ..Default::default()
            });
            continue;
        }
        let Some(last) = all.last_mut() else { continue };
        let key = line
            .split_once('=')
            .and_then(|(k, v)| Some((part(k)?, k, v)));
        let Some((part, key, value)) = key else {
            last.lines.push(line.into());
            continue;
        };
        let count = counted(key.trim());
        if part == Part::Name && count.is_some() {
            if number.is_some_and(|n| Some(n) != count) {
                all.push(Found::default());
            }
            number = count;
        }
        let last = all.last_mut().expect("there is at least this section");
        last.take(part, value);
        if last.name.is_empty() {
            last.name.clone_from(&heading);
        }
    }
    all
}

/// A table with tabs. Without a line that names the columns they are as in the window of HRD.
fn columns(lines: &[&str]) -> Vec<Found> {
    let split = |l: &str| -> Vec<String> { l.split('\t').map(|c| c.trim().into()).collect() };
    let first: Vec<Option<Part>> = split(lines[0]).iter().map(|c| part(c)).collect();
    let named = first.contains(&Some(Part::Name));
    let lines = if named { &lines[1..] } else { lines };
    let fits = |c: &String| !c.is_empty() && split_all(c, |l| looks_like_command(l) || field(l));
    lines
        .iter()
        .map(|line| {
            let cells = split(line);
            let mut found = Found::default();
            if named {
                for (part, cell) in first.iter().zip(&cells) {
                    found.take(part.unwrap_or(Part::Command), cell);
                }
                return found;
            }
            // What can be commands is one; the texts before it are in their usual order.
            let (does, says): (Vec<_>, Vec<_>) = cells
                .iter()
                .filter(|c| !c.is_empty())
                .partition(|c| fits(c));
            for cell in does {
                found.take(Part::Command, cell);
            }
            match says.as_slice() {
                [name] => found.name = name.to_string(),
                [name, about] => {
                    (found.name, found.about) = (name.to_string(), about.to_string());
                }
                [group, name, about, rest @ ..] => {
                    (found.group, found.name) = (group.to_string(), name.to_string());
                    found.about = about.to_string();
                    found.lines.extend(rest.iter().map(|r| r.to_string()));
                }
                [] => {}
            }
            found
        })
        .collect()
}

fn split_all(value: &str, fits: impl Fn(&str) -> bool) -> bool {
    split(value).all(|l| fits(&l))
}

/// `Title: ...` and what follows until the next one, or only commands.
fn named(lines: &[&str]) -> Vec<Found> {
    let mut all = vec![Found::default()];
    for line in lines {
        let key = line
            .split_once(['=', ':'])
            .and_then(|(k, v)| Some((part(k)?, v)));
        let last = all.last_mut().expect("there is at least one");
        match key {
            None => last.lines.push(line.trim().into()),
            Some((part, value)) => {
                // A group or a title begins a new one, whichever comes first.
                let ends = matches!(part, Part::Name | Part::Group) && !last.lines.is_empty();
                if ends {
                    let group = last.group.clone();
                    all.push(Found {
                        group,
                        ..Default::default()
                    });
                }
                let last = all.last_mut().expect("there is at least one");
                last.take(part, value);
            }
        }
    }
    all
}

fn xml(text: &str) -> Vec<Found> {
    let Ok(document) = roxmltree::Document::parse(text) else {
        return Vec::new();
    };
    let mut all = Vec::new();
    for node in document.descendants().filter(|n| n.is_element()) {
        let children = || node.children().filter(|c| c.is_element());
        // An entry of a macro may have a title too, but it also has a type or a value.
        let has = |fits: &dyn Fn(&str) -> bool| {
            let texts = |c: &roxmltree::Node| c.children().all(|t| t.is_text());
            node.attributes().any(|a| fits(a.name()))
                || children().any(|c| texts(&c) && fits(c.tag_name().name()))
        };
        let is_name =
            |key: &str| part(key) == Some(Part::Name) && !key.to_lowercase().starts_with("macro");
        let is_entry = |key: &str| ["type", "value"].contains(&key.to_lowercase().as_str());
        if !has(&is_name) || has(&is_entry) {
            continue;
        }
        let mut found = Found::default();
        for a in node.attributes() {
            if let Some(part) = part(a.name()) {
                found.take(part, a.value());
            }
        }
        for child in children() {
            let what = part(child.tag_name().name());
            let inner = child.children().any(|c| c.is_element());
            match what {
                Some(part) if !inner => found.take(part, child.text().unwrap_or_default()),
                // Each entry in an element of its own, with its type and value inside or as attributes.
                _ => {
                    let entries = child.descendants().filter(|n| {
                        n.is_element() && !n.children().any(|c| c.is_element() && c.has_children())
                    });
                    for entry in entries {
                        let attributes = entry.attributes().map(|a| a.value());
                        let inside = entry.descendants().filter(|t| t.is_text());
                        let inside = inside.filter_map(|t| t.text());
                        let words = attributes.chain(inside).map(str::trim);
                        let words: Vec<_> = words.filter(|w| !w.is_empty()).collect();
                        if !words.is_empty() {
                            found.lines.extend(split(&words.join("\t")));
                        }
                    }
                }
            }
        }
        if let Some(own) = node.children().find(|c| c.is_text())
            && let Some(own) = own.text().map(str::trim).filter(|t| !t.is_empty())
        {
            found.lines.extend(split(own));
        }
        all.push(found);
    }
    all
}

/// The types in the window "Add Field" of HRD.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Field {
    Frequency,
    Band,
    Button,
    Dropdown,
    Slider,
    Delay,
}

fn kind_of(text: &str) -> Option<Field> {
    let text = plain(text);
    Some(match text.as_str() {
        "frequency" | "freq" => Field::Frequency,
        "bandlayout" => Field::Band,
        "standardbutton" | "button" => Field::Button,
        "dropdownbutton" | "dropdown" => Field::Dropdown,
        "advancedslider" | "advanced" | "slider" | "advancedslide" => Field::Slider,
        "delay" | "delaymillisecs" | "delayms" => Field::Delay,
        _ => return None,
    })
}

/// The type of a field and the rest of the line.
fn cells(line: &str) -> (&str, &str) {
    let line = line.trim();
    // Columns, or a name with a value.
    let cut = line.find('\t').or_else(|| line.find([':', '=', ',']));
    match cut {
        Some(at) => (line[..at].trim(), line[at + 1..].trim()),
        None => (line, ""),
    }
}

fn field(line: &str) -> bool {
    kind_of(cells(line).0).is_some() || spoken(line).is_some()
}

/// Letters and digits only, small. HRD writes `~` for the blanks in some places.
fn plain(text: &str) -> String {
    let mut plain: String = text
        .chars()
        .filter(|c| c.is_alphanumeric() || "<>=/+-".contains(*c))
        .flat_map(char::to_lowercase)
        .collect();
    // `Advanced / Slider` and `On/Off` need no line between them, `A/B` does.
    if plain.len() > 5 {
        plain = plain.replace('/', "");
    }
    plain
}

/// A field in one of the two forms that are written down.
fn spoken(line: &str) -> Option<(Field, String, String)> {
    let line = line.split(" //").next().unwrap_or(line).trim();
    let words: Vec<&str> = line.split_whitespace().collect();
    let first = words.first()?.to_lowercase();
    let own = |t: &str| t.replace('~', " ");
    if first == "set" {
        return Some(
            match (words[1..].first()?.to_lowercase().as_str(), &words[2..]) {
                ("slider-pos", [_radio, name, value, ..]) => {
                    (Field::Slider, own(name), value.to_string())
                }
                ("dropdown", [name, value, ..]) => (Field::Dropdown, own(name), own(value)),
                ("button-select", [name, value, ..]) => (Field::Button, own(name), own(value)),
                ("frequency-hz", [hz, ..]) => (Field::Frequency, String::new(), hz.to_string()),
                _ => return None,
            },
        );
    }
    let rest = line[first.len()..].trim();
    let pair = || {
        let (name, value) = rest.split_once('=')?;
        Some((name.trim().to_string(), value.trim().to_string()))
    };
    // As a word of its own, so that it is not a command of a radio.
    Some(match first.as_str() {
        "butn" => {
            let (name, value) = pair()?;
            match name.strip_prefix('@') {
                Some(name) => (Field::Dropdown, name.into(), value),
                None => (Field::Button, name, value),
            }
        }
        "drop" => {
            let (name, value) = pair()?;
            (Field::Dropdown, name, value)
        }
        "freq" if !rest.is_empty() => (Field::Frequency, String::new(), rest.into()),
        "mode" if !rest.is_empty() && !rest.starts_with([':', '=']) => {
            (Field::Dropdown, "Mode".into(), rest.into())
        }
        _ => return None,
    })
}

/// Two letters and what belongs to them, bytes in hex with a line between them, or a command of Ten-Tec.
pub fn looks_like_command(line: &str) -> bool {
    let line = line.trim();
    if line.starts_with(['#', '@']) {
        return true;
    }
    let bytes = line.split('-');
    if line.contains('-') && bytes.clone().all(|b| b.len() == 2 && is_hex(b)) {
        return true;
    }
    if line.starts_with(['*', '?']) {
        return line.len() > 1 && !line.contains(' ');
    }
    let one = |c: &str| {
        let c = c.trim();
        let letters = c.chars().take_while(|c| c.is_ascii_alphabetic()).count();
        // `KY` and others take a text.
        let rest = &c[letters..];
        letters == 2 && !rest.starts_with([':', '='])
            || (2..=4).contains(&letters)
                && rest.starts_with(|c: char| c.is_ascii_digit())
                && !rest.contains(' ')
    };
    let mut all = line.split(';').filter(|c| !c.trim().is_empty()).peekable();
    all.peek().is_some() && all.all(one)
}

fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// What HRD calls something, without blanks, and our name for it. Only what means the same on every radio.
const NAMES: &[(&str, &str)] = &[
    ("a=b", "equal"),
    ("a>b", "equal"),
    ("a<>b", "swap"),
    ("a/b", "swap"),
    ("af", "af"),
    ("afgain", "af"),
    ("agc", "agc"),
    ("anf", "notch"),
    ("ant", "antenna"),
    ("antenna", "antenna"),
    ("att", "att"),
    ("attenuator", "att"),
    ("atu", "tuner"),
    ("autonotch", "notch"),
    ("bkin", "break_in"),
    ("bk-in", "break_in"),
    ("breakin", "break_in"),
    ("break-in", "break_in"),
    ("comp", "compressor"),
    ("cwpitch", "pitch"),
    ("cwspeed", "speed"),
    ("filter", "filter"),
    ("ifshift", "shift"),
    ("keyerspeed", "speed"),
    ("keyspeed", "speed"),
    ("lock", "lock"),
    ("mic", "mic"),
    ("micgain", "mic"),
    ("moni", "monitor"),
    ("monitor", "monitor"),
    ("nb", "nb"),
    ("nblevel", "nb_level"),
    ("noiseblanker", "nb"),
    ("noisereduction", "nr"),
    ("nr", "nr"),
    ("nrlevel", "nr_level"),
    ("pre", "preamp"),
    ("pre-amp", "preamp"),
    ("preamp", "preamp"),
    ("proc", "compressor"),
    ("processor", "compressor"),
    ("rfgain", "rf"),
    ("rfpower", "power"),
    ("rit", "rit"),
    ("ritclear", "rit_clear"),
    ("rxfilter", "filter"),
    ("split", "split"),
    ("sql", "squelch"),
    ("squelch", "squelch"),
    ("tune", "tune"),
    ("tuner", "tuner"),
    ("txpower", "power"),
    ("vfoa", "vfo A"),
    ("vfob", "vfo B"),
    ("vox", "vox"),
    ("xit", "xit"),
];

const UNKNOWN: &str = "is not a name we know";

/// Our name for a field, first by the labels of the radio itself.
fn our_name(title: &str, controls: Option<&[Control]>) -> Option<String> {
    let wanted = plain(title);
    let wanted = wanted.strip_prefix("main").unwrap_or(&wanted);
    let same = |c: &&Control| plain(&c.name) == wanted || plain(&c.label) == wanted;
    let own = controls.and_then(|c| c.iter().find(same));
    let known = || NAMES.iter().find(|n| n.0 == wanted).map(|n| n.1.into());
    own.map(|c| c.name.clone()).or_else(known)
}

/// A value of a field as a step for this control, if it can have that.
fn valued(control: &Control, field: Field, value: &str) -> Result<Became, String> {
    let (name, value) = (&control.name, value.trim());
    if !control.settable {
        return Err("can only be read".into());
    }
    let cannot = || format!("cannot be {value}");
    let on = match plain(value).trim_start_matches("switch") {
        "on" | "1" | "true" => Some(true),
        "off" | "0" | "false" => Some(false),
        _ => None,
    };
    let always = plain(value) == "always" || value.is_empty();
    Ok(Became::Step(match &control.kind {
        Kind::Action if on != Some(false) => format!("press {name}"),
        Kind::Switch if always && field == Field::Button => format!("{name} toggle"),
        Kind::Switch => match on.ok_or_else(cannot)? {
            true => format!("{name} on"),
            false => format!("{name} off"),
        },
        Kind::Choice(all) => {
            let same = |c: &&String| plain(c) == plain(value);
            let found = all.iter().find(same).ok_or_else(cannot)?;
            format!("{name} {found}")
        }
        Kind::Level { low, high, .. } => {
            let number: f64 = value.parse().map_err(|_| cannot())?;
            if !(*low..=*high).contains(&number) {
                return Err(cannot());
            }
            return Ok(Became::Unsure(format!("{name} {number}")));
        }
        _ => return Err(cannot()),
    }))
}

/// The value of a field for a radio that is not known here.
fn unchecked(name: &str, field: Field, value: &str) -> Result<Became, String> {
    let known = rig::definitions().iter().flat_map(|d| d.controls());
    let mut kinds = known.filter(|c| c.name == name && c.settable);
    // A radio that has this value shows how it is meant.
    let fits = kinds.find_map(|c| valued(&c, field, value).ok());
    fits.ok_or_else(|| format!("cannot be {value}"))
}

/// What one line of HRD is with us. `controls` are those of the radio the file is for, and `modes` its modes.
pub fn step(line: &str, controls: Option<&[Control]>, modes: &[String]) -> Became {
    let line = line.trim();
    if line.starts_with('#') {
        return Became::Step(line.into());
    }
    if let Some(time) = line.strip_prefix('@') {
        return match steps::read_line(line, &[]) {
            Ok(_) => Became::Step(format!("@ {}", time.trim())),
            Err(e) => Became::Nothing(e),
        };
    }
    // The tick at the start of an entry.
    let mut line = line;
    if let Some((tick, rest)) = line.split_once('\t')
        && kind_of(cells(rest).0).is_some()
    {
        match plain(tick).as_str() {
            "1" | "true" | "yes" | "on" | "enabled" => line = rest.trim(),
            "0" | "false" | "no" | "off" | "disabled" => {
                return Became::Step(format!("# Was off: {}", rest.replace('\t', " ").trim()));
            }
            _ => {}
        }
    }
    let (field, name, value) = if let Some(spoken) = spoken(line) {
        spoken
    } else if let Some(field) = kind_of(cells(line).0) {
        let rest = cells(line).1;
        let parts: Vec<&str> = rest
            .split('\t')
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .collect();
        let joined = parts.join(":");
        match joined.split_once([':', '=']) {
            Some((name, value)) if !matches!(field, Field::Frequency | Field::Delay) => {
                (field, name.trim().into(), value.trim().to_string())
            }
            None if field == Field::Button => (field, joined, String::new()),
            _ => (field, String::new(), joined),
        }
    } else if let Some((name, value)) = line.split_once([':', '='])
        && (plain(name) == "mode" || our_name(name, controls).is_some())
    {
        (Field::Dropdown, name.trim().into(), value.trim().into())
    } else if looks_like_command(line) {
        return Became::Step(line.into());
    } else {
        return Became::Nothing("is not understood".into());
    };
    let done = match field {
        Field::Frequency => steps::frequency(&value).map(|hz| {
            let hz = steps::written(hz);
            Became::Step(format!("frequency {hz}"))
        }),
        Field::Delay => match value.parse::<u32>() {
            Ok(time) => Ok(Became::Step(format!("@ {time}"))),
            Err(_) => Err(format!("\"{value}\" is no time")),
        },
        Field::Band => Err("The app has no band layouts for macros".into()),
        _ if ["mode", "mainmode"].contains(&plain(&name).as_str()) => {
            match modes.iter().find(|m| m.eq_ignore_ascii_case(&value)) {
                Some(mode) => Ok(Became::Step(format!("mode {mode}"))),
                None if modes.is_empty() && !value.is_empty() => {
                    Ok(Became::Step(format!("mode {value}")))
                }
                None => Err(format!("The radio has no mode \"{value}\"")),
            }
        }
        _ if ["tx", "ptt"].contains(&plain(&name).as_str()) => {
            match plain(&value).trim_start_matches("switch") {
                "on" | "1" => Ok(Became::Step("transmit on".into())),
                "off" | "0" => Ok(Became::Step("transmit off".into())),
                _ => Err(format!("{name} cannot be {value}")),
            }
        }
        _ => match our_name(&name, controls) {
            None => Err(format!("\"{name}\" {UNKNOWN}")),
            Some(ours) => {
                // `VFO B` is a button there and a choice here.
                let (ours, value) = match ours.split_once(' ') {
                    Some((ours, choice)) => (ours.to_string(), choice.to_string()),
                    None => (ours, value),
                };
                let done = match controls {
                    None => unchecked(&ours, field, &value),
                    Some(all) => match all.iter().find(|c| c.name == ours) {
                        Some(control) => valued(control, field, &value),
                        None => Err("The radio does not have it".into()),
                    },
                };
                done.map_err(|e| match e.starts_with("The ") {
                    true => e,
                    false => format!("{name} {e}"),
                })
            }
        },
    };
    done.unwrap_or_else(Became::Nothing)
}

/// The radio in the name of a file, such as `HRD Macros - TS-480.txt`.
pub fn radio_of(name: &str) -> Option<&str> {
    let name = name.rsplit(['/', '\\']).next()?;
    let name = name.rsplit_once('.').map_or(name, |n| n.0);
    let (first, radio) = name.split_once(" - ")?;
    let first = first.to_lowercase();
    let known = first.contains("macros") || first.contains("custom def");
    Some(radio.trim()).filter(|r| known && !r.is_empty())
}

/// Whether HRD keeps macros in a file of this name.
fn is_ours(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| radio_of(n).is_some() && n.to_lowercase().ends_with(".txt"))
}

/// The files with macros in these folders.
pub fn files_in(folders: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let read = folders
        .into_iter()
        .filter_map(|f| std::fs::read_dir(f).ok());
    let mut all: Vec<_> = read
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| is_ours(p))
        .collect();
    all.sort();
    all
}

/// Where HRD keeps its files on Windows, and where it did before it was sold.
pub fn folders() -> Vec<PathBuf> {
    let Some(data) = std::env::var_os("APPDATA").filter(|_| cfg!(windows)) else {
        return Vec::new();
    };
    ["HRDLLC", "Simon Brown, HB9DRV"]
        .map(|maker| Path::new(&data).join(maker).join("Ham Radio Deluxe"))
        .into()
}
