// SPDX-License-Identifier: MPL-2.0

//! How recordings are made: the kind of file, when a new one begins, what is written into it, and the buttons for it.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{AnyElement, Context, px, rgb};
use perfect_sdr_engine::{Facts, Format, Making};
use serde_json::{Value, json};

use crate::playback::time_text;
use crate::records::Ask;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

pub const FORMAT: &str = "Audio format";
pub const BITS: &str = "Audio bit rate";
pub const WIDTH: &str = "Audio bandwidth";
pub const MINUTES: &str = "New file after";
pub const SIZE: &str = "New file from size";
pub const ONLY_OPEN: &str = "Record only while the squelch is open";
/// Written into every new recording.
pub const REMARK: &str = "Note in new recordings";

const FORMATS: [(&str, Format); 4] = [
    ("WAV", Format::Wav),
    ("FLAC", Format::Flac),
    ("Opus", Format::Opus),
    ("MP3", Format::Mp3),
];
const RATES: [(&str, u32); 7] = [
    ("16 kbit/s", 16_000),
    ("24 kbit/s", 24_000),
    ("32 kbit/s", 32_000),
    ("48 kbit/s", 48_000),
    ("64 kbit/s", 64_000),
    ("96 kbit/s", 96_000),
    ("128 kbit/s", 128_000),
];
/// How high the sound goes, and the samples per second that are kept for it.
const WIDTHS: [(&str, u32); 5] = [
    ("Everything", 48_000),
    ("11 kHz", 24_000),
    ("7 kHz", 16_000),
    ("5 kHz", 12_000),
    ("3.5 kHz", 8_000),
];
const TIMES: [(&str, u64); 7] = [
    ("Never", 0),
    ("5 min", 5),
    ("10 min", 10),
    ("15 min", 15),
    ("30 min", 30),
    ("60 min", 60),
    ("120 min", 120),
];
const SIZES: [(&str, u64); 6] = [
    ("Any size", 0),
    ("10 MB", 10),
    ("50 MB", 50),
    ("100 MB", 100),
    ("500 MB", 500),
    ("2000 MB", 2000),
];

pub const OPTIONS: [(&str, &str); 4] = [
    (BITS, "64 kbit/s"),
    (WIDTH, "Everything"),
    (MINUTES, "Never"),
    (SIZE, "Any size"),
];

pub const HELP: &[(&str, &str)] = &[
    (
        FORMAT,
        "WAV is the simplest. FLAC is smaller with the same quality. Opus and MP3 are much smaller and leave out what is hardly \
         heard; Opus sounds better at the same size, MP3 plays everywhere. A recorded spectrum is always WAV.",
    ),
    (
        BITS,
        "How much room Opus and MP3 use: 64 kbit/s are half a megabyte per minute. Speech is good from 24 kbit/s on with Opus and \
         from 48 kbit/s on with MP3. WAV and FLAC do not need it.",
    ),
    (
        WIDTH,
        "The highest tones that are recorded. Speech on shortwave ends below 3.5 kHz, so less makes the files smaller and loses \
         nothing there. Broadcasts need everything.",
    ),
    (
        MINUTES,
        "A long recording goes on in another file after this time. Nothing is lost between them. For the spectrum too.",
    ),
    (
        SIZE,
        "A long recording goes on in another file before one gets larger than this. For the spectrum too.",
    ),
    (
        ONLY_OPEN,
        "Leaves out the pauses: only what comes through the squelch is recorded, and a second after it. The file is shorter than the \
         time that passed.",
    ),
    (
        REMARK,
        "Stands in the file of every new recording, beside the frequency, the mode, the time, the radio and your callsign. It can \
         be changed later on the page Recordings.",
    ),
    (
        "Recorder",
        "Record and Stop work as everywhere. Pause leaves out what comes until you go on. Restart ends the file and begins another \
         one. Reset stops and deletes what was recorded since Record was pressed. Browse shows the recordings.",
    ),
];

