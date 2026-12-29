// SPDX-License-Identifier: MPL-2.0

//! The sound of a radio that sends it over the same cable as its commands, such as the (tr)uSDX.
//!
//! Between two commands such a radio says that sound begins, and then every byte is a sample until a semicolon. The
//! other way round everything after its key is sound until the next semicolon. A line at 115200 baud carries just as many
//! samples as the radio plays, so nothing else may be said meanwhile.
//!
//! [`Cable`] is what the rest of the program sees of it. [`Split`] takes the sound out of what arrives, so that whoever
//! speaks to the radio only gets its answers.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::Result;
use crate::definition::RadioSound;
use crate::wire::{Line, Wire};

/// Ends a command and the sound.
const END: u8 = b';';
/// No answer is that long without an end, so it must be sound whose beginning was missed.
const LONGEST: usize = 64;
/// If nobody fetches the sound, older one than this is forgotten.
const KEPT: f64 = 1.0;
/// Without sound for so long there is none.
const PATIENCE: Duration = Duration::from_secs(5);
/// It is measured for so long how many samples there are in a second.
const MEASURED: Duration = Duration::from_secs(3);
/// So much waits in the port of the computer, in seconds. The program may be late by as much.
const AHEAD: f64 = 0.06;
/// So much waits here before that.
const WAITING: f64 = 0.1;
/// The port may be this much faster than its name says.
const FASTER: f64 = 1.005;

/// The sound of a radio with one cable, for whoever listens to it or has something to send.
pub struct Cable {
    sound: RadioSound,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    connected: bool,
    /// How many want to hear it, and how many have something to send.
    listeners: usize,
    senders: usize,
    heard: VecDeque<f32>,
    /// Which of the rates it is.
    rate: usize,
    /// Since when samples are counted, and how many there were.
    count: Option<(Instant, usize)>,
    /// When there was sound, or a reason for silence.
    last: Option<Instant>,
    to_send: VecDeque<u8>,
    /// There was sound since it was connected, so it knows how to do that.
    proven: bool,
    /// It was needed and there was none.
    silent: bool,
}

