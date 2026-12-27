// SPDX-License-Identifier: MPL-2.0

//! The programs that read aloud on a computer. Each is a program of its own, and the text never goes through a shell.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::{Speech, Voice};

/// Longer than any alarm. A program that still runs then hangs.
const PATIENCE: Duration = Duration::from_secs(90);

/// Reads the text from its input. The voice gets it as a value and never as a part of the script.
const POWERSHELL: &str = "$ErrorActionPreference = 'Stop'; \
     Add-Type -AssemblyName System.Speech; \
     $in = New-Object IO.StreamReader([Console]::OpenStandardInput(), [Text.Encoding]::UTF8); \
     $text = $in.ReadToEnd(); \
     $voice = New-Object System.Speech.Synthesis.SpeechSynthesizer; ";

/// A program with its arguments.
#[derive(Clone, PartialEq, Debug)]
struct Call {
    program: &'static str,
    args: Vec<String>,
    /// What the program reads from its input.
    input: String,
    /// The arguments that make it stop if ending the program is not enough.
    stop: Option<&'static str>,
}

/// Starts programs. A test only takes notes.
trait Runner: Send {
    fn find(&self, program: &str) -> Option<PathBuf>;
    fn run(&self, path: &Path, call: &Call, stop: &dyn Fn() -> bool) -> Result<(), String>;
}

struct Real;

fn command(path: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// CREATE_NO_WINDOW.
        const HIDDEN: u32 = 0x0800_0000;
        command.creation_flags(HIDDEN);
    }
    command
}

