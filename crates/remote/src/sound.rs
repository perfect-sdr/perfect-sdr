// SPDX-License-Identifier: MPL-2.0

//! Makes sound small for the network, and large again.
//!
//! Voices need neither 48,000 samples in a second nor 16 bits for each. So the sound is sampled less often, and only the
//! difference to what was expected is sent with 4 bits (IMA ADPCM, as in WAV files). Every block says where it begins, so
//! one that is missing harms no other.

use perfect_sdr_dsp::{AUDIO_RATE, DecimatingFir, Mode, lowpass_taps};

use crate::Quality;

/// Sound in a [`crate::Message`].
#[derive(Clone, Debug, PartialEq)]
pub enum Wave {
    /// So many samples of silence at [`AUDIO_RATE`].
    Silence(u16),
    /// Every sample, 16 bits each.
    Plain(Vec<i16>),
    /// One of so many samples, 4 bits each.
    Small {
        every: u8,
        start: i16,
        step: u8,
        codes: Vec<u8>,
    },
}

const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const TURNS: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

/// Where the sound is, and how large the next step is.
#[derive(Clone, Copy, Default)]
struct Position {
    value: i32,
    step: i32,
}

impl Position {
    fn follow(&mut self, code: u8) -> i16 {
        let step = STEPS[self.step as usize];
        let mut change = step >> 3;
        for (bit, part) in [(4, step), (2, step >> 1), (1, step >> 2)] {
            if code & bit != 0 {
                change += part;
            }
        }
        let change = if code & 8 != 0 { -change } else { change };
        self.value = (self.value + change).clamp(i16::MIN.into(), i16::MAX.into());
        self.step = (self.step + TURNS[usize::from(code & 7)]).clamp(0, 88);
        self.value as i16
    }

    fn code(&mut self, sample: i16) -> u8 {
        let step = STEPS[self.step as usize];
        let difference = i32::from(sample) - self.value;
        let size = (difference.abs() * 4 / step).min(7) as u8;
        let code = if difference < 0 { size | 8 } else { size };
        self.follow(code);
        code
    }
}

fn filter(every: usize) -> Vec<f32> {
    let edge = AUDIO_RATE as f32 / every as f32 / 2.0;
    // Everything above the edge would come back as another tone.
    lowpass_taps(AUDIO_RATE as f32, edge * 0.92, edge * 0.16)
}

/// Only every so many samples are sent of a voice and of music.
fn spacing(quality: Quality, mode: Mode) -> usize {
    match (quality, mode) {
        (Quality::High, _) | (Quality::Normal, Mode::Wfm) => 1,
        (Quality::Low, Mode::Wfm) | (Quality::Normal, _) => 2,
        (Quality::Low, _) => 4,
    }
}

/// Makes sound at [`AUDIO_RATE`] small.
pub struct Encoder {
    every: usize,
    plain: bool,
    filter: Option<DecimatingFir<f32>>,
    position: Position,
    /// Samples that wait until a block is full.
    waiting: Vec<f32>,
    /// Silent samples since the last one that was not.
    silent: usize,
}

/// Blocks have so many samples, 20 ms. It can be divided by every spacing, with an even number left.
pub const BLOCK: usize = AUDIO_RATE as usize / 50;

impl Encoder {
    pub fn new(quality: Quality, mode: Mode) -> Self {
        let every = spacing(quality, mode);
        Self {
            every,
            plain: quality == Quality::High,
            filter: (every > 1).then(|| DecimatingFir::new(filter(every), every)),
            position: Position::default(),
            waiting: Vec::new(),
            silent: 0,
        }
    }

    /// Whether it makes the same of the sound as a new one for these would.
    pub fn fits(&self, quality: Quality, mode: Mode) -> bool {
        self.every == spacing(quality, mode) && self.plain == (quality == Quality::High)
    }

    pub fn encode(&mut self, sound: &[f32], mut give: impl FnMut(Wave)) {
        self.waiting.extend_from_slice(sound);
        let mut waiting = std::mem::take(&mut self.waiting);
        let whole = waiting.len() / BLOCK * BLOCK;
        for block in waiting[..whole].chunks_exact(BLOCK) {
            give(self.block(block));
        }
        waiting.drain(..whole);
        self.waiting = waiting;
    }

