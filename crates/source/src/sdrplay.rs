// SPDX-License-Identifier: MPL-2.0

//! SDRplay receivers (RSP1, RSP1A, RSP1B, RSP2, RSPduo, RSPdx, RSPdx-R2) through the library of their maker.
//!
//! The maker allows no other way, so its "API" has to be installed on this computer. An address is `usb:sdrplay`, the
//! first one, or `usb:sdrplay/SERIAL`. Everything here is from the maker's "SDRplay API Specification" 3.15.

use std::ffi::{CStr, c_char, c_int, c_short, c_uint, c_void};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver as Inbox, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use libloading::Library;
use num_complex::Complex32;

use crate::devices::Stick;
use crate::library::{Search, Users, functions, load};
use crate::resample::Narrower;
use crate::{Control, Gain, Receiver, ReceiverInfo, SampleStream};

pub(crate) const KIND: &str = "sdrplay";

/// Older versions describe a device in another way.
const OLDEST_VERSION: f32 = 3.08;
const MOST_DEVICES: usize = 16;
/// Lowest and highest frequency in Hz.
const RANGE: (f64, f64) = (1e3, 2000e6);

/// How often a waiting read looks whether it should end.
const PATIENCE: Duration = Duration::from_millis(100);
/// How long a receiver may send nothing. A change of the rate takes a while.
const SILENCE: Duration = Duration::from_secs(4);
/// Blocks that wait to be read. The library sends about a thousand samples at once.
const QUEUE: usize = 1024;

/// Results.
const SUCCESS: c_int = 0;
const SERVICE_IS_SILENT: c_int = 14;

/// What an update is about.
const RATE: c_uint = 0x0000_0001;
const GAIN: c_uint = 0x0000_8000;
const FREQUENCY: c_uint = 0x0002_0000;
const WIDTH: c_uint = 0x0004_0000;
const AUTO_GAIN: c_uint = 0x0100_0000;
const OVERLOAD_SEEN: c_uint = 0x0400_0000;

/// Events.
const OVERLOAD: c_int = 1;
const REMOVED: c_int = 2;
const FAILURE: c_int = 4;

const ZERO_IF: c_int = 0;
const TUNER_A: c_int = 1;
const SINGLE_TUNER: c_int = 1;

const AUTO_OFF: c_int = 0;
const AUTO_50_HZ: c_int = 2;
/// Where the automatic gain keeps the level, in dB below the most that is possible.
const AUTO_LEVEL: c_int = -30;
/// By how many dB the last stage can be turned down.
const LEAST_REDUCTION: c_int = 20;
const MOST_REDUCTION: c_int = 59;
/// Where the automatic gain begins.
const FIRST_REDUCTION: c_int = 40;

const GAIN_COUNT: usize = 20;

#[repr(C)]
#[derive(Clone, Copy)]
struct Device {
    serial: [c_char; 64],
    model: u8,
    tuner: c_int,
    duo_mode: c_int,
    is_ready: u8,
    duo_rate: f64,
    handle: *mut c_void,
}

#[repr(C)]
#[derive(Default)]
struct RateParams {
    hz: f64,
    in_step: u8,
    calibrate: u8,
}

/// Only the beginning. The library makes these structs, so what follows does not matter.
#[repr(C)]
#[derive(Default)]
struct DeviceParams {
    ppm: f64,
    rate: RateParams,
}

#[repr(C)]
#[derive(Default)]
struct GainParams {
    reduction: c_int,
    first_stage: u8,
    in_step: u8,
    least_reduction: c_int,
    now: [f32; 3],
}

#[repr(C)]
#[derive(Default)]
struct FrequencyParams {
    hz: f64,
    in_step: u8,
}

#[repr(C)]
#[derive(Default)]
struct SpikeParams {
    calibration: u8,
    speed_up: u8,
    track_time: c_int,
    refresh_time: c_int,
}

#[repr(C)]
#[derive(Default)]
struct TunerParams {
    width: c_int,
    intermediate: c_int,
    oscillator: c_int,
    gain: GainParams,
    frequency: FrequencyParams,
    spike: SpikeParams,
}

#[repr(C)]
#[derive(Default)]
struct AutoGainParams {
    enable: c_int,
    level: c_int,
    attack_ms: u16,
    decay_ms: u16,
    decay_delay_ms: u16,
    decay_threshold_db: u16,
    in_step: c_int,
}

