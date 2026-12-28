// SPDX-License-Identifier: MPL-2.0

//! Receivers that give their signal as sound with I and Q: a SoftRock or a FUNcube at a sound card, or another program that writes into
//! a pipe. Many older stations on the web are built with these.
//!
//! The address is `iq:`, the device, and what cannot be asked: `iq:hw:1,0?center=7050&rate=96000`. A device that begins with `/` is a pipe with
//! 16-bit samples, the others are sound cards as the program `arecord` of ALSA calls them. The middle is in kHz. `swap` exchanges I and Q,
//! and with `mono` the signal has only one channel, which begins at `center`.
//!
//! Such a radio stands where its crystal or another program has put it, so it cannot be tuned here.

use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use num_complex::Complex32;

use crate::offers::{self, Offer, offers};
use crate::resample::Resampler;
use crate::{Control, Gain, Reach, Receiver, ReceiverInfo, SampleStream};

const START: &str = "iq:";
/// Sound cards have a filter at the edge.
const GOOD_PART: f64 = 0.92;
/// Samples per second that make sense.
const RATES: std::ops::RangeInclusive<u32> = 8_000..=2_400_000;
/// Without a sample for so long the radio counts as lost.
const PATIENCE: Duration = Duration::from_secs(4);
/// Between two looks into an empty pipe.
const NAP: Duration = Duration::from_millis(5);
/// Of this many seconds is a block.
const BLOCK: f64 = 0.01;

/// What an address says.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub device: String,
    /// Middle of the band, or its lower edge with `mono`, in Hz.
    pub center: f64,
    pub rate: u32,
    pub swap: bool,
    pub mono: bool,
}

impl Plan {
    pub fn address(&self) -> String {
        let (device, khz, rate) = (&self.device, self.center / 1e3, self.rate);
        let swap = if self.swap { "&swap" } else { "" };
        let mono = if self.mono { "&mono" } else { "" };
        format!("{START}{device}?center={khz}&rate={rate}{swap}{mono}")
    }

    /// `None` if the address is of another kind.
    pub fn read(address: &str) -> Option<Result<Self, &'static str>> {
        let rest = address.trim().strip_prefix(START)?;
        let wrong = "the address of such a radio looks like iq:hw:1,0?center=7050&rate=96000";
        Some(Self::wishes(rest).ok_or(wrong))
    }

    fn wishes(rest: &str) -> Option<Self> {
        let (device, wishes) = rest.split_once('?')?;
        let mut plan = Self {
            device: device.into(),
            center: 0.0,
            rate: 0,
            swap: false,
            mono: false,
        };
        for wish in wishes.split('&') {
            match wish.split_once('=') {
                Some(("center", khz)) => {
                    let khz = khz.parse::<f64>().ok();
                    plan.center = khz.filter(|k| k.is_finite() && *k >= 0.0)? * 1e3;
                }
                Some(("rate", rate)) => plan.rate = rate.parse().ok()?,
                None if wish == "swap" => plan.swap = true,
                None if wish == "mono" => plan.mono = true,
                _ => return None,
            }
        }
        // A name that begins with "-" would be an option of the other program.
        let is_fine = !device.is_empty() && !device.starts_with('-');
        (is_fine && RATES.contains(&plan.rate)).then_some(plan)
    }

    /// The real middle of what arrives, and how wide it is.
    fn band(&self) -> (f64, u32) {
        match self.mono {
            true => (self.center + f64::from(self.rate) / 4.0, self.rate / 2),
            false => (self.center, self.rate),
        }
    }
}

pub fn is_address(address: &str) -> bool {
    address.trim().starts_with(START)
}

pub(crate) fn connect(address: &str) -> io::Result<Receiver> {
    let invalid = |why| io::Error::new(io::ErrorKind::InvalidInput, why);
    let plan = Plan::read(address).unwrap_or(Err("this is no such radio"));
    let plan = plan.map_err(invalid)?;
    let (center, width) = plan.band();
    let offers = offers(&[width], GOOD_PART);
    let offer = offers[0];
    if !Resampler::is_possible(offer.given.into(), offer.made.into()) {
        return Err(invalid("this sample rate cannot be used"));
    }
    let closed = Arc::<AtomicBool>::default();
    let (source, child) = open(&plan)?;
    let child = Arc::new(Mutex::new(child));
    let half = f64::from(offer.width) / 2.0;
    let reach = Reach {
        centers: (center, center),
        range: ((center - half).max(0.0), center + half),
        gain_is_fixed: true,
        width: Some(offer.width),
    };
    Ok(Receiver {
        info: ReceiverInfo {
            name: match plan.device.starts_with('/') {
                true => "Radio at a pipe".into(),
                false => "Radio at the sound card".into(),
            },
            gains: Vec::new(),
            gain_count: 1,
            range: reach.range,
            fixed: None,
            bypass: false,
            gain_is_fixed: true,
            rates: offers::rates(&offers),
            is_shared: false,
        },
        stream: Box::new(IqStream {
            source,
            reader: Reader::new(&plan, offer),
            closed: closed.clone(),
        }),
        control: Box::new(IqControl {
            closed,
            child,
            reach,
        }),
    })
}