    fn block(&mut self, block: &[f32]) -> Wave {
        self.silent = match block.iter().rposition(|x| *x != 0.0) {
            Some(last) => BLOCK - 1 - last,
            None => self.silent + BLOCK,
        };
        let sixteen = |x: &f32| (x.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
        // The end of the sound is still in the filter for a while.
        if self.silent >= 2 * BLOCK {
            return Wave::Silence(BLOCK as u16);
        }
        if self.plain {
            return Wave::Plain(block.iter().map(sixteen).collect());
        }
        let mut few = Vec::with_capacity(BLOCK / self.every);
        match &mut self.filter {
            Some(filter) => filter.process(block, &mut few),
            None => few.extend_from_slice(block),
        }
        let Position { value, step } = self.position;
        let codes = few
            .chunks(2)
            .map(|pair| {
                let low = self.position.code(sixteen(&pair[0]));
                let high = pair.get(1).map_or(0, |x| self.position.code(sixteen(x)));
                low | high << 4
            })
            .collect();
        Wave::Small {
            every: self.every as u8,
            start: value as i16,
            step: step as u8,
            codes,
        }
    }
}

/// Makes the sound large again.
#[derive(Default)]
pub struct Decoder {
    every: usize,
    filter: Option<DecimatingFir<f32>>,
}

impl Decoder {
    /// Adds the sound at [`AUDIO_RATE`] to `sound`. What makes no sense is left out.
    pub fn decode(&mut self, wave: &Wave, sound: &mut Vec<f32>) {
        let one = |x: i16| f32::from(x) / 32_767.0;
        match wave {
            Wave::Silence(count) => sound.resize(sound.len() + usize::from(*count), 0.0),
            Wave::Plain(samples) => sound.extend(samples.iter().map(|x| one(*x))),
            Wave::Small {
                every,
                start,
                step,
                codes,
            } => {
                let every = usize::from(*every);
                if ![1, 2, 4].contains(&every) || *step > 88 {
                    return;
                }
                if self.every != every {
                    self.every = every;
                    self.filter = (every > 1).then(|| DecimatingFir::new(filter(every), 1));
                }
                let mut position = Position {
                    value: (*start).into(),
                    step: (*step).into(),
                };
                let few = codes
                    .iter()
                    .flat_map(|pair| [pair & 15, pair >> 4])
                    .map(|code| one(position.follow(code)));
                match &mut self.filter {
                    None => sound.extend(few),
                    Some(filter) => {
                        let mut many = vec![0.0; codes.len() * 2 * every];
                        for (place, x) in many.iter_mut().step_by(every).zip(few) {
                            *place = x * every as f32;
                        }
                        filter.process(&many, sound);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, count: usize) -> Vec<f32> {
        let turn = std::f32::consts::TAU * hz / AUDIO_RATE as f32;
        (0..count)
            .map(|i| (i as f32 * turn % std::f32::consts::TAU).sin() * 0.5)
            .collect()
    }

    fn there_and_back(quality: Quality, mode: Mode, sound: &[f32]) -> (Vec<f32>, usize) {
        let (mut encoder, mut decoder) = (Encoder::new(quality, mode), Decoder::default());
        let (mut back, mut bytes) = (Vec::new(), 0);
        for part in sound.chunks(700) {
            encoder.encode(part, |wave| {
                bytes += match &wave {
                    Wave::Silence(_) => 0,
                    Wave::Plain(all) => all.len() * 2,
                    Wave::Small { codes, .. } => codes.len(),
                };
                decoder.decode(&wave, &mut back);
            });
        }
        (back, bytes)
    }

    /// How much stronger this tone is than everything else, in dB.
    fn clean(sound: &[f32], hz: f32) -> f32 {
        let turn = std::f32::consts::TAU * hz / AUDIO_RATE as f32;
        let (mut a, mut b, mut all) = (0.0f64, 0.0f64, 0.0f64);
        for (i, x) in sound.iter().enumerate() {
            let phase = f64::from(i as f32 * turn % std::f32::consts::TAU);
            a += f64::from(*x) * phase.sin();
            b += f64::from(*x) * phase.cos();
            all += f64::from(*x).powi(2);
        }
        let of_tone = (a * a + b * b) * 2.0 / sound.len() as f64;
        (10.0 * (of_tone / (all - of_tone).max(1e-12)).log10()) as f32
    }

    #[test]
    fn a_tone_stays_a_tone_and_as_loud() {
        for (quality, mode, rate) in [
            (Quality::Low, Mode::Usb, 6_000),
            (Quality::Normal, Mode::Nfm, 12_000),
            (Quality::Normal, Mode::Wfm, 24_000),
            (Quality::High, Mode::Usb, 96_000),
        ] {
            let sound = tone(1000.0, 48_000);
            let (back, bytes) = there_and_back(quality, mode, &sound);
            assert_eq!(back.len(), 48_000);
            assert_eq!(bytes, rate, "bytes in a second");
            // Whole turns of the tone, after the filters have filled.
            let middle = &back[4_800..43_200];
            let clean = clean(middle, 1000.0);
            assert!(clean > 28.0, "{quality:?} {mode:?}: {clean} dB");
            let most = middle.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!((0.45..0.56).contains(&most), "{most}");
        }
    }

    #[test]
    fn what_is_too_high_does_not_become_another_tone() {
        let (back, _) = there_and_back(Quality::Low, Mode::Usb, &tone(9_000.0, 24_000));
        let most = back[4_800..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(most < 0.002, "{most}");
    }

    #[test]
    fn silence_costs_nothing_and_ends_the_sound_first() {
        let mut sound = tone(1000.0, 9_600);
        sound.resize(48_000, 0.0);
        let (back, bytes) = there_and_back(Quality::Normal, Mode::Nfm, &sound);
        assert_eq!(back.len(), 48_000);
        assert!(bytes < 3_500, "{bytes}");
        assert!(back[12_000..].iter().all(|x| x.abs() < 0.01));
    }

    #[test]
    fn a_missing_block_harms_no_other() {
        let mut encoder = Encoder::new(Quality::Normal, Mode::Wfm);
        let mut blocks = Vec::new();
        encoder.encode(&tone(1000.0, 9_600), |wave| blocks.push(wave));
        let whole = |blocks: &[Wave]| {
            let (mut decoder, mut sound) = (Decoder::default(), Vec::new());
            blocks.iter().for_each(|b| decoder.decode(b, &mut sound));
            sound
        };
        let all = whole(&blocks);
        let removed = blocks.remove(4);
        assert!(matches!(removed, Wave::Small { .. }));
        assert_eq!(whole(&blocks)[4 * BLOCK..], all[5 * BLOCK..]);
    }

    #[test]
    fn nonsense_is_silent() {
        for (every, step) in [(0, 0), (3, 0), (1, 89), (1, 255)] {
            let wave = Wave::Small {
                every,
                start: 0,
                step,
                codes: vec![7; 10],
            };
            let mut sound = Vec::new();
            Decoder::default().decode(&wave, &mut sound);
            assert!(sound.is_empty());
        }
    }
}