#[repr(C)]
#[derive(Default)]
struct ControlParams {
    remove_spike: u8,
    remove_mirror: u8,
    decimation: [u8; 3],
    auto_gain: AutoGainParams,
    planes: c_int,
}

/// Only the beginning, as above.
#[repr(C)]
#[derive(Default)]
struct ChannelParams {
    tuner: TunerParams,
    control: ControlParams,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    device: *mut DeviceParams,
    channel_a: *mut ChannelParams,
    channel_b: *mut ChannelParams,
}

type OnSamples = unsafe extern "C" fn(
    *const c_short,
    *const c_short,
    *const c_void,
    c_uint,
    c_uint,
    *mut c_void,
);
type OnEvent = unsafe extern "C" fn(c_int, c_int, *const c_void, *mut c_void);

#[repr(C)]
struct Callbacks {
    samples_a: OnSamples,
    samples_b: OnSamples,
    event: OnEvent,
}

/// The functions of the library that are used.
#[derive(Clone, Copy)]
struct Api {
    open: unsafe extern "C" fn() -> c_int,
    close: unsafe extern "C" fn() -> c_int,
    version: unsafe extern "C" fn(*mut f32) -> c_int,
    lock: unsafe extern "C" fn() -> c_int,
    unlock: unsafe extern "C" fn() -> c_int,
    list: unsafe extern "C" fn(*mut Device, *mut c_uint, c_uint) -> c_int,
    select: unsafe extern "C" fn(*mut Device) -> c_int,
    release: unsafe extern "C" fn(*mut Device) -> c_int,
    problem: unsafe extern "C" fn(c_int) -> *const c_char,
    params: unsafe extern "C" fn(*mut c_void, *mut *mut Params) -> c_int,
    begin: unsafe extern "C" fn(*mut c_void, *mut Callbacks, *mut c_void) -> c_int,
    end: unsafe extern "C" fn(*mut c_void) -> c_int,
    update: unsafe extern "C" fn(*mut c_void, c_int, c_uint, c_uint) -> c_int,
}

fn files() -> Vec<String> {
    let files: &[&str] = if cfg!(target_os = "windows") {
        &[
            "SDRplay\\API\\x64\\sdrplay_api.dll",
            "SDRplay\\x64\\sdrplay_api.dll",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/usr/local/lib/libsdrplay_api.dylib",
            "/usr/local/lib/libsdrplay_api.so",
            "/usr/local/lib/libsdrplay_api.so.3",
        ]
    } else {
        &[
            "libsdrplay_api.so.3",
            "libsdrplay_api.so",
            "/usr/local/lib/libsdrplay_api.so.3",
            "/usr/local/lib/libsdrplay_api.so",
        ]
    };
    if cfg!(target_os = "windows") {
        let programs = std::env::var("ProgramFiles").unwrap_or("C:\\Program Files".into());
        return files.iter().map(|f| format!("{programs}\\{f}")).collect();
    }
    files.iter().map(|f| f.to_string()).collect()
}

/// The library, once it is needed. It stays until the app ends.
static API: LazyLock<Option<(Api, Library)>> = LazyLock::new(|| {
    let library = load(&files())?;
    let api = functions!(
        library,
        Api {
            open: "sdrplay_api_Open",
            close: "sdrplay_api_Close",
            version: "sdrplay_api_ApiVersion",
            lock: "sdrplay_api_LockDeviceApi",
            unlock: "sdrplay_api_UnlockDeviceApi",
            list: "sdrplay_api_GetDevices",
            select: "sdrplay_api_SelectDevice",
            release: "sdrplay_api_ReleaseDevice",
            problem: "sdrplay_api_GetErrorString",
            params: "sdrplay_api_GetDeviceParams",
            begin: "sdrplay_api_Init",
            end: "sdrplay_api_Uninit",
            update: "sdrplay_api_Update",
        }
    )?;
    Some((api, library))
});

static SEARCH: Search = Search::new();
static USERS: LazyLock<Users> = LazyLock::new(Users::default);
/// How many [`Session`]s there are.
static SESSIONS: Mutex<usize> = Mutex::new(0);

