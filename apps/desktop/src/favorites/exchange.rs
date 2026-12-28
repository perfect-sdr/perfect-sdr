// SPDX-License-Identifier: MPL-2.0

//! Files with memories, of this app and of other programs.
//!
//! The form of CHIRP is described on its pages. The favourites of Ham Radio Deluxe are not described anywhere, so what
//! is read of them is guessed from what each line or element says: a frequency, a mode, a name. What is not
//! understood is counted and told.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::more::{More, read_controls, tone, write_controls};
use crate::bands::mode_named;
use crate::records::Memory;
use crate::station::Mode;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Form {
    Json,
    Csv,
    Chirp,
}

/// What a file has given.
#[derive(Default, Debug)]
pub struct Found {
    pub memories: Vec<Memory>,
    /// Lines or elements that were not understood, by number.
    pub unknown: Vec<usize>,
}

/// The first line of our JSON.
const MARK: &str = "perfect-sdr-memories";
/// Header of our table.
const COLUMNS: [&str; 12] = [
    "Name",
    "Frequency (MHz)",
    "Mode",
    "Folder",
    "Filter (kHz)",
    "Shift (MHz)",
    "Tone",
    "Second frequency (MHz)",
    "Mode of the transceiver",
    "Power",
    "Note",
    "Controls",
];
const CHIRP: &str = "Location,Name,Frequency,Duplex,Offset,Tone,rToneFreq,cToneFreq,DtcsCode,DtcsPolarity,\
                     RxDtcsCode,CrossMode,Mode,TStep,Skip,Power,Comment";

fn mhz(hz: f64) -> String {
    format!("{:.6}", hz / 1e6)
}

/// A field of a table, in quotes if it needs them.
fn cell(text: &str) -> String {
    let text = text.replace(['\n', '\r'], " ");
    // A table program would take these as a formula.
    let text = match text.starts_with(['=', '@']) {
        true => format!("'{text}"),
        false => text,
    };
    match text.contains([',', ';', '"', '\t']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text,
    }
}

pub fn write(memories: &[&Memory], form: Form) -> String {
    match form {
        Form::Json => {
            let all: Vec<Value> = memories.iter().map(|m| to_json(m)).collect();
            let text = serde_json::to_string_pretty(&json!({MARK: 1, "memories": all}));
            text.unwrap_or_default()
        }
        Form::Csv => {
            let mut text = COLUMNS.join(",") + "\r\n";
            for m in memories {
                let more = &m.more;
                let number = |n: Option<f64>| n.map_or(String::new(), |n| n.to_string());
                let cells = [
                    m.name.clone(),
                    mhz(m.frequency),
                    m.mode.label().into(),
                    m.group.clone(),
                    number(more.width),
                    more.shift.map_or(String::new(), mhz),
                    more.tone.clone(),
                    more.second.map_or(String::new(), mhz),
                    more.radio_mode.clone(),
                    number(more.power),
                    more.note.clone(),
                    write_controls(&more.controls),
                ];
                text += &cells.map(|c| cell(&c)).join(",");
                text += "\r\n";
            }
            text
        }
        Form::Chirp => {
            let mut text = CHIRP.to_string() + "\r\n";
            for (i, m) in memories.iter().enumerate() {
                let more = &m.more;
                let (duplex, offset) = match (more.second, more.shift) {
                    (Some(second), _) => ("split", second),
                    (_, Some(shift)) if shift < 0.0 => ("-", -shift),
                    (_, Some(shift)) => ("+", shift),
                    _ => ("", 0.0),
                };
                let (kind, sent, opens, code) = match more.tone.split_once(' ') {
                    Some(("TSQL", hz)) => ("TSQL", "88.5", hz, "023"),
                    Some((_, code)) => ("DTCS", "88.5", "88.5", code),
                    None if more.tone.is_empty() => ("", "88.5", "88.5", "023"),
                    None => ("Tone", more.tone.as_str(), "88.5", "023"),
                };
                let mode = match m.mode {
                    Mode::Nfm => "FM",
                    mode => mode.label(),
                };
                let cells = [
                    i.to_string(),
                    m.name.clone(),
                    mhz(m.frequency),
                    duplex.into(),
                    mhz(offset),
                    kind.into(),
                    sent.into(),
                    opens.into(),
                    code.into(),
                    "NN".into(),
                    code.into(),
                    "Tone->Tone".into(),
                    mode.into(),
                    "5.00".into(),
                    String::new(),
                    String::new(),
                    more.note.clone(),
                ];
                text += &cells.map(|c| cell(&c)).join(",");
                text += "\r\n";
            }
            text
        }
    }
}

