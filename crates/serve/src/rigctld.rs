// SPDX-License-Identifier: MPL-2.0

//! Speaks as rigctld, the program with which Hamlib offers a radio in the network. WSJT-X, JTDX, fldigi, CQRLog, Log4OM,
//! GPredict and many others know it.
//!
//! The commands and answers are those of the manual pages rigctl(1) and rigctld(1). What the client of Hamlib asks when
//! it connects, and the form of the long answer to `\dump_state`, were seen by watching a real client and a real server.
//! Nothing here comes from the code of Hamlib, which is under another licence.

use perfect_sdr_rig::Kind;

use crate::desk::{Desk, Done, No, Vfo};
use crate::hub::Radio;
use crate::modes::Plain::*;
use crate::modes::{Plain, usual_width};
use crate::server::Talk;

pub const PORT: u16 = 4532;

/// Names and the bit each has in the long answer.
const MODES: &[(&str, Plain, u32)] = &[
    ("AM", Am, 0),
    ("CW", Cw, 1),
    ("USB", Usb, 2),
    ("LSB", Lsb, 3),
    ("RTTY", Rtty, 4),
    ("FM", Fm, 5),
    ("WFM", Wfm, 6),
    ("CWR", CwReversed, 7),
    ("RTTYR", RttyReversed, 8),
    ("PKTLSB", DataLsb, 10),
    ("PKTUSB", DataUsb, 11),
    ("PKTFM", DataFm, 12),
    ("PKTAM", DataAm, 22),
];

/// How a level is told.
#[derive(Clone, Copy, PartialEq)]
enum As {
    /// A part of what is possible, from 0 to 1.
    Part,
    /// The number itself, whole or not.
    Whole,
    Number,
    /// The place of a choice, as dB or a number of its own.
    Decibels,
    Agc,
}

/// Name, bit, the control of the radio, and how it is told.
const LEVELS: &[(&str, u32, &str, As)] = &[
    ("PREAMP", 0, "preamp", As::Decibels),
    ("ATT", 1, "att", As::Decibels),
    ("AF", 3, "af", As::Part),
    ("RF", 4, "rf", As::Part),
    ("SQL", 5, "squelch", As::Part),
    ("IF", 6, "shift", As::Whole),
    ("NR", 8, "nr_level", As::Part),
    ("CWPITCH", 11, "pitch", As::Whole),
    ("RFPOWER", 12, "power", As::Part),
    ("MICGAIN", 13, "mic", As::Part),
    ("KEYSPD", 14, "speed", As::Whole),
    ("COMP", 16, "compression", As::Part),
    ("AGC", 17, "agc", As::Agc),
    ("SWR", 28, "swr", As::Number),
    ("ALC", 29, "alc", As::Part),
    ("STRENGTH", 30, "s", As::Whole),
    ("RFPOWER_METER", 32, "power_out", As::Part),
    ("COMP_METER", 33, "comp", As::Number),
    ("VD_METER", 34, "volts", As::Number),
    ("ID_METER", 35, "amps", As::Number),
    ("MONITOR_GAIN", 37, "monitor_level", As::Part),
    ("NB", 38, "nb_level", As::Part),
];

/// Name, bit, and the switch of the radio.
const FUNCTIONS: &[(&str, u32, &str)] = &[
    ("NB", 1, "nb"),
    ("COMP", 2, "compressor"),
    ("VOX", 3, "vox"),
    ("SBKIN", 6, "break_in"),
    ("FBKIN", 7, "break_in"),
    ("ANF", 8, "notch"),
    ("NR", 9, "nr"),
    ("MON", 12, "monitor"),
    ("LOCK", 16, "lock"),
    ("RIT", 24, "rit"),
    ("TUNER", 30, "tuner"),
    ("XIT", 31, "xit"),
];

/// Name, bit, and what the radio does once.
const DEEDS: &[(&str, u32, &str)] = &[
    ("CPY", 0, "equal"),
    ("XCHG", 1, "swap"),
    ("BAND_UP", 7, "band_up"),
    ("BAND_DOWN", 8, "band_down"),
    ("TUNE", 11, "tune"),
];

/// The names for the speeds of the AGC.
const AGC: &[(u8, &[&str])] = &[
    (0, &["off"]),
    (2, &["fast"]),
    (3, &["slow"]),
    (5, &["mid", "medium"]),
    (6, &["auto"]),
];

