// SPDX-License-Identifier: MPL-2.0

//! The client for rigctld, as its manual page describes it. Other programs offer the same protocol.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use perfect_sdr_wait::arrives;

use crate::definition::{Control, Kind, When, known, like};
use crate::link::{Link, Portrait};
use crate::{Error, RadioMode, Result, host_and_port, lost};

pub const PORT: u16 = 4532;

/// Hamlib itself waits for a slow radio and tries several times.
const TIMEOUT: Duration = Duration::from_secs(6);

pub struct Rigctld {
    stream: BufReader<TcpStream>,
    /// The server was started with `--vfo` and wants to know which one is meant.
    vfo: &'static str,
    controls: Vec<Control>,
    modes: Vec<String>,
}

/// Its values: what we call them, what Hamlib calls them, and their lowest and highest value there and here.
type Level = (&'static str, &'static str, (f64, f64), (f64, f64));
const LEVELS: &[Level] = &[
    ("af", "AF", (0.0, 1.0), (0.0, 100.0)),
    ("rf", "RF", (0.0, 1.0), (0.0, 100.0)),
    ("squelch", "SQL", (0.0, 1.0), (0.0, 100.0)),
    ("mic", "MICGAIN", (0.0, 1.0), (0.0, 100.0)),
    ("power", "RFPOWER", (0.0, 1.0), (0.0, 100.0)),
    ("speed", "KEYSPD", (4.0, 60.0), (4.0, 60.0)),
    ("pitch", "CWPITCH", (300.0, 1200.0), (300.0, 1200.0)),
    ("compression", "COMP", (0.0, 1.0), (0.0, 100.0)),
    ("monitor_level", "MONITOR_GAIN", (0.0, 1.0), (0.0, 100.0)),
    ("nr_level", "NR", (0.0, 1.0), (0.0, 100.0)),
    ("nb_level", "NB", (0.0, 1.0), (0.0, 100.0)),
];
const METERS: &[Level] = &[
    ("power_out", "RFPOWER_METER", (0.0, 1.0), (0.0, 100.0)),
    ("swr", "SWR", (1.0, 10.0), (1.0, 10.0)),
    ("alc", "ALC", (0.0, 1.0), (0.0, 100.0)),
    ("comp", "COMP_METER", (0.0, 30.0), (0.0, 30.0)),
    ("volts", "VD_METER", (0.0, 20.0), (0.0, 20.0)),
    ("amps", "ID_METER", (0.0, 30.0), (0.0, 30.0)),
];
const SWITCHES: &[(&str, &str)] = &[
    ("nb", "NB"),
    ("nr", "NR"),
    ("notch", "ANF"),
    ("compressor", "COMP"),
    ("monitor", "MON"),
    ("vox", "VOX"),
    ("tuner", "TUNER"),
    ("rit", "RIT"),
    ("xit", "XIT"),
    ("lock", "LOCK"),
];
/// The speeds of the AGC and their numbers.
const AGC: &[(&str, &str)] = &[
    ("Off", "0"),
    ("Fast", "2"),
    ("Mid", "5"),
    ("Slow", "3"),
    ("Auto", "6"),
];
const ACTIONS: &[(&str, &str)] = &[
    ("swap", "XCHG"),
    ("equal", "CPY"),
    ("band_up", "BAND_UP"),
    ("band_down", "BAND_DOWN"),
    ("tune", "TUNE"),
];

/// From one range to another.
fn scale(value: f64, from: (f64, f64), to: (f64, f64)) -> f64 {
    to.0 + (value - from.0) / (from.1 - from.0) * (to.1 - to.0)
}

/// A control with one of the names every radio uses.
fn control(name: &str, kind: Kind) -> Control {
    let label = known(name).map_or(name, |k| k.0);
    Control {
        name: name.into(),
        label: label.into(),
        settable: !matches!(kind, Kind::Meter { .. }),
        kind,
    }
}

