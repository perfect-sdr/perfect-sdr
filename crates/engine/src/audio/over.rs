// SPDX-License-Identifier: MPL-2.0

//! Sound for a transmitter beside the computer: played into the sound card of a radio, and never anywhere else.
//!
//! The sound card is opened first and stays silent until [`Over::begin`], so that nothing is lost between pressing the
//! key of the radio and the first tone.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use perfect_sdr_dsp::AUDIO_RATE;
use rtrb::{Producer, RingBuffer};

use super::AudioReceiver;
use super::device::{Host, no_devices};
use super::microphone::Microphone;
use crate::cable::{self, Speaker};

/// What is sent, all of it mono at [`AUDIO_RATE`].
pub enum Voice {
    /// From the first to the last sample.
    Samples(Vec<f32>),
    /// As it comes. It ends when the other side is dropped and everything was played.
    Live(AudioReceiver),
    /// The microphone with this id, or the default of the system, until it is dropped.
    Microphone(Option<String>),
}

/// How far it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverState {
    /// The sound card is open and waits for [`Over::begin`].
    pub ready: bool,
    pub seconds: f64,
    /// `None` as long as nobody knows.
    pub total: Option<f64>,
    /// The loudest sample since the last look, 1 is full scale.
    pub level: f32,
    /// Everything was played.
    pub done: bool,
    /// It ended for this reason.
    pub problem: Option<String>,
}

#[derive(Default)]
struct Shared {
    ready: AtomicBool,
    begun: AtomicBool,
    stopped: AtomicBool,
    done: AtomicBool,
    played: AtomicU64,
    level: AtomicU32,
    problem: Mutex<Option<String>>,
}

impl Shared {
    fn fail(&self, problem: String) {
        let mut now = self.problem.lock().unwrap_or_else(PoisonError::into_inner);
        now.get_or_insert(problem);
    }
}

/// One transmission. Dropping it ends the sound.
pub struct Over {
    shared: Arc<Shared>,
    total: Option<f64>,
}

enum Input {
    Samples(std::vec::IntoIter<f32>),
    Live(AudioReceiver),
}

/// Brings the sound to the rate of the sound card.
struct Feed {
    input: Input,
    gain: f32,
    /// Samples at [`AUDIO_RATE`] for each one of the card.
    step: f64,
    position: f64,
    from: f32,
    to: f32,
    ended: bool,
    shared: Arc<Shared>,
}

impl Feed {
    fn advance(&mut self) {
        self.from = self.to;
        let next = match &mut self.input {
            Input::Samples(samples) => samples.next().ok_or(true),
            Input::Live(input) => input.pop().map_err(|_| input.is_abandoned()),
        };
        self.to = match next {
            Ok(sample) => {
                self.shared.played.fetch_add(1, Relaxed);
                (sample * self.gain).clamp(-1.0, 1.0)
            }
            Err(over) => {
                self.ended |= over;
                0.0
            }
        };
    }

    fn next(&mut self) -> f32 {
        if self.ended || !self.shared.begun.load(Relaxed) {
            return 0.0;
        }
        self.position += self.step;
        while self.position >= 1.0 {
            self.position -= 1.0;
            self.advance();
        }
        self.from + (self.to - self.from) * self.position as f32
    }

    /// Fills frames of so many channels.
    fn fill<T: SizedSample + FromSample<f32>>(&mut self, output: &mut [T], channels: usize) {
        let mut peak = f32::from_bits(self.shared.level.load(Relaxed));
        for frame in output.chunks_mut(channels) {
            let sample = self.next();
            peak = peak.max(sample.abs());
            frame.fill(T::from_sample_(sample));
        }
        self.shared.level.store(peak.to_bits(), Relaxed);
        if self.ended {
            self.shared.done.store(true, Relaxed);
        }
    }
}

fn play<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut feed: Feed,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = config.channels.max(1) as usize;
    let shared = feed.shared.clone();
    device.build_output_stream(
        config,
        move |output: &mut [T], _: &cpal::OutputCallbackInfo| feed.fill(output, channels),
        move |e| {
            use cpal::ErrorKind::*;
            if !matches!(e.kind(), Xrun | DeviceChanged | RealtimeDenied) {
                shared.fail(format!("The sound to the radio broke off: {e}"));
            }
        },
        Some(Duration::from_secs(3)),
    )
}

