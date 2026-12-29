// SPDX-License-Identifier: MPL-2.0

//! Recordings from the first sample to the last: written, split, described, read and played again.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use perfect_sdr_dsp::AUDIO_RATE;

use crate::facts::{Facts, iso, read_facts, write_facts};
use crate::file::{Format, Making, Place, Recorder};
use crate::outline::Outline;
use crate::play::{open, play, seconds_of};

const ALL: [Format; 4] = [Format::Wav, Format::Flac, Format::Opus, Format::Mp3];

/// A folder that is gone when the test is over.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("perfect-sdr-recordings-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    /// In the order in which they were made, which is that of their names.
    fn files(&self) -> Vec<PathBuf> {
        let all = std::fs::read_dir(&self.0).unwrap();
        let mut all: Vec<_> = all.map(|f| f.unwrap().path()).collect();
        all.sort();
        all
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn facts() -> Facts {
    Facts {
        title: "Net on Sunday".into(),
        note: "Weak, \u{e7}ok g\u{fc}zel \u{2713}\nsecond line".into(),
        call: "Q1ABC".into(),
        radio: "RTL-SDR; Blog".into(),
        receiver: "Perfect SDR".into(),
        frequency: Some(145_800_000.0),
        mode: "NFM".into(),
        start: Some(UNIX_EPOCH + Duration::from_secs(1_798_085_106)),
    }
}

/// A tone whose pitch rises, so that every place in it sounds different.
fn sweep(count: usize) -> Vec<i16> {
    (0..count)
        .map(|i| {
            let t = i as f64 / f64::from(AUDIO_RATE);
            ((300.0 * t + 40.0 * t * t).fract() * std::f64::consts::TAU).sin() * 9000.0
        })
        .map(|x| x as i16)
        .collect()
}

fn make(folder: &Folder, making: Making, sound: &[i16]) -> Recorder {
    let place = Place {
        folder: folder.0.clone(),
        name: "_145800000Hz_NFM".into(),
        begin: facts().start.unwrap(),
    };
    let none = Box::new(std::iter::empty());
    let mut recorder = Recorder::make(place, making, (1, AUDIO_RATE), none).unwrap();
    for block in sound.chunks(4_321) {
        recorder.push(block.to_vec()).unwrap();
    }
    recorder
}

fn record(folder: &Folder, making: Making, sound: &[i16]) -> PathBuf {
    let mut recorder = make(folder, making, sound);
    recorder.finish().unwrap();
    recorder.state().path
}

fn with(format: Format) -> Making {
    Making {
        format,
        facts: Some(facts()),
        ..Default::default()
    }
}

fn hear(path: &Path) -> Vec<f32> {
    let mut sound = open(path).unwrap();
    let (mut all, mut part) = (Vec::new(), Vec::new());
    loop {
        sound.read(&mut part).unwrap();
        if part.is_empty() {
            assert_eq!(all.len() as u64, sound.length());
            return all;
        }
        all.append(&mut part);
    }
}

/// How much of `b` is not as in `a`, in dB below it.
fn difference(a: &[i16], b: &[f32]) -> f32 {
    let (mut power, mut wrong) = (1e-9, 1e-9);
    for (a, b) in a.iter().map(|a| f32::from(*a) / 32_768.0).zip(b) {
        power += a * a;
        wrong += (a - b) * (a - b);
    }
    10.0 * (power / wrong).log10()
}

#[test]
fn every_format_keeps_the_sound_and_the_facts() {
    let folder = Folder::new("formats");
    let sound = sweep(200_123);
    for format in ALL {
        let path = record(&folder, with(format), &sound);
        assert!(
            path.to_string_lossy()
                .contains("20261224_040506Z_145800000Hz_NFM.")
        );
        assert_eq!(read_facts(&path).unwrap(), facts(), "{format:?}");
        // To the sample, also where the encoder is late.
        let heard = hear(&path);
        assert_eq!(heard.len(), sound.len(), "{format:?}");
        let off = difference(&sound, &heard);
        assert!(off > 25.0, "{format:?}: {off}");
        let seconds = sound.len() as f64 / f64::from(AUDIO_RATE);
        assert!(
            (seconds_of(&path).unwrap() - seconds).abs() < 1e-6,
            "{format:?}"
        );
        // And from any place on.
        let mut file = open(&path).unwrap();
        for place in [0, 100_000, 7, 150_321, 199_000, 48_000] {
            assert_eq!(file.go_to(place).unwrap(), place);
            let (mut all, mut part) = (Vec::new(), Vec::new());
            while all.len() < 1000 {
                file.read(&mut part).unwrap();
                all.append(&mut part);
            }
            let off = difference(&sound[place as usize..][..1000], &all);
            assert!(off > 15.0, "{format:?} at {place}: {off}");
        }
        file.go_to(u64::MAX).unwrap();
        let mut part = vec![1.0];
        file.read(&mut part).unwrap();
        assert!(part.is_empty(), "{format:?}");
    }
    let size = |ending: &str| {
        let files = folder.files();
        let file = files.iter().find(|f| f.extension().unwrap() == ending);
        file.unwrap().metadata().unwrap().len()
    };
    // 64 kbit/s and the room for the facts.
    for small in ["opus", "mp3"] {
        assert!((20_000..45_000).contains(&size(small)), "{}", size(small));
    }
    assert!(size("flac") < size("wav"));
}

#[test]
fn short_and_empty_recordings_are_files_too() {
    let folder = Folder::new("short");
    for format in ALL {
        for count in [0, 1, 900, 961] {
            let path = record(&folder, with(format), &sweep(count));
            assert_eq!(read_facts(&path).unwrap(), facts(), "{format:?} {count}");
            if count > 0 {
                assert_eq!(hear(&path).len(), count, "{format:?}");
            }
        }
    }
}

#[test]
fn facts_can_be_changed_again_and_again() {
    let folder = Folder::new("change");
    let sound = sweep(60_000);
    for format in ALL {
        let path = record(&folder, with(format), &sound);
        let before = hear(&path);
        let old = path.metadata().unwrap();
        // Within the room, without it, and back.
        for note in ["Short", &"\u{e7}a va ".repeat(700), "", "Something else"] {
            let new = Facts {
                title: format!("Title {}", note.len()),
                note: note.trim().into(),
                start: None,
                ..facts()
            };
            write_facts(&path, &new).unwrap();
            let read = read_facts(&path).unwrap();
            let note: String = new.note.chars().take(4000).collect();
            assert_eq!(
                read,
                Facts {
                    note: note.trim().into(),
                    ..new
                },
                "{format:?}"
            );
            assert!(hear(&path) == before, "{format:?}");
            // The order of the list stays.
            let now = path.metadata().unwrap();
            assert_eq!(now.modified().unwrap(), old.modified().unwrap());
        }
        assert_eq!(folder.files().len(), 1, "nothing is left beside it");
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn recordings_of_before_get_facts_and_keep_the_rest() {
    let folder = Folder::new("old");
    let sound = sweep(30_000);
    for format in [Format::Wav, Format::Flac] {
        let none = Box::new(std::iter::empty());
        let mut old = Recorder::start(&folder.0, "old", format, 1, AUDIO_RATE, none).unwrap();
        old.push(sound.clone()).unwrap();
        old.finish().unwrap();
        let path = old.state().path;
        assert_eq!(read_facts(&path).unwrap(), Facts::default());
        write_facts(&path, &facts()).unwrap();
        assert_eq!(read_facts(&path).unwrap(), facts());
        let same = |(a, b): (&i16, &f32)| f32::from(*a) / 32_768.0 == *b;
        assert!(sound.iter().zip(&hear(&path)).all(same));
    }
    // A WAV file whose program stopped in the middle does not say how long it is.
    let path = folder.0.join("cut.wav");
    let plain = Making {
        format: Format::Wav,
        ..Default::default()
    };
    let mut bytes = std::fs::read(record(&folder, plain, &sound)).unwrap();
    bytes[76..80].fill(0);
    bytes.push(1);
    std::fs::write(&path, &bytes).unwrap();
    write_facts(&path, &facts()).unwrap();
    assert_eq!(read_facts(&path).unwrap(), facts());
    assert_eq!(hear(&path).len(), sound.len());

    // What other programs wrote stays: a picture and a text of their own in ID3v2.4, without room.
    let mp3 = record(&folder, with(Format::Mp3), &sound);
    let bytes = std::fs::read(&mp3).unwrap();
    let mut tag = b"ID3\x04\0\0\0\0\0\x36".to_vec();
    tag.extend(b"APIC\0\0\0\x0a\0\0\0image/png\0"[..20].iter());
    tag.extend(b"TPE1\0\0\0\x07\0\0\x03Q2ABC\0");
    tag.extend(b"TKEY\0\0\0\x07\0\0\x03A\xe2\x99\xad  ");
    assert_eq!(tag.len(), 64);
    let sound_begins = 4096;
    std::fs::write(&mp3, [&tag, &bytes[sound_begins..]].concat()).unwrap();
    let read = read_facts(&mp3).unwrap();
    assert_eq!((read.call.as_str(), read.note.as_str()), ("Q2ABC", ""));
    write_facts(&mp3, &facts()).unwrap();
    assert_eq!(read_facts(&mp3).unwrap(), facts());
    let bytes = std::fs::read(&mp3).unwrap();
    let has = |what: &[u8]| bytes.windows(what.len()).any(|w| w == what);
    assert!(has(b"APIC\0\0\0\x0a") && has(b"TKEY") && !has(b"Q2ABC"));
    assert_eq!(hear(&mp3).len(), sound.len());
}

#[test]
fn a_long_recording_becomes_several_files_without_a_gap() {
    let sound = sweep(250_000);
    let whole: Vec<f32> = sound.iter().map(|x| f32::from(*x) / 32_768.0).collect();
    for format in [Format::Wav, Format::Flac] {
        let folder = Folder::new("split");
        let making = Making {
            longest: Some(Duration::from_secs(1)),
            ..with(format)
        };
        let recorder = make(&folder, making, &sound);
        drop(recorder);
        let files = folder.files();
        assert_eq!(files.len(), 6, "{files:?}");
        let all: Vec<f32> = files.iter().flat_map(|f| hear(f)).collect();
        assert!(all == whole, "{format:?}");
        // Each says when it began.
        assert!(files[5].to_string_lossy().contains("20261224_040511Z"));
        let start = read_facts(&files[5]).unwrap().start.unwrap();
        assert_eq!(iso(start), "2026-12-24T04:05:11Z");
        assert!(files.iter().all(|f| read_facts(f).unwrap().call == "Q1ABC"));
    }
    // By size, in files that all begin within the same second.
    for format in ALL {
        let folder = Folder::new("size");
        let largest = 30_000;
        let making = Making {
            largest: Some(largest),
            ..with(format)
        };
        drop(make(&folder, making, &sound));
        let files = folder.files();
        assert!(files.len() > 1, "{format:?}");
        for file in &files {
            // The last frames of an encoder are only known at the end.
            let size = file.metadata().unwrap().len();
            assert!(size <= largest + 2000, "{format:?}: {size}");
        }
        let all: usize = files.iter().map(|f| hear(f).len()).sum();
        assert_eq!(all, sound.len(), "{format:?}");
    }
    // Exactly full is not one more.
    let folder = Folder::new("exact");
    let making = Making {
        longest: Some(Duration::from_secs(1)),
        ..with(Format::Wav)
    };
    drop(make(&folder, making, &sound[..96_000]));
    assert_eq!(folder.files().len(), 2);
}

#[test]
fn keeps_only_the_lower_part_of_the_sound() {
    let folder = Folder::new("narrow");
    let sound = sweep(144_000);
    for format in ALL {
        for rate in [24_000, 16_000, 12_000, 8_000] {
            let making = Making {
                rate,
                ..with(format)
            };
            let path = record(&folder, making, &sound);
            let file = open(&path).unwrap();
            let seconds = file.length() as f64 / f64::from(file.rate());
            assert!(
                (seconds - 3.0).abs() < 0.001,
                "{format:?} {rate}: {seconds}"
            );
            if format == Format::Flac {
                assert_eq!(file.rate(), rate);
            }
            // Nothing is late: the same place sounds the same.
            let step = (AUDIO_RATE / file.rate()) as usize;
            let same: Vec<i16> = sound.iter().copied().step_by(step).collect();
            let off = difference(&same, &hear(&path));
            assert!(off > 20.0, "{format:?} {rate}: {off}");
        }
    }
    // What does not fit is gone instead of being somewhere else.
    let high: Vec<i16> = (0..48_000)
        .map(|i| ((i as f32 * 7000.0 / 48_000.0).fract() * std::f32::consts::TAU).sin() * 9000.0)
        .map(|x| x as i16)
        .collect();
    let making = Making {
        rate: 8_000,
        ..with(Format::Wav)
    };
    let heard = hear(&record(&folder, making, &high));
    let loudest = heard[100..7_900].iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(loudest < 0.001, "{loudest}");
}

#[test]
fn leaves_out_pauses_and_what_the_squelch_does() {
    let folder = Folder::new("pause");
    let making = Making {
        longest: Some(Duration::from_secs(1)),
        ..with(Format::Wav)
    };
    let mut recorder = make(&folder, making, &sweep(48_000));
    recorder.pause(true);
    (0..10).for_each(|_| recorder.push(vec![5; 48_000]).unwrap());
    assert!(recorder.state().paused);
    recorder.pause(false);
    recorder.push(sweep(24_000)).unwrap();
    assert!((recorder.state().seconds - 1.5).abs() < 1e-9);
    recorder.finish().unwrap();
    assert_eq!(recorder.state().files, 2);
    let files = folder.files();
    // The time of the second file counts the pause.
    assert!(
        files[1].to_string_lossy().contains("20261224_040517Z"),
        "{files:?}"
    );
    assert_eq!(hear(&files[1]).len(), 24_000);

    let folder = Folder::new("squelch");
    let mut recorder = make(&folder, with(Format::Wav), &[]);
    for block in 0..100 {
        recorder.follow((20..30).contains(&block));
        recorder.push(vec![block; 4_800]).unwrap();
    }
    recorder.finish().unwrap();
    let heard = hear(&folder.files()[0]);
    let blocks: Vec<i16> = heard
        .iter()
        .map(|x| (x * 32_768.0) as i16)
        .step_by(4_800)
        .collect();
    // A second goes on after the start and after the squelch has closed.
    let expected: Vec<i16> = (0..10).chain(20..40).collect();
    assert_eq!(blocks, expected);
}

#[test]
fn repeats_a_part_to_the_sample() {
    let folder = Folder::new("loop");
    let sound = sweep(96_000);
    for format in ALL {
        let path = record(&folder, with(format), &sound);
        let (tape, mut audio) = play(&path).unwrap();
        // Something from the start of the file is always heard before the jump, as when somebody presses the button.
        let limit = Instant::now() + Duration::from_secs(60);
        while audio.slots() == 0 {
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(1));
        }
        tape.set_loop(Some((0.5, 0.7)));
        tape.go_to(0.5);
        let mut heard = Vec::new();
        while heard.len() < 40_000 {
            assert!(Instant::now() < limit);
            match audio.pop() {
                Ok(x) => heard.push(x),
                Err(_) => std::thread::sleep(Duration::from_millis(2)),
            }
        }
        // The part begins where it fits best. The sound before it is alike, so a place a few hundred samples too
        // early fits a little too.
        let part = &sound[24_000..33_600];
        let fits = |i: usize| difference(&part[..2000], &heard[i..]);
        let start = (0..20_000).max_by(|a, b| fits(*a).total_cmp(&fits(*b)));
        let start = start.unwrap();
        // What loses nothing gives back every sample.
        let least = match format {
            Format::Wav | Format::Flac => 60.0,
            _ => 15.0,
        };
        for round in 0..2 {
            let again = &heard[start + round * part.len()..][..part.len().min(9_000)];
            let off = difference(part, again);
            assert!(off > least, "{format:?} round {round} at {start}: {off}");
        }
        tape.close();
    }
}

#[test]
fn a_file_can_get_another_name_while_it_is_played() {
    let folder = Folder::new("rename");
    let path = record(&folder, with(Format::Opus), &sweep(96_000));
    let (tape, mut audio) = play(&path).unwrap();
    std::fs::rename(&path, folder.0.join("other.opus")).unwrap();
    write_facts(&folder.0.join("other.opus"), &Facts::default()).unwrap();
    tape.go_to(1.9);
    let limit = Instant::now() + Duration::from_secs(60);
    while !tape.is_paused() {
        while audio.pop().is_ok() {}
        assert!(Instant::now() < limit);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!((tape.position() - 2.0).abs() < 1e-6);
}

#[test]
fn shows_how_loud_it_is_where() {
    let folder = Folder::new("outline");
    let mut sound = sweep(100_000);
    sound[25_000..50_000].fill(0);
    for format in ALL {
        let path = record(&folder, with(format), &sound);
        let outline = Outline::of(&path, 40);
        let limit = Instant::now() + Duration::from_secs(60);
        while outline.columns().len() < 40 {
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(5));
        }
        let columns = outline.columns();
        assert!(
            columns[11..19].iter().all(|c| *c < 0.02),
            "{format:?} {columns:?}"
        );
        assert!(
            columns[21..].iter().all(|c| *c > 0.2),
            "{format:?} {columns:?}"
        );
    }
}

#[test]
fn broken_files_break_nothing() {
    let folder = Folder::new("broken");
    let sound = sweep(130_000);
    for format in ALL {
        let good = std::fs::read(record(&folder, with(format), &sound)).unwrap();
        let path = folder.0.join("bad.x");
        let mut state = 7u32;
        let mut chance = |most: usize| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as usize % most
        };
        for round in 0..120 {
            let mut bad = good.clone();
            match round % 3 {
                0 => bad.truncate(chance(good.len())),
                1 => (0..20).for_each(|_| bad[chance(good.len())] = chance(256) as u8),
                // In the part before the sound, where the lengths are.
                _ => (0..8).for_each(|_| bad[chance(good.len().min(200))] = chance(256) as u8),
            }
            std::fs::write(&path, &bad).unwrap();
            let _ = (read_facts(&path), seconds_of(&path));
            if let Ok(mut sound) = open(&path) {
                let _ = sound.go_to(9_000);
                let mut part = Vec::new();
                for _ in 0..200 {
                    if sound.read(&mut part).is_err() || part.is_empty() {
                        break;
                    }
                }
            }
            let _ = write_facts(&path, &facts());
        }
        // Cut off in the middle, as after a crash, what is there is still played.
        std::fs::write(&path, &good[..good.len() * 3 / 4]).unwrap();
        let mut file = open(&path).unwrap();
        let mut part = Vec::new();
        file.read(&mut part).unwrap();
        assert!(!part.is_empty(), "{format:?}");
    }
    std::fs::write(folder.0.join("text"), "no sound at all").unwrap();
    assert!(write_facts(&folder.0.join("text"), &facts()).is_err());
}
