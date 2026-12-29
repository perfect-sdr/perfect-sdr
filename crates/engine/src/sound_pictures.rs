// SPDX-License-Identifier: MPL-2.0

//! Looks for SSTV pictures in a file with sound from anywhere: a recording of another program, of a phone or from the
//! internet. Any sample rate, any number of channels, as fast as the computer reads it.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use num_complex::Complex32;
use perfect_sdr_dsp::AUDIO_RATE;
use perfect_sdr_dsp::sstv::{Decoder, Mode, Picture};
use perfect_sdr_source::Resampler;
use symphonia::core::codecs::audio::AudioDecoder;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};

use crate::lock;
use crate::play::{self, Sound};

/// Sound that is given to the decoder at once, a twentieth of a second.
const BLOCK: usize = AUDIO_RATE as usize / 20;
/// The callsign may follow a picture within this time, in seconds of the file.
const CALL_WITHIN: f64 = 12.0;

/// A picture that was in a file.
#[derive(Clone, Debug)]
pub struct FoundPicture {
    pub picture: Picture,
    /// The callsign that was sent as tones after it.
    pub call: Option<String>,
    /// Where it begins, in seconds from the beginning of the file.
    pub at: f64,
}

/// A file whose place is known to others.
struct Counted {
    file: File,
    size: u64,
    read: Arc<AtomicU64>,
}

impl Read for Counted {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.file.read(buffer)?;
        self.read.fetch_add(count as u64, Relaxed);
        Ok(count)
    }
}

impl Seek for Counted {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let place = self.file.seek(to)?;
        self.read.store(place, Relaxed);
        Ok(place)
    }
}

impl MediaSource for Counted {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.size)
    }
}

/// Sound of all kinds of files, all channels mixed into one.
enum Reader {
    Any {
        format: Box<dyn FormatReader>,
        decoder: Box<dyn AudioDecoder>,
        track: u32,
    },
    /// What the app records itself and the library does not know, which is Opus.
    Own(Box<dyn Sound>, Arc<AtomicU64>, u64),
}

fn told(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl Reader {
    fn open(path: &Path, read: Arc<AtomicU64>) -> Result<Self, String> {
        let file = File::open(path).map_err(told)?;
        let size = file.metadata().map_err(told)?.len();
        let source = Counted {
            file,
            size,
            read: read.clone(),
        };
        let mut hint = Hint::new();
        if let Some(ending) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ending);
        }
        let stream = MediaSourceStream::new(Box::new(source), Default::default());
        let probe = symphonia::default::get_probe();
        let any = probe
            .probe(&hint, stream, Default::default(), Default::default())
            .map_err(|_| "This is no sound file that the app can read")
            .and_then(|format| {
                let track = format.default_track(TrackType::Audio);
                let track = track.ok_or("There is no sound in this file")?;
                let known = track.codec_params.as_ref().and_then(|c| c.audio());
                let decoder = known.and_then(|k| {
                    let codecs = symphonia::default::get_codecs();
                    codecs.make_audio_decoder(k, &Default::default()).ok()
                });
                let decoder = decoder.ok_or("The app cannot read this kind of sound")?;
                let track = track.id;
                Ok(Reader::Any {
                    format,
                    decoder,
                    track,
                })
            });
        match any {
            Ok(reader) => Ok(reader),
            Err(e) => match play::open(path) {
                Ok(own) => {
                    let length = own.length().max(1);
                    read.store(0, Relaxed);
                    Ok(Reader::Own(own, read, size / length + 1))
                }
                Err(_) => Err(e.into()),
            },
        }
    }

    /// The next part and its sample rate, or `None` at the end.
    fn next(&mut self, values: &mut Vec<f32>) -> Result<Option<u32>, String> {
        match self {
            Reader::Own(sound, read, bytes) => {
                // What cannot be read any more is the end.
                if sound.read(values).is_err() || values.is_empty() {
                    return Ok(None);
                }
                read.fetch_add(values.len() as u64 * *bytes, Relaxed);
                Ok(Some(sound.rate()))
            }
            Reader::Any {
                format,
                decoder,
                track,
            } => loop {
                let packet = match format.next_packet() {
                    Ok(Some(packet)) => packet,
                    // A file that was cut off ends where it ends.
                    Ok(None) | Err(Error::IoError(_) | Error::ResetRequired) => return Ok(None),
                    Err(e) => return Err(told(e)),
                };
                if packet.track_id != *track {
                    continue;
                }
                match decoder.decode(&packet) {
                    Ok(sound) => {
                        let channels = sound.spec().channels().count();
                        let rate = sound.spec().rate();
                        if channels == 0 || rate == 0 || sound.frames() == 0 {
                            continue;
                        }
                        values.clear();
                        sound.copy_to_vec_interleaved(values);
                        play::mix(values, channels);
                        return Ok(Some(rate));
                    }
                    // A damaged part is left out.
                    Err(Error::DecodeError(_)) => {}
                    Err(Error::IoError(_) | Error::ResetRequired) => return Ok(None),
                    Err(e) => return Err(told(e)),
                }
            },
        }
    }
}

