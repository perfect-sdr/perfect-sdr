// SPDX-License-Identifier: MPL-2.0

//! Reads the signal at one place of the band, and finds it if it lies a little beside.

use num_complex::Complex32;

use super::block::{Blocks, CONTESTIA, OLIVIA};
use super::front::Tuner;
use super::hell::{Column, Hell};
use super::ifk::Ifk;
use super::mfsk::Mfsk;
use super::mt63::Mt63;
use super::psk::Psk;
use super::rtty::Rtty;
use super::{Decode, Kind, Mode, RATE};

/// So much text is kept, in letters.
const KEPT: usize = 20_000;
/// So many letters before a signal was recognized belong to it.
const BEFORE: usize = 8;
/// A signal is there from the first of these on, and gone below the second.
const LOCK: (f32, f32) = (0.5, 0.25);
/// Samples after which a lost signal is looked for again.
const LOST: usize = RATE as usize * 4;

/// What was read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub text: String,
    /// 0 to 1, from a half on the text makes sense.
    pub quality: f32,
    pub is_locked: bool,
    /// Middle of the signal in Hz, once it was found.
    pub found: Option<f64>,
    /// The newest columns of a picture, and how many there were since the start.
    pub columns: Vec<Column>,
    pub total: usize,
}

struct Place {
    decoder: Box<dyn Decode>,
    pending: String,
}

enum Work {
    Text(Vec<Place>),
    Picture(Box<Hell>),
}

pub struct Receiver {
    mode: Mode,
    hz: f64,
    is_reversed: bool,
    first: Tuner,
    /// Rate after `first`.
    rate: f64,
    fresh: Vec<Complex32>,
    work: Work,
    /// The place that is read, if one was chosen.
    chosen: Option<usize>,
    /// Samples since the first place was good, or since the chosen one is bad.
    since: usize,
    ends_with_return: bool,
    reading: Reading,
}