impl Rigctld {
    pub fn connect(address: &str) -> Result<Self> {
        let (host, port) = host_and_port(address, PORT)?;
        let mut last = lost(format!("{host} is unknown"));
        let places = (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|_| last.clone())?;
        for place in places {
            match TcpStream::connect_timeout(&place, Duration::from_secs(3)) {
                Ok(stream) => return Self::greet(stream),
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                    last = lost(format!("rigctld does not run on {host}, port {port}"));
                }
                Err(e) => last = lost(e),
            }
        }
        Err(last)
    }

    fn greet(stream: TcpStream) -> Result<Self> {
        stream.set_nodelay(true).map_err(lost)?;
        stream.set_read_timeout(Some(TIMEOUT)).map_err(lost)?;
        stream.set_write_timeout(Some(TIMEOUT)).map_err(lost)?;
        let mut link = Self {
            stream: BufReader::new(stream),
            vfo: "",
            controls: Vec::new(),
            modes: Vec::new(),
        };
        // Has to come first: with --vfo the server reads the other commands differently. The answer is 1, or
        // CHKVFO 1 in some versions. Programs that only imitate rigctld may not know it.
        match link.ask("\\chk_vfo") {
            Ok(answer) if answer.ends_with('1') => link.vfo = " currVFO",
            Ok(_) | Err(Error::Rejected) => {}
            Err(e) => return Err(e),
        }
        link.find_controls()?;
        Ok(link)
    }

    /// What Hamlib can do with this radio.
    fn find_controls(&mut self) -> Result<()> {
        let (read, set) = (self.list("l")?, self.list("L")?);
        let has = |all: &[String], name: &str| all.iter().any(|a| a == name);
        let (switches, actions) = (self.list("U")?, self.list("G")?);
        self.modes = self.list("M")?;
        let mut all = vec![
            control("b", Kind::Frequency),
            control("split", Kind::Switch),
        ];
        for (name, theirs, _, (low, high)) in METERS {
            if has(&read, theirs) {
                let unit = known(name).map_or("", |k| k.2).into();
                all.push(control(
                    name,
                    Kind::Meter {
                        low: *low,
                        high: *high,
                        unit,
                    },
                ));
            }
        }
        for (name, theirs, _, (low, high)) in LEVELS {
            if has(&set, theirs) {
                let unit = match known(name).map_or("", |k| k.2) {
                    "" => "%".into(),
                    unit => unit.into(),
                };
                let step = 1.0;
                all.push(control(
                    name,
                    Kind::Level {
                        low: *low,
                        high: *high,
                        step,
                        unit,
                    },
                ));
            }
        }
        if has(&set, "AGC") {
            let names = AGC.iter().map(|a| a.0.to_string()).collect();
            all.push(control("agc", Kind::Choice(names)));
        }
        for (name, theirs) in SWITCHES {
            if has(&switches, theirs) {
                all.push(control(name, Kind::Switch));
            }
        }
        if has(&switches, "RIT") {
            let (low, high, step, unit) = (-9999.0, 9999.0, 10.0, "Hz".into());
            all.push(control(
                "rit_offset",
                Kind::Level {
                    low,
                    high,
                    step,
                    unit,
                },
            ));
        }
        for (name, theirs) in ACTIONS {
            if has(&actions, theirs) {
                all.push(control(name, Kind::Action));
            }
        }
        self.controls = all;
        Ok(())
    }

    /// The names a command takes. Programs that only imitate rigctld may know no such list.
    fn list(&mut self, command: &str) -> Result<Vec<String>> {
        // None of the questions touches the radio, and this one works with and without --vfo.
        match self.ask(&format!("{command}{} ?", self.vfo)) {
            Ok(names) => {
                // Where something could be set, the usual confirmation follows.
                if command.chars().all(char::is_uppercase) && self.line()? != "RPRT 0" {
                    return Ok(Vec::new());
                }
                Ok(names.split_whitespace().map(str::to_string).collect())
            }
            Err(Error::Rejected) => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn number(&mut self, command: &str) -> Result<Option<f64>> {
        let answer = self.ask(command)?;
        Ok(answer.parse().ok().filter(|n: &f64| n.is_finite()))
    }

    fn tell(&mut self, command: &str) -> Result<()> {
        self.ask(command).map(|_| ())
    }

    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        match self.stream.read_line(&mut line) {
            Ok(0) => Err(lost("rigctld has closed the connection")),
            Ok(_) => {
                crate::trace::heard(&line);
                Ok(line.trim().to_string())
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Err(lost("rigctld does not answer"))
            }
            Err(e) => Err(lost(e)),
        }
    }

    /// Sends a command and returns the first line of the answer.
    fn ask(&mut self, command: &str) -> Result<String> {
        crate::trace::sent(command);
        let stream = self.stream.get_mut();
        stream
            .write_all(format!("{command}\n").as_bytes())
            .map_err(lost)?;
        let answer = self.line()?;
        match answer.strip_prefix("RPRT ") {
            None | Some("0") => Ok(answer),
            // The codes of Hamlib for a radio that is off or not plugged in: IO error, timeout, broken bus.
            Some("-5" | "-6" | "-13" | "-14") => {
                Err(lost("rigctld runs, but the radio does not answer it"))
            }
            Some(_) => Err(Error::Rejected),
        }
    }
}

