// SPDX-License-Identifier: MPL-2.0

//! Tuning knobs, jog wheels and MIDI controllers on this computer.
//!
//! [`Knobs::start`] looks for them again and again, so one that is plugged in later, or once more, works by itself. What
//! they say arrives as [`Event`]s; what that does is up to the app. Everything ends when the [`Knobs`] are dropped.
//!
//! `read.rs` knows what the bytes of each device mean, `midi.rs` how controllers tell that something was turned, and
//! `find.rs` finds and opens them. On phones and tablets there are none.

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod find;
pub mod midi;
mod read;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

pub use midi::Way;
pub use read::{Kind, Reader};

/// Something was done with a control of a device.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub device: String,
    /// Such as `Dial`, `Button 2` or `Control 16, channel 2`.
    pub control: String,
    pub what: What,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    /// So many steps, to the right if positive.
    Turned(i32),
    /// A ring with a spring is held this far from its middle, from -7 to 7.
    Held(i8),
    Down,
    Up,
    /// A button that does not tell when it is let go.
    Tapped,
    /// A MIDI control with its value from 0 to 127. What it means depends on the controller, see [`Way`].
    Value(u8),
    /// Where something with two ends stands, from 0 to 1.
    Place(f32),
}

/// A device that was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub kind: Kind,
    /// Why it cannot be used.
    pub problem: Option<String>,
}

type Devices = Arc<Mutex<Vec<Device>>>;

/// The devices, as long as this is there.
pub struct Knobs {
    devices: Devices,
    events: Receiver<Event>,
    /// The threads end when it is gone.
    _alive: Option<Sender<()>>,
}

impl Knobs {
    /// Looks for devices from now on.
    pub fn start() -> Self {
        let (said, events) = channel();
        let devices = Devices::default();
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        let alive = {
            let (alive, over) = channel();
            find::start(devices.clone(), said, over);
            Some(alive)
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        let alive = {
            drop(said);
            None
        };
        Self {
            devices,
            events,
            _alive: alive,
        }
    }

    /// Devices that are only made up, for tests. What the [`Hand`] sends goes the same way as from a real one.
    pub fn pretend() -> (Self, Hand) {
        let (said, events) = channel();
        let devices = Devices::default();
        let hand = Hand {
            devices: devices.clone(),
            said,
            readers: Vec::new(),
        };
        let knobs = Self {
            devices,
            events,
            _alive: None,
        };
        (knobs, hand)
    }

    pub fn devices(&self) -> Vec<Device> {
        lock(&self.devices).clone()
    }

    /// The next thing that was turned or pressed, without waiting.
    pub fn next(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

/// Holds the devices of [`Knobs::pretend`].
pub struct Hand {
    devices: Devices,
    said: Sender<Event>,
    readers: Vec<(String, Reader)>,
}

impl Hand {
    pub fn plug(&mut self, name: &str, kind: Kind) {
        lock(&self.devices).push(Device {
            name: name.into(),
            kind,
            problem: None,
        });
        self.readers.push((name.into(), Reader::new(kind)));
    }

    /// Bytes as the device sends them.
    pub fn send(&mut self, name: &str, bytes: &[u8]) {
        let reader = self.readers.iter_mut().find(|r| r.0 == name);
        for (control, what) in reader.map(|r| r.1.read(bytes)).unwrap_or_default() {
            let _ = self.said.send(Event {
                device: name.into(),
                control,
                what,
            });
        }
    }

    pub fn unplug(&mut self, name: &str) {
        self.readers.retain(|r| r.0 != name);
        lock(&self.devices).retain(|d| d.name != name);
    }
}

fn lock(devices: &Devices) -> std::sync::MutexGuard<'_, Vec<Device>> {
    devices.lock().unwrap_or_else(PoisonError::into_inner)
}
