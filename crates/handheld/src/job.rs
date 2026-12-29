// SPDX-License-Identifier: MPL-2.0

//! Reads or writes a radio in a thread of its own, because it takes some seconds.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::family::{Family, Speech};
use crate::image::Image;
use crate::port::Port;
use crate::{
    alinco, at778, bcm220, bj9900, btech, d9000, dr735, ft4, ft2800, ha1, icom, kenwood, leixen,
    lt725, m6, program, rh5pro, th9800, thd74, thk20, tk11, uv5r, uv17, uv17pro, uv88, uvk5,
    uvl15w, v6, wouxun, yaesu,
};

/// How often it goes on after something went wrong while writing.
const ATTEMPTS: usize = 3;
/// The radio needs so long until it listens again.
const PAUSE: Duration = Duration::from_secs(2);

pub(crate) const SILENT: &str = "The radio does not answer. Switch it on, turn up its volume and push the plug in until it clicks";

/// How a family talks over the cable. The program asks, the radio only answers.
pub(crate) trait Radio {
    /// Begins, also once more after something went wrong. Returns what the radio says it is.
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String>;
    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String>;
    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String>;
    /// At the end, with whether something was written.
    fn end(&mut self, _: &mut Port, _: bool) -> Result<(), String> {
        Ok(())
    }
}

/// A radio on the cable.
struct Link {
    family: Family,
    port: Port,
    radio: Box<dyn Radio>,
    ident: Vec<u8>,
}

impl Link {
    fn open(address: &str, family: Family) -> Result<Self, String> {
        let mut port = Port::open(address, family.facts().baud)?;
        let mut radio: Box<dyn Radio> = match &family.facts().speech {
            Speech::Uv5r(hello) => Box::new(uv5r::Talk(hello)),
            Speech::UvK5(_) => Box::new(uvk5::Talk(family)),
            Speech::Uv17Pro(start) => Box::new(uv17pro::Talk::new(start)),
            Speech::Uv88(word) => Box::new(uv88::Talk::new(family, word)),
            Speech::Seeded(other) => Box::new(rh5pro::Talk::new(family.facts().baud, *other)),
            Speech::Echoed(name) => Box::new(ft4::Talk::new(name)),
            Speech::Plain(names) => Box::new(at778::Talk::new(names)),
            Speech::Icom(how) => Box::new(icom::Talk::new(family, how)),
            Speech::Copied(how) if how.is_framed() => {
                Box::new(ft2800::Talk::new(how, family.facts().size))
            }
            Speech::Copied(how) => Box::new(yaesu::Talk::new(how, family.facts().size)),
            Speech::Mobile(how) => Box::new(btech::Talk::new(family, how)),
            Speech::Tyt(how) => Box::new(th9800::Talk::new(how)),
            Speech::Lines(how) => Box::new(kenwood::Talk::new(how)),
            Speech::Asked(how) => Box::new(alinco::Talk::new(how)),
            Speech::Luiton(name) => Box::new(lt725::Talk::new(name)),
            Speech::Paged => Box::new(v6::Talk::new()),
            Speech::Shifted => Box::new(uvl15w::Talk::new()),
            Speech::Parted(kind) => Box::new(ha1::Talk::new(kind)),
            Speech::Bracketed => Box::new(d9000::Talk::new()),
            Speech::Unasked => Box::new(bj9900::Talk),
            Speech::Programmed(name) => Box::new(thd74::Talk::new(name)),
            Speech::Keyed => Box::new(thk20::Talk::default()),
            Speech::Rowwise => Box::new(dr735::Talk::default()),
            Speech::Either => Box::new(bcm220::Talk::default()),
            Speech::Wide => Box::new(tk11::Talk),
            Speech::Summed => Box::new(m6::Talk::new()),
            Speech::Mapped(how) => Box::new(uv17::Talk::new(how)),
            Speech::Leixen(how) => Box::new(leixen::Talk::new(how)),
            Speech::Framed(hello) => Box::new(leixen::Talk::like(hello)),
            Speech::Wouxun(frames) => Box::new(wouxun::Talk::new(family, frames)),
            Speech::Words(words) => Box::new(program::Talk::new(family, words)),
        };
        let ident = radio.greet(&mut port)?;
        Ok(Self {
            family,
            port,
            radio,
            ident,
        })
    }

