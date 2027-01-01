// SPDX-License-Identifier: MPL-2.0

//! Runs a receiver: connection, tuning, demodulation, spectrum and audio.
//!
//! One [`Engine`] is one radio. Several can run at the same time, each with its own receiver, frequency and settings;
//! they share nothing but the [`AudioOutput`], which plays them together.
//!
//! An interface sends commands through [`Engine`] and reads [`Status`] and the spectrum whenever it draws.

mod audio;
pub mod cable;
mod channels;
mod closeup;
mod digital;
mod examine;
mod facts;
mod file;
mod history;
mod morse_reader;
mod ogg;
mod outline;
mod pace;
mod pictures;
mod play;
#[cfg(test)]
mod recording_tests;
mod remote;
mod sample;
pub mod scan;
mod slots;
mod small;
pub mod sound_card;
mod sound_pictures;
mod stretch;
mod telegraph;
mod transmit;
mod transponder;
mod weather;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{
    Receiver as MpscReceiver, RecvTimeoutError, Sender, SyncSender, TrySendError, channel,
    sync_channel,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

pub use audio::{
    AudioOutput, AudioReceiver, Delay, Device as SoundDevice, Ear, Microphone, Note, OutputState,
    Over, OverState, Playback, Recording, Side, Sound, Voice, Wish, microphones, plug_in, speakers,
    unplug, use_no_devices,
};
use channels::Channels;
pub use channels::{
    Channel, ChannelState, Listening, Recording as ChannelRecording, SoundTape, Tap, center_for,
};
pub use closeup::CLOSE_ROW;
pub use digital::{Again, Announced, Digital, DigitalReading, HeardPacket, Work as DigitalWork};
use digital::{Found, Readers};
use examine::Examiner;
pub use examine::{Examination, Examined, Progress};
pub use facts::{Facts, iso, read_facts, time_of, write_facts};
use file::{Early, Place, Recorder};
pub use file::{Format, Making, Recorded};
use history::{Block, History, Past, Replay, value};
pub use morse_reader::{MORSE_WIDTH, MorseReader};
pub use outline::Outline;
use pace::Pace;
pub use perfect_sdr_dsp::beacon::Frame as BeaconFrame;
pub use perfect_sdr_dsp::digital::{
    Mode as DigitalMode, ROWS as DIGITAL_ROWS, Station as DigitalStation, Tuning as DigitalTuning,
};
pub use perfect_sdr_dsp::ft8;
pub use perfect_sdr_dsp::identify::{Finding, Guess, Kind as SignalKind, LEAST_SNR};
pub use perfect_sdr_dsp::lrpt::{
    Channel as WeatherChannel, Drawn, Picture as WeatherPicture, State as WeatherState,
    View as WeatherView, WIDTH as WEATHER_WIDTH, make as made_up_weather,
};
pub use perfect_sdr_dsp::morse::{Reading as MorseReading, Style as MorseStyle};
pub use perfect_sdr_dsp::packet::{
    Kind as PacketKind, Report as PacketReport, Way as PacketWay, symbol_name,
};
use perfect_sdr_dsp::qo100::Heard;
pub use perfect_sdr_dsp::qo100::{Lock as BeaconLock, Report as TransponderReport};
pub use perfect_sdr_dsp::sstv::{ByHand, Mode as PictureMode, Past as PicturePast, Picture};
pub use perfect_sdr_dsp::wspr;
use perfect_sdr_dsp::{AUDIO_RATE, CHANNEL_RATE, Complex32, Demodulator, OffsetFilter, Spectrum};
pub use perfect_sdr_dsp::{Agc, Mode, Notch, Processing, Window};
pub use perfect_sdr_remote::{
    Found as FoundStation, Knock, Knocking, Move, PATIENCE as KNOCK_PATIENCE, Quality, RadioName,
    Rotator, Share, divide, find as find_stations, is_address as is_remote, knock, with_radio,
};
pub use perfect_sdr_source::devices as usb;
pub use perfect_sdr_source::file::{SHORTEST_LOOP, Tape, address as file_address};
pub use perfect_sdr_source::iq;
pub use perfect_sdr_source::pluto;
pub use perfect_sdr_source::scope;
pub use perfect_sdr_source::send::{SendInfo, Transmitter};
pub use perfect_sdr_source::shift;
use perfect_sdr_source::{Control, Reach, SampleStream};
pub use perfect_sdr_source::{DIRECT_BELOW, Gain, Rate, ReceiverInfo};
pub use perfect_sdr_source::{
    WEB_PAGE, belongs_to_others, full_address, kiwi, scheme, spyserver, station as remote_address,
};
pub use pictures::ReceivedPicture;
use pictures::{Order, Television};
pub use play::{Band, band_in, has_two_channels, play, seconds_of};
pub use remote::{Access, Carries, OtherWay, StationInfo};
pub use sample::{SAMPLE_FREQUENCY, SAMPLE_NAME, sample_recording};
use slots::{Rows, SLOT_DRIFT, Slots};
pub use slots::{SLOT_ROW, Slot, SlotChannel, SlotReader};
pub use sound_pictures::{FoundPicture, PictureSearch, SearchEnd, Step as SearchStep, pictures_in};
use telegraph::Telegraph;
pub use transmit::{Aerial, Message, SendPlan, SendState, SoundFeed, Transmission, Way};
use transponder::{Lookout, Reception};
use weather::Watch;
pub use weather::{Weather, WeatherReading};

/// Sample rates that both the RTL2832U can produce exactly and the filters can divide evenly.
pub const SAMPLE_RATES: [u32; 3] = [960_000, 1_920_000, 2_400_000];

/// Lowest and highest frequency in Hz of all supported receivers, also behind a converter. One of them may reach less, see [`ReceiverInfo`].
pub const RANGE: (f64, f64) = (0.1e6, 25e9);

/// Of a receiver that belongs to somebody else, a higher rate is only used when it was chosen by hand. The network of its
/// owner has to carry it.
const MODEST_RATE: u32 = 1_000_000;

/// Keeps the middle of a band in [`RANGE`] and its lower edge above zero, below which there is only a mirror image.
pub fn possible_center(hz: f64, sample_rate: f64) -> f64 {
    hz.round().clamp((sample_rate / 2.0).max(RANGE.0), RANGE.1)
}

/// Whether this frequency can be heard while the band around `center` is received. If not, tuning to it moves the band.
pub fn is_received(hz: f64, center: f64, sample_rate: f64, mode: Mode) -> bool {
    // Receivers have another way in for shortwave, so the band should not lie on the other side of the limit.
    let shortwave = |hz: f64| hz < DIRECT_BELOW as f64;
    (hz - center).abs() <= sample_rate * 0.46 - mode.bandwidth() / 2.0
        && shortwave(hz) == shortwave(center)
}

/// Even the cheapest sticks are not further off, in millionths.
pub const MAX_CORRECTION: f64 = 200.0;

/// Usual number of levels in a [`SpectrumFrame`].
pub const SPECTRUM_BINS: usize = 4096;
const SPECTRUM_FPS: f32 = 25.0;
/// Parts of the spectrum of the sound, half of them for tones below 0 Hz, which are thrown away.
const HEARD_BINS: usize = 2048;
/// Distance between two entries of [`Engine::heard`] in Hz.
pub const HEARD_STEP: f32 = AUDIO_RATE as f32 / HEARD_BINS as f32;

/// Spectrum frames kept for an interface that is slow to fetch them.
const SPECTRUM_QUEUE: usize = 50;
/// After tuning, this much old signal is still on its way from the receiver.
const SETTLE_TIME: Duration = Duration::from_millis(150);

/// Below this part of the expected samples a connection counts as slow.
const SLOW: f32 = 0.6;
/// Some networks carry one connection at full speed and the next one at a fraction of it, for as long as it lasts.
/// A slow connection is therefore replaced, but only this often in a row.
const FRESH_STARTS: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Connection {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    /// Lost or refused; the next attempt follows by itself.
    Retrying(String),
    /// Lost or refused, and it stays that way, see [`Engine::set_reconnect`].
    Lost(String),
}

/// The newest sound that is kept to draw its curve, a tenth of a second.
const WAVE: usize = AUDIO_RATE as usize / 10;

/// Where SSTV pictures are looked for if it is not what is heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureChannel {
    /// In Hz.
    pub frequency: f64,
    pub mode: Mode,
    pub processing: Processing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Received frequency in Hz.
    pub frequency: f64,
    /// Middle of the received band in Hz.
    pub center: f64,
    pub sample_rate: u32,
    /// How much of the band around the center is received well, if that is less than the sample rate.
    pub width: Option<u32>,
    pub mode: Mode,
    pub gain: Gain,
    /// How much too fast the clock of the receiver runs, in millionths, up to [`MAX_CORRECTION`] either way.
    pub correction_ppm: f64,
    pub squelch_db: Option<f32>,
    pub processing: Processing,
    /// 0 to 1.
    pub volume: f32,
    /// Levels in a [`SpectrumFrame`], a power of two. More separate close signals better, but follow slower.
    pub bins: usize,
    pub window: Window,
}

impl Default for Settings {
    fn default() -> Self {
        let mut settings = Self {
            frequency: 0.0,
            center: 0.0,
            sample_rate: SAMPLE_RATES[0],
            width: None,
            mode: Mode::Wfm,
            gain: Gain::Auto,
            correction_ppm: 0.0,
            squelch_db: None,
            processing: Processing::default(),
            volume: 0.5,
            bins: SPECTRUM_BINS,
            window: Window::default(),
        };
        settings.tune(100_000_000.0);
        settings
    }
}

