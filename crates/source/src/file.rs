// SPDX-License-Identifier: MPL-2.0

//! Recordings as receivers: a WAV file with I and Q is played at the speed it was received.
//!
//! The address is `file:` and the path. Such a receiver cannot be tuned; it always receives the band of the recording.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use num_complex::Complex32;

use crate::{Control, Gain, Receiver, ReceiverInfo, SampleStream};

const START: &str = "file:";
/// Samples of one read, 3 ms at 2.4 MS/s.
const BLOCK: usize = 8192;
/// How often a paused player looks whether it goes on.
const PAUSE: Duration = Duration::from_millis(10);
/// If the computer was busy for longer, the time is not made up for.
const LATE: Duration = Duration::from_millis(500);

pub fn is_address(address: &str) -> bool {
    address.starts_with(START)
}

pub fn address(path: &Path) -> String {
    format!("{START}{}", path.display())
}

/// The controls of a player: where it is, pause, jumping and repeating. All copies are the same player.
#[derive(Clone)]
pub struct Tape(Arc<Mutex<State>>);

struct State {
    rate: u32,
    length: u64,
    at: u64,
    jump: Option<u64>,
    paused: bool,
    repeat: bool,
    /// The first sample of the part that is played again and again, and the one after its end.
    part: Option<(u64, u64)>,
    speed: f64,
    closed: bool,
    due: Instant,
}

/// The shortest part that is repeated, in seconds. Less would only be a hum.
pub const SHORTEST_LOOP: f64 = 0.1;

/// What a player does next.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Go to this place first, if there is one, and read on.
    Read(Option<u64>),
    Closed,
}

