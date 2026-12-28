// SPDX-License-Identifier: MPL-2.0

//! Spoken messages, such as a CQ call: recorded here or taken from a WAV file, sent once or again and again. They leave
//! through the transceiver or, without one, the way everything else is sent, see `outgoing.rs`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use perfect_sdr_engine::{Microphone, Voice};
use perfect_sdr_rig::Kind;
use perfect_sdr_source::file::WavFile;

use super::super::*;
use super::tune::number;
use crate::config;
use crate::mcp;
use crate::outgoing::Load;
use crate::records::FileWish;
use crate::sound;

pub const REPEAT: &str = "Send again after";
pub const ENDS: &str = "Stop sending again";
/// The names of the messages, and the field for a new one.
pub const NAMES: &str = "Voice messages";
pub const NAME: &str = "Name of the message";

pub const REPEATS: &[&str] = &[
    "Never", "3 s", "5 s", "8 s", "10 s", "15 s", "20 s", "30 s", "60 s",
];
pub const BY_HAND: &str = "By hand";
pub const ENDINGS: &[&str] = &[BY_HAND, "S5", "S7", "S9", "S9 +10 dB", super::scan::SQUELCH];

pub const COUNT: usize = 12;
/// What a radio calls its own messages.
pub const RADIO: &str = "voice_memory";
/// A message is not longer, in seconds.
const LONGEST: usize = 120;
const RATE: u32 = 48_000;
/// A signal has to be there for so long after sending, so that the end of the own one does not count.
const QUIET: f64 = 0.7;

/// The microphone while a message is recorded. It is closed when this is dropped.
struct Recording {
    number: usize,
    stop: Arc<AtomicBool>,
    heard: Arc<Mutex<Heard>>,
    since: Instant,
}

#[derive(Default)]
struct Heard {
    sound: Vec<f32>,
    problem: Option<String>,
    is_done: bool,
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A message that is sent again and again.
struct Again {
    number: usize,
    /// When it goes out next. `None` while it is sent.
    next: Option<Instant>,
    /// Since when somebody answers.
    answered: Option<Instant>,
}

#[derive(Default)]
pub struct Messages {
    recording: Option<Recording>,
    again: Option<Again>,
    /// The file that is being chosen is for this one.
    pub wanted: usize,
    /// The length of each in seconds, read once.
    lengths: Option<Vec<Option<f64>>>,
}

fn folder() -> Result<PathBuf, String> {
    let folder = config::folder().ok_or("There is no folder for the messages")?;
    Ok(folder.join("voice"))
}

fn file(number: usize) -> Result<PathBuf, String> {
    Ok(folder()?.join(format!("{number}.wav")))
}

/// The sound of a file as one channel at 48 kHz.
fn sound_of(path: &Path) -> Result<Vec<f32>, String> {
    let wrong = |e: std::io::Error| format!("The file cannot be used: {e}");
    let mut file = WavFile::open(path).map_err(wrong)?;
    if file.length > LONGEST as u64 * u64::from(file.rate) {
        return Err(format!("A message is at most {LONGEST} seconds long"));
    }
    let mut values = Vec::new();
    file.read(file.length as usize, &mut values)
        .map_err(wrong)?;
    let channels = usize::from(file.channels);
    let one: Vec<f32> = values
        .chunks_exact(channels)
        .map(|c| c.iter().sum::<f32>() / channels as f32)
        .collect();
    if one.is_empty() {
        return Err("There is no sound in this file".into());
    }
    let ratio = f64::from(file.rate) / f64::from(RATE);
    let count = (one.len() as f64 / ratio) as usize;
    Ok((0..count)
        .map(|i| {
            let at = i as f64 * ratio;
            let (first, part) = (at as usize, at.fract() as f32);
            let next = one.get(first + 1).unwrap_or(&one[first]);
            one[first] + (next - one[first]) * part
        })
        .collect())
}

/// Without the silence at both ends.
fn trimmed(sound: &[f32]) -> &[f32] {
    let loud = |x: &f32| x.abs() > 0.01;
    let margin = RATE as usize / 10;
    match (sound.iter().position(loud), sound.iter().rposition(loud)) {
        (Some(from), Some(to)) => {
            &sound[from.saturating_sub(margin)..(to + margin).min(sound.len())]
        }
        _ => &[],
    }
}

fn write(number: usize, sound: &[f32]) -> Result<(), String> {
    let path = file(number)?;
    let both: Vec<[f32; 2]> = sound.iter().map(|s| [s.clamp(-1.0, 1.0); 2]).collect();
    std::fs::create_dir_all(folder()?)
        .and_then(|()| std::fs::write(&path, mcp::wav(&both, RATE)))
        .map_err(|e| format!("The message cannot be saved: {e}"))
}

fn record(id: Option<String>, heard: &Mutex<Heard>, stop: &AtomicBool) {
    let lock = || heard.lock().unwrap_or_else(|e| e.into_inner());
    let mut microphone = match Microphone::open(id.as_deref()) {
        Ok(microphone) => microphone,
        Err(e) => {
            let mut heard = lock();
            (heard.problem, heard.is_done) = (Some(e), true);
            return;
        }
    };
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let Some(part) = microphone.take() else {
            lock().problem = Some("The microphone is gone".into());
            break;
        };
        let mut heard = lock();
        heard.sound.extend(part);
        if heard.sound.len() > LONGEST * RATE as usize {
            break;
        }
    }
    lock().is_done = true;
}