/// The letter, the long name, and how many words may come after it, at least and at most.
const COMMANDS: &[(char, &str, usize, usize)] = &[
    ('F', "set_freq", 1, 1),
    ('f', "get_freq", 0, 0),
    ('M', "set_mode", 1, 2),
    ('m', "get_mode", 0, 0),
    ('V', "set_vfo", 1, 1),
    ('v', "get_vfo", 0, 0),
    ('T', "set_ptt", 1, 1),
    ('t', "get_ptt", 0, 0),
    ('S', "set_split_vfo", 1, 2),
    ('s', "get_split_vfo", 0, 0),
    ('I', "set_split_freq", 1, 1),
    ('i', "get_split_freq", 0, 0),
    ('X', "set_split_mode", 1, 2),
    ('x', "get_split_mode", 0, 0),
    ('K', "set_split_freq_mode", 2, 3),
    ('k', "get_split_freq_mode", 0, 0),
    ('L', "set_level", 1, 2),
    ('l', "get_level", 1, 1),
    ('U', "set_func", 1, 2),
    ('u', "get_func", 1, 1),
    ('P', "set_parm", 1, 2),
    ('p', "get_parm", 1, 1),
    ('J', "set_rit", 1, 1),
    ('j', "get_rit", 0, 0),
    ('Z', "set_xit", 1, 1),
    ('z', "get_xit", 0, 0),
    ('Y', "set_ant", 1, 2),
    ('y', "get_ant", 0, 1),
    ('G', "vfo_op", 1, 1),
    ('_', "get_info", 0, 0),
    ('R', "set_rptr_shift", 1, 1),
    ('r', "get_rptr_shift", 0, 0),
    ('O', "set_rptr_offs", 1, 1),
    ('o', "get_rptr_offs", 0, 0),
    ('C', "set_ctcss_tone", 1, 1),
    ('c', "get_ctcss_tone", 0, 0),
    ('D', "set_dcs_code", 1, 1),
    ('d', "get_dcs_code", 0, 0),
    ('N', "set_ts", 1, 1),
    ('n', "get_ts", 0, 0),
    ('E', "set_mem", 1, 1),
    ('e', "get_mem", 0, 0),
    ('A', "set_trn", 1, 1),
    ('a', "get_trn", 0, 0),
    ('B', "set_bank", 1, 1),
    ('g', "scan", 1, 2),
    ('*', "reset", 1, 1),
    ('b', "send_morse", 1, REST),
    ('w', "send_cmd", 1, REST),
    ('W', "send_cmd_rx", 1, REST),
    ('2', "power2mW", 3, 3),
    ('4', "mW2power", 3, 3),
    ('1', "dump_caps", 0, 0),
    ('q', "quit", 0, 0),
    ('Q', "quit", 0, 0),
    ('\u{8f}', "dump_state", 0, 0),
    ('\u{f0}', "chk_vfo", 0, 0),
    ('\u{f1}', "halt", 0, 0),
    ('\u{f2}', "set_vfo_opt", 1, 1),
    ('\u{f3}', "get_vfo_info", 1, 1),
    ('\u{f5}', "get_rig_info", 0, 0),
    ('\u{f6}', "get_vfo_list", 0, 0),
    ('\u{f7}', "get_modes", 0, 0),
    ('\u{8b}', "get_dcd", 0, 0),
    ('\u{87}', "set_powerstat", 1, 1),
    ('\u{88}', "get_powerstat", 0, 0),
    ('\u{8a}', "pause", 1, 1),
    ('\u{a2}', "set_lock_mode", 1, 1),
    ('\u{a3}', "get_lock_mode", 0, 0),
    ('\u{ab}', "stop_morse", 0, 0),
    ('\u{ac}', "wait_morse", 0, 0),
];
/// Everything up to the end of the line is one word.
const REST: usize = usize::MAX;

/// What programs and radios call the two frequencies.
fn vfo(name: &str, now: Vfo) -> Option<Vfo> {
    Some(match name {
        "VFOA" | "Main" | "MainA" | "VFO" => Vfo::A,
        "VFOB" | "Sub" | "SubA" | "MainB" => Vfo::B,
        "currVFO" => now,
        "otherVFO" => other(now),
        _ => return None,
    })
}

fn other(vfo: Vfo) -> Vfo {
    match vfo {
        Vfo::A => Vfo::B,
        Vfo::B => Vfo::A,
    }
}

