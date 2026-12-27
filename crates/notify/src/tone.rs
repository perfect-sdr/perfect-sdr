// SPDX-License-Identifier: MPL-2.0

//! Short sounds for an alarm, and sounds of the person from a WAV file. Everything is one channel of samples from -1 to
//! 1; the app plays it.

use std::f32::consts::TAU;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The names of the sounds that are always there.
pub const SOUNDS: [&str; 8] = [
    "Bell",
    "Two tones",
    "Chime",
    "Morse DX",
    "Rising",
    "Falling",
    "Pips",
    "Soft",
];

/// The longest sound of a file, in seconds.
pub const LONGEST: u32 = 10;
/// More than ten seconds of anything usual.
const LARGEST: u64 = 32 << 20;

/// A part of a sound.
struct Note {
    /// When it starts and how long it takes, in seconds.
    start: f32,
    length: f32,
    /// In Hz, at the start and at the end.
    from: f32,
    to: f32,
    /// How fast it dies away. 0 stays equally loud.
    decay: f32,
    /// The overtones: how many times the frequency, and how loud.
    overtones: &'static [(f32, f32)],
}

const PURE: &[(f32, f32)] = &[(1.0, 1.0)];
const METAL: &[(f32, f32)] = &[(1.0, 1.0), (2.0, 0.6), (2.76, 0.4), (5.4, 0.2)];
const WARM: &[(f32, f32)] = &[(1.0, 1.0), (2.0, 0.25), (3.0, 0.1)];

fn note(start: f32, length: f32, tone: f32) -> Note {
    Note {
        start,
        length,
        from: tone,
        to: tone,
        decay: 0.0,
        overtones: PURE,
    }
}

/// The letters D and X at 20 words per minute.
fn morse() -> Vec<Note> {
    const DOT: f32 = 0.06;
    let mut at = 0.0;
    let mut notes = Vec::new();
    for sign in "-.. -..-".chars() {
        match sign {
            // The dot after the last sign is already a third of the gap.
            ' ' => at += 2.0 * DOT,
            _ => {
                let length = if sign == '-' { 3.0 * DOT } else { DOT };
                notes.push(note(at, length, 700.0));
                at += length + DOT;
            }
        }
    }
    notes
}

fn notes(name: &str) -> Vec<Note> {
    let ringing = |start, tone, decay, overtones| Note {
        decay,
        overtones,
        ..note(start, 1.2, tone)
    };
    let sliding = |start, from, to| Note {
        from,
        to,
        ..note(start, 0.35, from)
    };
    match name {
        "Two tones" => (0..4)
            .map(|i| note(i as f32 * 0.2, 0.2, if i % 2 == 0 { 880.0 } else { 660.0 }))
            .collect(),
        "Chime" => [523.25, 659.25, 783.99]
            .iter()
            .zip(0u8..)
            .map(|(tone, i)| ringing(f32::from(i) * 0.18, *tone, 4.0, WARM))
            .collect(),
        "Morse DX" => morse(),
        "Rising" => vec![sliding(0.0, 500.0, 1500.0), sliding(0.4, 500.0, 1500.0)],
        "Falling" => vec![sliding(0.0, 1500.0, 500.0), sliding(0.4, 1500.0, 500.0)],
        "Pips" => (0..3).map(|i| note(i as f32 * 0.2, 0.1, 1000.0)).collect(),
        "Soft" => vec![
            ringing(0.0, 392.0, 3.0, PURE),
            ringing(0.25, 523.25, 3.0, PURE),
        ],
        _ => vec![ringing(0.0, 880.0, 4.0, METAL)],
    }
}

/// A sound of [`SOUNDS`] with so many samples a second and a volume of 0 to 100. An unknown name rings the bell, because
/// an alarm should not be silent.
pub fn samples(name: &str, rate: u32, volume: u8) -> Vec<f32> {
    let rate = rate as f32;
    let notes = notes(name);
    let end = notes.iter().map(|n| n.start + n.length).fold(0.0, f32::max);
    let mut sound = vec![0.0; (end * rate).ceil() as usize];
    for note in &notes {
        add(&mut sound, note, rate);
    }
    let peak = sound.iter().fold(1e-6f32, |peak, s| peak.max(s.abs()));
    let gain = f32::from(volume.min(100)) / 100.0 / peak;
    sound.iter_mut().for_each(|s| *s *= gain);
    sound
}

