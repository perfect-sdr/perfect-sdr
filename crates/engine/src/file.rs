// SPDX-License-Identifier: MPL-2.0

//! Recordings: sound files that grow while they are written.

use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use perfect_sdr_dsp::{DecimatingFir, lowpass_taps};

use crate::facts::{self, Facts};
use crate::small::{Mp3Writer, OpusWriter, mp3_bits};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    Wav,
    /// Smaller, without loss.
    #[default]
    Flac,
    /// Much smaller, without what is hardly heard. These two know [`Making::bits`].
    Opus,
    Mp3,
}

/// How a recording is made.
#[derive(Clone, Debug, PartialEq)]
pub struct Making {
    pub format: Format,
    /// Bits per second.
    pub bits: u32,
    /// Samples per second that are kept of the sound: 48, 24, 16, 12 or 8 thousand. What lies above half of it is gone.
    pub rate: u32,
    /// The recording goes on in another file after this time, and before the file is larger than so many bytes.
    pub longest: Option<Duration>,
    pub largest: Option<u64>,
    /// Leaves out the sound while the squelch is closed.
    pub only_open: bool,
    /// Written into the file. The engine adds the frequency, the mode and the time.
    pub facts: Option<Facts>,
}

impl Default for Making {
    fn default() -> Self {
        Self {
            format: Format::default(),
            bits: 64_000,
            rate: 48_000,
            longest: None,
            largest: None,
            only_open: false,
            facts: None,
        }
    }
}

/// A recording that is being made.
#[derive(Clone, Debug, PartialEq)]
pub struct Recorded {
    /// The file that is written now.
    pub path: PathBuf,
    /// Of all files together.
    pub seconds: f64,
    /// Parts that are missing because the disk was too slow.
    pub lost: u64,
    /// How many files it is so far.
    pub files: u64,
    pub paused: bool,
}

/// So much may wait for the disk, or until the part before the start is written: seconds, and values in memory.
const WAITING: (f64, f64) = (30.0, 50e6);

/// What a recording begins with, from before it was started.
pub(crate) type Early = Box<dyn Iterator<Item = Vec<i16>> + Send>;

/// What a recording is called and where it goes. The names of its files are the time they begin and this.
#[derive(Clone)]
pub(crate) struct Place {
    pub folder: PathBuf,
    pub name: String,
    pub begin: SystemTime,
}

/// Writes files in a thread of its own, so that a slow disk does not disturb the sound.
pub(crate) struct Recorder {
    /// Values to be written, and how many were left out before them.
    blocks: Option<Sender<(u64, Vec<i16>)>>,
    thread: Option<JoinHandle<io::Result<()>>>,
    path: Arc<Mutex<PathBuf>>,
    files: Arc<AtomicU64>,
    /// Values per second, of all channels.
    speed: f64,
    values: u64,
    /// Values from before the start that are written, and values that wait.
    early: Arc<AtomicU64>,
    waiting: Arc<AtomicU64>,
    lost: u64,
    paused: bool,
    /// Left out since the last block that was written.
    skipped: u64,
    /// While the squelch is closed: so many values are still written.
    tail: Option<u64>,
}

/// So long a recording goes on after the squelch has closed, so that no short word is cut off.
const TAIL: f64 = 1.0;