impl Station {
    /// The name of each message, which are counted from 1.
    pub fn voice_names(&self) -> Vec<String> {
        let mut names: Vec<String> = serde_json::from_str(self.text(NAMES)).unwrap_or_default();
        names.resize(COUNT, String::new());
        names
    }

    /// The length of a message in seconds, if there is one.
    pub fn voice_length(&self, number: usize) -> Option<f64> {
        let lengths = self.tools.voice.lengths.as_ref()?;
        *lengths.get(number.checked_sub(1)?)?
    }

    fn name_voice(&mut self, number: usize, name: &str) {
        let mut names = self.voice_names();
        if let Some(old) = names.get_mut(number.wrapping_sub(1)) {
            *old = name.trim().into();
            self.texts.insert(NAMES, json!(names).to_string());
            self.unsaved = true;
        }
    }

    /// Gives a message the name in the field.
    pub fn rename_voice(&mut self, number: usize) {
        let name = std::mem::take(self.texts.entry(NAME).or_default());
        self.name_voice(number, &name);
    }

    fn know(number: usize) -> Result<(), String> {
        match (1..=COUNT).contains(&number) {
            true => Ok(()),
            false => Err(format!("The messages have the numbers 1 to {COUNT}")),
        }
    }

    fn keep_voice(&mut self, number: usize, sound: &[f32], name: &str) -> Result<(), String> {
        write(number, sound)?;
        self.tools.voice.lengths = None;
        if self.voice_names()[number - 1].is_empty() {
            self.name_voice(number, name);
        }
        Ok(())
    }

