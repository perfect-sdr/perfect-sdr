// SPDX-License-Identifier: MPL-2.0

//! Reads the signal at one place of the band, and finds it if it lies a little beside.

use std::sync::Arc;

use num_complex::Complex32;

use super::block::{Blocks, CONTESTIA, OLIVIA, RTTYM};
use super::front::Tuner;
use super::fsq::Fsq;
use super::hell::{Column, Hell};
use super::ifk::Ifk;
use super::image::{self, Picture};
use super::mfsk::Mfsk;
use super::mt63::Mt63;
use super::psk::Psk;
use super::rtty::Rtty;
use super::strength::Strength;
use super::throb::Throb;
use super::{Decode, Kind, Mode, RATE};

/// So much text is kept, in letters.
const KEPT: usize = 20_000;
/// So many letters before a signal was recognized belong to it.
const BEFORE: usize = 8;
/// A signal is there from the first of these on, and gone below the second, unless something else is wished for.
const LOCK: (f32, f32) = (0.5, 0.25);
/// A signal that is not followed has to be this close to its place, in Hz and as a part of its width.
const HELD: (f64, f64) = (10.0, 0.04);
/// Samples after which a lost signal is looked for again.
const LOST: usize = RATE as usize * 4;

/// What shows how well a signal is tuned: the newest points last, about 1 from the middle.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Tuning {
    #[default]
    None,
    /// The turns of the phase from bit to bit. A clean signal has points only to the right and to the left, one with four
    /// directions also above and below.
    Turns(Vec<Complex32>),
    /// What the filter for the upper tone gives to the right and the one for the lower tone upwards, 2000 times in a
    /// second. A tuned signal draws a cross.
    Tones(Vec<Complex32>),
}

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
    /// Strength in dB against the noise in 2500 Hz, once a signal was found.
    pub snr: Option<f32>,
    /// How far the unwanted tones beside an idle PSK signal are below it, in dB: -30 is clean, -15 is not.
    pub imd: Option<f32>,
    pub tuning: Tuning,
    /// Words per minute of Morse code.
    pub speed: Option<f32>,
    /// The last picture that came between the text of MFSK. It grows line by line.
    pub picture: Option<Arc<Picture>>,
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
    /// Goes after a signal that lies beside or drifts.
    follows: bool,
    /// From this quality on the text is written.
    squelch: f32,
    strength: Strength,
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
    /// Number and lines of the picture in the reading.
    drawn: (u64, usize),
    reading: Reading,
}

