// SPDX-License-Identifier: MPL-2.0

//! Every other receiver, through SoapySDR if it is installed on this computer.
//!
//! SoapySDR is a library with modules for many receivers, such as LimeSDR, USRP, BladeRF and Pluto. An address is
//! `usb:soapy`, the first one, or `usb:soapy/` with what SoapySDR needs to find the receiver, such as
//! `usb:soapy/driver=lime,serial=1234`. Those that the app knows by itself are left out here.

use std::ffi::{CStr, CString, c_char, c_int, c_long, c_longlong, c_void};
use std::io;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use libloading::Library;
use num_complex::Complex32;

use crate::devices::Stick;
use crate::level::AutoGain;
use crate::library::{Search, Users, functions, load};
use crate::offers::{self, Offer, offers};
use crate::resample::Narrower;
use crate::{Control, Gain, Receiver, ReceiverInfo, SampleStream};

pub(crate) const KIND: &str = "soapy";

/// The app has its own way to these, or they are no receivers.
const LEFT_OUT: [&str; 7] = [
    "rtlsdr", "hackrf", "airspy", "airspyhf", "sdrplay", "audio", "null",
];
/// The functions below are those of this version. Others can differ.
const VERSION: &str = "0.8";

const RECEIVE: c_int = 1;
const FIRST_CHANNEL: usize = 0;
const COMPLEX_FLOATS: &CStr = c"CF32";
const BLOCK: usize = 4096;
/// How often a waiting read looks whether it should end.
const PATIENCE: Duration = Duration::from_millis(100);
/// How long a receiver may send nothing. Some need a while to start.
const SILENCE: Duration = Duration::from_secs(4);
const TIMED_OUT: c_int = -1;
/// This computer was too slow and some samples are missing.
const OVERFLOW: c_int = -4;

/// Rates for the app, lowest first.
const MADE: [u32; 4] = [480_000, 960_000, 1_920_000, 2_400_000];
/// Steps that are offered for the gain, at most.
const MOST_STEPS: usize = 30;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Range {
    lowest: f64,
    highest: f64,
    step: f64,
}

#[repr(C)]
struct Words {
    count: usize,
    keys: *mut *mut c_char,
    values: *mut *mut c_char,
}

type Device = c_void;
type Stream = c_void;
type Ranges = unsafe extern "C" fn(*const Device, c_int, usize, *mut usize) -> *mut Range;

/// The functions of SoapySDR that are used.
#[derive(Clone, Copy)]
struct Api {
    version: unsafe extern "C" fn() -> *const c_char,
    last_error: unsafe extern "C" fn() -> *const c_char,
    free: unsafe extern "C" fn(*mut c_void),
    clear_list: unsafe extern "C" fn(*mut Words, usize),
    list: unsafe extern "C" fn(*const c_char, *mut usize) -> *mut Words,
    make: unsafe extern "C" fn(*const c_char) -> *mut Device,
    unmake: unsafe extern "C" fn(*mut Device) -> c_int,
    name: unsafe extern "C" fn(*const Device) -> *mut c_char,
    frequencies: Ranges,
    rates: Ranges,
    widths: Ranges,
    gains: unsafe extern "C" fn(*const Device, c_int, usize) -> Range,
    has_auto_gain: unsafe extern "C" fn(*const Device, c_int, usize) -> bool,
    set_auto_gain: unsafe extern "C" fn(*mut Device, c_int, usize, bool) -> c_int,
    set_gain: unsafe extern "C" fn(*mut Device, c_int, usize, f64) -> c_int,
    set_frequency: unsafe extern "C" fn(*mut Device, c_int, usize, f64, *const Words) -> c_int,
    set_rate: unsafe extern "C" fn(*mut Device, c_int, usize, f64) -> c_int,
    set_width: unsafe extern "C" fn(*mut Device, c_int, usize, f64) -> c_int,
    open_stream: unsafe extern "C" fn(
        *mut Device,
        c_int,
        *const c_char,
        *const usize,
        usize,
        *const Words,
    ) -> *mut Stream,
    close_stream: unsafe extern "C" fn(*mut Device, *mut Stream) -> c_int,
    begin: unsafe extern "C" fn(*mut Device, *mut Stream, c_int, c_longlong, usize) -> c_int,
    end: unsafe extern "C" fn(*mut Device, *mut Stream, c_int, c_longlong) -> c_int,
    read: unsafe extern "C" fn(
        *mut Device,
        *mut Stream,
        *const *mut c_void,
        usize,
        *mut c_int,
        *mut c_longlong,
        c_long,
    ) -> c_int,
}