    /// Takes a message from a WAV file.
    pub fn take_voice(&mut self, number: usize, path: &Path) -> Result<(), String> {
        Self::know(number)?;
        let sound = sound_of(path)?;
        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned());
        self.keep_voice(number, &sound, &name.unwrap_or_default())
    }

    /// Lets the person choose that file.
    pub fn choose_voice(&mut self, number: usize) {
        self.tools.voice.wanted = number;
        self.file_wish = Some(FileWish::VoiceMessage);
    }

    /// The file was chosen.
    pub fn voice_chosen(&mut self, path: &Path) {
        let done = self.take_voice(self.tools.voice.wanted, path);
        self.or_say(done);
    }

    pub fn recorded_voice(&self) -> Option<usize> {
        self.tools.voice.recording.as_ref().map(|r| r.number)
    }

    /// Records a message until this is called again.
    pub fn record_voice(&mut self, number: usize) -> Result<(), String> {
        if let Some(recording) = self.tools.voice.recording.take() {
            return self.end_recording(recording);
        }
        if self.remote {
            // A program must not listen to the room.
            return Err("The microphone can only be switched on by hand, in the app".into());
        }
        Self::know(number)?;
        self.stop_voice();
        let id = Some(self.text(sound::MICROPHONE).to_string()).filter(|id| !id.is_empty());
        let (stop, heard) = (Arc::<AtomicBool>::default(), Arc::<Mutex<Heard>>::default());
        let (ends, into) = (stop.clone(), heard.clone());
        std::thread::spawn(move || record(id, &into, &ends));
        self.tools.voice.recording = Some(Recording {
            number,
            stop,
            heard,
            since: Instant::now(),
        });
        Ok(())
    }

    fn end_recording(&mut self, recording: Recording) -> Result<(), String> {
        let (sound, problem) = {
            let mut heard = recording.heard.lock().unwrap_or_else(|e| e.into_inner());
            (std::mem::take(&mut heard.sound), heard.problem.take())
        };
        let gain = self.microphone_gain();
        let sound: Vec<f32> = trimmed(&sound).iter().map(|s| s * gain).collect();
        if sound.is_empty() {
            return Err(problem.unwrap_or("The microphone has heard nothing".into()));
        }
        let name = format!("Message {}", recording.number);
        self.keep_voice(recording.number, &sound, &name)
    }

    pub fn delete_voice(&mut self, number: usize) -> Result<(), String> {
        Self::know(number)?;
        self.stop_voice();
        let gone = std::fs::remove_file(file(number)?);
        self.tools.voice.lengths = None;
        self.name_voice(number, "");
        gone.map_err(|_| "There is no message with this number".into())
    }

    fn send_voice(&mut self, number: usize) -> Result<(), String> {
        let sound = sound_of(&file(number)?).map_err(|_| "There is no message with this number")?;
        let name = self.voice_names()[number - 1].clone();
        let what = match name.is_empty() {
            true => format!("Message {number}"),
            false => name,
        };
        if self.is_on(SWITCH) && self.transceiver.status.connection == Connection::Connected {
            return self.send_over(what, Voice::Samples(sound), None);
        }
        self.send_load(what, Load::Sound(sound), Screen::Transmit)
    }

    /// Sends a message, and sends it again if that is chosen.
    pub fn play_voice(&mut self, number: usize) -> Result<(), String> {
        Self::know(number)?;
        self.stop_voice();
        self.send_voice(number)?;
        self.tools.voice.again = Some(Again {
            number,
            next: None,
            answered: None,
        });
        Ok(())
    }

    /// The message that is being sent, or waits to be sent again.
    pub fn played_voice(&self) -> Option<usize> {
        self.tools.voice.again.as_ref().map(|a| a.number)
    }

    /// Ends sending and everything that would follow.
    pub fn stop_voice(&mut self) {
        if let Some(again) = self.tools.voice.again.take()
            && again.next.is_none()
        {
            self.stop_outgoing();
            if self.is_over() {
                self.stop_over();
            }
        }
    }

    /// Somebody has pressed a key, so the message is not sent again. Escape also ends the one that is being sent.
    pub fn key_ends_voice(&mut self, key: &str) -> bool {
        let Some(again) = &self.tools.voice.again else {
            return false;
        };
        if key == "escape" || again.next.is_some() {
            self.stop_voice();
        }
        key == "escape"
    }

    pub(super) fn follow_voice_message(&mut self) {
        if self.tools.voice.lengths.is_none() {
            let length = |n: usize| {
                let file = WavFile::open(&file(n).ok()?).ok()?;
                Some(file.length as f64 / f64::from(file.rate))
            };
            self.tools.voice.lengths = Some((1..=COUNT).map(length).collect());
        }
        let is_done = |r: &Recording| r.heard.lock().map_or(true, |h| h.is_done);
        if self.tools.voice.recording.as_ref().is_some_and(is_done)
            && let Some(recording) = self.tools.voice.recording.take()
        {
            let done = self.end_recording(recording);
            self.or_say(done);
        }
        let Some(mut again) = self.tools.voice.again.take() else {
            return;
        };
        let pause = number(self.option(REPEAT));
        let sends = self.is_over() || self.is_outgoing() || self.is_testing();
        match again.next {
            None if sends => {}
            None if pause == 0.0 => return,
            None => {
                // Whatever ended it early was a reason to stop.
                if self.voice_failed() {
                    return;
                }
                again.next = Some(Instant::now() + std::time::Duration::from_secs_f64(pause));
            }
            Some(next) => {
                // The key of the radio itself, or somebody who answers.
                if self.transceiver.status.sending || sends {
                    return;
                }
                let since = pause - next.saturating_duration_since(Instant::now()).as_secs_f64();
                let ends = self.option(ENDS);
                let heard = ends != BY_HAND
                    && since > QUIET
                    && self
                        .transceiver
                        .status
                        .level
                        .is_some_and(|l| self.is_signal(ends, l));
                again.answered = heard.then(|| again.answered.unwrap_or_else(Instant::now));
                if again
                    .answered
                    .is_some_and(|a| a.elapsed().as_secs_f64() > 0.3)
                {
                    return self.say("Somebody answers, so the message is not sent again");
                }
                if Instant::now() >= next && again.answered.is_none() {
                    if let Err(e) = self.send_voice(again.number) {
                        return self.say(e);
                    }
                    again.next = None;
                }
            }
        }
        self.tools.voice.again = Some(again);
    }

    /// Whether the last transmission could not go on, which was said then.
    fn voice_failed(&self) -> bool {
        let way = self.is_on(SWITCH);
        way && self.can_send_over().is_err()
    }

    /// Lets the radio send one of its own messages.
    pub fn play_in_radio(&mut self, value: f64) -> Result<(), String> {
        self.can_send_over()?;
        self.set_transceiver_control(RADIO, value)
    }

    /// The messages in the radio, as far as the app knows how to start them: name and value.
    pub fn radio_voices(&self) -> Vec<(String, f64)> {
        let portrait = &self.transceiver.status.portrait;
        let Some(control) = portrait.controls.iter().find(|c| c.name == RADIO) else {
            return Vec::new();
        };
        match &control.kind {
            Kind::Choice(all) => all.iter().cloned().zip((0..).map(f64::from)).collect(),
            Kind::Level { low, high, .. } => (*low as u32..=*high as u32)
                .map(|n| (n.to_string(), f64::from(n)))
                .collect(),
            Kind::Action => vec![(control.label.clone(), 1.0)],
            _ => Vec::new(),
        }
    }

    pub fn voice_message_words(&self) -> String {
        let voice = &self.tools.voice;
        if let Some(r) = &voice.recording {
            return format!(
                "Records message {}, {:.0} s",
                r.number,
                r.since.elapsed().as_secs_f64()
            );
        }
        match &voice.again {
            Some(Again {
                number,
                next: Some(next),
                ..
            }) => {
                let left = next.saturating_duration_since(Instant::now()).as_secs_f64();
                format!("Message {number} is sent again in {left:.0} s")
            }
            Some(again) => format!("Sends message {}", again.number),
            None => match self.is_on(SWITCH) {
                true => "Messages leave through the transceiver".into(),
                false => "Messages leave through the SDR, or go into a recording".into(),
            },
        }
    }

    pub(super) fn voice_state(&self) -> Value {
        let names = self.voice_names();
        let all = names.iter().zip(1..).filter_map(|(name, number)| {
            let seconds = self.voice_length(number)?;
            Some(
                json!({"number": number, "name": name, "seconds": (seconds * 10.0).round() / 10.0}),
            )
        });
        json!({
            "status": self.voice_message_words(),
            "messages": all.collect::<Vec<_>>(),
            "sends": self.played_voice(),
            "in_the_radio": self.radio_voices().into_iter().map(|v| v.0).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_is_cut_off() {
        let mut sound = vec![0.0; 48_000];
        sound[20_000..24_000].fill(0.5);
        assert_eq!(trimmed(&sound).len(), 4_000 - 1 + 2 * 4_800);
        assert!(trimmed(&[0.0; 100]).is_empty());
    }

    #[test]
    fn files_become_one_channel_at_the_right_speed() {
        let path = std::env::temp_dir().join(format!("voice-{}.wav", std::process::id()));
        let both: Vec<[f32; 2]> = (0..8000).map(|_| [0.2, 0.4]).collect();
        std::fs::write(&path, mcp::wav(&both, 8000)).unwrap();
        let sound = sound_of(&path).unwrap();
        assert_eq!(sound.len(), 48_000);
        assert!(sound.iter().all(|s| (s - 0.3).abs() < 0.001));
        std::fs::write(&path, b"no sound").unwrap();
        assert!(sound_of(&path).is_err());
        let _ = std::fs::remove_file(path);
    }
}