pub fn to_json(m: &Memory) -> Value {
    let more = &m.more;
    let mut all = json!({
        "name": m.name, "frequency_hz": m.frequency, "mode": m.mode.label(), "group": m.group,
    });
    for (name, value) in [
        ("filter_khz", json!(more.width)),
        ("shift_hz", json!(more.shift)),
        ("second_hz", json!(more.second)),
        ("power", json!(more.power)),
        ("tone", json!(more.tone)),
        ("radio_mode", json!(more.radio_mode)),
        ("note", json!(more.note)),
        ("controls", json!(more.controls)),
    ] {
        let empty = value.is_null() || value == "" || value == json!({});
        if !empty {
            all[name] = value;
        }
    }
    all
}

/// A memory from what a file or a program says about it. Its frequency and its mode have to be there.
fn from_json(all: &Value) -> Option<Memory> {
    let text = |name: &str| all[name].as_str().unwrap_or("").trim().to_string();
    let number = |name: &str| all[name].as_f64().filter(|n| n.is_finite());
    let controls = all["controls"].as_object().into_iter().flatten();
    Some(Memory {
        id: String::new(),
        name: text("name"),
        frequency: number("frequency_hz").filter(possible)?,
        mode: mode_named(&text("mode"))?,
        group: text("group"),
        more: More {
            width: number("filter_khz").filter(|w| *w > 0.0),
            shift: number("shift_hz").filter(|s| *s != 0.0),
            second: number("second_hz").filter(possible),
            power: number("power"),
            tone: tone(&text("tone")).unwrap_or_default(),
            radio_mode: text("radio_mode"),
            note: text("note"),
            controls: controls
                .filter_map(|(n, v)| Some((n.to_lowercase(), v.as_str()?.to_string())))
                .collect(),
        },
    })
}

fn possible(hz: &f64) -> bool {
    (1e3..=1e12).contains(hz)
}

/// Reads any of the files, whatever its name is.
pub fn read(text: &str) -> Result<Found, String> {
    let text = text.trim_start_matches('\u{feff}');
    let start = text.trim_start();
    let found = match start.chars().next() {
        Some('{' | '[') => read_json(start)?,
        Some('<') => read_xml(start)?,
        _ => read_lines(text),
    };
    match found.memories.is_empty() {
        true => Err("No frequencies are found in this file".into()),
        false => Ok(found),
    }
}

fn read_json(text: &str) -> Result<Found, String> {
    let all: Value = serde_json::from_str(text)
        .map_err(|e| format!("This file is damaged at line {}", e.line()))?;
    let list = all["memories"].as_array().or(all.as_array());
    let mut found = Found::default();
    for (i, one) in list.ok_or("This file has no memories")?.iter().enumerate() {
        match from_json(one) {
            Some(memory) => found.memories.push(memory),
            None => found.unknown.push(i + 1),
        }
    }
    Ok(found)
}

/// The fields of a line. Quotes hold what has the sign between two fields in it.
fn cells(line: &str, between: char) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut quoted = false;
    let mut signs = line.chars().peekable();
    while let Some(sign) = signs.next() {
        let last = all.len() - 1;
        match sign {
            '"' if quoted && signs.peek() == Some(&'"') => {
                signs.next();
                all[last].push('"');
            }
            '"' if quoted => quoted = false,
            '"' if all[last].trim().is_empty() => quoted = true,
            s if s == between && !quoted => all.push(String::new()),
            s => all[last].push(s),
        }
    }
    all.into_iter().map(|c| c.trim().to_string()).collect()
}

