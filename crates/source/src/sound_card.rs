// SPDX-License-Identifier: MPL-2.0

//! The sound of a transceiver as a receiver.
//!
//! A transceiver has a loudspeaker and no raw signal: what comes out of it are the tones between 0 and 4 kHz beside the
//! frequency on its dial. This puts them back where they came from, so that everything that shows and reads a receiver
//! does the same with it. In USB and CW a tone lies above the dial, in LSB below, turned around. The sound of an FM
//! radio becomes FM again and that of AM a carrier with both sidebands, because this is what others look for there.
//!
//! Whoever listens to the sound card hands the sound over with [`feed`], and whoever knows the dial tells it with
//! [`set`]. The address is `sound:` and the name used there, which is the sound card.

use std::collections::{HashMap, VecDeque};
use std::f64::consts::TAU;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use num_complex::Complex32;

use crate::resample::{Resampler, sinc, window};
use crate::{Control, Gain, Rate, Reach, Receiver, ReceiverInfo, SampleStream};

const START: &str = "sound:";
/// Of the sound, tones up to this many Hz are used.
pub const WIDTH: f64 = 4_000.0;
/// Samples per second of the sound that is handed over.
pub const RATE: u32 = 48_000;
/// The sample rate that everything else gets.
const MADE: u32 = 480_000;
/// In between, enough for the tones.
const SLIM: u32 = 12_000;
/// Without any sound for so long the sound card counts as lost.
const PATIENCE: Duration = Duration::from_secs(4);
/// The sound of so many samples is waited for.
const BLOCK: usize = 480;
/// More than this is old and would only be late.
const MOST: usize = RATE as usize;
/// Where a transceiver can be tuned, in Hz.
const RANGE: (f64, f64) = (30e3, 10.5e9);
/// From here on a sound card cuts off what is louder.
const TOO_LOUD: f32 = 0.985;
/// How long it is shown that this has happened.
const SHOWN: Duration = Duration::from_secs(2);
/// How far FM goes for the loudest sound, in Hz. Half of what is usual, because sound cards are set up louder than a voice.
const DEVIATION: f32 = 2_500.0;
/// Not further, or the filter of the receiver would cut it.
const FURTHEST: f32 = 6_000.0;
/// From this many Hz on transmitters in FM lift higher tones.
const LIFTED: f32 = 300.0;

/// How the tones lie beside the frequency.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// Higher tones are higher signals: USB, CW and most data modes.
    #[default]
    Upper,
    /// Higher tones are lower signals: LSB, and CW and RTTY as many radios do it.
    Lower,
    /// On both sides of a carrier.
    Am,
    Fm,
}

/// Where the transceiver is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dial {
    /// The frequency in Hz that would be a tone of 0 Hz. In CW this is not the one on the dial.
    pub hz: f64,
    pub way: Way,
}

impl Dial {
    /// Lowest and highest frequency that the sound has something of.
    pub fn edges(self) -> (f64, f64) {
        let (low, high) = match self.way {
            Way::Upper => (0.0, WIDTH),
            Way::Lower => (-WIDTH, 0.0),
            Way::Am => (-WIDTH, WIDTH),
            Way::Fm => (-2.0 * WIDTH, 2.0 * WIDTH),
        };
        (self.hz + low, self.hz + high)
    }

    pub fn center(self) -> f64 {
        let (low, high) = self.edges();
        (low + high) / 2.0
    }

    pub fn width(self) -> f64 {
        let (low, high) = self.edges();
        high - low
    }
}

/// Which channels of the sound card lead to the transceiver.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Both,
    Left,
    Right,
}

/// What is done with the sound of a sound card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setting {
    pub dial: Dial,
    pub side: Side,
    /// The sound is made so many times as loud.
    pub gain: f32,
    /// The transceiver transmits, so it hears only itself.
    pub is_quiet: bool,
}

impl Default for Setting {
    fn default() -> Self {
        Self {
            dial: Dial::default(),
            side: Side::default(),
            gain: 1.0,
            is_quiet: false,
        }
    }
}