fn label(vfo: Vfo) -> &'static str {
    match vfo {
        Vfo::A => "VFOA",
        Vfo::B => "VFOB",
    }
}

/// The number Hamlib has for each reason.
fn number(no: &No) -> i32 {
    match no {
        No::Connection => -6,
        No::Missing => -11,
        No::Wrong => -1,
        No::Refused(_) => -9,
    }
}

/// The lines of an answer, each with what it is called in the long form.
type Lines = Vec<(&'static str, String)>;

#[derive(Default)]
pub struct Rigctld {
    line: Vec<u8>,
    /// The one the program has chosen. The radio itself stays as it is.
    now: Vfo,
    /// Whether the program said that it names one with every command.
    names_vfo: bool,
    /// It asked whether it has to. Those that do also understand the longer answer to `\dump_state`.
    asked_vfo: bool,
}

impl Talk for Rigctld {
    fn hear(&mut self, bytes: &[u8], answer: &mut Vec<u8>, desk: &Desk) -> bool {
        self.line.extend(bytes);
        while let Some(end) = self.line.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.line.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            if !self.obey(line.trim(), answer, desk) {
                return false;
            }
        }
        // Nobody has that much to say in one line.
        self.line.len() < 4096
    }
}

/// Takes the next word off a line.
fn word<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let text = rest.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let (word, after) = text.split_at(end);
    *rest = after;
    (!word.is_empty()).then_some(word)
}

impl Rigctld {
    /// Does all commands of a line. False if the program says goodbye.
    fn obey(&mut self, line: &str, answer: &mut Vec<u8>, desk: &Desk) -> bool {
        let mut rest = line;
        loop {
            rest = rest.trim_start();
            let Some(mut first) = rest.chars().next() else {
                return true;
            };
            if first == '#' {
                return true;
            }
            // The sign before a command asks for the long form, and stands between its parts.
            let mut between = None;
            if "+;|,".contains(first) {
                between = Some(if first == '+' { '\n' } else { first });
                rest = &rest[1..];
                match rest.chars().next() {
                    Some(next) => first = next,
                    None => return true,
                }
            }
            let begin = rest;
            let known = if first == '\\' {
                rest = &rest[1..];
                let name = word(&mut rest).unwrap_or_default();
                COMMANDS.iter().find(|c| c.1 == name)
            } else {
                rest = &rest[first.len_utf8()..];
                let short = |c: &&(char, &str, usize, usize)| c.0 == first && first.is_ascii();
                COMMANDS.iter().find(short)
            };
            let Some(&(_, name, least, most)) = known else {
                desk.note(line);
                answer.extend(b"RPRT -4\n");
                return true;
            };
            if name == "quit" {
                answer.extend(b"RPRT 0\n");
                return false;
            }
            let mut words: Vec<&str> = Vec::new();
            // The name of a VFO before everything else, as the option --vfo has it.
            let before = rest;
            let mut at = self.now;
            if ![
                "set_vfo",
                "get_vfo_info",
                "send_morse",
                "send_cmd",
                "send_cmd_rx",
            ]
            .contains(&name)
                && let Some(named) = word(&mut rest).and_then(|w| vfo(w, self.now))
            {
                at = named;
            } else {
                rest = before;
            }
            if most == REST {
                words.push(rest.trim());
                rest = "";
            }
            while words.len() < most.min(8) {
                let before = rest;
                let Some(next) = word(&mut rest) else { break };
                // A second word is optional, and could be the next command.
                let is_next = words.len() >= least
                    && next.parse::<f64>().is_err()
                    && vfo(next, self.now).is_none();
                if is_next {
                    rest = before;
                    break;
                }
                words.push(next);
                if next == "?" {
                    break;
                }
            }
            desk.note(begin[..begin.len() - rest.len()].trim());
            let done = match words.len() < least || (least > 0 && words[0].is_empty()) {
                true => Err(No::Wrong),
                false => self.run(name, at, &words, desk),
            };
            let sets = matches!(&done, Ok(lines) if lines.is_empty());
            match between {
                Some(between) => {
                    let mut text = format!("{name}:");
                    if !words.is_empty() {
                        text += &format!(" {}", words.join(" "));
                    }
                    let code = done.as_ref().err().map_or(0, number);
                    for (label, value) in done.unwrap_or_default() {
                        text.push(between);
                        if !label.is_empty() {
                            text += &format!("{label}: ");
                        }
                        text += &value;
                    }
                    text += &format!("{between}RPRT {code}\n");
                    answer.extend(text.as_bytes());
                }
                None => match done {
                    Ok(lines) => {
                        for (_, value) in lines {
                            answer.extend(format!("{value}\n").as_bytes());
                        }
                        // Two that end like a change although they answer something.
                        let lists = words.first() == Some(&"?") || name == "get_lock_mode";
                        if sets || (lists && name != "get_level" && name != "get_func") {
                            answer.extend(b"RPRT 0\n");
                        }
                    }
                    Err(no) => answer.extend(format!("RPRT {}\n", number(&no)).as_bytes()),
                },
            }
        }
    }