impl Tape {
    /// `length` in samples.
    pub fn new(rate: u32, length: u64) -> Self {
        Self(Arc::new(Mutex::new(State {
            rate,
            length,
            at: 0,
            jump: None,
            paused: false,
            repeat: false,
            part: None,
            speed: 1.0,
            closed: false,
            due: Instant::now(),
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// In seconds.
    pub fn position(&self) -> f64 {
        let state = self.state();
        state.jump.unwrap_or(state.at) as f64 / state.rate as f64
    }

    /// In seconds.
    pub fn length(&self) -> f64 {
        let state = self.state();
        state.length as f64 / state.rate as f64
    }

    pub fn is_paused(&self) -> bool {
        self.state().paused
    }

    /// Playing on at the end begins at the start.
    pub fn set_paused(&self, paused: bool) {
        let mut state = self.state();
        if state.paused && !paused && state.jump.unwrap_or(state.at) >= state.length {
            state.jump = Some(0);
        }
        state.paused = paused;
    }

    pub fn set_repeat(&self, repeat: bool) {
        self.state().repeat = repeat;
    }

    /// Goes to a moment, as far as there is one. Behind a part that is repeated it is the start of that part.
    pub fn go_to(&self, seconds: f64) {
        let mut state = self.state();
        let place = (seconds.max(0.0) * state.rate as f64) as u64;
        state.jump = Some(match state.part {
            Some((from, to)) if place >= to => from,
            _ => place.min(state.length),
        });
    }

    /// Plays what lies between these moments again and again, in seconds and in any order. `None` plays on.
    pub fn set_loop(&self, part: Option<(f64, f64)>) {
        let mut state = self.state();
        let (rate, length) = (state.rate as f64, state.length);
        let least = ((SHORTEST_LOOP * rate) as u64).clamp(1, length.max(1));
        let place = |seconds: f64| ((seconds.max(0.0) * rate).round() as u64).min(length);
        state.part = part.filter(|_| length > 0).map(|(a, b)| {
            let (from, to) = (place(a.min(b)), place(a.max(b)));
            let from = from.min(length - least);
            (from, to.max(from + least))
        });
        if let Some((from, to)) = state.part
            && state.jump.unwrap_or(state.at) >= to
        {
            state.jump = Some(from);
        }
    }

    /// The part that is repeated, in seconds.
    pub fn looped(&self) -> Option<(f64, f64)> {
        let state = self.state();
        let rate = state.rate as f64;
        state.part.map(|(a, b)| (a as f64 / rate, b as f64 / rate))
    }

    /// How many samples come from this place on before the player turns back.
    pub fn until_turn(&self, at: u64) -> u64 {
        let turn = self.state().part.filter(|p| at < p.1);
        turn.map_or(u64::MAX, |(_, to)| to - at)
    }

    /// 1 is as it was recorded. Whoever plays has to make the sound longer or shorter.
    pub fn set_speed(&self, speed: f64) {
        self.state().speed = speed.clamp(0.25, 4.0);
    }

    pub fn speed(&self) -> f64 {
        self.state().speed
    }

    pub fn close(&self) {
        self.state().closed = true;
    }

    pub fn is_closed(&self) -> bool {
        self.state().closed
    }

    /// Waits until the next part is due.
    pub fn wait(&self) -> Step {
        loop {
            let mut state = self.state();
            if state.closed {
                return Step::Closed;
            }
            if let (Some((from, to)), None) = (state.part, state.jump)
                && state.at >= to
            {
                state.jump = Some(from);
            }
            if state.at >= state.length && state.jump.is_none() {
                match state.repeat && state.length > 0 {
                    true => state.jump = Some(0),
                    false => state.paused = true,
                }
            }
            let now = Instant::now();
            let mut rest = PAUSE;
            if state.paused {
                state.due = now;
            } else {
                rest = state.due.saturating_duration_since(now);
                if rest.is_zero() {
                    if now - state.due > LATE {
                        state.due = now;
                    }
                    let jump = state.jump.take();
                    state.at = jump.unwrap_or(state.at);
                    if state.at < state.length {
                        return Step::Read(jump);
                    }
                    continue;
                }
            }
            drop(state);
            std::thread::sleep(rest.min(PAUSE));
        }
    }

    /// Notes that so many samples were played, which end at this place. None are the end of the file, whatever its
    /// header says.
    pub fn played(&self, count: usize, at: u64) {
        let mut state = self.state();
        if count == 0 {
            state.length = at;
            // A part that ends where nothing is any more would never turn back.
            let part = state.part.filter(|p| p.0 < at);
            state.part = part.map(|(from, to)| (from, to.min(at)));
        }
        state.at = at;
        let time = Duration::from_secs_f64(count as f64 / state.rate as f64 / state.speed);
        state.due += time;
    }
}

/// Reads WAV files with 8, 16, 24 or 32 bits, also RF64 beyond 4 GB.
pub struct WavFile {
    file: BufReader<File>,
    start: u64,
    pub channels: u16,
    pub rate: u32,
    /// In samples of all channels.
    pub length: u64,
    bytes: u16,
    float: bool,
    /// The next sample. Behind the last one there can be texts.
    at: u64,
    buffer: Vec<u8>,
}

impl WavFile {
    pub fn open(path: &Path) -> io::Result<Self> {
        let wrong = |text: &str| io::Error::new(io::ErrorKind::InvalidData, text.to_string());
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut file = BufReader::with_capacity(1 << 17, file);
        let mut head = [0; 12];
        file.read_exact(&mut head)
            .map_err(|_| wrong("this is not a WAV file"))?;
        if !matches!(&head[..4], b"RIFF" | b"RF64") || &head[8..] != b"WAVE" {
            return Err(wrong("this is not a WAV file"));
        }
        let (mut format, mut long) = (None, None);
        loop {
            let mut head = [0; 8];
            file.read_exact(&mut head)
                .map_err(|_| wrong("the WAV file has no sound"))?;
            let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
            match &head[..4] {
                b"data" => {
                    let start = file.stream_position()?;
                    let (channels, rate, bits, kind) =
                        format.ok_or_else(|| wrong("the WAV file does not say what it has"))?;
                    let float = kind == 3 && bits == 32;
                    if channels == 0
                        || rate == 0
                        || !(float || kind == 1 && matches!(bits, 8 | 16 | 24 | 32))
                    {
                        return Err(wrong("this kind of WAV file cannot be played"));
                    }
                    let said = match length {
                        u32::MAX => long.unwrap_or(u64::MAX),
                        _ => length as u64,
                    };
                    let bytes = bits / 8;
                    // A recording that was cut off by a crash has more than its header knows, or less.
                    let there = size - start;
                    let used = if said == 0 { there } else { said.min(there) };
                    return Ok(Self {
                        file,
                        start,
                        channels,
                        rate,
                        length: used / (bytes as u64 * channels as u64),
                        bytes,
                        float,
                        at: 0,
                        buffer: Vec::new(),
                    });
                }
                b"fmt " | b"ds64" if (16..=4096).contains(&length) => {
                    let mut part = vec![0; length as usize + length as usize % 2];
                    file.read_exact(&mut part)?;
                    let two = |i: usize| u16::from_le_bytes([part[i], part[i + 1]]);
                    if &head[..4] == b"ds64" {
                        long = part[8..16].try_into().ok().map(u64::from_le_bytes);
                    } else {
                        let rate = u32::from_le_bytes([part[4], part[5], part[6], part[7]]);
                        // The long form says the kind further behind.
                        let kind = match two(0) {
                            0xfffe if part.len() >= 26 => two(24),
                            kind => kind,
                        };
                        format = Some((two(2), rate, two(14), kind));
                    }
                }
                _ => file.seek_relative(length as i64 + length as i64 % 2)?,
            }
        }
    }

    pub fn go_to(&mut self, sample: u64) -> io::Result<()> {
        let size = self.bytes as u64 * self.channels as u64;
        self.at = sample.min(self.length);
        self.file
            .seek(SeekFrom::Start(self.start + self.at * size))?;
        Ok(())
    }

    /// Replaces `values`, -1 to 1 and one channel after the other, by at most `count` samples of all channels.
    pub fn read(&mut self, count: usize, values: &mut Vec<f32>) -> io::Result<()> {
        let size = self.bytes as usize * self.channels as usize;
        let count = count.min(usize::try_from(self.length - self.at).unwrap_or(usize::MAX));
        self.buffer.resize(count * size, 0);
        let mut filled = 0;
        while filled < self.buffer.len() {
            match self.file.read(&mut self.buffer[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        let whole = &self.buffer[..filled - filled % size];
        self.at += (filled / size) as u64;
        values.clear();
        values.extend(whole.chunks(self.bytes as usize).map(|b| match b {
            [a] => (*a as f32 - 128.0) / 128.0,
            [a, b] => i16::from_le_bytes([*a, *b]) as f32 / 32_768.0,
            [a, b, c] => (i32::from_le_bytes([0, *a, *b, *c]) >> 8) as f32 / 8_388_608.0,
            [a, b, c, d] if self.float => f32::from_le_bytes([*a, *b, *c, *d]),
            [a, b, c, d] => i32::from_le_bytes([*a, *b, *c, *d]) as f32 / 2_147_483_648.0,
            _ => 0.0,
        }));
        Ok(())
    }
}

/// A part of a WAV file: its name, where its content begins and how long that is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chunk {
    pub name: [u8; 4],
    pub start: u64,
    pub length: u64,
}

/// The parts of a WAV file up to the first that is broken. The sound is as long as what is there of it.
pub fn chunks(file: &mut (impl Read + Seek)) -> io::Result<Vec<Chunk>> {
    let size = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(0))?;
    let mut head = [0; 12];
    file.read_exact(&mut head)?;
    if !matches!(&head[..4], b"RIFF" | b"RF64") || &head[8..] != b"WAVE" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "this is not a WAV file",
        ));
    }
    let (mut chunks, mut at, mut long) = (Vec::new(), 12, None);
    while at + 8 <= size && chunks.len() < 1000 {
        let mut head = [0; 8];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut head)?;
        let [a, b, c, d, length @ ..] = head;
        let (name, start) = ([a, b, c, d], at + 8);
        let said = u32::from_le_bytes(length);
        let there = size - start;
        let length = match (&name, said) {
            (b"data", 0) => there,
            (b"data", u32::MAX) => long.unwrap_or(u64::MAX).min(there),
            (b"data", said) => u64::from(said).min(there),
            _ if u64::from(said) > there => break,
            _ => said.into(),
        };
        if &name == b"ds64" && length >= 16 {
            let mut part = [0; 16];
            file.read_exact(&mut part)?;
            long = part[8..].try_into().ok().map(u64::from_le_bytes);
        }
        chunks.push(Chunk {
            name,
            start,
            length,
        });
        at = start + length + length % 2;
    }
    Ok(chunks)
}

/// The text of a WAV file with keywords. Recordings have there what no other text is for, as `MODE=NFM; ...`.
pub const KEYS: &[u8; 4] = b"IKEY";
/// Longer lists of texts are not read.
const TEXTS: u64 = 1 << 20;

/// One of the values in [`KEYS`].
pub fn key_in<'a>(keys: &'a str, name: &str) -> Option<&'a str> {
    keys.split(';')
        .find_map(|k| k.trim().strip_prefix(name)?.strip_prefix('='))
}