#[derive(Default)]
struct Input {
    setting: Setting,
    sound: VecDeque<f32>,
    /// Why there is no more.
    ended: Option<String>,
    /// The loudest sound lately. 1 is the loudest a sound card can hear.
    peak: f32,
    /// When it was louder than that, and when there was something at all.
    too_loud: Option<Instant>,
    fed: Option<Instant>,
}

#[derive(Default)]
struct Known {
    inputs: Mutex<HashMap<String, Input>>,
    news: Condvar,
}

static KNOWN: LazyLock<Known> = LazyLock::new(Known::default);

fn inputs() -> MutexGuard<'static, HashMap<String, Input>> {
    KNOWN.inputs.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn is_address(address: &str) -> bool {
    name(address).is_some()
}

pub fn address(name: &str) -> String {
    format!("{START}{name}")
}

/// The sound card of an address. Empty is the default of the system.
pub fn name(address: &str) -> Option<&str> {
    address.trim().strip_prefix(START)
}

/// Tells where the transceiver is and what is done with its sound.
pub fn set(name: &str, setting: Setting) {
    inputs().entry(name.into()).or_default().setting = setting;
}

pub fn setting(name: &str) -> Setting {
    inputs().get(name).map(|i| i.setting).unwrap_or_default()
}

/// Somebody begins to listen to this sound card. What was there before is forgotten.
pub fn begin(name: &str) {
    let mut inputs = inputs();
    let input = inputs.entry(name.into()).or_default();
    *input = Input {
        setting: input.setting,
        ..Default::default()
    };
}

/// Hands over sound at [`RATE`].
pub fn feed(name: &str, sound: &[f32]) {
    if sound.is_empty() {
        return;
    }
    let mut inputs = inputs();
    let input = inputs.entry(name.into()).or_default();
    let now = Instant::now();
    let gain = input.setting.gain;
    let loudest = sound.iter().fold(0.0f32, |most, x| most.max(x.abs()));
    // Falls by 20 dB in a second.
    let fallen = input.peak * 0.1f32.powf(sound.len() as f32 / RATE as f32);
    input.peak = fallen.max(loudest * gain);
    if loudest >= TOO_LOUD || loudest * gain >= 1.0 {
        input.too_loud = Some(now);
    }
    input.fed = Some(now);
    let part = if input.setting.is_quiet { 0.0 } else { gain };
    let new = sound.iter().map(|x| (x * part).clamp(-1.0, 1.0));
    input.sound.extend(new);
    let old = input.sound.len().saturating_sub(MOST);
    input.sound.drain(..old);
    drop(inputs);
    KNOWN.news.notify_all();
}

/// There is no more sound, for this reason. The receiver ends then.
pub fn end(name: &str, why: &str) {
    inputs().entry(name.into()).or_default().ended = Some(why.into());
    KNOWN.news.notify_all();
}

/// How loud the sound card hears the transceiver, 1 is the most it can, and whether it was more than that a moment ago.
/// `None` without a sound.
pub fn level(name: &str) -> Option<(f32, bool)> {
    let inputs = inputs();
    let input = inputs.get(name)?;
    let is_there = input.ended.is_none() && input.fed.is_some_and(|t| t.elapsed() < PATIENCE);
    let too_loud = input.too_loud.is_some_and(|t| t.elapsed() < SHOWN);
    is_there.then_some((input.peak, too_loud))
}

fn gone(why: &str) -> io::Error {
    let why = match why {
        "" => "the sound card gives no sound",
        why => why,
    };
    io::Error::new(io::ErrorKind::NotConnected, why)
}

/// Waits for sound and takes it.
fn take(name: &str, closed: &AtomicBool) -> io::Result<(Setting, Vec<f32>)> {
    let end = Instant::now() + PATIENCE;
    let mut inputs = inputs();
    loop {
        if closed.load(Relaxed) {
            return Err(gone(""));
        }
        let input = inputs.entry(name.into()).or_default();
        if let Some(why) = &input.ended {
            return Err(gone(why));
        }
        if input.sound.len() >= BLOCK {
            return Ok((input.setting, input.sound.drain(..).collect()));
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(gone(""));
        }
        let wait = left.min(Duration::from_millis(200));
        let waited = KNOWN.news.wait_timeout(inputs, wait);
        inputs = waited.unwrap_or_else(PoisonError::into_inner).0;
    }
}

