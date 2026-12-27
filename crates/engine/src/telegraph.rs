// SPDX-License-Identifier: MPL-2.0

//! Reads Morse code in the sound of a receiver in CW, in a thread of its own so that it does not disturb the sound.

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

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

/// Runs until dropped.
pub(crate) struct Telegraph {
    orders: SyncSender<Order>,
}

impl Telegraph {
    pub fn start(shared: Arc<Mutex<Reading>>) -> Self {
        let (orders, inbox) = sync_channel(WAITING);
        std::thread::Builder::new()
            .name("sdr-morse".into())
            .spawn(move || run(&inbox, &shared))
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

fn run(inbox: &Receiver<Order>, shared: &Mutex<Reading>) {
    let mut decoder = Decoder::new();
    let mut frequency = None;
    for order in inbox {
        match order {
            Order::Sound(sound, hz) => {
                if (hz - *frequency.get_or_insert(hz)).abs() > FAR {
                    decoder.retune();
                    frequency = Some(hz);
                }
                decoder.process(&sound);
            }
            Order::End => {
                decoder.retune();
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