/// The texts about a WAV file, such as its title: their names and what they say.
pub fn texts(path: &Path) -> io::Result<Vec<([u8; 4], String)>> {
    let mut file = File::open(path)?;
    let mut texts = Vec::new();
    for chunk in chunks(&mut file)? {
        if &chunk.name != b"LIST" || !(4..TEXTS).contains(&chunk.length) {
            continue;
        }
        let mut bytes = vec![0; chunk.length as usize];
        file.seek(SeekFrom::Start(chunk.start))?;
        file.read_exact(&mut bytes)?;
        let Some(rest) = bytes.strip_prefix(b"INFO") else {
            continue;
        };
        texts.extend(info(rest));
    }
    Ok(texts)
}

/// The texts in a list with INFO, without that word.
pub fn info(bytes: &[u8]) -> Vec<([u8; 4], String)> {
    let (mut all, mut rest) = (Vec::new(), bytes);
    while let Some(([a, b, c, d, w, x, y, z], after)) = rest.split_first_chunk() {
        let length = u32::from_le_bytes([*w, *x, *y, *z]) as usize;
        let Some(text) = after.get(..length) else {
            break;
        };
        let end = text.iter().position(|b| *b == 0).unwrap_or(length);
        let text = String::from_utf8_lossy(&text[..end]).into_owned();
        all.push(([*a, *b, *c, *d], text));
        rest = after.get(length + length % 2..).unwrap_or(&[]);
    }
    all
}

