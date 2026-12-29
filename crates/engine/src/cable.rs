// SPDX-License-Identifier: MPL-2.0

//! The sound of a transceiver that sends and takes it over the same cable as its commands. It stands beside the sound
//! cards of the computer, with an id of its own, so whoever listens or sends need not know the difference.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use num_complex::Complex32;
use perfect_sdr_source::Resampler;

/// The two directions of such a cable. Samples are between -1 and 1.
pub trait Cable: Send + Sync {
    /// Somebody begins to listen, or stops.
    fn listen(&self, on: bool);
    /// Somebody has something to send, or has no more.
    fn prepare(&self, on: bool);
    /// What was heard since the last time, and how many samples a second has.
    fn take(&self) -> (f64, Vec<f32>);
    fn send_rate(&self) -> u32;
    /// How many more samples to send are wanted now.
    fn room(&self) -> usize;
    fn give(&self, sound: &[f32]);
    /// Whether everything was sent.
    fn is_empty(&self) -> bool;
    /// Why there is no sound.
    fn problem(&self) -> Option<String>;
}

const START: &str = "cable:";

type All = HashMap<String, Arc<dyn Cable>>;

static ALL: LazyLock<Mutex<All>> = LazyLock::new(Mutex::default);

fn all() -> MutexGuard<'static, All> {
    ALL.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn id(name: &str) -> String {
    format!("{START}{name}")
}

pub fn is_id(id: &str) -> bool {
    id.starts_with(START)
}

/// From now on this is the cable with this id.
pub fn lay(id: &str, cable: Arc<dyn Cable>) {
    all().insert(id.into(), cable);
}

fn find(id: &str) -> Result<Arc<dyn Cable>, String> {
    let cable = all().get(id).cloned();
    cable.ok_or_else(|| "The transceiver is not connected".into())
}

/// Changes the rate of a sound.
struct Convert(Resampler);

impl Convert {
    fn new(from: f64, to: f64) -> Self {
        // Half samples a second occur.
        let whole = |rate: f64| (rate * 2.0).round() as u64;
        Self(Resampler::new(whole(from), whole(to)))
    }

    fn convert(&mut self, sound: &[f32]) -> Vec<f32> {
        let sound: Vec<_> = sound.iter().map(|x| Complex32::new(*x, 0.0)).collect();
        let mut new = Vec::new();
        self.0.process(&sound, &mut new);
        new.iter().map(|x| x.re).collect()
    }
}

const RATE: f64 = perfect_sdr_dsp::AUDIO_RATE as f64;

/// Listens until it is dropped.
pub(crate) struct Listener {
    cable: Arc<dyn Cable>,
    convert: Option<(f64, Convert)>,
}

impl Listener {
    pub fn open(id: &str) -> Result<Self, String> {
        let cable = find(id)?;
        cable.listen(true);
        Ok(Self {
            cable,
            convert: None,
        })
    }

    /// Everything since the last time, at the rate of the app, or why there will be no more.
    pub fn take(&mut self) -> Result<Vec<f32>, String> {
        if let Some(problem) = self.cable.problem() {
            return Err(problem);
        }
        let (rate, sound) = self.cable.take();
        if self.convert.as_ref().is_none_or(|c| c.0 != rate) {
            self.convert = Some((rate, Convert::new(rate, RATE)));
        }
        let convert = self.convert.as_mut();
        Ok(convert.map_or_else(Vec::new, |c| c.1.convert(&sound)))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.cable.listen(false);
    }
}

/// Has something to send until it is dropped.
pub(crate) struct Speaker {
    cable: Arc<dyn Cable>,
    convert: Convert,
}

impl Speaker {
    pub fn open(id: &str) -> Result<Self, String> {
        let cable = find(id)?;
        cable.prepare(true);
        let convert = Convert::new(RATE, cable.send_rate().into());
        let speaker = Self { cable, convert };
        match speaker.problem() {
            Some(problem) => Err(problem),
            None => Ok(speaker),
        }
    }

    /// How many samples at the rate of the app it takes now.
    pub fn room(&self) -> usize {
        (self.cable.room() as f64 * RATE / f64::from(self.cable.send_rate())) as usize
    }

    pub fn give(&mut self, sound: &[f32]) {
        self.cable.give(&self.convert.convert(sound));
    }

    pub fn is_empty(&self) -> bool {
        self.cable.is_empty()
    }

    pub fn problem(&self) -> Option<String> {
        self.cable.problem()
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.cable.prepare(false);
    }
}