fn files() -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    if cfg!(target_os = "macos") {
        for folder in ["/opt/homebrew/lib/", "/usr/local/lib/", "/opt/local/lib/"] {
            files.push(format!("{folder}libSoapySDR.0.8.dylib"));
        }
    } else if cfg!(target_os = "windows") {
        let programs = std::env::var("ProgramFiles").unwrap_or("C:\\Program Files".into());
        files.push(format!("{programs}\\PothosSDR\\bin\\SoapySDR.dll"));
    } else {
        files.push("libSoapySDR.so.0.8".into());
        files.push("/usr/local/lib/libSoapySDR.so.0.8".into());
    }
    files
}

/// The library, once it is needed. It stays until the app ends, because its modules are not made to be unloaded.
static API: LazyLock<Option<(Api, Library)>> = LazyLock::new(|| {
    let library = load(&files())?;
    let api = functions!(
        library,
        Api {
            version: "SoapySDR_getABIVersion",
            last_error: "SoapySDRDevice_lastError",
            free: "SoapySDR_free",
            clear_list: "SoapySDRKwargsList_clear",
            list: "SoapySDRDevice_enumerateStrArgs",
            make: "SoapySDRDevice_makeStrArgs",
            unmake: "SoapySDRDevice_unmake",
            name: "SoapySDRDevice_getHardwareKey",
            frequencies: "SoapySDRDevice_getFrequencyRange",
            rates: "SoapySDRDevice_getSampleRateRange",
            widths: "SoapySDRDevice_getBandwidthRange",
            gains: "SoapySDRDevice_getGainRange",
            has_auto_gain: "SoapySDRDevice_hasGainMode",
            set_auto_gain: "SoapySDRDevice_setGainMode",
            set_gain: "SoapySDRDevice_setGain",
            set_frequency: "SoapySDRDevice_setFrequency",
            set_rate: "SoapySDRDevice_setSampleRate",
            set_width: "SoapySDRDevice_setBandwidth",
            open_stream: "SoapySDRDevice_setupStream",
            close_stream: "SoapySDRDevice_closeStream",
            begin: "SoapySDRDevice_activateStream",
            end: "SoapySDRDevice_deactivateStream",
            read: "SoapySDRDevice_readStream",
        }
    )?;
    // SAFETY: The function returns a text that is always there.
    let version = unsafe { text((api.version)()) };
    version.starts_with(VERSION).then_some((api, library))
});

static SEARCH: Search = Search::new();
static USERS: LazyLock<Users> = LazyLock::new(Users::default);

pub(crate) fn list() -> Vec<Stick> {
    SEARCH.found(!USERS.is_empty(), || match &*API {
        Some((api, _)) => found(api),
        None => Vec::new(),
    })
}

pub(crate) fn connect(wanted: Option<&str>) -> io::Result<Receiver> {
    let Some((api, _)) = &*API else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "SoapySDR 0.8 is not installed on this computer",
        ));
    };
    start(*api, wanted, USERS.clone())
}

/// SAFETY: `text` must be null or a text that ends with a zero.
unsafe fn text(text: *const c_char) -> String {
    match text.is_null() {
        true => String::new(),
        false => unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned(),
    }
}

