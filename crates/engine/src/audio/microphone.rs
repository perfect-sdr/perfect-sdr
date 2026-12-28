// SPDX-License-Identifier: MPL-2.0

//! The microphone, only while somebody speaks into it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use perfect_sdr_dsp::AUDIO_RATE;
use rtrb::{Consumer, Producer, RingBuffer};

use super::device::{Host, MadeUp, made_up_sound};
use super::{Ear, Side};

/// Listens until it is dropped. It has to stay in the thread that opened it.
pub struct Microphone {
    input: Input,
    side: Side,
}

enum Input {
    Card(Card),
    MadeUp {
        id: String,
        sound: MadeUp,
        since: Instant,
        /// Samples that were given away.
        given: usize,
    },
}

struct Card {
    _stream: cpal::Stream,
    input: Consumer<f32>,
    broken: Arc<AtomicBool>,
    /// Samples of the microphone for each one at [`AUDIO_RATE`].
    ratio: f64,
    position: f64,
    from: f32,
    to: f32,
}

fn listen<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut samples: Producer<f32>,
    broken: Arc<AtomicBool>,
    side: Side,
) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    device.build_input_stream(
        config,
        move |input: &[T], _: &cpal::InputCallbackInfo| {
            for frame in input.chunks_exact(channels) {
                let sample = match (side.get(), frame) {
                    (Ear::Left, [left, _, ..]) => f32::from_sample_(*left),
                    (Ear::Right, [_, right, ..]) => f32::from_sample_(*right),
                    _ => {
                        let all = frame.iter().map(|x| f32::from_sample_(*x));
                        all.sum::<f32>() / channels as f32
                    }
                };
                // Full only if the computer is too slow. Then a part is missing.
                let _ = samples.push(sample);
            }
        },
        move |e| {
            use cpal::ErrorKind::*;
            if !matches!(e.kind(), Xrun | DeviceChanged | RealtimeDenied) {
                log::error!(target: "audio", "Microphone: {e}");
                broken.store(true, Ordering::Relaxed);
            }
        },
        Some(Duration::from_secs(3)),
    )
}

impl Microphone {
    /// Opens the one with this id, or the default of the system.
    pub fn open(id: Option<&str>) -> Result<Self, String> {
        Self::open_on(id, Side::default())
    }

    /// The same, but it only hears one of its channels. That can be changed while it listens.
    pub fn open_on(id: Option<&str>, side: Side) -> Result<Self, String> {
        let input = match id.and_then(|id| Some((id, made_up_sound(id)?))) {
            Some((id, sound)) => Input::MadeUp {
                id: id.into(),
                sound,
                since: Instant::now(),
                given: 0,
            },
            None => Input::Card(Card::open(id, side.clone())?),
        };
        Ok(Self { input, side })
    }

    /// Everything since the last time, at [`AUDIO_RATE`]. `None` if it is gone.
    pub fn take(&mut self) -> Option<Vec<f32>> {
        match &mut self.input {
            Input::Card(card) => card.take(),
            Input::MadeUp {
                id,
                sound,
                since,
                given,
            } => {
                made_up_sound(id)?;
                let until = (since.elapsed().as_secs_f64() * f64::from(AUDIO_RATE)) as usize;
                let ear = self.side.get();
                let new = (*given..until).map(|i| {
                    let [left, right] = sound.get(i % sound.len().max(1)).copied()?;
                    Some(match ear {
                        Ear::Left => left,
                        Ear::Right => right,
                        Ear::Both => (left + right) / 2.0,
                    })
                });
                let new = new.collect();
                *given = until;
                new
            }
        }
    }
}

impl Card {
    fn open(id: Option<&str>, side: Side) -> Result<Self, String> {
        let host = Host::new();
        let device = match id {
            Some(id) => host.find(id).ok_or("The chosen microphone is not there")?,
            None => host.default_microphone().ok_or("There is no microphone")?,
        };
        let usual = device.default_input_config().map_err(|e| e.to_string())?;
        let config = usual.config();
        let rate = config.sample_rate;
        let (samples, input) = RingBuffer::new(rate as usize * 2);
        let broken = Arc::<AtomicBool>::default();
        let stream = match usual.sample_format() {
            SampleFormat::F32 => listen::<f32>(&device, config, samples, broken.clone(), side),
            SampleFormat::I16 => listen::<i16>(&device, config, samples, broken.clone(), side),
            SampleFormat::I32 => listen::<i32>(&device, config, samples, broken.clone(), side),
            SampleFormat::U8 => listen::<u8>(&device, config, samples, broken.clone(), side),
            other => return Err(format!("The microphone has an unknown format: {other}")),
        };
        let stream = stream.map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self {
            _stream: stream,
            input,
            broken,
            ratio: rate as f64 / AUDIO_RATE as f64,
            position: 0.0,
            from: 0.0,
            to: 0.0,
        })
    }

    fn take(&mut self) -> Option<Vec<f32>> {
        if self.broken.load(Ordering::Relaxed) {
            return None;
        }
        let mut sound = Vec::new();
        loop {
            while self.position >= 1.0 {
                let Ok(next) = self.input.pop() else {
                    return Some(sound);
                };
                (self.from, self.to) = (self.to, next);
                self.position -= 1.0;
            }
            sound.push(self.from + (self.to - self.from) * self.position as f32);
            self.position += self.ratio;
        }
    }
}