pub(crate) fn connect(address: &str) -> io::Result<Receiver> {
    let name = name(address).unwrap_or(address).to_string();
    let closed = Arc::<AtomicBool>::default();
    // Only what really sounds is a receiver.
    let (setting, _) = take(&name, &closed)?;
    let width = setting.dial.width() as u32;
    Ok(Receiver {
        info: ReceiverInfo {
            name: "Sound card of the transceiver".into(),
            gains: Vec::new(),
            gain_count: 0,
            range: RANGE,
            fixed: None,
            bypass: false,
            gain_is_fixed: true,
            rates: vec![Rate { rate: MADE, width }],
            is_shared: false,
        },
        stream: Box::new(SoundStream {
            name: name.clone(),
            closed: closed.clone(),
            maker: Maker::new(setting.dial.way),
        }),
        control: Box::new(SoundControl { name, closed }),
    })
}

/// Makes the signal that sounds like this.
struct Maker {
    way: Way,
    narrow: Resampler,
    /// Only for FM: back to a rate that has room for it.
    middle: Resampler,
    wide: Resampler,
    /// Turns the middle of the tones to 0 Hz, in parts of a turn.
    turn: f64,
    filter: Vec<f32>,
    kept: Vec<Complex32>,
    /// The phase of FM in turns, and the sample before.
    phase: f32,
    before: f32,
}

impl Maker {
    fn new(way: Way) -> Self {
        let filter = one_side();
        let signal = if way == Way::Fm { RATE } else { SLIM };
        Self {
            way,
            narrow: Resampler::new(RATE.into(), SLIM.into()),
            middle: Resampler::new(SLIM.into(), RATE.into()),
            wide: Resampler::new(signal.into(), MADE.into()),
            turn: 0.0,
            kept: vec![Complex32::ZERO; filter.len() - 1],
            filter,
            phase: 0.0,
            before: 0.0,
        }
    }

    fn make(&mut self, sound: &[f32], samples: &mut Vec<Complex32>) {
        let sound: Vec<Complex32> = sound.iter().map(|x| Complex32::new(*x, 0.0)).collect();
        let mut slim = Vec::with_capacity(sound.len() / 4 + 1);
        self.narrow.process(&sound, &mut slim);
        let signal = match self.way {
            Way::Upper => self.sideband(&slim, -1.0),
            Way::Lower => self.sideband(&slim, 1.0),
            Way::Am => slim.iter().map(|x| 0.5 * (1.0 + x)).collect(),
            Way::Fm => self.modulated(&slim),
        };
        samples.clear();
        self.wide.process(&signal, samples);
    }

    /// Real sound has every tone twice, above and below 0 Hz. One of them is turned into the middle and stays.
    fn sideband(&mut self, sound: &[Complex32], sign: f64) -> Vec<Complex32> {
        let step = sign * WIDTH / 2.0 / f64::from(SLIM);
        for x in sound {
            let (sin, cos) = (TAU * self.turn).sin_cos();
            // The other half of its strength was in the tone that goes.
            self.kept
                .push(x.re * 2.0 * Complex32::new(cos as f32, sin as f32));
            self.turn = (self.turn + step).fract();
        }
        let filtered = self.kept.windows(self.filter.len()).map(|part| {
            let all = part.iter().zip(&self.filter);
            all.map(|(x, k)| x * k).sum::<Complex32>()
        });
        let signal = filtered.collect();
        self.kept.drain(..sound.len());
        signal
    }

    fn modulated(&mut self, sound: &[Complex32]) -> Vec<Complex32> {
        let mut middle = Vec::with_capacity(sound.len() * 4 + 4);
        self.middle.process(sound, &mut middle);
        let lift = RATE as f32 / (std::f32::consts::TAU * LIFTED);
        let signal = middle.iter().map(|x| {
            // The receiver lowers the high tones again and makes the rest four times as loud.
            let lifted = (x.re + lift * (x.re - self.before)) / 4.0;
            self.before = x.re;
            let hz = (2.0 * DEVIATION * lifted).clamp(-FURTHEST, FURTHEST);
            self.phase = (self.phase + hz / RATE as f32).fract();
            Complex32::from_polar(0.5, std::f32::consts::TAU * self.phase)
        });
        signal.collect()
    }
}