/// The receivers that SoapySDR finds and the app does not know by itself.
fn found(api: &Api) -> Vec<Stick> {
    let mut count = 0;
    // SAFETY: The library fills a list of this length, which is only read before it is given back.
    unsafe {
        let list = (api.list)(c"".as_ptr(), &mut count);
        if list.is_null() {
            return Vec::new();
        }
        let sticks = std::slice::from_raw_parts(list, count)
            .iter()
            .filter_map(|words| {
                let word = |list: *mut *mut c_char, i| text(*list.add(i));
                let pairs = (0..words.count).map(|i| (word(words.keys, i), word(words.values, i)));
                stick(&pairs.collect::<Vec<_>>())
            })
            .collect();
        (api.clear_list)(list, count);
        sticks
    }
}

/// A receiver as SoapySDR describes it, with what is needed to find it again.
fn stick(pairs: &[(String, String)]) -> Option<Stick> {
    let get = |key: &str| {
        let pair = pairs.iter().find(|(k, v)| k == key && !v.is_empty());
        pair.map(|(_, value)| value.as_str())
    };
    let driver = get("driver")?;
    if LEFT_OUT.contains(&driver) {
        return None;
    }
    let mut address = format!("usb:{KIND}/driver={driver}");
    // One of these is enough, and a comma would begin the next pair.
    let certain = ["serial", "uri", "addr", "device_id"].into_iter();
    let certain = certain.filter_map(|key| Some((key, get(key)?)));
    if let Some((key, value)) = { certain }.find(|(_, value)| !value.contains([',', '='])) {
        address += &format!(",{key}={value}");
    }
    Some(Stick {
        name: get("label").or(get("product")).unwrap_or(driver).into(),
        address,
    })
}

/// An open receiver. The last who uses it closes it.
struct Open {
    api: Api,
    device: *mut Device,
    stream: *mut Stream,
    closed: AtomicBool,
    _user: Users,
}

// SAFETY: SoapySDR lets one thread read samples while another one changes settings.
unsafe impl Send for Open {}
unsafe impl Sync for Open {}

impl Open {
    fn check(&self, result: c_int) -> io::Result<()> {
        match result {
            0 => Ok(()),
            _ => Err(problem(&self.api)),
        }
    }

    fn ranges(&self, ask: Ranges) -> Vec<Range> {
        let mut count = 0;
        // SAFETY: The device is open. The list has this length and is given back.
        unsafe {
            let list = ask(self.device, RECEIVE, FIRST_CHANNEL, &mut count);
            if list.is_null() {
                return Vec::new();
            }
            let ranges = std::slice::from_raw_parts(list, count).to_vec();
            (self.api.free)(list.cast());
            ranges
        }
    }

    fn set_gain(&self, db: f64) -> io::Result<()> {
        // SAFETY: The device is open.
        self.check(unsafe { (self.api.set_gain)(self.device, RECEIVE, FIRST_CHANNEL, db) })
    }

    fn set_auto_gain(&self, on: bool) -> io::Result<()> {
        // SAFETY: The device is open.
        self.check(unsafe { (self.api.set_auto_gain)(self.device, RECEIVE, FIRST_CHANNEL, on) })
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: Nobody else has these any more.
        unsafe {
            if !self.stream.is_null() {
                (self.api.end)(self.device, self.stream, 0, 0);
                (self.api.close_stream)(self.device, self.stream);
            }
            (self.api.unmake)(self.device);
        }
    }
}

fn problem(api: &Api) -> io::Error {
    // SAFETY: The function returns a text of this thread, which is copied at once.
    let reason = unsafe { text((api.last_error)()) };
    io::Error::other(match reason.is_empty() {
        true => "SoapySDR: the radio does not work".into(),
        false => format!("SoapySDR: {reason}"),
    })
}

fn is_in(ranges: &[Range], x: f64) -> bool {
    ranges
        .iter()
        .any(|r| (r.lowest - 0.5..=r.highest + 0.5).contains(&x))
}

