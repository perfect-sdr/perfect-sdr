// SPDX-License-Identifier: MPL-2.0

//! Reads all stations that send Morse code in a part of the band, whatever the receiver and the channels are tuned to.

use std::sync::mpsc::{Receiver as Inbox, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use perfect_sdr_dsp::digital::Station;
use perfect_sdr_dsp::morse::{MOST, MorseBand, Wish};
use perfect_sdr_dsp::{AUDIO_RATE, CHANNEL_RATE, Mode};

use crate::channels::Cut;
use crate::digital::Channel;
use crate::lock;

/// How much of the band around its middle is read, in Hz.
pub const MORSE_WIDTH: f64 = 40_000.0;
/// So often the stations are told.
const PAUSE: usize = 48_000;

/// The part of a processor core that the reading may take, and below which it reads more stations again.
const LOAD: (f64, f64) = (0.6, 0.3);
/// Stations that are read on any computer.
const FEWEST: usize = 4;

/// It ends when this is dropped.
pub struct MorseReader {
    stations: Arc<Mutex<Vec<Station>>>,
}

impl MorseReader {
    /// `middle` is the frequency in the middle of what is read, in Hz.
    pub(crate) fn start(middle: f64, feed: Inbox<Arc<Cut>>) -> Self {
        let stations = Arc::default();
        let shared = Arc::downgrade(&stations);
        std::thread::Builder::new()
            .name("sdr-morse".into())
            .spawn(move || run(middle, &feed, &shared))
            .expect("thread");
        Self { stations }
    }

    /// Those that were read in the last minute, the lowest first. `hz` counts from the middle.
    pub fn stations(&self) -> Vec<Station> {
        lock(&self.stations).clone()
    }
}

fn run(middle: f64, feed: &Inbox<Arc<Cut>>, shared: &Weak<Mutex<Vec<Station>>>) {
    let mut channel: Option<(u32, Channel)> = None;
    let mut morse = MorseBand::new(Wish::default());
    let mut slice = None;
    let mut heard = 0;
    let (mut busy, mut most) = (Duration::ZERO, MOST);
    while let Some(stations) = shared.upgrade() {
        let cut = match feed.recv_timeout(Duration::from_millis(200)) {
            Ok(cut) => cut,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let start = Instant::now();
        let band = &cut.band;
        let offset = middle - band.center;
        if band.settling || offset.abs() + MORSE_WIDTH / 2.0 > band.width / 2.0 {
            continue;
        }
        let slicer = cut.slicer.as_ref();
        let found = slicer.and_then(|s| Some((s, s.choose(offset, Mode::Cw, slice)?)));
        slice = found.map(|(_, (slice, _))| slice);
        let (samples, from, rate) = match found {
            Some((s, (slice, from))) => (cut.slice(s, slice), from, CHANNEL_RATE),
            None => (band.samples.as_slice(), 0.0, band.rate),
        };
        if channel.as_ref().is_none_or(|c| c.0 != rate) {
            channel = Some((rate, Channel::new(rate)));
        }
        let Some((_, channel)) = &mut channel else {
            continue;
        };
        let part = channel.process(samples, offset - from);
        morse.process(&part);
        heard += part.len();
        busy += start.elapsed();
        if heard >= PAUSE {
            let load = busy.as_secs_f64() / (heard as f64 / f64::from(AUDIO_RATE));
            let new = stations_for(load, most);
            if new != most {
                most = new;
                morse.read_at_most(most);
            }
            (heard, busy) = (0, Duration::ZERO);
            *lock(&stations) = without_shadows(&morse.stations());
        }
    }
}

/// How many stations to read from now on, so that a slow computer keeps up.
fn stations_for(load: f64, most: usize) -> usize {
    if load > LOAD.0 {
        (most * 3 / 4).max(FEWEST)
    } else if load < LOAD.1 {
        (most + 1).min(MOST)
    } else {
        most
    }
}

/// A strong station is also heard beside its place, because every key makes clicks.
fn without_shadows(all: &[Station]) -> Vec<Station> {
    let is_shadow = |one: &Station| {
        all.iter().any(|other| {
            let away = (other.hz - one.hz).abs();
            let louder = other.snr.unwrap_or_default() - one.snr.unwrap_or_default();
            (away < 200.0 && louder > 10.0) || (away < 600.0 && louder > 25.0)
        })
    };
    all.iter().filter(|s| !is_shadow(s)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;
    use std::sync::mpsc::sync_channel;

    use perfect_sdr_dsp::{Complex32, morse};

    use super::*;
    use crate::channels::Band;

    #[test]
    fn a_slow_computer_reads_fewer_stations() {
        assert_eq!(stations_for(0.9, MOST), 18);
        assert_eq!(stations_for(2.0, FEWEST), FEWEST);
        assert_eq!(stations_for(0.4, 10), 10);
        assert_eq!(stations_for(0.1, 10), 11);
        assert_eq!(stations_for(0.0, MOST), MOST);
    }

    /// Two stations 6 kHz below and 9 kHz above the middle, 10 kHz beside the middle of the band.
    #[test]
    fn reads_two_stations_at_once() {
        let rate = CHANNEL_RATE;
        let texts = [
            ("CQ CQ DE Q1ABC Q1ABC K  ", 22.0, 4e3),
            ("TEST Q2XYZ Q2XYZ TEST  ", 28.0, 19e3),
        ];
        let keys = texts.map(|(text, speed, hz)| (morse::key(&text.repeat(3), speed), hz));
        let (sender, feed) = sync_channel(4);
        let reader = MorseReader::start(7.02e6, feed);
        let block = rate as usize / 10;
        for from in (0..22 * rate as usize).step_by(block) {
            let sample = |n: usize| {
                let sum = keys.iter().map(|(key, hz)| {
                    let level = key
                        .get(n / (rate / AUDIO_RATE) as usize)
                        .copied()
                        .unwrap_or_default()
                        * 0.05;
                    let turns = (f64::from(*hz as f32) * n as f64 / f64::from(rate)).fract();
                    Complex32::from_polar(level, turns as f32 * TAU)
                });
                let noise = ((n * 7_919) % 1_013) as f32 / 1_013.0 - 0.5;
                sum.sum::<Complex32>() + Complex32::new(noise, -noise) * 1e-3
            };
            let band = Band {
                samples: (from..from + block).map(sample).collect(),
                center: 7.01e6,
                rate,
                width: 200e3,
                settling: false,
            };
            sender.send(Arc::new(Cut::plain(band))).unwrap();
        }
        let start = std::time::Instant::now();
        loop {
            let stations = reader.stations();
            let found = |hz: f64, text: &str| {
                let mut all = stations.iter();
                all.any(|s| (s.hz - hz).abs() < 50.0 && s.text.contains(text))
            };
            if found(-6e3, "DE Q1ABC Q1ABC") && found(9e3, "Q2XYZ Q2XYZ") {
                assert_eq!(stations.len(), 2, "{stations:?}");
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "{stations:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