/// What a recording that runs needs to be remembered of.
#[derive(Default)]
pub struct Recorder {
    paused: bool,
    /// The files of the sound since Record was pressed.
    made: Vec<PathBuf>,
    /// Those of the recordings before it.
    earlier: Vec<PathBuf>,
    /// Files to delete as soon as nothing is written into them, and how often that is still tried.
    unwanted: Vec<(PathBuf, u32)>,
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    fn names<T>(all: &[(&'static str, T)]) -> Vec<&'static str> {
        all.iter().map(|a| a.0).collect()
    }
    Some(match name {
        FORMAT => names(&FORMATS),
        BITS => names(&RATES),
        WIDTH => names(&WIDTHS),
        MINUTES => names(&TIMES),
        SIZE => names(&SIZES),
        _ => return None,
    })
}

fn value<T: Copy + Default>(all: &[(&str, T)], name: &str) -> T {
    let found = all.iter().find(|a| a.0 == name);
    found.map(|a| a.1).unwrap_or_default()
}

impl Station {
    /// How the settings want a recording: 0 is sound, 1 the spectrum. See [`RECORDINGS`].
    pub fn making(&self, index: usize) -> Making {
        let minutes = value(&TIMES, self.option(MINUTES));
        let size = value(&SIZES, self.option(SIZE));
        let app = "Perfect SDR";
        let facts = Facts {
            note: self.text(REMARK).into(),
            call: self.text("Callsign").trim().into(),
            radio: self.current().map(Radio::name).unwrap_or_default(),
            receiver: match index {
                0 => format!("{app}, receiver {}", self.selected() + 1),
                _ => app.into(),
            },
            ..Default::default()
        };
        let usual = Making::default();
        Making {
            format: value(&FORMATS, self.option(FORMAT)),
            bits: match value(&RATES, self.option(BITS)) {
                0 => usual.bits,
                bits => bits,
            },
            rate: match value(&WIDTHS, self.option(WIDTH)) {
                0 => usual.rate,
                rate => rate,
            },
            longest: (minutes > 0).then(|| Duration::from_secs(minutes * 60)),
            largest: (size > 0).then_some(size * 1_000_000),
            only_open: self.is_on(ONLY_OPEN),
            facts: Some(facts),
        }
    }

    pub fn is_recording_paused(&self) -> bool {
        self.tapes.recorder.paused
    }

    /// Leaves out what comes from now on, in all recordings that run.
    pub fn pause_recording(&mut self, paused: bool) {
        self.tapes.recorder.paused = paused;
        for radio in &self.radios {
            if let Source::Live { engine, .. } = &radio.source {
                engine.pause_recordings(paused);
            }
        }
    }

    fn need_recording(&self) -> Result<(), String> {
        match self.recording.iter().any(Option::is_some) {
            true => Ok(()),
            false => Err("Nothing is recorded now".into()),
        }
    }

    pub fn toggle_recording_pause(&mut self) {
        match self.need_recording() {
            Ok(()) => self.pause_recording(!self.is_recording_paused()),
            Err(e) => self.say(e),
        }
    }

    /// A recording of sound begins, so what was made before stays.
    pub fn begin_recorder(&mut self) {
        self.see_recorded_files();
        let recorder = &mut self.tapes.recorder;
        recorder.earlier.append(&mut recorder.made);
    }

    /// Ends the file of the sound and begins another one.
    pub fn restart_recording(&mut self) -> Result<(), String> {
        if self.recording[0].is_none() {
            return Err("Nothing is recorded now".into());
        }
        self.stop_recording(0);
        self.start_recording(0);
        Ok(())
    }

    /// Stops the recording of the sound and deletes its files.
    pub fn reset_recording(&mut self) -> Result<String, String> {
        if self.recording[0].is_none() {
            return Err("Nothing is recorded now".into());
        }
        self.see_recorded_files();
        self.stop_recording(0);
        let made = std::mem::take(&mut self.tapes.recorder.made);
        let all = made.into_iter().map(|path| (path, 400));
        self.tapes.recorder.unwanted.extend(all);
        Ok("The recording is stopped and deleted".into())
    }

    fn ask_reset(&mut self) {
        match self.recording[0] {
            Some(_) => self.ask(Ask::ResetRecording),
            None => self.say("Nothing is recorded now"),
        }
    }

    /// The files that are written at the moment.
    pub fn files_being_written(&self) -> Vec<PathBuf> {
        self.recordings().map(|r| r.2.path.clone()).collect()
    }

    fn see_recorded_files(&mut self) {
        let sound = self.recordings().find(|r| r.0 == RECORDINGS[0]);
        let Some(path) = sound.map(|r| r.2.path.clone()) else {
            return;
        };
        let recorder = &mut self.tapes.recorder;
        if recorder.earlier.contains(&path) || recorder.unwanted.iter().any(|u| u.0 == path) {
            return;
        }
        match self.recording[0] {
            Some(_) if !recorder.made.contains(&path) => recorder.made.push(path),
            // The last file of one that was given up began in the moment it ended.
            None if !recorder.unwanted.is_empty() => recorder.unwanted.push((path, 400)),
            _ => {}
        }
    }

    /// Runs with every refresh.
    pub fn follow_recorder(&mut self) {
        self.see_recorded_files();
        if self.tapes.recorder.paused && self.need_recording().is_err() {
            self.pause_recording(false);
        }
        if self.tapes.recorder.unwanted.is_empty() {
            return;
        }
        let busy = self.files_being_written();
        self.tapes.recorder.unwanted.retain_mut(|(path, tries)| {
            if busy.contains(path) {
                return true;
            }
            *tries -= 1;
            match std::fs::remove_file(&*path) {
                Ok(()) => false,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                Err(e) if *tries == 0 => {
                    log::warn!(target: "recording", "{}: {e}", path.display());
                    false
                }
                Err(_) => true,
            }
        });
        if self.tapes.recorder.unwanted.is_empty() {
            self.list_recordings();
        }
    }

    /// Whether this file is about to be deleted.
    pub fn is_unwanted(&self, path: &std::path::Path) -> bool {
        self.tapes.recorder.unwanted.iter().any(|u| u.0 == path)
    }

    fn recorder_words(&self) -> String {
        let sound = self.recordings().find(|r| r.0 == RECORDINGS[0]);
        match sound.filter(|_| self.recording[0].is_some()) {
            Some((_, _, file)) => {
                let what = if file.paused { "Paused" } else { "Recording" };
                match file.files {
                    0 | 1 => format!("{what}, {}", time_text(file.seconds)),
                    n => format!("{what}, {}, {n} files", time_text(file.seconds)),
                }
            }
            None if self.recording[0].is_some() => "Recording".into(),
            None => "Not recording".into(),
        }
    }

    /// A line with everything for recording the sound, for any page.
    pub fn recorder_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let records = self.recording[0].is_some();
        let paused = self.is_recording_paused();
        let quiet = |on: bool| if on { 1.0 } else { 0.45 };
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(6.0))
            .child(
                button("recorder record", "Record", records).on_click(Self::act(cx, |s| {
                    if s.recording[0].is_none() {
                        s.start_recording(0);
                    }
                })),
            )
            .child(
                button("recorder stop", "Stop", false)
                    .opacity(quiet(records))
                    .on_click(Self::act(cx, |s| match s.recording[0] {
                        Some(_) => s.stop_recording(0),
                        None => s.say("Nothing is recorded now"),
                    })),
            )
            .child(
                button("recorder pause", "Pause", paused)
                    .opacity(quiet(records))
                    .on_click(Self::act(cx, Self::toggle_recording_pause)),
            )
            .child(
                button("recorder restart", "Restart", false)
                    .opacity(quiet(records))
                    .on_click(Self::act(cx, |s| {
                        let done = s.restart_recording();
                        s.or_say(done);
                    })),
            )
            .child(
                button("recorder reset", "Reset", false)
                    .opacity(quiet(records))
                    .on_click(Self::act(cx, Self::ask_reset)),
            )
            .children((!self.sees_recordings()).then(|| {
                button("recorder browse", "Browse", false)
                    .on_click(Self::act(cx, Self::show_recordings))
            }))
            .child(
                row()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(rgb(hue().text_soft))
                    .child(self.recorder_words()),
            )
            .children(self.info("Recorder", cx))
            .into_any_element()
    }

    /// For other programs.
    pub fn recorder_state(&self) -> Value {
        let files = |index: usize| {
            let all = self.recordings().filter(move |r| r.0 == RECORDINGS[index]);
            all.map(|r| r.2.files).max()
        };
        json!({
            "sound": self.recording[0].is_some(),
            "spectrum": self.recording[1].is_some(),
            "paused": self.is_recording_paused(),
            "files_of_the_sound": files(0),
            "files_of_the_spectrum": files(1),
        })
    }

    pub fn recorder_functions(&self) -> Vec<(&'static str, &'static str, fn(&mut Self))> {
        vec![
            (
                "Pause or go on recording",
                "Recorder",
                Self::toggle_recording_pause,
            ),
            ("Begin a new recording file", "Recorder", |s| {
                let done = s.restart_recording();
                s.or_say(done);
            }),
            (
                "Stop and delete this recording",
                "Recorder",
                Self::ask_reset,
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_means_something() {
        for (name, start) in OPTIONS {
            assert!(entries(name).unwrap().contains(&start), "{name}");
        }
        assert_eq!(value(&FORMATS, "MP3"), Format::Mp3);
        // Whatever a settings file says, there is a kind of file.
        assert_eq!(value(&FORMATS, "?"), Format::Flac);
        assert_eq!(value(&WIDTHS, "3.5 kHz"), 8000);
        assert_eq!(entries("Delay"), None);
    }
}