pub(crate) fn list() -> Vec<Stick> {
    SEARCH.found(!USERS.is_empty(), || match &*API {
        Some((api, _)) => found(*api, &SESSIONS).unwrap_or_default(),
        None => Vec::new(),
    })
}

pub(crate) fn connect(serial: Option<&str>) -> io::Result<Receiver> {
    let Some((api, _)) = &*API else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "for an SDRplay radio, the API from sdrplay.com has to be installed on this computer",
        ));
    };
    start(*api, serial, USERS.clone(), &SESSIONS)
}

fn check(api: &Api, result: c_int) -> io::Result<()> {
    if result == SUCCESS {
        return Ok(());
    }
    if result == SERVICE_IS_SILENT {
        return Err(io::Error::other(
            "the SDRplay service on this computer does not answer, restart it or the computer",
        ));
    }
    // SAFETY: The function returns a text that is always there.
    let reason = unsafe {
        let text = (api.problem)(result);
        match text.is_null() {
            true => format!("error {result}"),
            false => CStr::from_ptr(text).to_string_lossy().into_owned(),
        }
    };
    Err(io::Error::other(format!("SDRplay: {reason}")))
}

/// A connection to the service of the maker. The app may have only one, so it is shared, and the last one closes it.
struct Session {
    api: Api,
    count: &'static Mutex<usize>,
}

impl Session {
    fn open(api: Api, count: &'static Mutex<usize>) -> io::Result<Self> {
        let mut sessions = count.lock().unwrap_or_else(PoisonError::into_inner);
        if *sessions == 0 {
            // SAFETY: The first function that has to be called.
            check(&api, unsafe { (api.open)() })?;
        }
        *sessions += 1;
        drop(sessions);
        let session = Self { api, count };
        let mut version = 0.0;
        // SAFETY: The function writes one number.
        check(&api, unsafe { (api.version)(&mut version) })?;
        // The next main version may be all different.
        if !(OLDEST_VERSION - 0.001..4.0).contains(&version) {
            return Err(io::Error::other(format!(
                "SDRplay: the installed API {version:.2} does not fit, get the newest one from sdrplay.com"
            )));
        }
        Ok(session)
    }

    fn devices(&self) -> io::Result<Vec<Device>> {
        let nothing = Device {
            serial: [0; 64],
            model: 0,
            tuner: 0,
            duo_mode: 0,
            is_ready: 0,
            duo_rate: 0.0,
            handle: std::ptr::null_mut(),
        };
        let mut devices = [nothing; MOST_DEVICES];
        let mut count = 0;
        // SAFETY: The list has room for this many.
        check(&self.api, unsafe {
            (self.api.list)(devices.as_mut_ptr(), &mut count, MOST_DEVICES as c_uint)
        })?;
        let known = devices.into_iter().take(count as usize);
        Ok(known.filter(|d| d.is_ready != 0).collect())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut sessions = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        *sessions -= 1;
        if *sessions == 0 {
            // SAFETY: Nothing is selected any more.
            unsafe { (self.api.close)() };
        }
    }
}

/// While it exists, no other program can choose a receiver.
struct Locked(Api);

impl Locked {
    fn new(api: Api) -> io::Result<Self> {
        // SAFETY: There is a session.
        check(&api, unsafe { (api.lock)() })?;
        Ok(Self(api))
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        // SAFETY: It was locked before.
        unsafe { (self.0.unlock)() };
    }
}

impl Device {
    fn serial(&self) -> String {
        let bytes = self.serial.iter().take_while(|c| **c != 0);
        bytes.map(|c| *c as u8 as char).collect()
    }

    fn name(&self) -> &'static str {
        match self.model {
            1 => "SDRplay RSP1",
            2 => "SDRplay RSP2",
            3 => "SDRplay RSPduo",
            4 => "SDRplay RSPdx",
            6 => "SDRplay RSP1B",
            7 => "SDRplay RSPdx-R2",
            255 => "SDRplay RSP1A",
            _ => "SDRplay RSP",
        }
    }
}

fn found(api: Api, sessions: &'static Mutex<usize>) -> io::Result<Vec<Stick>> {
    let session = Session::open(api, sessions)?;
    let _locked = Locked::new(api)?;
    let stick = |d: Device| Stick {
        name: d.name().into(),
        address: format!("usb:{KIND}/{}", d.serial()),
    };
    Ok(session.devices()?.into_iter().map(stick).collect())
}