impl Link for Rigctld {
    fn portrait(&self) -> Portrait {
        Portrait {
            controls: self.controls.clone(),
            modes: self.modes.clone(),
            keys: true,
            has_two_keys: true,
            morse: true,
            raw: true,
            ..Default::default()
        }
    }

    fn frequency(&mut self) -> Result<Option<f64>> {
        let hz = self.number(&format!("f{}", self.vfo))?;
        match hz.filter(|hz| *hz >= 0.0) {
            None => Err(lost("this is no rigctld")),
            hz => Ok(hz),
        }
    }

    fn mode(&mut self) -> Result<Option<RadioMode>> {
        let name = self.ask(&format!("m{}", self.vfo))?;
        // The width of the filter.
        self.line()?;
        Ok(Some(RadioMode {
            like: like(&name),
            name,
        }))
    }

    fn sending(&mut self) -> Result<Option<bool>> {
        Ok(self.number(&format!("t{}", self.vfo))?.map(|n| n != 0.0))
    }

    fn when(&self, name: &str) -> When {
        match name {
            "volts" => When::Always,
            _ if METERS.iter().any(|m| m.0 == name) => When::Sending,
            _ => When::Always,
        }
    }

    fn value(&mut self, name: &str) -> Result<Option<f64>> {
        let vfo = self.vfo;
        if let Some((_, theirs, from, to)) = LEVELS.iter().chain(METERS).find(|l| l.0 == name) {
            let value = self.number(&format!("l{vfo} {theirs}"))?;
            return Ok(value.map(|v| scale(v, *from, *to)));
        }
        if let Some((_, theirs)) = SWITCHES.iter().find(|s| s.0 == name) {
            return self.number(&format!("u{vfo} {theirs}"));
        }
        match name {
            "s" => self.number(&format!("l{vfo} STRENGTH")),
            "b" => self.number(&format!("i{vfo}")),
            "split" => {
                let split = self.number(&format!("s{vfo}"))?;
                // Which one transmits.
                self.line()?;
                Ok(split)
            }
            "agc" => {
                let speed = self.ask(&format!("l{vfo} AGC"))?;
                Ok(AGC.iter().position(|a| a.1 == speed).map(|i| i as f64))
            }
            "rit_offset" => self.number(&format!("j{vfo}")),
            _ => Err(Error::Rejected),
        }
    }

    fn set_frequency(&mut self, hz: f64) -> Result<()> {
        self.tell(&format!("F{} {hz:.0}", self.vfo))
    }

    fn set_mode(&mut self, name: &str) -> Result<()> {
        // -1 leaves the filter as it is. Other names than those of Hamlib are the ones on the radios.
        let name = match name.to_uppercase().as_str() {
            "USB-D" | "DATA-U" | "DIGU" => "PKTUSB".into(),
            "LSB-D" | "DATA-L" | "DIGL" => "PKTLSB".into(),
            "FM-D" | "DATA-FM" => "PKTFM".into(),
            "CW-R" => "CWR".into(),
            plain => plain.to_string(),
        };
        if name.is_empty() || !name.chars().all(char::is_alphanumeric) {
            return Err(Error::Rejected);
        }
        self.tell(&format!("M{} {name} -1", self.vfo))
    }