/// What the rates of a receiver can be used for. It should run faster than needed, because the edges of its band are bad.
fn choose_rates(ranges: &[Range]) -> Vec<Offer> {
    let mut all = Vec::new();
    for made in MADE {
        let enough = f64::from(made) * 1.25;
        // Multiples are the least work.
        let multiple = (2..=8).map(|n| f64::from(made * n));
        let given = { multiple }
            .find(|rate| is_in(ranges, *rate))
            .or_else(|| {
                let fits = |r: &&Range| r.highest >= enough;
                let lowest = ranges.iter().filter(fits).map(|r| r.lowest.max(enough));
                lowest.min_by(f64::total_cmp)
            })
            // The filter needs numbers that have something in common.
            .map(|rate| (rate / 100.0).round() * 100.0);
        if let Some(given) = given.filter(|rate| *rate < 65e6) {
            all.push(Offer {
                given: given as u32,
                made,
                width: made,
            });
        }
    }
    if all.is_empty() {
        let highest: Vec<u32> = ranges.iter().map(|r| r.highest as u32).collect();
        all = offers(&highest, 0.9);
    }
    all
}

/// What both halves know.
struct Shared {
    offer: Offer,
    auto: Option<AutoGain>,
}

struct Common {
    open: Open,
    shared: Mutex<Shared>,
    /// In dB, lowest first.
    gains: Vec<f64>,
    has_auto_gain: bool,
}

impl Common {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn start(api: Api, wanted: Option<&str>, user: Users) -> io::Result<Receiver> {
    let wanted = match wanted {
        Some(wanted) => wanted.to_string(),
        None => {
            let first = found(&api).into_iter().next();
            let first = first.ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "SoapySDR finds no other radio")
            })?;
            let prefix = format!("usb:{KIND}/");
            first.address.trim_start_matches(&prefix).to_string()
        }
    };
    let wanted = CString::new(wanted)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid address"))?;
    // SAFETY: The text ends with a zero.
    let device = unsafe { (api.make)(wanted.as_ptr()) };
    if device.is_null() {
        return Err(problem(&api));
    }
    let mut open = Open {
        api,
        device,
        stream: std::ptr::null_mut(),
        closed: AtomicBool::new(false),
        _user: user,
    };
    let frequencies = open.ranges(api.frequencies);
    let offers = choose_rates(&open.ranges(api.rates));
    if frequencies.is_empty() || offers.is_empty() {
        return Err(io::Error::other(
            "SoapySDR: this radio cannot receive or does not say what it can do",
        ));
    }
    // SAFETY: The device is open, and the text is given back.
    let (name, gain, has_auto_gain) = unsafe {
        let key = (api.name)(device);
        let name = text(key);
        (api.free)(key.cast());
        (
            name,
            (api.gains)(device, RECEIVE, FIRST_CHANNEL),
            (api.has_auto_gain)(device, RECEIVE, FIRST_CHANNEL),
        )
    };
    let span = (gain.highest - gain.lowest).max(0.0);
    let steps = (span / gain.step.max(1.0)) as usize;
    let steps = steps.clamp(1, MOST_STEPS);
    let gains: Vec<f64> = (0..=steps)
        .map(|i| gain.lowest + span * i as f64 / steps as f64)
        .collect();
    let info = ReceiverInfo {
        name: match name.is_empty() {
            true => "SoapySDR".into(),
            false => format!("{name} (SoapySDR)"),
        },
        gains: gains.iter().map(|g| (g * 10.0).round() as i32).collect(),
        gain_count: gains.len(),
        range: (
            frequencies
                .iter()
                .fold(f64::MAX, |low, r| low.min(r.lowest))
                .max(0.0),
            frequencies.iter().fold(0.0, |high, r| high.max(r.highest)),
        ),
        fixed: None,
        bypass: false,
        gain_is_fixed: span == 0.0 && !has_auto_gain,
        rates: offers::rates(&offers),
        is_shared: false,
    };
    // The rate has to be known before the stream is opened.
    let offer = offers[0];
    set_rate(&open, offer)?;
    let channel = FIRST_CHANNEL;
    // SAFETY: The device is open. Receiving on the first channel needs no more words.
    unsafe {
        let format = COMPLEX_FLOATS.as_ptr();
        open.stream = (api.open_stream)(device, RECEIVE, format, &channel, 1, null());
        if open.stream.is_null() {
            return Err(problem(&api));
        }
        open.check((api.begin)(device, open.stream, 0, 0, 0))?;
    }
    let common = Arc::new(Common {
        open,
        shared: Mutex::new(Shared { offer, auto: None }),
        gains,
        has_auto_gain,
    });
    let mut control = SoapyControl {
        common: common.clone(),
        offers,
        range: info.range,
    };
    control.set_gain(Gain::Auto)?;
    Ok(Receiver {
        info,
        stream: Box::new(SoapyStream {
            common,
            wide: Vec::new(),
            narrower: (offer, Narrower::new(offer.given, offer.made)),
        }),
        control: Box::new(control),
    })
}

