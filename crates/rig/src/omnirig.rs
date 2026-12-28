// SPDX-License-Identifier: MPL-2.0

//! The client for OmniRig, a program for Windows that shares one radio among several others. Its interface is COM,
//! which the PowerShell of every Windows speaks: a small script there passes lines from us to OmniRig and back.

use std::collections::HashMap;
use std::io::Write;
use std::process::Child;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use crate::definition::{Control, Kind, known, like};
use crate::link::{Link, Portrait};
use crate::{Error, RadioMode, Result, lost};

/// Starting OmniRig itself takes a while.
#[cfg_attr(not(windows), allow(dead_code))]
const START: Duration = Duration::from_secs(20);
const TIMEOUT: Duration = Duration::from_secs(5);

/// The parameters of OmniRig that matter here, from the type library it brings along.
mod param {
    pub const FREQ: i64 = 0x2;
    pub const FREQ_A: i64 = 0x4;
    pub const FREQ_B: i64 = 0x8;
    pub const EQUAL: i64 = 0x2000;
    pub const SWAP: i64 = 0x4000;
    pub const SPLIT_ON: i64 = 0x8000;
    pub const SPLIT_OFF: i64 = 0x1_0000;
    pub const RIT_ON: i64 = 0x2_0000;
    pub const RIT_OFF: i64 = 0x4_0000;
    pub const XIT_ON: i64 = 0x8_0000;
    pub const XIT_OFF: i64 = 0x10_0000;
    pub const RECEIVE: i64 = 0x20_0000;
    pub const TRANSMIT: i64 = 0x40_0000;
}

const MODES: &[(&str, i64)] = &[
    ("CW", 0x80_0000),
    ("CW-R", 0x100_0000),
    ("USB", 0x200_0000),
    ("LSB", 0x400_0000),
    ("DIG-U", 0x800_0000),
    ("DIG-L", 0x1000_0000),
    ("AM", 0x2000_0000),
    ("FM", 0x4000_0000),
];

const SWITCHES: &[(&str, &str, i64, i64)] = &[
    ("split", "Split", param::SPLIT_ON, param::SPLIT_OFF),
    ("rit", "Rit", param::RIT_ON, param::RIT_OFF),
    ("xit", "Xit", param::XIT_ON, param::XIT_OFF),
];

/// Answers each line `get`, `set NAME NUMBER` and `raw HEX LENGTH` with one line.
const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
try { $omni = New-Object -ComObject OmniRig.OmniRigX } catch { [Console]::Out.WriteLine('missing'); exit }
$rig = if ('NUMBER' -eq '2') { $omni.Rig2 } else { $omni.Rig1 }
[Console]::Out.WriteLine('ready')
while ($null -ne ($line = [Console]::In.ReadLine())) {
  $w = $line.Split(' ')
  try {
    switch ($w[0]) {
      'get' {
        $v = @('Status', 'Freq', 'FreqA', 'FreqB', 'Mode', 'Split', 'Tx', 'Rit', 'Xit', 'ReadableParams', 'WriteableParams') |
          ForEach-Object { $_ + '=' + [string][long]$rig.$_ }
        $v += 'RigType=' + $rig.RigType
        $v += 'StatusStr=' + $rig.StatusStr
        [Console]::Out.WriteLine($v -join '|')
      }
      'set' {
        $name = $w[1]
        $rig.$name = [int]$w[2]
        [Console]::Out.WriteLine('ok')
      }
      default { [Console]::Out.WriteLine('no') }
    }
  } catch { [Console]::Out.WriteLine('no') }
}
"#;

pub struct OmniRig {
    child: Option<Child>,
    input: Box<dyn Write>,
    lines: Receiver<String>,
    /// The last answer to `get`.
    values: HashMap<String, String>,
    readable: i64,
    writeable: i64,
}

impl OmniRig {
    #[cfg(not(windows))]
    pub fn connect(_: u8) -> Result<Self> {
        Err(Error::Refused("OmniRig only exists for Windows".into()))
    }

    #[cfg(windows)]
    pub fn connect(number: u8) -> Result<Self> {
        use std::io::{BufRead, BufReader};
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};