    fn run(&mut self, name: &str, at: Vfo, words: &[&str], desk: &Desk) -> Done<Lines> {
        let one = |label, value: String| Ok(vec![(label, value)]);
        let real = |text: &str| {
            text.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or(No::Wrong)
        };
        let done = |done: Done| done.map(|()| Vec::new());
        match name {
            "set_freq" => done(desk.tune(at, real(words[0])?)),
            "get_freq" => one("Frequency", format!("{:.0}", desk.frequency(at)?)),
            "set_mode" => {
                if words[0] == "?" {
                    return one("", list(MODES.iter().map(|m| m.0)));
                }
                done(set_mode(at, words, desk))
            }
            "get_mode" => {
                let (mode, width) = mode_of(&desk.connected()?);
                Ok(vec![("Mode", mode), ("Passband", width.to_string())])
            }
            "set_vfo" => {
                if words[0] == "?" {
                    return one("", "VFOA VFOB Main Sub currVFO ".into());
                }
                let wanted = vfo(words[0], self.now).ok_or(No::Wrong)?;
                if wanted == Vfo::B {
                    desk.frequency(wanted)?;
                }
                self.now = wanted;
                Ok(Vec::new())
            }
            "get_vfo" => one("VFO", label(self.now).into()),
            "set_ptt" => match words[0] {
                "0" => done(desk.key(false, false)),
                "1" | "2" => done(desk.key(true, false)),
                "3" => done(desk.key(true, true)),
                _ => Err(No::Wrong),
            },
            "get_ptt" => one(
                "PTT",
                u8::from(desk.connected()?.status.sending).to_string(),
            ),
            "get_dcd" => {
                let radio = desk.connected()?;
                let heard = radio.value("s").ok_or(No::Missing)? > -54.0;
                one("DCD", u8::from(heard).to_string())
            }
            "set_split_vfo" => {
                let on = match words[0] {
                    "0" => false,
                    "1" => true,
                    _ => return Err(No::Wrong),
                };
                // It always listens to the first and sends on the second.
                let sends = words.get(1).map(|w| vfo(w, self.now).ok_or(No::Wrong));
                if on && sends.transpose()? == Some(Vfo::A) {
                    return Err(No::Wrong);
                }
                done(desk.split(on))
            }
            "get_split_vfo" => {
                let on = desk.connected()?.is_split();
                let sends = if on { "VFOB" } else { "VFOA" };
                Ok(vec![
                    ("Split", u8::from(on).to_string()),
                    ("TX VFO", sends.into()),
                ])
            }
            "set_split_freq" => done(desk.tune(Vfo::B, real(words[0])?)),
            "get_split_freq" => one("TX Frequency", format!("{:.0}", sends_on(desk)?)),
            "set_split_mode" => done(set_mode(Vfo::B, words, desk)),
            "get_split_mode" => {
                let (mode, width) = mode_of(&desk.connected()?);
                Ok(vec![("TX Mode", mode), ("TX Passband", width.to_string())])
            }
            "set_split_freq_mode" => {
                desk.tune(Vfo::B, real(words[0])?)?;
                done(set_mode(Vfo::B, &words[1..], desk))
            }
            "get_split_freq_mode" => {
                let (mode, width) = mode_of(&desk.connected()?);
                Ok(vec![
                    ("TX Frequency", format!("{:.0}", sends_on(desk)?)),
                    ("TX Mode", mode),
                    ("TX Passband", width.to_string()),
                ])
            }
            "set_level" => {
                let radio = desk.connected()?;
                if words[0] == "?" {
                    return one("", list(levels(&radio, true).map(|l| l.0)));
                }
                done(set_level(&radio, words, desk))
            }
            "get_level" => {
                let radio = desk.connected()?;
                if words[0] == "?" {
                    return one("", list(levels(&radio, false).map(|l| l.0)));
                }
                one("", level(&radio, words[0])?)
            }
            "set_func" => {
                let radio = desk.connected()?;
                if words[0] == "?" {
                    return one("", list(functions(&radio, true).map(|f| f.0)));
                }
                done(set_function(&radio, words, desk))
            }
            "get_func" => {
                let radio = desk.connected()?;
                if words[0] == "?" {
                    return one("", list(functions(&radio, false).map(|f| f.0)));
                }
                let on = function(&radio, words[0])?;
                one("", u8::from(on).to_string())
            }
            "set_parm" | "get_parm" if words[0] == "?" => one("", String::new()),
            "set_rit" => {
                desk.set("rit_offset", real(words[0])?)?;
                done(desk.set("rit", f64::from(real(words[0])? != 0.0)))
            }
            "get_rit" => one("RIT", offset(&desk.connected()?, "rit")?),
            "set_xit" => {
                desk.set("rit_offset", real(words[0])?)?;
                done(desk.set("xit", f64::from(real(words[0])? != 0.0)))
            }
            "get_xit" => one("XIT", offset(&desk.connected()?, "xit")?),
            "set_ant" => {
                let place = words[0].trim_start_matches("ANT");
                let place = real(place)?;
                // As a number it is one bit for each.
                let place = match words[0].starts_with("ANT") {
                    true => place - 1.0,
                    false if place >= 1.0 => place.log2(),
                    false => return Err(No::Wrong),
                };
                done(desk.set("antenna", place.floor()))
            }
            "get_ant" => {
                let radio = desk.connected()?;
                let (_, place) = radio.choices("antenna").ok_or(No::Missing)?;
                let name = format!("ANT{}", place + 1);
                Ok(vec![
                    ("AntCurr", name.clone()),
                    ("Option", "0".into()),
                    ("AntTx", name.clone()),
                    ("AntRx", name),
                ])
            }
            "vfo_op" => {
                let radio = desk.connected()?;
                if words[0] == "?" {
                    return one("", list(deeds(&radio).map(|d| d.0)));
                }
                let deed = DEEDS.iter().find(|d| d.0 == words[0]).ok_or(No::Missing)?;
                done(desk.set(deed.2, 1.0))
            }
            "get_info" => one(
                "Info",
                format!("{} through Perfect SDR", desk.connected()?.name()),
            ),
            "send_morse" => done(desk.morse(words[0])),
            "stop_morse" => done(desk.stop_morse()),
            "wait_morse" => match desk.connected()?.status.portrait.morse {
                true => Ok(Vec::new()),
                false => Err(No::Missing),
            },
            "send_cmd" | "send_cmd_rx" => one("Reply", desk.raw(words[0])?),
            "power2mW" | "mW2power" => {
                let (value, most) = (real(words[0])?, most_power(&desk.connected()?));
                one(
                    "Power",
                    match name {
                        "power2mW" => format!("{:.0}", value * most * 1000.0),
                        _ => format!("{:.6}", value / 1000.0 / most),
                    },
                )
            }
            "get_lock_mode" => one("Locked", "0".into()),
            "set_lock_mode" if words[0] == "0" => Ok(Vec::new()),
            // The radio stays on.
            "get_powerstat" => {
                let on = desk.radio().is_connected();
                one("Power Status", u8::from(on).to_string())
            }
            "set_powerstat" if words[0] == "1" => Ok(Vec::new()),
            "pause" => Ok(Vec::new()),
            "chk_vfo" => {
                self.asked_vfo = true;
                one("ChkVFO", u8::from(self.names_vfo).to_string())
            }
            "set_vfo_opt" => {
                self.names_vfo = words[0] == "1";
                Ok(Vec::new())
            }
            "get_vfo_list" => one("VFOs", "VFOA VFOB Main Sub currVFO ".into()),
            "get_modes" => {
                let radio = desk.connected()?;
                one("Modes", list(modes(&radio).map(|m| m.0)))
            }
            "get_vfo_info" => {
                let at = vfo(words[0], self.now).ok_or(No::Wrong)?;
                let radio = desk.connected()?;
                let (mode, width) = mode_of(&radio);
                Ok(vec![
                    ("Freq", format!("{:.0}", desk.frequency(at)?)),
                    ("Mode", mode),
                    ("Width", width.to_string()),
                    ("Split", u8::from(radio.is_split()).to_string()),
                    ("SatMode", "0".into()),
                ])
            }
            "get_rig_info" => {
                let radio = desk.connected()?;
                let (mode, width) = mode_of(&radio);
                let split = radio.is_split();
                let line = |name, vfo, hears: bool, sends: bool| {
                    let hz = desk.frequency(vfo).unwrap_or(0.0);
                    let (hears, sends) = (u8::from(hears), u8::from(sends));
                    format!(
                        "VFO={name} Freq={hz:.0} Mode={mode} Width={width} RX={hears} TX={sends}"
                    )
                };
                Ok(vec![
                    ("", line("VFOA", Vfo::A, true, !split)),
                    ("", line("VFOB", Vfo::B, false, split)),
                    ("", format!("Split={} SatMode=0", u8::from(split))),
                    ("", format!("Rig={}", radio.name())),
                    ("", "App=Perfect SDR".into()),
                ])
            }
            "dump_caps" => {
                let radio = desk.connected()?;
                Ok(vec![
                    ("", format!("Model name:\t{}", radio.name())),
                    ("", "Mfg name:\tPerfect SDR".into()),
                    (
                        "",
                        format!("Mode list: {}", list(modes(&radio).map(|m| m.0))),
                    ),
                    (
                        "",
                        format!("Get level: {}", list(levels(&radio, false).map(|l| l.0))),
                    ),
                    (
                        "",
                        format!(
                            "Get functions: {}",
                            list(functions(&radio, false).map(|f| f.0))
                        ),
                    ),
                ])
            }
            "dump_state" => Ok(self.state(&desk.radio())),
            _ => Err(No::Missing),
        }
    }