/// Lets the width of the tones through, for [`SLIM`].
fn one_side() -> Vec<f32> {
    /// Between what passes and what does not, in Hz.
    const STEEP: f64 = 150.0;
    let edge = (WIDTH - STEEP) / 2.0 / f64::from(SLIM);
    // 80 dB, as for the other filters.
    let half = (72.0 * f64::from(SLIM) / (14.36 * STEEP) / 2.0).ceil();
    let count = 2 * half as i32 + 1;
    let all = (0..count).map(|i| {
        let t = f64::from(i) - half;
        2.0 * edge * sinc(2.0 * edge * t) * window(t / (half + 1.0))
    });
    let all: Vec<f64> = all.collect();
    let sum: f64 = all.iter().sum();
    all.iter().map(|x| (x / sum) as f32).collect()
}

struct SoundStream {
    name: String,
    closed: Arc<AtomicBool>,
    maker: Maker,
}

impl SampleStream for SoundStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        let (setting, sound) = take(&self.name, &self.closed)?;
        if setting.dial.way != self.maker.way {
            self.maker = Maker::new(setting.dial.way);
        }
        self.maker.make(&sound, samples);
        Ok(())
    }
}

/// The transceiver is tuned over its own connection, so nothing can be set here.
struct SoundControl {
    name: String,
    closed: Arc<AtomicBool>,
}

impl Control for SoundControl {
    fn set_frequency(&mut self, _: u64) -> io::Result<()> {
        Ok(())
    }

    fn set_sample_rate(&mut self, _: u32) -> io::Result<()> {
        Ok(())
    }

    fn set_gain(&mut self, _: Gain) -> io::Result<()> {
        Ok(())
    }

    fn close(&mut self) {
        self.closed.store(true, Relaxed);
        KNOWN.news.notify_all();
    }