/// Into how many steps the first stage divides its gain, for each model and frequency. From the tables of the maker.
fn first_stages(model: u8, hz: f64) -> usize {
    let steps: &[(f64, usize)] = match model {
        1 => &[(f64::MAX, 4)],
        2 => &[(420e6, 9), (f64::MAX, 6)],
        4 | 7 => &[
            (12e6, 19),
            (50e6, 20),
            (60e6, 25),
            (250e6, 27),
            (420e6, 28),
            (1000e6, 21),
            (f64::MAX, 19),
        ],
        6 => &[(50e6, 7), (1000e6, 10), (f64::MAX, 9)],
        _ => &[(60e6, 7), (1000e6, 10), (f64::MAX, 9)],
    };
    let here = steps.iter().find(|(end, _)| hz < *end);
    here.map_or(1, |(_, count)| *count)
}

/// How far the first stage is turned down, as its number, and the last stage, in dB.
fn stages(gain: Gain, count: usize) -> (u8, c_int) {
    let last = count - 1;
    match gain {
        // The library only adjusts the last stage.
        Gain::Auto => ((count / 4) as u8, FIRST_REDUCTION),
        Gain::Step(step) => {
            let down = GAIN_COUNT - 1 - step.min(GAIN_COUNT - 1);
            let part = down as f64 / (GAIN_COUNT - 1) as f64;
            let span = f64::from(MOST_REDUCTION - LEAST_REDUCTION);
            (
                (part * last as f64).round() as u8,
                LEAST_REDUCTION + (part * span).round() as c_int,
            )
        }
    }
}

/// The rate of the receiver for one of the app, and the width of its filter in kHz.
fn rate_for(made: u32) -> (u32, c_int) {
    // The receiver needs at least 2 MS/s.
    let given = made * 2_100_000u32.div_ceil(made).max(2);
    let width = if made <= 1_000_000 { 1536 } else { 5000 };
    (given, width)
}

/// What the threads of the library are given.
struct Outside {
    api: Api,
    handle: *mut c_void,
    samples: SyncSender<Vec<Complex32>>,
    is_gone: AtomicBool,
}

unsafe extern "C" fn on_samples(
    i: *const c_short,
    q: *const c_short,
    _params: *const c_void,
    count: c_uint,
    _reset: c_uint,
    outside: *mut c_void,
) {
    // SAFETY: The library passes on what it was given, which exists until the stream has ended, and two lists of this
    // length.
    let (outside, i, q) = unsafe {
        (
            &*outside.cast::<Outside>(),
            std::slice::from_raw_parts(i, count as usize),
            std::slice::from_raw_parts(q, count as usize),
        )
    };
    let level = |x: &c_short| f32::from(*x) / 32_768.0;
    let samples = i.iter().zip(q);
    let samples = samples.map(|(i, q)| Complex32::new(level(i), level(q)));
    // If this computer is too slow, some are lost.
    let _ = outside.samples.try_send(samples.collect());
}

/// The second tuner of an RSPduo is not used.
unsafe extern "C" fn on_no_samples(
    _: *const c_short,
    _: *const c_short,
    _: *const c_void,
    _: c_uint,
    _: c_uint,
    _: *mut c_void,
) {
}

unsafe extern "C" fn on_event(
    event: c_int,
    tuner: c_int,
    _params: *const c_void,
    outside: *mut c_void,
) {
    // SAFETY: As above.
    let outside = unsafe { &*outside.cast::<Outside>() };
    match event {
        // It wants to hear that somebody has noticed.
        OVERLOAD => {
            // SAFETY: The receiver is running.
            unsafe { (outside.api.update)(outside.handle, tuner, OVERLOAD_SEEN, 0) };
        }
        REMOVED | FAILURE => outside.is_gone.store(true, Relaxed),
        _ => {}
    }
}

/// A receiver that is running. The last who uses it stops it.
struct Running {
    api: Api,
    device: Device,
    params: Params,
    /// For the threads of the library, which are done with it once the stream has ended.
    outside: Box<Outside>,
    is_running: bool,
    closed: AtomicBool,
    /// Frequency in Hz, gain and rate as the app wants them.
    wanted: Mutex<Wanted>,
    _user: Users,
    /// Goes last.
    _session: Session,
}

