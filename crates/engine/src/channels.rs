// SPDX-License-Identifier: MPL-2.0

//! Several channels of one radio at the same time: each has its own frequency, mode and filter inside of the band that is
//! received, its own sound, and can be recorded.
//!
//! A channel works in a thread of its own, so that many of them share the cores of the computer. What it gets is a
//! [`Band`], samples with their middle and rate. The first filter is the most work. It cuts the band into slices, and the
//! first channel that needs a slice makes it for all others too.

use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{
    Receiver as Inbox, RecvTimeoutError, Sender, SyncSender, TrySendError, channel, sync_channel,
};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use perfect_sdr_dsp::{AUDIO_RATE, CHANNEL_RATE, Complex32, Demodulator, Mode, Processing, Slicer};

use crate::file::{self, Format, Recorded, Recorder};
use crate::history::{History, Replay, value};
use crate::{Settings, is_received, lock};

/// So many blocks may wait for a channel, about a second. Then the computer is too slow, and they are left out.
const WAITING: usize = 64;
/// Transmissions with less than this between them belong to one conversation and are in one file.
const PAUSE: Duration = Duration::from_secs(5);
/// A recording that waits for a signal begins so much earlier, because the first syllable opens it.
const LEAD: usize = AUDIO_RATE as usize;
/// So far above the noise a channel without a squelch counts as used, in dB.
const ABOVE: f32 = 8.0;

/// A part of the spectrum, as samples.
pub(crate) struct Band {
    pub samples: Vec<Complex32>,
    pub center: f64,
    pub rate: u32,
    /// How much of it is received well.
    pub width: f64,
    /// Whether the samples may still be those of another band.
    pub settling: bool,
}

/// The band and the slices of it that somebody has needed.
pub(crate) struct Cut {
    pub band: Band,
    pub slicer: Option<Arc<Slicer>>,
    /// The samples with those before them, which the filter needs.
    whole: Vec<Complex32>,
    /// Number of the first new one.
    first: u64,
    slices: Vec<OnceLock<Vec<Complex32>>>,
}

impl Cut {
    /// One that is as narrow as the band.
    #[cfg(test)]
    pub fn plain(band: Band) -> Self {
        Self {
            band,
            slicer: None,
            whole: Vec::new(),
            first: 0,
            slices: Vec::new(),
        }
    }

    pub fn slice(&self, slicer: &Slicer, slice: i32) -> &[Complex32] {
        let place = slice.rem_euclid(self.slices.len() as i32) as usize;
        self.slices[place].get_or_init(|| slicer.cut(&self.whole, self.first, slice))
    }
}

/// What the next block needs of the ones before it.
#[derive(Default)]
struct Knife {
    slicer: Option<(u32, Option<Arc<Slicer>>)>,
    kept: Vec<Complex32>,
    next: u64,
}

impl Knife {
    fn cut(&mut self, band: Band) -> Cut {
        if self.slicer.as_ref().is_none_or(|s| s.0 != band.rate) {
            self.slicer = Some((band.rate, Slicer::new(band.rate).map(Arc::new)));
            self.kept.clear();
        }
        let slicer = self.slicer.as_ref().and_then(|s| s.1.clone());
        let (mut whole, mut count) = (Vec::new(), 0);
        let first = self.next;
        if let Some(slicer) = &slicer {
            count = slicer.count();
            self.kept.resize(slicer.before(), Complex32::default());
            whole = std::mem::take(&mut self.kept);
            whole.extend_from_slice(&band.samples);
            self.kept = whole[whole.len() - slicer.before()..].to_vec();
            self.next += band.samples.len() as u64;
        }
        Cut {
            band,
            slicer,
            whole,
            first,
            slices: (0..count).map(|_| OnceLock::new()).collect(),
        }
    }
}

/// What a channel receives.
#[derive(Clone, Debug, PartialEq)]
pub struct Listening {
    /// In Hz.
    pub frequency: f64,
    /// How much higher the signal arrives now, because its sender moves. Following it does not begin another file.
    pub shift: f64,
    pub mode: Mode,
    pub squelch_db: Option<f32>,
    pub processing: Processing,
}