        /// No black window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut child = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(script(number))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| lost(format!("PowerShell does not start: {e}")))?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(lost("PowerShell does not listen"));
        };
        let (sender, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(|l| l.ok()) {
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        Self::over(Some(child), Box::new(input), lines)
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn over(child: Option<Child>, input: Box<dyn Write>, lines: Receiver<String>) -> Result<Self> {
        let mut link = Self {
            child,
            input,
            lines,
            values: HashMap::new(),
            readable: 0,
            writeable: 0,
        };
        if link.line(START)? != "ready" {
            return Err(Error::Refused(
                "OmniRig is not installed on this computer".into(),
            ));
        }
        link.look()?;
        (link.readable, link.writeable) = (
            link.number("ReadableParams"),
            link.number("WriteableParams"),
        );
        Ok(link)
    }

    fn line(&mut self, time: Duration) -> Result<String> {
        match self.lines.recv_timeout(time) {
            Ok(line) => {
                crate::trace::heard(&line);
                Ok(line.trim().to_string())
            }
            Err(RecvTimeoutError::Timeout) => Err(lost("OmniRig does not answer")),
            Err(RecvTimeoutError::Disconnected) => Err(lost("OmniRig has ended")),
        }
    }

    fn ask(&mut self, command: &str) -> Result<String> {
        crate::trace::sent(command);
        self.input
            .write_all(format!("{command}\n").as_bytes())
            .and_then(|()| self.input.flush())
            .map_err(lost)?;
        self.line(TIMEOUT)
    }

    fn look(&mut self) -> Result<()> {
        let answer = self.ask("get")?;
        self.values = answer
            .split('|')
            .filter_map(|v| v.split_once('='))
            .map(|(name, value)| (name.to_string(), value.trim().to_string()))
            .collect();
        // The only state in which the radio answers it.
        if self.number("Status") != 4 {
            let reason = self.values.get("StatusStr").filter(|s| !s.is_empty());
            let reason = reason.map_or("no radio is set up", String::as_str);
            return Err(lost(format!(
                "OmniRig runs, but the radio does not answer it: {reason}"
            )));
        }
        Ok(())
    }

    fn number(&self, name: &str) -> i64 {
        self.values
            .get(name)
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    fn put(&mut self, name: &str, value: i64, param: i64) -> Result<()> {
        if self.writeable & param == 0 {
            return Err(Error::Rejected);
        }
        match self.ask(&format!("set {name} {value}"))?.as_str() {
            "ok" => Ok(()),
            _ => Err(Error::Rejected),
        }
    }
}

/// The script for one of the two radios.
#[cfg_attr(not(windows), allow(dead_code))]
fn script(number: u8) -> String {
    SCRIPT.replace("NUMBER", if number == 2 { "2" } else { "1" })
}

impl Drop for OmniRig {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Link for OmniRig {
    fn portrait(&self) -> Portrait {
        let mut controls = Vec::new();
        let mut add = |name: &str, kind| {
            controls.push(Control {
                name: name.into(),
                label: known(name).map_or(name, |k| k.0).into(),
                settable: true,
                kind,
            });
        };
        let can = |param| self.writeable & param != 0;
        if can(param::FREQ_B) {
            add("b", Kind::Frequency);
        }
        for (name, _, on, _) in SWITCHES {
            if can(*on) {
                add(name, Kind::Switch);
            }
        }
        for (name, param) in [("swap", param::SWAP), ("equal", param::EQUAL)] {
            if can(param) {
                add(name, Kind::Action);
            }
        }
        Portrait {
            name: self
                .values
                .get("RigType")
                .filter(|n| !n.is_empty())
                .cloned(),
            controls,
            modes: MODES
                .iter()
                .filter(|m| can(m.1))
                .map(|m| m.0.to_string())
                .collect(),
            keys: can(param::TRANSMIT),
            ..Default::default()
        }
    }

    fn frequency(&mut self) -> Result<Option<f64>> {
        self.look()?;
        let name = if self.readable & param::FREQ != 0 {
            "Freq"
        } else {
            "FreqA"
        };
        Ok(Some(self.number(name) as f64).filter(|hz| *hz > 0.0))
    }

    fn mode(&mut self) -> Result<Option<RadioMode>> {
        let mode = self.number("Mode");
        Ok(MODES.iter().find(|m| m.1 == mode).map(|m| RadioMode {
            name: m.0.into(),
            like: like(m.0),
        }))
    }

    fn sending(&mut self) -> Result<Option<bool>> {
        let known = self.readable & (param::TRANSMIT | param::RECEIVE) != 0;
        Ok(known.then(|| self.number("Tx") == param::TRANSMIT))
    }

    fn value(&mut self, name: &str) -> Result<Option<f64>> {
        if name == "b" && self.readable & param::FREQ_B != 0 {
            return Ok(Some(self.number("FreqB") as f64));
        }
        let (_, theirs, on, _) = SWITCHES
            .iter()
            .find(|s| s.0 == name)
            .ok_or(Error::Rejected)?;
        let known = self.readable & on != 0;
        Ok(known.then(|| f64::from(self.number(theirs) == *on)))
    }

    fn set_frequency(&mut self, hz: f64) -> Result<()> {
        // Its numbers end at 2.1 GHz.
        let hz = i32::try_from(hz as i64)
            .map_err(|_| Error::Rejected)?
            .into();
        match self.writeable & param::FREQ_A {
            0 => self.put("Freq", hz, param::FREQ),
            _ => self.put("FreqA", hz, param::FREQ_A),
        }
    }

    fn set_mode(&mut self, name: &str) -> Result<()> {
        let mode = MODES.iter().find(|m| m.0.eq_ignore_ascii_case(name));
        let mode = mode.or_else(|| {
            MODES
                .iter()
                .find(|m| like(m.0).is_some() && like(m.0) == like(name))
        });
        let mode = mode.ok_or(Error::Rejected)?.1;
        self.put("Mode", mode, mode)
    }

    fn set(&mut self, name: &str, value: f64) -> Result<()> {
        if let Some((_, theirs, on, off)) = SWITCHES.iter().find(|s| s.0 == name) {
            let param = if value != 0.0 { *on } else { *off };
            return self.put(theirs, param, param);
        }
        match name {
            "b" => {
                let hz = i32::try_from(value as i64).map_err(|_| Error::Rejected)?;
                self.put("FreqB", hz.into(), param::FREQ_B)
            }
            "swap" => self.put("Vfo", param::SWAP, param::SWAP),
            "equal" => self.put("Vfo", param::EQUAL, param::EQUAL),
            _ => Err(Error::Rejected),
        }
    }

    fn sends(&self, _: &str) -> bool {
        false
    }

    fn key(&mut self, on: bool, _: bool) -> Result<()> {
        let param = if on { param::TRANSMIT } else { param::RECEIVE };
        self.put("Tx", param, param)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, pipe};
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Something that answers like the script, with a radio that cannot do RIT.
    fn made_up(status: i64) -> (Result<OmniRig>, Arc<Mutex<HashMap<String, i64>>>) {
        let radio = Arc::new(Mutex::new(HashMap::from([
            ("Status".to_string(), status),
            ("FreqA".into(), 7_100_000),
            ("FreqB".into(), 7_150_000),
            ("Mode".into(), 0x400_0000),
            ("Split".into(), param::SPLIT_OFF),
            ("Tx".into(), param::RECEIVE),
            ("ReadableParams".into(), 0x7fe1_800c),
            ("WriteableParams".into(), 0x7fe1_e00c),
        ])));
        let (reader, writer) = pipe().unwrap();
        let (sender, lines) = channel();
        let shared = radio.clone();
        std::thread::spawn(move || {
            sender.send("ready".to_string()).unwrap();
            for line in BufReader::new(reader).lines().map_while(|l| l.ok()) {
                let mut radio = shared.lock().unwrap();
                let words: Vec<&str> = line.split(' ').collect();
                let answer = match words.as_slice() {
                    ["get"] => {
                        let all: Vec<String> =
                            radio.iter().map(|(k, v)| format!("{k}={v}")).collect();
                        all.join("|") + "|RigType=FT-891|StatusStr=On-line"
                    }
                    ["set", name, value] => {
                        radio.insert(name.to_string(), value.parse().unwrap());
                        "ok".into()
                    }
                    _ => "no".into(),
                };
                if sender.send(answer).is_err() {
                    break;
                }
            }
        });
        (OmniRig::over(None, Box::new(writer), lines), radio)
    }

    #[test]
    fn reads_and_sets() {
        let (link, radio) = made_up(4);
        let mut link = link.unwrap();
        let portrait = link.portrait();
        assert_eq!(portrait.name.as_deref(), Some("FT-891"));
        let names: Vec<&str> = portrait.controls.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["b", "split", "swap", "equal"]);
        assert_eq!(link.frequency(), Ok(Some(7.1e6)));
        assert_eq!(link.mode().unwrap().unwrap().name, "LSB");
        assert_eq!(link.sending(), Ok(Some(false)));
        assert_eq!(link.value("b"), Ok(Some(7.15e6)));

        link.set_frequency(14.2e6).unwrap();
        link.set_mode("USB").unwrap();
        link.set("split", 1.0).unwrap();
        link.key(true, false).unwrap();
        assert_eq!(link.frequency(), Ok(Some(14.2e6)));
        assert_eq!(link.mode().unwrap().unwrap().name, "USB");
        assert_eq!(link.value("split"), Ok(Some(1.0)));
        assert_eq!(link.sending(), Ok(Some(true)));
        link.key(false, false).unwrap();
        assert_eq!(radio.lock().unwrap()["Tx"], param::RECEIVE);

        assert_eq!(link.set("rit", 1.0), Err(Error::Rejected));
        assert_eq!(link.set_frequency(10.4e9), Err(Error::Rejected));
        assert_eq!(link.set_mode("RTTY"), Err(Error::Rejected));
    }

    #[test]
    fn says_what_is_wrong() {
        let (Err(Error::Lost(reason)), _) = made_up(3) else {
            panic!("a radio that does not answer was taken");
        };
        assert!(reason.contains("does not answer"), "{reason}");
        let (sender, lines) = channel();
        sender.send("missing".into()).unwrap();
        let missing = OmniRig::over(None, Box::new(std::io::sink()), lines);
        assert!(matches!(missing, Err(Error::Refused(_))));
    }

    #[test]
    fn the_script_is_for_one_radio() {
        assert!(script(2).contains("if ('2' -eq '2')"));
        assert!(script(1).contains("if ('1' -eq '2')"));
    }
}
