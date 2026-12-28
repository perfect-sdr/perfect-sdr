// SPDX-License-Identifier: MPL-2.0

//! Listens to the sound card of a transceiver for the receiver that is made of it, see
//! `crates/source/src/sound_card.rs`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread::JoinHandle;
use std::time::Duration;

pub use perfect_sdr_source::sound_card::{
    Dial, Setting, Side, WIDTH, Way, address, is_address, level, name, set, setting,
};
use perfect_sdr_source::sound_card::{begin, end, feed};

use crate::{Ear, Microphone, Mode};

/// How often the sound is fetched.
const PAUSE: Duration = Duration::from_millis(8);

/// How the sound of a transceiver lies in the band that is tuned to this frequency in this mode. In Morse code a signal
/// at the frequency sounds with this pitch, in Hz.
pub fn dial(hz: f64, mode: Mode, pitch: f64) -> Dial {
    let (hz, way) = match mode {
        Mode::Usb => (hz, Way::Upper),
        Mode::Lsb => (hz, Way::Lower),
        Mode::Cw => (hz - pitch, Way::Upper),
        Mode::Am => (hz, Way::Am),
        Mode::Nfm | Mode::Wfm => (hz, Way::Fm),
    };
    Dial { hz, way }
}

/// Has the sound card open until it is dropped.
pub(crate) struct Ears {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Ears {
    /// `None` if the address is that of another radio.
    pub fn open(address: &str) -> Option<Self> {
        let name = name(address)?.to_string();
        begin(&name);
        let stop = Arc::<AtomicBool>::default();
        let stopped = stop.clone();
        // It has to stay in one thread, and opening it can take a while.
        let thread = std::thread::Builder::new()
            .name("sdr-ears".into())
            .spawn(move || listen(&name, &stopped))
            .expect("thread");
        Some(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Ears {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(name: &str, stop: &AtomicBool) {
    let side = crate::Side::default();
    let id = Some(name).filter(|n| !n.is_empty());
    let mut microphone = match Microphone::open_on(id, side.clone()) {
        Ok(microphone) => microphone,
        Err(why) => return end(name, &format!("The sound card of the transceiver: {why}")),
    };
    while !stop.load(Relaxed) {
        side.set(match setting(name).side {
            Side::Both => Ear::Both,
            Side::Left => Ear::Left,
            Side::Right => Ear::Right,
        });
        match microphone.take() {
            Some(sound) => feed(name, &sound),
            None => return end(name, "The sound card of the transceiver is gone"),
        }
        std::thread::sleep(PAUSE);
    }
}