/// The frequency in a name such as `20261224_040506Z_145800000Hz_IQ.wav`, in Hz. Other programs write `145800kHz` too.
pub fn frequency_in(name: &str) -> Option<f64> {
    [("kHz", 1e3), ("Hz", 1.0)]
        .into_iter()
        .find_map(|(unit, factor)| {
            let before = &name[..name.find(unit)?];
            let digits = before.len() - before.bytes().rev().take_while(u8::is_ascii_digit).count();
            before[digits..].parse::<f64>().ok().map(|f| f * factor)
        })
}

/// Opens a recording of a band and tells its center in Hz.
pub fn open(path: &Path) -> io::Result<(WavFile, f64)> {
    let wrong = |text: &str| io::Error::new(io::ErrorKind::InvalidData, text.to_string());
    let file = WavFile::open(path)?;
    if file.channels != 2 {
        return Err(wrong("this is a recording of sound, not of a band"));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // One that was renamed still says it inside.
    let inside = || {
        let texts = texts(path).ok()?;
        let keys = texts.iter().find(|t| &t.0 == KEYS)?;
        key_in(&keys.1, "FREQUENCY")?.parse().ok()
    };
    let center = frequency_in(&name)
        .or_else(inside)
        .filter(|f: &f64| f.is_finite())
        .ok_or_else(|| {
            wrong("the name of the file does not say its frequency, such as 145800000Hz")
        })?;
    Ok((file, center))
}

pub(crate) fn connect(address: &str) -> io::Result<Receiver> {
    let path = Path::new(address.strip_prefix(START).unwrap_or(address));
    let (file, center) = open(path)?;
    let tape = Tape::new(file.rate, file.length);
    let half = file.rate as f64 / 2.0;
    Ok(Receiver {
        info: ReceiverInfo {
            name: "Recording".into(),
            gains: Vec::new(),
            gain_count: 0,
            range: (center - half, center + half),
            fixed: Some((center, file.rate)),
            bypass: false,
            gain_is_fixed: false,
            rates: Vec::new(),
            is_shared: false,
        },
        stream: Box::new(FileStream {
            file,
            tape: tape.clone(),
            at: 0,
            values: Vec::new(),
        }),
        control: Box::new(FileControl(tape)),
    })
}

struct FileStream {
    file: WavFile,
    tape: Tape,
    at: u64,
    values: Vec<f32>,
}

impl SampleStream for FileStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        loop {
            match self.tape.wait() {
                Step::Closed => return Err(io::Error::other("closed")),
                Step::Read(Some(place)) => {
                    self.file.go_to(place)?;
                    self.at = place;
                }
                Step::Read(None) => {}
            }
            let most = self.tape.until_turn(self.at).min(BLOCK as u64);
            self.file.read(most as usize, &mut self.values)?;
            let count = self.values.len() / 2;
            self.at += count as u64;
            self.tape.played(count, self.at);
            if count > 0 {
                samples.clear();
                samples.extend(self.values.chunks(2).map(|v| Complex32::new(v[0], v[1])));
                return Ok(());
            }
        }
    }
}