/// The format that fits best: the rate of the app if the card has it, because then nothing has to be converted.
fn format_of(device: &cpal::Device) -> Result<cpal::SupportedStreamConfig, String> {
    let usual = device.default_output_config().map_err(|e| e.to_string())?;
    if usual.sample_rate() == AUDIO_RATE {
        return Ok(usual);
    }
    let same = |c: &cpal::SupportedStreamConfigRange| {
        c.channels() == usual.channels() && c.sample_format() == usual.sample_format()
    };
    let mut all = device
        .supported_output_configs()
        .map_err(|e| e.to_string())?;
    let better = all.find_map(|c| same(&c).then(|| c.try_with_sample_rate(AUDIO_RATE))?);
    Ok(better.unwrap_or(usual))
}

/// The end of a sound is still in the filter, so there is a little silence after it, in samples.
const TAIL: usize = 480;

/// The same for a radio that takes its sound over the cable of its commands.
fn play_over_cable(mut speaker: Speaker, mut feed: Feed) {
    let shared = feed.shared.clone();
    while !shared.stopped.load(Relaxed) {
        std::thread::sleep(Duration::from_millis(5));
        if let Some(problem) = speaker.problem() {
            return shared.fail(problem);
        }
        if feed.ended {
            if speaker.is_empty() {
                shared.done.store(true, Relaxed);
                return;
            }
            continue;
        }
        if !shared.begun.load(Relaxed) {
            continue;
        }
        let mut sound: Vec<f32> = Vec::new();
        for _ in 0..speaker.room() {
            sound.push(feed.next());
            if feed.ended {
                sound.extend([0.0; TAIL]);
                break;
            }
        }
        let before = f32::from_bits(shared.level.load(Relaxed));
        let peak = sound.iter().fold(before, |peak, x| peak.max(x.abs()));
        shared.level.store(peak.to_bits(), Relaxed);
        speaker.give(&sound);
    }
}

fn open(speaker: &str, mut feed: Feed) -> Result<Option<cpal::Stream>, String> {
    if cable::is_id(speaker) {
        let speaker = Speaker::open(speaker)?;
        std::thread::spawn(move || play_over_cable(speaker, feed));
        return Ok(None);
    }
    if no_devices() {
        // Takes as long as a sound card would.
        std::thread::spawn(move || {
            let (mut last, shared) = (Instant::now(), feed.shared.clone());
            while !shared.stopped.load(Relaxed) && !shared.done.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
                let samples = last.elapsed().as_secs_f64() * AUDIO_RATE as f64;
                last = Instant::now();
                feed.fill(&mut vec![0.0f32; samples as usize], 1);
            }
        });
        return Ok(None);
    }
    let device = Host::new()
        .find(speaker)
        .ok_or("The sound card of the radio is not there")?;
    let format = format_of(&device)?;
    let config = format.config();
    feed.step = AUDIO_RATE as f64 / config.sample_rate as f64;
    let stream = match format.sample_format() {
        SampleFormat::F32 => play::<f32>(&device, config, feed),
        SampleFormat::I16 => play::<i16>(&device, config, feed),
        SampleFormat::I32 => play::<i32>(&device, config, feed),
        SampleFormat::U8 => play::<u8>(&device, config, feed),
        other => {
            return Err(format!(
                "The sound card of the radio has an unknown format: {other}"
            ));
        }
    };
    let stream = stream.map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Some(stream))
}