fn add(sound: &mut [f32], note: &Note, rate: f32) {
    let start = (note.start * rate) as usize;
    let count = (note.length * rate) as usize;
    // Without a short rise and fall there is a click.
    let edge = 0.005 * rate;
    let mut phase = 0.0;
    for (i, sample) in sound.iter_mut().skip(start).take(count).enumerate() {
        let at = i as f32;
        let tone = note.from + (note.to - note.from) * at / count as f32;
        phase += tone / rate;
        let near = at.min((count - i) as f32);
        let loud = (near / edge).min(1.0) * (-note.decay * at / rate).exp();
        for (times, share) in note.overtones {
            if tone * times < rate / 2.0 {
                *sample += loud * share * (TAU * (phase * times).fract()).sin();
            }
        }
    }
}

/// The first ten seconds of a WAV file, for a player with so many samples a second.
pub fn read_file(path: &Path, rate: u32) -> Result<Vec<f32>, String> {
    let file = File::open(path).map_err(|e| format!("The sound cannot be opened: {e}"))?;
    let mut bytes = Vec::new();
    file.take(LARGEST)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("The sound cannot be read: {e}"))?;
    read_wav(&bytes, rate)
}

fn number(bytes: &[u8]) -> u32 {
    bytes.iter().rev().fold(0, |n, b| n << 8 | u32::from(*b))
}

/// How the samples of a file are written.
struct Format {
    float: bool,
    channels: usize,
    rate: u32,
}

fn format(chunk: &[u8]) -> Result<Format, String> {
    let field = |at: usize, length: usize| chunk.get(at..at + length).map_or(0, number);
    // The long form names the real kind further behind.
    let kind = match field(0, 2) {
        0xfffe => field(24, 2),
        kind => kind,
    };
    let float = match (kind, field(14, 2)) {
        (1, 16) => false,
        (3, 32) => true,
        _ => return Err("Only WAV files with 16 bits or 32 bits float can be played".into()),
    };
    let (channels, rate) = (field(2, 2) as usize, field(4, 4));
    if !(1..=2).contains(&channels) || !(1000..=400_000).contains(&rate) {
        return Err("Only WAV files with one or two channels can be played".into());
    }
    Ok(Format {
        float,
        channels,
        rate,
    })
}

/// As [`read_file`], from the bytes of the file.
pub fn read_wav(bytes: &[u8], rate: u32) -> Result<Vec<f32>, String> {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err("This is no WAV file".into());
    }
    let mut rest = &bytes[12..];
    let mut found = None;
    while let Some((head, behind)) = rest.split_at_checked(8) {
        // A file that was not closed properly has a length that is wrong, so what is there counts.
        let length = (number(&head[4..]) as usize).min(behind.len());
        let chunk = &behind[..length];
        match (&head[..4], &found) {
            (b"fmt ", _) => found = Some(format(chunk)?),
            (b"data", Some(format)) => {
                let sound = decode(chunk, format);
                return match sound.is_empty() {
                    true => Err("There is no sound in this file".into()),
                    false => Ok(resampled(&sound, format.rate, rate)),
                };
            }
            _ => {}
        }
        rest = behind.get(length + length % 2..).unwrap_or_default();
    }
    Err("There is no sound in this file".into())
}

fn decode(chunk: &[u8], format: &Format) -> Vec<f32> {
    let width = if format.float { 4 } else { 2 };
    let one = |bytes: &[u8]| match *bytes {
        [a, b] => f32::from(i16::from_le_bytes([a, b])) / 32768.0,
        [a, b, c, d] => match f32::from_le_bytes([a, b, c, d]) {
            value if value.is_finite() => value.clamp(-1.0, 1.0),
            _ => 0.0,
        },
        _ => 0.0,
    };
    chunk
        .chunks_exact(width * format.channels)
        .take((LONGEST * format.rate) as usize)
        .map(|frame| frame.chunks_exact(width).map(one).sum::<f32>() / format.channels as f32)
        .collect()
}

