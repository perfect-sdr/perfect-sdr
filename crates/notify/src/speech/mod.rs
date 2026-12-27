// SPDX-License-Identifier: MPL-2.0

//! Reads a text aloud with the voice of the system.

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod program;
mod words;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

#[cfg(target_os = "android")]
pub use android::prepare;
pub use words::words_for;

#[cfg(target_os = "android")]
use android::System;
#[cfg(target_os = "ios")]
use ios::System;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use program::System;

/// If more wait, the oldest is forgotten: old news help nobody.
const WAITING: usize = 3;
/// An alarm is one sentence. Nobody listens to a longer text.
const LONGEST: usize = 500;

/// Something to be read. Volume, rate and pitch go from 0 to 100, and 50 is the usual rate and pitch of the voice.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Speech {
    pub text: String,
    pub volume: u8,
    pub rate: u8,
    pub pitch: u8,
}

impl Speech {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            volume: 100,
            rate: 50,
            pitch: 50,
        }
    }

    /// One line without anything that a voice could take for a command.
    fn cleaned(mut self) -> Self {
        let plain = self.text.chars().map(|c| match c {
            c if c.is_control() => ' ',
            // Voices of Apple take commands in double brackets.
            '[' | ']' => ' ',
            c => c,
        });
        self.text = plain.take(LONGEST).collect::<String>().trim().into();
        self.volume = self.volume.min(100);
        self.rate = self.rate.min(100);
        self.pitch = self.pitch.min(100);
        self
    }
}

/// Something that can read aloud. The app can use its own in a test.
pub trait Voice: Send {
    /// Returns after the text was read, or soon after `stop` says so.
    fn speak(&mut self, speech: &Speech, stop: &dyn Fn() -> bool) -> Result<(), String>;
}

/// Whether the system can read aloud, or what is missing.
pub fn is_available() -> Result<(), String> {
    System::is_available()
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<Speech>,
    speaking: bool,
    ended: bool,
    error: Option<String>,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    news: Condvar,
    /// Raised to stop what is being read.
    stops: AtomicU64,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Reads one text after the other in a thread of its own, until dropped.
pub struct Speaker(Arc<Shared>);

impl Default for Speaker {
    fn default() -> Self {
        Self::new()
    }
}

impl Speaker {
    /// With the voice of the system.
    pub fn new() -> Self {
        Self::with(System::new())
    }

    pub fn with(voice: impl Voice + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let own = shared.clone();
        let thread = std::thread::Builder::new()
            .name("speech".into())
            .spawn(move || run(&own, voice));
        if let Err(e) = thread {
            shared.lock().error = Some(e.to_string());
        }
        Self(shared)
    }

    /// Reads it as soon as the ones before are done. [`words_for`] prepares the text.
    pub fn say(&self, speech: Speech) {
        let speech = speech.cleaned();
        if speech.text.is_empty() {
            return;
        }
        let mut queue = self.0.lock();
        queue.waiting.push_back(speech);
        while queue.waiting.len() > WAITING {
            queue.waiting.pop_front();
        }
        self.0.news.notify_one();
    }

    /// Stops at once and forgets what waits.
    pub fn silence(&self) {
        let mut queue = self.0.lock();
        queue.waiting.clear();
        self.0.stops.fetch_add(1, Ordering::Relaxed);
    }

    /// Whether something is read or waits.
    pub fn is_busy(&self) -> bool {
        let queue = self.0.lock();
        queue.speaking || !queue.waiting.is_empty()
    }

    /// What went wrong with the last text. Nothing if it was read.
    pub fn error(&self) -> Option<String> {
        self.0.lock().error.clone()
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.silence();
        self.0.lock().ended = true;
        self.0.news.notify_one();
    }
}

fn run(shared: &Shared, mut voice: impl Voice) {
    let mut queue = shared.lock();
    loop {
        if queue.ended {
            return;
        }
        let Some(speech) = queue.waiting.pop_front() else {
            queue = shared
                .news
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        queue.speaking = true;
        let now = shared.stops.load(Ordering::Relaxed);
        drop(queue);
        let result = voice.speak(&speech, &|| shared.stops.load(Ordering::Relaxed) != now);
        queue = shared.lock();
        queue.speaking = false;
        queue.error = result.err();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::{Duration, Instant};

    use super::*;

    /// Tells what it reads and needs a word to go on.
    struct Slow(Sender<String>, Receiver<Result<(), String>>);

    impl Voice for Slow {
        fn speak(&mut self, speech: &Speech, stop: &dyn Fn() -> bool) -> Result<(), String> {
            self.0.send(speech.text.clone()).unwrap();
            loop {
                match self.1.recv_timeout(Duration::from_millis(1)) {
                    Ok(result) => return result,
                    Err(_) if stop() => return Ok(()),
                    Err(_) => {}
                }
            }
        }
    }

    fn slow() -> (Speaker, Receiver<String>, Sender<Result<(), String>>) {
        let (heard, hear) = channel();
        let (go, wait) = channel();
        (Speaker::with(Slow(heard, wait)), hear, go)
    }

    const SOON: Duration = Duration::from_secs(20);

    fn until(done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < SOON);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn forgets_the_oldest() {
        let (speaker, hear, go) = slow();
        speaker.say(Speech::new("1"));
        assert_eq!(hear.recv_timeout(SOON).unwrap(), "1");
        for text in ["2", "3", " \n", "4", "5"] {
            speaker.say(Speech::new(text));
        }
        assert!(speaker.is_busy());
        for expected in ["3", "4", "5"] {
            go.send(Ok(())).unwrap();
            assert_eq!(hear.recv_timeout(SOON).unwrap(), expected);
        }
        go.send(Err("no voice".into())).unwrap();
        until(|| !speaker.is_busy());
        assert_eq!(speaker.error().unwrap(), "no voice");
    }

    #[test]
    fn can_be_silenced() {
        let (speaker, hear, _go) = slow();
        for text in ["1", "2", "3"] {
            speaker.say(Speech::new(text));
        }
        assert_eq!(hear.recv_timeout(SOON).unwrap(), "1");
        speaker.silence();
        until(|| !speaker.is_busy());
        speaker.say(Speech::new("4"));
        assert_eq!(hear.recv_timeout(SOON).unwrap(), "4");
        // Dropping it ends the thread and with it the voice.
        drop(speaker);
        assert!(hear.recv_timeout(SOON).is_err());
    }

    #[test]
    fn cleans_the_text() {
        let speech = Speech {
            text: format!("\u{1b}Q1ABC\n[[volm 9]] {}", "a".repeat(900)),
            volume: 200,
            rate: 101,
            pitch: 255,
        };
        let clean = speech.cleaned();
        assert!(clean.text.starts_with("Q1ABC   volm 9   aaa"));
        assert_eq!((clean.volume, clean.rate, clean.pitch), (100, 100, 100));
        assert!(clean.text.len() <= LONGEST);
    }
}