impl Settings {
    /// Width of the received band in Hz.
    pub fn received(&self) -> f64 {
        let whole = f64::from(self.sample_rate);
        self.width.map_or(whole, |w| f64::from(w).min(whole))
    }

    /// How far from the center this mode can be received.
    fn reach(&self) -> f64 {
        (self.received() * 0.46 - self.mode.bandwidth() / 2.0).max(0.0)
    }

    /// Whether a channel this far from the center is received. Of the sound of a transceiver and of a KiwiSDR even the
    /// edge counts, because there is no more.
    fn has_channel(&self, offset: f64) -> bool {
        const NARROW: f64 = 16_000.0;
        let reach = match self.received() <= NARROW {
            true => self.received() / 2.0,
            false => self.reach(),
        };
        offset.abs() <= reach
    }

    /// What the receiver is told, so that with its own idea of a hertz it ends up at the center.
    fn tuner(&self) -> u64 {
        let hz = (self.center / (1.0 + self.correction_ppm / 1e6)).round();
        let limit = DIRECT_BELOW as f64;
        // The correction must not lead to the other way in, see `DIRECT_BELOW`.
        let hz = match self.center < limit {
            true => hz.min(limit - 1.0),
            false => hz.max(limit),
        };
        hz as u64
    }

    /// Changes the frequency and moves the band only if the channel would not fit into it.
    fn tune(&mut self, frequency: f64) {
        self.frequency = frequency.round().clamp(RANGE.0, RANGE.1);
        let rate = self.received();
        if !is_received(self.frequency, self.center, rate, self.mode) {
            // Not in the middle, where the receiver has a spike of its own.
            // On the side that keeps more of the old band.
            let side = if self.frequency > self.center {
                -0.25
            } else {
                0.25
            };
            self.center = self.frequency + rate * side;
            if !is_received(self.frequency, self.center, rate, self.mode) {
                self.center = self.frequency - rate * side;
            }
            // Some receivers send no more than one station.
            if self.reach() < rate * 0.25 {
                self.center = self.frequency;
            }
        }
        // Also when the band has become wider.
        self.center = possible_center(self.center, self.sample_rate as f64);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub connection: Connection,
    pub receiver: Option<ReceiverInfo>,
    pub settings: Settings,
    /// Strength of the received channel in dB relative to full scale.
    pub level_db: f32,
    pub squelch_open: bool,
    /// Blocks of samples thrown away because this computer was too slow.
    pub dropped: u64,
    /// Part of the expected samples that arrived lately; 1 is normal. Well below 1 the network is too slow:
    /// the sound breaks up and the picture lags behind the tuning.
    pub delivery: f32,
    /// The sound that is being recorded.
    pub sound_file: Option<Recorded>,
    /// The raw signal that is being recorded.
    pub signal_file: Option<Recorded>,
    /// The oldest and the newest moment that [`Engine::rewind`] can go to.
    pub kept: Option<(Instant, Instant)>,
    /// When what is heard now was received, if it is not the present.
    pub past: Option<Instant>,
    /// The last [`Engine::mark`] before which everything is done.
    pub mark: u64,
    /// How often frequency or mode were changed at a remote station and not by this engine.
    pub turned: u64,
    /// What a remote station says about itself, and with whom its radio is shared.
    pub station: Option<StationInfo>,
}

/// One line of the waterfall.
#[derive(Clone, Debug)]
pub struct SpectrumFrame {
    pub center: f64,
    /// Width of the received band in Hz, which can be less than the sample rate of the radio.
    pub sample_rate: u32,
    /// Level of each bin in dB, lowest frequency first.
    pub levels: Vec<f32>,
}

impl SpectrumFrame {
    /// Keeps the middle part of this width. Some receivers send less than the sample rate has room for, and the empty
    /// rest would be taken for very low noise.
    fn narrow(&mut self, width: f64) {
        let (rate, count) = (f64::from(self.sample_rate), self.levels.len());
        // The same number on both sides, so that the center stays in the middle.
        let cut = ((1.0 - width / rate) / 2.0 * count as f64).round().max(0.0) as usize;
        if cut == 0 || cut * 2 >= count {
            return;
        }
        self.levels.truncate(count - cut);
        self.levels.drain(..cut);
        self.sample_rate = (rate * self.levels.len() as f64 / count as f64).round() as u32;
    }
}

/// Compares the samples that arrive with the sample rate.
struct Delivery {
    since: Instant,
    samples: u64,
}

impl Delivery {
    const PERIOD: Duration = Duration::from_secs(1);

    fn new() -> Self {
        Self {
            since: Instant::now(),
            samples: 0,
        }
    }

    /// Returns the arrived part once per period.
    fn update(&mut self, samples: usize, rate: u32) -> Option<f32> {
        self.samples += samples as u64;
        let elapsed = self.since.elapsed();
        if elapsed < Self::PERIOD {
            return None;
        }
        let part = self.samples as f64 / (rate as f64 * elapsed.as_secs_f64());
        *self = Self::new();
        Some(part as f32)
    }
}

enum Command {
    Connect(String),
    Disconnect,
    Frequency(f64),
    Center(f64),
    SampleRate(u32, bool),
    Mode(Mode),
    Gain(Gain),
    Correction(f64),
    Reconnect(bool),
    Squelch(Option<f32>),
    Volume(f32),
    Analysis(usize, Window),
    Processing(Processing),
    RecordSound(Option<(PathBuf, Making)>),
    RecordSignal(Option<(PathBuf, Making)>),
    RecordPause(bool),
    RecordLabel(String),
    PictureMode(Option<PictureMode>),
    PictureChannel(Option<PictureChannel>),
    ClearMorse,
    Slots(Option<SlotChannel>),
    Digitals(Vec<(u64, Digital)>),
    ClearDigital(u64),
    ReadAgain(u64, Duration),
    Weather(Option<Weather>),
    Examine(Option<(f64, f64)>),
    History(Duration, Duration),
    Rewind(Option<Instant>),
    Transponder(Option<f64>),
    Access(Access),
    Mark(u64),
    OnlyChannels(bool),
    TakeBand,
    Admit(u64, bool),
    Shutdown,
}

#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    spectra: Mutex<VecDeque<SpectrumFrame>>,
    heard: Mutex<Vec<f32>>,
    wave: Mutex<VecDeque<f32>>,
    /// Millionths of a second that the clock of the computer is slow.
    slow: AtomicI64,
    record_error: Mutex<Option<String>>,
    pictures: Arc<pictures::Shared>,
    morse: Arc<Mutex<MorseReading>>,
    lately: Arc<Mutex<telegraph::Lately>>,
    slots: Arc<Mutex<VecDeque<Slot>>>,
    slot_rows: Mutex<VecDeque<SpectrumFrame>>,
    digital: Arc<Found>,
    digital_plans: Mutex<Plans>,
    weather: Arc<weather::Shared>,
    weather_plan: Mutex<Option<Weather>>,
    transponder: Arc<Mutex<Option<TransponderReport>>>,
    examination: Arc<examine::Shared>,
    tape: Mutex<Option<Tape>>,
    aerial: Mutex<Option<Aerial>>,
    controls: Mutex<remote::Controls>,
    channels: Channels,
    mast: Mutex<remote::Mast>,
}

/// What is to be read, as [`Engine::set_digital`] and [`Engine::set_digitals`] said last.
#[derive(Default)]
struct Plans {
    one: Option<Digital>,
    many: Vec<(u64, Digital)>,
}

impl Plans {
    fn all(&self) -> Vec<(u64, Digital)> {
        let has_own = self.many.iter().any(|p| p.0 == 0);
        let one = self.one.filter(|_| !has_own).map(|plan| (0, plan));
        one.into_iter().chain(self.many.iter().copied()).collect()
    }
}

/// Handle to a running engine. Dropping it closes the connection and stops the threads.
pub struct Engine {
    commands: Sender<Command>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// Starts an engine without a connection. Give the audio to an [`AudioOutput`].
    pub fn start(settings: Settings) -> (Self, AudioReceiver) {
        let (commands, inbox) = channel();
        let (audio, audio_receiver) = rtrb::RingBuffer::new(audio::ROOM);
        let shared = Arc::new(Shared::default());
        lock(&shared.status).settings = settings.clone();
        let worker = Worker {
            demod: demodulator(&settings),
            offset: OffsetFilter::new(settings.sample_rate),
            spectrum: spectrum(&settings),
            heard: Spectrum::new(AUDIO_RATE, HEARD_BINS, 12.0, Window::Hann),
            settings,
            listens: true,
            mark: 0,
            shared: shared.clone(),
            audio,
            samples_audio: Vec::new(),
            unheard: Vec::new(),
            session: None,
            reconnect: Arc::new(AtomicBool::new(true)),
            access: Arc::default(),
            fixed: None,
            rates: Vec::new(),
            is_shared: false,
            reach: None,
            settle_until: Instant::now(),
            delivery: Delivery::new(),
            has_gap: false,
            fresh_starts: FRESH_STARTS,
            wanted: (0, false),
            pace: Pace::new(),
            sound_file: None,
            signal_file: None,
            signal_folder: None,
            record_paused: false,
            only_open: false,
            signal_from: None,
            label: String::new(),
            ending: Vec::new(),
            history: History::default(),
            lead: Duration::ZERO,
            replay: None,
            television: Television::start(shared.pictures.clone()),
            telegraph: Telegraph::start(shared.morse.clone(), shared.lately.clone()),
            slots: None,
            slot_rows: Rows::new(),
            digital: Readers::new(shared.digital.clone()),
            weather: None,
            picture_mode: None,
            picture_channel: None,
            picture_demod: None,
            beacon: None,
            lookout: None,
            examiner: None,
        };
        let thread = std::thread::Builder::new()
            .name("sdr-dsp".into())
            .spawn(move || worker.run(inbox))
            .expect("thread");
        (
            Self {
                commands,
                shared,
                thread: Some(thread),
            },
            audio_receiver,
        )
    }