type Source = Box<dyn Read + Send>;

fn open(plan: &Plan) -> io::Result<(Source, Option<Child>)> {
    if plan.device.starts_with('/') {
        return Ok((Box::new(pipe(&PathBuf::from(&plan.device))?), None));
    }
    let channels = if plan.mono { "1" } else { "2" };
    let rate = plan.rate.to_string();
    let child = Command::new("arecord")
        .args([
            "-q", "-t", "raw", "-f", "S16_LE", "-c", channels, "-r", &rate,
        ])
        .args(["-D", &plan.device])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = child.map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => io::Error::new(
            e.kind(),
            "the program arecord is missing, it is in alsa-utils",
        ),
        _ => e,
    })?;
    let sound = child.stdout.take();
    let sound = sound.ok_or(io::Error::other("the sound card gives no sound"))?;
    Ok((Box::new(sound), Some(child)))
}

/// Opens it without waiting for the program at the other end.
fn pipe(path: &std::path::Path) -> io::Result<std::fs::File> {
    let mut how = std::fs::OpenOptions::new();
    how.read(true);
    #[cfg(any(target_os = "linux", target_os = "android"))]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut how, 0o4000);
    #[cfg(target_vendor = "apple")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut how, 0x4);
    how.open(path)
}

/// Makes a signal of the bytes.
struct Reader {
    swap: bool,
    mono: bool,
    bytes: Vec<u8>,
    /// Bytes that are only a part of a sample.
    left: Vec<u8>,
    /// Puts the middle of a signal with one channel to zero: a turn has four steps.
    turn: usize,
    /// Leaves only one side of it.
    half: Option<Resampler>,
    resampler: Resampler,
    wide: Vec<Complex32>,
    slim: Vec<Complex32>,
}

impl Reader {
    fn new(plan: &Plan, offer: Offer) -> Self {
        let size = if plan.mono { 2 } else { 4 };
        let samples = (f64::from(plan.rate) * BLOCK) as usize;
        Self {
            swap: plan.swap,
            mono: plan.mono,
            bytes: vec![0; samples.max(64) * size],
            left: Vec::new(),
            turn: 0,
            half: plan.mono.then(|| Resampler::new(2, 1)),
            resampler: Resampler::new(offer.given.into(), offer.made.into()),
            wide: Vec::new(),
            slim: Vec::new(),
        }
    }

    fn take(&mut self, count: usize, samples: &mut Vec<Complex32>) {
        self.left.extend_from_slice(&self.bytes[..count]);
        let level = |a: u8, b: u8| f32::from(i16::from_le_bytes([a, b])) / 32_768.0;
        self.wide.clear();
        if self.mono {
            let (pairs, _) = self.left.as_chunks::<2>();
            for p in pairs {
                // The signal is on both sides of zero. Turned by a quarter of the rate, its upper side is in the middle.
                let x = 2.0 * level(p[0], p[1]);
                self.wide.push(match self.turn {
                    0 => Complex32::new(x, 0.0),
                    1 => Complex32::new(0.0, -x),
                    2 => Complex32::new(-x, 0.0),
                    _ => Complex32::new(0.0, x),
                });
                self.turn = (self.turn + 1) % 4;
            }
        } else {
            let (pairs, _) = self.left.as_chunks::<4>();
            let swap = self.swap;
            self.wide.extend(pairs.iter().map(|p| {
                let (i, q) = (level(p[0], p[1]), level(p[2], p[3]));
                match swap {
                    true => Complex32::new(q, i),
                    false => Complex32::new(i, q),
                }
            }));
        }
        let size = if self.mono { 2 } else { 4 };
        self.left.drain(..self.left.len() / size * size);
        match &mut self.half {
            Some(half) => {
                self.slim.clear();
                half.process(&self.wide, &mut self.slim);
                self.resampler.process(&self.slim, samples);
            }
            None => self.resampler.process(&self.wide, samples),
        }
    }
}

struct IqStream {
    source: Source,
    reader: Reader,
    closed: Arc<AtomicBool>,
}