struct FileControl(Tape);

impl Control for FileControl {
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
        self.0.close();
    }

    fn tape(&self) -> Option<Tape> {
        Some(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(channels: u16, rate: u32, values: &[i16]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WAVEJUNK\x03\0\0\0abc\0fmt \x10\0\0\0\x01\0".to_vec();
        bytes.extend(channels.to_le_bytes());
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * 2 * channels as u32).to_le_bytes());
        bytes.extend((channels * 2).to_le_bytes());
        bytes.extend(b"\x10\0data");
        bytes.extend((values.len() as u32 * 2).to_le_bytes());
        bytes.extend(values.iter().flat_map(|v| v.to_le_bytes()));
        bytes
    }

    fn file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("perfect-sdr-play-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn finds_the_frequency_in_a_name() {
        let find = frequency_in;
        assert_eq!(find("20261224_040506Z_145800000Hz_IQ.wav"), Some(145.8e6));
        assert_eq!(
            find("Program_20200101_120000Z_14100kHz_RF.wav"),
            Some(14.1e6)
        );
        assert_eq!(find("20261224_040506Z.wav"), None);
        assert_eq!(find("Hz.wav"), None);
        assert_eq!(find("ä1Hz"), Some(1.0));
    }

    #[test]
    fn plays_jumps_and_stops_at_the_end() {
        // 50 ms; the first value of each sample counts.
        let values: Vec<i16> = (0..96_000).flat_map(|i| [(i / 4) as i16, -1]).collect();
        let path = file("1_100000000Hz_IQ.wav", &wav(2, 1_920_000, &values));
        let mut receiver = connect(&address(&path)).unwrap();
        assert_eq!(receiver.info.fixed, Some((1e8, 1_920_000)));
        let tape = receiver.control.tape().unwrap();
        assert!((tape.length() - 0.05).abs() < 1e-9);
        let started = Instant::now();
        let (mut samples, mut count) = (Vec::new(), 0);
        while count < 96_000 {
            receiver.stream.read(&mut samples).unwrap();
            assert_eq!(samples[0].re, (count / 4) as f32 / 32_768.0);
            count += samples.len();
        }
        let time = started.elapsed();
        assert!(time > Duration::from_millis(35), "too fast: {time:?}");
        assert!(!tape.is_paused());
        // At the end it waits, and goes on where it is told to.
        let player = tape.clone();
        std::thread::spawn(move || {
            while !player.is_paused() {
                std::thread::sleep(Duration::from_millis(1));
            }
            player.go_to(0.025);
            player.set_paused(false);
        });
        receiver.stream.read(&mut samples).unwrap();
        assert_eq!(samples[0].re, 12_000.0 / 32_768.0);
        assert!(tape.position() > 0.025);
        receiver.control.close();
        assert!(receiver.stream.read(&mut samples).is_err());
    }

    #[test]
    fn repeats_and_begins_again() {
        let tape = Tape::new(1000, 10);
        tape.played(10, 10);
        tape.set_repeat(true);
        assert_eq!(tape.wait(), Step::Read(Some(0)));
        tape.set_repeat(false);
        tape.set_paused(true);
        tape.go_to(99.0);
        assert_eq!(tape.position(), tape.length());
        tape.set_paused(false);
        assert_eq!(tape.position(), 0.0);
    }

    #[test]
    fn plays_a_part_again_and_again() {
        let tape = Tape::new(1000, 5000);
        tape.set_loop(Some((2.0, 1.0)));
        assert_eq!(tape.looped(), Some((1.0, 2.0)));
        assert_eq!(tape.until_turn(1500), 500);
        assert_eq!(tape.until_turn(3000), u64::MAX);
        // It is reached from before, and from its end it goes back.
        assert_eq!(tape.wait(), Step::Read(None));
        tape.played(1, 2000);
        assert_eq!(tape.wait(), Step::Read(Some(1000)));
        tape.go_to(4.0);
        assert_eq!(tape.position(), 1.0);
        tape.go_to(0.5);
        assert_eq!(tape.position(), 0.5);
        // Never so short that it hangs, also at the very end.
        tape.set_loop(Some((5.0, 5.0)));
        assert_eq!(tape.looped(), Some((4.9, 5.0)));
        tape.set_loop(None);
        assert_eq!(tape.looped(), None);
        Tape::new(1000, 0).set_loop(Some((0.0, 1.0)));
        Tape::new(1000, 3).set_loop(Some((0.0, 1.0)));
    }

    #[test]
    fn finds_the_texts_of_a_file() {
        let mut bytes = wav(2, 48_000, &[1, 2, 3, 4]);
        let keys = b"MODE=; FREQUENCY=7100000\0";
        let mut list = b"INFOINAM\x03\0\0\0ab\0\0IKEY".to_vec();
        list.extend((keys.len() as u32).to_le_bytes());
        list.extend(keys);
        bytes.extend(b"LIST");
        bytes.extend((list.len() as u32).to_le_bytes());
        bytes.extend(&list);
        let path = file("renamed.wav", &bytes);
        assert_eq!(texts(&path).unwrap()[0], (*b"INAM", "ab".to_string()));
        // The name says nothing any more.
        assert_eq!(open(&path).unwrap().1, 7.1e6);
        assert_eq!(open(&path).unwrap().0.length, 2);
        // Cut off anywhere it gives less, but nothing breaks.
        for end in 0..bytes.len() {
            let _ = texts(&file("cut.wav", &bytes[..end]));
        }
    }

    #[test]
    fn says_what_is_wrong_with_a_file() {
        let problem = |name: &str, bytes: &[u8]| {
            let path = file(name, bytes);
            open(&path).err().map(|e| e.to_string()).unwrap_or_default()
        };
        assert!(problem("a_1Hz.wav", b"nothing").contains("not a WAV"));
        assert!(problem("b_1Hz.wav", &wav(1, 48_000, &[1])).contains("sound"));
        assert!(problem("c.wav", &wav(2, 48_000, &[1, 2])).contains("145800000Hz"));
        assert!(problem("d_1Hz.wav", &wav(2, 0, &[1, 2])).contains("kind"));
    }
}