    /// Connects to `usb`, `usb:SERIAL`, an `rtl_tcp` server, a `station://` or the `file:PATH` of a recording and keeps trying until [`Engine::disconnect`].
    pub fn connect(&self, address: &str) {
        self.send(Command::Connect(address.to_string()));
    }

    pub fn disconnect(&self) {
        self.send(Command::Disconnect);
    }

    /// Asks a remote station that this device may move the band, which somebody else has done so far.
    pub fn take_band(&self) {
        self.send(Command::TakeBand);
    }

    /// For the owner of a remote station: lets the new device in that waits with this number, or sends it away. See
    /// [`StationInfo::knocks`].
    pub fn admit(&self, id: u64, allowed: bool) {
        self.send(Command::Admit(id, allowed));
    }

    /// What a remote station has said about the controls of its transceiver since the last time, for `Far` of `crates/rig`.
    /// The number is another one after the line was broken, and then everything before is void.
    pub fn take_rig_news(&self) -> (u64, Vec<String>) {
        lock(&self.shared.controls).take_news()
    }

    /// What is wanted of them.
    pub fn say_to_rig(&self, wishes: String) {
        lock(&self.shared.controls).say(wishes);
    }

    /// Receives one more channel beside that of the engine, inside of the band that the engine receives.
    pub fn open_channel(&self, to: Listening) -> Channel {
        self.shared.channels.open(to)
    }

    /// Reads all stations with Morse code in the [`MORSE_WIDTH`] around this frequency, while it lies in the band.
    pub fn read_morse(&self, middle: f64) -> MorseReader {
        MorseReader::start(middle, self.shared.channels.tap().0)
    }

    /// All that is received from now on.
    pub fn tap(&self) -> Tap {
        self.shared.channels.tap()
    }

    /// Whether only the channels are heard. The frequency of the engine then only says which band is received.
    pub fn only_channels(&self, on: bool) {
        self.send(Command::OnlyChannels(on));
    }

    /// Password and amount of data for a remote station. The password counts from the next attempt to connect on.
    pub fn set_access(&self, access: Access) {
        self.send(Command::Access(access));
    }

    /// Notes a number in [`Status::mark`] when everything asked for before is done.
    pub fn mark(&self, number: u64) {
        self.send(Command::Mark(number));
    }

    /// Receives this frequency (Hz) and moves the band if needed.
    pub fn set_frequency(&self, hz: f64) {
        self.send(Command::Frequency(hz));
    }

    /// Moves the band, keeping the received frequency inside it.
    pub fn set_center(&self, hz: f64) {
        self.send(Command::Center(hz));
    }

    /// One of [`SAMPLE_RATES`]; anything else is ignored. With `adapt`, a lower one is used when the network does not
    /// carry it, until the next connection or another choice.
    pub fn set_sample_rate(&self, rate: u32, adapt: bool) {
        self.send(Command::SampleRate(rate, adapt));
    }

    pub fn set_mode(&self, mode: Mode) {
        self.send(Command::Mode(mode));
    }

    pub fn set_gain(&self, gain: Gain) {
        self.send(Command::Gain(gain));
    }

    /// How much too fast the clock of the receiver runs, in millionths (ppm), as other programs count it too.
    pub fn set_correction(&self, ppm: f64) {
        self.send(Command::Correction(ppm));
    }

    /// Whether a connection that is lost or refused is tried again until it works, as it is at first.
    pub fn set_reconnect(&self, on: bool) {
        self.send(Command::Reconnect(on));
    }

    pub fn set_squelch(&self, level_db: Option<f32>) {
        self.send(Command::Squelch(level_db));
    }

    pub fn set_volume(&self, volume: f32) {
        self.send(Command::Volume(volume));
    }

    /// How the spectrum is computed: number of levels (a power of two from 256 to 65536) and window.
    pub fn set_analysis(&self, bins: usize, window: Window) {
        self.send(Command::Analysis(bins, window));
    }

    /// Filter width, gain control and what is done against noise.
    pub fn set_processing(&self, processing: Processing) {
        self.send(Command::Processing(processing));
    }

    /// Records the sound into a new file in this folder until it is called with `None`. The volume does not matter.
    pub fn record_sound(&self, file: Option<(PathBuf, Format)>) {
        let making = |format| Making {
            format,
            ..Default::default()
        };
        self.record_sound_as(file.map(|(folder, format)| (folder, making(format))));
    }

    /// The same with everything that can be chosen, and with what was heard inside of the file.
    pub fn record_sound_as(&self, file: Option<(PathBuf, Making)>) {
        self.send(Command::RecordSound(file));
    }

    /// Of [`Making`] a band only knows when a new file begins, and the facts.
    pub fn record_signal_as(&self, file: Option<(PathBuf, Making)>) {
        self.send(Command::RecordSignal(file));
    }

    /// Leaves out what comes from now on until it is called with `false`. Counts for both kinds, and for those begun
    /// meanwhile.
    pub fn pause_recordings(&self, paused: bool) {
        self.send(Command::RecordPause(paused));
    }

    /// Records everything the radio receives as I and Q into a WAV file in this folder until it is called with `None`.
    /// When the band or its width changes, the recording goes on in another file.
    pub fn record_signal(&self, folder: Option<PathBuf>) {
        self.record_signal_as(folder.map(|folder| (folder, Making::default())));
    }

    /// Keeps this much of the raw signal in memory, up to 4.8 MB per second, and begins every recording `lead` before it
    /// is started. Both are zero at first.
    pub fn set_history(&self, keep: Duration, lead: Duration) {
        self.send(Command::History(keep, lead));
    }

    /// Plays what was received at this moment and goes on from there, with any frequency that lay in the band then.
    /// `None` goes back to the present, as does another band. The spectrum, SSTV and running recordings stay in the
    /// present; a recording started now begins with what is heard.
    pub fn rewind(&self, time: Option<Instant>) {
        self.send(Command::Rewind(time));
    }

    /// How SSTV pictures are sent whose beginning was missed; `None` finds it out. All others say it themselves.
    pub fn set_picture_mode(&self, mode: Option<PictureMode>) {
        self.send(Command::PictureMode(mode));
    }

    /// Looks for pictures on another channel than the one that is heard, `None` on that one. The radio does not move for
    /// it: pictures only come while the channel is in the band it receives.
    pub fn set_picture_channel(&self, channel: Option<PictureChannel>) {
        self.send(Command::PictureChannel(channel));
    }

    /// Follows the beacon in the middle of the narrow band transponder of QO-100 and listens for LEILA's siren on the
    /// received channel. The beacon would arrive at this frequency (Hz) if the converter did not drift.
    pub fn watch_transponder(&self, beacon: Option<f64>) {
        self.send(Command::Transponder(beacon));
    }

    /// What [`Engine::watch_transponder`] has found out, while it runs.
    pub fn transponder(&self) -> Option<TransponderReport> {
        *lock(&self.shared.transponder)
    }

    /// The SSTV picture that is being received, or the last one. They are found in the sound by themselves in
    /// NFM, AM, USB and LSB, no matter how loud it is played.
    pub fn picture(&self) -> Option<ReceivedPicture> {
        self.shared.pictures.now()
    }

    /// The signal of the last ten minutes in which pictures were looked for, to read one of them once more.
    pub fn picture_past(&self) -> PicturePast {
        self.shared.pictures.past()
    }

    /// The pictures that were finished since the last call, oldest first. One comes again when the callsign that is sent
    /// after it was read.
    pub fn take_pictures(&self) -> Vec<ReceivedPicture> {
        self.shared.pictures.take_finished()
    }

    /// The text of the Morse code that is heard in CW, no matter how loud it is played.
    pub fn morse(&self) -> MorseReading {
        lock(&self.shared.morse).clone()
    }

    /// The tones of the last seconds in CW, the oldest first, and how many seconds ago the last one ended. For
    /// [`perfect_sdr_dsp::beacon::listen`].
    pub fn tones(&self) -> (Vec<BeaconFrame>, f64) {
        lock(&self.shared.lately).frames()
    }

    /// Forgets the text of [`Engine::morse`].
    pub fn clear_morse(&self) {
        self.send(Command::ClearMorse);
    }

    /// Reads FT8 or FT4 on this channel, `None` stops it. As for pictures, the radio does not move for it.
    pub fn read_slots(&self, channel: Option<SlotChannel>) {
        self.send(Command::Slots(channel));
    }

    /// What was read since the last call in slots that are complete, oldest first. Empty slots are in it too.
    pub fn take_slots(&self) -> Vec<Slot> {
        lock(&self.shared.slots).drain(..).collect()
    }

    /// The rows for a waterfall of the channel in which slots are read, one for each [`SLOT_ROW`] since the last call.
    pub fn take_slot_rows(&self) -> Vec<SpectrumFrame> {
        lock(&self.shared.slot_rows).drain(..).collect()
    }