#[derive(Clone, Copy)]
struct Wanted {
    hz: f64,
    gain: Gain,
    made: u32,
}

// SAFETY: The library may be called from every thread, and its structs are only used while `wanted` is locked.
unsafe impl Send for Running {}
unsafe impl Sync for Running {}

impl Running {
    fn wanted(&self) -> MutexGuard<'_, Wanted> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes down what is wanted. The library looks at it at the start or after an update.
    fn write(&self, wanted: &Wanted) {
        let (given, width) = rate_for(wanted.made);
        let count = first_stages(self.device.model, wanted.hz);
        let (first_stage, reduction) = stages(wanted.gain, count);
        // SAFETY: Both structs exist as long as the receiver is selected, and nobody else writes to them now.
        unsafe {
            if let Some(device) = self.params.device.as_mut() {
                device.rate.hz = given.into();
            }
            let channel = &mut *self.params.channel_a;
            channel.tuner.width = width;
            channel.tuner.intermediate = ZERO_IF;
            channel.tuner.frequency.hz = wanted.hz;
            channel.tuner.gain.reduction = reduction;
            channel.tuner.gain.first_stage = first_stage;
            channel.control.auto_gain.enable = match wanted.gain {
                Gain::Auto => AUTO_50_HZ,
                Gain::Step(_) => AUTO_OFF,
            };
            channel.control.auto_gain.level = AUTO_LEVEL;
        }
    }

    fn change(&self, about: c_uint, change: impl FnOnce(&mut Wanted)) -> io::Result<()> {
        let mut wanted = self.wanted();
        change(&mut wanted);
        self.write(&wanted);
        // SAFETY: The receiver is running.
        check(&self.api, unsafe {
            (self.api.update)(self.device.handle, self.device.tuner, about, 0)
        })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: It was selected before. After the end no thread of the library uses `outside` any more.
        unsafe {
            if self.is_running {
                (self.api.end)(self.device.handle);
            }
            (self.api.release)(&mut self.device);
        }
    }
}

fn start(
    api: Api,
    serial: Option<&str>,
    user: Users,
    sessions: &'static Mutex<usize>,
) -> io::Result<Receiver> {
    let session = Session::open(api, sessions)?;
    let locked = Locked::new(api)?;
    let mut device = session
        .devices()?
        .into_iter()
        .find(|d| serial.is_none_or(|s| s.eq_ignore_ascii_case(&d.serial())))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "the radio is not plugged in, or another program uses it",
            )
        })?;
    if device.model == 3 {
        device.duo_mode = SINGLE_TUNER;
    }
    device.tuner = TUNER_A;
    // SAFETY: The device comes from the list of the library.
    check(&api, unsafe { (api.select)(&mut device) })?;
    drop(locked);

    let (samples, inbox) = sync_channel(QUEUE);
    let made = 960_000;
    let mut running = Running {
        api,
        device,
        params: Params {
            device: std::ptr::null_mut(),
            channel_a: std::ptr::null_mut(),
            channel_b: std::ptr::null_mut(),
        },
        outside: Box::new(Outside {
            api,
            handle: device.handle,
            samples,
            is_gone: AtomicBool::new(false),
        }),
        is_running: false,
        closed: AtomicBool::new(false),
        wanted: Mutex::new(Wanted {
            hz: 100e6,
            gain: Gain::Auto,
            made,
        }),
        _user: user,
        _session: session,
    };
    let mut params: *mut Params = std::ptr::null_mut();
    // SAFETY: The receiver is selected. The library fills in where its own structs are.
    unsafe {
        check(&api, (api.params)(device.handle, &mut params))?;
        if params.is_null() || (*params).channel_a.is_null() {
            return Err(io::Error::other("SDRplay: the radio has no settings"));
        }
        running.params = *params;
    }
    running.write(&running.wanted());
    let mut callbacks = Callbacks {
        samples_a: on_samples,
        samples_b: on_no_samples,
        event: on_event,
    };
    let outside: *const Outside = &raw const *running.outside;
    // SAFETY: `outside` stays where it is until the stream has ended, see `Drop`.
    check(&api, unsafe {
        (api.begin)(device.handle, &mut callbacks, outside.cast_mut().cast())
    })?;
    running.is_running = true;
    let running = Arc::new(running);
    Ok(Receiver {
        info: ReceiverInfo {
            name: device.name().into(),
            gains: Vec::new(),
            gain_count: GAIN_COUNT,
            range: RANGE,
            fixed: None,
            bypass: false,
            gain_is_fixed: false,
            rates: Vec::new(),
            is_shared: false,
        },
        stream: Box::new(Stream {
            running: running.clone(),
            inbox,
            narrower: (made, Narrower::new(rate_for(made).0, made)),
        }),
        control: Box::new(SdrPlay(running)),
    })
}

