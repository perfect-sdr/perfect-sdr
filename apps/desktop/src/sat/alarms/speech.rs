// SPDX-License-Identifier: MPL-2.0

//! The voice that comes with the system. On a computer it is a program of its own, on a phone a part of the system.
//!
//! One thread says one thing after another, so the window never waits.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Something to say.
#[derive(Clone, Debug, PartialEq)]
pub struct Saying {
    pub text: String,
    /// `en`, `de` or `tr`.
    pub language: &'static str,
    /// 0 to 1.
    pub volume: f32,
    /// How long to wait before, because an alarm sounds.
    pub after: Duration,
}

/// Waiting for longer than this, a sentence about a satellite is no longer true.
const STALE: Duration = Duration::from_secs(25);
/// More than this does not wait.
const WAITING: usize = 4;

pub struct Speaker {
    sender: Sender<(Saying, Instant, u64)>,
    /// Counts up when everything that was to be said is no longer wanted.
    round: Arc<AtomicU64>,
    waiting: Arc<AtomicU64>,
    busy: Arc<AtomicBool>,
    problem: Arc<Mutex<Option<String>>>,
}

impl Speaker {
    pub fn start() -> Self {
        let (sender, inbox) = channel();
        let speaker = Self {
            sender,
            round: Arc::default(),
            waiting: Arc::default(),
            busy: Arc::default(),
            problem: Arc::default(),
        };
        let (round, waiting) = (speaker.round.clone(), speaker.waiting.clone());
        let (busy, problem) = (speaker.busy.clone(), speaker.problem.clone());
        let run = move || talk(&inbox, &round, &waiting, &busy, &problem);
        let begun = std::thread::Builder::new()
            .name("sdr-speech".into())
            .spawn(run);
        if let Err(e) = begun {
            log::error!(target: "app", "The voice has no thread: {e}");
        }
        speaker
    }

    pub fn say(&self, saying: Saying) {
        if self.waiting.load(Ordering::Relaxed) >= WAITING as u64 {
            return;
        }
        self.waiting.fetch_add(1, Ordering::Relaxed);
        let round = self.round.load(Ordering::Relaxed);
        let _ = self.sender.send((saying, Instant::now(), round));
    }

    /// Whether it speaks, or is about to.
    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Relaxed) || self.waiting.load(Ordering::Relaxed) > 0
    }

    /// Ends at once what is being said, and forgets the rest.
    pub fn hush(&self) {
        self.round.fetch_add(1, Ordering::Relaxed);
        system::hush();
    }

    /// Why nothing was heard the last time.
    pub fn problem(&self) -> Option<String> {
        let problem = self.problem.lock().unwrap_or_else(PoisonError::into_inner);
        problem.clone()
    }
}

/// Ends when the [`Speaker`] is gone.
fn talk(
    inbox: &Receiver<(Saying, Instant, u64)>,
    round: &AtomicU64,
    waiting: &AtomicU64,
    busy: &AtomicBool,
    problem: &Mutex<Option<String>>,
) {
    while let Ok((saying, since, wanted)) = inbox.recv() {
        busy.store(true, Ordering::Relaxed);
        waiting.fetch_sub(1, Ordering::Relaxed);
        let over = || round.load(Ordering::Relaxed) != wanted;
        let begin = since + saying.after;
        while !over() && Instant::now() < begin {
            std::thread::sleep(Duration::from_millis(20));
        }
        if !over() && since.elapsed() < STALE {
            let result = system::say(&saying, &over);
            if let Err(e) = &result {
                log::warn!(target: "app", "Nothing was said: {e}");
            }
            *problem.lock().unwrap_or_else(PoisonError::into_inner) = result.err();
        }
        busy.store(false, Ordering::Relaxed);
    }
}

/// The voices there are, the best first, in words for the settings. Empty if there is none.
pub fn voices() -> VecDeque<&'static str> {
    system::voices()
}

