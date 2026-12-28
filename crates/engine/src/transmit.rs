// SPDX-License-Identifier: MPL-2.0

//! Sends sound and Morse code: on the air with a radio that can transmit, or as a test into a recording, which the
//! receivers can play. Both are made the same way.
//!
//! Everything that is sent goes through a [`Transmission`], whatever makes it: voice, Morse code, finished sound such as
//! that of a digital mode or a picture, or sound that arrives while it is sent. Whether somebody may send there and wants
//! to is decided before: a [`Way::Air`] reaches the antenna.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use perfect_sdr_dsp::{AUDIO_RATE, CHANNEL_RATE, Complex32, Mode, Modulator, lowpass_taps, morse};
use perfect_sdr_source::send::{Carrier, SendInfo, Sending, Transmitter};

mod far;

pub(crate) use far::Far;

use crate::audio::Microphone;
use crate::file::{Format, Recorder, time_stamp};

/// The signal lies so far above the middle of a recording, in Hz, because receivers have a mark of their own there.
const BESIDE: f64 = 30_000.0;
/// So often the microphone is read.
const TURN: Duration = Duration::from_millis(10);
/// Sound that is ready is sent in pieces of this many samples.
const PIECE: usize = AUDIO_RATE as usize / 50;
/// So much sound comes before and after everything, for the filters.
const TAIL: usize = AUDIO_RATE as usize / 10;
/// When a radio has less than the first of these many seconds left while the sound is late, it gets silence up to the
/// second.
const RESERVE: (f64, f64) = (0.03, 0.06);
/// Sound that is sent while it arrives has broken off after this time.
const BROKEN_OFF: Duration = Duration::from_secs(1);
/// Closer than this in Hz the signal is moved without moving the radio, which would leave a gap.
const NEAR: f64 = 5_000.0;

/// What is sent.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// Id of a microphone; `None` is the default of the system.
    Voice(Option<String>),
    /// Text, and how it is keyed.
    Morse(String, morse::Style),
    /// Finished sound at [`AUDIO_RATE`] between -1 and 1, such as that of a digital mode or a picture. It is not limited,
    /// so its peaks have to stay below 1.
    Sound(Arc<[f32]>),
    /// Sound that arrives while it is sent.
    Stream(SoundFeed),
}

/// Sound at [`AUDIO_RATE`] on its way to a transmitter. All clones are the same feed.
#[derive(Clone, Debug)]
pub struct SoundFeed {
    feed: Arc<Mutex<Feed>>,
    is_voice: bool,
    is_key: bool,
}

#[derive(Debug)]
struct Feed {
    sound: VecDeque<f32>,
    ended: bool,
    last: Instant,
}

impl SoundFeed {
    /// No more than this waits; what is late is left out.
    const MOST: usize = AUDIO_RATE as usize / 2;

    fn new(is_voice: bool) -> Self {
        Self {
            feed: Arc::new(Mutex::new(Feed {
                sound: VecDeque::new(),
                ended: false,
                last: Instant::now(),
            })),
            is_voice,
            is_key: false,
        }
    }

    /// For a voice, for example from a microphone somewhere else. It is filtered and limited like that of this computer.
    pub fn voice() -> Self {
        Self::new(true)
    }

    /// For tones that a program makes, see [`Message::Sound`].
    pub fn tones() -> Self {
        Self::new(false)
    }

    /// For Morse code that is made while it is sent: how far the key is down, from 0 to 1. A remote station cannot take
    /// it, see [`Aerial::takes_key`].
    pub fn key() -> Self {
        Self {
            is_key: true,
            ..Self::new(false)
        }
    }

    pub fn is_voice(&self) -> bool {
        self.is_voice
    }

    pub fn is_key(&self) -> bool {
        self.is_key
    }

    /// Adds sound. What comes too late leaves a gap of silence, so keep about 0.2 seconds ahead. Unless some comes at least once a second, also silence, the transmission ends with an error.
    pub fn push(&self, sound: &[f32]) {
        let mut feed = lock(&self.feed);
        feed.sound.extend(sound);
        let late = feed.sound.len().saturating_sub(Self::MOST);
        feed.sound.drain(..late);
        feed.last = Instant::now();
    }

    /// Samples that are not sent yet.
    pub fn waiting(&self) -> usize {
        lock(&self.feed).sound.len()
    }

    /// There is no more. The transmission ends when all was sent.
    pub fn end(&self) {
        lock(&self.feed).ended = true;
    }

    /// `None` once there is no more.
    fn take(&self) -> Result<Option<Vec<f32>>, String> {
        let mut feed = lock(&self.feed);
        match (feed.sound.is_empty(), feed.ended) {
            (true, true) => Ok(None),
            (true, false) if feed.last.elapsed() > BROKEN_OFF => {
                Err("The sound to send broke off".into())
            }
            _ => Ok(Some(feed.sound.drain(..).collect())),
        }
    }
}

impl PartialEq for SoundFeed {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.feed, &other.feed)
    }
}

/// A radio that can send, see [`crate::Engine::aerial`].
#[derive(Clone)]
pub struct Aerial {
    to: To,
    used: Arc<AtomicBool>,
    /// Held while the sample rate changes, see [`Aerial::hold`].
    changing: Arc<Mutex<()>>,
}