struct Stream {
    running: Arc<Running>,
    inbox: Inbox<Vec<Complex32>>,
    /// And the rate it makes.
    narrower: (u32, Narrower),
}

impl SampleStream for Stream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        samples.clear();
        let mut waited = Duration::ZERO;
        while samples.is_empty() {
            if self.running.closed.load(Relaxed) {
                return Err(io::Error::other("closed"));
            }
            if self.running.outside.is_gone.load(Relaxed) {
                return Err(io::Error::other("the radio was unplugged"));
            }
            let wide = match self.inbox.recv_timeout(PATIENCE) {
                Ok(wide) => wide,
                Err(RecvTimeoutError::Timeout) if waited < SILENCE => {
                    waited += PATIENCE;
                    continue;
                }
                Err(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "the radio stopped sending samples",
                    ));
                }
            };
            let made = self.running.wanted().made;
            if self.narrower.0 != made {
                self.narrower = (made, Narrower::new(rate_for(made).0, made));
            }
            self.narrower.1.process(&wide, samples);
        }
        Ok(())
    }
}

struct SdrPlay(Arc<Running>);

impl Control for SdrPlay {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let hz = (hz as f64).clamp(RANGE.0, RANGE.1);
        // The first stage has other steps elsewhere.
        self.0.change(FREQUENCY | GAIN, |wanted| wanted.hz = hz)
    }

    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()> {
        let same = rate_for(self.0.wanted().made) == rate_for(rate);
        if same {
            self.0.wanted().made = rate;
            return Ok(());
        }
        self.0.change(RATE | WIDTH, |wanted| wanted.made = rate)
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        self.0.change(AUTO_GAIN | GAIN, |wanted| wanted.gain = gain)
    }

    fn close(&mut self) {
        // The receiver stops when the reading thread has let go of it too.
        self.0.closed.store(true, Relaxed);
    }
}

impl Drop for SdrPlay {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::mem::offset_of;
    use std::ptr::null;

    use super::*;

    /// A made-up library with one RSPduo, which writes down what it is told.
    mod fake {
        use super::*;

        #[derive(Default)]
        pub struct State {
            pub told: Vec<String>,
            pub device: DeviceParams,
            pub channel: ChannelParams,
            pub params: Option<Params>,
            pub callbacks: Option<(OnSamples, OnEvent, usize)>,
        }

        thread_local! {
            /// Each test has its own.
            pub static STATE: RefCell<State> = RefCell::default();
            pub static VERSION: Cell<f32> = const { Cell::new(3.15) };
            pub static LIST: Cell<c_int> = const { Cell::new(SUCCESS) };
        }

        fn tell(what: impl Into<String>) -> c_int {
            STATE.with_borrow_mut(|s| s.told.push(what.into()));
            SUCCESS
        }

        pub fn told() -> Vec<String> {
            STATE.with_borrow_mut(|s| std::mem::take(&mut s.told))
        }