    /// Everything a client of Hamlib wants to know about a radio before it speaks to it.
    fn state(&self, radio: &Radio) -> Lines {
        fn mask(bits: impl Iterator<Item = u32>) -> u64 {
            bits.fold(0, |all, bit| all | 1 << bit)
        }
        // A program that comes before the radio must not think that there will be none.
        let told: Vec<_> = match radio.is_connected() {
            true => modes(radio).collect(),
            false => MODES.iter().collect(),
        };
        let all = mask(told.iter().map(|m| m.2));
        let most = most_power(radio) * 1000.0;
        // The two VFOs.
        let vfos = "0x3";
        let mut lines = vec![
            // The version of this answer, a model that is none, and a region that is none.
            "1".to_string(),
            "2".into(),
            "0".into(),
            // Where it listens and where it sends: from, to, modes, power, VFOs and antennas.
            format!("1000.000000 1000000000000.000000 {all:#x} -1 -1 {vfos} 0x1"),
            "0 0 0 0 0 0 0".into(),
        ];
        if radio.status.portrait.keys {
            lines.push(format!(
                "1000.000000 1000000000000.000000 {all:#x} 0 {most:.0} {vfos} 0x1"
            ));
        }
        lines.push("0 0 0 0 0 0 0".into());
        // The steps it can be tuned in.
        lines.extend([format!("{all:#x} 1"), "0 0".into()]);
        // The filters.
        let widths = told
            .iter()
            .map(|m| format!("{:#x} {}", 1u32 << m.2, usual_width(Some(m.1))));
        lines.extend(widths);
        lines.push("0 0".into());
        let range = |name: &str| match radio.control(name).map(|c| &c.kind) {
            Some(Kind::Level { high, .. }) => *high as i64,
            _ => 0,
        };
        let steps = |name: &str| {
            let (all, _) = radio.choices(name).unwrap_or_default();
            let all: Vec<_> = all
                .iter()
                .enumerate()
                .map(|(i, n)| decibels(n, i))
                .filter(|d| *d > 0)
                .map(|d| d.to_string())
                .collect();
            if all.is_empty() {
                "0".into()
            } else {
                all.join(" ") + " "
            }
        };
        let shift = |name: &str| match radio.control(name).is_some() {
            true => range("rit_offset"),
            false => 0,
        };
        lines.extend([
            shift("rit").to_string(),
            shift("xit").to_string(),
            range("shift").to_string(),
            // What it tells by itself.
            "0".into(),
            steps("preamp"),
            steps("att"),
            format!("{:#x}", mask(functions(radio, false).map(|f| f.1))),
            format!("{:#x}", mask(functions(radio, true).map(|f| f.1))),
            format!("{:#x}", mask(levels(radio, false).map(|l| l.1))),
            format!("{:#x}", mask(levels(radio, true).map(|l| l.1))),
            "0x0".into(),
            "0x0".into(),
        ]);
        if self.asked_vfo {
            lines.extend([
                format!("vfo_ops={:#x}", mask(deeds(radio).map(|d| d.1))),
                format!("ptt_type={:#x}", u8::from(radio.status.portrait.keys)),
                "targetable_vfo=0x0".into(),
                "has_set_vfo=1".into(),
                "has_get_vfo=1".into(),
                "has_set_freq=1".into(),
                "has_get_freq=1".into(),
                "has_set_conf=0".into(),
                "has_get_conf=0".into(),
                "has_power2mW=1".into(),
                "has_mW2power=1".into(),
                "timeout=1000".into(),
                "rig_model=2".into(),
                "done".into(),
            ]);
        }
        lines.into_iter().map(|l| ("", l)).collect()
    }
}