/// Straight lines between the samples, which is good enough for an alarm.
fn resampled(sound: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return sound.to_vec();
    }
    let count = sound.len() as u64 * u64::from(to) / u64::from(from);
    let step = f64::from(from) / f64::from(to);
    (0..count)
        .map(|i| {
            let at = i as f64 * step;
            let here = (at as usize).min(sound.len() - 1);
            let next = (here + 1).min(sound.len() - 1);
            let part = at.fract() as f32;
            sound[here] * (1.0 - part) + sound[next] * part
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_short_and_different() {
        let mut all = Vec::new();
        for name in SOUNDS {
            let sound = samples(name, 48_000, 50);
            assert!((9_600..100_000).contains(&sound.len()), "{name}");
            let peak = sound.iter().fold(0.0f32, |p, s| p.max(s.abs()));
            assert!((peak - 0.5).abs() < 1e-3, "{name}: {peak}");
            // Neither the start nor the end clicks.
            assert!(
                sound[0].abs() < 0.02 && sound.last().unwrap().abs() < 0.02,
                "{name}"
            );
            assert!(!all.contains(&sound), "{name}");
            all.push(sound);
        }
        assert!(samples("Bell", 44_100, 0).iter().all(|s| *s == 0.0));
        assert_eq!(samples("?", 8000, 100), samples("Bell", 8000, 100));
        assert!(samples("Bell", 0, 100).is_empty());
    }

    #[test]
    fn morse_has_the_right_rhythm() {
        let sound = samples("Morse DX", 10_000, 100);
        // Every dot of 60 ms is either on or off.
        let on = |dot: &[f32]| dot.iter().map(|s| s * s).sum::<f32>() > 100.0;
        let heard: String = sound
            .chunks(600)
            .map(|dot| if on(dot) { '#' } else { ' ' })
            .collect();
        assert_eq!(heard, "### # #   ### # # ###");
    }

    fn wav(kind: u16, bits: u16, channels: u16, rate: u32, data: &[u8]) -> Vec<u8> {
        let mut all = b"RIFF\0\0\0\0WAVE".to_vec();
        // Something else in front, with an odd length.
        all.extend(b"LIST\x03\0\0\0abc\0");
        all.extend(b"fmt \x10\0\0\0");
        all.extend(kind.to_le_bytes());
        all.extend(channels.to_le_bytes());
        all.extend(rate.to_le_bytes());
        all.extend([0; 6]);
        all.extend(bits.to_le_bytes());
        all.extend(b"data");
        all.extend((data.len() as u32).to_le_bytes());
        all.extend(data);
        all
    }

    #[test]
    fn reads_wav_files() {
        let data: Vec<u8> = [16384i16, 0, -16384, -16384]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let mono = read_wav(&wav(1, 16, 1, 8000, &data), 8000).unwrap();
        assert_eq!(mono, [0.5, 0.0, -0.5, -0.5]);
        let stereo = read_wav(&wav(1, 16, 2, 8000, &data), 8000).unwrap();
        assert_eq!(stereo, [0.25, -0.5]);
        let twice = read_wav(&wav(1, 16, 1, 8000, &data), 16_000).unwrap();
        assert_eq!(twice, [0.5, 0.25, 0.0, -0.25, -0.5, -0.5, -0.5, -0.5]);
        let floats: Vec<u8> = [0.25f32, f32::NAN, 7.0]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let float = read_wav(&wav(3, 32, 1, 8000, &floats), 8000).unwrap();
        assert_eq!(float, [0.25, 0.0, 1.0]);
        let long = vec![0; 2 * 8000 * 12];
        let long = read_wav(&wav(1, 16, 1, 8000, &long), 4000).unwrap();
        assert_eq!(long.len(), 40_000);
    }

    #[test]
    fn a_broken_wav_file_is_no_problem() {
        let whole = wav(1, 16, 1, 8000, &[1, 2, 3, 4]);
        for end in 0..whole.len() {
            let sound = read_wav(&whole[..end], 8000);
            assert_eq!(sound.is_ok(), end >= whole.len() - 2, "{end}");
        }
        for (kind, bits, channels, rate) in [(1, 24, 1, 8000), (1, 16, 0, 8000), (1, 16, 1, 0)] {
            assert!(read_wav(&wav(kind, bits, channels, rate, &[0; 64]), 8000).is_err());
        }
        assert!(read_file(Path::new("/no/such/file.wav"), 8000).is_err());
    }
}