fn set_rate(open: &Open, offer: Offer) -> io::Result<()> {
    let width = f64::from(offer.made);
    let widths = open.ranges(open.api.widths);
    let fitting = widths.iter().filter(|r| r.highest >= width);
    let width = { fitting }
        .map(|r| r.lowest.max(width))
        .min_by(f64::total_cmp);
    // SAFETY: The device is open.
    unsafe {
        let rate = f64::from(offer.given);
        open.check((open.api.set_rate)(
            open.device,
            RECEIVE,
            FIRST_CHANNEL,
            rate,
        ))?;
        // Many have no filter to set, and it is only for the better.
        if let Some(width) = width {
            (open.api.set_width)(open.device, RECEIVE, FIRST_CHANNEL, width);
        }
    }
    Ok(())
}

struct SoapyStream {
    common: Arc<Common>,
    wide: Vec<Complex32>,
    narrower: (Offer, Narrower),
}

impl SoapyStream {
    /// Waits for samples and puts them into `wide`.
    fn wait(&mut self) -> io::Result<()> {
        let open = &self.common.open;
        let mut waited = Duration::ZERO;
        loop {
            if open.closed.load(Relaxed) {
                return Err(io::Error::other("closed"));
            }
            self.wide.resize(BLOCK, Complex32::ZERO);
            let (mut flags, mut time) = (0, 0);
            let buffer: *mut c_void = self.wide.as_mut_ptr().cast();
            // SAFETY: The buffer has room for this many samples.
            let count = unsafe {
                (open.api.read)(
                    open.device,
                    open.stream,
                    &buffer,
                    BLOCK,
                    &mut flags,
                    &mut time,
                    PATIENCE.as_micros() as c_long,
                )
            };
            match count {
                1.. => {
                    self.wide.truncate(count as usize);
                    return Ok(());
                }
                OVERFLOW => {}
                0 | TIMED_OUT => {
                    waited += PATIENCE;
                    if waited >= SILENCE {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "the radio stopped sending samples",
                        ));
                    }
                }
                _ => return Err(problem(&open.api)),
            }
        }
    }
}

impl SampleStream for SoapyStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        samples.clear();
        while samples.is_empty() {
            self.wait()?;
            let mut shared = self.common.shared();
            let offer = shared.offer;
            if let Some(auto) = &mut shared.auto
                && let Some(step) = auto.see(&self.wide, offer.given)
            {
                self.common.open.set_gain(self.common.gains[step])?;
            }
            drop(shared);
            if self.narrower.0 != offer {
                self.narrower = (offer, Narrower::new(offer.given, offer.made));
            }
            self.narrower.1.process(&self.wide, samples);
        }
        Ok(())
    }
}

struct SoapyControl {
    common: Arc<Common>,
    offers: Vec<Offer>,
    range: (f64, f64),
}