fn list(names: impl Iterator<Item = &'static str>) -> String {
    names.map(|n| format!("{n} ")).collect()
}

/// The highest power in watts. A radio that only knows percent has 100 W for most people.
fn most_power(radio: &Radio) -> f64 {
    match radio.control("power").map(|c| &c.kind) {
        Some(Kind::Level { high, .. }) if *high > 0.0 => *high,
        _ => 100.0,
    }
}

fn modes(radio: &Radio) -> impl Iterator<Item = &'static (&'static str, Plain, u32)> {
    let own: Vec<_> = radio
        .status
        .portrait
        .modes
        .iter()
        .filter_map(|m| crate::modes::plain(m))
        .collect();
    MODES.iter().filter(move |m| own.contains(&m.1))
}

fn levels(
    radio: &Radio,
    settable: bool,
) -> impl Iterator<Item = &'static (&'static str, u32, &'static str, As)> {
    LEVELS.iter().filter(move |l| {
        let control = radio.control(l.2);
        control.is_some_and(|c| c.settable || !settable)
    })
}

fn functions(
    radio: &Radio,
    settable: bool,
) -> impl Iterator<Item = &'static (&'static str, u32, &'static str)> {
    FUNCTIONS.iter().filter(move |f| {
        let control = radio.control(f.2);
        let there = control.is_some_and(|c| c.settable || !settable);
        there && (f.2 != "break_in" || place_of(radio, f.0).is_some())
    })
}

