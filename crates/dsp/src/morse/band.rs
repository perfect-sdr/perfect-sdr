// SPDX-License-Identifier: MPL-2.0

//! Reads Morse code at one place of the band, or everywhere in it at the same time.

use num_complex::Complex32;

use super::decoder::{Decoder, Reading, Wish};
use crate::digital::front::Tuner;
use crate::digital::{Places, RATE, REACH, Station};

/// Rate of a decoder.
const SLOW: usize = 1_000;
/// How wide a station is taken to be when all are looked for, in Hz. Closer ones are taken for one.
const WIDTH: f64 = 50.0;
/// So far a station may be from the place where it was found.
const NEAR: f32 = 25.0;
/// Stations that are read at the same time.
pub const MOST: usize = 24;
/// Seconds without a letter after which a station is given up, before and after it was read.
const PATIENCE: (usize, usize) = (12, 60);
/// So many letters without a gap are more than chance.
const LETTERS: usize = 3;

/// Reads the station at one place of the band.
pub struct Ear {
    hz: f64,
    tuner: Tuner,
    decoder: Decoder,
    slow: Vec<Complex32>,
}

impl Ear {
    pub fn new(hz: f64, wish: Wish) -> Self {
        Self {
            hz,
            tuner: Tuner::plain(hz, 420.0, RATE as usize / SLOW),
            decoder: Decoder::with(wish),
            slow: Vec::new(),
        }
    }

    pub fn set(&mut self, wish: Wish) {
        self.decoder.set(wish);
    }

    /// The band has moved: the station is now at this place.
    pub fn move_to(&mut self, hz: f64) {
        self.hz = hz;
        self.tuner.tune(hz);
    }

    /// Where its tone is, while it is read.
    pub fn found(&self) -> Option<f64> {
        self.reading().beside.map(|b| self.hz + f64::from(b))
    }

    pub fn reading(&self) -> &Reading {
        self.decoder.reading()
    }

    /// 0 to 1, from a half on the text makes sense.
    pub fn quality(&self) -> f32 {
        // Good hand keying needs 0 dB, and at 10 dB hardly a mistake is left.
        let snr = self.reading().snr;
        snr.map_or(0.0, |snr| ((snr + 10.0) / 20.0).clamp(0.0, 1.0))
    }

    pub fn clear(&mut self) {
        self.decoder.clear();
    }

    /// Writes what it has not looked at yet, because nothing follows.
    pub fn finish(&mut self) {
        self.decoder.retune();
    }

    /// Takes the next part of the band, at [`RATE`].
    pub fn process(&mut self, input: &[Complex32]) {
        self.slow.clear();
        self.tuner.process(input, &mut self.slow);
        self.decoder.hear(&self.slow);
    }
}

struct Heard {
    number: u64,
    ear: Ear,
    /// Samples since the last letter.
    silent: usize,
    /// Bytes of the text that were settled then.
    settled: usize,
    was_read: bool,
    /// What was known about it when it was read last.
    hz: f64,
    snr: Option<f32>,
    speed: Option<f32>,
}

/// Reads all stations in the band that send Morse code.
pub struct MorseBand {
    wish: Wish,
    places: Places,
    heard: Vec<Heard>,
    next: u64,
    most: usize,
}

impl MorseBand {
    pub fn new(wish: Wish) -> Self {
        Self {
            wish: Wish {
                reach: NEAR,
                ..wish
            },
            places: Places::of_width(WIDTH),
            heard: Vec::new(),
            next: 0,
            most: MOST,
        }
    }

    /// Reads no more stations than this at the same time, for slow computers. The weakest go first, voices give weak ones too.
    pub fn read_at_most(&mut self, most: usize) {
        self.most = most.min(MOST);
        let snr = |h: &Heard| h.snr.unwrap_or(f32::MIN);
        self.heard.sort_by(|a, b| snr(b).total_cmp(&snr(a)));
        self.heard.truncate(self.most);
    }

    pub fn set(&mut self, wish: Wish) {
        self.wish = Wish {
            reach: NEAR,
            ..wish
        };
        self.heard.iter_mut().for_each(|h| h.ear.set(self.wish));
    }

    /// The whole band has moved by so much: a signal that was at 0 Hz is now at `hz`.
    pub fn move_by(&mut self, hz: f64) {
        for heard in &mut self.heard {
            heard.ear.move_to(heard.ear.hz + hz);
            heard.hz += hz;
        }
        self.heard.retain(|h| h.ear.hz.abs() < REACH);
        self.places.move_by(hz);
    }

    /// Where something is sent in the band, also if it is not read, the lowest first.
    pub fn places(&self) -> Vec<f64> {
        self.places.seen()
    }

    /// All that were read, the lowest first.
    pub fn stations(&self) -> Vec<Station> {
        let read = self.heard.iter().filter(|h| h.was_read);
        let mut all: Vec<Station> = read
            .map(|h| Station {
                number: h.number,
                hz: h.hz,
                text: h.ear.reading().text.clone(),
                quality: h.ear.quality(),
                snr: h.snr,
                speed: h.speed,
                ..Default::default()
            })
            .collect();
        all.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        all
    }