impl Control for SoapyControl {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let open = &self.common.open;
        let hz = (hz as f64).clamp(self.range.0, self.range.1);
        // SAFETY: The device is open. No more words are needed.
        open.check(unsafe {
            (open.api.set_frequency)(open.device, RECEIVE, FIRST_CHANNEL, hz, null())
        })
    }

    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()> {
        let offer = offers::choose(&self.offers, rate);
        let mut shared = self.common.shared();
        if shared.offer.given != offer.given {
            set_rate(&self.common.open, offer)?;
        }
        shared.offer = offer;
        Ok(())
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        let common = &self.common;
        let mut shared = common.shared();
        let last = common.gains.len() - 1;
        let step = match gain {
            Gain::Auto if common.has_auto_gain => return common.open.set_auto_gain(true),
            Gain::Auto if shared.auto.is_some() => return Ok(()),
            Gain::Auto => {
                shared.auto = Some(AutoGain::new(last + 1, last / 2));
                last / 2
            }
            Gain::Step(step) => {
                shared.auto = None;
                step.min(last)
            }
        };
        if common.has_auto_gain {
            common.open.set_auto_gain(false)?;
        }
        common.open.set_gain(common.gains[step])
    }

    fn close(&mut self) {
        // The stream ends when the reading thread has let go of it too.
        self.common.open.closed.store(true, Relaxed);
    }
}

impl Drop for SoapyControl {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// A made-up library with one device, which writes down what it is told.
    mod fake {
        use super::*;

        thread_local! {
            /// Each test has its own.
            pub static TOLD: Cell<Vec<String>> = const { Cell::new(Vec::new()) };
            pub static READS: Cell<usize> = const { Cell::new(0) };
        }

        pub fn tell(what: String) {
            let mut all = TOLD.take();
            all.push(what);
            TOLD.set(all);
        }

        fn own(text: &str) -> *mut c_char {
            CString::new(text).unwrap().into_raw()
        }