fn deeds(radio: &Radio) -> impl Iterator<Item = &'static (&'static str, u32, &'static str)> {
    DEEDS.iter().filter(|d| radio.control(d.2).is_some())
}

/// What the second frequency is for: where it sends in split.
fn sends_on(desk: &Desk) -> Done<f64> {
    let radio = desk.connected()?;
    match radio.is_split() {
        true => desk.frequency(Vfo::B),
        false => desk.frequency(Vfo::B).or(desk.frequency(Vfo::A)),
    }
}

fn mode_of(radio: &Radio) -> (String, u32) {
    let plain = radio.plain();
    let known = MODES.iter().find(|m| Some(m.1) == plain);
    let name = known.map_or(radio.mode(), |m| m.0);
    let own = radio.value("width").filter(|w| *w >= 1.0);
    (
        name.into(),
        own.map_or(usual_width(plain), |w| w.round() as u32),
    )
}

fn set_mode(at: Vfo, words: &[&str], desk: &Desk) -> Done {
    let known = MODES.iter().find(|m| m.0 == words[0]).ok_or(No::Wrong)?;
    let radio = desk.connected()?;
    if at == Vfo::B {
        // The radio only tells and takes the mode of the first. In split both have the same.
        let same = |m: Plain| crate::modes::named(&radio.status.portrait.modes, m);
        return match same(known.1).map(|m| m.as_str()) == Some(radio.mode()) {
            true => Ok(()),
            false => Err(No::Missing),
        };
    }
    desk.choose(known.1)?;
    // 0 is the usual width, and -1 the one it has.
    let width = words.get(1).and_then(|w| w.parse::<f64>().ok());
    if let Some(width) = width.filter(|w| *w > 0.0)
        && radio.control("width").is_some_and(|c| c.settable)
    {
        desk.set("width", width)?;
    }
    Ok(())
}