/// Brings sound of any rate to that of the decoder.
struct ToAudioRate {
    rate: u32,
    resampler: Option<Resampler>,
    /// For rates that have nothing in common with it: straight lines between the samples.
    at: f64,
    last: f32,
}

impl ToAudioRate {
    fn new(rate: u32) -> Self {
        let possible = Resampler::is_possible(rate as u64, AUDIO_RATE as u64);
        Self {
            rate,
            resampler: possible.then(|| Resampler::new(rate as u64, AUDIO_RATE as u64)),
            at: 1.0,
            last: 0.0,
        }
    }

    fn change(&mut self, values: &[f32], output: &mut Vec<f32>) {
        if self.rate == AUDIO_RATE {
            return output.extend_from_slice(values);
        }
        if let Some(resampler) = &mut self.resampler {
            let input: Vec<_> = values.iter().map(|x| Complex32::new(*x, 0.0)).collect();
            let mut new = Vec::new();
            resampler.process(&input, &mut new);
            return output.extend(new.iter().map(|x| x.re));
        }
        let step = self.rate as f64 / AUDIO_RATE as f64;
        // Position 0 is the last value of the block before.
        while self.at <= values.len() as f64 {
            let (i, part) = (self.at as usize, self.at.fract() as f32);
            let value = |i: usize| match i {
                0 => self.last,
                _ => values[i - 1],
            };
            output.push(match part > 0.0 {
                true => value(i) * (1.0 - part) + value(i + 1) * part,
                false => value(i),
            });
            self.at += step;
        }
        self.at -= values.len() as f64;
        self.last = values.last().copied().unwrap_or(self.last);
    }
}

/// What a search tells while it runs.
pub enum Step<'a> {
    Found(FoundPicture),
    /// The picture that is being read, when it has grown.
    Growing(&'a Picture),
}

/// Reads the whole file and gives every picture in it to `tell`, which returns whether to go on. `mode` is for pictures
/// whose beginning is missing; `None` finds it out. Returns the length of the sound in seconds.
pub fn pictures_in(
    path: &Path,
    mode: Option<Mode>,
    read: Arc<AtomicU64>,
    tell: &mut dyn FnMut(Step) -> bool,
) -> Result<f64, String> {
    let mut reader = Reader::open(path, read)?;
    let mut decoder = Decoder::new();
    decoder.set_mode(mode);
    let mut values = Vec::new();
    let mut sound: Vec<f32> = Vec::new();
    let mut rate: Option<ToAudioRate> = None;
    let mut given = 0u64;
    // The last picture waits for the callsign that may follow it.
    let mut waiting: Option<(FoundPicture, u64)> = None;
    let mut rows = 0;
    let found = |picture: Picture| FoundPicture {
        at: picture.seconds_in(),
        picture,
        call: None,
    };
    loop {
        let more = reader.next(&mut values)?;
        if let Some(now) = more {
            let rate = match &mut rate {
                Some(rate) if rate.rate == now => rate,
                _ => rate.insert(ToAudioRate::new(now)),
            };
            rate.change(&values, &mut sound);
        }
        let whole = match more {
            Some(_) => sound.len() / BLOCK * BLOCK,
            None => sound.len(),
        };
        for block in sound[..whole].chunks(BLOCK) {
            let mut finished = decoder.process(block);
            given += block.len() as u64;
            if let (Some(call), Some((last, _))) = (decoder.take_call(), &mut waiting) {
                last.call = Some(call);
            }
            let late = given.saturating_sub((CALL_WITHIN * AUDIO_RATE as f64) as u64);
            let is_over = waiting
                .as_ref()
                .is_some_and(|w| w.0.call.is_some() || w.1 < late || !finished.is_empty());
            if is_over
                && let Some((last, _)) = waiting.take()
                && !tell(Step::Found(last))
            {
                return Ok(given as f64 / AUDIO_RATE as f64);
            }
            // Only the last of several is waited for.
            let newest = finished.pop();
            for picture in finished {
                if !tell(Step::Found(found(picture))) {
                    return Ok(given as f64 / AUDIO_RATE as f64);
                }
            }
            if let Some(picture) = newest {
                waiting = Some((found(picture), given));
                rows = 0;
            }
            if decoder.is_receiving()
                && let Some(picture) = decoder.picture().filter(|p| !p.finished)
                && picture.rows >= rows + picture.height / 16
            {
                rows = picture.rows;
                if !tell(Step::Growing(picture)) {
                    return Ok(given as f64 / AUDIO_RATE as f64);
                }
            }
        }
        sound.drain(..whole);
        if more.is_none() {
            break;
        }
    }
    let last = decoder.stop();
    if let (Some(call), Some((waiting, _))) = (decoder.take_call(), &mut waiting) {
        waiting.call = Some(call);
    }
    for picture in waiting.map(|w| w.0).into_iter().chain(last.map(found)) {
        if !tell(Step::Found(picture)) {
            break;
        }
    }
    Ok(given as f64 / AUDIO_RATE as f64)
}