/// A middle for the band with which all of these are received, if there is one. None of them lies on the middle itself if
/// that is possible, because receivers have a spike of their own there.
pub fn center_for(all: &[(f64, Mode)], width: f64) -> Option<f64> {
    const STEP: f64 = 12_500.0;
    let lowest = all.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
    let highest = all.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max);
    let middle = (lowest + highest) / 2.0;
    let steps = (width / 2.0 / STEP) as i32;
    let centers = (-steps..=steps).map(|step| (middle + f64::from(step) * STEP).round());
    let fits = |center: &f64| all.iter().all(|c| is_received(c.0, *center, width, c.1));
    let clear = |center: f64| {
        let gaps = all
            .iter()
            .map(|c| (c.0 - center).abs() - c.1.bandwidth() / 2.0);
        // More than this is no better.
        gaps.fold(f64::INFINITY, f64::min).min(30e3)
    };
    let score = |center: &f64| (clear(*center), -(center - middle).abs());
    let best = centers.filter(fits).max_by(|a, b| {
        let (a, b) = (score(a), score(b));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    // It may only fit exactly.
    best.or(Some(middle).filter(fits))
}

/// How a channel is recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub folder: PathBuf,
    /// At the end of the names of the files.
    pub label: String,
    pub format: Format,
    /// Leaves out silence. Each conversation gets a file, with the time it began in its name.
    pub only_signals: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelState {
    /// Whether the channel lies in the band that is received now.
    pub received: bool,
    pub level_db: f32,
    pub open: bool,
    /// How long ago that was received which is heard now. `None` is the present.
    pub ago: Option<Duration>,
    /// The file that grows now.
    pub file: Option<Recorded>,
    /// Files that are complete, since the recording began.
    pub files: u64,
    /// Why nothing is recorded any more.
    pub problem: Option<String>,
}

impl Default for ChannelState {
    fn default() -> Self {
        Self {
            received: false,
            level_db: -150.0,
            open: false,
            ago: None,
            file: None,
            files: 0,
            problem: None,
        }
    }
}

enum Order {
    Listen(Listening),
    Record(Option<Recording>),
    Rewind(Option<Duration>),
}

/// A channel of an engine. It ends when this is dropped.
pub struct Channel {
    orders: Sender<Order>,
    sound: rtrb::Consumer<f32>,
    state: Arc<Mutex<ChannelState>>,
}

impl Channel {
    pub fn listen(&self, to: Listening) {
        let _ = self.orders.send(Order::Listen(to));
    }

    /// Begins another recording, or ends it.
    pub fn record(&self, how: Option<Recording>) {
        let _ = self.orders.send(Order::Record(how));
    }

    /// Plays what was received so long ago and goes on from there, as far as [`Engine::set_history`](crate::Engine::set_history)
    /// keeps it. `None` goes back to the present. A channel that is recorded stays there.
    pub fn rewind(&self, ago: Option<Duration>) {
        let _ = self.orders.send(Order::Rewind(ago));
    }

    pub fn state(&self) -> ChannelState {
        lock(&self.state).clone()
    }

    /// The sound since the last time, at 48 kHz, at most half a second.
    pub fn hear(&mut self) -> Vec<f32> {
        let ready = self.sound.slots();
        let mut sound: Vec<f32> = match self.sound.read_chunk(ready) {
            Ok(chunk) => chunk.into_iter().collect(),
            Err(_) => Vec::new(),
        };
        // A block that is late must not make all later ones late.
        let old = sound.len().saturating_sub(AUDIO_RATE as usize / 2);
        sound.drain(..old);
        sound
    }
}

/// Where the engine finds its channels.
#[derive(Default)]
pub(crate) struct Channels {
    all: Mutex<Vec<Listener>>,
    taps: Mutex<Vec<SyncSender<Arc<Cut>>>>,
    knife: Mutex<Knife>,
    /// The same blocks as the engine keeps.
    pub past: Arc<Mutex<History>>,
}

/// All that is received, for somebody outside of the engine. It ends when this is dropped.
pub struct Tap(pub(crate) Inbox<Arc<Cut>>);

impl Tap {
    /// What has come since the last time: the middle, the rate and the samples.
    pub fn take(&self, mut each: impl FnMut(f64, u32, &[Complex32])) {
        for cut in self.0.try_iter().filter(|c| !c.band.settling) {
            each(cut.band.center, cut.band.rate, &cut.band.samples);
        }
    }
}

struct Listener {
    bands: SyncSender<Arc<Cut>>,
    records: Arc<AtomicBool>,
}

impl Channels {
    pub fn tap(&self) -> Tap {
        let (bands, feed) = sync_channel(WAITING);
        lock(&self.taps).push(bands);
        Tap(feed)
    }

    pub fn open(&self, to: Listening) -> Channel {
        let (orders, inbox) = channel();
        let (bands, feed) = sync_channel(WAITING);
        let (out, sound) = rtrb::RingBuffer::new(AUDIO_RATE as usize);
        let state = Arc::<Mutex<ChannelState>>::default();
        let records = Arc::<AtomicBool>::default();
        let worker = Worker {
            to,
            slice: None,
            demod: None,
            out,
            state: state.clone(),
            tape: None,
            records: records.clone(),
            past: self.past.clone(),
            replay: None,
        };
        std::thread::Builder::new()
            .name("sdr-channel".into())
            .spawn(move || worker.run(&feed, &inbox))
            .expect("thread");
        lock(&self.all).push(Listener { bands, records });
        Channel {
            orders,
            sound,
            state,
        }
    }

    /// Whether a gap would spoil a recording.
    pub fn record(&self) -> bool {
        lock(&self.all).iter().any(|c| c.records.load(Relaxed))
    }

    /// Gives all channels the next samples.
    pub fn give(&self, band: impl FnOnce() -> Band) {
        let (mut all, mut taps) = (lock(&self.all), lock(&self.taps));
        if all.is_empty() && taps.is_empty() {
            return;
        }
        let band = Arc::new(lock(&self.knife).cut(band()));
        let is_there = |to: &SyncSender<Arc<Cut>>| {
            let sent = to.try_send(band.clone());
            !matches!(sent, Err(TrySendError::Disconnected(_)))
        };
        all.retain(|listener| is_there(&listener.bands));
        taps.retain(is_there);
    }
}

struct Worker {
    to: Listening,
    slice: Option<i32>,
    /// With the rate it is made for.
    demod: Option<(u32, Demodulator)>,
    out: rtrb::Producer<f32>,
    state: Arc<Mutex<ChannelState>>,
    tape: Option<SoundTape>,
    records: Arc<AtomicBool>,
    past: Arc<Mutex<History>>,
    replay: Option<Replay>,
}

impl Worker {
    fn run(mut self, feed: &Inbox<Arc<Cut>>, orders: &Inbox<Order>) {
        loop {
            loop {
                match orders.try_recv() {
                    Ok(Order::Listen(to)) => {
                        if to.frequency != self.to.frequency || to.mode != self.to.mode {
                            self.split();
                        }
                        self.to = to;
                    }
                    Ok(Order::Record(how)) => self.record(how),
                    Ok(Order::Rewind(ago)) => {
                        let time = ago.and_then(|ago| Instant::now().checked_sub(ago));
                        let time = time.filter(|_| self.tape.is_none());
                        self.replay = time.and_then(|t| Replay::start(&lock(&self.past), t));
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
                }
            }
            match feed.recv_timeout(Duration::from_millis(50)) {
                Ok(band) if self.replay.is_none() => self.receive(&band),
                Ok(_) | Err(RecvTimeoutError::Timeout) => self.play_past(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Plays the part of the past that is due.
    fn play_past(&mut self) {
        let Some(replay) = &mut self.replay else {
            return;
        };
        let settings = Settings {
            frequency: self.to.frequency + self.to.shift,
            mode: self.to.mode,
            squelch_db: self.to.squelch_db,
            processing: self.to.processing,
            ..Settings::default()
        };
        let out = &mut self.out;
        let goes_on = replay.play_shared(&self.past, &settings, |sound| {
            for sample in sound {
                let _ = out.push(sample.clamp(-1.0, 1.0));
            }
        });
        let mut state = lock(&self.state);
        let heard = replay.strength();
        state.received = heard.is_some();
        (state.level_db, state.open) = heard.unwrap_or((-150.0, false));
        state.ago = goes_on.then(|| replay.position().elapsed());
        if !goes_on {
            self.replay = None;
        }
    }

    fn record(&mut self, how: Option<Recording>) {
        self.replay = None;
        if let Some(tape) = &mut self.tape {
            tape.end();
        }
        self.records.store(how.is_some(), Relaxed);
        self.tape = how.map(SoundTape::new);
        let mut state = lock(&self.state);
        (state.file, state.files, state.problem) = (None, 0, None);
    }

    /// What follows belongs into another file.
    fn split(&mut self) {
        if let Some(tape) = &mut self.tape {
            tape.end();
        }
    }

    fn receive(&mut self, cut: &Cut) {
        let band = &cut.band;
        let to = &self.to;
        let received = is_received(to.frequency + to.shift, band.center, band.width, to.mode);
        let mut sound = Vec::new();
        let mut heard = None;
        if received {
            let offset = to.frequency + to.shift - band.center;
            let slicer = cut.slicer.as_ref();
            let slice = slicer.and_then(|s| Some((s, s.choose(offset, to.mode, self.slice)?)));
            self.slice = slice.map(|(_, (slice, _))| slice);
            let (samples, middle, rate) = match slice {
                Some((s, (slice, middle))) => (cut.slice(s, slice), middle, CHANNEL_RATE),
                None => (band.samples.as_slice(), 0.0, band.rate),
            };
            let fits =
                |(made, demod): &(u32, Demodulator)| *made == rate && demod.mode() == to.mode;
            let mut demod = match self.demod.take().filter(fits) {
                Some((_, demod)) => demod,
                None => Demodulator::new(rate, to.mode),
            };
            demod.set_offset(offset - middle);
            demod.set_squelch(to.squelch_db);
            demod.set_processing(to.processing);
            demod.process(samples, &mut sound);
            if band.settling {
                sound.fill(0.0);
            }
            heard = Some(demod.state());
            self.demod = Some((rate, demod));
        }
        for sample in &sound {
            // Full means that nobody listens.
            let _ = self.out.push(sample.clamp(-1.0, 1.0));
        }
        let mut problem = None;
        if let Some(tape) = &mut self.tape {
            let used = heard
                .filter(|_| !band.settling)
                .map(|h| (h.level_db, h.open));
            if let Err(e) = tape.take(&sound, used, &self.to) {
                problem = Some(e.to_string());
                self.tape = None;
                self.records.store(false, Relaxed);
            }
        }
        let mut state = lock(&self.state);
        (state.received, state.ago) = (received, None);
        (state.level_db, state.open) = heard.map_or((-150.0, false), |h| (h.level_db, h.open));
        if let Some(tape) = &self.tape {
            state.file = tape.file.as_ref().map(Recorder::state);
            state.files = tape.files;
        }
        if problem.is_some() {
            (state.file, state.problem) = (None, problem);
        }
    }
}

/// Finds out by itself how strong the noise is, for a channel without a squelch.
#[derive(Default)]
struct Noise(Option<f32>);

impl Noise {
    /// Whether there is more than noise.
    fn hears(&mut self, level_db: f32, seconds: f32) -> bool {
        let floor = self.0.get_or_insert(level_db);
        // Down at once, up only slowly, so that a long transmission does not count as noise soon.
        *floor = match level_db < *floor {
            true => *floor + (level_db - *floor) * (seconds * 5.0).min(1.0),
            false => (*floor + seconds * 0.02).min(level_db),
        };
        level_db > *floor + ABOVE
    }
}

/// Writes the sound of a channel into files. One that is dropped ends its file too.
pub struct SoundTape {
    how: Recording,
    file: Option<Recorder>,
    ending: Vec<Recorder>,
    files: u64,
    noise: Noise,
    /// The last moments before a signal.
    early: VecDeque<i16>,
    /// Samples without a signal at the end of the file.
    quiet: usize,
}

impl SoundTape {
    pub fn new(how: Recording) -> Self {
        Self {
            how,
            file: None,
            ending: Vec::new(),
            files: 0,
            noise: Noise::default(),
            early: VecDeque::new(),
            quiet: 0,
        }
    }

    /// What follows belongs into another file.
    pub fn end(&mut self) {
        if let Some(mut file) = self.file.take() {
            file.end();
            self.ending.push(file);
            self.files += 1;
        }
        self.quiet = 0;
    }

    fn begin(&mut self, to: &Listening) -> io::Result<()> {
        let early: Vec<i16> = self.early.drain(..).collect();
        let before = Duration::from_secs_f64(early.len() as f64 / f64::from(AUDIO_RATE));
        let name = format!(
            "{}_{}Hz_{}{}",
            file::time_stamp(SystemTime::now() - before),
            to.frequency.round(),
            to.mode.label(),
            file::label(&self.how.label)
        );
        self.file = Some(Recorder::start(
            &self.how.folder,
            &name,
            self.how.format,
            1,
            AUDIO_RATE,
            Box::new(std::iter::once(early)),
        )?);
        Ok(())
    }

    /// The file that grows now, and how many are complete.
    pub fn made(&self) -> (Option<Recorded>, u64) {
        (self.file.as_ref().map(Recorder::state), self.files)
    }

    /// Sound at 48 kHz. `used` is the level and whether the squelch is open, or nothing while the channel is not received.
    pub fn take(
        &mut self,
        sound: &[f32],
        used: Option<(f32, bool)>,
        to: &Listening,
    ) -> io::Result<()> {
        for mut file in std::mem::take(&mut self.ending) {
            match file.end() {
                true => file.finish()?,
                false => self.ending.push(file),
            }
        }
        let block: Vec<i16> = sound.iter().map(|x| value(*x)).collect();
        if self.how.only_signals {
            let seconds = block.len() as f32 / AUDIO_RATE as f32;
            let is_used = match (used, to.squelch_db) {
                (None, _) => false,
                (Some((_, open)), Some(_)) => open,
                (Some((level, _)), None) => self.noise.hears(level, seconds),
            };
            self.quiet = if is_used { 0 } else { self.quiet + block.len() };
            if self.file.is_none() && !is_used {
                self.early.extend(block);
                let old = self.early.len().saturating_sub(LEAD);
                self.early.drain(..old);
                return Ok(());
            }
            if self.quiet as f64 > PAUSE.as_secs_f64() * f64::from(AUDIO_RATE) {
                self.end();
                return Ok(());
            }
        }
        if block.is_empty() {
            return Ok(());
        }
        if self.file.is_none() {
            self.begin(to)?;
        }
        match &mut self.file {
            Some(file) => file.push(block),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_middle_is_found_for_several_channels() {
        let all = [
            (145.5e6, Mode::Nfm),
            (145.8e6, Mode::Nfm),
            (144.3e6, Mode::Usb),
        ];
        let center = center_for(&all, 2.4e6).unwrap();
        assert!(all.iter().all(|c| is_received(c.0, center, 2.4e6, c.1)));
        assert!(all.iter().all(|c| (c.0 - center).abs() > 30e3));
        assert_eq!(center_for(&all, 960e3), None);
        let one = center_for(&all[..1], 960e3).unwrap();
        assert!((30e3..60e3).contains(&(one - 145.5e6).abs()), "{one}");
        // Some receivers send no more than one station.
        assert!(center_for(&all[..1], 48e3).is_some());
    }

    #[test]
    fn noise_is_told_from_a_signal() {
        let mut noise = Noise::default();
        // For so many seconds.
        let mut hears = |level, seconds| {
            let steps = 0..seconds * 50;
            steps.map(|_| noise.hears(level, 0.02)).last() == Some(true)
        };
        assert!(!hears(-60.0, 1) && !hears(-95.0, 3));
        assert!(hears(-70.0, 1));
        assert!(hears(-70.0, 300), "five minutes later it still is one");
        assert!(!hears(-94.0, 1));
    }
}