/// A table, or lines of another program.
fn read_lines(text: &str) -> Found {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l))
        .filter(|(_, l)| !l.trim().is_empty())
        .collect();
    // The sign that is there most often stands between the fields.
    let count = |sign: char| {
        lines
            .iter()
            .map(|(_, l)| l.matches(sign).count())
            .sum::<usize>()
    };
    let between = ['\t', ';', ',', '|'].into_iter().max_by_key(|s| count(*s));
    let between = between.filter(|s| count(*s) > 0).unwrap_or('\t');
    let mut found = Found::default();
    let mut header: Option<Vec<String>> = None;
    let mut folder = String::new();
    for (number, line) in lines {
        let cells = cells(line, between);
        let names: Vec<String> = cells.iter().map(|c| plain(c)).collect();
        let is_header = names
            .iter()
            .any(|n| n.starts_with("frequency") || n == "freq")
            && !cells.iter().any(|c| hertz(c, "").is_some());
        if is_header {
            header = Some(names);
            continue;
        }
        let memory = match &header {
            Some(names) => {
                let row = names.iter().cloned().zip(cells.iter().cloned()).collect();
                from_row(&row)
            }
            None => guess(&cells, &folder),
        };
        match memory {
            Some(memory) => found.memories.push(memory),
            // A folder as other programs have it: a name alone in brackets, or with a word for it in front.
            None if header.is_none() && folder_name(line).is_some() => {
                folder = folder_name(line).unwrap_or_default();
            }
            None => found.unknown.push(number),
        }
    }
    found
}

fn folder_name(line: &str) -> Option<String> {
    let line = line.trim();
    if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
        return Some(clean_path(name)).filter(|n| !n.is_empty());
    }
    let (word, name) = line.split_once(['=', ':', '\t'])?;
    let word = plain(word);
    let name = clean_path(name);
    (["folder", "group", "category"].contains(&word.as_str()) && !name.is_empty()).then_some(name)
}

/// A folder in the way it is written here, with a stroke between the levels.
pub fn clean_path(path: &str) -> String {
    let parts = path.split(['/', '\\']).map(str::trim);
    let parts: Vec<&str> = parts.filter(|p| !p.is_empty()).collect();
    parts.join("/")
}