impl Recorder {
    /// Creates the file and its folder. `name` has no ending. `past` is written first, while the present waits.
    pub fn start(
        folder: &Path,
        name: &str,
        format: Format,
        channels: u16,
        rate: u32,
        past: Early,
    ) -> io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let making = Making {
            format,
            rate,
            ..Default::default()
        };
        let writer = open(folder, name, &making, (channels, rate), UNIX_EPOCH)?;
        let place = Place {
            folder: folder.into(),
            name: String::new(),
            begin: UNIX_EPOCH,
        };
        Self::run(place, making, writer, (channels, rate), past)
    }

    /// The same with everything that can be chosen. The names begin with the time.
    pub fn make(
        place: Place,
        making: Making,
        (channels, rate): (u16, u32),
        past: Early,
    ) -> io::Result<Self> {
        std::fs::create_dir_all(&place.folder)?;
        let mut making = making;
        // A band is always kept as it is, and other rates would need more than leaving out samples.
        if channels > 1 || !RATES.contains(&making.rate) || !rate.is_multiple_of(making.rate) {
            making.rate = rate;
        }
        let writer = place.open(&making, channels, place.begin)?;
        Self::run(place, making, writer, (channels, rate), past)
    }

    fn run(
        place: Place,
        making: Making,
        (path, writer): (PathBuf, Box<dyn Writer>),
        (channels, rate): (u16, u32),
        past: Early,
    ) -> io::Result<Self> {
        let (blocks, inbox) = channel::<(u64, Vec<i16>)>();
        let (early, waiting) = (Arc::<AtomicU64>::default(), Arc::<AtomicU64>::default());
        let (early2, waiting2) = (early.clone(), waiting.clone());
        let path = Arc::new(Mutex::new(path));
        let files = Arc::new(AtomicU64::new(1));
        let speed = rate as f64 * channels as f64;
        let mut parts = Parts {
            thinner: (making.rate != rate).then(|| Thinner::new(rate, making.rate)),
            place,
            making,
            channels,
            writer: Some(writer),
            path: path.clone(),
            files: files.clone(),
            written: 0,
            passed: 0.0,
        };
        let thread = std::thread::Builder::new()
            .name("sdr-record".into())
            .spawn(move || {
                for block in past {
                    parts.write(&block)?;
                    early2.fetch_add(block.len() as u64, Relaxed);
                }
                for (skipped, block) in inbox {
                    waiting2.fetch_sub(block.len() as u64, Relaxed);
                    parts.passed += skipped as f64 / speed;
                    parts.write(&block)?;
                }
                parts.finish()
            })?;
        Ok(Self {
            blocks: Some(blocks),
            thread: Some(thread),
            path,
            files,
            speed,
            values: 0,
            early,
            waiting,
            lost: 0,
            paused: false,
            skipped: 0,
            tail: None,
        })
    }

    /// While it is paused nothing is written, and the file goes on afterwards.
    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Whether the squelch is open, for recordings without the breaks.
    pub fn follow(&mut self, open: bool) {
        self.tail = match (open, self.tail) {
            (true, _) => None,
            (false, None) => Some((TAIL * self.speed) as u64),
            (false, tail) => tail,
        };
    }

    /// Fails with the reason if the file could not be written.
    pub fn push(&mut self, block: Vec<i16>) -> io::Result<()> {
        let Some(blocks) = &self.blocks else {
            return Ok(());
        };
        let count = block.len() as u64;
        let mut leave = self.paused;
        if let Some(tail) = &mut self.tail {
            leave |= *tail == 0;
            *tail = tail.saturating_sub(count);
        }
        let limit = (self.speed * WAITING.0).min(WAITING.1);
        if !leave && self.waiting.load(Relaxed) as f64 > limit {
            self.lost += 1;
            leave = true;
        }
        if leave {
            self.skipped += count;
            // A full disk or one that is gone is not only noticed when it goes on.
            return match self.thread.as_ref().is_some_and(JoinHandle::is_finished) {
                true => self.finish(),
                false => Ok(()),
            };
        }
        self.waiting.fetch_add(count, Relaxed);
        let skipped = std::mem::take(&mut self.skipped);
        if blocks.send((skipped, block)).is_err() {
            return self.finish();
        }
        self.values += count;
        Ok(())
    }

    /// Values that are not written yet.
    #[cfg(test)]
    pub fn waiting(&self) -> u64 {
        self.waiting.load(Relaxed)
    }

    pub fn state(&self) -> Recorded {
        let path = self.path.lock().unwrap_or_else(PoisonError::into_inner);
        Recorded {
            path: path.clone(),
            seconds: (self.early.load(Relaxed) + self.values) as f64 / self.speed,
            lost: self.lost,
            files: self.files.load(Relaxed),
            paused: self.paused || self.tail == Some(0),
        }
    }

    /// Takes no more, and tells whether the file is complete, so that [`Recorder::finish`] does not have to wait.
    pub fn end(&mut self) -> bool {
        self.blocks = None;
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Completes the file.
    pub fn finish(&mut self) -> io::Result<()> {
        self.blocks = None;
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(result)) => result,
            Some(Err(_)) => Err(io::Error::other("the recording stopped")),
            None => Ok(()),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

/// What [`Making::rate`] can be.
const RATES: [u32; 5] = [48_000, 24_000, 16_000, 12_000, 8_000];

/// The files of a recording, one after the other.
struct Parts {
    place: Place,
    making: Making,
    channels: u16,
    thinner: Option<Thinner>,
    /// `None` between two files. The next one begins with the next value, or not at all.
    writer: Option<Box<dyn Writer>>,
    path: Arc<Mutex<PathBuf>>,
    files: Arc<AtomicU64>,
    /// Values in this file.
    written: u64,
    /// Seconds since the start, with what was left out.
    passed: f64,
}

impl Parts {
    fn write(&mut self, block: &[i16]) -> io::Result<()> {
        match self.thinner.take() {
            Some(mut thinner) => {
                let thin = thinner.take(block);
                self.thinner = Some(thinner);
                self.put(&thin)
            }
            None => self.put(block),
        }
    }

    fn put(&mut self, mut values: &[i16]) -> io::Result<()> {
        let channels = usize::from(self.channels);
        let speed = f64::from(self.making.rate) * channels as f64;
        // Of all channels together, or left and right would change places in the next file.
        let whole = |values: f64| (values as usize / channels).max(1) * channels;
        // A tenth of a second at most, so that the size is looked at often enough.
        let step = whole(speed / 10.0);
        let longest = self.making.longest.map(|l| whole(l.as_secs_f64() * speed));
        while !values.is_empty() {
            let left = longest.map_or(usize::MAX, |l| l - (self.written as usize).min(l));
            let count = values.len().min(step).min(left);
            let (part, rest) = values.split_at(count);
            let full = self.making.largest.is_some_and(|largest| {
                let size = self.writer.as_ref().map_or(0, |w| w.bytes());
                self.written > 0 && size + 2 * count as u64 > largest
            });
            if count == 0 || full {
                self.close()?;
                self.written = 0;
                continue;
            }
            if self.writer.is_none() {
                let begin = self.place.begin + Duration::from_secs_f64(self.passed);
                let (path, writer) = self.place.open(&self.making, self.channels, begin)?;
                *self.path.lock().unwrap_or_else(PoisonError::into_inner) = path;
                self.files.fetch_add(1, Relaxed);
                self.writer = Some(writer);
            }
            if let Some(writer) = &mut self.writer {
                writer.write(part)?;
            }
            self.written += count as u64;
            self.passed += count as f64 / speed;
            values = rest;
        }
        Ok(())
    }

    fn close(&mut self) -> io::Result<()> {
        self.writer.take().map_or(Ok(()), |mut w| w.finish())
    }

    fn finish(&mut self) -> io::Result<()> {
        if let Some(mut thinner) = self.thinner.take() {
            self.put(&thinner.end())?;
        }
        self.close()
    }
}

/// Keeps every so many samples, after taking out what would be wrong then.
struct Thinner {
    fir: DecimatingFir<f32>,
    /// Each sample is made from as many before as after it.
    half: usize,
    step: usize,
    /// So many of the next ones come from before the start.
    early: usize,
    /// Samples that came in and went out.
    taken: usize,
    given: usize,
}

impl Thinner {
    fn new(from: u32, to: u32) -> Self {
        let step = (from / to) as usize;
        let taps = lowpass_taps(from as f32, to as f32 * 0.46, to as f32 * 0.08);
        let half = taps.len() / 2;
        // A few zeros before the start put the middle of the filter on the first sample some time.
        let before = half.next_multiple_of(step);
        let mut fir = DecimatingFir::new(taps, step);
        let mut out = Vec::new();
        fir.process(&vec![0.0; before - half], &mut out);
        Self {
            fir,
            half,
            step,
            early: before / step - out.len(),
            taken: 0,
            given: 0,
        }
    }

    fn take(&mut self, values: &[i16]) -> Vec<i16> {
        self.taken += values.len();
        let values: Vec<f32> = values.iter().map(|v| f32::from(*v)).collect();
        let mut out = Vec::new();
        self.fir.process(&values, &mut out);
        let early = self.early.min(out.len());
        self.early -= early;
        self.given += out.len() - early;
        let rest = out.into_iter().skip(early);
        rest.map(|x| x.round() as i16).collect()
    }

    /// The samples that were waiting for those after them.
    fn end(&mut self) -> Vec<i16> {
        let missing = self.taken.div_ceil(self.step).saturating_sub(self.given);
        let mut out = self.take(&vec![0; self.half]);
        out.truncate(missing);
        out
    }
}

impl Place {
    fn open(
        &self,
        making: &Making,
        channels: u16,
        begin: SystemTime,
    ) -> io::Result<(PathBuf, Box<dyn Writer>)> {
        let name = format!("{}{}", time_stamp(begin), self.name);
        open(&self.folder, &name, making, (channels, making.rate), begin)
    }
}

fn open(
    folder: &Path,
    name: &str,
    making: &Making,
    (channels, rate): (u16, u32),
    begin: SystemTime,
) -> io::Result<(PathBuf, Box<dyn Writer>)> {
    let ending = match making.format {
        Format::Wav => "wav",
        Format::Flac => "flac",
        Format::Opus => "opus",
        Format::Mp3 => "mp3",
    };
    let (path, file) = create(folder, name, ending)?;
    let facts = making.facts.clone().map(|facts| Facts {
        start: Some(begin),
        ..facts
    });
    let some = facts.clone().unwrap_or_default();
    let writer: Box<dyn Writer> = match making.format {
        Format::Wav => Box::new(Wav::start(file, channels, rate, facts.as_ref())?),
        Format::Flac => Box::new(Flac::start(file, rate, facts)?),
        Format::Opus => Box::new(OpusWriter::start(file, rate, making.bits, &some)?),
        Format::Mp3 => {
            let bits = mp3_bits(rate, making.bits);
            Box::new(Mp3Writer::start(file, rate, bits, &some)?)
        }
    };
    Ok((path, writer))
}

/// Never writes over an older file.
fn create(folder: &Path, name: &str, ending: &str) -> io::Result<(PathBuf, File)> {
    let mut path = folder.join(format!("{name}.{ending}"));
    for number in 2.. {
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && number < 1000 => {
                path = folder.join(format!("{name}_{number}.{ending}"));
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// The end of the name of a file, with a `_` before it, of a text from outside.
pub(crate) fn label(text: &str) -> String {
    let allowed = |c: char| c.is_alphanumeric() || " -.".contains(c);
    let label: String = text.chars().filter(|c| allowed(*c)).collect();
    match label.trim() {
        "" => String::new(),
        label => format!("_{label}"),
    }
}

/// The time in UTC as `20261224_040506Z`, the way other SDR programs write it too.
pub(crate) fn time_stamp(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (mut days, rest) = (seconds / 86_400, seconds % 86_400);
    let leap = |y: u64| y.is_multiple_of(4) && !y.is_multiple_of(100) || y.is_multiple_of(400);
    let mut year = 1970;
    while days >= 365 + leap(year) as u64 {
        days -= 365 + leap(year) as u64;
        year += 1;
    }
    let lengths = [
        31,
        28 + leap(year) as u64,
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 0;
    while days >= lengths[month] {
        days -= lengths[month];
        month += 1;
    }
    format!(
        "{year}{:02}{:02}_{:02}{:02}{:02}Z",
        month + 1,
        days + 1,
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

pub(crate) trait Writer: Send {
    fn write(&mut self, values: &[i16]) -> io::Result<()>;
    fn finish(&mut self) -> io::Result<()>;
    /// The size of the file so far.
    fn bytes(&self) -> u64;
}

/// PCM with 16 bits. Beyond 4 GB it becomes an RF64 file, for which the space is kept free from the start.
struct Wav {
    file: BufWriter<File>,
    channels: u16,
    rate: u32,
    /// What was heard, which stands before the sound.
    facts: Vec<u8>,
    /// Bytes of sound, in total and as the header says.
    bytes: u64,
    noted: u64,
}

impl Wav {
    fn start(file: File, channels: u16, rate: u32, facts: Option<&Facts>) -> io::Result<Self> {
        let mut wav = Self {
            file: BufWriter::with_capacity(1 << 16, file),
            channels,
            rate,
            facts: facts.map(|f| facts::wav_head(f, rate)).unwrap_or_default(),
            bytes: 0,
            noted: 0,
        };
        wav.file.write_all(&wav.header())?;
        Ok(wav)
    }

    fn header(&self) -> Vec<u8> {
        let frame = self.channels * 2;
        let all = self.bytes + 72 + self.facts.len() as u64;
        let mut h = Vec::with_capacity(80 + self.facts.len());
        match (u32::try_from(all), u32::try_from(self.bytes)) {
            (Ok(all), Ok(_)) => {
                h.extend(b"RIFF");
                h.extend(all.to_le_bytes());
                h.extend(b"WAVEJUNK");
                h.extend(28u32.to_le_bytes());
                h.extend([0; 28]);
            }
            _ => {
                h.extend(b"RF64");
                h.extend(u32::MAX.to_le_bytes());
                h.extend(b"WAVEds64");
                h.extend(28u32.to_le_bytes());
                h.extend(all.to_le_bytes());
                h.extend(self.bytes.to_le_bytes());
                h.extend((self.bytes / frame as u64).to_le_bytes());
                h.extend(0u32.to_le_bytes());
            }
        }
        h.extend(b"fmt ");
        h.extend(16u32.to_le_bytes());
        h.extend(1u16.to_le_bytes());
        h.extend(self.channels.to_le_bytes());
        h.extend(self.rate.to_le_bytes());
        h.extend((self.rate * frame as u32).to_le_bytes());
        h.extend(frame.to_le_bytes());
        h.extend(16u16.to_le_bytes());
        h.extend(&self.facts);
        h.extend(b"data");
        h.extend(u32::try_from(self.bytes).unwrap_or(u32::MAX).to_le_bytes());
        h
    }

    fn note(&mut self) -> io::Result<()> {
        self.noted = self.bytes;
        let header = self.header();
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header)?;
        self.file.seek(SeekFrom::End(0))?;
        Ok(())
    }
}

impl Writer for Wav {
    fn write(&mut self, values: &[i16]) -> io::Result<()> {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.file.write_all(&bytes)?;
        self.bytes += bytes.len() as u64;
        // Every five seconds, so that the file is usable even if the computer stops.
        if self.bytes - self.noted > 5 * 2 * self.rate as u64 * self.channels as u64 {
            self.note()?;
        }
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        self.note()?;
        self.file.flush()
    }

    fn bytes(&self) -> u64 {
        80 + self.facts.len() as u64 + self.bytes
    }
}

/// Samples in a block of a FLAC file.
const BLOCK: usize = 4096;

/// Free Lossless Audio Codec (RFC 9639), one channel with 16 bits, with the fixed predictors only.
struct Flac {
    file: BufWriter<File>,
    rate: u32,
    facts: Option<Facts>,
    waiting: Vec<i16>,
    frames: u64,
    samples: u64,
    bytes: u64,
}

impl Flac {
    fn start(file: File, rate: u32, facts: Option<Facts>) -> io::Result<Self> {
        let mut flac = Self {
            file: BufWriter::new(file),
            rate,
            facts,
            waiting: Vec::new(),
            frames: 0,
            samples: 0,
            bytes: 0,
        };
        let header = flac.header()?;
        flac.bytes = header.len() as u64;
        flac.file.write_all(&header)?;
        Ok(flac)
    }

    fn header(&self) -> io::Result<Vec<u8>> {
        let about = self.about();
        if let Some(facts) = &self.facts {
            return facts::flac_head(about, facts);
        }
        // The only block of information, 34 bytes long.
        Ok([b"fLaC\x80\0\0\x22", about.as_slice()].concat())
    }

    /// The block about the sound.
    fn about(&self) -> Vec<u8> {
        let mut bits = Bits::default();
        bits.put(BLOCK as u64, 16);
        bits.put(BLOCK as u64, 16);
        // The sizes of the frames are not known.
        bits.put(0, 48);
        bits.put(self.rate as u64, 20);
        bits.put(0, 3);
        bits.put(15, 5);
        // 0 while it is not known yet.
        bits.put(self.samples, 36);
        bits.bytes.extend([0; 16]);
        bits.bytes
    }

    fn block(&mut self, samples: &[i16]) -> io::Result<()> {
        let frame = encode(samples, self.frames, self.rate);
        self.file.write_all(&frame)?;
        self.bytes += frame.len() as u64;
        self.frames += 1;
        self.samples += samples.len() as u64;
        Ok(())
    }
}

impl Writer for Flac {
    fn write(&mut self, values: &[i16]) -> io::Result<()> {
        let mut waiting = std::mem::take(&mut self.waiting);
        waiting.extend(values);
        let (blocks, rest) = waiting.as_chunks::<BLOCK>();
        for block in blocks {
            self.block(block)?;
        }
        self.waiting = rest.to_vec();
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        let rest = std::mem::take(&mut self.waiting);
        if !rest.is_empty() {
            self.block(&rest)?;
        }
        let header = self.header()?;
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header)?;
        self.file.flush()
    }

    fn bytes(&self) -> u64 {
        // What waits is about to come.
        self.bytes + 2 * self.waiting.len() as u64
    }
}

/// Collects bits, the highest first.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    open: u64,
    count: u32,
}

impl Bits {
    /// At most 48 bits.
    fn put(&mut self, value: u64, count: u32) {
        self.open = self.open << count | value & ((1 << count) - 1);
        self.count += count;
        while self.count >= 8 {
            self.count -= 8;
            self.bytes.push((self.open >> self.count) as u8);
        }
    }

    fn zeros(&mut self, mut count: u32) {
        while count > 0 {
            let part = count.min(32);
            self.put(0, part);
            count -= part;
        }
    }

    fn align(&mut self) {
        self.zeros((8 - self.count % 8) % 8);
    }
}

/// Check sum with the given polynomial, for 8 or 16 bits.
fn checksum(bytes: &[u8], polynomial: u32, width: u32) -> u64 {
    let mut sum = 0u32;
    for byte in bytes {
        sum ^= (*byte as u32) << (width - 8);
        for _ in 0..8 {
            sum <<= 1;
            if sum >> width & 1 == 1 {
                sum ^= polynomial | 1 << width;
            }
        }
    }
    sum as u64
}

fn encode(samples: &[i16], number: u64, rate: u32) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.put(0xfff8, 16);
    let full = samples.len() == BLOCK;
    bits.put(if full { 0b1100 } else { 0b0111 }, 4);
    // 48 kHz, or whatever the start of the file says.
    bits.put(if rate == 48_000 { 0b1010 } else { 0 }, 4);
    // One channel, 16 bits.
    bits.put(0x08, 8);
    put_number(&mut bits, number);
    if !full {
        bits.put(samples.len() as u64 - 1, 16);
    }
    let sum = checksum(&bits.bytes, 0x07, 8);
    bits.put(sum, 8);

    if samples.iter().all(|s| *s == samples[0]) {
        bits.put(0, 8);
        bits.put(samples[0] as u16 as u64, 16);
    } else {
        // Each order predicts from one more sample; what is left are the differences of the order before.
        let mut left: Vec<i32> = samples.iter().map(|s| *s as i32).collect();
        let (mut best, mut order) = (left.clone(), 0);
        let size = |v: &[i32]| v.iter().map(|x| x.unsigned_abs() as u64).sum::<u64>();
        let first = 4.min(samples.len() - 1);
        for next in 1..=first {
            for i in (next..left.len()).rev() {
                left[i] -= left[i - 1];
            }
            if size(&left[first..]) < size(&best[first..]) {
                best.copy_from_slice(&left);
                order = next;
            }
        }
        bits.put(0b001000 << 1 | (order as u64) << 1, 8);
        for sample in &samples[..order] {
            bits.put(*sample as u16 as u64, 16);
        }
        // 16 parts, each with the code that suits it.
        let parts = if full { 4 } else { 0 };
        bits.put(parts, 6);
        let length = samples.len() >> parts;
        for (i, part) in best.chunks(length).enumerate() {
            put_part(&mut bits, if i == 0 { &part[order..] } else { part });
        }
    }
    bits.align();
    let sum = checksum(&bits.bytes, 0x8005, 16);
    bits.put(sum, 16);
    bits.bytes
}

/// Rice code: the lower `k` bits as they are, the rest as so many zeros.
fn put_part(bits: &mut Bits, values: &[i32]) {
    let fold = |v: i32| (v << 1 ^ v >> 31) as u32;
    let sum: u64 = values.iter().map(|v| fold(*v) as u64).sum();
    let length = |k: u32| (sum >> k) + values.len() as u64 * (k as u64 + 1);
    let k = (0..=14).min_by_key(|k| length(*k)).unwrap_or(0);
    bits.put(k as u64, 4);
    for value in values {
        let value = fold(*value);
        bits.zeros(value >> k);
        bits.put(1, 1);
        bits.put(value as u64, k);
    }
}

/// The number of the frame, in the way of UTF-8.
fn put_number(bits: &mut Bits, number: u64) {
    if number < 0x80 {
        return bits.put(number, 8);
    }
    let more = (1..6).find(|n| number >> (6 * n + 6 - n) == 0).unwrap_or(6);
    let start = (0xff00u64 >> (more + 1)) & 0xff;
    bits.put(start | number >> (6 * more), 8);
    for i in (0..more).rev() {
        bits.put(0x80 | number >> (6 * i) & 0x3f, 8);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::Duration;

    struct Reader<'a> {
        bytes: &'a [u8],
        at: usize,
    }

    impl Reader<'_> {
        fn get(&mut self, count: usize) -> u64 {
            (0..count).fold(0, |value, _| {
                let bit = self.bytes[self.at / 8] >> (7 - self.at % 8) & 1;
                self.at += 1;
                value << 1 | bit as u64
            })
        }

        fn signed(&mut self) -> i32 {
            self.get(16) as u16 as i16 as i32
        }
    }

    /// Reads what [`Flac`] writes, checking the sums.
    pub fn decode(bytes: &[u8]) -> Vec<i16> {
        assert_eq!(&bytes[..4], b"fLaC");
        let mut r = Reader { bytes, at: 0 };
        r.get(32 + 32 + 32 + 48 + 28);
        let total = r.get(36) as usize;
        let mut samples = Vec::new();
        r.at = 42 * 8;
        let mut number = 0;
        while r.at / 8 < bytes.len() {
            let start = r.at / 8;
            assert_eq!(r.get(16), 0xfff8);
            let size = r.get(4);
            assert_eq!(r.get(12), 0xa08);
            let first = r.get(8);
            let more = (first as u8).leading_ones().saturating_sub(1);
            let mut n = first & (0x7f >> more);
            for _ in 0..more {
                n = n << 6 | r.get(8) & 0x3f;
            }
            assert_eq!(n, number);
            number += 1;
            let count = if size == 7 {
                r.get(16) as usize + 1
            } else {
                BLOCK
            };
            assert_eq!(checksum(&bytes[start..r.at / 8 + 1], 0x07, 8), 0);
            r.get(8);
            let kind = r.get(8) >> 1;
            if kind == 0 {
                let value = r.signed() as i16;
                samples.extend(vec![value; count]);
            } else {
                let order = kind as usize - 8;
                let mut block: Vec<i32> = (0..order).map(|_| r.signed()).collect();
                let parts = r.get(6);
                for part in 0..1 << parts {
                    let k = r.get(4) as usize;
                    let length = (count >> parts) - if part == 0 { order } else { 0 };
                    for _ in 0..length {
                        let mut high = 0;
                        while r.get(1) == 0 {
                            high += 1;
                        }
                        let v = (high << k | r.get(k)) as i64;
                        let rest = (v >> 1 ^ -(v & 1)) as i32;
                        let [a, b, c, d] = [1, 2, 3, 4].map(|i| {
                            if i <= order {
                                block[block.len() - i]
                            } else {
                                0
                            }
                        });
                        block.push(
                            rest + match order {
                                0 => 0,
                                1 => a,
                                2 => 2 * a - b,
                                3 => 3 * a - 3 * b + c,
                                _ => 4 * a - 6 * b + 4 * c - d,
                            },
                        );
                    }
                }
                samples.extend(block.into_iter().map(|x| i16::try_from(x).unwrap()));
            }
            r.at = r.at.next_multiple_of(8) + 16;
            assert_eq!(checksum(&bytes[start..r.at / 8], 0x8005, 16), 0);
        }
        assert_eq!(samples.len(), total);
        samples
    }

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("perfect-sdr-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    fn sound() -> Vec<i16> {
        let mut state = 1u32;
        let mut sound: Vec<i16> = (0..700_000)
            .map(|i| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let hiss = (state >> 16) as f32 / 65_536.0 - 0.5;
                ((i as f32 * 0.05).sin() * 9_000.0 + hiss * 400.0) as i16
            })
            .collect();
        sound[10_000..30_000].fill(0);
        // The hardest there is: from one end to the other.
        for (i, x) in sound[40_000..60_000].iter_mut().enumerate() {
            *x = if i % 2 == 0 { i16::MIN } else { i16::MAX };
        }
        sound
    }

    #[test]
    fn flac_files_keep_every_sample() {
        let folder = folder("flac");
        for count in [700_000, 4_096 * 3, 4_097, 3, 1, 0] {
            let sound = &sound()[..count];
            let mut recorder = Recorder::start(
                &folder,
                "a b",
                Format::Flac,
                1,
                48_000,
                Box::new(std::iter::empty()),
            )
            .unwrap();
            for block in sound.chunks(5_000) {
                recorder.push(block.to_vec()).unwrap();
            }
            assert!((recorder.state().seconds - count as f64 / 48_000.0).abs() < 1e-9);
            recorder.finish().unwrap();
            let bytes = std::fs::read(recorder.state().path).unwrap();
            assert!(decode(&bytes) == sound, "{count}");
            if count == 700_000 {
                assert!(bytes.len() < count * 2 * 3 / 4, "{}", bytes.len());
            }
        }
        // Six recordings with the same name are six files.
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 6);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn wav_files_have_the_right_sizes() {
        let folder = folder("wav");
        let mut recorder = Recorder::start(
            &folder,
            "x",
            Format::Wav,
            2,
            960_000,
            Box::new(std::iter::empty()),
        )
        .unwrap();
        recorder.push(vec![1, -2, 3, -4]).unwrap();
        recorder.finish().unwrap();
        let bytes = std::fs::read(folder.join("x.wav")).unwrap();
        assert_eq!(bytes.len(), 88);
        assert_eq!(bytes[4..8], 80u32.to_le_bytes());
        assert_eq!(bytes[76..80], 8u32.to_le_bytes());
        assert_eq!(bytes[80..88], [1, 0, 254, 255, 3, 0, 252, 255]);

        let file = File::create(folder.join("y.wav")).unwrap();
        let mut large = Wav::start(file, 2, 2_400_000, None).unwrap();
        large.bytes = 5_000_000_000;
        let header = large.header();
        assert_eq!((header.len(), &header[..4]), (80, &b"RF64"[..]));
        assert_eq!(header[28..36], 5_000_000_000u64.to_le_bytes());
        drop(large);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn says_why_a_file_cannot_be_made() {
        let folder = folder("none");
        std::fs::write(&folder, "a file, not a folder").unwrap();
        assert!(
            Recorder::start(
                &folder,
                "x",
                Format::Wav,
                1,
                48_000,
                Box::new(std::iter::empty())
            )
            .is_err()
        );
        std::fs::remove_file(folder).unwrap();
    }

    #[test]
    fn writes_the_time() {
        let at = |s| time_stamp(UNIX_EPOCH + Duration::from_secs(s));
        assert_eq!(at(0), "19700101_000000Z");
        assert_eq!(at(951_782_399), "20000228_235959Z");
        assert_eq!(at(951_782_400), "20000229_000000Z");
        assert_eq!(at(1_798_085_106), "20261224_040506Z");
    }
}