/// How a search ended.
#[derive(Clone, Debug, PartialEq)]
pub enum SearchEnd {
    /// With the length of the sound in seconds.
    Done(f64),
    Failed(String),
}

#[derive(Default)]
struct State {
    found: Vec<FoundPicture>,
    growing: Option<Picture>,
    end: Option<SearchEnd>,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    read: Arc<AtomicU64>,
    size: u64,
    state: Mutex<State>,
}

/// Looks for pictures in a file, in a thread of its own. Dropping it stops that.
pub struct PictureSearch {
    shared: Arc<Shared>,
}

impl PictureSearch {
    pub fn start(path: &Path, mode: Option<Mode>) -> Result<Self, String> {
        let size = std::fs::metadata(path).map_err(told)?.len();
        let shared = Arc::new(Shared {
            size,
            ..Default::default()
        });
        let (path, thread) = (path.to_path_buf(), shared.clone());
        std::thread::Builder::new()
            .name("sdr-sstv-file".into())
            .spawn(move || {
                let mut tell = |step: Step| {
                    let mut state = lock(&thread.state);
                    match step {
                        Step::Found(picture) => {
                            state.growing = None;
                            state.found.push(picture);
                        }
                        Step::Growing(picture) => state.growing = Some(picture.clone()),
                    }
                    !thread.stop.load(Relaxed)
                };
                let end = match pictures_in(&path, mode, thread.read.clone(), &mut tell) {
                    Ok(seconds) => SearchEnd::Done(seconds),
                    Err(e) => SearchEnd::Failed(e),
                };
                let mut state = lock(&thread.state);
                state.growing = None;
                state.end = Some(end);
            })
            .map_err(told)?;
        Ok(Self { shared })
    }

    /// How much of the file was read, 0 to 1.
    pub fn progress(&self) -> f32 {
        let read = self.shared.read.load(Relaxed) as f32;
        (read / self.shared.size.max(1) as f32).min(1.0)
    }

    /// The pictures that were found since the last call, in the order of the file.
    pub fn take(&self) -> Vec<FoundPicture> {
        std::mem::take(&mut lock(&self.shared.state).found)
    }

    /// The picture that is being read.
    pub fn growing(&self) -> Option<Picture> {
        lock(&self.shared.state).growing.clone()
    }

    /// `None` while it runs. What [`take`](Self::take) gives after it is the rest.
    pub fn end(&self) -> Option<SearchEnd> {
        lock(&self.shared.state).end.clone()
    }
}

impl Drop for PictureSearch {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use perfect_sdr_dsp::sstv::test_signal::{picture, sound};

    use super::*;
    use crate::file::{Format, Making, Place, Recorder};