        unsafe extern "C" fn open() -> c_int {
            tell("open")
        }
        unsafe extern "C" fn close() -> c_int {
            tell("close")
        }
        unsafe extern "C" fn version(version: *mut f32) -> c_int {
            unsafe { *version = VERSION.get() };
            SUCCESS
        }
        unsafe extern "C" fn lock() -> c_int {
            tell("lock")
        }
        unsafe extern "C" fn unlock() -> c_int {
            tell("unlock")
        }
        unsafe extern "C" fn list(
            devices: *mut super::Device,
            count: *mut c_uint,
            most: c_uint,
        ) -> c_int {
            assert_eq!(most, 16);
            let set = |i: usize, serial: &[u8], is_ready| unsafe {
                let device = &mut *devices.add(i);
                for (to, from) in device.serial.iter_mut().zip(serial) {
                    *to = *from as c_char;
                }
                (device.model, device.tuner, device.is_ready) = (3, 3, is_ready);
            };
            set(0, b"1111", 0);
            set(1, b"22AB", 1);
            unsafe { *count = 2 };
            LIST.get()
        }
        unsafe extern "C" fn select(device: *mut super::Device) -> c_int {
            let device = unsafe { &mut *device };
            device.handle = std::ptr::without_provenance_mut(8);
            let (serial, tuner, mode) = (device.serial(), device.tuner, device.duo_mode);
            tell(format!("select {serial} {tuner} {mode}"))
        }
        unsafe extern "C" fn release(_: *mut super::Device) -> c_int {
            tell("release")
        }
        unsafe extern "C" fn problem(_: c_int) -> *const c_char {
            c"out of range".as_ptr()
        }
        unsafe extern "C" fn params(handle: *mut c_void, params: *mut *mut Params) -> c_int {
            assert_eq!(handle.addr(), 8);
            STATE.with_borrow_mut(|s| {
                let own = Params {
                    device: &raw mut s.device,
                    channel_a: &raw mut s.channel,
                    channel_b: std::ptr::null_mut(),
                };
                unsafe { *params = s.params.insert(own) };
            });
            SUCCESS
        }
        unsafe extern "C" fn begin(
            _: *mut c_void,
            callbacks: *mut Callbacks,
            outside: *mut c_void,
        ) -> c_int {
            let callbacks = unsafe { &*callbacks };
            let all = (callbacks.samples_a, callbacks.event, outside.addr());
            STATE.with_borrow_mut(|s| s.callbacks = Some(all));
            // The numbers stay valid, because the test runs in this thread.
            CONTEXT.set(outside);
            tell("begin")
        }
        unsafe extern "C" fn end(_: *mut c_void) -> c_int {
            tell("end")
        }
        unsafe extern "C" fn update(
            _: *mut c_void,
            tuner: c_int,
            about: c_uint,
            _: c_uint,
        ) -> c_int {
            tell(format!("update {tuner} {about:x}"))
        }

        thread_local! {
            pub static CONTEXT: Cell<*mut c_void> = const { Cell::new(std::ptr::null_mut()) };
        }

        pub const API: Api = Api {
            open,
            close,
            version,
            lock,
            unlock,
            list,
            select,
            release,
            problem,
            params,
            begin,
            end,
            update,
        };

        pub fn send(count: usize) {
            let (samples, _, _) = STATE.with_borrow(|s| s.callbacks).unwrap();
            let (i, q) = (vec![16_384; count], vec![-8_192; count]);
            let context = CONTEXT.get();
            unsafe { samples(i.as_ptr(), q.as_ptr(), null(), count as c_uint, 0, context) };
        }

        pub fn happen(event: c_int) {
            let (_, on_event, _) = STATE.with_borrow(|s| s.callbacks).unwrap();
            unsafe { on_event(event, TUNER_A, null(), CONTEXT.get()) };
        }
    }

    #[test]
    fn the_structs_are_those_of_the_documentation() {
        assert_eq!(offset_of!(Device, model), 64);
        assert_eq!(offset_of!(Device, tuner), 68);
        assert_eq!(offset_of!(Device, is_ready), 76);
        assert_eq!(offset_of!(Device, duo_rate), 80);
        assert_eq!(offset_of!(Device, handle), 88);
        assert_eq!(offset_of!(DeviceParams, rate), 8);
        assert_eq!(offset_of!(TunerParams, gain), 12);
        assert_eq!(offset_of!(GainParams, least_reduction), 8);
        assert_eq!(offset_of!(TunerParams, frequency), 40);
        assert_eq!(offset_of!(TunerParams, spike), 56);
        assert_eq!(offset_of!(ChannelParams, control), 72);
        assert_eq!(offset_of!(ControlParams, auto_gain), 8);
        assert_eq!(offset_of!(ControlParams, planes), 28);
    }