impl Receiver {
    /// `hz` is the middle of the signal. `is_reversed` is for signals that were sent on the other sideband.
    pub fn new(mode: Mode, hz: f64, is_reversed: bool) -> Self {
        let aside = match mode.kind() {
            Kind::Psk { baud, .. } => 1.5 * baud,
            // Far enough that the noise can be measured beside them.
            Kind::Rtty { .. } | Kind::Ifk { .. } => 300.0,
            Kind::Throb(rules) => 3.0 * rules.apart,
            Kind::Fsq { .. } => 50.0,
            // The points of a picture follow each other faster than the tones.
            Kind::Mfsk { baud, tones } if image::has_pictures(baud, tones) => 300.0,
            // The others look around themselves.
            _ => 0.0,
        };
        let half = 0.75 * mode.width() + aside + 20.0;
        let decimation = (f64::from(RATE) / (6.0 * half)).floor().max(1.0);
        let rate = f64::from(RATE) / decimation;
        let mut receiver = Self {
            mode,
            hz,
            is_reversed: is_reversed != mode.is_mirrored(),
            follows: true,
            squelch: LOCK.0,
            strength: Strength::new(rate, mode.width(), half),
            first: Tuner::plain(hz, half as f32, decimation as usize),
            rate,
            fresh: Vec::new(),
            work: Work::Text(Vec::new()),
            chosen: None,
            since: 0,
            ends_with_return: false,
            drawn: (0, 0),
            reading: Reading::default(),
        };
        receiver.work = receiver.places();
        receiver
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether it goes after a signal that lies beside or drifts, and how good a signal has to be before it is written,
    /// from 0 (everything) to 1.
    pub fn set(&mut self, follows: bool, squelch: f32) {
        self.squelch = squelch.clamp(0.0, 0.95);
        if self.follows != follows {
            self.follows = follows;
            (self.chosen, self.since) = (None, 0);
            self.work = self.places();
        }
    }

    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    /// Forgets the text, not the signal.
    pub fn clear(&mut self) {
        self.reading.text.clear();
        self.reading.columns.clear();
        self.reading.picture = None;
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
            let count = if self.follows { count } else { 0 };
            let mut steps: Vec<i32> = (-count..=count).collect();
            steps.sort_by_key(|s| s.abs());
            let places = steps.into_iter().map(|s| {
                let mut decoder = make(f64::from(s) * step);
                decoder.follow(self.follows);
                Place {
                    decoder,
                    pending: String::new(),
                }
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
            Kind::Throb(rules) => one(Box::new(Throb::new(from, 0.0, rules))),
            Kind::Fsq { baud } => one(Box::new(Fsq::new(from, 0.0, baud))),
            Kind::Olivia { tones, width } => {
                one(Box::new(Blocks::new(from, 0.0, tones, width, OLIVIA)))
            }
            Kind::Contestia { tones, width } => {
                one(Box::new(Blocks::new(from, 0.0, tones, width, CONTESTIA)))
            }
            Kind::Rttym { tones, width } => {
                one(Box::new(Blocks::new(from, 0.0, tones, width, RTTYM)))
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
        self.strength.process(&fresh);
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
                if reading.is_locked {
                    reading.snr = self.strength.snr(0.0);
                }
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
        let near = HELD.0.max(HELD.1 * self.mode.width());
        let follows = self.follows;
        let quality = |i: usize| match &places[i].decoder {
            // Many modes look around themselves.
            decoder if !follows && decoder.found().abs() > near => 0.0,
            decoder => decoder.quality(),
        };
        // It opens at one quality and closes at half of it.
        let (opens, closes) = (self.squelch, self.squelch / 2.0);
        // The first of the best. Beside a signal its text can make sense too, but less of it arrives there.
        let fit = |i: usize| (quality(i) + 0.05) * places[i].decoder.power();
        let best = (0..places.len()).fold(0, |a, b| if fit(b) > 1.03 * fit(a) { b } else { a });
        let now = quality(self.chosen.unwrap_or(best));
        self.reading.quality = now;
        let decoder = &places[self.chosen.unwrap_or(best)].decoder;
        self.reading.tuning = decoder.tuning();
        if let Some(imd) = decoder.imd() {
            self.reading.imd = Some(imd);
        }
        match self.chosen {
            None if now < opens => self.since = 0,
            None => {
                self.since += samples;
                if self.since >= compare || places.len() == 1 {
                    (self.chosen, self.since) = (Some(best), 0);
                    self.reading.is_locked = true;
                }
            }
            Some(_) if now < closes || now < LOCK.1 => {
                self.reading.is_locked &= now >= closes;
                self.since += samples;
                if self.since > LOST {
                    (self.chosen, self.since) = (None, 0);
                    (self.reading.imd, self.reading.snr) = (None, None);
                    if !self.reading.is_locked {
                        self.new_line();
                    }
                    self.work = self.places();
                    return;
                }
            }
            Some(_) if now >= opens => {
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
            let found = places[chosen].decoder.found();
            // What is only written because everything is written lies nowhere.
            if now >= opens.max(0.4) {
                self.reading.found = Some(match self.follows {
                    true => self.hz + sign * found,
                    false => self.hz,
                });
                self.reading.snr = self.strength.snr(found);
            }
            let picture = places[chosen].decoder.picture();
            let is_new = |p: &Arc<Picture>| self.drawn != (p.number, p.rows.len());
            if let Some(picture) = picture.filter(is_new) {
                self.drawn = (picture.number, picture.rows.len());
                self.reading.picture = Some(picture);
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

#[cfg(test)]
mod tests {
    use super::super::tests::noise;
    use super::super::{Places, signal};
    use super::*;

    /// A signal at 1500 Hz in noise, with its strength in dB in 2500 Hz.
    fn band(signal: &[Complex32], snr: f32) -> Vec<Complex32> {
        let power = signal.iter().map(|x| x.norm_sqr()).sum::<f32>() / signal.len() as f32;
        let level = (power / 10f32.powf(snr / 10.0) * RATE as f32 / 2_500.0).sqrt();
        let mut band = noise(signal.len() + RATE as usize, level, 21);
        for (i, x) in signal.iter().enumerate() {
            let turn = (1_500.0 * i as f64 / f64::from(RATE)).fract() * std::f64::consts::TAU;
            band[i + 9_600] += x * Complex32::from_polar(1.0, turn as f32);
        }
        band
    }

    fn of(label: &str) -> Mode {
        Mode::from_label(label).unwrap()
    }

    const TEXT: &str = "CQ CQ de Q1ABC Q1ABC pse k";

    fn read(mode: Mode, hz: f64, set: (bool, f32), band: &[Complex32]) -> Reading {
        let mut receiver = Receiver::new(mode, hz, false);
        receiver.set(set.0, set.1);
        band.chunks(960).for_each(|part| receiver.process(part));
        receiver.reading().clone()
    }

    #[test]
    fn measures_the_strength_of_all_kinds() {
        for (label, count) in [
            ("PSK31", 1),
            ("PSK125", 6),
            ("RTTY 45", 1),
            ("MFSK32", 2),
            ("Olivia 8/500", 1),
            ("THOR 22", 2),
            ("MT63-1000 short", 1),
        ] {
            let signal = signal(of(label), &TEXT.repeat(count));
            for snr in [-3.0, 6.0, 15.0] {
                let reading = read(of(label), 1_500.0, (true, 0.5), &band(&signal, snr));
                let found = reading.snr.unwrap_or(-99.0);
                // While it fades at the end the last value stays.
                assert!((found - snr).abs() < 3.5, "{label} {snr}: {found}");
            }
        }
    }

    #[test]
    fn tells_a_clean_sender_from_one_that_is_driven_too_hard() {
        // As the third power bends it, the two tones of a signal that idles get neighbours this much weaker.
        for (bend, wanted) in [(0.2f32, -24.6), (0.4, -16.9), (0.0, -50.0)] {
            let mut signal = signal(of("PSK31"), TEXT);
            signal
                .iter_mut()
                .for_each(|x| *x *= 1.0 - bend * x.norm_sqr());
            let reading = read(of("PSK31"), 1_501.0, (true, 0.5), &band(&signal, 30.0));
            let imd = reading.imd.unwrap();
            assert!(
                (imd - wanted).abs() < 2.0 || imd < -35.0 && bend == 0.0,
                "{bend} {imd}"
            );
        }
        // Noise says nothing about it.
        let weak = read(
            of("PSK31"),
            1_500.0,
            (true, 0.5),
            &band(&signal(of("PSK31"), TEXT), -3.0),
        );
        assert_eq!(weak.imd, None);
    }

    #[test]
    fn stays_where_it_is_if_it_may_not_follow() {
        for label in ["PSK31", "RTTY 45", "MFSK32"] {
            let band = band(&signal(of(label), TEXT), 12.0);
            let there = |set: (bool, f32), hz| {
                let reading = read(of(label), hz, set, &band);
                let text = reading.text.to_lowercase();
                (text.contains("q1abc pse k"), reading.found)
            };
            let beside = 1_500.0 + of(label).width() / 2.5;
            assert_eq!(
                there((false, 0.5), 1_500.0),
                (true, Some(1_500.0)),
                "{label}"
            );
            assert!(!there((false, 0.5), beside).0, "{label}");
        }
        assert!(
            read(
                of("PSK31"),
                1_520.0,
                (true, 0.5),
                &band(&signal(of("PSK31"), TEXT), 12.0)
            )
            .text
            .contains("Q1ABC pse k")
        );
    }

    #[test]
    fn the_squelch_decides_what_is_written() {
        let noise = noise(20 * RATE as usize, 0.1, 5);
        assert!(read(of("PSK31"), 1_500.0, (true, 0.0), &noise).text.len() > 20);
        assert!(read(of("PSK31"), 1_500.0, (true, 0.5), &noise).text.len() < 4);
        let band = band(&signal(of("PSK31"), TEXT), -9.0);
        let strict = read(of("PSK31"), 1_500.0, (true, 0.95), &band).text;
        let usual = read(of("PSK31"), 1_500.0, (true, 0.4), &band).text;
        assert!(strict.len() < usual.len(), "{strict} {usual}");
    }

    #[test]
    fn shows_how_well_it_is_tuned() {
        let psk = read(
            of("PSK31"),
            1_500.0,
            (true, 0.5),
            &band(&signal(of("PSK31"), TEXT), 20.0),
        );
        let Tuning::Turns(turns) = psk.tuning else {
            panic!("{:?}", psk.tuning);
        };
        assert_eq!(turns.len(), SHOWN_TURNS);
        let signal = signal(of("RTTY 45"), TEXT);
        let long = signal.len();
        let rtty = read(
            of("RTTY 45"),
            1_500.0,
            (true, 0.5),
            &band(&signal, 20.0)[..long],
        );
        let Tuning::Tones(tones) = rtty.tuning else {
            panic!("{:?}", rtty.tuning);
        };
        // One of both is always small: the points lie on a cross.
        let cross = tones.iter().filter(|x| x.re.abs().min(x.im.abs()) < 0.35);
        assert!(cross.count() > tones.len() * 8 / 10, "{tones:?}");
        let widest = tones.iter().fold(0.0f32, |a, x| a.max(x.re.abs()));
        assert!((0.7..1.3).contains(&widest), "{widest}");
    }

    const SHOWN_TURNS: usize = 48;

    #[test]
    fn lists_what_is_sent_and_forgets_it() {
        let mut places = Places::new(of("PSK31"));
        let mut band = band(&signal(of("PSK31"), TEXT), 10.0);
        band.chunks(960).for_each(|part| _ = places.process(part));
        let seen = places.seen();
        assert!(
            seen.len() == 1 && (seen[0] - 1_500.0).abs() < 12.0,
            "{seen:?}"
        );
        places.move_by(200.0);
        assert!((places.seen()[0] - 1_700.0).abs() < 12.0);
        band = noise(14 * RATE as usize, 0.1, 5);
        band.chunks(960).for_each(|part| _ = places.process(part));
        assert!(places.seen().is_empty());
    }
}