    /// A folder that is gone when the test is over.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("perfect-sdr-sound-pictures-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn signal(mode: Mode) -> Vec<f32> {
        let quiet = vec![0.0; AUDIO_RATE as usize / 2];
        [quiet.clone(), sound(mode, &picture(mode), 0.0, 0.0), quiet].concat()
    }

    /// The sound at another rate.
    fn at_rate(sound: &[f32], rate: u32) -> Vec<f32> {
        let mut rate = ToAudioRate {
            rate: AUDIO_RATE,
            resampler: Some(Resampler::new(AUDIO_RATE as u64, rate as u64)),
            at: 1.0,
            last: 0.0,
        };
        // Not the same rate for it, whatever it says.
        rate.rate = 0;
        let mut new = Vec::new();
        rate.change(sound, &mut new);
        new
    }

    /// A WAV file as other programs write them. The sound is in the first channel only.
    fn wav(path: &Path, sound: &[f32], rate: u32, channels: u16, bits: u16) {
        let frame = channels * bits / 8;
        let mut data = Vec::new();
        for x in sound {
            for channel in 0..channels {
                let x = if channel == 0 { *x } else { 0.0 };
                match bits {
                    8 => data.push((128.0 + 127.0 * x) as u8),
                    16 => data.extend(((x * 32_767.0) as i16).to_le_bytes()),
                    24 => data.extend(&((x * 8_388_607.0) as i32).to_le_bytes()[..3]),
                    _ => data.extend(x.to_le_bytes()),
                }
            }
        }
        let mut file = b"RIFF".to_vec();
        file.extend((36 + data.len() as u32).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        file.extend(if bits == 32 { 3u16 } else { 1u16 }.to_le_bytes());
        file.extend(channels.to_le_bytes());
        file.extend(rate.to_le_bytes());
        file.extend((rate * frame as u32).to_le_bytes());
        file.extend(frame.to_le_bytes());
        file.extend(bits.to_le_bytes());
        file.extend(b"data");
        file.extend((data.len() as u32).to_le_bytes());
        file.extend(data);
        std::fs::write(path, file).unwrap();
    }

    fn all_in(path: &Path, mode: Option<Mode>) -> Result<(Vec<FoundPicture>, f64), String> {
        let mut all = Vec::new();
        let read = Arc::new(AtomicU64::new(0));
        let seconds = pictures_in(path, mode, read.clone(), &mut |step| {
            if let Step::Found(picture) = step {
                all.push(picture);
            }
            true
        })?;
        let size = std::fs::metadata(path).unwrap().len();
        assert!(read.load(Relaxed) >= size * 9 / 10, "{}", path.display());
        Ok((all, seconds))
    }

    /// Average difference of all values.
    fn difference(received: &Picture, mode: Mode) -> f32 {
        let pairs = received.pixels.iter().zip(picture(mode));
        let count = pairs.len() as f32;
        pairs.map(|(a, b)| a.abs_diff(b) as f32).sum::<f32>() / count
    }

    fn is_whole(found: &[FoundPicture], mode: Mode, most: f32, what: &str) {
        assert_eq!(found.len(), 1, "{what}");
        let got = &found[0].picture;
        assert_eq!(got.mode, mode, "{what}");
        assert!(got.finished && got.from_start, "{what}");
        assert_eq!(got.rows, got.height, "{what}");
        let difference = difference(got, mode);
        assert!(difference < most, "{what}: {difference}");
    }

    #[test]
    fn reads_wav_files_of_every_rate_and_shape() {
        let folder = Folder::new("wav");
        let mode = Mode::Robot36;
        let sound = signal(mode);
        std::thread::scope(|scope| {
            for (rate, channels, bits) in [
                (48_000, 1, 16),
                (44_100, 2, 16),
                (8_000, 1, 8),
                (11_025, 1, 16),
                (22_050, 2, 24),
                (96_000, 1, 32),
                // Has nothing in common with the rate of the decoder.
                (44_101, 1, 16),
            ] {
                let (folder, sound) = (&folder, &sound);
                scope.spawn(move || {
                    let what = format!("{rate} Hz, {channels} channels, {bits} bits");
                    let path = folder.0.join(format!("{rate}-{channels}-{bits}.wav"));
                    wav(&path, &at_rate(sound, rate), rate, channels, bits);
                    let (found, seconds) = all_in(&path, None).unwrap();
                    let most = if bits == 8 { 8.0 } else { 5.0 };
                    is_whole(&found, mode, most, &what);
                    assert!((found[0].at - 1.42).abs() < 0.1, "{what}: {}", found[0].at);
                    assert!((seconds - 37.5).abs() < 1.0, "{what}: {seconds}");
                });
            }
        });
    }

    #[test]
    fn reads_what_the_app_records_itself() {
        let folder = Folder::new("own");
        let mode = Mode::Robot36;
        let sound: Vec<i16> = signal(mode).iter().map(|x| (x * 32_767.0) as i16).collect();
        for format in [Format::Wav, Format::Flac, Format::Opus, Format::Mp3] {
            let place = Place {
                folder: folder.0.clone(),
                name: format!("{format:?}"),
                begin: std::time::UNIX_EPOCH,
            };
            let making = Making {
                format,
                ..Default::default()
            };
            let none = Box::new(std::iter::empty());
            let mut recorder = Recorder::make(place, making, (1, AUDIO_RATE), none).unwrap();
            for block in sound.chunks(4_321) {
                recorder.push(block.to_vec()).unwrap();
                // It leaves out what the disk is too slow for.
                while recorder.waiting() > AUDIO_RATE as u64 {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            recorder.finish().unwrap();
            let (found, _) = all_in(&recorder.state().path, None).unwrap();
            is_whole(&found, mode, 9.0, &format!("{format:?}"));
        }
    }

    /// Made with ffmpeg from the sound of [`signal`] for Robot 36.
    #[test]
    fn reads_files_of_phones_and_the_internet() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sound");
        for name in ["robot36.m4a", "robot36.ogg", "robot36-stereo.mp3"] {
            let (found, _) = all_in(&folder.join(name), None).unwrap();
            is_whole(&found, Mode::Robot36, 12.0, name);
        }
    }

    #[test]
    fn finds_every_picture_of_a_long_file() {
        let folder = Folder::new("several");
        let path = folder.0.join("several.wav");
        let first = signal(Mode::Robot36);
        let second = signal(Mode::Martin2);
        // The last one is cut off.
        let third = &signal(Mode::Scottie2)[..AUDIO_RATE as usize * 30];
        let all = [&first[..], &second[..], third].concat();
        wav(&path, &all, AUDIO_RATE, 1, 16);
        let (found, _) = all_in(&path, None).unwrap();
        let modes: Vec<Mode> = found.iter().map(|f| f.picture.mode).collect();
        assert_eq!(modes, [Mode::Robot36, Mode::Martin2, Mode::Scottie2]);
        assert!(found[0].picture.finished && found[1].picture.finished);
        assert!(found[0].at < found[1].at && found[1].at < found[2].at);
        assert!((found[1].at - 39.33).abs() < 0.1, "{}", found[1].at);
        let rows = found[2].picture.rows;
        assert!((90..110).contains(&rows), "{rows}");
    }

    #[test]
    fn tells_what_is_no_sound() {
        let folder = Folder::new("wrong");
        let text = folder.0.join("letter.txt");
        std::fs::write(&text, "Dear Q1ABC, thank you for the picture. ".repeat(400)).unwrap();
        assert!(all_in(&text, None).is_err());
        assert!(all_in(&folder.0.join("missing.wav"), None).is_err());
        // Sound without a picture is no mistake.
        let quiet = folder.0.join("quiet.wav");
        wav(&quiet, &vec![0.0; 100_000], 44_100, 2, 16);
        let (found, seconds) = all_in(&quiet, None).unwrap();
        assert!(found.is_empty());
        assert!((seconds - 100_000.0 / 44_100.0).abs() < 0.1, "{seconds}");
    }

    #[test]
    fn searches_in_its_own_thread_and_can_be_stopped() {
        let folder = Folder::new("thread");
        let path = folder.0.join("two.wav");
        let sound = signal(Mode::Robot36);
        wav(&path, &[&sound[..], &sound[..]].concat(), AUDIO_RATE, 1, 16);
        let search = PictureSearch::start(&path, None).unwrap();
        let mut found = Vec::new();
        let (mut grew, mut end) = (false, None);
        for _ in 0..6_000 {
            grew |= search.growing().is_some();
            end = search.end();
            found.extend(search.take());
            if end.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(end, Some(SearchEnd::Done(s)) if (s - 75.0).abs() < 1.0));
        assert_eq!(found.len(), 2);
        assert!(grew);
        assert!(search.progress() > 0.99);
        assert!(search.growing().is_none());

        let stopped = PictureSearch::start(&path, None).unwrap();
        let shared = stopped.shared.clone();
        drop(stopped);
        for _ in 0..6_000 {
            if lock(&shared.state).end.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // It did not read to the end.
        assert!(lock(&shared.state).found.len() < 2);
    }
}