    #[test]
    fn lists_what_is_ready() {
        static SESSIONS: Mutex<usize> = Mutex::new(0);
        let duo = Stick {
            name: "SDRplay RSPduo".into(),
            address: "usb:sdrplay/22AB".into(),
        };
        assert_eq!(found(fake::API, &SESSIONS).unwrap(), [duo]);
        assert_eq!(fake::told(), ["open", "lock", "unlock", "close"]);
        fake::LIST.set(3);
        let error = found(fake::API, &SESSIONS).unwrap_err();
        assert_eq!(error.to_string(), "SDRplay: out of range");
        fake::LIST.set(SERVICE_IS_SILENT);
        let error = found(fake::API, &SESSIONS).unwrap_err();
        assert!(error.to_string().contains("service"));
        fake::VERSION.set(3.07);
        let error = found(fake::API, &SESSIONS).unwrap_err();
        assert!(error.to_string().contains("3.07 does not fit"));
        assert_eq!(*SESSIONS.lock().unwrap(), 0);
    }

    #[test]
    fn receives() {
        static SESSIONS: Mutex<usize> = Mutex::new(0);
        let users = Users::default();
        let mut receiver = start(fake::API, Some("22ab"), users.clone(), &SESSIONS).unwrap();
        assert_eq!(receiver.info.name, "SDRplay RSPduo");
        assert_eq!(
            fake::told(),
            ["open", "lock", "select 22AB 1 1", "unlock", "begin"]
        );
        let now = || {
            fake::STATE.with_borrow(|s| {
                let (tuner, auto) = (&s.channel.tuner, &s.channel.control.auto_gain);
                (
                    (s.device.rate.hz, tuner.width, tuner.frequency.hz),
                    (tuner.gain.first_stage, tuner.gain.reduction, auto.enable),
                )
            })
        };
        assert_eq!(now(), ((2.88e6, 1536, 100e6), (2, 40, AUTO_50_HZ)));

        let control = &mut receiver.control;
        control.set_sample_rate(2_400_000).unwrap();
        control.set_frequency(7_100_000).unwrap();
        control.set_gain(Gain::Step(0)).unwrap();
        assert_eq!(
            fake::told(),
            ["update 1 40001", "update 1 28000", "update 1 1008000"]
        );
        assert_eq!(now(), ((4.8e6, 5000, 7.1e6), (6, 59, AUTO_OFF)));
        control.set_gain(Gain::Step(19)).unwrap();
        assert_eq!(now().1, (0, 20, AUTO_OFF));
        fake::told();

        let mut samples = Vec::new();
        for _ in 0..3 {
            fake::send(1000);
            receiver.stream.read(&mut samples).unwrap();
        }
        assert_eq!(samples.len(), 500);
        assert!((samples[400] - Complex32::new(0.5, -0.25)).norm() < 1e-3);
        fake::happen(OVERLOAD);
        assert_eq!(fake::told(), ["update 1 4000000"]);
        fake::happen(REMOVED);
        let error = receiver.stream.read(&mut samples).unwrap_err();
        assert!(error.to_string().contains("unplugged"));
        receiver.control.close();
        assert!(receiver.stream.read(&mut samples).is_err());
        drop(receiver.control);
        assert!(fake::told().is_empty(), "the other half still reads");
        drop(receiver.stream);
        assert_eq!(fake::told(), ["end", "release", "close"]);
        assert!(users.is_empty());
    }

    #[test]
    fn a_radio_that_is_away_is_not_found() {
        static SESSIONS: Mutex<usize> = Mutex::new(0);
        let error = start(fake::API, Some("1111"), Users::default(), &SESSIONS);
        assert!(error.err().unwrap().to_string().contains("not plugged in"));
        assert_eq!(fake::told(), ["open", "lock", "unlock", "close"]);
    }

    #[test]
    fn every_gain_is_possible() {
        for model in [1, 2, 3, 4, 6, 7, 255] {
            for hz in [1e3, 13e6, 55e6, 100e6, 300e6, 500e6, 2000e6] {
                let count = first_stages(model, hz);
                let all = (0..GAIN_COUNT).map(|step| stages(Gain::Step(step), count));
                let all: Vec<_> = all.collect();
                assert!(all.is_sorted_by(|a, b| a.0 >= b.0 && a.1 > b.1));
                assert_eq!(all[0], (count as u8 - 1, 59));
                assert_eq!(all[GAIN_COUNT - 1], (0, 20));
                assert!(usize::from(stages(Gain::Auto, count).0) < count);
            }
        }
        for made in [960_000, 1_920_000, 2_400_000] {
            assert!((2_000_000..=10_660_000).contains(&rate_for(made).0));
        }
    }
}