/// What to do about it if there is none.
pub const MISSING: &str = "No voice is installed. Install speech-dispatcher or espeak-ng with the package manager of your system.";

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod system {
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use super::Saying;

    /// No sentence takes longer.
    const LONGEST: Duration = Duration::from_secs(30);

    /// A program that speaks and ends when everything is said.
    struct Program {
        /// The file that is started.
        file: &'static str,
        name: &'static str,
        ask: fn(&mut Command, &Saying),
        /// What makes it quiet, if it is not enough to end it.
        quiet: &'static [&'static str],
    }

    #[cfg(target_os = "linux")]
    const PROGRAMS: &[Program] = &[
        Program {
            file: "spd-say",
            name: "Speech Dispatcher",
            ask: |command, saying| {
                let volume = (saying.volume.clamp(0.0, 1.0) * 200.0 - 100.0).round();
                command.args(["--wait", "--language", saying.language]);
                command.args(["--volume", &volume.to_string(), "--", &saying.text]);
            },
            // The sound comes from a service behind it.
            quiet: &["--cancel"],
        },
        Program {
            file: "espeak-ng",
            name: "eSpeak NG",
            ask: espeak,
            quiet: &[],
        },
        Program {
            file: "espeak",
            name: "eSpeak",
            ask: espeak,
            quiet: &[],
        },
    ];

    #[cfg(target_os = "linux")]
    fn espeak(command: &mut Command, saying: &Saying) {
        let volume = (saying.volume.clamp(0.0, 1.0) * 100.0).round();
        command.args(["-v", saying.language, "-a", &volume.to_string()]);
        command.args(["--", &saying.text]);
    }

    #[cfg(target_os = "macos")]
    const PROGRAMS: &[Program] = &[Program {
        file: "say",
        name: "The voice of macOS",
        ask: |command, saying| {
            if let Some(voice) = voice(saying.language) {
                command.args(["-v", &voice]);
            }
            let volume = saying.volume.clamp(0.0, 1.0);
            command.args(["--", &format!("[[volm {volume:.2}]] {}", saying.text)]);
        },
        quiet: &[],
    }];

    /// The first voice that speaks this language.
    #[cfg(target_os = "macos")]
    fn voice(language: &str) -> Option<String> {
        let list = Command::new("say").args(["-v", "?"]).output().ok()?;
        super::voice_for(&String::from_utf8_lossy(&list.stdout), language)
    }

    #[cfg(windows)]
    const PROGRAMS: &[Program] = &[Program {
        file: "powershell.exe",
        name: "The voice of Windows",
        ask: |command, saying| {
            use std::os::windows::process::CommandExt;
            // The text is no part of the script, so nothing in it can be taken for one.
            const SCRIPT: &str = "Add-Type -AssemblyName System.Speech; \
                $v = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
                $l = $env:SDR_LANGUAGE; \
                $f = $v.GetInstalledVoices() | Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.TwoLetterISOLanguageName -eq $l } | Select-Object -First 1; \
                if ($f) { $v.SelectVoice($f.VoiceInfo.Name) }; \
                $v.Volume = [int]$env:SDR_VOLUME; \
                $v.Speak($env:SDR_TEXT)";
            /// `CREATE_NO_WINDOW`.
            const HIDDEN: u32 = 0x0800_0000;
            let volume = (saying.volume.clamp(0.0, 1.0) * 100.0).round();
            command
                .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
                .env("SDR_LANGUAGE", saying.language)
                .env("SDR_VOLUME", volume.to_string())
                .env("SDR_TEXT", &saying.text)
                .creation_flags(HIDDEN);
        },
        quiet: &[],
    }];

    /// Where a program is, among those that can be started by name.
    fn find(file: &str) -> Option<PathBuf> {
        let folders = std::env::var_os("PATH")?;
        let mut files = std::env::split_paths(&folders).map(|f| f.join(file));
        files.find(|f| f.is_file())
    }

    pub fn voices() -> VecDeque<&'static str> {
        let there = PROGRAMS.iter().filter(|p| find(p.file).is_some());
        there.map(|p| p.name).collect()
    }

    pub fn say(saying: &Saying, over: &dyn Fn() -> bool) -> Result<(), String> {
        let mut problem = super::MISSING.to_string();
        // One can be installed without a voice; then the next one may have one.
        for program in PROGRAMS {
            let Some(path) = find(program.file) else {
                continue;
            };
            let mut command = Command::new(&path);
            (program.ask)(&mut command, saying);
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let ended = command
                .spawn()
                .map_err(|e| e.to_string())
                .and_then(|child| wait(child, over));
            match ended {
                Ok(true) => return Ok(()),
                // It was told to be quiet.
                Ok(false) => {
                    if !program.quiet.is_empty() {
                        let _ = Command::new(&path).args(program.quiet).status();
                    }
                    return Ok(());
                }
                Err(e) => problem = format!("{}: {e}", program.name),
            }
        }
        Err(problem)
    }

    /// Whether it has said everything.
    fn wait(mut child: Child, over: &dyn Fn() -> bool) -> Result<bool, String> {
        let end = Instant::now() + LONGEST;
        loop {
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(status) if status.success() => return Ok(true),
                Some(status) => return Err(format!("it ended with {status}")),
                None if over() || Instant::now() > end => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(false);
                }
                None => std::thread::sleep(Duration::from_millis(30)),
            }
        }
    }

    pub fn hush() {}

    #[cfg(all(test, target_os = "linux"))]
    mod tests {
        use super::*;

        #[test]
        fn asks_the_programs_for_language_and_volume() {
            let saying = Saying {
                text: "--help \u{fc}ber uns".into(),
                language: "de",
                volume: 0.5,
                after: Duration::ZERO,
            };
            let asked = |program: &Program| {
                let mut command = Command::new(program.file);
                (program.ask)(&mut command, &saying);
                let words = command.get_args().map(|a| a.to_string_lossy().to_string());
                words.collect::<Vec<_>>().join("|")
            };
            assert_eq!(
                asked(&PROGRAMS[0]),
                "--wait|--language|de|--volume|0|--|--help \u{fc}ber uns"
            );
            assert_eq!(asked(&PROGRAMS[1]), "-v|de|-a|50|--|--help \u{fc}ber uns");
        }

        #[test]
        fn stops_a_program_that_is_told_to() {
            let run = |file: &str, args: &[&str]| Command::new(file).args(args).spawn().unwrap();
            assert_eq!(wait(run("true", &[]), &|| false), Ok(true));
            assert!(wait(run("false", &[]), &|| false).is_err());
            let start = Instant::now();
            assert_eq!(wait(run("sleep", &["20"]), &|| true), Ok(false));
            assert!(start.elapsed() < Duration::from_secs(10));
        }
    }
}

