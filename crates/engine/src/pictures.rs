// SPDX-License-Identifier: MPL-2.0

//! Looks for SSTV pictures in the sound, in a thread of its own so that drawing them does not disturb the sound.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

use perfect_sdr_dsp::sstv::{Decoder, Mode, Past, Picture};

use crate::lock;

/// Blocks of sound that may wait, a few seconds.
const WAITING: usize = 512;
/// Complete pictures kept for an interface that is slow to fetch them.
const KEPT: usize = 8;
/// The kept signal is handed over when it has grown by so many tenths of a second.
const FRESH: usize = 10;

/// A picture and on which frequency it was received.
#[derive(Clone, Debug)]
pub struct ReceivedPicture {
    /// Counts the pictures of this radio.
    pub number: u64,
    /// In Hz.
    pub frequency: f64,
    pub picture: Picture,
    /// The callsign that was sent as tones after it.
    pub call: Option<String>,
}

#[derive(Default)]
pub(crate) struct Shared {
    now: Mutex<Option<ReceivedPicture>>,
    finished: Mutex<VecDeque<ReceivedPicture>>,
    past: Mutex<Past>,
}

impl Shared {
    pub fn now(&self) -> Option<ReceivedPicture> {
        lock(&self.now).clone()
    }

    pub fn take_finished(&self) -> Vec<ReceivedPicture> {
        lock(&self.finished).drain(..).collect()
    }

    pub fn past(&self) -> Past {
        lock(&self.past).clone()
    }

    fn put(&self, done: ReceivedPicture) {
        let mut queue = lock(&self.finished);
        if queue.len() == KEPT {
            queue.pop_front();
        }
        queue.push_back(done);
    }
}

pub(crate) enum Order {
    /// Sound, and the frequency it comes from.
    Sound(Vec<f32>, f64),
    Mode(Option<Mode>),
    /// What follows is something else, so the picture is over.
    End,
}

/// Runs until dropped.
pub(crate) struct Television {
    orders: SyncSender<Order>,
}

impl Television {
    pub fn start(shared: Arc<Shared>) -> Self {
        let (orders, inbox) = sync_channel(WAITING);
        std::thread::Builder::new()
            .name("sdr-sstv".into())
            .spawn(move || run(&inbox, &shared))
            .expect("thread");
        Self { orders }
    }

    pub fn give(&self, order: Order) {
        match order {
            // A gap in a picture is better than a gap in the sound.
            Order::Sound(..) => _ = self.orders.try_send(order),
            _ => _ = self.orders.send(order),
        }
    }
}

fn run(inbox: &Receiver<Order>, shared: &Shared) {
    let mut decoder = Decoder::new();
    let (mut number, mut frequency, mut rows) = (1, 0.0, 0);
    let mut last: Option<ReceivedPicture> = None;
    let mut handed = 0;
    for order in inbox {
        let finished = match order {
            Order::Sound(sound, hz) => {
                frequency = hz;
                decoder.process(&sound)
            }
            Order::Mode(mode) => {
                decoder.set_mode(mode);
                // Drawn again, even if there are as many rows as before.
                rows = 0;
                Vec::new()
            }
            Order::End => decoder.stop().into_iter().collect(),
        };
        for picture in finished {
            let done = ReceivedPicture {
                number,
                frequency,
                picture,
                call: None,
            };
            number += 1;
            rows = 0;
            handed = 0;
            *lock(&shared.now) = Some(done.clone());
            last = Some(done.clone());
            shared.put(done);
        }
        // The callsign comes after the picture, which is then given once more.
        if let (Some(call), Some(last)) = (decoder.take_call(), &mut last) {
            last.call = Some(call);
            if let Some(now) = lock(&shared.now)
                .as_mut()
                .filter(|n| n.number == last.number)
            {
                now.call.clone_from(&last.call);
            }
            shared.put(last.clone());
        }
        if decoder.past().count() >= handed + FRESH || handed == 0 {
            handed = decoder.past().count().max(1);
            *lock(&shared.past) = decoder.past().clone();
        }
        if decoder.is_receiving()
            && let Some(picture) = decoder.picture().filter(|p| !p.finished && p.rows != rows)
        {
            rows = picture.rows;
            *lock(&shared.now) = Some(ReceivedPicture {
                number,
                frequency,
                picture: picture.clone(),
                call: None,
            });
        }
    }
}