    fn greet_again(&mut self) -> Result<(), String> {
        self.ident = self.radio.greet(&mut self.port)?;
        Ok(())
    }

    /// Everything the radio has. `step` is told how far it is and says whether to go on.
    fn read(&mut self, mut step: impl FnMut(usize, usize) -> bool) -> Result<Image, String> {
        let mut image = Image::empty(self.family, self.ident.clone());
        let facts = self.family.facts();
        let pieces = facts.read.iter().cloned();
        let pieces: Vec<usize> = pieces.flat_map(|r| r.step_by(facts.piece)).collect();
        for (number, address) in pieces.iter().enumerate() {
            let piece = self.radio.piece(&mut self.port, *address, facts.piece)?;
            // The last one can go beyond the end.
            let count = piece.len().min(facts.size - address);
            image.put(*address, &piece[..count]);
            if !step(number + 1, pieces.len()) {
                return Err("Stopped. Nothing was written".into());
            }
        }
        Ok(image)
    }

    /// Reads again the pieces in which these rows are.
    fn look_again(&mut self, rows: &[usize], image: &mut Image) -> Result<(), String> {
        let facts = self.family.facts();
        let size = facts.piece;
        let mut pieces: Vec<_> = rows
            .iter()
            .flat_map(|r| (r / size * size..r + facts.block).step_by(size))
            .collect();
        pieces.dedup();
        for address in pieces {
            let piece = self.radio.piece(&mut self.port, address, size)?;
            image.put(address, &piece);
        }
        Ok(())
    }
}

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
    pub fn start(address: String, family: Family, task: Task, keep: Keep) -> Self {
        let (shared, stop) = (Arc::<Mutex<Shared>>::default(), Arc::default());
        let work = Work {
            shared: Arc::clone(&shared),
            stop: Arc::clone(&stop),
        };
        std::thread::spawn(move || {
            let result = work.run(&address, family, task, keep);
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

    fn run(&self, address: &str, family: Family, task: Task, keep: Keep) -> Result<Done, String> {
        let known = match &task {
            Task::Read => family,
            Task::Write { before, .. } => before.family(),
            Task::Restore(kept) => kept.family(),
        };
        if known != family {
            return Err(format!(
                "This is the memory of a {}, not of a {}. Nothing was written",
                known.model(),
                family.model()
            ));
        }
        // Some only send when a key on them is pressed.
        let hand = family.by_hand();
        self.tell(hand.map_or("Connecting", |h| h.give), 0, 1);
        let mut link = Link::open(address, family)?;
        let image = link.read(|done, all| {
            self.tell("Reading", done, all);
            !self.stop.load(Ordering::Relaxed)
        })?;
        keep(&image)
            .map_err(|e| format!("The backup could not be saved, so nothing was written: {e}"))?;
        let wanted = match task {
            Task::Read => {
                link.radio.end(&mut link.port, false)?;
                return Ok(Done { image, written: 0 });
            }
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
        image.may_be_written()?;
        let done = self.write(&mut link, image, &wanted)?;
        link.radio.end(&mut link.port, done.written > 0)?;
        Ok(done)
    }

    fn write(&self, link: &mut Link, mut image: Image, wanted: &Image) -> Result<Done, String> {
        let all = image.rows_to(wanted).len();
        let mut problem = String::new();
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                // Whatever went wrong, only the radio itself knows what it has now.
                std::thread::sleep(PAUSE);
                match self.again(link, &image) {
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
                    let hand = link.family.by_hand().filter(|_| number == 0);
                    self.tell(hand.map_or("Writing", |h| h.take), number, rows.len());
                    link.radio
                        .write(&mut link.port, *address, wanted.row(*address))?;
                }
                self.tell("Checking", 1, 1);
                link.look_again(&rows, &mut image)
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

    fn again(&self, link: &mut Link, before: &Image) -> Result<Image, String> {
        let hand = link.family.by_hand();
        self.tell(hand.map_or("Connecting again", |h| h.give), 0, 1);
        link.greet_again()?;
        let image = link.read(|done, all| {
            self.tell("Reading again", done, all);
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
    use crate::Tone;
    use crate::made_up::{self, Fault, MadeUp};

    fn run(radio: &MadeUp, task: Task) -> (Result<Done, String>, Option<Image>) {
        let kept = Arc::new(Mutex::new(None));
        let keep = kept.clone();
        let keep: Keep = Box::new(move |image| {
            *keep.lock().unwrap() = Some(image.clone());
            Ok(())
        });
        let family = radio.image().family();
        let job = Job::start(radio.address(), family, task, keep);
        // Long, because all families run side by side and a slow machine has few cores.
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            if let Some(result) = job.finished() {
                let kept = kept.lock().unwrap().take();
                return (result, kept);
            }
            assert!(Instant::now() < end, "{family:?} did not finish");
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
            Family::Uv5r,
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

    /// An older Kenwood is asked once more for a frequency to send on that is far away.
    #[test]
    fn far_frequencies_of_an_older_kenwood() {
        let first = made_up::image_of(Family::ThF6);
        let radio = MadeUp::start(first.clone());
        let before = run(&radio, Task::Read).0.unwrap().image;
        assert_eq!(before, first);
        let mut after = before.clone();
        let mut channel = before.channel(0).unwrap();
        channel.send = Some(channel.receive + 290_000_000);
        after.set_channel(3, Some(&channel)).unwrap();
        let write = Task::Write {
            before: before.clone(),
            after: after.clone(),
        };
        run(&radio, write).0.unwrap();
        assert_eq!(radio.image(), after);
        let read = run(&radio, Task::Read).0.unwrap().image;
        assert_eq!(read.channel(3), Some(channel));
        // And it is gone again when the channel sends close by.
        run(&radio, Task::Restore(before.clone())).0.unwrap();
        assert_eq!(radio.image(), before);
    }

    /// Only some at a time: on a machine with few cores, hundreds of made-up radios side by side answer so late
    /// that the waits of the program run out. Most of the time a radio is waited for, so more than one for each
    /// core is fine, and one after the other would take many minutes.
    #[test]
    fn every_family_is_read_and_written() {
        let workers = 4 * std::thread::available_parallelism().map_or(2, |cores| cores.get());
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let place = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        match Family::ALL.get(place) {
                            Some(family) => read_and_written(*family),
                            None => break,
                        }
                    }
                });
            }
        });
    }

    fn read_and_written(family: Family) {
        let first = made_up::image_of(family);
        let number = made_up::first_of(family);
        let radio = MadeUp::start(first.clone());
        // The two that know another first word.
        if family.is_like_uv5r() || family == Family::Bf888s {
            radio.break_down(Fault::OldHello);
        }
        let (result, kept) = run(&radio, Task::Read);
        let before = result.unwrap_or_else(|e| panic!("{family:?}: {e}")).image;
        assert_eq!((&before, kept.as_ref()), (&first, Some(&before)));
        assert_eq!(radio.restarts(), 0);

        let mut after = before.clone();
        let mut channel = before.channel(number).unwrap();
        if family.is_fixed() {
            channel.send_tone = Tone::Ctcss(670);
            channel.name.truncate(1);
            after.set_channel(number, Some(&channel)).unwrap();
        } else {
            // The smallest radios have two places, and only one channel in them.
            let next = before.channel(number + 1);
            channel.receive = next.map_or(channel.receive + 25_000, |c| c.receive);
            let far = (number + 9).min(family.numbers().end - 1);
            after.set_channel(far, Some(&channel)).unwrap();
            if far != number + 1 {
                after.set_channel(number + 1, None).unwrap();
            }
        }
        if let Some(squelch) = family.settings().first() {
            let last = squelch.values.last().unwrap();
            after.set_setting(squelch, last).unwrap();
        }
        let task = |before: &Image, after: &Image| Task::Write {
            before: before.clone(),
            after: after.clone(),
        };
        for fault in [Fault::Silent(1), Fault::Forgets(0), Fault::Refuses(1)] {
            // These cannot be read again after they were written, so their word counts.
            let speech = &family.facts().speech;
            let trusted = matches!(speech, Speech::Icom(_) | Speech::Copied(_));
            if trusted && fault == Fault::Forgets(0) {
                continue;
            }
            // And some say nothing at all while they take most of it.
            if matches!(speech, Speech::Copied(how) if how.is_unanswered()) {
                continue;
            }
            let radio = MadeUp::start(before.clone());
            radio.break_down(fault);
            let (result, kept) = run(&radio, task(&before, &after));
            let done = result.unwrap_or_else(|e| panic!("{family:?} {fault:?}: {e}"));
            assert_eq!((&done.image, kept.as_ref()), (&after, Some(&before)));
            assert_eq!(radio.image(), after, "{family:?} {fault:?}");
            let own = family.facts().own;
            let written = radio.written();
            assert!(!written.iter().any(|a| own.iter().any(|o| o.contains(a))));
            let restarts = matches!(family.facts().speech, Speech::UvK5(_) | Speech::Wide);
            let again = restarts || family == Family::BfT1;
            // The made-up radio counts that in its own thread, a moment after it was told.
            let end = Instant::now() + Duration::from_secs(10);
            while radio.restarts() < usize::from(again) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(radio.restarts(), usize::from(again), "{family:?} {fault:?}");
        }

        // The backup goes back, but not what belongs to the radio alone.
        let mut radio_now = after.clone();
        let own = family.facts().own.first().map(|o| o.start);
        if let Some(own) = own {
            radio_now.put(own, &[7]);
        }
        let radio = MadeUp::start(radio_now);
        run(&radio, Task::Restore(before.clone())).0.unwrap();
        let mut expected = before.clone();
        if let Some(own) = own {
            expected.put(own, &[7]);
        }
        assert_eq!(radio.image(), expected, "{family:?}");

        // One of each way to talk is enough, because it takes long.
        if [Family::UvK5, Family::BfT1].contains(&family) {
            radio.break_down(Fault::Off);
            let error = run(&radio, Task::Read).0.unwrap_err();
            assert!(error.contains("does not answer"), "{error}");
        }
    }

    #[test]
    fn families_are_not_mixed_up() {
        let start = |radio: &MadeUp, family, task| {
            let job = Job::start(radio.address(), family, task, Box::new(|_| Ok(())));
            let end = Instant::now() + Duration::from_secs(60);
            loop {
                if let Some(result) = job.finished() {
                    return result.unwrap_err();
                }
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let radio = MadeUp::start(made_up::image_of(Family::UvB5));
        let error = start(&radio, Family::Bf888s, Task::Read);
        assert!(error.contains("is a UV-B5, not a BF-888S"), "{error}");
        let backup = Task::Restore(made_up::image_of(Family::UvK5));
        let error = start(&radio, Family::UvB5, backup);
        assert!(error.contains("memory of a UV-K5"), "{error}");
        assert!(radio.written().is_empty());

        // A program in the radio that nobody here knows is read, but not written.
        let known = made_up::image_of(Family::UvK5);
        let mut strange = Image::empty(Family::UvK5, b"F4HWN v5.0".into());
        strange.put(0, known.bytes(0..0x2000));
        let mut after = strange.clone();
        after.set_channel(1, None).unwrap();
        let radio = MadeUp::start(strange.clone());
        assert_eq!(run(&radio, Task::Read).0.unwrap().image, strange);
        let task = Task::Write {
            before: strange,
            after,
        };
        let error = run(&radio, task).0.unwrap_err();
        assert!(error.contains("only read"), "{error}");
        assert!(radio.written().is_empty());

        let radio = MadeUp::start(known);
        radio.break_down(Fault::Locked);
        let error = run(&radio, Task::Read).0.unwrap_err();
        assert!(error.contains("locked"), "{error}");
    }

    #[test]
    fn a_newer_program_is_told_apart() {
        let radio = MadeUp::start(made_up::image_of(Family::Uv5rmPlus));
        radio.break_down(Fault::NewerProgram);
        let error = run(&radio, Task::Read).0.unwrap_err();
        assert!(error.contains("newer program"), "{error}");
    }
}