impl SampleStream for IqStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        samples.clear();
        let since = Instant::now();
        while samples.is_empty() {
            if self.closed.load(Relaxed) {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            let count = match self.source.read(&mut self.reader.bytes) {
                Ok(count) => count,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => 0,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            if count == 0 {
                if since.elapsed() > PATIENCE {
                    let why = "nothing comes from this radio. Is it plugged in, and does the program that writes the pipe run?";
                    return Err(io::Error::new(io::ErrorKind::TimedOut, why));
                }
                // Another program writes in blocks, and may be started later.
                std::thread::sleep(NAP);
            }
            self.reader.take(count, samples);
        }
        Ok(())
    }
}

struct IqControl {
    closed: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    reach: Reach,
}

impl Control for IqControl {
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
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(mut child) = child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn reach(&self) -> Option<Reach> {
        Some(self.reach)
    }
}

impl Drop for IqControl {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;

    fn plan(swap: bool, mono: bool) -> Plan {
        Plan {
            device: "/tmp/pipe".into(),
            center: 7_050e3,
            rate: 96_000,
            swap,
            mono,
        }
    }

    #[test]
    fn reads_and_writes_addresses() {
        for plan in [plan(false, false), plan(true, false), plan(false, true)] {
            assert_eq!(Plan::read(&plan.address()), Some(Ok(plan)));
        }
        let card = Plan::read("iq:hw:1,0?center=7050.5&rate=48000&swap").unwrap();
        let card = card.unwrap();
        assert_eq!((card.device.as_str(), card.center), ("hw:1,0", 7_050_500.0));
        assert_eq!(Plan::read("usb"), None);
        for wrong in [
            "iq:",
            "iq:hw:1,0",
            "iq:?center=1&rate=48000",
            "iq:-x?center=1&rate=48000",
            "iq:a?center=x&rate=48000",
            "iq:a?center=1&rate=1",
            "iq:a?center=1&rate=48000&other",
        ] {
            assert!(Plan::read(wrong).unwrap().is_err(), "{wrong}");
        }
    }

    /// How strong the signal is at this many Hz from the middle.
    fn strength(samples: &[Complex32], rate: u32, hz: f64) -> f32 {
        let turned = samples.iter().enumerate().map(|(i, x)| {
            let turn = (hz * i as f64 / f64::from(rate)).fract() * -TAU;
            x * Complex32::from_polar(1.0, turn as f32)
        });
        turned.sum::<Complex32>().norm() / samples.len() as f32
    }

    #[test]
    fn a_tone_is_where_it_belongs() {
        // 10 kHz above the middle, or above the lower edge with one channel.
        let wave = |i: usize| (10_000.0 * i as f64 / 96_000.0).fract() * TAU;
        let pcm = |x: f64| ((x * 16_000.0) as i16).to_le_bytes();
        for (swap, mono, at) in [
            (false, false, 10_000.0),
            (true, false, -10_000.0),
            (false, true, 10_000.0 - 24_000.0),
        ] {
            let plan = plan(swap, mono);
            let (_, width) = plan.band();
            let offer = offers(&[width], GOOD_PART)[0];
            let mut reader = Reader::new(&plan, offer);
            let bytes: Vec<u8> = (0..48_000)
                .flat_map(|i| {
                    let (i, q) = (pcm(wave(i).cos()), pcm(wave(i).sin()));
                    if mono { i.to_vec() } else { [i, q].concat() }
                })
                .collect();
            let mut samples = Vec::new();
            // Pipes give any number of bytes.
            for part in bytes.chunks(1_001) {
                reader.bytes[..part.len()].copy_from_slice(part);
                reader.take(part.len(), &mut samples);
            }
            let samples = &samples[20_000..];
            assert!((strength(samples, offer.made, at) - 0.49).abs() < 0.02);
            assert!(strength(samples, offer.made, -at) < 0.001);
        }
    }

    #[test]
    fn a_pipe_without_a_writer_can_be_closed() {
        let path = std::env::temp_dir().join(format!("sdr-iq-{}", std::process::id()));
        std::fs::write(&path, [0u8, 64, 0, 0].repeat(20_000)).unwrap();
        let mut plan = plan(false, false);
        plan.device = path.display().to_string();
        if !plan.device.starts_with('/') {
            return;
        }
        let mut radio = connect(&plan.address()).unwrap();
        assert_eq!(radio.info.rates[0].rate, 480_000);
        let reach = radio.control.reach().unwrap();
        assert_eq!(reach.centers, (7_050e3, 7_050e3));
        let mut samples = Vec::new();
        radio.stream.read(&mut samples).unwrap();
        assert!(!samples.is_empty());
        radio.control.close();
        assert!(radio.stream.read(&mut samples).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