    /// The fine waterfall of the 48 kHz around the receiver while something is read there, see [`Engine::set_digitals`].
    /// Each call gives the rows since the last one.
    pub fn take_close_rows(&self) -> Vec<SpectrumFrame> {
        lock(&self.shared.digital.rows).drain(..).collect()
    }

    /// Reads text or packets near the frequency of the receiver, no matter in which mode that is. `None` ends it.
    pub fn set_digital(&self, digital: Option<Digital>) {
        self.plan_digital(|plans| plans.one = digital);
    }

    /// The same with several readers at once, each with an id of its own. A reader whose id is gone ends. Id 0 is the
    /// reader of [`Engine::set_digital`], which goes on if it is not in the list.
    pub fn set_digitals(&self, digitals: &[(u64, Digital)]) {
        self.plan_digital(|plans| {
            if plans.many != digitals {
                plans.many = digitals.to_vec();
            }
        });
    }

    fn plan_digital(&self, change: impl FnOnce(&mut Plans)) {
        // An interface may send the same all the time.
        let mut plans = lock(&self.shared.digital_plans);
        let before = plans.all();
        change(&mut plans);
        let now = plans.all();
        if now != before {
            self.send(Command::Digitals(now));
        }
    }

    /// What [`Engine::set_digital`] has read so far. It stays after the end.
    pub fn digital(&self) -> DigitalReading {
        self.digital_of(0)
    }

    /// What the reader with this id has read so far. It stays after the end until it is cleared.
    pub fn digital_of(&self, id: u64) -> DigitalReading {
        self.shared.digital.reading(id)
    }

    /// Receives the pictures of a weather satellite in the band. `None` ends that.
    pub fn set_weather(&self, weather: Option<Weather>) {
        // An interface may send it all the time.
        let mut sent = lock(&self.shared.weather_plan);
        if *sent != weather {
            *sent = weather;
            self.send(Command::Weather(weather));
        }
    }

    /// The picture that grows now, or the last one.
    pub fn weather(&self) -> WeatherReading {
        self.shared.weather.now()
    }

    /// The pictures whose satellites are gone since the last call, with their numbers.
    pub fn take_weather(&self) -> Vec<(u64, WeatherPicture)> {
        self.shared.weather.take_finished()
    }

    /// Forgets the text and the packets of [`Engine::digital`].
    pub fn clear_digital(&self) {
        self.clear_digital_of(0);
    }

    /// The same for the reader with this id.
    pub fn clear_digital_of(&self, id: u64) {
        self.send(Command::ClearDigital(id));
    }

    /// Reads the last seconds of the signal at which this reader is once more, from what [`Engine::set_history`] keeps.
    /// The answer grows in [`DigitalReading::again`].
    pub fn read_again(&self, id: u64, seconds: f32) {
        let length = Duration::from_secs_f32(seconds.clamp(0.0, 3_600.0));
        self.send(Command::ReadAgain(id, length));
    }

    /// Finds out what kind of signal is between two frequencies in Hz. This takes a few seconds; the answer is in
    /// [`Engine::examination`]. `None` forgets it.
    pub fn examine(&self, part: Option<(f64, f64)>) {
        // At once, so that nobody takes the last answer for the new one.
        self.shared.examination.clear();
        self.send(Command::Examine(part));
    }

    pub fn examination(&self) -> Option<Examination> {
        self.shared.examination.get()
    }

    /// Why a recording could not be made or ended by itself, once.
    pub fn take_record_error(&self) -> Option<String> {
        lock(&self.shared.record_error).take()
    }

    /// A word for the names of the files that are begun from now on, such as what is recorded. Empty for none.
    pub fn label_recordings(&self, label: &str) {
        self.send(Command::RecordLabel(label.to_string()));
    }

    /// The controls of the recording this engine plays, once it does.
    pub fn tape(&self) -> Option<Tape> {
        lock(&self.shared.tape).clone()
    }

    /// The way to send with this radio, while it is connected and if it can. See [`Transmission`].
    pub fn aerial(&self) -> Option<Aerial> {
        lock(&self.shared.aerial).clone()
    }

    pub fn status(&self) -> Status {
        lock(&self.shared.status).clone()
    }

    /// The spectra since the last call, oldest first.
    pub fn take_spectra(&self) -> Vec<SpectrumFrame> {
        lock(&self.shared.spectra).drain(..).collect()
    }

    /// How loud each tone is in what this receiver hears now, before the volume, in dB below the loudest sound there can
    /// be. The entries are [`HEARD_STEP`] Hz apart, beginning with 0 Hz. Empty until something was heard.
    pub fn heard(&self) -> Vec<f32> {
        lock(&self.shared.heard).clone()
    }

    /// The newest tenth of a second of what this receiver hears, before the volume, at [`AUDIO_RATE`]. Empty until
    /// something was heard.
    pub fn wave(&self) -> Vec<f32> {
        lock(&self.shared.wave).iter().copied().collect()
    }

    /// How many seconds the clock of the computer is slow, less than 0 if it is fast. The slots of FT8 and FT4 follow
    /// the corrected time.
    pub fn correct_clock(&self, seconds: f64) {
        self.shared.slow.store((seconds * 1e6) as i64, Relaxed);
    }