#[cfg(target_os = "android")]
mod system {
    use std::collections::VecDeque;

    use perfect_sdr_android::speech;

    use super::Saying;

    pub fn voices() -> VecDeque<&'static str> {
        ["The voice of Android"].into()
    }

    pub fn say(saying: &Saying, _: &dyn Fn() -> bool) -> Result<(), String> {
        let app = crate::android().ok_or("the app has not started")?;
        match speech::say(app, &saying.text, saying.language, saying.volume) {
            true => Ok(()),
            false => {
                Err("Android has no voice. Install one in its settings, at Text-to-speech.".into())
            }
        }
    }

    pub fn hush() {
        crate::android().into_iter().for_each(speech::hush);
    }
}

#[cfg(target_os = "ios")]
mod system {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use objc2::rc::Retained;
    use objc2_avf_audio::{
        AVSpeechBoundary, AVSpeechSynthesisVoice, AVSpeechSynthesizer, AVSpeechUtterance,
    };
    use objc2_foundation::NSString;

    use super::Saying;

    thread_local! {
        /// Belongs to the thread that speaks, and has to stay while it does.
        static VOICE: RefCell<Option<Retained<AVSpeechSynthesizer>>> = const { RefCell::new(None) };
    }

    pub fn voices() -> VecDeque<&'static str> {
        ["The voice of this device"].into()
    }

    pub fn say(saying: &Saying, over: &dyn Fn() -> bool) -> Result<(), String> {
        let language = match saying.language {
            "de" => "de-DE",
            "tr" => "tr-TR",
            _ => "en-US",
        };
        VOICE.with_borrow_mut(|voice| {
            // SAFETY: all objects are made and used in this one thread.
            unsafe {
                let voice = voice.get_or_insert_with(|| AVSpeechSynthesizer::new());
                let text = NSString::from_str(&saying.text);
                let words = AVSpeechUtterance::speechUtteranceWithString(&text);
                let speaks =
                    AVSpeechSynthesisVoice::voiceWithLanguage(Some(&NSString::from_str(language)));
                words.setVoice(speaks.as_deref());
                words.setVolume(saying.volume.clamp(0.0, 1.0));
                voice.speakUtterance(&words);
                // It begins a moment later. No sentence takes longer than 30 seconds.
                for round in 0..600 {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    if over() {
                        voice.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
                        break;
                    }
                    if round > 10 && !voice.isSpeaking() {
                        break;
                    }
                }
            }
        });
        Ok(())
    }

    pub fn hush() {}
}

/// The first voice for a language in what `say -v ?` lists on a Mac.
#[cfg(any(target_os = "macos", test))]
fn voice_for(list: &str, language: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let (voice, _) = line.split_once('#')?;
        let (name, locale) = voice.trim_end().rsplit_once(' ')?;
        let same = locale.split(['_', '-']).next() == Some(language);
        same.then(|| name.trim().to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_voice_of_a_mac() {
        let list = "Alice               it_IT    # Ciao! Mi chiamo Alice.\n\
            Anna                de_DE    # Hallo! Ich hei\u{df}e Anna.\n\
            Eddy (English (UK)) en_GB    # Hello! My name is Eddy.\n\
            Yelda               tr_TR    # Merhaba, benim ad\u{131}m Yelda.\n";
        assert_eq!(voice_for(list, "de").as_deref(), Some("Anna"));
        assert_eq!(voice_for(list, "tr").as_deref(), Some("Yelda"));
        assert_eq!(
            voice_for(list, "en").as_deref(),
            Some("Eddy (English (UK))")
        );
        assert_eq!(voice_for(list, "fr"), None);
    }
}