    /// Takes the next part of the band, at [`RATE`].
    pub fn process(&mut self, input: &[Complex32]) {
        for heard in &mut self.heard {
            heard.ear.process(input);
            let reading = heard.ear.reading();
            let is_new = reading.settled != heard.settled || reading.beside.is_some();
            heard.silent = if is_new {
                0
            } else {
                heard.silent + input.len()
            };
            heard.settled = reading.settled;
            heard.hz = heard.ear.found().unwrap_or(heard.hz);
            heard.snr = reading.snr.or(heard.snr);
            heard.speed = reading.speed.or(heard.speed);
            // A carrier that goes on and off gives an E or a T now and then.
            heard.was_read |= has_word(&reading.text);
        }
        self.heard.retain(|h| {
            let patience = if h.was_read { PATIENCE.1 } else { PATIENCE.0 };
            h.silent < patience * RATE as usize
        });
        for hz in self.places.process(input).into_iter().flatten() {
            let is_known = self
                .heard
                .iter()
                .any(|h| (h.ear.hz - hz).abs() < WIDTH / 2.0);
            if is_known || self.heard.len() >= self.most {
                continue;
            }
            self.heard.push(Heard {
                number: self.next,
                ear: Ear::new(hz, self.wish),
                silent: 0,
                settled: 0,
                was_read: false,
                hz,
                snr: None,
                speed: None,
            });
            self.next += 1;
        }
    }
}

fn has_word(text: &str) -> bool {
    let sense = |word: &str| word.chars().any(|c| !"EIST".contains(c));
    text.split_whitespace()
        .any(|w| w.chars().count() >= LETTERS && sense(w))
}

#[cfg(test)]
mod tests {
    use super::super::key;
    use super::*;
    use crate::digital::tests::noise;

    /// Stations at these places with their text and speed, in noise. `snr` is that of the held tone in 2500 Hz.
    fn band(stations: &[(f64, &str, f32)], snr: f32) -> Vec<Complex32> {
        let level = (10f32.powf(-snr / 10.0) * RATE as f32 / 2_500.0).sqrt();
        let keys: Vec<Vec<f32>> = stations.iter().map(|s| key(s.1, s.2)).collect();
        let longest = keys.iter().map(Vec::len).max().unwrap_or(0);
        let mut band = noise(longest + 4 * RATE as usize, level, 11);
        for ((hz, ..), key) in stations.iter().zip(&keys) {
            for (i, down) in key.iter().enumerate() {
                let turn = (hz * i as f64 / f64::from(RATE)).fract() * std::f64::consts::TAU;
                band[i + 24_000] += Complex32::from_polar(*down, turn as f32);
            }
        }
        band
    }

    #[test]
    fn reads_the_station_at_a_place() {
        let band = band(
            &[
                (3_010.0, "CQ TEST DE Q1ABC Q1ABC K", 22.0),
                (3_400.0, "QRZ DE Q2XYZ Q2XYZ K", 28.0),
            ],
            8.0,
        );
        let wish = Wish {
            reach: 120.0,
            ..Default::default()
        };
        let mut ear = Ear::new(3_000.0, wish);
        band.chunks(960).for_each(|part| ear.process(part));
        ear.finish();
        assert_eq!(ear.reading().text.trim(), "CQ TEST DE Q1ABC Q1ABC K");
    }

    #[test]
    fn reads_all_stations_of_the_band() {
        let stations = [
            (-15_000.0, "CQ CQ DE Q1ABC Q1ABC Q1ABC PSE K", 18.0),
            (-2_000.0, "CQ TEST Q2XYZ Q2XYZ TEST CQ TEST Q2XYZ", 30.0),
            (-1_850.0, "UR RST 599 599 NAME MARIA MARIA QTH LONDON", 25.0),
            (700.0, "VVV DE Q3AAA BEACON VVV DE Q3AAA", 14.0),
            (12_345.0, "Q4BBB DE Q5CCC GM TNX FER CALL = 73", 21.0),
        ];
        let band = band(&stations, 6.0);
        let mut reader = MorseBand::new(Wish::default());
        band.chunks(960).for_each(|part| reader.process(part));
        let found = reader.stations();
        assert_eq!(found.len(), stations.len(), "{found:#?}");
        for (station, (hz, text, speed)) in found.iter().zip(stations) {
            assert!((station.hz - hz).abs() < 6.0, "{station:?}");
            // It begins to read once the station was found, two seconds late.
            let end = &text[text.len() - 14..];
            assert!(station.text.contains(end), "{station:?}");
            let snr = station.snr.unwrap();
            assert!((snr - 6.0).abs() < 4.0, "{station:?}");
            assert!((station.speed.unwrap() - speed).abs() < 2.0, "{station:?}");
        }
        // Two of them are over for longer than places are remembered.
        assert!((3..=5).contains(&reader.places().len()));
        reader.move_by(1_000.0);
        assert!((reader.stations()[0].hz + 14_000.0).abs() < 6.0);
    }

    #[test]
    fn a_carrier_and_noise_are_no_station() {
        let mut band = noise(30 * RATE as usize, 1.0, 5);
        for (i, x) in band.iter_mut().enumerate() {
            let turn = (5_000.0 * i as f64 / f64::from(RATE)).fract() * std::f64::consts::TAU;
            *x += Complex32::from_polar(1.0, turn as f32);
        }
        let mut reader = MorseBand::new(Wish::default());
        band.chunks(960).for_each(|part| reader.process(part));
        assert!(reader.stations().is_empty(), "{:?}", reader.stations());
    }
}