impl Cable {
    pub(crate) fn new(sound: RadioSound) -> Self {
        Self {
            sound,
            inner: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Somebody begins to listen, or stops. The radio only sends its sound while somebody does.
    pub fn listen(&self, on: bool) {
        let mut inner = self.lock();
        inner.listeners = match on {
            true => inner.listeners + 1,
            false => inner.listeners.saturating_sub(1),
        };
        if on {
            inner.heard.clear();
            (inner.last, inner.silent) = (Some(Instant::now()), false);
        }
    }

    /// Somebody has sound for the radio, or has no more. While this is so, the key of the radio belongs to that sound.
    pub fn prepare(&self, on: bool) {
        let mut inner = self.lock();
        inner.senders = match on {
            true => inner.senders + 1,
            false => inner.senders.saturating_sub(1),
        };
        inner.to_send.clear();
        if on {
            (inner.last, inner.silent) = (Some(Instant::now()), false);
        }
    }

    /// What was heard since the last time, and how many samples a second has.
    pub fn take(&self) -> (f64, Vec<f32>) {
        let mut inner = self.lock();
        let rate = self.sound.rates[inner.rate];
        (rate, inner.heard.drain(..).collect())
    }

    /// Samples per second of what is sent.
    pub fn send_rate(&self) -> u32 {
        self.sound.send_rate
    }

    /// How many more samples to send are wanted now.
    pub fn room(&self) -> usize {
        let most = (f64::from(self.sound.send_rate) * WAITING) as usize;
        most.saturating_sub(self.lock().to_send.len())
    }

    /// Sound to send, 1 is the loudest.
    pub fn give(&self, sound: &[f32]) {
        self.lock().to_send.extend(sound.iter().map(|x| byte(*x)));
    }

    /// Whether everything has left for the port.
    pub fn is_empty(&self) -> bool {
        self.lock().to_send.is_empty()
    }

    /// Why there is no sound.
    pub fn problem(&self) -> Option<String> {
        let inner = self.lock();
        if !inner.connected {
            return Some("The transceiver is not connected".into());
        }
        let is_wanted = inner.listeners + inner.senders > 0;
        // Once it has sent some, it is only silent while somebody presses its own key.
        let is_silent =
            is_wanted && !inner.proven && inner.last.is_some_and(|l| l.elapsed() > PATIENCE);
        (is_silent || inner.silent).then(|| "The transceiver sends no sound over its cable. Its firmware may be too old for that".into())
    }

    pub(crate) fn connect(&self, on: bool) {
        let mut inner = self.lock();
        (inner.connected, inner.last, inner.count) = (on, None, None);
        (inner.proven, inner.silent) = (false, false);
        inner.heard.clear();
        inner.to_send.clear();
    }

    pub(crate) fn is_proven(&self) -> bool {
        self.lock().proven
    }

    /// It does not send any sound, so it will not take any either.
    pub(crate) fn give_up(&self) {
        self.lock().silent = true;
    }

    /// Without its sound switched on the radio does not take any either.
    pub(crate) fn is_wanted(&self) -> bool {
        let inner = self.lock();
        inner.listeners + inner.senders > 0
    }

    pub(crate) fn has_sender(&self) -> bool {
        self.lock().senders > 0
    }

    /// There is a reason for silence, or it begins now.
    pub(crate) fn excuse(&self) {
        let mut inner = self.lock();
        (inner.last, inner.count) = (Some(Instant::now()), None);
    }

    fn hear(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut inner = self.lock();
        let now = Instant::now();
        (inner.last, inner.proven, inner.silent) = (Some(now), true, false);
        let (since, count) = inner.count.unwrap_or((now, 0));
        let count = count + bytes.len();
        inner.count = Some((since, count));
        let time = since.elapsed();
        if time >= MEASURED {
            let real = count as f64 / time.as_secs_f64();
            let away = |rate: &f64| (rate / real).ln().abs();
            let all = self.sound.rates.iter().map(away).enumerate();
            let nearest = all.min_by(|a, b| a.1.total_cmp(&b.1));
            inner.rate = nearest.map_or(0, |n| n.0);
            inner.count = None;
        }
        let new = bytes.iter().map(|b| (f32::from(*b) - 128.0) / 128.0);
        inner.heard.extend(new);
        let most = (self.sound.rates[inner.rate] * KEPT) as usize;
        let old = inner.heard.len().saturating_sub(most);
        inner.heard.drain(..old);
    }

    /// The next samples for the radio, which are silence if there are none.
    fn next(&self, count: usize) -> Vec<u8> {
        let mut inner = self.lock();
        (0..count)
            .map(|_| inner.to_send.pop_front().unwrap_or(128))
            .collect()
    }
}

/// As the radio wants it. A semicolon would end the sound, so its neighbour takes its place.
fn byte(sample: f32) -> u8 {
    match (sample.clamp(-1.0, 1.0) * 127.0 + 128.0).round() as u8 {
        END => END + 1,
        byte => byte,
    }
}

/// Counts out the samples while the radio transmits.
pub(crate) struct Pace {
    since: Instant,
    given: usize,
}

impl Pace {
    pub fn begin() -> Self {
        Self {
            since: Instant::now(),
            given: 0,
        }
    }

    /// Hands over as many samples as the radio needs by now. The port of a real cable tells how many still wait in it,
    /// and so sets the pace by its own clock.
    pub fn go_on(&mut self, cable: &Cable, wire: &mut dyn Wire) -> Result<()> {
        let rate = f64::from(cable.send_rate());
        let ahead = (rate * AHEAD) as usize;
        let due = (self.since.elapsed().as_secs_f64() * rate * FASTER) as usize + ahead;
        let mut count = due.saturating_sub(self.given);
        // After a break of the computer the radio has run dry anyway. What was missed is not made up for, or there
        // would be more to hand over than waits here, and the rest would go out as silence in the middle of the sound.
        if count > 2 * ahead {
            count = ahead.min(cable.lock().to_send.len());
            self.given = due - count;
        }
        if let Some(waiting) = wire.waiting() {
            count = count.min(ahead.saturating_sub(waiting));
        }
        if count > 0 {
            wire.write_sound(&cable.next(count))?;
            self.given += count;
        }
        Ok(())
    }
}

/// A wire that keeps the sound for itself and gives away the rest.
pub(crate) struct Split {
    wire: Box<dyn Wire>,
    cable: Arc<Cable>,
    in_sound: bool,
    /// What has arrived since the last end and may still become the beginning of sound.
    begun: Vec<u8>,
    /// Bytes since the last end.
    length: usize,
    buffer: Vec<u8>,
}

impl Split {
    pub fn new(wire: Box<dyn Wire>, cable: Arc<Cable>) -> Self {
        Self {
            wire,
            cable,
            in_sound: false,
            begun: Vec::new(),
            length: 0,
            buffer: Vec::new(),
        }
    }

    fn sort(&mut self, bytes: &[u8], text: &mut Vec<u8>) {
        let mut rest = bytes;
        while let Some((first, others)) = rest.split_first() {
            if self.in_sound {
                let end = rest.iter().position(|b| *b == END);
                self.cable.hear(&rest[..end.unwrap_or(rest.len())]);
                self.in_sound = end.is_none();
                rest = end.map_or(&[], |end| &rest[end + 1..]);
                (self.length, self.begun) = (0, Vec::new());
                continue;
            }
            rest = others;
            let begins = &self.cable.sound.begins;
            if self.length == self.begun.len() && begins.get(self.length) == Some(first) {
                self.begun.push(*first);
                self.length += 1;
                self.in_sound = self.length == begins.len();
                continue;
            }
            // Sound that goes on after a command begins with a semicolon of its own.
            if self.length == 0 && *first == END {
                continue;
            }
            // It was only the beginning of something else.
            text.append(&mut self.begun);
            text.push(*first);
            self.length += 1;
            if *first == END {
                self.length = 0;
            } else if self.length > LONGEST {
                self.in_sound = true;
            }
        }
    }
}

impl Wire for Split {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.wire.write(bytes)
    }

    fn read(&mut self, into: &mut Vec<u8>, wait: Duration) -> Result<()> {
        let mut buffer = std::mem::take(&mut self.buffer);
        buffer.clear();
        let done = self.wire.read(&mut buffer, wait);
        self.sort(&buffer, into);
        self.buffer = buffer;
        done
    }

    fn keep(&mut self) -> Result<()> {
        self.wire.keep()
    }

    fn line(&mut self, line: Line, on: bool) -> Result<()> {
        self.wire.line(line, on)
    }

    fn waiting(&mut self) -> Option<usize> {
        self.wire.waiting()
    }

    fn write_sound(&mut self, bytes: &[u8]) -> Result<()> {
        self.wire.write_sound(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Silent;

    impl Wire for Silent {
        fn write(&mut self, _: &[u8]) -> Result<()> {
            Ok(())
        }

        fn read(&mut self, _: &mut Vec<u8>, _: Duration) -> Result<()> {
            Ok(())
        }
    }

    fn split() -> (Split, Arc<Cable>) {
        let radio = crate::definition("usdx").unwrap();
        let cable = Arc::new(Cable::new(radio.sound.clone().unwrap()));
        (Split::new(Box::new(Silent), cable.clone()), cable)
    }

    #[test]
    fn answers_and_sound_are_told_apart() {
        let all = b"ID020;US\x80\x81US\x82;FA00007100000;;US\x90;?;UB;U;";
        // However the bytes are cut into pieces.
        for size in 1..all.len() {
            let (mut split, cable) = split();
            let mut text = Vec::new();
            for piece in all.chunks(size) {
                split.sort(piece, &mut text);
            }
            assert_eq!(text, b"ID020;FA00007100000;?;UB;U;", "{size}");
            let sound: Vec<_> = cable.take().1.iter().map(|x| x * 128.0 + 128.0).collect();
            assert_eq!(sound, [128.0, 129.0, 85.0, 83.0, 130.0, 144.0], "{size}");
        }
    }

    #[test]
    fn a_missed_beginning_does_not_last() {
        let (mut split, cable) = split();
        let mut text = Vec::new();
        split.sort(&[130; 500], &mut text);
        assert!(text.len() <= LONGEST + 1);
        assert!(cable.take().1.len() > 400);
        text.clear();
        split.sort(b";FA00007100000;", &mut text);
        assert_eq!(text, b"FA00007100000;");
    }

    /// Writes down what it is given.
    struct Kept(Arc<Mutex<Vec<u8>>>);

    impl Wire for Kept {
        fn write(&mut self, bytes: &[u8]) -> Result<()> {
            self.0.lock().unwrap().extend(bytes);
            Ok(())
        }

        fn read(&mut self, _: &mut Vec<u8>, _: Duration) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_break_of_the_computer_adds_no_silence() {
        let (_, cable) = split();
        let (kept, mut pace) = (Arc::new(Mutex::new(Vec::new())), Pace::begin());
        let mut wire = Kept(kept.clone());
        cable.give(&vec![0.5; cable.room()]);
        pace.go_on(&cable, &mut wire).unwrap();
        // Much longer than what waits here lasts.
        std::thread::sleep(Duration::from_millis(400));
        pace.go_on(&cable, &mut wire).unwrap();
        cable.give(&vec![0.5; cable.room()]);
        std::thread::sleep(Duration::from_millis(20));
        pace.go_on(&cable, &mut wire).unwrap();
        let kept = kept.lock().unwrap();
        assert!(
            kept.len() > 1_200 && kept.iter().all(|b| *b == 192),
            "{}",
            kept.len()
        );
    }

    #[test]
    fn the_pace_is_that_of_the_radio() {
        let (_, cable) = split();
        let rate = f64::from(cable.send_rate());
        let (kept, mut pace) = (Arc::new(Mutex::new(Vec::new())), Pace::begin());
        let mut wire = Kept(kept.clone());
        // Breaks of this computer, which are not made up for. Only what goes beyond them counts as too slow.
        let (begin, mut last, mut breaks) = (Instant::now(), Instant::now(), 0.0);
        while begin.elapsed() < Duration::from_millis(1_500) {
            cable.give(&vec![0.5; cable.room()]);
            pace.go_on(&cable, &mut wire).unwrap();
            let gap = last.elapsed().as_secs_f64();
            if gap > AHEAD {
                breaks += gap;
            }
            last = Instant::now();
            // Never more than the radio plays in this time, or it would have to throw some away.
            let most = begin.elapsed().as_secs_f64() * rate * FASTER + rate * AHEAD + 1.0;
            assert!(kept.lock().unwrap().len() as f64 <= most);
            std::thread::sleep(Duration::from_millis(3));
        }
        let (count, time) = (kept.lock().unwrap().len() as f64, last - begin);
        let least = (time.as_secs_f64() - breaks) * rate;
        assert!(count >= least, "{count} samples, {breaks} s of breaks");
        // And none of it is silence, as there was always something to send.
        assert!(kept.lock().unwrap().iter().all(|b| *b == 192));
    }

    #[test]
    fn no_sample_ends_the_sound() {
        let all: Vec<u8> = (-1100..=1100).map(|i| byte(i as f32 / 1000.0)).collect();
        assert!(!all.contains(&END));
        assert_eq!((all[0], all[1100], all[2200]), (1, 128, 255));
        assert!(all.is_sorted());
    }
}
