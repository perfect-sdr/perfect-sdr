// SPDX-License-Identifier: MPL-2.0

//! Reads or writes a radio in a thread of its own, because it takes some seconds.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::image::Image;
use crate::port::Port;
use crate::uv5r::{PIECES, Radio};

/// How often it goes on after something went wrong while writing.
const ATTEMPTS: usize = 3;
/// The radio needs so long until it listens again.
const PAUSE: Duration = Duration::from_secs(2);

pub enum Task {
    Read,
    /// Writes what was changed since `before` was read.
    Write {
        before: Image,
        after: Image,
    },
    /// Makes the radio as it was in this backup.
    Restore(Image),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Progress {
    /// What it does, such as "Reading".
    pub doing: &'static str,
    /// From 0 to 1.
    pub done: f32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Done {
    /// What the radio has now.
    pub image: Image,
    /// Pieces of its memory that were written.
    pub written: usize,
}

#[derive(Default)]
struct Shared {
    progress: Progress,
    result: Option<Result<Done, String>>,
}

pub struct Job {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

/// Is given the whole memory before anything is written. If it cannot be kept, nothing is.
type Keep = Box<dyn FnOnce(&Image) -> Result<(), String> + Send>;

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

impl Job {
    pub fn start(address: String, task: Task, keep: Keep) -> Self {
        let (shared, stop) = (Arc::<Mutex<Shared>>::default(), Arc::default());
        let work = Work {
            shared: Arc::clone(&shared),
            stop: Arc::clone(&stop),
        };
        std::thread::spawn(move || {
            let result = work.run(&address, task, keep);
            lock(&work.shared).result = Some(result);
        });
        Self { shared, stop }
    }

    pub fn progress(&self) -> Progress {
        lock(&self.shared).progress.clone()
    }

    /// The result, once.
    pub fn finished(&self) -> Option<Result<Done, String>> {
        lock(&self.shared).result.take()
    }

    /// Ends the reading. What is being written is finished, because half of it is worse.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Work {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

impl Work {
    fn tell(&self, doing: &'static str, done: usize, all: usize) {
        lock(&self.shared).progress = Progress {
            doing,
            done: done as f32 / all.max(1) as f32,
        };
    }

    fn run(&self, address: &str, task: Task, keep: Keep) -> Result<Done, String> {
        self.tell("Connecting", 0, 1);
        let mut port = Port::open(address)?;
        let mut radio = Radio::greet(&mut port)?;
        let image = radio.read(|done| {
            self.tell("Reading", done, PIECES);
            !self.stop.load(Ordering::Relaxed)
        })?;
        keep(&image)
            .map_err(|e| format!("The backup could not be saved, so nothing was written: {e}"))?;
        let wanted = match task {
            Task::Read => return Ok(Done { image, written: 0 }),
            Task::Write { before, after } => image.with_changes(&before, &after).ok_or(
                "This radio has other channels than the one that was read. Read it first. Nothing was written",
            )?,
            Task::Restore(kept) if !image.same_kind(&kept) => {
                return Err(
                    "The backup is of a radio with another version. Nothing was written".into(),
                );
            }
            Task::Restore(kept) => image.restored(&kept),
        };
        self.write(radio, image, &wanted)
    }

    fn write(&self, mut radio: Radio, mut image: Image, wanted: &Image) -> Result<Done, String> {
        let all = image.rows_to(wanted).len();
        let mut problem = String::new();
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                // Whatever went wrong, only the radio itself knows what it has now.
                std::thread::sleep(PAUSE);
                match self.again(&mut radio, &image) {
                    Ok(now) => image = now,
                    Err(e) => {
                        problem = e;
                        continue;
                    }
                }
            }
            let rows = image.rows_to(wanted);
            if rows.is_empty() {
                return Ok(Done {
                    image,
                    written: all,
                });
            }
            let mut write = || {
                for (number, address) in rows.iter().enumerate() {
                    self.tell("Writing", number, rows.len());
                    radio.write(*address, wanted.row(*address))?;
                }
                self.tell("Checking", 1, 1);
                radio.look_again(&rows, &mut image)
            };
            match write() {
                Ok(()) if image.rows_to(wanted).is_empty() => {
                    return Ok(Done {
                        image,
                        written: all,
                    });
                }
                Ok(()) => problem = "The radio did not keep what was written".into(),
                Err(e) => problem = e,
            }
        }
        Err(format!(
            "{problem}. The radio may have only a part of the changes. Switch it off and on and write again, or put the backup back"
        ))
    }

    fn again(&self, radio: &mut Radio, before: &Image) -> Result<Image, String> {
        self.tell("Connecting again", 0, 1);
        radio.greet_again()?;
        let image = radio.read(|done| {
            self.tell("Reading again", done, PIECES);
            true
        })?;
        match image.same_kind(before) {
            true => Ok(image),
            false => Err("Another radio is on the cable now".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::made_up::{self, Fault, MadeUp};

    fn run(radio: &MadeUp, task: Task) -> (Result<Done, String>, Option<Image>) {
        let kept = Arc::new(Mutex::new(None));
        let keep = kept.clone();
        let keep: Keep = Box::new(move |image| {
            *keep.lock().unwrap() = Some(image.clone());
            Ok(())
        });
        let job = Job::start(radio.address(), task, keep);
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(result) = job.finished() {
                let kept = kept.lock().unwrap().take();
                return (result, kept);
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn changed(before: &Image) -> Image {
        let mut after = before.clone();
        let mut channel = before.channel(0).unwrap();
        channel.name = "ISS R1".into();
        channel.receive = 437_810_000;
        after.set_channel(100, Some(&channel)).unwrap();
        after.set_channel(1, None).unwrap();
        after
    }

    #[test]
    fn reads_writes_and_puts_back() {
        let radio = MadeUp::start(made_up::image());
        let (result, kept) = run(&radio, Task::Read);
        let before = result.unwrap().image;
        assert_eq!((&before, kept.as_ref()), (&made_up::image(), Some(&before)));

        let after = changed(&before);
        let task = Task::Write {
            before: before.clone(),
            after: after.clone(),
        };
        let (result, kept) = run(&radio, task);
        let done = result.unwrap();
        assert_eq!((done.image, done.written), (after.clone(), 4));
        assert_eq!(kept, Some(before.clone()));
        assert_eq!(radio.image(), after);
        assert_eq!(radio.written().len(), 4, "only what is different");

        let (result, kept) = run(&radio, Task::Restore(before.clone()));
        assert_eq!(result.unwrap().image, before);
        assert_eq!(kept, Some(after));
        assert_eq!(radio.image(), before);
    }

    #[test]
    fn goes_on_after_a_break() {
        for fault in [Fault::Silent(2), Fault::Forgets(1), Fault::Refuses(3)] {
            let before = made_up::image();
            let after = changed(&before);
            let radio = MadeUp::start(before.clone());
            radio.break_down(fault);
            let task = Task::Write {
                before,
                after: after.clone(),
            };
            assert_eq!(run(&radio, task).0.unwrap().image, after, "{fault:?}");
            assert_eq!(radio.image(), after);
        }
    }

    #[test]
    fn writes_nothing_when_something_is_wrong() {
        let before = made_up::image();
        let after = changed(&before);

        // Another radio of the same kind.
        let mut other = before.clone();
        other.set_channel(5, None).unwrap();
        other.set_channel(60, before.channel(0).as_ref()).unwrap();
        let radio = MadeUp::start(other.clone());
        let task = || Task::Write {
            before: before.clone(),
            after: after.clone(),
        };
        assert!(
            run(&radio, task())
                .0
                .unwrap_err()
                .contains("other channels")
        );
        assert_eq!(radio.image(), other);

        // A backup from another version.
        let mut old = before.clone();
        old.put(0x1ef0, b"BFB230 ");
        let radio = MadeUp::start(old);
        let result = run(&radio, Task::Restore(before.clone())).0;
        assert!(result.unwrap_err().contains("another version"));

        // The disk is full.
        let radio = MadeUp::start(before.clone());
        let job = Job::start(
            radio.address(),
            task(),
            Box::new(|_| Err("no space".into())),
        );
        let end = Instant::now() + Duration::from_secs(30);
        let result = loop {
            match job.finished() {
                Some(result) => break result,
                None => std::thread::sleep(Duration::from_millis(5)),
            }
            assert!(Instant::now() < end);
        };
        assert!(result.unwrap_err().contains("no space"));
        assert!(radio.written().is_empty());
    }

    #[test]
    fn understands_the_first_ones_and_those_with_a_long_name() {
        for fault in [Fault::OldHello, Fault::LongIdent, Fault::LateYes] {
            let radio = MadeUp::start(made_up::image());
            radio.break_down(fault);
            let image = run(&radio, Task::Read).0.unwrap().image;
            assert_eq!(image, made_up::image(), "{fault:?}");
        }
        let radio = MadeUp::start(made_up::image());
        radio.break_down(Fault::Off);
        let error = run(&radio, Task::Read).0.unwrap_err();
        assert!(error.contains("does not answer"), "{error}");
    }
}