impl Receiver {
    /// `hz` is the middle of the signal. `is_reversed` is for signals that were sent on the other sideband.
    pub fn new(mode: Mode, hz: f64, is_reversed: bool) -> Self {
        let aside = match mode.kind() {
            Kind::Psk { baud, .. } => 1.5 * baud,
            Kind::Rtty { .. } => 60.0,
            // The others look around themselves.
            _ => 0.0,
        };
        let half = 0.75 * mode.width() + aside + 20.0;
        let decimation = (f64::from(RATE) / (6.0 * half)).floor().max(1.0);
        let rate = f64::from(RATE) / decimation;
        let mut receiver = Self {
            mode,
            hz,
            is_reversed,
            first: Tuner::plain(hz, half as f32, decimation as usize),
            rate,
            fresh: Vec::new(),
            work: Work::Text(Vec::new()),
            chosen: None,
            since: 0,
            ends_with_return: false,
            reading: Reading::default(),
        };
        receiver.work = receiver.places();
        receiver
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    /// Forgets the text, not the signal.
    pub fn clear(&mut self) {
        self.reading.text.clear();
        self.reading.columns.clear();
        if let Work::Picture(hell) = &mut self.work {
            hell.columns.clear();
        }
    }

    /// The band has moved: the signal is now at this place.
    pub fn move_to(&mut self, hz: f64) {
        if let Some(found) = &mut self.reading.found {
            *found += hz - self.hz;
        }
        self.hz = hz;
        self.first.tune(hz);
    }

    fn places(&self) -> Work {
        let from = self.rate;
        let one = |decoder: Box<dyn Decode>| {
            Work::Text(vec![Place {
                decoder,
                pending: String::new(),
            }])
        };
        let many = |count: i32, step: f64, make: &dyn Fn(f64) -> Box<dyn Decode>| {
            // The nearest first, because it is taken if several are as good.
            let mut steps: Vec<i32> = (-count..=count).collect();
            steps.sort_by_key(|s| s.abs());
            let places = steps.into_iter().map(|s| Place {
                decoder: make(f64::from(s) * step),
                pending: String::new(),
            });
            Work::Text(places.collect())
        };
        match self.mode.kind() {
            Kind::Rtty { baud, shift } => {
                many(4, 15.0, &|hz| Box::new(Rtty::new(from, hz, baud, shift)))
            }
            Kind::Psk { baud, has_four } => many(6, baud / 4.0, &|hz| {
                Box::new(Psk::new(from, hz, baud, has_four))
            }),
            Kind::Mfsk { baud, tones } => one(Box::new(Mfsk::new(from, 0.0, baud, tones))),
            Kind::Ifk {
                baud,
                is_double,
                has_code,
            } => one(Box::new(Ifk::new(from, 0.0, baud, is_double, has_code))),
            Kind::Olivia { tones, width } => {
                one(Box::new(Blocks::new(from, 0.0, tones, width, OLIVIA)))
            }
            Kind::Contestia { tones, width } => {
                one(Box::new(Blocks::new(from, 0.0, tones, width, CONTESTIA)))
            }
            Kind::Mt63 { width, is_long } => one(Box::new(Mt63::new(from, 0.0, width, is_long))),
            Kind::Hell { speed, way } => Work::Picture(Box::new(Hell::new(from, 0.0, speed, way))),
        }
    }

    /// Takes the next part of the band, at [`RATE`].
    pub fn process(&mut self, input: &[Complex32]) {
        let mut fresh = std::mem::take(&mut self.fresh);
        fresh.clear();
        self.first.process(input, &mut fresh);
        if self.is_reversed {
            fresh.iter_mut().for_each(|x| *x = x.conj());
        }
        match &mut self.work {
            Work::Picture(hell) => {
                hell.process(&fresh);
                let reading = &mut self.reading;
                let new = (hell.total - reading.total).min(hell.columns.len());
                reading
                    .columns
                    .extend(&hell.columns[hell.columns.len() - new..]);
                let old = reading.columns.len().saturating_sub(super::hell::COLUMNS);
                reading.columns.drain(..old);
                reading.total = hell.total;
                reading.quality = hell.quality();
                reading.is_locked = reading.quality > LOCK.0;
                reading.found = Some(self.hz);
            }
            Work::Text(_) => self.read(&fresh, input.len()),
        }
        self.fresh = fresh;
    }

    fn read(&mut self, fresh: &[Complex32], samples: usize) {
        let Work::Text(places) = &mut self.work else {
            return;
        };
        for (i, place) in places.iter_mut().enumerate() {
            if self.chosen.is_none_or(|c| c == i) {
                place.decoder.process(fresh, &mut place.pending);
            }
        }
        // Several places are compared for so many samples before one is chosen.
        let compare = (40.0 / self.mode.width() * f64::from(RATE)) as usize;
        let quality = |i: usize| places[i].decoder.quality();
        // The first of the best. Beside a signal its text can make sense too, but less of it arrives there.
        let fit = |i: usize| (quality(i) + 0.05) * places[i].decoder.power();
        let best = (0..places.len()).fold(0, |a, b| if fit(b) > 1.03 * fit(a) { b } else { a });
        let now = quality(self.chosen.unwrap_or(best));
        self.reading.quality = now;
        match self.chosen {
            None if now < LOCK.0 => self.since = 0,
            None => {
                self.since += samples;
                if self.since >= compare || places.len() == 1 {
                    (self.chosen, self.since) = (Some(best), 0);
                    self.reading.is_locked = true;
                }
            }
            Some(_) if now < LOCK.1 => {
                self.reading.is_locked = false;
                self.since += samples;
                if self.since > LOST {
                    (self.chosen, self.since) = (None, 0);
                    self.new_line();
                    self.work = self.places();
                    return;
                }
            }
            Some(_) if now >= LOCK.0 => {
                self.since = 0;
                self.reading.is_locked = true;
            }
            Some(_) => {}
        }
        let kept = match (self.chosen, self.since) {
            (None, 0) => BEFORE,
            // Meanwhile the letters are good.
            _ => usize::MAX,
        };
        for place in places.iter_mut() {
            let count = place.pending.chars().count();
            if count > kept {
                place.pending = place.pending.chars().skip(count - kept).collect();
            }
        }
        if let Some(chosen) = self.chosen {
            let sign = if self.is_reversed { -1.0 } else { 1.0 };
            if now >= LOCK.0 {
                self.reading.found = Some(self.hz + sign * places[chosen].decoder.found());
            }
            if self.reading.is_locked {
                let text = std::mem::take(&mut places[chosen].pending);
                text.chars().for_each(|c| self.write(c));
            } else {
                // What comes in the pauses is noise, unless the signal comes back at once.
                let count = places[chosen].pending.chars().count();
                if count > BEFORE {
                    let late = places[chosen].pending.chars().skip(count - BEFORE);
                    places[chosen].pending = late.collect();
                }
            }
        }
    }

    fn new_line(&mut self) {
        let text = &mut self.reading.text;
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
    }

    fn write(&mut self, letter: char) {
        let was_return = std::mem::replace(&mut self.ends_with_return, letter == '\r');
        let text = &mut self.reading.text;
        match letter {
            '\r' => text.push('\n'),
            '\n' if was_return => {}
            '\u{8}' => _ = text.pop(),
            '\n' => text.push('\n'),
            c if c.is_control() => {}
            c => text.push(c),
        }
        if text.len() > KEPT + 1_000 {
            let mut from = text.len() - KEPT;
            while !text.is_char_boundary(from) {
                from += 1;
            }
            text.drain(..from);
        }
    }
}