#[derive(Clone)]
enum To {
    Radio(Arc<dyn Transmitter>),
    Station(Far),
}

impl Aerial {
    pub fn new(transmitter: Arc<dyn Transmitter>) -> Self {
        Self {
            to: To::Radio(transmitter),
            used: Arc::default(),
            changing: Arc::default(),
        }
    }

    /// The radio of a remote station.
    pub(crate) fn of_station(far: Far) -> Self {
        Self {
            to: To::Station(far),
            used: Arc::default(),
            changing: Arc::default(),
        }
    }

    pub(crate) fn far(&self) -> Option<Far> {
        match &self.to {
            To::Station(far) => Some(far.clone()),
            To::Radio(_) => None,
        }
    }

    pub fn info(&self) -> SendInfo {
        match &self.to {
            To::Radio(transmitter) => transmitter.info(),
            To::Station(far) => far.info(),
        }
    }

    /// Why nothing can be sent with it now, if somebody else has to change that.
    pub fn problem(&self) -> Option<&'static str> {
        self.far()?.problem()
    }

    /// Whether Morse code can be made while it is sent, see [`SoundFeed::key`]. Otherwise the text has to be whole.
    pub fn takes_key(&self) -> bool {
        self.far().is_none()
    }

    /// Nothing goes on the air until this is dropped. Whoever changes the sample rate, which sending needs as it is, takes
    /// it first and looks then whether the aerial is used.
    pub(crate) fn hold(&self) -> std::sync::MutexGuard<'_, ()> {
        lock(&self.changing)
    }

    /// Whether something is sent with it now.
    pub fn is_used(&self) -> bool {
        self.used.load(Relaxed)
    }
}

/// Where it goes.
#[derive(Clone)]
pub enum Way {
    /// Into a new file in this folder. Nothing reaches a radio.
    Recording(PathBuf),
    /// To the antenna.
    Air {
        aerial: Aerial,
        /// 0 is all the radio has, see [`SendInfo::power`].
        power_db: f32,
        /// How much too fast the clock of the radio runs, in millionths, as for receiving.
        correction_ppm: f64,
    },
}

#[derive(Clone)]
pub struct SendPlan {
    pub way: Way,
    /// In Hz.
    pub frequency: f64,
    pub mode: Mode,
    /// Of the channel in Hz.
    pub width: f64,
    pub message: Message,
    /// Ends by itself after this time.
    pub longest: Duration,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SendState {
    pub seconds: f64,
    /// Highest recent level of the voice after the gain; 1 is as loud as it should be at most.
    pub level: f32,
    /// Whether a radio is switched to sending.
    pub on_air: bool,
    /// Once it is over: the recording if there is one, or what went wrong.
    pub done: Option<Result<Option<PathBuf>, String>>,
}

const GO: u8 = 0;
const END: u8 = 1;
const CUT: u8 = 2;

/// What can change during a transmission.
struct Wishes {
    stop: AtomicU8,
    gain: AtomicU32,
    power: AtomicU32,
    frequency: AtomicU64,
}

/// Something that is being sent. It ends when it is dropped.
pub struct Transmission {
    wishes: Arc<Wishes>,
    state: Arc<Mutex<SendState>>,
    thread: Option<JoinHandle<()>>,
}

impl Transmission {
    /// `gain` is for the voice.
    pub fn start(plan: SendPlan, gain: f32) -> Result<Self, String> {
        let is_voice = match &plan.message {
            Message::Voice(_) => true,
            Message::Stream(feed) => feed.is_voice,
            _ => false,
        };
        let is_code = match &plan.message {
            Message::Morse(..) => true,
            Message::Stream(feed) => feed.is_key,
            _ => false,
        };
        let mode = if is_code { Mode::Cw } else { plan.mode };
        if mode == Mode::Cw && !is_code {
            return Err("CW is for Morse code. Choose USB, LSB, AM or NFM to speak".into());
        }
        let modulator = match is_voice || mode == Mode::Cw {
            true => Modulator::new(mode, plan.width),
            false => Modulator::for_tones(mode, plan.width),
        }
        .ok_or("Broadcast FM is not for radio amateurs. Choose NFM, AM, USB or LSB")?;
        let far = far::of(&plan.way);
        if far.is_some() && matches!(&plan.message, Message::Stream(feed) if feed.is_key) {
            return Err("A remote station needs the whole text for the Morse code".into());
        }
        let ready: Option<Arc<[f32]>> = match &plan.message {
            Message::Morse(text, style) => Some(morse::key_with(text, style).into()),
            Message::Sound(sound) => Some(sound.clone()),
            _ => None,
        };
        if ready.as_ref().is_some_and(|r| r.is_empty()) {
            return Err(match plan.message {
                Message::Morse(..) => "Type the text for the Morse code first".into(),
                _ => "There is nothing to send".into(),
            });
        }
        match &plan.way {
            Way::Recording(_) if plan.frequency - BESIDE <= 0.0 => {
                return Err("This frequency is too low".into());
            }
            Way::Air { aerial, .. } => {
                let (low, high) = aerial.info().range;
                if !(low..=high).contains(&plan.frequency) {
                    return Err("The radio cannot send on this frequency".into());
                }
                if let Some(why) = aerial.problem() {
                    return Err(why.into());
                }
                if aerial.used.swap(true, Relaxed) {
                    return Err("The radio is sending already".into());
                }
            }
            Way::Recording(_) => {}
        }
        let wishes = Arc::new(Wishes {
            stop: AtomicU8::new(GO),
            gain: AtomicU32::new(gain.to_bits()),
            power: AtomicU32::new(0),
            frequency: AtomicU64::new(plan.frequency.to_bits()),
        });
        let mut sent = Self {
            wishes: wishes.clone(),
            state: Arc::default(),
            thread: None,
        };
        let state = sent.state.clone();
        let in_use = match &plan.way {
            Way::Air {
                aerial, power_db, ..
            } => {
                sent.set_power(*power_db);
                Some(InUse(aerial.used.clone()))
            }
            Way::Recording(_) => None,
        };
        let work = move || {
            if let Way::Air { aerial, .. } = &plan.way {
                // A sample rate that is being changed at this moment would end it right away.
                drop(aerial.hold());
            }
            let done = match far {
                Some(far) => far::run(&far, &plan, mode, &wishes, &state).map(|()| None),
                None => run(&plan, mode, modulator, ready, &wishes, &state),
            };
            // The radio is free before somebody hears that it is over.
            drop(in_use);
            let mut state = lock(&state);
            (state.level, state.on_air) = (0.0, false);
            state.done = Some(done);
        };
        let thread = std::thread::Builder::new()
            .name("sdr-send".into())
            .spawn(work)
            .map_err(|e| e.to_string())?;
        sent.thread = Some(thread);
        Ok(sent)
    }