        unsafe extern "C" fn version() -> *const c_char {
            c"0.8".as_ptr()
        }
        unsafe extern "C" fn last_error() -> *const c_char {
            c"no such device".as_ptr()
        }
        unsafe extern "C" fn free(what: *mut c_void) {
            // Tests are short, so nothing has to be given back.
            assert!(!what.is_null());
        }
        unsafe extern "C" fn clear_list(_: *mut Words, count: usize) {
            tell(format!("clear {count}"));
        }
        unsafe extern "C" fn list(_: *const c_char, count: *mut usize) -> *mut Words {
            let words = |pairs: &[(&str, &str)]| Words {
                count: pairs.len(),
                keys: Vec::leak(pairs.iter().map(|p| own(p.0)).collect()).as_mut_ptr(),
                values: Vec::leak(pairs.iter().map(|p| own(p.1)).collect()).as_mut_ptr(),
            };
            let all = vec![
                words(&[("driver", "rtlsdr"), ("serial", "1")]),
                words(&[
                    ("driver", "lime"),
                    ("label", "LimeSDR Mini"),
                    ("serial", "1D"),
                ]),
            ];
            unsafe { *count = all.len() };
            Vec::leak(all).as_mut_ptr()
        }
        unsafe extern "C" fn make(wanted: *const c_char) -> *mut Device {
            let wanted = unsafe { text(wanted) };
            tell(format!("make {wanted}"));
            match wanted.contains("lime") {
                true => std::ptr::without_provenance_mut(8),
                false => std::ptr::null_mut(),
            }
        }
        unsafe extern "C" fn unmake(_: *mut Device) -> c_int {
            tell("unmake".into());
            0
        }
        unsafe extern "C" fn name(_: *const Device) -> *mut c_char {
            own("LimeSDR")
        }
        fn ranges(all: &[(f64, f64)], count: *mut usize) -> *mut Range {
            unsafe { *count = all.len() };
            let range = |(lowest, highest): &(f64, f64)| Range {
                lowest: *lowest,
                highest: *highest,
                step: 0.0,
            };
            Vec::leak(all.iter().map(range).collect()).as_mut_ptr()
        }
        unsafe extern "C" fn frequencies(
            _: *const Device,
            _: c_int,
            _: usize,
            count: *mut usize,
        ) -> *mut Range {
            ranges(&[(30e6, 1e9), (1e9, 3.5e9)], count)
        }
        unsafe extern "C" fn rates(
            _: *const Device,
            _: c_int,
            _: usize,
            count: *mut usize,
        ) -> *mut Range {
            ranges(&[(100e3, 30.72e6)], count)
        }
        unsafe extern "C" fn widths(
            _: *const Device,
            _: c_int,
            _: usize,
            count: *mut usize,
        ) -> *mut Range {
            ranges(&[(1.5e6, 1.5e6), (5e6, 28e6)], count)
        }
        unsafe extern "C" fn gains(_: *const Device, _: c_int, _: usize) -> Range {
            Range {
                lowest: -12.0,
                highest: 61.0,
                step: 0.0,
            }
        }
        unsafe extern "C" fn has_auto_gain(_: *const Device, _: c_int, _: usize) -> bool {
            false
        }
        unsafe extern "C" fn set_auto_gain(_: *mut Device, _: c_int, _: usize, _: bool) -> c_int {
            -5
        }
        unsafe extern "C" fn set_gain(_: *mut Device, _: c_int, _: usize, db: f64) -> c_int {
            tell(format!("gain {db:.0}"));
            0
        }
        unsafe extern "C" fn set_frequency(
            _: *mut Device,
            way: c_int,
            channel: usize,
            hz: f64,
            words: *const Words,
        ) -> c_int {
            assert!(words.is_null());
            tell(format!("frequency {way} {channel} {hz}"));
            0
        }
        unsafe extern "C" fn set_rate(_: *mut Device, _: c_int, _: usize, rate: f64) -> c_int {
            tell(format!("rate {rate}"));
            0
        }
        unsafe extern "C" fn set_width(_: *mut Device, _: c_int, _: usize, width: f64) -> c_int {
            tell(format!("width {width}"));
            0
        }
        unsafe extern "C" fn open_stream(
            _: *mut Device,
            way: c_int,
            format: *const c_char,
            channels: *const usize,
            count: usize,
            _: *const Words,
        ) -> *mut Stream {
            let (format, channel) = unsafe { (text(format), *channels) };
            tell(format!("open {way} {format} {channel} {count}"));
            std::ptr::without_provenance_mut(16)
        }
        unsafe extern "C" fn close_stream(_: *mut Device, _: *mut Stream) -> c_int {
            tell("close".into());
            0
        }
        unsafe extern "C" fn begin(
            _: *mut Device,
            _: *mut Stream,
            _: c_int,
            _: c_longlong,
            _: usize,
        ) -> c_int {
            tell("begin".into());
            0
        }
        unsafe extern "C" fn end(_: *mut Device, _: *mut Stream, _: c_int, _: c_longlong) -> c_int {
            tell("end".into());
            0
        }
        /// First says that samples were lost and then sends a steady level, until the device is gone.
        unsafe extern "C" fn read(
            _: *mut Device,
            _: *mut Stream,
            buffers: *const *mut c_void,
            count: usize,
            _: *mut c_int,
            _: *mut c_longlong,
            _: c_long,
        ) -> c_int {
            READS.set(READS.get() + 1);
            match READS.get() {
                1 => OVERFLOW,
                2..100 => {
                    let samples = unsafe {
                        std::slice::from_raw_parts_mut((*buffers).cast::<Complex32>(), count / 2)
                    };
                    samples.fill(Complex32::new(0.5, -0.25));
                    samples.len() as c_int
                }
                _ => -2,
            }
        }

        pub const API: Api = Api {
            version,
            last_error,
            free,
            clear_list,
            list,
            make,
            unmake,
            name,
            frequencies,
            rates,
            widths,
            gains,
            has_auto_gain,
            set_auto_gain,
            set_gain,
            set_frequency,
            set_rate,
            set_width,
            open_stream,
            close_stream,
            begin,
            end,
            read,
        };
    }