    fn send(&self, command: Command) {
        // Fails only if the worker panicked, and then there is nothing left to control.
        let _ = self.commands.send(command);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// When a recording with this past began.
fn started(past: Option<&Past>) -> SystemTime {
    let earlier = past.map_or(Duration::ZERO, Past::length);
    SystemTime::now() - earlier
}

/// Adds what the engine knows about a recording.
fn heard(making: &Making, frequency: f64, mode: &str) -> Making {
    let mut making = making.clone();
    if let Some(facts) = &mut making.facts {
        facts.frequency = Some(frequency);
        facts.mode = mode.into();
    }
    making
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn show_heard(spectrum: &mut Spectrum, shared: &Shared, sound: &[f32]) {
    let sound: Vec<Complex32> = sound.iter().map(|s| Complex32::new(*s, 0.0)).collect();
    spectrum.process(&sound, |levels| {
        // A tone has half of its strength on each side of 0 Hz, a quarter of its power.
        let upper = levels[HEARD_BINS / 2..].iter().map(|level| level + 6.0);
        *lock(&shared.heard) = upper.collect();
    });
    let mut wave = lock(&shared.wave);
    let newest = &sound[sound.len().saturating_sub(WAVE)..];
    let more = (wave.len() + newest.len()).saturating_sub(WAVE);
    wave.drain(..more);
    wave.extend(newest.iter().map(|s| s.re));
}

fn spectrum(settings: &Settings) -> Spectrum {
    Spectrum::new(
        settings.sample_rate,
        settings.bins,
        SPECTRUM_FPS,
        settings.window,
    )
}

fn demodulator(settings: &Settings) -> Demodulator {
    // A transceiver at a remote station is only as wide as its filter. No samples of it come here, only its sound.
    let rate = match settings.sample_rate.is_multiple_of(CHANNEL_RATE) {
        true => settings.sample_rate.max(CHANNEL_RATE),
        false => CHANNEL_RATE,
    };
    let mut demod = Demodulator::new(rate, settings.mode);
    demod.set_offset(settings.frequency - settings.center);
    demod.set_squelch(settings.squelch_db);
    demod.set_processing(settings.processing);
    demod
}

enum Event {
    Connected(ReceiverInfo, Box<dyn Control>),
    Samples(Vec<Complex32>),
    Remote(remote::Heard),
    /// Why, and whether it is tried again.
    Lost(String, bool),
}

/// A connection with its own thread, which reconnects until `stop` is set.
struct Session {
    address: String,
    events: MpscReceiver<Event>,
    stop: Arc<AtomicBool>,
    dropped: Arc<AtomicU64>,
    control: Option<Box<dyn Control>>,
    /// What is said to a remote station.
    talk: Option<remote::Talk>,
}

impl Session {
    fn open(address: String, again: Arc<AtomicBool>, access: Arc<Mutex<Access>>) -> Self {
        let server = address.clone();
        // About a second of samples.
        let (sender, events) = sync_channel(128);
        let stop = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicU64::new(0));
        let (stop2, dropped2) = (stop.clone(), dropped.clone());
        std::thread::Builder::new()
            .name("sdr-receive".into())
            .spawn(move || match is_remote(&server) {
                true => remote::follow(&server, &access, &sender, &stop2, &again),
                false => receive(&server, &sender, &stop2, &again, &dropped2),
            })
            .expect("thread");
        Self {
            address,
            events,
            stop,
            dropped,
            control: None,
            talk: None,
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(control) = &mut self.control {
            control.close();
        }
        if let Some(talk) = &self.talk {
            talk.close();
        }
    }
}

/// After a connection that lasted so long the attempts are counted anew.
const LONG_ENOUGH: Duration = Duration::from_secs(600);

/// How long to wait before each new attempt. What stands on the own network is back soon. A SpyServer or KiwiSDR often belongs to
/// somebody else, who may have limited the time or the places so that others get their turn. Owners complain about
/// programs that never stop trying, so there it ends after a few minutes.
fn waits(address: &str) -> Box<dyn Iterator<Item = Duration>> {
    match belongs_to_others(address) {
        true => Box::new([10, 20, 40, 60, 60].into_iter().map(Duration::from_secs)),
        false => Box::new(std::iter::repeat(Duration::from_secs(2))),
    }
}

fn receive(
    address: &str,
    events: &SyncSender<Event>,
    stop: &AtomicBool,
    again: &AtomicBool,
    dropped: &AtomicU64,
) {
    let mut waits = waits(address);
    while !stop.load(Relaxed) {
        let start = Instant::now();
        let _ears = sound_card::Ears::open(address);
        let error = match perfect_sdr_source::connect(address) {
            Ok(mut receiver) => {
                if events
                    .send(Event::Connected(receiver.info, receiver.control))
                    .is_err()
                {
                    return;
                }
                read_samples(receiver.stream.as_mut(), events, stop, dropped)
            }
            Err(e) => e.to_string(),
        };
        if start.elapsed() > LONG_ENOUGH {
            waits = self::waits(address);
        }
        let wait = waits.next().filter(|_| again.load(Relaxed));
        let again = wait.is_some();
        if stop.load(Relaxed) || events.send(Event::Lost(error, again)).is_err() || !again {
            return;
        }
        for _ in 0..wait.unwrap_or_default().as_millis() / 100 {
            std::thread::sleep(Duration::from_millis(100));
            if stop.load(Relaxed) {
                return;
            }
        }
    }
}

/// Samples are between -1 and 1, or a little more after a filter. The square of what cannot be one.
const TOO_LARGE: f32 = 1e6;

fn read_samples(
    stream: &mut dyn SampleStream,
    events: &SyncSender<Event>,
    stop: &AtomicBool,
    dropped: &AtomicU64,
) -> String {
    loop {
        let mut samples = Vec::new();
        if let Err(e) = stream.read(&mut samples) {
            return e.to_string();
        }
        // Filters would remember a broken one, and there would be no sound any more.
        for x in &mut samples {
            if !(x.norm_sqr() < TOO_LARGE) {
                *x = Complex32::ZERO;
            }
        }
        if stop.load(Relaxed) {
            return String::new();
        }
        match events.try_send(Event::Samples(samples)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                dropped.fetch_add(1, Relaxed);
            }
            Err(TrySendError::Disconnected(_)) => return String::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Sound,
    Signal,
}

struct Worker {
    settings: Settings,
    /// See [`Engine::only_channels`].
    listens: bool,
    /// See [`Engine::mark`].
    mark: u64,
    shared: Arc<Shared>,
    demod: Demodulator,
    offset: OffsetFilter,
    spectrum: Spectrum,
    heard: Spectrum,
    audio: rtrb::Producer<f32>,
    samples_audio: Vec<f32>,
    /// Sound of the channel with pictures, which nobody hears.
    unheard: Vec<f32>,
    session: Option<Session>,
    /// Whether a lost connection is tried again.
    reconnect: Arc<AtomicBool>,
    /// For remote stations.
    access: Arc<Mutex<Access>>,
    /// Center and sample rate of a recording, which has no others.
    fixed: Option<(f64, u32)>,
    /// The sample rates of the receiver, if not all are possible.
    rates: Vec<Rate>,
    /// Whether it belongs to somebody else and serves several people.
    is_shared: bool,
    reach: Option<Reach>,
    settle_until: Instant,
    delivery: Delivery,
    /// Whether samples were left out because the band was changed. They do not count as lost.
    has_gap: bool,
    /// How often a slow connection may still be replaced.
    fresh_starts: u32,
    /// Chosen sample rate, and whether it may be lowered.
    wanted: (u32, bool),
    pace: Pace,
    sound_file: Option<Recorder>,
    signal_file: Option<Recorder>,
    /// Where the raw signal is recorded, also between two files.
    signal_folder: Option<(PathBuf, Making)>,
    /// Nothing is written for a while.
    record_paused: bool,
    /// The recording of the sound leaves out what comes while the squelch is closed.
    only_open: bool,
    /// At the end of the names of new files, with a `_` before it.
    label: String,
    /// Where the next file with the raw signal begins, if it is not the present.
    signal_from: Option<Instant>,
    /// Files that take no more but are not complete yet.
    ending: Vec<(Kind, Recorder)>,
    history: History,
    /// How much earlier recordings begin.
    lead: Duration,
    /// Plays the past instead of the present.
    replay: Option<Replay>,
    television: Television,
    telegraph: Telegraph,
    /// What reads FT8 or FT4, where, and the receiver for it while the channel is in the band.
    slots: Option<(Slots, SlotChannel, Option<Demodulator>)>,
    /// Its waterfall.
    slot_rows: Rows,
    digital: Readers,
    /// Looks for the pictures of weather satellites.
    weather: Option<Watch>,
    picture_mode: Option<PictureMode>,
    /// `None` looks for pictures in what is heard.
    picture_channel: Option<PictureChannel>,
    /// Receives this channel while the radio receives its part of the band.
    picture_demod: Option<Demodulator>,
    /// Where the beacon of QO-100 is expected, and who looks for it.
    beacon: Option<f64>,
    lookout: Option<Lookout>,
    /// Looks at a signal somebody wants to know more about.
    examiner: Option<Examiner>,
}

impl Worker {
    fn run(mut self, commands: MpscReceiver<Command>) {
        loop {
            // Without a session there is little to do but wait for a command.
            let first = if self.session.is_some() {
                None
            } else if self.replay.is_some() || !self.ending.is_empty() {
                commands.recv_timeout(Duration::from_millis(20)).ok()
            } else {
                match commands.recv() {
                    Ok(command) => Some(command),
                    Err(_) => return,
                }
            };
            let mut changed = false;
            for command in first.into_iter().chain(commands.try_iter()) {
                if matches!(command, Command::Shutdown) {
                    return;
                }
                self.command(command);
                changed = true;
            }
            if changed {
                let mut status = lock(&self.shared.status);
                status.settings = self.settings.clone();
                status.mark = self.mark;
            }
            self.play_past();
            self.complete_files();
            let Some(session) = &self.session else {
                continue;
            };
            match session.events.recv_timeout(Duration::from_millis(20)) {
                Ok(event) => self.event(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.session = None,
            }
        }
    }

    fn command(&mut self, command: Command) {
        let talk = self.session.as_mut().and_then(|s| s.talk.as_mut());
        if talk.is_some_and(|t| t.is_repeated(&command)) {
            return;
        }
        let changes_rate = matches!(command, Command::SampleRate(..));
        let aerial = changes_rate.then(|| lock(&self.shared.aerial).clone());
        let aerial = aerial.flatten();
        let _held = aerial.as_ref().map(Aerial::hold);
        // What is asked for belongs to the band as it is now.
        self.follow_reach();
        let before = self.settings.clone();
        let (frequency, mode) = self.watched();
        match command {
            Command::Connect(address) => {
                self.fresh_starts = FRESH_STARTS;
                self.pace = Pace::new();
                (self.rates, self.is_shared) = (Vec::new(), false);
                if self.wanted.0 != 0 {
                    self.use_wanted_rate();
                }
                self.open(address);
            }
            Command::Disconnect => {
                self.television.give(Order::End);
                self.telegraph.give(telegraph::Order::End);
                self.digital.end();
                if let Some(weather) = &self.weather {
                    weather.end();
                }
                self.examiner = None;
                self.session = None;
                self.replay = None;
                *lock(&self.shared.tape) = None;
                self.set_connection(Connection::Disconnected);
            }
            Command::Frequency(hz) => self.settings.tune(hz),
            // The dial of a transceiver decides about it.
            Command::Center(_) if self.reach.is_some_and(|r| r.width.is_some()) => {}
            Command::Center(hz) => {
                self.settings.center = possible_center(hz, self.settings.sample_rate as f64);
                let reach = self.settings.reach();
                let center = self.settings.center;
                self.settings.frequency = self
                    .settings
                    .frequency
                    .clamp(center - reach, center + reach);
            }
            Command::SampleRate(rate, adapt) => {
                if SAMPLE_RATES.contains(&rate) && self.wanted != (rate, adapt) {
                    self.wanted = (rate, adapt);
                    self.pace = Pace::new();
                    self.use_wanted_rate();
                }
            }
            Command::Mode(mode) => {
                self.settings.mode = mode;
                self.settings.tune(self.settings.frequency);
            }
            Command::Gain(gain) => self.settings.gain = gain,
            Command::Correction(ppm) => {
                self.settings.correction_ppm = ppm.clamp(-MAX_CORRECTION, MAX_CORRECTION);
            }
            Command::Reconnect(on) => self.reconnect.store(on, Relaxed),
            Command::Squelch(level) => self.settings.squelch_db = level,
            Command::Volume(volume) => self.settings.volume = volume.clamp(0.0, 1.0),
            Command::Analysis(bins, window)
                if bins.is_power_of_two() && (256..=65536).contains(&bins) =>
            {
                (self.settings.bins, self.settings.window) = (bins, window)
            }
            Command::Analysis(..) => {}
            Command::Processing(processing) => self.settings.processing = processing,
            Command::RecordSound(None) => {
                let file = self.sound_file.take();
                self.finish(Kind::Sound, file);
            }
            Command::RecordPause(paused) => {
                self.record_paused = paused;
                let files = [&mut self.sound_file, &mut self.signal_file];
                files.into_iter().flatten().for_each(|f| f.pause(paused));
                self.show_files();
            }
            Command::RecordSound(Some((folder, making))) => {
                let file = self.sound_file.take();
                self.finish(Kind::Sound, file);
                let past = self.recording_start().map(|t| self.history.since(t));
                let (frequency, mode) = (self.settings.frequency, self.settings.mode.label());
                let place = Place {
                    folder,
                    name: format!("_{frequency}Hz_{mode}{}", self.label),
                    begin: started(past.as_ref()),
                };
                let making = heard(&making, frequency, mode);
                let settings = self.settings.clone();
                let past: Early = match past {
                    Some(past) => Box::new(past.sound(settings)),
                    None => Box::new(std::iter::empty()),
                };
                self.only_open = making.only_open;
                match Recorder::make(place, making, (1, AUDIO_RATE), past) {
                    Ok(mut file) => {
                        file.pause(self.record_paused);
                        self.sound_file = Some(file);
                    }
                    Err(e) => self.record_failed(&e),
                }
                self.show_files();
            }
            Command::RecordSignal(wish) => {
                let file = self.signal_file.take();
                self.finish(Kind::Signal, file);
                self.signal_from = wish.as_ref().and_then(|_| self.recording_start());
                self.signal_folder = wish;
            }
            Command::RecordLabel(label) => {
                self.label = file::label(&label);
            }
            Command::History(keep, lead) => {
                self.lead = lead;
                self.history.set_length(keep.max(lead));
                lock(&self.shared.channels.past).set_length(keep.max(lead));
                self.show_past();
            }
            Command::Rewind(time) => {
                self.replay = time.and_then(|t| Replay::start(&self.history, t));
                self.show_past();
            }
            Command::PictureMode(mode) => {
                // An interface may send it all the time.
                if self.picture_mode != mode {
                    self.picture_mode = mode;
                    self.television.give(Order::Mode(mode));
                }
            }
            Command::PictureChannel(channel) => self.picture_channel = channel,
            Command::ClearMorse => self.telegraph.give(telegraph::Order::Clear),
            Command::Slots(channel) => self.use_slots(channel),
            Command::Digitals(plans) => self.digital.set(&plans),
            Command::ClearDigital(id) => self.digital.clear(id),
            Command::ReadAgain(id, length) => {
                let now = Instant::now();
                let past = self.history.since(now.checked_sub(length).unwrap_or(now));
                self.digital.read_again(id, past, self.settings.frequency);
            }
            Command::Weather(None) => self.weather = None,
            Command::Weather(Some(plan)) => match &mut self.weather {
                Some(weather) => weather.set(plan),
                None => self.weather = Some(Watch::start(plan, self.shared.weather.clone())),
            },
            Command::Transponder(beacon) => self.beacon = beacon,
            Command::Examine(part) => {
                let (shared, settings) = (&self.shared.examination, &self.settings);
                self.examiner = part.and_then(|p| Examiner::start(shared.clone(), settings, p));
            }
            Command::Access(access) => {
                *lock(&self.access) = access;
            }
            Command::Mark(number) => self.mark = number,
            Command::TakeBand => self.take_band(),
            Command::Admit(id, allowed) => self.admit(id, allowed),
            Command::OnlyChannels(on) => {
                self.listens = !on;
                self.demod = demodulator(&self.settings);
            }
            Command::Shutdown => {}
        }
        self.stay_in_the_recording();
        self.stay_in_reach();
        if self.settings.center != before.center && self.replay.take().is_some() {
            self.show_past();
        }
        self.apply(&before);
        self.look_out();
        if self.session.as_ref().is_some_and(|s| is_remote(&s.address)) {
            if !self.has_the_band() {
                self.leave_out_the_signal();
            }
            self.ask_station();
        }
        // A little further is still the same station, for example a satellite that moves.
        let now = self.watched();
        if now.1 != mode || (now.0 - frequency).abs() > 3e3 {
            self.television.give(Order::End);
        }
        if before.mode == Mode::Cw && self.settings.mode != Mode::Cw {
            self.telegraph.give(telegraph::Order::End);
        }
    }

    /// Frequency and mode of the channel in which pictures are looked for.
    fn watched(&self) -> (f64, Mode) {
        self.picture_channel
            .map_or((self.settings.frequency, self.settings.mode), |c| {
                (c.frequency, c.mode)
            })
    }

    /// Brings the receiver for pictures on another channel up to date.
    fn tune_pictures(&mut self, rate_changed: bool) {
        let was_there = self.picture_demod.is_some();
        let old = self.picture_demod.take().filter(|_| !rate_changed);
        let Some(channel) = self.picture_channel else {
            return;
        };
        let settings = Settings {
            frequency: channel.frequency,
            mode: channel.mode,
            processing: channel.processing,
            squelch_db: None,
            ..self.settings.clone()
        };
        let offset = settings.frequency - settings.center;
        if !settings.has_channel(offset) {
            if was_there {
                self.television.give(Order::End);
            }
            return;
        }
        self.picture_demod = Some(match old.filter(|d| d.mode() == settings.mode) {
            Some(mut demod) => {
                demod.set_offset(offset);
                demod.set_processing(settings.processing);
                demod
            }
            None => demodulator(&settings),
        });
    }

    /// Begins to read slots on a channel, or goes on with another one.
    fn use_slots(&mut self, channel: Option<SlotChannel>) {
        let old = self.slots.take();
        let Some(channel) = channel else { return };
        let is_near = |old: &SlotChannel| {
            let far = (old.frequency - channel.frequency).abs() > SLOT_DRIFT;
            (old.protocol, &old.own, old.wspr) == (channel.protocol, &channel.own, channel.wspr)
                && !far
        };
        self.slots = Some(match old {
            // The oscillator or the Doppler shift is followed, which must not disturb a slot.
            Some((slots, old, demod)) if is_near(&old) => {
                self.slots = Some((slots, channel, demod));
                return self.tune_slots(false);
            }
            old => {
                let shared = || Slots::start(self.shared.slots.clone());
                let slots = old.map_or_else(shared, |(slots, ..)| slots);
                slots.give(slots::Order::Channel(channel.clone()));
                (slots, channel, None)
            }
        });
        self.tune_slots(true);
    }

    /// Brings the receiver for slots up to date.
    fn tune_slots(&mut self, is_new: bool) {
        let Some((_, channel, demod)) = &mut self.slots else {
            return;
        };
        let settings = Settings {
            frequency: channel.frequency,
            mode: Mode::Usb,
            processing: Processing {
                width: Some(ft8::TONES.1),
                ..Default::default()
            },
            squelch_db: None,
            ..self.settings.clone()
        };
        let offset = settings.frequency - settings.center;
        *demod = match demod.take().filter(|_| !is_new) {
            _ if !settings.has_channel(offset) => None,
            Some(mut demod) => {
                demod.set_offset(offset);
                Some(demod)
            }
            None => Some(demodulator(&settings)),
        };
    }

    /// Keeps the watch over the transponder up to date.
    fn look_out(&mut self) {
        let Some(beacon) = self.beacon else {
            self.lookout = None;
            return;
        };
        let settings = &self.settings;
        let width = settings
            .processing
            .width
            .unwrap_or(settings.mode.bandwidth()) as f32;
        // The siren may be a little beside the voice.
        const MARGIN: f32 = 500.0;
        let edges = match settings.mode {
            Mode::Usb => (-MARGIN, width.min(3000.0) + MARGIN),
            Mode::Lsb => (-width.min(3000.0) - MARGIN, MARGIN),
            _ => (
                -width.min(3000.0) / 2.0 - MARGIN,
                width.min(3000.0) / 2.0 + MARGIN,
            ),
        };
        let reception = Reception {
            sample_rate: settings.sample_rate,
            center: settings.center,
            beacon,
            heard: Heard {
                frequency: settings.frequency,
                edges,
            },
        };
        match &mut self.lookout {
            Some(lookout) => lookout.set(reception),
            None => {
                self.lookout = Some(Lookout::start(reception, self.shared.transponder.clone()));
            }
        }
    }

    /// A recording cannot be tuned, only the receiver inside of its band.
    fn stay_in_the_recording(&mut self) {
        if let Some((center, rate)) = self.fixed {
            let settings = &mut self.settings;
            (settings.center, settings.sample_rate, settings.width) = (center, rate, None);
            let reach = settings.reach();
            settings.frequency = settings.frequency.clamp(center - reach, center + reach);
        }
    }

    /// The highest rate that may be used, which depends on whose receiver it is.
    fn highest_rate(&self) -> u32 {
        match self.wanted {
            (0, _) => self.settings.sample_rate,
            (rate, true) if self.is_shared => rate.min(MODEST_RATE),
            (rate, _) => rate,
        }
    }

    fn use_wanted_rate(&mut self) {
        self.use_rate(self.highest_rate());
    }

    /// Takes this sample rate, or the next lower one that the receiver has.
    fn use_rate(&mut self, rate: u32) {
        let known = self.rates.iter().rev().find(|r| r.rate <= rate);
        let settings = &mut self.settings;
        (settings.sample_rate, settings.width) = match known.or(self.rates.first()) {
            Some(known) => (known.rate, Some(known.width)),
            None => (rate, None),
        };
        settings.tune(settings.frequency);
    }

    /// The owner of a receiver may allow only a part of the band, and others may move it.
    fn stay_in_reach(&mut self) {
        if let Some(reach) = self.reach {
            let settings = &mut self.settings;
            settings.width = reach.width.or(settings.width);
            settings.center = settings.center.clamp(reach.centers.0, reach.centers.1);
            let half = settings.received() / 2.0;
            settings.frequency = settings
                .frequency
                .clamp(settings.center - half, settings.center + half);
        }
    }

    /// Finds out whether something else is possible now than before.
    fn follow_reach(&mut self) {
        let control = self.session.as_ref().and_then(|s| s.control.as_ref());
        let Some(reach) = control.and_then(|c| c.reach()) else {
            return;
        };
        if self.reach == Some(reach) {
            return;
        }
        self.reach = Some(reach);
        let before = self.settings.clone();
        self.stay_in_reach();
        self.apply(&before);
        self.look_out();
        let mut status = lock(&self.shared.status);
        status.settings = self.settings.clone();
        if let Some(receiver) = &mut status.receiver {
            (receiver.range, receiver.gain_is_fixed) = (reach.range, reach.gain_is_fixed);
        }
    }

    fn open(&mut self, address: String) {
        // Close the old connection first: the server accepts only one.
        self.session = None;
        self.fixed = None;
        self.reach = None;
        *lock(&self.shared.tape) = None;
        *lock(&self.shared.mast) = Default::default();
        self.session = Some(Session::open(
            address,
            self.reconnect.clone(),
            self.access.clone(),
        ));
        self.set_connection(Connection::Connecting);
    }

    /// Replaces a slow connection by a new one, see [`FRESH_STARTS`].
    fn check_delivery(&mut self, delivery: f32) {
        // Another sample rate would end what is being sent, or what somebody begins to send at this moment.
        let aerial = lock(&self.shared.aerial).clone();
        let _held = aerial.as_ref().map(Aerial::hold);
        if aerial.as_ref().is_some_and(Aerial::is_used) {
            return;
        }
        if delivery >= SLOW {
            self.fresh_starts = FRESH_STARTS;
        } else if !self.is_shared
            && !self.pace.is_trying()
            && self.fresh_starts > 0
            && self.reconnect.load(Relaxed)
            && let Some(address) = self.session.as_ref().map(|s| s.address.clone())
        {
            self.fresh_starts -= 1;
            self.open(address);
            return;
        }
        if !self.wanted.1 {
            return;
        }
        let rates: Vec<u32> = match self.rates.is_empty() {
            true => SAMPLE_RATES.to_vec(),
            false => self.rates.iter().map(|r| r.rate).collect(),
        };
        let highest = self.highest_rate();
        // A change of the rate leaves a gap, which would spoil a recording or a picture.
        let hold = self.sound_file.is_some()
            || self.signal_folder.is_some()
            || self.shared.channels.record()
            || self.shared.pictures.now().is_some()
            || self.weather.is_some() && self.shared.weather.now().state.locked;
        let rate = self.settings.sample_rate;
        if let Some(rate) = self.pace.second(delivery, (rate, &rates), highest, hold) {
            self.fresh_starts = FRESH_STARTS;
            let before = self.settings.clone();
            self.use_rate(rate);
            self.stay_in_reach();
            self.apply(&before);
            self.look_out();
            lock(&self.shared.status).settings = self.settings.clone();
        }
    }

    /// Passes the differences on to the receiver and the signal processing.
    fn apply(&mut self, before: &Settings) {
        let new = &self.settings;
        let rate_changed = new.sample_rate != before.sample_rate;
        let center_changed =
            new.center != before.center || new.correction_ppm != before.correction_ppm;
        if rate_changed || new.mode != before.mode {
            self.demod = demodulator(new);
        } else {
            self.demod.set_offset(new.frequency - new.center);
            self.demod.set_squelch(new.squelch_db);
            self.demod.set_processing(new.processing);
        }
        if rate_changed {
            self.offset = OffsetFilter::new(new.sample_rate);
            self.delivery = Delivery::new();
        }
        if rate_changed || (new.bins, new.window) != (before.bins, before.window) {
            self.spectrum = spectrum(new);
        }
        if rate_changed || center_changed {
            self.spectrum.reset();
            self.examiner = None;
            self.has_gap = true;
            self.settle_until = Instant::now() + SETTLE_TIME;
            let file = self.signal_file.take();
            self.finish(Kind::Signal, file);
        }
        self.tune_pictures(rate_changed);
        self.tune_slots(rate_changed);
        let new = &self.settings;
        let Some(control) = self.session.as_mut().and_then(|s| s.control.as_mut()) else {
            return;
        };
        // A failed write also ends the reading thread, which reports the reason and reconnects.
        if rate_changed {
            let _ = control.set_sample_rate(new.sample_rate);
        }
        if rate_changed || center_changed {
            let _ = control.set_frequency(new.tuner());
        }
        if new.gain != before.gain {
            let _ = control.set_gain(new.gain);
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Connected(info, mut control) => {
                if let Some((center, rate)) = info.fixed {
                    if !play::is_possible(rate) {
                        self.session = None;
                        let reason = "this sample rate cannot be played".into();
                        return self.set_connection(Connection::Lost(reason));
                    }
                    let before = self.settings.clone();
                    self.fixed = Some((center, rate));
                    self.stay_in_the_recording();
                    self.apply(&before);
                    self.look_out();
                    *lock(&self.shared.tape) = control.tape();
                    lock(&self.shared.status).settings = self.settings.clone();
                }
                if self.rates != info.rates {
                    let before = self.settings.clone();
                    self.rates = info.rates.clone();
                    self.is_shared = info.is_shared;
                    self.use_wanted_rate();
                    self.apply(&before);
                    self.look_out();
                    lock(&self.shared.status).settings = self.settings.clone();
                }
                let _ = control.set_sample_rate(self.settings.sample_rate);
                let _ = control.set_frequency(self.settings.tuner());
                let _ = control.set_gain(self.settings.gain);
                self.settle_until = Instant::now() + SETTLE_TIME;
                *lock(&self.shared.aerial) = control.transmitter().map(Aerial::new);
                if let Some(session) = &mut self.session {
                    session.control = Some(control);
                }
                self.delivery = Delivery::new();
                let mut status = lock(&self.shared.status);
                status.receiver = Some(info);
                status.delivery = 1.0;
                drop(status);
                self.set_connection(Connection::Connected);
            }
            Event::Lost(reason, true) => {
                lock(&self.shared.controls).end();
                self.reach = None;
                if let Some(session) = &mut self.session {
                    (session.control, session.talk) = (None, None);
                }
                lock(&self.shared.mast).lose(&reason);
                self.set_connection(Connection::Retrying(reason));
            }
            Event::Lost(reason, false) => {
                lock(&self.shared.controls).end();
                self.session = None;
                self.set_connection(Connection::Lost(reason));
            }
            Event::Remote(heard) => self.heard_from_station(heard),
            Event::Samples(mut samples) => {
                self.samples(&mut samples);
                self.follow_reach();
            }
        }
    }

    fn samples(&mut self, samples: &mut [Complex32]) {
        let settling = Instant::now() < self.settle_until;
        if settling {
            self.offset.reset();
        }
        let block = (!settling && self.history.is_on()).then(|| {
            let (center, rate) = (self.settings.center, self.settings.sample_rate);
            Block::new(Instant::now(), center, rate, samples)
        });
        self.offset.process(samples);
        self.samples_audio.clear();
        if self.listens {
            self.demod.process(samples, &mut self.samples_audio);
        }
        self.shared.channels.give(|| channels::Band {
            samples: samples.to_vec(),
            center: self.settings.center,
            rate: self.settings.sample_rate,
            width: self.settings.received(),
            settling,
        });
        // A perceived loudness that follows the slider evenly.
        let volume = if settling {
            0.0
        } else {
            self.settings.volume * self.settings.volume
        };
        for sample in self.samples_audio.iter().filter(|_| self.replay.is_none()) {
            // Full means nobody is listening; then the audio is not needed either.
            let _ = self.audio.push((sample * volume).clamp(-1.0, 1.0));
        }
        if self.replay.is_none() && !settling {
            show_heard(&mut self.heard, &self.shared, &self.samples_audio);
        }
        self.record(samples, settling);
        if let Some(block) = block {
            let block = Arc::new(block);
            lock(&self.shared.channels.past).push(block.clone());
            self.history.push(block);
        }
        if let Some(lookout) = &mut self.lookout {
            lookout.give(samples, settling);
        }
        if self.demod.mode() == Mode::Cw && !settling && !self.demod.plain().is_empty() {
            let sound = self.demod.plain().to_vec();
            let order = telegraph::Order::Sound(sound, self.settings.frequency);
            self.telegraph.give(order);
        }
        if !settling {
            let settings = &self.settings;
            let (rate, center) = (settings.sample_rate, settings.center);
            self.digital.give(samples, rate, center, settings.frequency);
        }
        if let Some(weather) = self.weather.as_mut().filter(|_| !settling) {
            let settings = &self.settings;
            let (rate, center) = (settings.sample_rate, settings.center);
            weather.give(samples, rate, center, settings.received());
        }
        let (watched, mode) = self.watched();
        let sound = match (&mut self.picture_demod, self.picture_channel) {
            (_, None) => self.demod.plain(),
            // Its band is not received at the moment.
            (None, Some(_)) => &[],
            (Some(demod), Some(_)) => {
                self.unheard.clear();
                demod.process(samples, &mut self.unheard);
                demod.plain()
            }
        };
        if !sound.is_empty() && mode != Mode::Cw {
            let sound = match settling {
                true => vec![0.0; sound.len()],
                false => sound.to_vec(),
            };
            self.television.give(Order::Sound(sound, watched));
        }
        if let Some((slots, channel, Some(demod))) = &mut self.slots {
            self.unheard.clear();
            demod.process(samples, &mut self.unheard);
            // While settling it is the sound of another frequency.
            let part = if settling { 0.0 } else { 1.0 };
            let sound: Vec<f32> = demod.plain().iter().map(|x| x * part).collect();
            let rows = &self.shared.slot_rows;
            self.slot_rows.push(&sound, channel.frequency, rows);
            let is_recording = self.fixed.is_some();
            let slow = self.shared.slow.load(Relaxed);
            let now = slots::corrected(SystemTime::now(), slow);
            slots.give(slots::Order::Sound(sound, now, is_recording));
        }
        if !settling && self.examiner.as_mut().is_some_and(|e| !e.give(samples)) {
            self.examiner = None;
        }
        if !settling {
            let (center, sample_rate) = (self.settings.center, self.settings.sample_rate);
            let received = self.settings.received();
            self.spectrum.process(samples, |levels| {
                let mut queue = lock(&self.shared.spectra);
                if queue.len() == SPECTRUM_QUEUE {
                    queue.pop_front();
                }
                let mut frame = SpectrumFrame {
                    center,
                    sample_rate,
                    levels,
                };
                frame.narrow(received);
                queue.push_back(frame);
            });
        }
        if std::mem::take(&mut self.has_gap) {
            self.delivery = Delivery::new();
        }
        let delivery = self
            .delivery
            .update(samples.len(), self.settings.sample_rate);
        let state = self.demod.state();
        let has_the_band = self.has_the_band();
        let mut status = lock(&self.shared.status);
        status.level_db = state.level_db;
        status.squelch_open = state.open;
        if self.fixed.is_none() && !has_the_band {
            status.delivery = delivery.unwrap_or(status.delivery);
        }
        status.dropped = self.session.as_ref().map_or(0, |s| s.dropped.load(Relaxed));
        drop(status);
        self.show_past();
        self.show_files();
        // A recording that is paused is not a slow network.
        let is_ours = self.fixed.is_none() && !has_the_band;
        if let Some(delivery) = delivery.filter(|_| is_ours) {
            self.check_delivery(delivery);
        }
    }

    /// Adds the newest samples to the recordings.
    fn record(&mut self, samples: &[Complex32], settling: bool) {
        if let Some(file) = &mut self.sound_file {
            // While settling it is the sound of another frequency.
            let part = if settling { 0.0 } else { 1.0 };
            let open = !settling && self.demod.state().open;
            if self.only_open {
                file.follow(open);
            }
            let block = self.samples_audio.iter().map(|x| value(x * part));
            if let Err(e) = file.push(block.collect()) {
                self.sound_file = None;
                self.record_failed(&e);
            }
        }
        if settling {
            return;
        }
        if let (None, Some((folder, making))) = (&self.signal_file, &self.signal_folder) {
            let (center, rate) = (self.settings.center, self.settings.sample_rate);
            let from = self.signal_from.take();
            let past = from.map(|t| self.history.since_on_this_band(t, center, rate));
            let place = Place {
                folder: folder.clone(),
                name: format!("_{center}Hz_IQ{}", self.label),
                begin: started(past.as_ref()),
            };
            let making = Making {
                format: Format::Wav,
                rate,
                ..heard(making, center, "")
            };
            let past: Early = match past {
                Some(past) => Box::new(past.signal()),
                None => Box::new(std::iter::empty()),
            };
            match Recorder::make(place, making, (2, rate), past) {
                Ok(mut file) => {
                    file.pause(self.record_paused);
                    self.signal_file = Some(file);
                }
                Err(e) => {
                    self.signal_folder = None;
                    self.record_failed(&e);
                }
            }
        }
        if let Some(file) = &mut self.signal_file {
            let block = samples.iter().flat_map(|x| [value(x.re), value(x.im)]);
            if let Err(e) = file.push(block.collect()) {
                self.signal_file = None;
                self.signal_folder = None;
                self.record_failed(&e);
            }
        }
    }

    /// Where a recording that is started now begins, if that is not the present.
    fn recording_start(&self) -> Option<Instant> {
        match &self.replay {
            Some(replay) => Some(replay.position()),
            None if self.lead.is_zero() || !self.history.is_on() => None,
            None => Instant::now().checked_sub(self.lead),
        }
    }

    /// Plays the part of the past that is due.
    fn play_past(&mut self) {
        let Some(replay) = &mut self.replay else {
            return;
        };
        let volume = self.settings.volume * self.settings.volume;
        let goes_on = replay.play(&self.history, &self.settings, |sound| {
            show_heard(&mut self.heard, &self.shared, sound);
            for sample in sound {
                let _ = self.audio.push((sample * volume).clamp(-1.0, 1.0));
            }
        });
        if !goes_on {
            self.replay = None;
        }
        self.show_past();
    }

    fn show_past(&self) {
        let mut status = lock(&self.shared.status);
        status.kept = self.history.range();
        status.past = self.replay.as_ref().map(Replay::position);
    }

    /// The rest of the file is written while the reception goes on.
    fn finish(&mut self, kind: Kind, file: Option<Recorder>) {
        self.ending.extend(file.map(|f| (kind, f)));
        self.complete_files();
    }

    fn complete_files(&mut self) {
        if self.ending.is_empty() {
            return;
        }
        for (kind, mut file) in std::mem::take(&mut self.ending) {
            if !file.end() {
                self.ending.push((kind, file));
            } else if let Err(e) = file.finish() {
                self.record_failed(&e);
            }
        }
        self.show_files();
    }

    fn record_failed(&mut self, error: &std::io::Error) {
        *lock(&self.shared.record_error) = Some(error.to_string());
    }

    fn show_files(&mut self) {
        let mut status = lock(&self.shared.status);
        let ending = |kind| self.ending.iter().find(|e| e.0 == kind).map(|e| &e.1);
        let sound = self.sound_file.as_ref().or(ending(Kind::Sound));
        let signal = self.signal_file.as_ref().or(ending(Kind::Signal));
        status.sound_file = sound.map(Recorder::state);
        status.signal_file = signal.map(Recorder::state);
    }

    fn set_connection(&mut self, connection: Connection) {
        if connection != Connection::Connected {
            *lock(&self.shared.aerial) = None;
        }
        if matches!(connection, Connection::Disconnected | Connection::Lost(_)) {
            *lock(&self.shared.mast) = Default::default();
        }
        lock(&self.shared.status).connection = connection;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuning_moves_the_band_only_when_needed() {
        let mut s = Settings::default();
        assert_eq!(s.center, 99_760_000.0);
        s.tune(99_500_000.0);
        assert_eq!(s.center, 99_760_000.0);
        s.tune(145_500_000.0);
        assert_eq!(s.center, 145_260_000.0);
        // Downwards the frequency is in the lower half.
        s.tune(100_000_000.0);
        assert_eq!(s.center, 100_240_000.0);
        // Up to 24 MHz the whole band is received without the tuner, from there on with it.
        s.tune(24_100_000.0);
        assert_eq!(s.center, 24_340_000.0);
        s.tune(23_990_000.0);
        assert_eq!(s.center, 23_750_000.0);
        s.tune(24_000_000.0);
        assert_eq!(s.center, 24_240_000.0);
        // There is nothing below zero.
        s.tune(5.0);
        assert_eq!((s.frequency, s.center), (100_000.0, 480_000.0));
        s.sample_rate = 2_400_000;
        s.tune(500_000.0);
        assert_eq!((s.frequency, s.center), (500_000.0, 1_200_000.0));
    }

    #[test]
    fn a_narrow_band_has_the_station_in_the_middle() {
        let mut s = Settings {
            sample_rate: 480_000,
            width: Some(300_000),
            ..Default::default()
        };
        s.tune(98_000_000.0);
        assert_eq!(s.center, 98_000_000.0);
        s.mode = Mode::Nfm;
        s.tune(98_100_000.0);
        assert_eq!(s.center, 98_000_000.0, "it is received already");
        s.tune(98_200_000.0);
        assert_eq!(s.center, 98_125_000.0);
    }

    #[test]
    fn does_not_bother_the_servers_of_others() {
        let all: Vec<u64> = waits("sdr://radio.local").map(|w| w.as_secs()).collect();
        assert_eq!(all, [10, 20, 40, 60, 60]);
        assert_eq!(waits("radio.local").take(1000).count(), 1000);
    }

    #[test]
    fn a_fast_clock_is_told_less() {
        let mut settings = Settings {
            center: 145e6,
            correction_ppm: 20.0,
            ..Default::default()
        };
        // The clock makes 145 MHz of it again.
        assert_eq!(settings.tuner(), 144_997_100);
        settings.correction_ppm = -20.0;
        assert_eq!(settings.tuner(), 145_002_900);
        settings.correction_ppm = 0.0;
        assert_eq!(settings.tuner(), 145_000_000);
        // The way in is chosen by what is received.
        (settings.center, settings.correction_ppm) = (DIRECT_BELOW as f64, 100.0);
        assert_eq!(settings.tuner(), DIRECT_BELOW);
        (settings.center, settings.correction_ppm) = (DIRECT_BELOW as f64 - 1.0, -100.0);
        assert_eq!(settings.tuner(), DIRECT_BELOW - 1);
    }

    #[test]
    fn knows_what_fits_into_the_band() {
        let fits = |hz, mode| is_received(hz, 100e6, 2.4e6, mode);
        assert!(fits(101.0e6, Mode::Wfm) && !fits(101.05e6, Mode::Wfm));
        assert!(fits(101.05e6, Mode::Nfm) && !fits(98.8e6, Mode::Nfm));
        // On the other side of the limit for shortwave.
        assert!(!is_received(23.9e6, 24.1e6, 2.4e6, Mode::Am));
    }
}