    /// Of the voice.
    pub fn set_gain(&self, gain: f32) {
        self.wishes.gain.store(gain.to_bits(), Relaxed);
    }

    /// In dB, see [`SendInfo::power`].
    pub fn set_power(&self, db: f32) {
        self.wishes.power.store(db.to_bits(), Relaxed);
    }

    /// Moves the signal on the air, for example because the receiver is tuned to somebody a little beside.
    pub fn set_frequency(&self, hz: f64) {
        self.wishes.frequency.store(hz.to_bits(), Relaxed);
    }

    /// Ends it properly. It is complete when the state says so.
    pub fn stop(&self) {
        let _ = self.wishes.stop.compare_exchange(GO, END, Relaxed, Relaxed);
    }

    /// Takes the power off at once, whatever is still to be sent.
    pub fn cut(&self) {
        self.wishes.stop.store(CUT, Relaxed);
    }

    pub fn state(&self) -> SendState {
        lock(&self.state).clone()
    }
}

impl Drop for Transmission {
    fn drop(&mut self) {
        self.stop();
        // Otherwise the end of the file would be missing when the app closes, or the radio would stay on.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct InUse(Arc<AtomicBool>);

impl Drop for InUse {
    fn drop(&mut self) {
        self.0.store(false, Relaxed);
    }
}

fn lock<T>(state: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where the sound comes from.
enum Origin {
    /// What is ready, and how much of it was sent.
    Ready(Arc<[f32]>, usize),
    Microphone(Microphone),
    Feed(SoundFeed),
}

impl Origin {
    fn is_live(&self) -> bool {
        !matches!(self, Self::Ready(..))
    }

    /// The next piece; `None` at the end. Live ones take the time they last.
    fn next(&mut self) -> Result<Option<Vec<f32>>, String> {
        match self {
            Self::Ready(sound, sent) => {
                let piece = &sound[*sent..sound.len().min(*sent + PIECE)];
                *sent += piece.len();
                Ok((!piece.is_empty()).then(|| piece.to_vec()))
            }
            Self::Microphone(microphone) => {
                std::thread::sleep(TURN);
                let gone = "The microphone is gone. What was said until then is kept";
                microphone.take().map(Some).ok_or_else(|| gone.into())
            }
            Self::Feed(feed) => {
                std::thread::sleep(TURN);
                feed.take()
            }
        }
    }
}

/// Where it goes.
enum Goal {
    File {
        recorder: Recorder,
        /// Turns the signal beside the middle, as a part of a full turn.
        turned: f64,
    },
    Radio(Radio),
}

fn run(
    plan: &SendPlan,
    mode: Mode,
    mut modulator: Modulator,
    ready: Option<Arc<[f32]>>,
    wishes: &Wishes,
    state: &Mutex<SendState>,
) -> Result<Option<PathBuf>, String> {
    // First what is said, because without it there is nothing to record and no reason to switch a radio on.
    let mut origin = match (&plan.message, ready) {
        (_, Some(sound)) => Origin::Ready(sound, 0),
        (Message::Stream(feed), _) => Origin::Feed(feed.clone()),
        (Message::Voice(id), _) => Origin::Microphone(Microphone::open(id.as_deref())?),
        _ => return Err("There is nothing to send".into()),
    };
    let mut goal = Goal::open(plan, mode)?;
    if matches!(goal, Goal::Radio(_)) {
        lock(state).on_air = true;
        if let Origin::Microphone(microphone) = &mut origin {
            // What was said before the radio was ready would only come late.
            let _ = microphone.take();
        }
    }
    let mut signal = Vec::new();
    let mut seconds = 0.0;
    let mut problem = None;
    while wishes.stop.load(Relaxed) == GO && seconds < plan.longest.as_secs_f64() {
        let mut sound = match origin.next() {
            Ok(Some(sound)) => sound,
            Ok(None) => break,
            Err(e) => {
                problem = Some(e);
                break;
            }
        };
        if !matches!(origin, Origin::Ready(..)) {
            let gain = match &origin {
                Origin::Microphone(_) => f32::from_bits(wishes.gain.load(Relaxed)),
                _ => 1.0,
            };
            sound.iter_mut().for_each(|x| *x *= gain);
        }
        let loudest = sound.iter().fold(0.0f32, |most, x| most.max(x.abs()));
        if origin.is_live() {
            let missing = goal.missing(sound.len());
            sound.resize(sound.len() + missing, 0.0);
        }
        signal.clear();
        modulator.process(&sound, &mut signal);
        if let Err(e) = goal.send(&signal, wishes) {
            return Err(goal.give_up(e));
        }
        seconds += sound.len() as f64 / f64::from(AUDIO_RATE);
        let mut state = lock(state);
        state.level = match origin.is_live() {
            true => loudest.max(state.level * 0.95),
            false => 0.0,
        };
        state.seconds = seconds;
    }
    drop(origin);
    // Lets the end of the sound through the filters.
    if wishes.stop.load(Relaxed) != CUT || matches!(goal, Goal::File { .. }) {
        signal.clear();
        modulator.process(&vec![0.0; TAIL], &mut signal);
        if let Err(e) = goal.send(&signal, wishes) {
            return Err(goal.give_up(e));
        }
    }
    let file = goal.end(wishes)?;
    match problem {
        Some(e) => Err(e),
        None => Ok(file),
    }
}

impl Goal {
    fn open(plan: &SendPlan, mode: Mode) -> Result<Self, String> {
        match &plan.way {
            Way::Recording(folder) => {
                let center = (plan.frequency - BESIDE).round();
                let name = format!(
                    "{}_{center}Hz_IQ_Test_{}",
                    time_stamp(SystemTime::now()),
                    mode.label()
                );
                let nothing = Box::new(std::iter::empty());
                Recorder::start(folder, &name, Format::Wav, 2, CHANNEL_RATE, nothing)
                    .map(|recorder| Self::File {
                        recorder,
                        turned: 0.0,
                    })
                    .map_err(|e| e.to_string())
            }
            Way::Air {
                aerial,
                power_db,
                correction_ppm,
            } => Radio::open(aerial, plan.frequency, *power_db, *correction_ppm).map(Self::Radio),
        }
    }

    /// How much silence has to be added to so many samples of sound so that the radio does not run dry.
    fn missing(&self, sound: usize) -> usize {
        let Self::Radio(radio) = self else {
            return 0;
        };
        let rate = f64::from(AUDIO_RATE);
        let left = radio.left() + sound as f64 / rate;
        match left < RESERVE.0 {
            true => ((RESERVE.1 - left) * rate) as usize,
            false => 0,
        }
    }

    /// Takes a signal at [`CHANNEL_RATE`].
    fn send(&mut self, signal: &[Complex32], wishes: &Wishes) -> Result<(), String> {
        match self {
            Self::File { recorder, turned } => {
                let step = BESIDE / f64::from(CHANNEL_RATE);
                let mut values = Vec::with_capacity(signal.len() * 2);
                for x in signal {
                    let turn = (*turned * std::f64::consts::TAU) as f32;
                    let x = x * Complex32::from_polar(1.0, turn);
                    *turned = (*turned + step).fract();
                    values.extend([x.re, x.im].map(|v| (v * 32_767.0).round() as i16));
                }
                recorder.push(values).map_err(|e| e.to_string())
            }
            Self::Radio(radio) => radio.send(signal, wishes).map_err(|e| e.to_string()),
        }
    }

    fn end(self, wishes: &Wishes) -> Result<Option<PathBuf>, String> {
        match self {
            Self::File { mut recorder, .. } => {
                recorder.finish().map_err(|e| e.to_string())?;
                Ok(Some(recorder.state().path))
            }
            Self::Radio(mut radio) => {
                // The radio still has the last part.
                while wishes.stop.load(Relaxed) != CUT && radio.left() > 0.0 {
                    std::thread::sleep(TURN);
                }
                radio.switch_off().map(|()| None)
            }
        }
    }

    /// After an error. That the radio could not be switched off matters more than what went wrong before.
    fn give_up(self, problem: String) -> String {
        match self {
            Self::File { .. } => problem,
            Self::Radio(mut radio) => radio.switch_off().err().unwrap_or(problem),
        }
    }
}

/// A radio that is switched to sending.
struct Radio {
    sending: Box<dyn Sending>,
    raise: Raise,
    /// Real Hz for each Hz of the radio.
    clock: f64,
    power: f32,
    /// Where the signal goes, and how far that is from where the radio is, in Hz.
    frequency: f64,
    beside: f64,
    turned: f64,
    raised: Vec<Complex32>,
    began: Option<Instant>,
    /// Seconds that were sent since then.
    sent: f64,
}

impl Radio {
    fn open(aerial: &Aerial, hz: f64, power: f32, ppm: f64) -> Result<Self, String> {
        let clock = 1.0 + ppm / 1e6;
        let To::Radio(transmitter) = &aerial.to else {
            return Err("A remote station sends by itself".into());
        };
        let sending = transmitter
            .open(Carrier {
                frequency: hz / clock,
                power_db: power,
            })
            .map_err(|e| e.to_string())?;
        let raise = Raise::new(sending.rate()).ok_or("The radio has an unknown sample rate")?;
        let beside = hz - sending.frequency() * clock;
        Ok(Self {
            sending,
            raise,
            clock,
            power,
            frequency: hz,
            beside,
            turned: 0.0,
            raised: Vec::new(),
            began: None,
            sent: 0.0,
        })
    }

    fn switch_off(&mut self) -> Result<(), String> {
        let stopped = self.sending.stop();
        stopped.map_err(|e| format!("The radio may still be sending, switch it off by hand: {e}"))
    }

    /// How many seconds the radio goes on with what it has.
    fn left(&self) -> f64 {
        self.began
            .map_or(0.0, |began| self.sent - began.elapsed().as_secs_f64())
    }

    fn send(&mut self, signal: &[Complex32], wishes: &Wishes) -> std::io::Result<()> {
        let power = f32::from_bits(wishes.power.load(Relaxed));
        if power != self.power {
            self.sending.set_power(power)?;
            self.power = power;
        }
        let hz = f64::from_bits(wishes.frequency.load(Relaxed));
        if hz != self.frequency {
            self.frequency = hz;
            self.beside = hz - self.sending.frequency() * self.clock;
            if self.beside.abs() > NEAR {
                self.sending.set_frequency(hz / self.clock)?;
                self.beside = hz - self.sending.frequency() * self.clock;
            }
        }
        self.raised.clear();
        self.raise.process(signal, &mut self.raised);
        let step = self.beside / f64::from(self.sending.rate());
        for x in &mut self.raised {
            *x *= Complex32::from_polar(1.0, (self.turned * std::f64::consts::TAU) as f32);
            self.turned = (self.turned + step).fract();
        }
        let now = Instant::now();
        if self.left() < 0.0 {
            // It ran dry, so the count begins anew.
            (self.began, self.sent) = (None, 0.0);
        }
        self.began.get_or_insert(now);
        self.sent += signal.len() as f64 / f64::from(CHANNEL_RATE);
        self.sending.write(&self.raised)
    }
}

/// Brings a signal from [`CHANNEL_RATE`] to the rate of a radio.
struct Raise {
    /// The filter, a part for each new sample.
    parts: Vec<Vec<f32>>,
    /// The last samples, the newest at the end.
    last: Vec<Complex32>,
}

impl Raise {
    fn new(rate: u32) -> Option<Self> {
        if rate == 0 || !rate.is_multiple_of(CHANNEL_RATE) {
            return None;
        }
        let times = (rate / CHANNEL_RATE) as usize;
        let parts = match times {
            1 => vec![vec![1.0]],
            _ => {
                // The signal is narrow and its images are far away.
                let channel = CHANNEL_RATE as f32;
                let taps = lowpass_taps(rate as f32, channel / 2.0, channel * 0.75);
                let part = |n: usize| {
                    let taps = taps.iter().skip(n).step_by(times);
                    taps.map(|t| t * times as f32).collect()
                };
                (0..times).map(part).collect()
            }
        };
        let longest = parts.iter().map(Vec::len).max().unwrap_or(1);
        Some(Self {
            parts,
            last: vec![Complex32::default(); longest],
        })
    }

    fn process(&mut self, signal: &[Complex32], output: &mut Vec<Complex32>) {
        for x in signal {
            self.last.rotate_left(1);
            if let Some(last) = self.last.last_mut() {
                *last = *x;
            }
            for part in &self.parts {
                let sum = part.iter().zip(self.last.iter().rev()).map(|(t, x)| x * t);
                output.push(sum.sum());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pluto::made_up::{MadeUp, Setup};
    use crate::{BeaconLock, Connection, Engine, Gain, Settings, band_in};
    use perfect_sdr_dsp::Demodulator;
    use perfect_sdr_dsp::qo100::test_signal::Transponder;

    fn test_plan(name: &str, message: Message, mode: Mode) -> (SendPlan, PathBuf) {
        let folder = std::env::temp_dir().join(format!("psdr-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let plan = SendPlan {
            way: Way::Recording(folder.clone()),
            frequency: 145_500_000.0,
            mode,
            width: 12_500.0,
            message,
            longest: Duration::from_secs(60),
        };
        (plan, folder)
    }

    #[track_caller]
    fn finish(sent: &Transmission) -> Result<Option<PathBuf>, String> {
        let limit = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(done) = sent.state().done {
                return done;
            }
            assert!(Instant::now() < limit, "it does not end");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn tone(hz: f32, seconds: f32) -> Vec<f32> {
        (0..(seconds * AUDIO_RATE as f32) as usize)
            .map(|i| {
                0.4 * (std::f32::consts::TAU * (hz * i as f32 / AUDIO_RATE as f32).fract()).sin()
            })
            .collect()
    }

    /// A made-up radio and the engine that uses it.
    fn connect(setup: Setup, frequency: f64) -> (MadeUp, Engine, crate::AudioReceiver) {
        let radio = MadeUp::start(setup).unwrap();
        let mut settings = Settings {
            mode: Mode::Usb,
            gain: Gain::Step(30),
            ..Default::default()
        };
        settings.tune(frequency);
        let (engine, sound) = Engine::start(settings);
        engine.set_sample_rate(960_000, true);
        engine.connect(&radio.address());
        until("connected", || {
            engine.status().connection == Connection::Connected && engine.aerial().is_some()
        });
        (radio, engine, sound)
    }

    #[track_caller]
    fn until(what: &str, done: impl Fn() -> bool) {
        let limit = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < limit, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn on_air(engine: &Engine, frequency: f64, mode: Mode, message: Message) -> SendPlan {
        SendPlan {
            way: Way::Air {
                aerial: engine.aerial().unwrap(),
                power_db: 0.0,
                correction_ppm: 0.0,
            },
            frequency,
            mode,
            width: mode.bandwidth(),
            message,
            longest: Duration::from_secs(20),
        }
    }

    #[test]
    fn morse_code_becomes_a_recording_that_can_be_played() {
        let message = Message::Morse("CQ TEST".into(), 20.0.into());
        let (plan, folder) = test_plan("morse", message, Mode::Nfm);
        let test = Transmission::start(plan, 1.0).unwrap();
        let path = finish(&test).unwrap().unwrap();
        let band = band_in(&path).unwrap();
        assert_eq!(band.center, 145_470_000.0);
        let seconds = morse::key("CQ TEST", 20.0).len() as f64 / AUDIO_RATE as f64;
        assert!((band.seconds - seconds - 0.1).abs() < 0.01, "{band:?}");
        assert!(path.to_string_lossy().contains("_Test_CW"), "{path:?}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn says_what_cannot_be_sent() {
        let start = |message, mode| {
            let (plan, folder) = test_plan("refused", message, mode);
            assert!(Transmission::start(plan, 1.0).is_err());
            assert!(!folder.exists());
        };
        start(Message::Voice(None), Mode::Cw);
        start(Message::Voice(None), Mode::Wfm);
        start(Message::Morse(" % ".into(), 20.0.into()), Mode::Cw);
        start(Message::Sound(Arc::new([])), Mode::Usb);
    }

    #[test]
    fn keeps_the_signal_when_it_raises_the_rate() {
        for rate in [240_000, 960_000, 2_400_000] {
            let mut raise = Raise::new(rate).unwrap();
            let turn = |i: usize, rate: u32| {
                let part = (3_000.0 * i as f64 / f64::from(rate)).fract();
                Complex32::from_polar(1.0, (part * std::f64::consts::TAU) as f32)
            };
            let signal: Vec<_> = (0..24_000).map(|i| turn(i, CHANNEL_RATE)).collect();
            let mut raised = Vec::new();
            for block in signal.chunks(777) {
                raise.process(block, &mut raised);
            }
            assert_eq!(raised.len(), signal.len() * (rate / CHANNEL_RATE) as usize);
            let end = &raised[raised.len() / 2..];
            let start = raised.len() / 2;
            let (mut re, mut im, mut all) = (0.0, 0.0, 0.0);
            for (i, x) in end.iter().enumerate() {
                let own = x * turn(start + i, rate).conj();
                re += f64::from(own.re);
                im += f64::from(own.im);
                all += f64::from(x.norm_sqr());
            }
            let count = end.len() as f64;
            let (own, all) = ((re * re + im * im) / count / count, all / count);
            assert!((own - 1.0).abs() < 0.01, "{rate}: {own}");
            assert!((all - own).abs() < 1e-3, "{rate}: {}", all - own);
        }
        assert!(Raise::new(1_000_000).is_none());
    }

    #[test]
    fn says_when_the_radio_could_not_be_switched_off() {
        let (radio, engine, _sound) = connect(Setup::default(), 435e6);
        let message = Message::Sound(tone(1_000.0, 10.0).into());
        let sent = Transmission::start(on_air(&engine, 435e6, Mode::Usb, message), 1.0).unwrap();
        until("it sends", || sent.state().seconds > 0.2);
        radio.break_line();
        let problem = finish(&sent).unwrap_err();
        assert!(problem.contains("may still be sending"), "{problem}");
        assert!(!radio.is_silent());
        radio.mend_line();
        until("it is switched off", || radio.is_silent());
        // The receiver comes back by itself, and then it can send again.
        until("connected again", || {
            engine.status().connection == Connection::Connected && engine.aerial().is_some()
        });
        let message = Message::Sound(tone(1_000.0, 0.2).into());
        let sent = Transmission::start(on_air(&engine, 435e6, Mode::Usb, message), 1.0).unwrap();
        assert_eq!(finish(&sent), Ok(None));
        assert!(radio.is_silent());
    }

    #[test]
    fn hears_its_own_tone_through_the_satellite() {
        // The converter at the dish makes 739 MHz of 10489 MHz.
        let shift = 8_089.5e6 - 9_750e6;
        let setup = Setup {
            shift,
            echo: 0.01,
            sky: Some(Box::new(|rate, center, count| {
                let mut sky = Transponder::new(rate, 739.75e6 - center, 45.0);
                sky.block(count)
            })),
            ..Default::default()
        };
        let (radio, engine, _sound) = connect(setup, 739.7e6);
        assert!(radio.is_silent());
        let message = Message::Sound(tone(1_500.0, 2.0).into());
        let plan = on_air(&engine, 739.7e6 - shift, Mode::Usb, message);
        let sent = Transmission::start(plan.clone(), 1.0).unwrap();
        assert!(engine.aerial().unwrap().is_used());
        assert!(Transmission::start(plan, 1.0).is_err(), "one at a time");
        let mut best = 0.0f32;
        while sent.state().done.is_none() {
            std::thread::sleep(Duration::from_millis(20));
            let heard = engine.heard();
            let loudest = (0..heard.len()).max_by(|a, b| heard[*a].total_cmp(&heard[*b]));
            if let Some(at) = loudest.filter(|_| sent.state().seconds > 0.7) {
                let hz = at as f32 * crate::HEARD_STEP;
                if (hz - 1_500.0).abs() < 40.0 {
                    best = best.max(heard[at] + 100.0);
                }
            }
        }
        assert_eq!(sent.state().done, Some(Ok(None)));
        assert!(best > 0.0, "the own tone was not heard");
        assert!(radio.is_silent());
        assert!(!engine.aerial().unwrap().is_used());
    }

    #[test]
    fn waits_until_the_sample_rate_is_changed() {
        let (radio, engine, _sound) = connect(Setup::default(), 435.1e6);
        let aerial = engine.aerial().unwrap();
        let change = aerial.hold();
        let message = Message::Sound(tone(1_500.0, 0.3).into());
        let plan = on_air(&engine, 435.1e6, Mode::Usb, message);
        let sent = Transmission::start(plan, 1.0).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(!sent.state().on_air && sent.state().done.is_none());
        assert!(radio.is_silent());
        drop(change);
        while sent.state().done.is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(sent.state().done, Some(Ok(None)));
    }

    #[test]
    fn power_and_frequency_follow() {
        let (radio, engine, _sound) = connect(Setup::default(), 435.1e6);
        let feed = SoundFeed::tones();
        let plan = on_air(&engine, 435.1e6, Mode::Usb, Message::Stream(feed.clone()));
        let sent = Transmission::start(plan, 1.0).unwrap();
        // By the clock and a little ahead, because a busy computer sleeps longer than it is told.
        let playing = Arc::new(AtomicBool::new(true));
        let player = std::thread::spawn({
            let (feed, playing) = (feed.clone(), playing.clone());
            move || {
                let (began, mut pushed) = (Instant::now(), 0.0);
                let mut sound = tone(1_000.0, 60.0).into_iter();
                while playing.load(Relaxed) {
                    while pushed < began.elapsed().as_secs_f32() + 0.2 {
                        feed.push(&sound.by_ref().take(PIECE).collect::<Vec<_>>());
                        pushed += PIECE as f32 / AUDIO_RATE as f32;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        });
        // Level and frequency of the last 10 ms on the air, as soon as they are right.
        let on_the_air = |what: &str, right: &dyn Fn(f32, f32) -> bool| {
            let limit = Instant::now() + Duration::from_secs(20);
            loop {
                std::thread::sleep(Duration::from_millis(50));
                let signal = radio.take_aired();
                let end = &signal[signal.len().saturating_sub(9_600)..];
                let level = (end.iter().map(|x| x.norm_sqr()).sum::<f32>() / 9_600.0).sqrt();
                let turn: f32 = end.windows(2).map(|x| (x[1] * x[0].conj()).arg()).sum();
                let hz = turn / 9_599.0 / std::f32::consts::TAU * 960e3;
                if end.len() == 9_600 && right(level, hz) {
                    return level;
                }
                assert!(Instant::now() < limit, "{what}: {level} {hz}");
            }
        };
        let loud = on_the_air("loud", &|level, hz| {
            level > 0.27 && (hz - 1_000.0).abs() < 60.0
        });
        sent.set_power(-20.0);
        // A little beside: the radio itself stays where it is.
        sent.set_frequency(435.102e6);
        radio.take_commands();
        // 1 kHz in the upper sideband, 2 kHz higher.
        on_the_air("quiet", &|level, hz| {
            (level / loud - 0.1).abs() < 0.02 && (hz - 3_000.0).abs() < 60.0
        });
        let moves = |c: &String| c.contains("WRITE") && c.contains("altvoltage1 frequency");
        let commands = radio.take_commands();
        assert!(!commands.iter().any(moves), "{commands:?}");
        sent.set_frequency(435.3e6);
        until("it moves", || radio.take_commands().iter().any(moves));
        playing.store(false, Relaxed);
        player.join().unwrap();
        feed.end();
        assert_eq!(finish(&sent), Ok(None));
        assert!(radio.is_silent());
    }

    #[test]
    fn stops_when_told_when_the_sound_breaks_off_and_when_it_is_too_long() {
        let (radio, engine, _sound) = connect(Setup::default(), 435.1e6);
        let start = |message, longest| {
            let mut plan = on_air(&engine, 435.1e6, Mode::Usb, message);
            plan.longest = Duration::from_secs_f32(longest);
            let sent = Transmission::start(plan, 1.0).unwrap();
            until("on the air", || !radio.is_silent());
            sent
        };
        let long = || Message::Sound(tone(1_000.0, 20.0).into());
        let sent = start(long(), 20.0);
        let cut = Instant::now();
        sent.cut();
        until("silent", || radio.is_silent());
        assert!(cut.elapsed() < Duration::from_millis(500));
        assert_eq!(finish(&sent), Ok(None));

        let sent = start(long(), 0.3);
        assert_eq!(finish(&sent), Ok(None));
        assert!(radio.is_silent() && sent.state().seconds < 0.4);

        // Nobody ends this feed: the network to it is gone.
        let sent = start(Message::Stream(SoundFeed::voice()), 20.0);
        assert!(finish(&sent).unwrap_err().contains("broke off"));
        assert!(radio.is_silent());

        // Closing the app ends it too.
        drop(start(long(), 20.0));
        assert!(radio.is_silent());
    }

    #[test]
    fn morse_code_can_be_made_while_it_is_sent() {
        let feed = SoundFeed::key();
        let (plan, folder) = test_plan("key", Message::Stream(feed.clone()), Mode::Nfm);
        let test = Transmission::start(plan, 1.0).unwrap();
        for word in ["CQ", "TEST"] {
            let key = morse::key(word, 25.0);
            for part in key.chunks(4_800) {
                while feed.waiting() > 4_800 {
                    std::thread::sleep(TURN);
                }
                feed.push(part);
            }
        }
        feed.end();
        let path = finish(&test).unwrap().unwrap();
        assert!(path.to_string_lossy().ends_with("_CW.wav"), "{path:?}");
        let expected = (morse::key("CQ TEST", 25.0).len() + TAIL) as f64 / f64::from(AUDIO_RATE);
        let seconds = test.state().seconds + TAIL as f64 / f64::from(AUDIO_RATE);
        assert!((seconds - expected).abs() < 0.05, "{seconds} {expected}");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_wrong_clock_is_corrected() {
        let (radio, engine, _sound) = connect(Setup::default(), 435.1e6);
        let message = Message::Morse("E".into(), 20.0.into());
        let mut plan = on_air(&engine, 2_400.25e6, Mode::Cw, message);
        if let Way::Air { correction_ppm, .. } = &mut plan.way {
            *correction_ppm = 10.0;
        }
        finish(&Transmission::start(plan, 1.0).unwrap()).unwrap();
        // Told 24 kHz less, because its clock is fast.
        let told = radio.value("ad9361-phy OUTPUT altvoltage1 frequency");
        assert_eq!(told.as_deref(), Some("2400225998"));
        let mut signal = radio.take_aired();
        signal.retain(|x| x.norm() > 0.5);
        assert!(!signal.is_empty(), "the key was down");
    }

    #[test]
    fn what_was_sent_can_be_understood() {
        let (radio, engine, _sound) = connect(Setup::default(), 435.1e6);
        engine.set_sample_rate(2_400_000, false);
        until("the new rate", || {
            let place = "cf-ad9361-dds-core-lpc OUTPUT voltage0 sampling_frequency";
            radio.value(place).as_deref() == Some("2400000")
        });
        let message = Message::Sound(tone(1_000.0, 0.8).into());
        let plan = on_air(&engine, 435.1e6, Mode::Nfm, message);
        finish(&Transmission::start(plan, 1.0).unwrap()).unwrap();
        let signal = radio.take_aired();
        let mut sound = Vec::new();
        Demodulator::new(2_400_000, Mode::Nfm).process(&signal, &mut sound);
        let part = &sound[sound.len() / 2..sound.len() / 2 + 4_800];
        let crossings = part
            .windows(2)
            .filter(|x| x[0] < 0.0 && x[1] >= 0.0)
            .count();
        assert!((98..=102).contains(&crossings), "{crossings}");
    }

    #[test]
    fn the_beacon_is_held_while_sending() {
        let shift = 8_089.5e6 - 9_750e6;
        let mut sky: Option<(f64, Transponder)> = None;
        let setup = Setup {
            shift,
            echo: 0.02,
            sky: Some(Box::new(move |rate, center, count| {
                if sky.as_ref().is_none_or(|s| s.0 != center) {
                    sky = Some((center, Transponder::new(rate, 739.753e6 - center, 45.0)));
                }
                sky.as_mut().unwrap().1.block(count)
            })),
            ..Default::default()
        };
        let (_radio, engine, _sound) = connect(setup, 739.7e6);
        engine.watch_transponder(Some(739.75e6));
        let locked = || {
            engine.transponder().is_some_and(
                |r| matches!(r.lock, BeaconLock::Locked(hz) if (hz - 739.753e6).abs() < 30.0),
            )
        };
        until("locked", locked);
        let message = Message::Sound(tone(1_500.0, 2.0).into());
        let plan = on_air(&engine, 739.703e6 - shift, Mode::Usb, message);
        let sent = Transmission::start(plan, 1.0).unwrap();
        while sent.state().done.is_none() {
            assert!(locked());
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