impl Runner for Real {
    fn find(&self, program: &str) -> Option<PathBuf> {
        let there = |path: PathBuf| path.is_file().then_some(path);
        if cfg!(windows) {
            // Not from the search path, where anybody could have put another one.
            let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
            let folder = r"System32\WindowsPowerShell\v1.0";
            return there(Path::new(&system).join(folder).join(program));
        }
        if cfg!(target_os = "macos") {
            return there(Path::new("/usr/bin").join(program));
        }
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path).find_map(|folder| there(folder.join(program)))
    }

    fn run(&self, path: &Path, call: &Call, stop: &dyn Fn() -> bool) -> Result<(), String> {
        let name = call.program;
        let mut child = command(path)
            .args(&call.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{name} does not start: {e}"))?;
        // Short enough for the buffer of the pipe, so this does not wait. The end of the input comes with the drop.
        if let Some(mut input) = child.stdin.take() {
            let _ = input.write_all(call.input.as_bytes());
        }
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(status)) => {
                    return Err(format!("{name} could not read the text ({status})"));
                }
                Ok(None) => {}
                Err(e) => return Err(format!("{name}: {e}")),
            }
            let stopped = stop();
            if stopped || start.elapsed() > PATIENCE {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(argument) = call.stop {
                    let _ = command(path).arg(argument).status();
                }
                return match stopped {
                    true => Ok(()),
                    false => Err(format!("{name} does not come to an end")),
                };
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

/// From the value for 0 over the one for 50 to the one for 100.
fn scale(value: u8, [low, middle, high]: [i32; 3]) -> i32 {
    let value = i32::from(value);
    match value {
        ..50 => low + (middle - low) * value / 50,
        _ => middle + (high - middle) * (value - 50) / 50,
    }
}

fn say(speech: &Speech) -> Call {
    let mut text = format!("[[volm {:.2}]] ", f32::from(speech.volume) / 100.0);
    // A step is about a semitone, measured from the usual pitch of the voice.
    let pitch = scale(speech.pitch, [-12, 0, 12]);
    if pitch != 0 {
        text.push_str(&format!("[[pbas {pitch:+}]] "));
    }
    text.push_str(&speech.text);
    let rate = scale(speech.rate, [90, 175, 350]);
    Call {
        program: "say",
        args: vec!["-r".into(), rate.to_string(), text],
        input: String::new(),
        stop: None,
    }
}

fn powershell(speech: &Speech) -> Call {
    let rate = scale(speech.rate, [-10, 0, 10]);
    let mut script = format!(
        "{POWERSHELL}$voice.Volume = {}; $voice.Rate = {rate}; ",
        speech.volume
    );
    match scale(speech.pitch, [-50, 0, 50]) {
        0 => script.push_str("$voice.Speak($text)"),
        pitch => script.push_str(&format!(
            "$voice.SpeakSsml('<speak version=''1.0'' xmlns=''http://www.w3.org/2001/10/synthesis'' xml:lang=''' + \
             $voice.Voice.Culture.Name + '''><prosody pitch=''{pitch:+}%''>' + \
             [Security.SecurityElement]::Escape($text) + '</prosody></speak>')"
        )),
    }
    let args = ["-NoProfile", "-NonInteractive", "-Command", &script];
    Call {
        program: "powershell.exe",
        args: args.map(String::from).to_vec(),
        input: speech.text.clone(),
        stop: None,
    }
}

fn speech_dispatcher(speech: &Speech) -> Call {
    let around = |value| scale(value, [-100, 0, 100]).to_string();
    let volume = i32::from(speech.volume) * 2 - 100;
    let args = [
        "--wait",
        "--volume",
        &volume.to_string(),
        "--rate",
        &around(speech.rate),
        "--pitch",
        &around(speech.pitch),
        "--",
        &speech.text,
    ];
    Call {
        program: "spd-say",
        args: args.map(String::from).to_vec(),
        input: String::new(),
        stop: Some("--cancel"),
    }
}

fn espeak(program: &'static str, speech: &Speech) -> Call {
    let args = [
        "-a",
        &speech.volume.to_string(),
        "-s",
        &scale(speech.rate, [80, 175, 350]).to_string(),
        "-p",
        &speech.pitch.min(99).to_string(),
        "--stdin",
    ];
    Call {
        program,
        args: args.map(String::from).to_vec(),
        input: speech.text.clone(),
        stop: None,
    }
}

/// What can read it on this system, the best first.
fn calls(system: &str, speech: &Speech) -> Vec<Call> {
    match system {
        "windows" => vec![powershell(speech)],
        "macos" => vec![say(speech)],
        _ => vec![
            speech_dispatcher(speech),
            espeak("espeak-ng", speech),
            espeak("espeak", speech),
        ],
    }
}

fn missing(system: &str) -> String {
    match system {
        "windows" => "Windows PowerShell is missing, which reads aloud".into(),
        "macos" => "The program \"say\" is missing, which reads aloud".into(),
        _ => "Install speech-dispatcher or espeak-ng to have texts read aloud".into(),
    }
}

fn speak(
    runner: &dyn Runner,
    system: &str,
    speech: &Speech,
    stop: &dyn Fn() -> bool,
) -> Result<(), String> {
    let mut result = Err(missing(system));
    for call in calls(system, speech) {
        let Some(path) = runner.find(call.program) else {
            continue;
        };
        result = runner.run(&path, &call, stop);
        if result.is_ok() || stop() {
            return result;
        }
    }
    result
}

/// The voice of this computer.
pub struct System;

impl System {
    pub fn new() -> Self {
        Self
    }

    pub fn is_available() -> Result<(), String> {
        let system = std::env::consts::OS;
        calls(system, &Speech::new(""))
            .iter()
            .any(|call| Real.find(call.program).is_some())
            .then_some(())
            .ok_or_else(|| missing(system))
    }
}

impl Voice for System {
    fn speak(&mut self, speech: &Speech, stop: &dyn Fn() -> bool) -> Result<(), String> {
        speak(&Real, std::env::consts::OS, speech, stop)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Has only some programs, and some of them fail.
    struct Fake {
        has: &'static [&'static str],
        broken: &'static [&'static str],
        calls: Mutex<Vec<Call>>,
    }

    impl Runner for Fake {
        fn find(&self, program: &str) -> Option<PathBuf> {
            self.has.contains(&program).then(|| program.into())
        }

        fn run(&self, _: &Path, call: &Call, _: &dyn Fn() -> bool) -> Result<(), String> {
            self.calls.lock().unwrap().push(call.clone());
            match self.broken.contains(&call.program) {
                true => Err(format!("{} is broken", call.program)),
                false => Ok(()),
            }
        }
    }

    fn spoken(
        system: &str,
        has: &'static [&'static str],
        broken: &'static [&'static str],
        speech: &Speech,
    ) -> (Result<(), String>, Vec<Call>) {
        let fake = Fake {
            has,
            broken,
            calls: Mutex::default(),
        };
        let result = speak(&fake, system, speech, &|| false);
        (result, fake.calls.into_inner().unwrap())
    }

    /// What would do harm in a shell.
    const TEXT: &str = "-w \"; $(rm) '| & <b>";

    #[test]
    fn linux_takes_what_is_there() {
        let speech = Speech {
            volume: 75,
            rate: 0,
            pitch: 100,
            ..Speech::new(TEXT)
        };
        let all = &["spd-say", "espeak-ng", "espeak"];
        let (result, calls) = spoken("linux", all, &[], &speech);
        assert_eq!(result, Ok(()));
        assert_eq!(calls.len(), 1);
        let expected = [
            "--wait", "--volume", "50", "--rate", "-100", "--pitch", "100", "--", TEXT,
        ];
        assert_eq!(calls[0].args, expected);

        let (result, calls) = spoken("linux", all, &["spd-say"], &speech);
        assert_eq!(result, Ok(()));
        assert_eq!(calls[1].program, "espeak-ng");
        assert_eq!(calls[1].input, TEXT);
        let expected = ["-a", "75", "-s", "80", "-p", "99", "--stdin"];
        assert_eq!(calls[1].args, expected);

        let (result, calls) = spoken("linux", &["espeak"], all, &speech);
        assert_eq!(result.unwrap_err(), "espeak is broken");
        assert_eq!(calls.len(), 1);
        assert!(
            spoken("linux", &[], &[], &speech)
                .0
                .unwrap_err()
                .contains("Install")
        );
    }

    #[test]
    fn mac_gets_volume_and_pitch_in_the_text() {
        let (_, calls) = spoken("macos", &["say"], &[], &Speech::new(TEXT));
        let text = format!("[[volm 1.00]] {TEXT}");
        assert_eq!(calls[0].args, ["-r", "175", &text]);
        let speech = Speech {
            volume: 5,
            rate: 100,
            pitch: 25,
            ..Speech::new("Q1ABC")
        };
        let expected = ["-r", "350", "[[volm 0.05]] [[pbas -6]] Q1ABC"];
        assert_eq!(say(&speech).args, expected);
    }

    #[test]
    fn windows_gets_the_text_as_input_only() {
        let (_, calls) = spoken("windows", &["powershell.exe"], &[], &Speech::new(TEXT));
        assert_eq!(calls[0].input, TEXT);
        let script = calls[0].args.last().unwrap();
        assert!(!script.contains("rm"));
        assert!(script.ends_with("$voice.Volume = 100; $voice.Rate = 0; $voice.Speak($text)"));
        let speech = Speech {
            volume: 30,
            rate: 25,
            pitch: 60,
            ..Speech::new("Q1ABC")
        };
        let call = powershell(&speech);
        let script = call.args.last().unwrap();
        assert!(script.contains("$voice.Volume = 30; $voice.Rate = -5; "));
        assert!(script.contains("<prosody pitch=''+10%''>' + [Security"));
        assert!(!script.contains('"') && !script.contains("Q1ABC"));
    }

    /// With programs that make no sound.
    #[cfg(unix)]
    #[test]
    fn programs_run_and_can_be_stopped() {
        let call = |args: &[&str], input: &str| Call {
            program: "sh",
            args: args.iter().map(|a| a.to_string()).collect(),
            input: input.into(),
            stop: None,
        };
        let shell = Path::new("/bin/sh");
        let read = ["-c", "test \"$(cat)\" = 'Q1ABC on 20 m'"];
        let run = |call: &Call| Real.run(shell, call, &|| false);
        assert_eq!(run(&call(&read, "Q1ABC on 20 m")), Ok(()));
        assert!(run(&call(&read, "something else")).is_err());
        let start = Instant::now();
        let long = call(&["-c", "exec sleep 60"], "");
        assert_eq!(Real.run(shell, &long, &|| true), Ok(()));
        assert!(start.elapsed() < Duration::from_secs(30));
        assert!(Real.run(Path::new("/no/such"), &long, &|| false).is_err());
    }
}
