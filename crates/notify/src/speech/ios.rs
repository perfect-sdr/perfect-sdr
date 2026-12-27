// SPDX-License-Identifier: MPL-2.0

//! The voice of iPhone and iPad.

use std::time::{Duration, Instant};

use objc2_avf_audio::{
    AVSpeechBoundary, AVSpeechSynthesizer, AVSpeechUtterance, AVSpeechUtteranceDefaultSpeechRate,
    AVSpeechUtteranceMaximumSpeechRate, AVSpeechUtteranceMinimumSpeechRate,
};
use objc2_foundation::NSString;

use super::{Speech, Voice};

/// Longer than any alarm. It protects against a voice that never says that it is done.
const PATIENCE: Duration = Duration::from_secs(90);

pub struct System;

impl System {
    pub fn new() -> Self {
        Self
    }

    pub fn is_available() -> Result<(), String> {
        Ok(())
    }
}

/// From the value for 0 over the one for 50 to the one for 100.
fn scale(value: u8, [low, middle, high]: [f32; 3]) -> f32 {
    let value = f32::from(value) / 50.0;
    match value < 1.0 {
        true => low + (middle - low) * value,
        false => middle + (high - middle) * (value - 1.0),
    }
}

impl Voice for System {
    fn speak(&mut self, speech: &Speech, stop: &dyn Fn() -> bool) -> Result<(), String> {
        // SAFETY: both objects are only used in this thread and live until the end of this function.
        unsafe {
            let voice = AVSpeechSynthesizer::new();
            // The receiver goes on playing in the audio session of the app.
            voice.setUsesApplicationAudioSession(false);
            let text = NSString::from_str(&speech.text);
            let words = AVSpeechUtterance::speechUtteranceWithString(&text);
            words.setVolume(f32::from(speech.volume) / 100.0);
            words.setPitchMultiplier(scale(speech.pitch, [0.5, 1.0, 2.0]));
            let rates = [
                AVSpeechUtteranceMinimumSpeechRate,
                AVSpeechUtteranceDefaultSpeechRate,
                AVSpeechUtteranceMaximumSpeechRate,
            ];
            words.setRate(scale(speech.rate, rates));
            voice.speakUtterance(&words);
            let start = Instant::now();
            // It does not count as speaking right away.
            while voice.isSpeaking() || start.elapsed() < Duration::from_millis(500) {
                if stop() || start.elapsed() > PATIENCE {
                    voice.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        Ok(())
    }
}