    fn reach(&self) -> Option<Reach> {
        let dial = setting(&self.name).dial;
        Some(Reach {
            centers: (dial.center(), dial.center()),
            range: RANGE,
            gain_is_fixed: true,
            width: Some(dial.width() as u32),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    fn tone(hz: f64, count: usize) -> Vec<f32> {
        let step = TAU * hz / f64::from(RATE);
        (0..count)
            .map(|i| (0.5 * (step * i as f64).sin()) as f32)
            .collect()
    }

    /// How strong a signal is so many Hz beside the middle, 1 is full scale.
    fn strength(samples: &[Complex32], away: f64) -> f32 {
        let step = -TAU * away / f64::from(MADE);
        let count = samples.len() as f64;
        let all = samples.iter().enumerate().map(|(i, x)| {
            let part = (PI * i as f64 / count).sin().powi(2) * 2.0 / count;
            x * Complex32::from_polar(part as f32, (step * i as f64 % TAU) as f32)
        });
        all.sum::<Complex32>().norm()
    }

    fn made(name: &str, dial: Dial, sound: &[f32]) -> (Vec<Complex32>, Receiver) {
        set(
            name,
            Setting {
                dial,
                ..Default::default()
            },
        );
        feed(name, &sound[..4_800]);
        let mut receiver = connect(&address(name)).unwrap();
        let (mut all, mut samples) = (Vec::new(), Vec::new());
        for block in sound[4_800..].chunks(960) {
            feed(name, block);
            receiver.stream.read(&mut samples).unwrap();
            all.extend(&samples);
        }
        // Without the beginning, where the filters are still filling.
        (all[48_000..].to_vec(), receiver)
    }

    #[test]
    fn every_tone_goes_back_where_it_came_from() {
        for (way, hz, place) in [
            (Way::Upper, 1_500.0, 1_500.0),
            (Way::Upper, 150.0, 150.0),
            (Way::Lower, 1_500.0, -1_500.0),
            (Way::Lower, 3_700.0, -3_700.0),
        ] {
            let dial = Dial { hz: 7.1e6, way };
            let name = format!("place {way:?} {hz}");
            let (samples, receiver) = made(&name, dial, &tone(hz, 28_800));
            assert_eq!(receiver.info.rates[0].width, 4_000);
            let center = receiver.control.reach().unwrap().centers.0;
            let there = strength(&samples, dial.hz + place - center);
            let mirror = strength(&samples, dial.hz - place - center);
            assert!((0.45..0.55).contains(&there), "{name}: {there}");
            assert!(mirror < 0.5e-3, "{name}: {mirror}");
        }
    }

    #[test]
    fn am_has_a_carrier_and_both_sidebands() {
        let dial = Dial {
            hz: 6e6,
            way: Way::Am,
        };
        let (samples, receiver) = made("am", dial, &tone(1_000.0, 28_800));
        assert_eq!(receiver.control.reach().unwrap().centers.0, 6e6);
        assert!((strength(&samples, 0.0) - 0.5).abs() < 0.02);
        for side in [-1_000.0, 1_000.0] {
            let there = strength(&samples, side);
            assert!((there - 0.125).abs() < 0.01, "{there}");
        }
    }

    #[test]
    fn fm_is_a_steady_carrier() {
        let dial = Dial {
            hz: 145.5e6,
            way: Way::Fm,
        };
        let (samples, receiver) = made("fm", dial, &tone(1_000.0, 28_800));
        assert_eq!(receiver.info.rates[0].width, 16_000);
        assert!(samples.iter().all(|x| (0.4..0.6).contains(&x.norm())));
        let away = samples
            .windows(2)
            .map(|w| f64::from((w[1] * w[0].conj()).arg()) / TAU * f64::from(MADE))
            .fold(0.0f64, |most, hz| most.max(hz.abs()));
        assert!((1_500.0..3_500.0).contains(&away), "{away}");
    }

    #[test]
    fn follows_the_dial_and_ends_with_the_sound_card() {
        let dial = Dial {
            hz: 14.07e6,
            way: Way::Upper,
        };
        let (_, mut receiver) = made("moves", dial, &tone(1_000.0, 14_400));
        let new = Dial {
            hz: 3.6e6,
            way: Way::Lower,
        };
        set(
            "moves",
            Setting {
                dial: new,
                ..Default::default()
            },
        );
        let reach = receiver.control.reach().unwrap();
        assert_eq!((reach.centers.0, reach.width), (3.598e6, Some(4_000)));
        let mut samples = Vec::new();
        feed("moves", &[0.1; 960]);
        receiver.stream.read(&mut samples).unwrap();
        end("moves", "it was unplugged");
        let error = receiver.stream.read(&mut samples).unwrap_err();
        assert_eq!(error.to_string(), "it was unplugged");
        assert!(connect(&address("moves")).is_err());
        // It is plugged in again.
        begin("moves");
        feed("moves", &[0.1; 960]);
        let mut receiver = connect(&address("moves")).unwrap();
        assert_eq!(receiver.control.reach().unwrap().centers.0, 3.598e6);
        receiver.control.close();
        assert!(receiver.stream.read(&mut samples).is_err());
    }

    #[test]
    fn tells_how_loud_it_is() {
        assert_eq!(level("loud"), None);
        feed("loud", &tone(1_000.0, 960));
        let (peak, too_loud) = level("loud").unwrap();
        assert!((0.49..=0.5).contains(&peak) && !too_loud);
        set(
            "loud",
            Setting {
                gain: 3.0,
                ..Default::default()
            },
        );
        feed("loud", &tone(1_000.0, 960));
        let (peak, too_loud) = level("loud").unwrap();
        assert!((1.4..=1.5).contains(&peak) && too_loud);
        end("loud", "");
        assert_eq!(level("loud"), None);
    }

    #[test]
    fn hears_nothing_while_the_transceiver_sends() {
        let quiet = Setting {
            is_quiet: true,
            ..Default::default()
        };
        set("quiet", quiet);
        feed("quiet", &[0.5; 960]);
        let (_, sound) = take("quiet", &AtomicBool::default()).unwrap();
        assert!(sound.iter().all(|x| *x == 0.0));
        // The meter still shows what comes in.
        assert_eq!(level("quiet").unwrap().0, 0.5);
    }

    #[test]
    fn knows_its_addresses() {
        assert_eq!(name("sound:alsa:hw:1,0"), Some("alsa:hw:1,0"));
        assert_eq!(name(&address("")), Some(""));
        assert!(!is_address("soundcard:1234"));
        assert!(!is_address("usb:1"));
    }
}