    #[test]
    fn lists_what_the_app_does_not_know_by_itself() {
        let lime = Stick {
            name: "LimeSDR Mini".into(),
            address: "usb:soapy/driver=lime,serial=1D".into(),
        };
        assert_eq!(found(&fake::API), [lime]);
        assert_eq!(fake::TOLD.take(), ["clear 2"]);
        let pair = |key: &str, value: &str| (key.to_string(), value.to_string());
        let odd = stick(&[
            pair("serial", "a,b"),
            pair("driver", "uhd"),
            pair("addr", "10.0.0.2"),
        ]);
        let odd = odd.unwrap();
        assert_eq!(odd.address, "usb:soapy/driver=uhd,addr=10.0.0.2");
        assert_eq!(odd.name, "uhd");
        assert_eq!(stick(&[pair("label", "a")]), None);
    }

    #[test]
    fn receives() {
        let users = Users::default();
        let mut receiver = start(fake::API, None, users.clone()).unwrap();
        assert!(!users.is_empty());
        let info = &receiver.info;
        assert_eq!(info.name, "LimeSDR (SoapySDR)");
        assert_eq!(info.range, (30e6, 3.5e9));
        assert_eq!(info.gain_count, 31);
        assert_eq!((info.gains[0], info.gains[30]), (-120, 610));
        assert_eq!(info.rates.last().unwrap().rate, 2_400_000);
        let told = fake::TOLD.take();
        assert_eq!(
            told,
            [
                "clear 2",
                "make driver=lime,serial=1D",
                "rate 960000",
                "width 1500000",
                "open 1 CF32 0 1",
                "begin",
                "gain 24"
            ]
        );
        let control = &mut receiver.control;
        control.set_sample_rate(2_400_000).unwrap();
        control.set_frequency(145_000_000).unwrap();
        control.set_gain(Gain::Step(30)).unwrap();
        assert_eq!(
            fake::TOLD.take(),
            [
                "rate 4800000",
                "width 5000000",
                "frequency 1 0 145000000",
                "gain 61"
            ]
        );
        let mut samples = Vec::new();
        for _ in 0..3 {
            receiver.stream.read(&mut samples).unwrap();
            assert_eq!(samples.len(), BLOCK / 4);
        }
        assert!((samples[500] - Complex32::new(0.5, -0.25)).norm() < 1e-3);
        while receiver.stream.read(&mut samples).is_ok() {}
        let error = receiver.stream.read(&mut samples).unwrap_err();
        assert_eq!(error.to_string(), "SoapySDR: no such device");
        receiver.control.close();
        let error = receiver.stream.read(&mut samples).unwrap_err();
        assert_eq!(error.to_string(), "closed");
        drop(receiver.control);
        assert!(fake::TOLD.take().is_empty(), "the other half still reads");
        drop(receiver.stream);
        assert_eq!(fake::TOLD.take(), ["end", "close", "unmake"]);
        assert!(users.is_empty());
    }

    #[test]
    fn says_what_is_wrong() {
        let error = start(fake::API, Some("driver=usrp"), Users::default());
        assert_eq!(error.err().unwrap().to_string(), "SoapySDR: no such device");
        assert!(start(fake::API, Some("a\0b"), Users::default()).is_err());
    }

    #[test]
    fn makes_the_best_of_the_rates() {
        let at = |lowest: f64, highest: f64| Range {
            lowest,
            highest,
            step: 0.0,
        };
        let chosen = |ranges: &[Range]| {
            let all = choose_rates(ranges);
            all.iter().map(|o| (o.given, o.made)).collect::<Vec<_>>()
        };
        assert_eq!(
            chosen(&[at(2.083_334e6, 61.44e6)]),
            [
                (2_400_000, 480_000),
                (2_880_000, 960_000),
                (3_840_000, 1_920_000),
                (4_800_000, 2_400_000)
            ]
        );
        let fixed = [at(1e6, 1e6), at(2.5e6, 2.5e6), at(10e6, 10e6)];
        assert_eq!(
            chosen(&fixed),
            [
                (1_000_000, 480_000),
                (2_500_000, 960_000),
                (2_500_000, 1_920_000),
                (10_000_000, 2_400_000)
            ]
        );
        assert_eq!(chosen(&[at(192e3, 192e3)]), [(192_000, 480_000)]);
        assert_eq!(chosen(&[]), []);
    }
}