/// Holds the sound card, and carries the sound of the microphone over.
fn run(speaker: &str, voice: Voice, gain: f32, shared: &Arc<Shared>) -> Result<(), String> {
    let mut microphone: Option<(Microphone, Producer<f32>)> = None;
    let input = match voice {
        Voice::Samples(samples) => Input::Samples(samples.into_iter()),
        Voice::Live(input) => Input::Live(input),
        Voice::Microphone(id) => {
            let (sound, input) = RingBuffer::new(AUDIO_RATE as usize / 2);
            microphone = Some((Microphone::open(id.as_deref())?, sound));
            Input::Live(input)
        }
    };
    let _stream = open(
        speaker,
        Feed {
            input,
            gain,
            step: 1.0,
            position: 0.0,
            from: 0.0,
            to: 0.0,
            ended: false,
            shared: shared.clone(),
        },
    )?;
    shared.ready.store(true, Relaxed);
    while !shared.stopped.load(Relaxed) && !shared.done.load(Relaxed) {
        if let Some((microphone, sound)) = &mut microphone {
            let new = microphone.take().ok_or("The microphone is gone")?;
            // What was said before the radio sends is not wanted.
            if shared.begun.load(Relaxed) {
                new.into_iter().for_each(|x| _ = sound.push(x));
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // What the card still has in its own memory.
    if shared.done.load(Relaxed) && !no_devices() {
        std::thread::sleep(Duration::from_millis(60));
    }
    Ok(())
}

impl Over {
    /// Opens the sound card with this id. There is no default on purpose: a loudspeaker is no radio.
    pub fn open(speaker: &str, voice: Voice, gain: f32) -> Self {
        let total = match &voice {
            Voice::Samples(samples) => Some(samples.len() as f64 / AUDIO_RATE as f64),
            _ => None,
        };
        let (shared, speaker) = (Arc::<Shared>::default(), speaker.to_string());
        let inside = shared.clone();
        std::thread::spawn(move || {
            if let Err(e) = run(&speaker, voice, gain, &inside) {
                inside.fail(e);
            }
        });
        Self { shared, total }
    }

    /// The radio sends now.
    pub fn begin(&self) {
        self.shared.begun.store(true, Relaxed);
    }

    pub fn state(&self) -> OverState {
        let problem = self.shared.problem.lock();
        OverState {
            ready: self.shared.ready.load(Relaxed),
            seconds: self.shared.played.load(Relaxed) as f64 / AUDIO_RATE as f64,
            total: self.total,
            level: f32::from_bits(self.shared.level.swap(0, Relaxed)),
            done: self.shared.done.load(Relaxed),
            problem: problem.unwrap_or_else(PoisonError::into_inner).clone(),
        }
    }
}

impl Drop for Over {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(input: Input, step: f64) -> (Feed, Arc<Shared>) {
        let shared = Arc::<Shared>::default();
        let feed = Feed {
            input,
            gain: 0.5,
            step,
            position: 0.0,
            from: 0.0,
            to: 0.0,
            ended: false,
            shared: shared.clone(),
        };
        (feed, shared)
    }

    #[test]
    fn is_silent_until_the_radio_sends() {
        let (mut feed, shared) = feed(Input::Samples(vec![1.0; 4].into_iter()), 1.0);
        let mut output = [9i16; 8];
        feed.fill(&mut output, 2);
        assert_eq!(output, [0; 8]);
        shared.begun.store(true, Relaxed);
        let mut output = [0.0f32; 16];
        feed.fill(&mut output, 2);
        assert!(output[2..8].iter().all(|x| *x == 0.5), "{output:?}");
        assert!(output[12..].iter().all(|x| *x == 0.0), "{output:?}");
        assert!(shared.done.load(Relaxed));
        assert_eq!(shared.played.load(Relaxed), 4);
    }

    #[test]
    fn keeps_the_pitch_on_another_card() {
        let tone = |i: usize, rate: f64| (i as f64 / rate * 1000.0 * std::f64::consts::TAU).sin();
        let samples: Vec<f32> = (0..4800).map(|i| tone(i, 48e3) as f32).collect();
        let (mut feed, shared) = feed(Input::Samples(samples.into_iter()), 48.0 / 44.1);
        shared.begun.store(true, Relaxed);
        let mut output = vec![0.0f32; 4000];
        feed.fill(&mut output, 1);
        let ups = output.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
        let expected = 4000.0 / 44.1;
        assert!((ups.count() as f64 - expected).abs() <= 1.0);
    }

    #[test]
    fn live_sound_may_pause_and_ends_when_the_other_side_is_gone() {
        let (mut sound, input) = RingBuffer::new(100);
        let (mut feed, shared) = feed(Input::Live(input), 1.0);
        shared.begun.store(true, Relaxed);
        let mut output = [0.0f32; 10];
        feed.fill(&mut output, 1);
        assert!(!shared.done.load(Relaxed));
        sound.push(1.0).unwrap();
        feed.fill(&mut output, 1);
        assert_eq!(f32::from_bits(shared.level.load(Relaxed)), 0.5);
        drop(sound);
        feed.fill(&mut output, 1);
        assert!(shared.done.load(Relaxed));
    }
}
