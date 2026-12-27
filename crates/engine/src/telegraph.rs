// SPDX-License-Identifier: MPL-2.0

//! Reads Morse code in the sound of a receiver in CW, in a thread of its own so that it does not disturb the sound.

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use perfect_sdr_dsp::beacon::{Frame, Tones};
use perfect_sdr_dsp::morse::{Decoder, Reading};

use crate::lock;

/// Blocks of sound that may wait, a few seconds.
const WAITING: usize = 512;
/// Tuning further than this, in Hz, is another station. Nearer ones are found by their tone.
const FAR: f64 = 1_000.0;

pub(crate) enum Order {
    /// Sound, and the frequency it comes from.
    Sound(Vec<f32>, f64),
    /// What follows is something else.
    End,
    Clear,
}

/// The tones that were heard lately, for finding beacons.
#[derive(Default)]
pub(crate) struct Lately {
    tones: Tones,
    /// When the last sound came.
    at: Option<Instant>,
}

impl Lately {
    /// The frames, and how many seconds ago the last one ended.
    pub fn frames(&self) -> (Vec<Frame>, f64) {
        let ago = self.at.map_or(f64::INFINITY, |a| a.elapsed().as_secs_f64());
        (self.tones.frames(), ago)
    }

    fn forget(&mut self) {
        self.tones.clear();
        self.at = None;
    }
}

/// Runs until dropped.
pub(crate) struct Telegraph {
    orders: SyncSender<Order>,
}

impl Telegraph {
    pub fn start(shared: Arc<Mutex<Reading>>, lately: Arc<Mutex<Lately>>) -> Self {
        let (orders, inbox) = sync_channel(WAITING);
        std::thread::Builder::new()
            .name("sdr-morse".into())
            .spawn(move || run(&inbox, &shared, &lately))
            .expect("thread");
        Self { orders }
    }

    pub fn give(&self, order: Order) {
        match order {
            // A missing letter is better than a gap in the sound.
            Order::Sound(..) => _ = self.orders.try_send(order),
            _ => _ = self.orders.send(order),
        }
    }
}

fn run(inbox: &Receiver<Order>, shared: &Mutex<Reading>, lately: &Mutex<Lately>) {
    let mut decoder = Decoder::new();
    let mut frequency = None;
    for order in inbox {
        match order {
            Order::Sound(sound, hz) => {
                if (hz - *frequency.get_or_insert(hz)).abs() > FAR {
                    decoder.retune();
                    lock(lately).forget();
                    frequency = Some(hz);
                }
                let mut lately = lock(lately);
                lately.tones.process(&sound);
                lately.at = Some(Instant::now());
                drop(lately);
                decoder.process(&sound);
            }
            Order::End => {
                decoder.retune();
                lock(lately).forget();
                frequency = None;
            }
            Order::Clear => decoder.clear(),
        }
        let mut shown = lock(shared);
        if *shown != *decoder.reading() {
            *shown = decoder.reading().clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use perfect_sdr_dsp::AUDIO_RATE;
    use perfect_sdr_dsp::morse::key;

    use super::*;

    /// Where a station is heard that is tuned exactly, in Hz.
    const PITCH: f64 = 700.0;

    /// The sound of a station that sends this at 20 words per minute, received at `hz`.
    fn station(text: &str, hz: f64) -> Vec<Order> {
        let step = std::f64::consts::TAU * PITCH / f64::from(AUDIO_RATE);
        let mut sound: Vec<f32> = (key(text, 20.0).iter().enumerate())
            .map(|(i, down)| down * 0.1 * (i as f64 * step).sin() as f32)
            .collect();
        sound.resize(sound.len() + AUDIO_RATE as usize, 0.0);
        (sound.chunks(960))
            .map(|block| Order::Sound(block.to_vec(), hz))
            .collect()
    }

    /// What is written down after all of this.
    fn written(orders: Vec<Order>) -> String {
        let (sender, inbox) = std::sync::mpsc::channel();
        for order in orders {
            sender.send(order).unwrap();
        }
        drop(sender);
        let shared = Mutex::default();
        run(&inbox, &shared, &Mutex::default());
        shared.into_inner().unwrap().text.trim().to_owned()
    }

    #[test]
    fn another_station_begins_a_new_line() {
        let mut orders = station("PARIS TEST", 7_030_000.0);
        orders.extend(station("LONDON", 7_035_000.0));
        assert_eq!(written(orders), "PARIS TEST\nLONDON");
    }

    #[test]
    fn fine_tuning_stays_on_the_line() {
        let mut orders = station("PARIS TEST", 7_030_000.0);
        orders.extend(station("LONDON", 7_030_100.0));
        assert_eq!(written(orders), "PARIS TEST LONDON");
    }

    #[test]
    fn the_end_of_the_sound_ends_the_line() {
        let mut orders = station("PARIS TEST", 7_030_000.0);
        orders.push(Order::End);
        orders.extend(station("LONDON", 7_030_000.0));
        assert_eq!(written(orders), "PARIS TEST\nLONDON");
    }

    #[test]
    fn clearing_forgets_what_came_before() {
        let mut orders = station("PARIS TEST", 7_030_000.0);
        orders.push(Order::Clear);
        orders.extend(station("LONDON", 7_030_000.0));
        assert_eq!(written(orders), "LONDON");
    }
}