    fn set(&mut self, name: &str, value: f64) -> Result<()> {
        let vfo = self.vfo;
        if let Some((_, theirs, there, here)) = LEVELS.iter().find(|l| l.0 == name) {
            let value = scale(value.clamp(here.0, here.1), *here, *there);
            // Hamlib has whole numbers where ours are the same.
            return match there == here {
                true => self.tell(&format!("L{vfo} {theirs} {value:.0}")),
                false => self.tell(&format!("L{vfo} {theirs} {value:.3}")),
            };
        }
        let on = u8::from(value != 0.0);
        if let Some((_, theirs)) = SWITCHES.iter().find(|s| s.0 == name) {
            return self.tell(&format!("U{vfo} {theirs} {on}"));
        }
        if let Some((_, theirs)) = ACTIONS.iter().find(|a| a.0 == name) {
            return self.tell(&format!("G{vfo} {theirs}"));
        }
        match name {
            "b" => self.tell(&format!("I{vfo} {value:.0}")),
            "split" => {
                let other = if on == 1 { "VFOB" } else { "VFOA" };
                self.tell(&format!("S{vfo} {on} {other}"))
            }
            "agc" => {
                let (_, speed) = AGC.get(value as usize).ok_or(Error::Rejected)?;
                self.tell(&format!("L{vfo} AGC {speed}"))
            }
            "rit_offset" => self.tell(&format!("J{vfo} {value:.0}")),
            _ => Err(Error::Rejected),
        }
    }

    fn sends(&self, name: &str) -> bool {
        matches!(name, "vox" | "tune")
    }

    fn key(&mut self, on: bool, sound: bool) -> Result<()> {
        let vfo = self.vfo;
        // 3 takes the sound of the data socket. Many radios of Hamlib only know 1.
        if on && sound {
            match self.tell(&format!("T{vfo} 3")) {
                Err(Error::Rejected) => {}
                done => return done,
            }
        }
        self.tell(&format!("T{vfo} {}", u8::from(on)))
    }

    fn morse(&mut self, text: &str) -> Result<usize> {
        let end = text.char_indices().nth(20).map_or(text.len(), |c| c.0);
        let part: String = text[..end]
            .to_uppercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || " /?.,=+-".contains(*c))
            .collect();
        if !part.trim().is_empty() {
            self.tell(&format!("b{} {}", self.vfo, part.trim_end()))?;
        }
        Ok(end)
    }

    fn stop_morse(&mut self) -> Result<()> {
        self.tell("\\stop_morse")
    }

    /// A line for rigctld itself.
    fn raw(&mut self, text: &str) -> Result<String> {
        let text = text.trim();
        // It would close the connection, or take the next command for a part of this one.
        if text.is_empty() || text.contains(['\n', '\r']) || text.eq_ignore_ascii_case("q") {
            return Err(Error::Rejected);
        }
        let first = self.ask(text)?;
        let mut answer = vec![first];
        let wait = std::time::Duration::from_millis(150);
        let mut line = String::new();
        while (!self.stream.buffer().is_empty() || arrives(self.stream.get_ref(), wait).is_ok())
            && self.stream.read_line(&mut line).is_ok_and(|n| n > 0)
        {
            crate::trace::heard(&line);
            answer.push(line.trim().into());
            line.clear();
        }
        Ok(answer.join("\n"))
    }

    fn raw_sends(&self, text: &str) -> bool {
        // What is not known to be harmless might transmit, such as a command for the radio itself.
        const HARMLESS: &[&str] = &[
            "f", "m", "v", "l", "u", "s", "i", "x", "j", "z", "t", "r", "c", "d", "o", "n", "y",
            "e", "F", "M", "V", "L", "S", "I", "X", "J", "Z", "R", "C", "D", "O", "N", "Y", "E",
            "_",
        ];
        !HARMLESS.contains(&text.split_whitespace().next().unwrap_or(""))
    }
}