/// Small letters without spaces and signs, to compare names of columns.
fn plain(name: &str) -> String {
    let name = name.to_lowercase();
    name.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// A frequency with any unit. Without one, a number with a point is in MHz and a large whole one in Hz.
fn hertz(text: &str, column: &str) -> Option<f64> {
    let text = text.trim().to_lowercase();
    let digits = text.trim_end_matches(|c: char| c.is_alphabetic() || c == ' ');
    let unit = match text[digits.len()..].trim() {
        "" => match column {
            c if c.ends_with("mhz") => "mhz",
            c if c.ends_with("khz") => "khz",
            c if c.ends_with("hz") => "hz",
            _ => "",
        },
        unit => unit,
    };
    let digits = match digits.contains('.') {
        true => digits.replace(',', ""),
        false => digits.replace(',', "."),
    };
    let number: f64 = digits.parse().ok()?;
    let hz = match unit {
        "hz" => number,
        "khz" => number * 1e3,
        "mhz" => number * 1e6,
        "ghz" => number * 1e9,
        "" if digits.contains('.') && number < 1e5 => number * 1e6,
        "" if number >= 1e4 => number,
        _ => return None,
    };
    Some((hz * 10.0).round() / 10.0).filter(possible)
}

/// The mode of a radio or program in our words.
fn mode_like(name: &str) -> Option<Mode> {
    let name = name.trim().to_uppercase();
    mode_named(&name).or_else(|| {
        let has = |all: &[&str]| all.iter().any(|w| name.starts_with(w));
        Some(match name.as_str() {
            _ if has(&["CW"]) => Mode::Cw,
            _ if has(&[
                "USB", "DATA-U", "PKTUSB", "DIGU", "DIG", "PSK", "RTTY", "FSK", "FT8", "OLIVIA",
            ]) =>
            {
                Mode::Usb
            }
            _ if has(&["LSB", "DATA-L", "PKTLSB", "DIGL"]) => Mode::Lsb,
            _ if has(&["AM", "SAM"]) && name.len() < 6 => Mode::Am,
            _ if has(&["WFM", "FMW", "BFM"]) || name == "FM-W" => Mode::Wfm,
            _ if has(&["FM", "NFM", "DV", "DN", "DMR", "DSTAR", "D-STAR"]) && name.len() < 7 => {
                Mode::Nfm
            }
            _ => return None,
        })
    })
}

/// One line of a table whose columns have names: ours, CHIRP's and those of many others.
fn from_row(row: &BTreeMap<String, String>) -> Option<Memory> {
    let named = |names: &[&str]| {
        names.iter().find_map(|n| {
            row.iter()
                .find(|(name, v)| name.starts_with(n) && !v.is_empty())
        })
    };
    let text = |names: &[&str]| {
        named(names).map_or(String::new(), |f| f.1.trim_start_matches('\'').to_string())
    };
    let hz = |names: &[&str]| named(names).and_then(|(name, value)| hertz(value, name));
    let (column, value) = named(&["frequency", "freq"])?;
    let frequency = hertz(value, column)?;
    let chirp = row.contains_key("duplex");
    let mode = text(&["mode"]);
    let mut more = More {
        width: text(&["filterkhz", "filter"])
            .parse()
            .ok()
            .filter(|w| *w > 0.0),
        note: text(&["note", "comment", "remark", "description"]),
        power: text(&["power"]).parse().ok(),
        radio_mode: text(&["modeofthetransceiver"]),
        controls: read_controls(&text(&["controls"])),
        ..Default::default()
    };
    if chirp {
        let offset = text(&["offset"])
            .parse::<f64>()
            .ok()
            .map(|mhz| (mhz * 1e6).round());
        match text(&["duplex"]).as_str() {
            "-" => more.shift = offset.map(|o| -o).filter(|o| *o != 0.0),
            "+" => more.shift = offset.filter(|o| *o != 0.0),
            "split" => more.second = offset.filter(possible),
            _ => {}
        }
        let kind = row.get("tone").map_or("", String::as_str);
        let wanted = match kind {
            "Tone" => text(&["rtonefreq"]),
            "TSQL" => format!("TSQL {}", text(&["ctonefreq"])),
            "DTCS" => format!("DCS {:0>3}", text(&["dtcscode"])),
            _ => String::new(),
        };
        more.tone = tone(&wanted).unwrap_or_default();
    } else {
        let shift = text(&["shift", "offset"])
            .replace(['\u{2212}'], "-")
            .replace(',', ".");
        more.shift = shift.parse::<f64>().ok().map(|mhz| (mhz * 1e6).round());
        more.shift = more.shift.filter(|s| *s != 0.0 && s.is_finite());
        more.second = hz(&["secondfrequency", "transmitfrequency", "txfrequency"]);
        more.tone = tone(&text(&["tone", "ctcss"])).unwrap_or_default();
    }
    let known = mode_like(&mode);
    if known.is_none() && !mode.is_empty() {
        more.note = [mode, more.note].join(" ").trim().into();
    }
    let name = text(&["name", "title", "station", "callsign"]);
    Some(Memory {
        id: String::new(),
        name,
        frequency,
        mode: known.unwrap_or_else(|| usual_mode(frequency)),
        group: clean_path(&text(&["folder", "group", "category"])),
        more,
    })
}

/// Where the file says no mode.
fn usual_mode(hz: f64) -> Mode {
    match hz {
        h if h < 10e6 => Mode::Lsb,
        h if h < 30e6 => Mode::Usb,
        h if (118e6..137e6).contains(&h) => Mode::Am,
        _ => Mode::Nfm,
    }
}

/// A line without names of its columns: the first number that can be a frequency is one, a word that is a mode is the
/// mode, and the longest text that is left is the name.
fn guess(cells: &[String], folder: &str) -> Option<Memory> {
    // Also `name=value`.
    let value = |c: &String| {
        c.rsplit_once('=')
            .map_or(c.clone(), |p| p.1.trim().to_string())
    };
    let cells: Vec<String> = cells.iter().map(value).collect();
    let place = cells.iter().position(|c| hertz(c, "").is_some())?;
    let frequency = hertz(&cells[place], "")?;
    let rest = cells
        .iter()
        .enumerate()
        .filter(|(i, c)| *i != place && !c.is_empty());
    let rest: Vec<(usize, &String)> = rest.collect();
    let mode = rest.iter().find_map(|(i, c)| Some((*i, mode_like(c)?)));
    let words = rest
        .iter()
        .filter(|(i, c)| mode.is_none_or(|m| m.0 != *i) && c.chars().any(char::is_alphabetic));
    // Of several the first, which is nearest to a name in most lists.
    let name = words
        .clone()
        .map(|w| w.1.clone())
        .next()
        .unwrap_or_default();
    if name.is_empty() && mode.is_none() {
        // A line of numbers alone is something else.
        return None;
    }
    Some(Memory {
        id: String::new(),
        name,
        frequency,
        mode: mode.map_or_else(|| usual_mode(frequency), |m| m.1),
        group: folder.into(),
        more: More::default(),
    })
}

/// Elements that have a frequency, as attribute or inside. Those around them with a name are the folders.
fn read_xml(text: &str) -> Result<Found, String> {
    let all = roxmltree::Document::parse(text)
        .map_err(|e| format!("This file is damaged at line {}", e.pos().row))?;
    let mut found = Found::default();
    let is_frequency = |name: &str| {
        let name = plain(name);
        name.starts_with("freq") || name == "hz" || name == "rxfrequency"
    };
    let facts = |node: roxmltree::Node| -> BTreeMap<String, String> {
        let inside = node
            .attributes()
            .map(|a| (plain(a.name()), a.value().to_string()));
        let children = node.children().filter(|c| c.is_element());
        let children = children.filter(|c| !c.children().any(|g| g.is_element()));
        let children = children
            .filter_map(|c| Some((plain(c.tag_name().name()), c.text()?.trim().to_string())));
        inside.chain(children).collect()
    };
    for node in all.descendants().filter(|n| n.is_element()) {
        let mut row = facts(node);
        let Some(key) = row.keys().find(|k| is_frequency(k)).cloned() else {
            continue;
        };
        let value = row.remove(&key).unwrap_or_default();
        row.insert(
            key.replace("rxfreq", "freq")
                .replacen("hz", "frequencyhz", usize::from(key == "hz")),
            value,
        );
        let mut folders: Vec<String> = node
            .ancestors()
            .skip(1)
            .filter(|n| n.is_element() && n.parent_element().is_some())
            .filter_map(|n| {
                let named = facts(n);
                ["name", "title"]
                    .iter()
                    .find_map(|k| named.get(*k).cloned())
            })
            .map(|n| n.replace('/', "-"))
            .collect();
        folders.reverse();
        match from_row(&row) {
            Some(mut memory) => {
                if memory.group.is_empty() {
                    memory.group = clean_path(&folders.join("/"));
                }
                found.memories.push(memory);
            }
            None => found
                .unknown
                .push(all.text_pos_at(node.range().start).row as usize),
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> Memory {
        Memory {
            id: String::new(),
            name: "Relay, \"north\"".into(),
            frequency: 145_612_500.0,
            mode: Mode::Nfm,
            group: "Repeaters/Berlin".into(),
            more: More {
                width: Some(12.5),
                shift: Some(-600e3),
                tone: "88.5".into(),
                second: None,
                radio_mode: "FM-N".into(),
                power: Some(50.0),
                note: "Mondays; 8 pm".into(),
                controls: read_controls("att=10"),
            },
        }
    }

    fn same(a: &Memory, b: &Memory) {
        assert_eq!(to_json(a), to_json(b));
    }

    #[test]
    fn our_files_come_back() {
        let split = Memory {
            name: "=DX".into(),
            frequency: 14.195e6,
            mode: Mode::Usb,
            group: String::new(),
            more: More {
                second: Some(14.2e6),
                ..Default::default()
            },
            ..memory()
        };
        for form in [Form::Json, Form::Csv] {
            let text = write(&[&memory(), &split], form);
            let found = read(&text).unwrap();
            assert!(found.unknown.is_empty());
            same(&found.memories[0], &memory());
            same(&found.memories[1], &split);
        }
    }

    #[test]
    fn chirp_and_back() {
        let text = write(&[&memory()], Form::Chirp);
        assert!(text.contains("145.612500,-,0.600000,Tone,88.5"), "{text}");
        let back = &read(&text).unwrap().memories[0];
        assert_eq!((back.frequency, back.mode), (145_612_500.0, Mode::Nfm));
        assert_eq!(
            (back.more.shift, back.more.tone.as_str()),
            (Some(-600e3), "88.5")
        );
        assert_eq!(
            (&back.name, &back.more.note),
            (&memory().name, &memory().more.note)
        );

        // Some columns may be missing.
        let text = "Location,Name,Frequency,Duplex,Offset,Tone,cToneFreq,DtcsCode,Mode,Comment\n\
                    0,ONE,439.0,-,7.6,TSQL,67.0,023,NFM,\n\
                    1,TWO,439.1,split,431.5,DTCS,88.5,23,DV,\n\
                    2,,not one,,,,,,FM,\n";
        let found = read(text).unwrap();
        assert_eq!(found.unknown, [4]);
        let [one, two] = &found.memories[..] else {
            panic!()
        };
        assert_eq!(
            (one.more.shift, one.more.tone.as_str()),
            (Some(-7.6e6), "TSQL 67.0")
        );
        assert_eq!(
            (two.more.second, two.more.tone.as_str()),
            (Some(431.5e6), "DCS 023")
        );
        assert_eq!(two.mode, Mode::Nfm);
    }

    #[test]
    fn lists_of_other_programs() {
        // Made up after what is known: names, modes and frequencies in Hz.
        let text = "Do not change this file\r\n[Broadcast]\r\n6075000\tAM\tRadio One\r\n\r\n[Ham\\HF]\r\n14074000\tDIGU\tFT8 20 m\r\n1\t2\t3\r\n";
        let found = read(text).unwrap();
        assert_eq!(found.unknown, [1, 7]);
        let [one, two] = &found.memories[..] else {
            panic!()
        };
        assert_eq!(
            (one.name.as_str(), one.group.as_str()),
            ("Radio One", "Broadcast")
        );
        assert_eq!((one.frequency, one.mode), (6.075e6, Mode::Am));
        assert_eq!((two.group.as_str(), two.mode), ("Ham/HF", Mode::Usb));

        let text = r#"<?xml version="1.0"?><Favourites><Folder Name="Air"><Item Title="Tower" Frequency="118700000" Mode="AM"/>
            <Folder Name="Far"><Entry><Name>Volmet</Name><Freq>5505000</Freq><Mode>USB</Mode></Entry></Folder></Folder>
            <Item Frequency="none"/></Favourites>"#;
        let found = read(text).unwrap();
        let [one, two] = &found.memories[..] else {
            panic!("{found:?}")
        };
        assert_eq!(
            (one.name.as_str(), one.group.as_str(), one.mode),
            ("Tower", "Air", Mode::Am)
        );
        assert_eq!(
            (two.name.as_str(), two.group.as_str()),
            ("Volmet", "Air/Far")
        );
        assert_eq!(found.unknown.len(), 1);
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "",
            "hello",
            "{",
            "[]",
            "<a>",
            "{\"memories\": 5}",
            "\"",
            "é=;é",
            "1e999 USB",
        ] {
            assert!(read(text).is_err(), "{text}");
        }
        assert_eq!(hertz("7,1 MHz", ""), Some(7.1e6));
        assert_eq!(hertz("145.500", ""), Some(145.5e6));
        assert_eq!(hertz("14074", "frequencykhz"), Some(14.074e6));
        assert_eq!(hertz("nan", ""), None);
    }
}