/// The number in the name of a choice, such as "12 dB". Without one it is what most have.
fn decibels(name: &str, place: usize) -> i64 {
    let digits: String = name
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    match digits.parse() {
        Ok(number) if name.contains("dB") => number,
        _ => place as i64 * 10,
    }
}

fn level(radio: &Radio, name: &str) -> Done<String> {
    let &(_, _, control, how) = LEVELS.iter().find(|l| l.0 == name).ok_or(No::Wrong)?;
    let value = || radio.value(control).ok_or(No::Missing);
    Ok(match how {
        As::Part => format!("{:.6}", radio.part(control).ok_or(No::Missing)?),
        As::Whole => format!("{:.0}", value()?),
        As::Number => format!("{:.6}", value()?),
        As::Decibels => {
            let (all, place) = radio.choices(control).ok_or(No::Missing)?;
            let name = all.get(place).ok_or(No::Missing)?;
            decibels(name, place).to_string()
        }
        As::Agc => {
            let (all, place) = radio.choices(control).ok_or(No::Missing)?;
            let name = all.get(place).ok_or(No::Missing)?.to_lowercase();
            let known = AGC.iter().find(|a| a.1.contains(&name.as_str()));
            known.map_or(6, |a| a.0).to_string()
        }
    })
}

fn set_level(radio: &Radio, words: &[&str], desk: &Desk) -> Done {
    let &(_, _, control, how) = LEVELS.iter().find(|l| l.0 == words[0]).ok_or(No::Wrong)?;
    let value = words.get(1).and_then(|w| w.parse::<f64>().ok());
    let value = value.filter(|v| v.is_finite()).ok_or(No::Wrong)?;
    let value = match how {
        As::Part => radio.of(control, value)?,
        As::Whole | As::Number => value,
        As::Decibels => {
            let all = radio.names(control).ok_or(No::Missing)?;
            let mut all = all.iter().enumerate();
            let place = all.position(|(i, n)| decibels(n, i) == value as i64);
            place.ok_or(No::Wrong)? as f64
        }
        As::Agc => {
            let all = radio.names(control).ok_or(No::Missing)?;
            let known = AGC.iter().find(|a| f64::from(a.0) == value);
            let (_, names) = known.ok_or(No::Wrong)?;
            let place = |n: &String| names.contains(&n.to_lowercase().as_str());
            all.iter().position(place).ok_or(No::Missing)? as f64
        }
    };
    desk.set(control, value)
}

/// Which choice of the break-in goes with a function that Hamlib has for each.
fn place_of(radio: &Radio, name: &str) -> Option<usize> {
    let all = radio.names("break_in")?;
    let words: &[&str] = match name {
        "FBKIN" => &["full"],
        _ => &["semi", "on"],
    };
    all.iter()
        .position(|n| words.contains(&n.to_lowercase().as_str()))
}

fn function(radio: &Radio, name: &str) -> Done<bool> {
    let known = FUNCTIONS.iter().find(|f| f.0 == name).ok_or(No::Wrong)?;
    if known.2 == "break_in" {
        let (_, now) = radio.choices(known.2).ok_or(No::Missing)?;
        return Ok(place_of(radio, name).ok_or(No::Missing)? == now);
    }
    Ok(radio.value(known.2).ok_or(No::Missing)? > 0.0)
}

fn set_function(radio: &Radio, words: &[&str], desk: &Desk) -> Done {
    let known = FUNCTIONS
        .iter()
        .find(|f| f.0 == words[0])
        .ok_or(No::Wrong)?;
    let on = match words.get(1) {
        Some(&"0") => false,
        Some(&"1") => true,
        _ => return Err(No::Wrong),
    };
    if known.2 == "break_in" {
        let place = place_of(radio, words[0]).ok_or(No::Missing)?;
        // Switching off what is not on changes nothing.
        return match on || function(radio, words[0])? {
            true => desk.set(known.2, if on { place as f64 } else { 0.0 }),
            false => Ok(()),
        };
    }
    desk.set(known.2, on.into())
}

fn offset(radio: &Radio, switch: &str) -> Done<String> {
    let offset = radio.value("rit_offset").ok_or(No::Missing)?;
    let on = radio.is_on(switch);
    Ok(format!("{:.0}", if on { offset } else { 0.0 }))
}
